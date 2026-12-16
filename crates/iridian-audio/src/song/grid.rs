//! The bars: where each part with a steady tempo starts, and the number of its first bar.
//!
//! From analyze.py of the first song that was programmed with an analysis. Between edits, where a bar
//! is cut short, each part is a straight line through its beats. The bars of a part start on the
//! beat that most downbeats fall on.

use iridian_core::analysis::TempoSegment;

use super::spectrum::median;

/// Beats in a bar. Other metres are not looked for yet.
pub const BEATS_PER_BAR: u32 = 4;

/// Parts of the beats between edits: where the gap to the next beat is a quarter longer or shorter
/// than the beats around it.
pub fn parts(beats: &[f64]) -> Vec<&[f64]> {
    let gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    let mut parts = Vec::new();
    let mut from = 0;
    for (i, gap) in gaps.iter().enumerate() {
        let around = &gaps[i.saturating_sub(8)..(i + 9).min(gaps.len())];
        let beat = median(around);
        if (gap - beat).abs() > 0.25 * beat {
            parts.push(&beats[from..=i]);
            from = i + 1;
        }
    }
    parts.push(&beats[from..]);
    parts
}

/// Parts of the beats between edits: where the gap to the next beat is off, or, as the tracker keeps
/// the tempo through an edit and comes back to the beat a few beats later, where 16 beats in a row are
/// off the line through those before.
pub fn pieces(beats: &[f64]) -> Vec<&[f64]> {
    parts(beats).into_iter().flat_map(offsets).collect()
}

fn offsets(part: &[f64]) -> Vec<&[f64]> {
    const RUN: usize = 16;
    if part.len() < 2 * RUN {
        return vec![part];
    }
    let (beat_length, first) = fit(part);
    let residuals: Vec<f64> = part
        .iter()
        .enumerate()
        .map(|(k, t)| t - (first + k as f64 * beat_length))
        .collect();
    // A run right after beats on the line, all off by about the same, once the tracker has come back
    // to the beat. Where little is heard, beats wander off the line instead, and where they are off
    // from the start, as in an intro without drums, they are left out of the line.
    let shifted = |i: usize| {
        let run = &residuals[i..i + RUN];
        let settled = &run[4..];
        let (low, high) = settled
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), r| (lo.min(*r), hi.max(*r)));
        let before = &residuals[i - RUN / 2..i];
        before.iter().all(|r| r.abs() <= 0.12 * beat_length)
            && run.iter().all(|r| r.abs() > 0.12 * beat_length)
            && high - low < 0.1 * beat_length
    };
    let start = (RUN / 2..=part.len() - RUN).find(|i| shifted(*i));
    match start {
        Some(i) => {
            let mut found = offsets(&part[..i]);
            found.extend(offsets(&part[i..]));
            found
        }
        None => vec![part],
    }
}

/// A part between edits, split at downbeats where its tempo has changed by more than 3%.
fn steady<'a>(part: &'a [f64], downbeats: &[f64]) -> Vec<&'a [f64]> {
    let gaps: Vec<f64> = part.windows(2).map(|w| w[1] - w[0]).collect();
    let local = |k: usize| median(&gaps[k.saturating_sub(4)..(k + 4).min(gaps.len())]);
    let is_downbeat = |t: f64| downbeats.iter().any(|d| (d - t).abs() < 0.07);
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut k = start + 8;
    while k + 8 < gaps.len() {
        let reference = median(&gaps[start..start + 8]);
        let changed = |k: usize| (local(k) - reference).abs() > 0.03 * reference;
        // Only a tempo that holds for 16 beats, not beats that waver where little is heard.
        let holds = k + 16 < gaps.len()
            && (k..k + 16).all(|i| changed(i) && (local(i) - local(k)).abs() < 0.02 * local(k));
        if holds {
            // The last downbeat before, or else where it changed.
            let split = (start + 8..=k)
                .rev()
                .find(|i| is_downbeat(part[*i]))
                .unwrap_or(k);
            pieces.push(&part[start..split]);
            start = split;
            k = start + 8;
        } else {
            k += 1;
        }
    }
    pieces.push(&part[start..]);
    pieces
}

/// The straight line through beats: the length of a beat, and where the first would be. Beats far
/// off the line are left out, and it is fitted again, as where little is heard the beats waver.
fn fit(part: &[f64]) -> (f64, f64) {
    let mut keep: Vec<bool> = vec![true; part.len()];
    let mut line = (0.0, part[0]);
    for _ in 0..3 {
        // np.polyfit(k, part, 1), of those kept.
        let points: Vec<(f64, f64)> = part
            .iter()
            .enumerate()
            .filter(|(k, _)| keep[*k])
            .map(|(k, t)| (k as f64, *t))
            .collect();
        let n = points.len() as f64;
        let mean_k = points.iter().map(|p| p.0).sum::<f64>() / n;
        let mean_t = points.iter().map(|p| p.1).sum::<f64>() / n;
        let (mut num, mut den) = (0.0, 0.0);
        for (k, t) in &points {
            num += (k - mean_k) * (t - mean_t);
            den += (k - mean_k).powi(2);
        }
        let beat_length = num / den;
        line = (beat_length, mean_t - beat_length * mean_k);
        let off =
            |k: usize| (part[k] - (line.1 + k as f64 * beat_length)).abs() > 0.2 * beat_length;
        let next: Vec<bool> = (0..part.len()).map(|k| !off(k)).collect();
        if next == keep || next.iter().filter(|k| **k).count() < 8 {
            break;
        }
        keep = next;
    }
    line
}

/// A part of the song with a steady tempo.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    /// Where its first bar starts.
    at: f64,
    bar_length: f64,
    /// Where its first beat is.
    first: f64,
    bar: i64,
}

/// The tempo segments of the song, from its beats and those of them that start bars. Parts between
/// edits with fewer than 8 beats are left out.
pub fn grid(beats: &[f64], downbeats: &[f64]) -> Vec<TempoSegment> {
    let per_bar = f64::from(BEATS_PER_BAR);
    let mut lines: Vec<Line> = Vec::new();
    let steady_parts = pieces(beats)
        .into_iter()
        .flat_map(|part| steady(part, downbeats));
    for part in steady_parts {
        if part.len() < 8 {
            continue;
        }
        let (beat_length, first) = fit(part);
        let mut counts = [0usize; BEATS_PER_BAR as usize];
        let last = part[part.len() - 1];
        for d in downbeats
            .iter()
            .filter(|d| part[0] - 0.1 <= **d && **d <= last + 0.1)
        {
            let x = ((d - first) / beat_length).round_ties_even();
            if (d - first - x * beat_length).abs() < 0.15 * beat_length {
                counts[(x as i64).rem_euclid(BEATS_PER_BAR.into()) as usize] += 1;
            }
        }
        let phase =
            (0..counts.len()).fold(0, |best, i| if counts[i] > counts[best] { i } else { best });
        let back = if phase > 0 {
            per_bar * beat_length
        } else {
            0.0
        };
        lines.push(Line {
            at: first + phase as f64 * beat_length - back,
            bar_length: per_bar * beat_length,
            first: part[0],
            bar: 1,
        });
    }
    for i in 0..lines.len() {
        if i == 0 {
            // Bar 1 is the first that starts with the audio or after it, as if the first tempo had
            // been there from the start, so that bars have the numbers that the music has.
            while lines[0].at < -0.1 {
                lines[0].at += lines[0].bar_length;
            }
            while lines[0].at - lines[0].bar_length >= -0.1 {
                lines[0].at -= lines[0].bar_length;
            }
            lines[0].at = lines[0].at.max(0.0);
        } else {
            let before = lines[i - 1].clone();
            let bars = ((lines[i].at - before.at) / before.bar_length - 0.02).ceil() as i64;
            lines[i].bar = before.bar + bars;
        }
    }
    lines
        .into_iter()
        .map(|line| TempoSegment {
            at: round(line.at),
            bpm: round(60.0 * per_bar / line.bar_length),
            bar: line.bar,
            beats_per_bar: BEATS_PER_BAR,
        })
        .collect()
}

/// To a millisecond, which is as exact as it is.
pub fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beats(parts: &[(f64, f64, usize)]) -> Vec<f64> {
        parts
            .iter()
            .flat_map(|(at, bpm, count)| (0..*count).map(move |k| at + k as f64 * 60.0 / bpm))
            .collect()
    }

    #[test]
    fn bars_start_on_downbeats_and_count_on_after_an_edit() {
        // A beat before bar 1, and a bar cut short to two beats after 8 bars.
        let mut all = beats(&[(1.0, 120.0, 33)]);
        let after = all.last().unwrap() + 0.5 * 3.0;
        all.extend(beats(&[(after, 120.0, 32)]));
        let downbeats: Vec<f64> = all.iter().skip(1).step_by(4).take(8).copied().collect();
        let mut downbeats = downbeats;
        downbeats.extend(all[33..].iter().step_by(4));
        let grid = grid(&all, &downbeats);
        assert_eq!(grid.len(), 2, "{grid:?}");
        assert_eq!(grid[0].at, 1.5);
        assert_eq!(grid[0].bpm, 120.0);
        assert_eq!(grid[0].bar, 1);
        // Bar 9 is a half bar, and bar 10 starts after the edit.
        assert_eq!(grid[1].at, after);
        assert_eq!(grid[1].bar, 10);
    }

    #[test]
    fn a_change_of_tempo_is_not_an_edit() {
        let mut all = beats(&[(0.0, 100.0, 40)]);
        let mut at = *all.last().unwrap();
        // Faster over 8 beats, to 120 BPM.
        for k in 1..=48 {
            at += 0.6 / (1.0 + 0.2 * (f64::from(k) / 8.0).min(1.0));
            all.push(at);
        }
        assert_eq!(parts(&all).len(), 1);
        let downbeats: Vec<f64> = all.iter().step_by(4).copied().collect();
        let grid = grid(&all, &downbeats);
        assert!(grid.len() >= 2, "{grid:?}");
        assert!((grid[0].bpm - 100.0).abs() < 0.5, "{grid:?}");
        assert!((grid.last().unwrap().bpm - 120.0).abs() < 0.5, "{grid:?}");
        assert_eq!(grid[0].bar, 1);
        // The bars count on, each segment starting at a downbeat, or near one, during the ramp.
        for segment in &grid[1..] {
            let k = all
                .iter()
                .position(|t| (t - segment.at).abs() < 0.06)
                .unwrap();
            assert_eq!(k % 4, 0, "{grid:?}");
            assert_eq!(segment.bar, 1 + k as i64 / 4, "{grid:?}");
        }
    }
}
