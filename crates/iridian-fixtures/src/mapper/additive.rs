//! Mixes colours from emitters, such as red, green, blue and white LEDs.

use serde::{Deserialize, Serialize};

use super::solve::{Emission, Xyz, non_negative_least_squares};
use crate::{Color, EmitterKind, EmitterLevels, Physical};

/// How white emitters are used, if there are coloured ones too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhiteStrategy {
    /// They replace the white part of a colour.
    #[default]
    Extract,
    /// They add to the white part of a colour, which makes it brighter and paler.
    Add,
    /// Only if their level is set explicitly.
    Off,
}

/// How much of red, green and blue an emitter can stand in for.
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const WARM_WHITE: [f32; 3] = [1.0, 0.48, 0.16];
const AMBER: [f32; 3] = [1.0, 0.4, 0.0];
const LIME: [f32; 3] = [0.6, 1.0, 0.0];
/// What little of it can be seen.
const UV: [f32; 3] = [0.1, 0.0, 0.4];

/// The levels of each kind of emitter.
pub type Levels = [f32; EmitterKind::ALL.len()];

#[derive(Clone, Debug, PartialEq)]
pub struct Additive {
    emitters: Vec<EmitterKind>,
    white: WhiteStrategy,
    /// The exact colours of the emitters that make up colours, if known.
    exact: Option<Vec<(EmitterKind, Xyz)>>,
}

impl Additive {
    pub fn new(mut emitters: Vec<EmitterKind>, physical: &Physical, white: WhiteStrategy) -> Self {
        emitters.sort();
        emitters.dedup();
        let coloured = emitters
            .iter()
            .any(|e| !e.is_white() && *e != EmitterKind::Uv);
        let used = emitters.iter().copied().filter(|emitter| match emitter {
            EmitterKind::Uv => false,
            // If there is nothing but white, then that is what there is to use.
            emitter => !emitter.is_white() || !coloured || white == WhiteStrategy::Extract,
        });
        let used: Vec<_> = used.collect();
        let exact = Emission::of_all(&used, physical);
        Self {
            exact: exact.map(|all| used.into_iter().zip(all).collect()),
            white: if coloured {
                white
            } else {
                WhiteStrategy::Extract
            },
            emitters,
        }
    }

    /// Whether it can make other colours than white.
    pub fn is_coloured(&self) -> bool {
        let coloured = |e: &EmitterKind| !e.is_white() && *e != EmitterKind::Uv;
        self.emitters.iter().any(coloured)
    }

    /// The levels that make up a colour.
    pub fn levels(&self, color: &Color) -> Levels {
        let mut levels = match &self.exact {
            Some(exact) => self.solve(exact, color),
            None => self.extract(color),
        };
        if self.white == WhiteStrategy::Add {
            for emitter in self.emitters.iter().filter(|e| e.is_white()) {
                let part = if *emitter == EmitterKind::WarmWhite {
                    WARM_WHITE
                } else {
                    WHITE
                };
                levels[*emitter as usize] = share(&color.rgb, &part);
            }
        }
        for emitter in &self.emitters {
            if let Some(level) = color.emitters.get(*emitter) {
                levels[*emitter as usize] = level;
            }
        }
        levels
    }

    /// The light that those levels make, in red, green and blue.
    pub fn light(&self, color: &Color) -> [f32; 3] {
        // Solving is meant to get it right.
        if self.exact.is_some() && color.emitters == EmitterLevels::default() {
            return color.rgb.map(|part| part.clamp(0.0, 1.0));
        }
        self.sum(&self.levels(color))
            .map(|part| part.clamp(0.0, 1.0))
    }

    /// The light that some levels make. It can be brighter than 1.
    pub fn sum(&self, levels: &Levels) -> [f32; 3] {
        let mut rgb = [0.0; 3];
        for emitter in &self.emitters {
            let part = match emitter {
                EmitterKind::Red => [1.0, 0.0, 0.0],
                EmitterKind::Green => [0.0, 1.0, 0.0],
                EmitterKind::Blue => [0.0, 0.0, 1.0],
                EmitterKind::White | EmitterKind::CoolWhite => WHITE,
                EmitterKind::WarmWhite => WARM_WHITE,
                EmitterKind::Amber => AMBER,
                EmitterKind::Lime => LIME,
                EmitterKind::Uv => UV,
            };
            for (sum, part) in rgb.iter_mut().zip(part) {
                *sum += levels[*emitter as usize] * part;
            }
        }
        rgb
    }

    /// Takes the parts of a colour that other emitters can make away from red, green and blue.
    fn extract(&self, color: &Color) -> Levels {
        let mut levels = Levels::default();
        let mut rest = color.rgb.map(|part| part.clamp(0.0, 1.0));
        for (emitter, part) in [
            (EmitterKind::White, &WHITE),
            (EmitterKind::CoolWhite, &WHITE),
            (EmitterKind::WarmWhite, &WARM_WHITE),
            (EmitterKind::Lime, &LIME),
            (EmitterKind::Amber, &AMBER),
        ] {
            let used = !emitter.is_white() || self.white == WhiteStrategy::Extract;
            let free = color.emitters.get(emitter).is_none();
            if used && free && self.emitters.contains(&emitter) {
                let amount = share(&rest, part);
                for (rest, part) in rest.iter_mut().zip(part) {
                    *rest = (*rest - amount * part).max(0.0);
                }
                levels[emitter as usize] = amount;
            }
        }
        for (emitter, rest) in [EmitterKind::Red, EmitterKind::Green, EmitterKind::Blue]
            .into_iter()
            .zip(rest)
        {
            levels[emitter as usize] = rest;
        }
        levels
    }

    /// Finds the levels that come closest to a colour, and makes them as bright as it is.
    fn solve(&self, exact: &[(EmitterKind, Xyz)], color: &Color) -> Levels {
        let free = exact
            .iter()
            .filter(|(e, _)| color.emitters.get(*e).is_none());
        let mut kinds = [EmitterKind::Red; EmitterKind::ALL.len()];
        let mut columns = [Xyz::default(); EmitterKind::ALL.len()];
        let mut count = 0;
        for (kind, xyz) in free {
            (kinds[count], columns[count]) = (*kind, *xyz);
            count += 1;
        }
        let target = Emission::of_color(color.rgb.map(f64::from));
        let solved = non_negative_least_squares(&columns[..count], target);
        let brightest = solved[..count].iter().copied().fold(0.0, f64::max);
        let mut levels = Levels::default();
        if brightest > 0.0 {
            let scale = f64::from(color.max().min(1.0)) / brightest;
            for (kind, level) in kinds.iter().zip(solved).take(count) {
                levels[*kind as usize] = (level * scale) as f32;
            }
        }
        levels
    }
}

/// How much of a part there is in a colour.
fn share(rgb: &[f32; 3], part: &[f32; 3]) -> f32 {
    let amounts = rgb.iter().zip(part).filter(|(_, part)| **part > 0.0);
    amounts.map(|(rgb, part)| rgb / part).fold(1.0, f32::min)
}
