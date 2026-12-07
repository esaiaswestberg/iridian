//! Audio files of all kinds. chirp.mp3 has been made from the sound below.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use iridian_audio::{
    file::{AudioFile, Resampled},
    wav,
};

/// A sound that gets higher, so that every part of it is different.
fn chirp(time: f64) -> f32 {
    let phase = 300.0 * time + 200.0 * time * time;
    (0.5 * (std::f64::consts::TAU * phase).sin()) as f32
}

fn wav(folder: &Path, rate: u32) -> PathBuf {
    let path = folder.join("chirp.wav");
    let samples: Vec<_> = (0..rate * 4)
        .map(|i| [chirp(f64::from(i) / f64::from(rate)); 2])
        .collect();
    wav::write(&path, rate, &samples).unwrap();
    path
}

/// Converts a file with what comes with macOS.
fn convert(path: &Path, name: &str, options: &[&str]) -> PathBuf {
    let to = path.with_file_name(name);
    let mut command = Command::new("/usr/bin/afconvert");
    let status = command.args(options).arg(path).arg(&to).status().unwrap();
    assert!(status.success());
    to
}

/// Reads it here and there, also backwards.
fn check(path: &Path, error: f32) {
    let mut file = AudioFile::open(path).unwrap();
    let rate = file.rate();
    for start in [0.0, 0.1, 0.101, 3.0, 2.9, 1.0, 1.02, 0.0] {
        let first = (start * rate) as u64;
        let samples = file.read(first..first + 4000);
        assert_eq!(samples.len(), 4000);
        for (i, [left, right]) in samples.iter().enumerate() {
            let right_one = chirp((first + i as u64) as f64 / rate);
            let off = (left - right_one).abs().max((right - right_one).abs());
            assert!(off < error, "{path:?} at {start} s + {i}: {off}");
        }
    }
    assert!(file.read(50_000_000..50_001_000).is_empty());
    assert_eq!(file.read(1000..1010).len(), 10);
    let length = file.length().unwrap() as f64 / rate;
    assert!((3.9..4.1).contains(&length), "{length}");

    let mut resampled = Resampled::new(AudioFile::open(path).unwrap(), 48_000.0);
    for start in [0.0, 1.0, 2.0] {
        let first = (start * 48_000.0) as u64;
        let mut out = [[0.0; 2]; 1000];
        resampled.mix(first, &mut out);
        // There is nothing before the start to make the first samples of.
        for (i, [left, _]) in out.iter().enumerate().skip(40) {
            let off = (left - chirp((first + i as u64) as f64 / 48_000.0)).abs();
            assert!(off < error + 0.005, "{path:?} at {start} s + {i}: {off}");
        }
    }
}

#[test]
fn wav_aiff_and_flac_are_exact() {
    let folder = tempfile::tempdir().unwrap();
    for rate in [44_100, 48_000, 96_000] {
        let path = wav(folder.path(), rate);
        check(&path, 1e-4);
        check(
            &convert(&path, "24.wav", &["-f", "WAVE", "-d", "LEI24"]),
            1e-4,
        );
        check(
            &convert(&path, "x.aiff", &["-f", "AIFF", "-d", "BEI16"]),
            1e-4,
        );
        check(
            &convert(&path, "x.flac", &["-f", "flac", "-d", "flac"]),
            1e-4,
        );
    }
}

#[test]
fn mp3_is_on_time() {
    // Not even one sample off, which would be 0.1.
    check(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chirp.mp3"),
        0.03,
    );
}

#[test]
fn other_files_are_errors() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("song.wav");
    let error = || AudioFile::open(&path).err().unwrap();
    assert!(error().contains("No such file"), "{}", error());
    std::fs::write(&path, "This is not music".repeat(1000)).unwrap();
    assert!(
        error().contains("not a WAV, AIFF, MP3 or FLAC"),
        "{}",
        error()
    );
}
