//! The schema of fixture definitions. See docs/architecture/fixture-model.md.
//!
//! The TypeScript side of it is in packages/sdk/src/definition.ts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{AttributePath, DefinitionError, EmitterKind, validate};

/// A type of fixture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FixtureDefinition {
    pub name: String,
    pub manufacturer: String,
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "Physical::is_empty")]
    pub physical: Physical,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wheels: BTreeMap<String, Vec<WheelSlot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<CellLayout>,
    /// The channels of each mode, in order.
    pub modes: BTreeMap<String, Vec<ChannelSpec>>,
}

impl FixtureDefinition {
    /// Reads a definition and checks that it makes sense.
    pub fn from_json(json: &str) -> Result<Self, DefinitionError> {
        validate::parse(json)
    }
}

impl ChannelSpec {
    /// The names of its ranges, without repeats. Values refer to them by their position.
    pub fn names(&self) -> Vec<&str> {
        range_names(&self.ranges)
    }
}

pub(crate) fn range_names(ranges: &[ChannelRange]) -> Vec<&str> {
    let mut names = Vec::new();
    for range in ranges {
        if let Some(RangeValue::Name(name)) = &range.value
            && !names.contains(&name.as_str())
        {
            names.push(name.as_str());
        }
    }
    names
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    Par,
    MovingHead,
    Scanner,
    Bar,
    Strobe,
    Blinder,
    Hazer,
    Smoke,
    Dimmer,
    #[default]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Physical {
    /// Width, height and depth, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<[f64; 3]>,
    /// In kilograms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// In degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_angle: Option<BeamAngle>,
    /// How far it can pan from one end to the other, in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pan_range: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt_range: Option<f64>,
    /// The exact colours of its light sources.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub emitters: BTreeMap<EmitterKind, Emitter>,
    /// The path of a glTF model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Physical {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// How far it can pan from one end to the other, in degrees, or how far fixtures usually can.
    pub fn pan_range(&self) -> f64 {
        self.pan_range.unwrap_or(540.0)
    }

    pub fn tilt_range(&self) -> f64 {
        self.tilt_range.unwrap_or(270.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BeamAngle {
    Fixed(f64),
    /// From the narrowest to the widest.
    Zoom([f64; 2]),
}

/// The colour of a light source, as a wavelength or as CIE 1931 chromaticity.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Emitter {
    /// The dominant wavelength, in nanometres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wavelength: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xy: Option<[f64; 2]>,
    /// How bright it is at full, compared with the fixture's other emitters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub luminance: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WheelSlot {
    pub name: String,
    /// The colour of the light that passes through it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<HexColor>,
}

/// A colour written as `#ff8800`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HexColor(pub [u8; 3]);

impl From<HexColor> for String {
    fn from(HexColor([r, g, b]): HexColor) -> Self {
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

impl TryFrom<String> for HexColor {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let number = text
            .strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok());
        let [_, r, g, b] = number
            .ok_or_else(|| format!("expected a colour such as '#ff8800', not '{text}'"))?
            .to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

/// Where the cells of a multi-cell fixture are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "expected { columns, rows, spacing } or { positions }"
)]
pub enum CellLayout {
    /// A grid around the fixture's centre, counted from left to right and then from top to bottom.
    #[serde(rename_all = "camelCase")]
    Grid {
        columns: u32,
        #[serde(default = "one")]
        rows: u32,
        /// Metres between the centres of neighbouring cells.
        spacing: f64,
    },
    /// In metres from the fixture's centre.
    Positions { positions: Vec<[f64; 3]> },
}

fn one() -> u32 {
    1
}

impl CellLayout {
    /// How many cells there are.
    pub fn count(&self) -> usize {
        match self {
            Self::Grid { columns, rows, .. } => *columns as usize * *rows as usize,
            Self::Positions { positions } => positions.len(),
        }
    }

    /// Where they are, in metres from the fixture's centre. This matches `cellPositions` in the SDK.
    pub fn positions(&self) -> Vec<[f64; 3]> {
        let (columns, rows, spacing) = match self {
            Self::Grid {
                columns,
                rows,
                spacing,
            } => (*columns, *rows, *spacing),
            Self::Positions { positions } => return positions.clone(),
        };
        let middle = |count: u32| (f64::from(count) - 1.0) / 2.0;
        let cells = (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row)));
        let place = |(column, row)| {
            let x = (f64::from(column) - middle(columns)) * spacing;
            // The top is what is up once the fixture is tilted to face the audience.
            let z = (middle(rows) - f64::from(row)) * spacing;
            [x, 0.0, z]
        };
        cells.map(place).collect()
    }
}

/// One channel of a fixture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelSpec {
    pub name: String,
    /// What it controls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute: Option<AttributePath>,
    /// The cell that it belongs to, from 0, if it is not for the whole fixture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<usize>,
    /// The name of the channel with the lower 8 of 16 bits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fine: Option<String>,
    /// The value when nothing sets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<u8>,
    /// The value for finding the fixture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<u8>,
    /// The wheel it turns, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel: Option<String>,
    /// What the values mean, if the channel is not simply from nothing to full.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<ChannelRange>,
}

/// What some of a channel's values mean.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelRange {
    /// The first and the last value.
    pub range: [u8; 2],
    /// Nothing if it is not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<RangeValue>,
    /// How fast a gobo shakes at the first and the last value, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shake: Option<[f64; 2]>,
    /// How long a control has to be held, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, expecting = "expected a name, a number or a pair of numbers")]
pub enum RangeValue {
    /// A wheel slot, or something else with a name.
    Name(String),
    Number(f64),
    /// From the first to the last value.
    Span([f64; 2]),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_of_a_grid_are_around_its_centre() {
        let grid = CellLayout::Grid {
            columns: 2,
            rows: 3,
            spacing: 0.5,
        };
        assert_eq!(
            grid.positions(),
            [
                [-0.25, 0.0, 0.5],
                [0.25, 0.0, 0.5],
                [-0.25, 0.0, 0.0],
                [0.25, 0.0, 0.0],
                [-0.25, 0.0, -0.5],
                [0.25, 0.0, -0.5],
            ]
        );
    }
}
