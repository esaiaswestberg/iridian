//! How values from several sources become one. See docs/adr/0006-layered-merge.md.

use iridian_fixtures::{Attribute, AttributeKind, AttributeValue, AttributeValues, Color, Strobe};
use serde::Deserialize;

use crate::Location;

/// The layer that everything goes to unless it says otherwise.
pub const BASE: &str = "base";
/// The layer for what is done by hand.
pub const PROGRAMMER: &str = "programmer";
/// The layers that a show always has, with their priorities.
pub const BUILT_IN: [(&str, f64); 3] = [(BASE, 0.0), ("cues", 5.0), ("fx", 10.0)];

/// How values combine with those of the layers below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    /// The higher one wins.
    Htp,
    /// They replace what is below.
    Ltp,
    /// They replace what is below, and what higher values above would do.
    Override,
    Add,
    Multiply,
}

impl Blend {
    /// What is usual for an attribute.
    pub fn usual(attribute: Attribute) -> Self {
        match attribute {
            Attribute::Dimmer => Self::Htp,
            _ => Self::Ltp,
        }
    }
}

/// A call to `layer()`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LayerDeclaration {
    pub name: String,
    pub priority: f64,
    /// Nothing for what is usual for each attribute.
    pub blend: Option<Blend>,
    /// Those that it is for. Nothing if for all.
    pub attributes: Option<Vec<Attribute>>,
    /// The parameter that fades it.
    pub level: usize,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

/// A layer of a show.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    pub priority: f64,
    pub blend: Option<Blend>,
    pub attributes: Option<Vec<Attribute>>,
    /// Nothing if it cannot be faded.
    pub level: Option<usize>,
}

impl Layer {
    /// One that comes with every show.
    pub(crate) fn built_in(name: &str, priority: f64) -> Self {
        Self {
            name: name.into(),
            priority,
            blend: None,
            attributes: None,
            level: None,
        }
    }

    /// The one for what is done by hand.
    pub(crate) fn programmer() -> Self {
        Self {
            blend: Some(Blend::Ltp),
            ..Self::built_in(PROGRAMMER, 100.0)
        }
    }

    /// How it treats an attribute.
    pub fn blend(&self, attribute: Attribute) -> Blend {
        self.blend.unwrap_or(Blend::usual(attribute))
    }
}

/// The value of a fixture's attribute while layers are merged, from the lowest to the highest.
#[derive(Clone, Copy, Debug, Default)]
pub struct Merge {
    /// How much of the value may not be raised by others, from 0 to 1.
    pinned: f32,
}

impl Merge {
    /// Puts a value on top of the one below.
    ///
    /// `initial` is what the attribute is if nothing sets it, and `weight` is how much there is of
    /// the value, from 0 to 1.
    pub fn apply(
        &mut self,
        blend: Blend,
        below: Option<AttributeValue>,
        initial: impl FnOnce() -> AttributeValue,
        value: AttributeValue,
        weight: f32,
    ) -> Option<AttributeValue> {
        use AttributeValue::{Angle, Color as Colour, Scalar, Strobe as Flash};
        if weight <= 0.0 {
            return below;
        }
        let weight = weight.min(1.0);
        let blend = match (blend, value.kind()) {
            (Blend::Htp, AttributeKind::Scalar) => Blend::Htp,
            (Blend::Htp, _) => Blend::Ltp,
            (blend, _) => blend,
        };
        if blend == Blend::Ltp && weight >= 1.0 {
            // By far the most common.
            self.pinned = 0.0;
            return Some(value);
        }
        let under = below.unwrap_or_else(initial);
        // Exactly the value, without what is lost by calculating.
        let replace = |value: AttributeValue| match weight >= 1.0 {
            true => value,
            false => under.mix(&value, weight),
        };
        Some(match blend {
            Blend::Htp => {
                let (Some(Scalar(low)), Scalar(high)) = (below, value) else {
                    return Some(replace(value));
                };
                let highest = low.max(high * weight);
                Scalar(highest + (low - highest) * self.pinned)
            }
            Blend::Ltp => {
                self.pinned *= 1.0 - weight;
                replace(value)
            }
            Blend::Override => {
                self.pinned = self.pinned.max(weight);
                replace(value)
            }
            Blend::Add => match (under, value) {
                (Scalar(a), Scalar(b)) => Scalar(a + b * weight),
                (Angle(a), Angle(b)) => Angle(a + b * weight),
                (Flash(Strobe::Hertz(a)), Flash(Strobe::Hertz(b))) => {
                    Flash(Strobe::Hertz(a + b * weight))
                }
                (Colour(a), Colour(b)) => Colour(colour(a, b, |a, b| (a + b * weight).min(1.0))),
                _ => replace(value),
            },
            Blend::Multiply => {
                let by = |value: f32| 1.0 + (value - 1.0) * weight;
                match (under, value) {
                    (Scalar(a), Scalar(b)) => Scalar(a * by(b)),
                    (Angle(a), Angle(b)) => Angle(a * by(b)),
                    (Flash(Strobe::Hertz(a)), Flash(Strobe::Hertz(b))) => {
                        Flash(Strobe::Hertz(a * by(b)))
                    }
                    (Colour(a), Colour(b)) => Colour(colour(a, b, |a, b| a * by(b))),
                    _ => replace(value),
                }
            }
        })
    }
}

/// Combines the parts of two colours.
fn colour(a: Color, b: Color, combine: impl Fn(f32, f32) -> f32) -> Color {
    let mut result = a;
    for (a, b) in result.rgb.iter_mut().zip(b.rgb) {
        *a = combine(*a, b);
    }
    for emitter in iridian_fixtures::EmitterKind::ALL {
        if let Some(b) = b.emitters.get(emitter) {
            let a = a.emitters.get(emitter).unwrap_or(0.0);
            result.emitters.set(emitter, combine(a, b));
        }
    }
    result
}

/// Keeps a value that was added to or multiplied within what makes sense.
pub fn clamp(attribute: Attribute, value: AttributeValue) -> AttributeValue {
    match (attribute, value) {
        // These are angles, and their limits are those of the fixture.
        (Attribute::Zoom, AttributeValue::Scalar(value)) => AttributeValue::Scalar(value.max(0.0)),
        (Attribute::PrismRotation, AttributeValue::Scalar(value)) => {
            AttributeValue::Scalar(value.clamp(-1.0, 1.0))
        }
        (_, AttributeValue::Scalar(value)) => AttributeValue::Scalar(value.clamp(0.0, 1.0)),
        (_, AttributeValue::Strobe(Strobe::Hertz(value))) => {
            AttributeValue::Strobe(Strobe::Hertz(value.max(0.0)))
        }
        (_, value) => value,
    }
}

/// Applies the grand master to the dimmers of a fixture. `parts` are those of the fixture and then
/// of its cells, and `has_dimmer` is whether the fixture has a dimmer besides those of its cells.
pub fn apply_master(parts: &mut [AttributeValues], has_dimmer: bool, level: f32) {
    let count = if has_dimmer { 1 } else { parts.len() };
    for part in &mut parts[..count] {
        if let Some(AttributeValue::Scalar(value)) = part.get(Attribute::Dimmer) {
            part.set(Attribute::Dimmer, AttributeValue::Scalar(value * level));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AttributeValue::{Angle, Color as Colour, Scalar};

    /// Merges dimmers or the like from the lowest to the highest layer.
    fn merge(layers: &[(Blend, f32, f32)]) -> Option<f32> {
        let mut merge = Merge::default();
        let mut result = None;
        for (blend, value, weight) in layers {
            result = merge.apply(*blend, result, || Scalar(0.0), Scalar(*value), *weight);
        }
        result.map(|value| match value {
            Scalar(value) => (value * 1000.0).round() / 1000.0,
            _ => panic!("{value:?}"),
        })
    }

    #[test]
    fn numbers_are_blended() {
        use Blend::*;
        for (layers, expected) in [
            (&[(Htp, 0.5, 1.0), (Htp, 0.3, 1.0)][..], Some(0.5)),
            (&[(Htp, 0.5, 1.0), (Htp, 0.8, 1.0)], Some(0.8)),
            (&[(Htp, 0.2, 1.0), (Htp, 0.8, 0.5)], Some(0.4)),
            (&[(Htp, 0.5, 1.0), (Ltp, 0.3, 1.0)], Some(0.3)),
            (&[(Htp, 0.5, 1.0), (Ltp, 0.3, 0.5)], Some(0.4)),
            (&[(Ltp, 1.0, 0.25)], Some(0.25)),
            (&[(Htp, 0.5, 1.0), (Add, 0.3, 1.0)], Some(0.8)),
            (&[(Htp, 0.5, 1.0), (Add, 0.3, 0.5)], Some(0.65)),
            (&[(Htp, 0.5, 1.0), (Multiply, 0.5, 1.0)], Some(0.25)),
            (&[(Htp, 0.8, 1.0), (Multiply, 0.5, 0.5)], Some(0.6)),
            // An override stays even if there is more above, but not if that replaces it.
            (
                &[(Htp, 0.5, 1.0), (Override, 0.2, 1.0), (Htp, 0.9, 1.0)],
                Some(0.2),
            ),
            (
                &[(Htp, 0.5, 1.0), (Override, 0.2, 0.5), (Htp, 0.75, 1.0)],
                Some(0.55),
            ),
            (&[(Override, 0.2, 1.0), (Ltp, 0.9, 1.0)], Some(0.9)),
            (
                &[(Override, 0.2, 1.0), (Ltp, 0.4, 1.0), (Htp, 0.9, 1.0)],
                Some(0.9),
            ),
            (&[(Override, 0.2, 0.0), (Htp, 0.9, 1.0)], Some(0.9)),
            // Whatever has no weight does nothing at all.
            (&[(Ltp, 0.7, 0.0)], None),
        ] {
            assert_eq!(merge(layers), expected, "{layers:?}");
        }
    }

    #[test]
    fn a_dimmer_that_is_lit_by_default_can_be_dimmed() {
        let mut merge = Merge::default();
        let mut apply = |weight| merge.apply(Blend::Htp, None, || Scalar(1.0), Scalar(0.0), weight);
        assert_eq!(apply(1.0), Some(Scalar(0.0)));
        assert_eq!(apply(0.25), Some(Scalar(0.75)));
    }

    #[test]
    fn other_values_are_blended_if_that_makes_sense() {
        let mut merge = Merge::default();
        let red = Colour(Color::new([1.0, 0.0, 0.0]));
        let blue = Colour(Color::new([0.0, 0.5, 1.0]));
        let mut apply = |blend, a, b| merge.apply(blend, Some(a), || a, b, 1.0).unwrap();
        assert_eq!(apply(Blend::Htp, red, blue), blue);
        assert_eq!(
            apply(Blend::Add, red, blue),
            Colour(Color::new([1.0, 0.5, 1.0]))
        );
        assert_eq!(
            apply(Blend::Multiply, red, blue),
            Colour(Color::new([0.0, 0.0, 0.0]))
        );
        assert_eq!(apply(Blend::Add, Angle(10.0), Angle(-30.0)), Angle(-20.0));
        let (open, closed) = (
            AttributeValue::Strobe(Strobe::Open),
            AttributeValue::Strobe(Strobe::Closed),
        );
        assert_eq!(apply(Blend::Multiply, open, closed), closed);
        assert_eq!(
            clamp(Attribute::Dimmer, Scalar(1.5)),
            Scalar(1.0),
            "added too much"
        );
        assert_eq!(clamp(Attribute::Zoom, Scalar(40.0)), Scalar(40.0));
    }
}
