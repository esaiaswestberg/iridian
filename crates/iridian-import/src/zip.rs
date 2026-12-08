//! Zip files. Only what is asked for is unpacked, and only in memory, so paths and sizes in them cannot do
//! any harm.

use std::io::Read;

use flate2::bufread::DeflateDecoder;

/// More files than this are something else.
const MAX_FILES: usize = 100_000;

pub struct Zip<'a> {
    bytes: &'a [u8],
    files: Vec<File>,
}

struct File {
    name: String,
    method: u16,
    encrypted: bool,
    compressed: usize,
    /// Where it starts.
    offset: usize,
}

const END: u32 = 0x0605_4b50;
const ENTRY: u32 = 0x0201_4b50;
const START: u32 = 0x0403_4b50;

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..)?.first_chunk()?;
    Some(u16::from_le_bytes(*bytes))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

fn size_at(bytes: &[u8], at: usize) -> Option<usize> {
    u32_at(bytes, at)?.try_into().ok()
}

impl<'a> Zip<'a> {
    /// Reads what is in it. Errors are messages for people.
    pub fn new(bytes: &'a [u8]) -> Result<Self, String> {
        let files = Self::list(bytes).ok_or("it is not a zip file, or only a part of one")?;
        Ok(Self { bytes, files })
    }

    fn list(bytes: &[u8]) -> Option<Vec<File>> {
        // There can be a comment after the end.
        let last = bytes.len().checked_sub(22)?;
        let first = last.saturating_sub(usize::from(u16::MAX));
        let end = (first..=last)
            .rev()
            .find(|at| u32_at(bytes, *at) == Some(END))?;
        let count = usize::from(u16_at(bytes, end + 10)?);
        let mut at = size_at(bytes, end + 16)?;
        let mut files = Vec::new();
        for _ in 0..count.min(MAX_FILES) {
            if u32_at(bytes, at)? != ENTRY {
                return None;
            }
            let length = |field: usize| Some(usize::from(u16_at(bytes, at + field)?));
            let name = bytes.get(at + 46..)?.get(..length(28)?)?;
            files.push(File {
                name: String::from_utf8_lossy(name).replace('\\', "/"),
                method: u16_at(bytes, at + 10)?,
                encrypted: u16_at(bytes, at + 8)? & 1 != 0,
                compressed: size_at(bytes, at + 20)?,
                offset: size_at(bytes, at + 42)?,
            });
            at += 46 + length(28)? + length(30)? + length(32)?;
        }
        Some(files)
    }

    /// The names of all files, with folders.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|file| file.name.as_str())
    }

    /// Unpacks a file, unless it is larger than `most`.
    pub fn read(&self, name: &str, most: usize) -> Result<Vec<u8>, String> {
        let file = self.files.iter().find(|file| file.name == name);
        let file = file.ok_or_else(|| format!("there is no {name} in it"))?;
        let damaged = || format!("{name} in it is damaged");
        if file.encrypted {
            return Err(format!("{name} in it is encrypted"));
        }
        let data = || {
            let start = self.bytes.get(file.offset..)?;
            if u32_at(start, 0)? != START {
                return None;
            }
            let names = usize::from(u16_at(start, 26)?) + usize::from(u16_at(start, 28)?);
            start.get(30 + names..)?.get(..file.compressed)
        };
        let data = data().ok_or_else(damaged)?;
        let mut content = Vec::new();
        let mut limited: Box<dyn Read> = match file.method {
            0 => Box::new(data),
            8 => Box::new(DeflateDecoder::new(data)),
            _ => return Err(format!("{name} in it is compressed in an unknown way")),
        };
        let mut limited = limited.by_ref().take(most as u64 + 1);
        limited.read_to_end(&mut content).map_err(|_| damaged())?;
        match content.len() > most {
            true => Err(format!("{name} in it is too large")),
            false => Ok(content),
        }
    }
}

/// Makes a zip file, for tests.
#[cfg(test)]
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write;
    let mut bytes = Vec::new();
    let mut list = Vec::new();
    for (i, (name, content)) in files.iter().enumerate() {
        // Both ways.
        let method = if i % 2 == 0 { 8u16 } else { 0 };
        let data = match method {
            0 => content.to_vec(),
            _ => {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
                encoder.write_all(content).unwrap();
                encoder.finish().unwrap()
            }
        };
        let offset = bytes.len() as u32;
        let mut common = Vec::new();
        common.extend([20, 0, 0, 0]);
        common.extend(method.to_le_bytes());
        common.extend([0; 8]);
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((content.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        bytes.extend(START.to_le_bytes());
        bytes.extend(&common);
        bytes.extend(name.as_bytes());
        bytes.extend(data);
        list.extend(ENTRY.to_le_bytes());
        list.extend([20, 0]);
        list.extend(&common);
        list.extend([0; 10]);
        list.extend(offset.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let start = bytes.len() as u32;
    bytes.extend(&list);
    bytes.extend(END.to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend((files.len() as u16).to_le_bytes());
    bytes.extend((files.len() as u16).to_le_bytes());
    bytes.extend((list.len() as u32).to_le_bytes());
    bytes.extend(start.to_le_bytes());
    bytes.extend([0, 0]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_unpacked() {
        let long = vec![b'x'; 100_000];
        let bytes = zip(&[("a.txt", &long), ("../b\\c.txt", b"hello")]);
        let file = Zip::new(&bytes).unwrap();
        assert_eq!(file.names().collect::<Vec<_>>(), ["a.txt", "../b/c.txt"]);
        assert_eq!(file.read("a.txt", 100_000).unwrap(), long);
        assert_eq!(file.read("../b/c.txt", 5).unwrap(), b"hello");
        // However small it seems to be.
        let error = file.read("a.txt", 99_999).unwrap_err();
        assert_eq!(error, "a.txt in it is too large");
        assert!(file.read("nope", 10).unwrap_err().contains("no nope"));
    }

    #[test]
    fn any_damage_is_survived() {
        let bytes = zip(&[("a.txt", b"hello hello hello"), ("b.txt", b"hello")]);
        for end in 0..bytes.len() {
            let _ = Zip::new(&bytes[..end]).map(|_| ());
        }
        for at in 0..bytes.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut bytes = bytes.clone();
                bytes[at] = value;
                let Ok(file) = Zip::new(&bytes) else { continue };
                let names: Vec<_> = file.names().map(str::to_owned).collect();
                for name in names {
                    let _ = file.read(&name, 1000);
                }
            }
        }
    }
}
