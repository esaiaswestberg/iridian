//! Finds the levels of emitters that come closest to a colour.

use crate::{Emitter, EmitterKind, Physical};

/// A colour in CIE 1931 XYZ.
pub type Xyz = [f64; 3];

/// The most emitters that can be mixed.
const MOST: usize = EmitterKind::ALL.len();

/// Prefers several emitters at a low level over one at a high level, where that makes no difference
/// to the colour. This lets the light be brighter.
const SPREAD: f64 = 1e-4;

/// The light of emitters and colours.
pub struct Emission;

impl Emission {
    /// The light of each emitter at full. Nothing if the colour of any of them is not known.
    pub fn of_all(emitters: &[EmitterKind], physical: &Physical) -> Option<Vec<Xyz>> {
        let known = emitters.iter().map(|kind| {
            let emitter = physical.emitters.get(kind);
            let xy = emitter.and_then(chromaticity).or(match kind {
                // Daylight and a halogen lamp.
                EmitterKind::White | EmitterKind::CoolWhite => Some([0.3127, 0.329]),
                EmitterKind::WarmWhite => Some([0.4369, 0.4041]),
                _ => None,
            })?;
            Some((xy, emitter.and_then(|e| e.luminance)))
        });
        let known: Option<Vec<_>> = known.collect();
        let known = known.filter(|known| !known.is_empty())?;
        let comparable = known.iter().all(|(_, luminance)| luminance.is_some());
        let emission = known.iter().map(|([x, y], luminance)| {
            let scale = match luminance {
                Some(luminance) if comparable => luminance / y,
                // Otherwise all have about the same power.
                _ => 1.0,
            };
            [x, y, &(1.0 - x - y)].map(|part| part * scale)
        });
        let emission: Vec<Xyz> = emission.collect();
        // So that the numbers do not depend on the unit of the luminance.
        let most = emission.iter().flatten().copied().fold(0.0, f64::max);
        Some(emission.iter().map(|e| e.map(|x| x / most)).collect())
    }

    /// From linear sRGB.
    pub fn of_color([r, g, b]: [f64; 3]) -> Xyz {
        [
            0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b,
            0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b,
            0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b,
        ]
    }
}

fn chromaticity(emitter: &Emitter) -> Option<[f64; 2]> {
    emitter.xy.or_else(|| {
        let [x, y, z] = observer(emitter.wavelength?);
        let sum = x + y + z;
        (sum > 1e-6).then(|| [x / sum, y / sum])
    })
}

/// The CIE 1931 standard observer, as fitted by Wyman, Sloan and Shirley in 2013.
fn observer(wavelength: f64) -> Xyz {
    let lobe = |center: f64, below: f64, above: f64| {
        let width = if wavelength < center { below } else { above };
        (-0.5 * ((wavelength - center) * width).powi(2)).exp()
    };
    [
        0.362 * lobe(442.0, 0.0624, 0.0374) + 1.056 * lobe(599.8, 0.0264, 0.0323)
            - 0.065 * lobe(501.1, 0.0490, 0.0382),
        0.821 * lobe(568.8, 0.0213, 0.0247) + 0.286 * lobe(530.9, 0.0613, 0.0322),
        1.217 * lobe(437.0, 0.0845, 0.0278) + 0.681 * lobe(459.0, 0.0385, 0.0725),
    ]
}

/// The amounts of each column, none of which is negative, whose sum is closest to the target.
///
/// This is the algorithm of Lawson and Hanson. It does not allocate, as it runs in every frame.
pub fn non_negative_least_squares(columns: &[Xyz], target: Xyz) -> [f64; MOST] {
    let count = columns.len().min(MOST);
    let dot = |a: &Xyz, b: &Xyz| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut normal = [[0.0; MOST]; MOST];
    let mut wanted = [0.0; MOST];
    for i in 0..count {
        for j in 0..count {
            normal[i][j] = dot(&columns[i], &columns[j]);
        }
        normal[i][i] += SPREAD;
        wanted[i] = dot(&columns[i], &target);
    }

    let mut x = [0.0; MOST];
    let mut used = [false; MOST];
    // It ends well before this, unless rounding makes it go around in circles.
    for _ in 0..3 * MOST {
        // Add the one that would help the most.
        let gain = |i: usize| wanted[i] - (0..count).map(|j| normal[i][j] * x[j]).sum::<f64>();
        let unused = (0..count).filter(|i| !used[*i]);
        let best = unused.max_by(|a, b| gain(*a).total_cmp(&gain(*b)));
        match best {
            Some(best) if gain(best) > 1e-9 => used[best] = true,
            _ => break,
        }
        // Remove those that would have to be negative.
        loop {
            let solution = solve(&normal, &wanted, &used, count);
            let negative = (0..count).filter(|i| used[*i] && solution[*i] <= 0.0);
            let step = negative.map(|i| x[i] / (x[i] - solution[i]));
            let step = step.filter(|step| step.is_finite()).min_by(f64::total_cmp);
            let Some(step) = step else {
                for i in 0..count {
                    x[i] = if used[i] { solution[i].max(0.0) } else { 0.0 };
                }
                break;
            };
            for i in (0..count).filter(|i| used[*i]) {
                x[i] += step * (solution[i] - x[i]);
            }
            for i in 0..count {
                if used[i] && x[i] <= 1e-12 {
                    (used[i], x[i]) = (false, 0.0);
                }
            }
        }
    }
    x
}

/// Solves the equations for the unknowns that are used. `matrix` is positive definite.
fn solve(
    matrix: &[[f64; MOST]; MOST],
    wanted: &[f64; MOST],
    used: &[bool; MOST],
    count: usize,
) -> [f64; MOST] {
    let (mut a, mut b) = (*matrix, *wanted);
    for i in (0..count).filter(|i| used[*i]) {
        for j in (i + 1..count).filter(|j| used[*j]) {
            let factor = a[j][i] / a[i][i];
            for k in i..count {
                a[j][k] -= factor * a[i][k];
            }
            b[j] -= factor * b[i];
        }
    }
    let mut x = [0.0; MOST];
    for i in (0..count).rev().filter(|i| used[*i]) {
        let known: f64 = (i + 1..count)
            .filter(|j| used[*j])
            .map(|j| a[i][j] * x[j])
            .sum();
        x[i] = (b[i] - known) / a[i][i];
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wavelengths_have_the_right_colour() {
        for (wavelength, [x, y]) in [
            (460.0, [0.144, 0.030]),
            (525.0, [0.115, 0.826]),
            (590.0, [0.575, 0.424]),
            (625.0, [0.701, 0.299]),
        ] {
            let emitter = Emitter {
                wavelength: Some(wavelength),
                xy: None,
                luminance: None,
            };
            let found = chromaticity(&emitter).unwrap();
            let close = (found[0] - x).abs() < 0.02 && (found[1] - y).abs() < 0.02;
            assert!(close, "{wavelength} nm is at {found:?}");
        }
    }

    #[test]
    fn solutions_are_exact_where_possible_and_never_negative() {
        let columns = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let solve = |target| non_negative_least_squares(&columns, target);
        let found = solve([0.5, 0.25, 1.0]);
        for (found, expected) in found.iter().zip([0.5, 0.25, 1.0]) {
            assert!((found - expected).abs() < 1e-3, "{found}");
        }
        assert_eq!(solve([0.5, -1.0, 0.0])[1..3], [0.0, 0.0]);
        assert_eq!(solve([0.0; 3]), [0.0; MOST]);
        // Two that are the same share the work.
        let found = non_negative_least_squares(&[[1.0; 3], [1.0; 3]], [1.0; 3]);
        assert!((found[0] - 0.5).abs() < 1e-3 && (found[1] - 0.5).abs() < 1e-3);
        assert_eq!(non_negative_least_squares(&[], [1.0; 3]), [0.0; MOST]);
    }
}
