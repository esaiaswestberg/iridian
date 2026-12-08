//! 3DS, which most GDTF files have. Of its materials, only their colours are read.

use std::collections::HashMap;

use super::{GREY, Model, Surface};

/// What a chunk starts with: what it is, and how long it is including this.
const HEADER: usize = 6;

/// What chunks are.
mod id {
    pub const MAIN: u16 = 0x4d4d;
    pub const EDITOR: u16 = 0x3d3d;
    pub const OBJECT: u16 = 0x4000;
    pub const MESH: u16 = 0x4100;
    pub const CORNERS: u16 = 0x4110;
    pub const TRIANGLES: u16 = 0x4120;
    pub const MATERIAL_OF: u16 = 0x4130;
    pub const MATERIAL: u16 = 0xafff;
    pub const NAME: u16 = 0xa000;
    pub const DIFFUSE: u16 = 0xa020;
    pub const COLOR_FLOATS: u16 = 0x0010;
    pub const COLOR_BYTES: u16 = 0x0011;
}

pub fn decode(bytes: &[u8]) -> Result<Model, String> {
    let main = find(bytes, id::MAIN).ok_or("it is not 3DS")?;
    let editor = find(main, id::EDITOR).ok_or("it is not a 3DS model")?;
    let mut colors = HashMap::new();
    for (_, material) in chunks(editor).filter(|(id, _)| *id == id::MATERIAL) {
        let name = find(material, id::NAME).map(|data| text(data).0);
        let color = find(material, id::DIFFUSE).and_then(color);
        if let (Some(name), Some(color)) = (name, color) {
            colors.insert(name, color);
        }
    }
    let mut model = Model::default();
    for (_, object) in chunks(editor).filter(|(id, _)| *id == id::OBJECT) {
        let (_, content) = text(object);
        for (_, data) in chunks(content).filter(|(id, _)| *id == id::MESH) {
            mesh(&mut model, data, &colors)?;
        }
    }
    Ok(model)
}

fn mesh(model: &mut Model, data: &[u8], colors: &HashMap<&[u8], [f32; 4]>) -> Result<(), String> {
    let (Some(corners), Some(faces)) = (find(data, id::CORNERS), find(data, id::TRIANGLES)) else {
        return Ok(());
    };
    let damaged = "it is damaged";
    let (count, corners) = counted(corners).ok_or(damaged)?;
    let (corners, _) = corners.as_chunks::<12>();
    let positions = corners.iter().take(count).map(|corner| {
        let (numbers, _) = corner.as_chunks::<4>();
        [0, 1, 2].map(|i| f32::from_le_bytes(numbers[i]))
    });
    let positions: Vec<_> = positions.collect();
    let (count, faces) = counted(faces).ok_or(damaged)?;
    // Three corners, and which of their edges can be seen.
    let (triangles, rest) = faces.split_at_checked(count * 8).ok_or(damaged)?;
    let (triangles, _) = triangles.as_chunks::<8>();
    let mut triangles_left: Vec<bool> = vec![true; triangles.len()];
    let corners_of = |face: usize| -> [u32; 3] {
        let (numbers, _) = triangles[face].as_chunks::<2>();
        [0, 1, 2].map(|i| u16::from_le_bytes(numbers[i]).into())
    };
    let mut add = |faces: Vec<usize>, color| {
        // Only the corners that these have.
        let mut used = HashMap::new();
        let mut own = Vec::new();
        let mut indices = Vec::new();
        for corner in faces.into_iter().flat_map(corners_of) {
            let position = *positions.get(corner as usize).ok_or(damaged)?;
            indices.push(*used.entry(corner).or_insert_with(|| {
                own.push(position);
                own.len() as u32 - 1
            }));
        }
        model.add(
            super::Joint::Base,
            own.into_iter(),
            &[],
            indices.into_iter(),
            Surface::plain(color),
        )
    };
    for (_, group) in chunks(rest).filter(|(id, _)| *id == id::MATERIAL_OF) {
        let (name, faces) = text(group);
        let (count, faces) = counted(faces).ok_or(damaged)?;
        let (faces, _) = faces.as_chunks::<2>();
        let faces = faces.iter().take(count);
        let faces = faces.map(|face| usize::from(u16::from_le_bytes(*face)));
        // Each has one material.
        let faces = faces.filter(|face| {
            let left = triangles_left.get_mut(*face);
            left.is_some_and(std::mem::take)
        });
        add(faces.collect(), colors.get(name).copied().unwrap_or(GREY))?;
    }
    let rest = (0..triangles.len()).filter(|face| triangles_left[*face]);
    add(rest.collect(), GREY)
}

/// The chunks in some data, as far as they can be read.
fn chunks(mut data: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let (header, _) = data.split_first_chunk::<HEADER>()?;
        let [a, b, length @ ..] = *header;
        let length = u32::from_le_bytes(length) as usize;
        let chunk = data.get(HEADER..length)?;
        data = &data[length..];
        Some((u16::from_le_bytes([a, b]), chunk))
    })
}

fn find(data: &[u8], id: u16) -> Option<&[u8]> {
    let mut chunks = chunks(data);
    chunks.find(|chunk| chunk.0 == id).map(|(_, data)| data)
}

/// The text at the start of some data, and the rest.
fn text(data: &[u8]) -> (&[u8], &[u8]) {
    match data.iter().position(|byte| *byte == 0) {
        Some(end) => (&data[..end], &data[end + 1..]),
        None => (data, &[]),
    }
}

/// How many there are of something, which is what follows.
fn counted(data: &[u8]) -> Option<(usize, &[u8])> {
    let (count, rest) = data.split_first_chunk::<2>()?;
    Some((u16::from_le_bytes(*count).into(), rest))
}

fn color(data: &[u8]) -> Option<[f32; 4]> {
    let [r, g, b] = if let Some(bytes) = find(data, id::COLOR_BYTES) {
        bytes
            .first_chunk::<3>()?
            .map(|byte| f32::from(byte) / 255.0)
    } else {
        let (numbers, _) = find(data, id::COLOR_FLOATS)?.as_chunks::<4>();
        numbers.first_chunk::<3>()?.map(f32::from_le_bytes)
    };
    let linear = |value: f32| match value.is_finite() {
        true => value.clamp(0.0, 1.0).powf(2.2),
        false => 0.0,
    };
    Some([linear(r), linear(g), linear(b), 1.0])
}
