//! Analyses songs: their beats, bars, sections, how loud they are and when there are hits. This is
//! the analyser that Iridian has built in. See docs/guide/timeline.md for the file it makes.
//!
//! It works for any music, without knowing about genres, and needs nothing but the audio. A provider
//! that separates stems with neural networks does better, and can be used instead (ADR-0028).

mod beats;
mod grid;
mod hits;
mod sections;
mod spectrum;

use std::{collections::BTreeMap, path::Path};

use iridian_core::analysis::{Analysis, Curve, Levels, Provider, VERSION};

use crate::file::{AudioFile, Resampled, Stereo};
use spectrum::{FRAMES, RATE, Spectrum};

/// What the analyser is doing, for showing progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Reading,
    Listening,
    Beats,
    Sections,
    Hits,
}

impl Stage {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Reading => "Reading the audio",
            Self::Listening => "Listening",
            Self::Beats => "Finding beats and bars",
            Self::Sections => "Finding sections",
            Self::Hits => "Finding hits and levels",
        }
    }

    /// How far through the whole analysis it is when this starts, and when it ends, from 0 to 1.
    fn span(self) -> (f64, f64) {
        match self {
            Self::Reading => (0.0, 0.2),
            Self::Listening => (0.2, 0.6),
            Self::Beats => (0.6, 0.8),
            Self::Sections => (0.8, 0.9),
            Self::Hits => (0.9, 1.0),
        }
    }
}

/// Is told what is being done, and how far the whole analysis is, from 0 to 1.
pub type Progress<'a> = &'a mut dyn FnMut(Stage, f64);

/// Analyses an audio file.
pub fn analyse_file(path: &Path, progress: Progress) -> Result<Analysis, String> {
    let samples = read(path, &mut |part| report(progress, Stage::Reading, part))?;
    Ok(analyse(&samples, progress))
}

/// The file as one channel at the rate that songs are analysed at.
fn read(path: &Path, progress: &mut dyn FnMut(f64)) -> Result<Vec<f32>, String> {
    let file = AudioFile::open(path)?;
    let expected = file.length().map(|n| n as f64 * RATE / file.rate());
    let mut file = Resampled::new(file, RATE);
    let mut samples = Vec::new();
    let mut block = vec![[0.0; 2]; 1 << 16];
    loop {
        let from = samples.len() as u64;
        if file.length().is_some_and(|length| from >= length) {
            break;
        }
        block.fill([0.0; 2]);
        file.mix(from, &mut block);
        let take = file.length().map_or(block.len(), |length| {
            (length - from).min(block.len() as u64) as usize
        });
        samples.extend(block[..take].iter().map(|[l, r]: &Stereo| (l + r) / 2.0));
        if let Some(expected) = expected {
            progress((samples.len() as f64 / expected).min(1.0));
        }
        // A file whose length is not known until it ends, which it has if all of this is silent.
        if take == block.len() && file.length().is_none() && block.iter().all(|s| *s == [0.0; 2]) {
            break;
        }
    }
    if samples.is_empty() {
        return Err("there is no sound in it".into());
    }
    Ok(samples)
}

fn report(progress: Progress, stage: Stage, part: f64) {
    let (from, to) = stage.span();
    progress(stage, from + (to - from) * part);
}

/// Analyses one channel of audio at 44.1 kHz.
pub fn analyse(samples: &[f32], progress: Progress) -> Analysis {
    let duration = samples.len() as f64 / RATE;
    let spectrum = Spectrum::new(samples, &mut |part| {
        report(progress, Stage::Listening, part)
    });
    report(progress, Stage::Beats, 0.0);
    let onsets = beats::onsets(&spectrum);
    let seconds =
        |frames: Vec<usize>| -> Vec<f64> { frames.iter().map(|t| *t as f64 / FRAMES).collect() };
    let beats = match beats::periods(&onsets) {
        Some(mut periods) => {
            let mut found = beats::track(&onsets, &periods);
            if beats::too_fast(&seconds(found.clone()), &spectrum) {
                periods.iter_mut().for_each(|p| *p *= 2.0);
                found = beats::track(&onsets, &periods);
            }
            // Again, along the tempo of the beats it found.
            if let Some(periods) = beats::refine(&found, onsets.len()) {
                found = beats::track(&onsets, &periods);
            }
            seconds(found)
        }
        None => Vec::new(),
    };
    let mut downbeats = Vec::new();
    for part in grid::pieces(&beats) {
        let phase = beats::downbeat_phase(part, &spectrum);
        downbeats.extend(
            part.iter()
                .skip(phase)
                .step_by(grid::BEATS_PER_BAR as usize),
        );
    }
    let tempo = grid::grid(&beats, &downbeats);
    let mut analysis = Analysis {
        schema: None,
        version: VERSION,
        duration: Some(grid::round(duration)),
        audio: None,
        provider: Some(Provider {
            name: "iridian".into(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        }),
        tempo,
        beats: beats.iter().map(|t| grid::round(*t)).collect(),
        downbeats: downbeats.iter().map(|t| grid::round(*t)).collect(),
        sections: Vec::new(),
        levels: None,
        hits: BTreeMap::new(),
        other: BTreeMap::new(),
    };
    report(progress, Stage::Sections, 0.0);
    let loudness = hits::loudness(samples);
    let lines = analysis.bars(duration);
    analysis.sections = sections::sections(&spectrum, &loudness, &lines, duration);
    report(progress, Stage::Hits, 0.0);
    let found = |band, sensitivity, gap, dies| {
        hits::hits(&spectrum, &loudness, band, sensitivity, gap, dies)
    };
    let kicks = found([30.0, 120.0], 0.35, 0.09, Some(hits::DIES_AWAY));
    // Snares on the second and fourth beats of bars, as most are.
    let snares = found([1200.0, 5000.0], 0.3, 0.09, None)
        .into_iter()
        .filter(|t| on_backbeat(&analysis, *t))
        .collect();
    let hats = found([7000.0, 16_000.0], 0.3, 0.05, None);
    let section_starts: Vec<f64> = analysis
        .sections()
        .iter()
        .skip(1)
        .map(|s| s.start)
        .collect();
    let mut all = vec![
        ("kick", kicks),
        ("snare", snares),
        ("hat", hats),
        ("accent", hits::accents(&onsets, &loudness)),
        ("riser", hits::risers(&spectrum, &section_starts)),
        ("silence", hits::silences(&loudness)),
    ];
    for (_, times) in &mut all {
        times.iter_mut().for_each(|t| *t = grid::round(*t));
    }
    analysis.hits = all
        .into_iter()
        .map(|(name, times)| (name.into(), times))
        .collect();
    let mix = hits::level(samples);
    let length = mix.len();
    let curve = |values: Vec<f64>| Curve::encode(&values);
    let curves = [
        ("mix", mix),
        ("low", hits::band_level(&spectrum, 20.0, 250.0, length)),
        ("mid", hits::band_level(&spectrum, 250.0, 4000.0, length)),
        (
            "high",
            hits::band_level(&spectrum, 4000.0, 16_000.0, length),
        ),
    ];
    analysis.levels = Some(Levels {
        rate: hits::LEVELS,
        curves: curves
            .into_iter()
            .map(|(n, v)| (n.into(), curve(v)))
            .collect(),
    });
    progress(Stage::Hits, 1.0);
    analysis
}

/// Whether a time is on the second or fourth beat of a bar.
fn on_backbeat(analysis: &Analysis, time: f64) -> bool {
    let Some(segment) = analysis
        .tempo
        .iter()
        .rfind(|s| s.at <= time + 0.1)
        .or(analysis.tempo.first())
    else {
        return false;
    };
    let beat = 60.0 / segment.bpm;
    let place = (time - segment.at) / beat;
    let near = place.round_ties_even();
    (place - near).abs() * beat < 0.07 && (near as i64).rem_euclid(2) == 1
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The song of examples/timecoded-show, which scripts/example-song.py made: 32 bars at 120 BPM
    /// from the start, in four parts of 8 bars, with kicks in the second and third.
    #[test]
    fn the_example_song_is_analysed() {
        let song = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/timecoded-show/assets/song.flac");
        let mut stages = Vec::new();
        let analysis = analyse_file(&song, &mut |stage, part| stages.push((stage, part))).unwrap();
        assert!(stages.windows(2).all(|w| w[0].1 <= w[1].1), "{stages:?}");
        assert_eq!(stages.last().unwrap().1, 1.0);
        assert_eq!(analysis.duration, Some(64.0));
        assert!(analysis.check().is_ok());

        let tempo = &analysis.tempo[0];
        assert!((tempo.bpm - 120.0).abs() < 0.5, "{:?}", analysis.tempo);
        // Bar 1 starts with the song. The pad fades in, so the first beats may not be heard.
        let first = tempo.at;
        assert!(
            first.rem_euclid(2.0) < 0.05 || first.rem_euclid(2.0) > 1.95,
            "{:?}",
            analysis.tempo
        );
        let bar_at = |time: f64| (time / 2.0).round() as i64 + 1;
        assert_eq!(bar_at(first), tempo.bar, "{:?}", analysis.tempo);

        // Where the kicks come in and the lead starts are boundaries.
        let starts: Vec<f64> = analysis.sections().iter().map(|s| s.start).collect();
        for part in [9, 17] {
            let time = f64::from(part - 1) * 2.0;
            assert!(
                starts.iter().any(|s| (s - time).abs() < 0.1),
                "bar {part}: {starts:?}"
            );
        }
        // Kicks aren't checked here: the pad's three tones in the band of kicks beat against each
        // other, which hides them. See hits::tests.
        let names: Vec<&str> = analysis.hits.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            ["accent", "hat", "kick", "riser", "silence", "snare"]
        );
        let levels = analysis.levels.unwrap();
        assert_eq!(levels.rate, 25.0);
        assert_eq!(levels.curves.len(), 4);
        assert_eq!(levels.curves["mix"].values().len(), 64 * 25 + 1);
    }
}
