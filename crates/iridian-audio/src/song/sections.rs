//! The sections of a song, by bar, with a guess of what each is.
//!
//! Boundaries are where the bars before sound most unlike the bars after (Foote's novelty, over the
//! bars' notes, timbre and loudness), preferably every 4 or 8 bars, as phrases go. Sections that
//! sound alike are repeats. Which is a chorus, a verse and so on is guessed from how often each
//! repeats, how loud it is and where it is, so how sure the guess is goes with it.

use iridian_core::analysis::{BarLine, Section, SectionKind};

use super::spectrum::{FRAMES, MELS, Spectrum};

/// Bars on each side of a boundary that are compared.
const REACH: usize = 4;
/// The fewest bars in a section.
const SHORTEST: usize = 4;
/// Timbre: how loud groups of bands are.
const TIMBRE: usize = 16;

/// What a bar sounds like.
struct Bar {
    /// Which notes, normalised.
    notes: [f64; 12],
    /// How loud groups of bands are, in dB.
    timbre: [f64; TIMBRE],
    /// In dB.
    loudness: f64,
}

fn bars(spectrum: &Spectrum, loudness: &[f64], lines: &[BarLine], end: f64) -> Vec<Bar> {
    let frame = |time: f64| ((time * FRAMES).max(0.0) as usize).min(spectrum.mel.len());
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let until = lines.get(i + 1).map_or(end, |next| next.time);
            let (from, to) = (frame(line.time), frame(until).max(frame(line.time) + 1));
            let to = to.min(spectrum.mel.len()).max(from.min(spectrum.mel.len()));
            let count = (to - from).max(1) as f64;
            let mut notes = [0.0; 12];
            let mut timbre = [0.0; TIMBRE];
            let mut loud = 0.0;
            for t in from..to {
                for (n, c) in notes.iter_mut().zip(&spectrum.chroma[t]) {
                    *n += f64::from(*c);
                }
                for (b, power) in spectrum.mel[t].iter().enumerate() {
                    timbre[b * TIMBRE / MELS] += f64::from(*power);
                }
                loud += loudness.get(t).copied().unwrap_or(-80.0);
            }
            let norm = notes.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
            Bar {
                notes: notes.map(|x| x / norm),
                timbre: timbre.map(|x| 10.0 * (x / count).max(1e-10).log10()),
                loudness: loud / count,
            }
        })
        .collect()
}

/// Each bar as one vector, with each part scaled to be as varied as the others over the song.
fn features(bars: &[Bar]) -> Vec<Vec<f64>> {
    let mut rows: Vec<Vec<f64>> = bars
        .iter()
        .map(|bar| {
            let mut row = bar.notes.to_vec();
            row.extend(bar.timbre);
            row.push(bar.loudness);
            row
        })
        .collect();
    let width = rows.first().map_or(0, Vec::len);
    for column in 0..width {
        let n = rows.len() as f64;
        let mean = rows.iter().map(|r| r[column]).sum::<f64>() / n;
        let deviation = (rows.iter().map(|r| (r[column] - mean).powi(2)).sum::<f64>() / n)
            .sqrt()
            .max(1e-9);
        // Loudness counts as much as the notes or the timbre do.
        let weight = if column == width - 1 { 3.0 } else { 1.0 };
        for row in &mut rows {
            row[column] = weight * (row[column] - mean) / deviation;
        }
    }
    rows
}

fn cosine(a: &[f64], b: &[f64]) -> f64 {
    let dot: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
    dot / (norm(a) * norm(b))
}

/// How much the bars before each bar differ from those from it on.
fn novelty(similar: &[Vec<f64>]) -> Vec<f64> {
    let n = similar.len();
    (0..n)
        .map(|b| {
            let mut sum = 0.0;
            let mut weights = 0.0;
            for i in 1..=REACH {
                for j in 1..=REACH {
                    let (Some(before_i), Some(before_j)) = (b.checked_sub(i), b.checked_sub(j))
                    else {
                        continue;
                    };
                    let (after_i, after_j) = (b + i - 1, b + j - 1);
                    if after_i >= n || after_j >= n {
                        continue;
                    }
                    let taper = (-0.5 * ((i * i + j * j) as f64) / (REACH * REACH) as f64).exp();
                    // Alike on the same side, unlike across.
                    sum += taper
                        * (similar[before_i][before_j] + similar[after_i][after_j]
                            - similar[before_i][after_j]
                            - similar[after_i][before_j]);
                    weights += taper;
                }
            }
            if weights > 0.0 { sum / weights } else { 0.0 }
        })
        .collect()
}

/// The sections of a song whose bars are `lines`, which ends at `end`.
pub fn sections(
    spectrum: &Spectrum,
    loudness: &[f64],
    lines: &[BarLine],
    end: f64,
) -> Vec<Section> {
    let whole = || {
        vec![Section {
            at: Some(0.0),
            bar: None,
            kind: None,
            name: None,
            confidence: None,
        }]
    };
    if lines.len() < 2 * SHORTEST {
        return whole();
    }
    let bars = bars(spectrum, loudness, lines, end);
    let rows = features(&bars);
    let similar: Vec<Vec<f64>> = rows
        .iter()
        .map(|a| rows.iter().map(|b| cosine(a, b)).collect())
        .collect();
    let novelty = novelty(&similar);
    // Phrases start every 8 or 4 bars from the first.
    let phrase = |b: usize| match b {
        b if b % 8 == 0 => 1.0,
        b if b % 4 == 0 => 0.85,
        b if b % 2 == 0 => 0.6,
        _ => 0.4,
    };
    let weighted: Vec<f64> = novelty
        .iter()
        .enumerate()
        .map(|(b, n)| n * phrase(b))
        .collect();
    let typical = {
        let mut sorted = weighted.clone();
        sorted.sort_by(f64::total_cmp);
        sorted[(sorted.len() - 1) * 3 / 5]
    };
    let most = ((end / 12.0).ceil() as usize).max(2);
    let mut order: Vec<usize> = (SHORTEST..bars.len() - SHORTEST / 2).collect();
    order.sort_by(|a, b| weighted[*b].total_cmp(&weighted[*a]));
    let mut starts = vec![0];
    for b in order {
        if weighted[b] <= typical || starts.len() > most {
            break;
        }
        if starts.iter().all(|s: &usize| s.abs_diff(b) >= SHORTEST) {
            starts.push(b);
        }
    }
    starts.sort_unstable();
    let spans: Vec<(usize, usize)> = starts
        .iter()
        .enumerate()
        .map(|(i, s)| (*s, starts.get(i + 1).copied().unwrap_or(bars.len())))
        .collect();
    let kinds = guess(&spans, &similar, &bars);
    spans
        .iter()
        .zip(kinds)
        .map(|((start, _), (kind, confidence))| {
            let first = *start == 0;
            Section {
                // The first section starts with the song, before the first bar if there is a pickup.
                at: first.then_some(0.0),
                bar: (!first).then_some(lines[*start].bar as f64),
                kind: Some(kind),
                name: None,
                confidence: Some((confidence * 100.0).round() / 100.0),
            }
        })
        .collect()
}

/// What each section is, and how sure that is, from 0 to 1.
fn guess(spans: &[(usize, usize)], similar: &[Vec<f64>], bars: &[Bar]) -> Vec<(SectionKind, f64)> {
    let n = spans.len();
    // How alike two sections are: their bars side by side.
    let alike = |a: (usize, usize), b: (usize, usize)| -> f64 {
        let length = (a.1 - a.0).min(b.1 - b.0);
        (0..length).map(|k| similar[a.0 + k][b.0 + k]).sum::<f64>() / length as f64
    };
    // Groups of repeats: each section is in the group of the first one before it that it is like.
    let mut group: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in 0..i {
            if group[j] == j && alike(spans[i], spans[j]) > 0.5 {
                group[i] = j;
                break;
            }
        }
    }
    let repeats = |i: usize| group.iter().filter(|g| **g == group[i]).count();
    let loudness: Vec<f64> = spans
        .iter()
        .map(|(from, to)| {
            bars[*from..*to].iter().map(|b| b.loudness).sum::<f64>() / (to - from) as f64
        })
        .collect();
    let (quietest, loudest) = loudness
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), l| (lo.min(*l), hi.max(*l)));
    let energy: Vec<f64> = loudness
        .iter()
        .map(|l| (l - quietest) / (loudest - quietest).max(1.0))
        .collect();
    // How much louder the end of a section is than its start.
    let rising = |i: usize| {
        let (from, to) = spans[i];
        let half = (to - from) / 2;
        let mean = |r: std::ops::Range<usize>| {
            bars[r.clone()].iter().map(|b| b.loudness).sum::<f64>() / r.len().max(1) as f64
        };
        mean(from + half..to) - mean(from..from + half.max(1))
    };
    // The chorus: the loudest group that repeats.
    let chorus_group = (0..n)
        .filter(|i| repeats(*i) >= 2)
        .max_by(|a, b| {
            let mean = |g: usize| {
                let members: Vec<f64> = (0..n)
                    .filter(|i| group[*i] == g)
                    .map(|i| energy[i])
                    .collect();
                members.iter().sum::<f64>() / members.len() as f64
            };
            mean(group[*a]).total_cmp(&mean(group[*b]))
        })
        .map(|i| group[i]);
    (0..n)
        .map(|i| {
            let (from, to) = spans[i];
            let length = to - from;
            let next_is_chorus = i + 1 < n && Some(group[i + 1]) == chorus_group;
            if Some(group[i]) == chorus_group && energy[i] >= 0.5 {
                (SectionKind::Chorus, 0.5 + 0.4 * energy[i])
            } else if i == 0 {
                (SectionKind::Intro, 0.8 - 0.4 * energy[i])
            } else if i == n - 1 && (energy[i] < 0.6 || rising(i) < -3.0) {
                (SectionKind::Outro, 0.7)
            } else if next_is_chorus && length <= 8 && rising(i) > 3.0 {
                (SectionKind::Build, 0.5)
            } else if next_is_chorus && length <= 8 {
                (SectionKind::PreChorus, 0.45)
            } else if i > 0 && i < n - 1 && energy[i] < 0.35 && energy[i - 1] > 0.6 {
                (SectionKind::Breakdown, 0.45)
            } else if repeats(i) == 1 && i > n / 2 && i < n - 1 {
                (SectionKind::Bridge, 0.35)
            } else {
                (SectionKind::Verse, if repeats(i) >= 2 { 0.5 } else { 0.3 })
            }
        })
        .collect()
}
