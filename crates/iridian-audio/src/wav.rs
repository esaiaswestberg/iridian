//! Makes WAV files, for tests.

use std::{fs, io, path::Path};

use crate::file::Stereo;

/// Writes 16-bit samples.
pub fn write(path: &Path, rate: u32, samples: &[Stereo]) -> io::Result<()> {
    let size = samples.len() as u32 * 4;
    let mut file = Vec::with_capacity(size as usize + 44);
    let mut put = |bytes: &[u8]| file.extend_from_slice(bytes);
    put(b"RIFF");
    put(&(size + 36).to_le_bytes());
    put(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    put(&rate.to_le_bytes());
    put(&(rate * 4).to_le_bytes());
    put(b"\x04\0\x10\0data");
    put(&size.to_le_bytes());
    for value in samples.iter().flatten() {
        put(&((value * 32_767.0) as i16).to_le_bytes());
    }
    fs::write(path, file)
}
