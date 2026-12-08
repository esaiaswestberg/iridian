//! What `EXT_meshopt_compression` does to buffers. See its specification:
//! <https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Vendor/EXT_meshopt_compression>

/// Nothing if it is damaged.
type Decoded<T> = Option<T>;

/// How many bytes make up a group.
const GROUP: usize = 16;

/// Decodes elements of `stride` bytes.
pub fn vertices(count: usize, stride: usize, data: &[u8]) -> Decoded<Vec<u8>> {
    if stride == 0 || stride > 256 || !stride.is_multiple_of(4) {
        return None;
    }
    let (header, mut data) = data.split_first()?;
    if *header != 0xa0 {
        return None;
    }
    // Each starts from the one before. The first starts from this.
    let mut last = data.get(data.len().checked_sub(stride)?..)?.to_vec();
    data = &data[..data.len().checked_sub(stride.max(32))?];
    // What it is at least, as there are 2 bits for each group of bytes.
    if count.div_ceil(GROUP).div_ceil(4).checked_mul(stride)? > data.len() + stride {
        return None;
    }
    let block = (8192 / stride / GROUP * GROUP).min(256);
    let mut result = vec![0; count.checked_mul(stride)?];
    for block in result.chunks_mut(block * stride) {
        let count = block.len() / stride;
        for (byte, last) in last.iter_mut().enumerate() {
            let groups = count.div_ceil(GROUP);
            let modes;
            (modes, data) = data.split_at_checked(groups.div_ceil(4))?;
            for group in 0..groups {
                let mode = modes[group / 4] >> (group % 4 * 2) & 3;
                let deltas;
                (deltas, data) = group_of(mode, data)?;
                let elements = group * GROUP..((group + 1) * GROUP).min(count);
                for (element, delta) in elements.zip(deltas) {
                    *last = last.wrapping_add((delta >> 1) ^ (delta & 1).wrapping_neg());
                    block[element * stride + byte] = *last;
                }
            }
        }
    }
    data.is_empty().then_some(result)
}

/// Decodes a group of bytes. Returns the data after it, too.
fn group_of(mode: u8, data: &[u8]) -> Decoded<([u8; GROUP], &[u8])> {
    let bits = match mode {
        0 => return Some(([0; GROUP], data)),
        1 => 2,
        2 => 4,
        _ => {
            let (group, data) = data.split_first_chunk()?;
            return Some((*group, data));
        }
    };
    let (packed, mut data) = data.split_at_checked(GROUP * bits / 8)?;
    let most = (1u8 << bits) - 1;
    let mut group = [0; GROUP];
    for (i, value) in group.iter_mut().enumerate() {
        let shift = 8 - bits - i * bits % 8;
        *value = packed[i * bits / 8] >> shift & most;
        // It does not fit, so it follows.
        if *value == most {
            let first;
            (first, data) = data.split_first()?;
            *value = *first;
        }
    }
    Some((group, data))
}

/// Decodes indices of triangles.
pub fn triangles(count: usize, data: &[u8]) -> Decoded<Vec<u32>> {
    let (header, data) = data.split_first()?;
    let version = header & 0xf;
    if header & 0xf0 != 0xe0 || version > 1 || !count.is_multiple_of(3) {
        return None;
    }
    let (codes, data) = data.split_at_checked(count / 3)?;
    let (data, table) = data.split_last_chunk::<16>()?;
    let mut reader = Reader { data, last: 0 };
    let mut edges = Fifo::new([0; 2]);
    let mut corners = Fifo::new(0);
    // The first index that has not been used.
    let mut unused = 0u32;
    let most = if version == 1 { 13 } else { 15 };
    let mut result = Vec::with_capacity(count);
    for code in codes {
        let (high, low) = (code >> 4, code & 0xf);
        // It shares an edge with another.
        if high < 0xf {
            let [a, b] = edges.back(high.into());
            let is_known = low != 0 && low < most;
            let c = match low {
                0 => take(&mut unused),
                _ if is_known => corners.back(low.into()),
                0xf => reader.index()?,
                _ => {
                    // The one before or after.
                    let step = if low == 13 { u32::MAX } else { 1 };
                    reader.last = reader.last.wrapping_add(step);
                    reader.last
                }
            };
            if !is_known {
                corners.push(c);
            }
            edges.push([c, b]);
            edges.push([a, c]);
            result.extend([a, b, c]);
            continue;
        }
        let in_table = low < 0xe;
        let more = match in_table {
            true => table[usize::from(low)],
            false => reader.byte()?,
        };
        if !in_table && more == 0 {
            unused = 0;
        }
        let (second, third) = (more >> 4, more & 0xf);
        let first = if low == 0xf { 0xf } else { 0 };
        let found = [first, second, third].map(|code| match code {
            0 => Some(take(&mut unused)),
            0xf if !in_table => None,
            _ => Some(corners.back(usize::from(code) - 1)),
        });
        let mut triangle = [0; 3];
        for (corner, found) in triangle.iter_mut().zip(found) {
            *corner = match found {
                Some(index) => index,
                None => reader.index()?,
            };
        }
        let [a, b, c] = triangle;
        for (code, corner) in [first, second, third].into_iter().zip(triangle) {
            if code == 0 || (code == 0xf && !in_table) {
                corners.push(corner);
            }
        }
        edges.push([b, a]);
        edges.push([c, b]);
        edges.push([a, c]);
        result.extend([a, b, c]);
    }
    reader.data.is_empty().then_some(result)
}

/// Counts up.
fn take(number: &mut u32) -> u32 {
    let taken = *number;
    *number = number.wrapping_add(1);
    taken
}

/// Decodes any other indices.
pub fn indices(count: usize, data: &[u8]) -> Decoded<Vec<u32>> {
    let (header, data) = data.split_first()?;
    if header & 0xf0 != 0xd0 || header & 0xf > 1 {
        return None;
    }
    let (data, _) = data.split_last_chunk::<4>()?;
    // Each has at least a byte.
    if data.len() < count {
        return None;
    }
    let mut reader = Reader { data, last: 0 };
    let mut last = [0u32; 2];
    let mut result = Vec::with_capacity(count);
    for _ in 0..count {
        let value = reader.number()?;
        let last = &mut last[(value & 1) as usize];
        *last = last.wrapping_add(signed(value >> 1));
        result.push(*last);
    }
    reader.data.is_empty().then_some(result)
}

/// Makes numbers of those that were stored as exponents and mantissas.
pub fn exponential(data: &mut [u8]) {
    let (numbers, _) = data.as_chunks_mut::<4>();
    for number in numbers {
        let bits = i32::from_le_bytes(*number);
        let (exponent, mantissa) = (bits >> 24, bits << 8 >> 8);
        *number = (2f32.powi(exponent) * mantissa as f32).to_le_bytes();
    }
}

/// The last 16 of something.
struct Fifo<T> {
    items: [T; 16],
    next: usize,
}

impl<T: Copy> Fifo<T> {
    fn new(item: T) -> Self {
        Self {
            items: [item; 16],
            next: 0,
        }
    }

    fn push(&mut self, item: T) {
        self.items[self.next] = item;
        self.next = (self.next + 1) % 16;
    }

    /// Counts from 0, which is the last.
    fn back(&self, steps: usize) -> T {
        self.items[(self.next + 31 - steps) % 16]
    }
}

struct Reader<'a> {
    data: &'a [u8],
    /// The last index.
    last: u32,
}

impl Reader<'_> {
    fn byte(&mut self) -> Decoded<u8> {
        let (first, rest) = self.data.split_first()?;
        self.data = rest;
        Some(*first)
    }

    fn number(&mut self) -> Decoded<u32> {
        let mut number = 0;
        for shift in (0..32).step_by(7) {
            let byte = self.byte()?;
            number |= u32::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    fn index(&mut self) -> Decoded<u32> {
        let difference = signed(self.number()?);
        self.last = self.last.wrapping_add(difference);
        Some(self.last)
    }
}

/// Negative ones are odd.
fn signed(number: u32) -> u32 {
    (number >> 1) ^ (number & 1).wrapping_neg()
}
