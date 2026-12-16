//! Analyses a song with the analyser that Iridian has built in, and prints the analysis.
//!
//! cargo run --release -p iridian-audio --example analyse -- assets/song.wav > song.analysis.json

use std::{path::PathBuf, time::Instant};

fn main() {
    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("Give the path of an audio file");
        std::process::exit(2);
    };
    let started = Instant::now();
    let mut last = None;
    let mut progress = |stage: iridian_audio::song::Stage, _: f64| {
        if last != Some(stage) {
            eprintln!(
                "{:5.1} s  {}",
                started.elapsed().as_secs_f64(),
                stage.describe()
            );
            last = Some(stage);
        }
    };
    match iridian_audio::song::analyse_file(&path, &mut progress) {
        Ok(analysis) => {
            eprintln!("{:5.1} s  Done", started.elapsed().as_secs_f64());
            println!(
                "{}",
                serde_json::to_string_pretty(&analysis).expect("it can be written")
            );
        }
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            std::process::exit(1);
        }
    }
}
