//! What fixtures can do, independently of how.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::{AttributePath, Color};

/// Something about a fixture that can be set, such as its intensity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Attribute {
    Dimmer,
    Color,
    Pan,
    Tilt,
    Zoom,
    Focus,
    Iris,
    Frost,
    Strobe,
    Gobo,
    Prism,
    PrismRotation,
    Fog,
    Fan,
    Control,
}

/// What kind of value an attribute has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributeKind {
    Scalar,
    Angle,
    Color,
    Strobe,
    Slot,
    Action,
}

impl Attribute {
    pub const ALL: [Self; 15] = [
        Self::Dimmer,
        Self::Color,
        Self::Pan,
        Self::Tilt,
        Self::Zoom,
        Self::Focus,
        Self::Iris,
        Self::Frost,
        Self::Strobe,
        Self::Gobo,
        Self::Prism,
        Self::PrismRotation,
        Self::Fog,
        Self::Fan,
        Self::Control,
    ];

    pub fn kind(self) -> AttributeKind {
        match self {
            Self::Pan | Self::Tilt => AttributeKind::Angle,
            Self::Color => AttributeKind::Color,
            Self::Strobe => AttributeKind::Strobe,
            Self::Gobo | Self::Prism => AttributeKind::Slot,
            Self::Control => AttributeKind::Action,
            Self::Dimmer
            | Self::Zoom
            | Self::Focus
            | Self::Iris
            | Self::Frost
            | Self::PrismRotation
            | Self::Fog
            | Self::Fan => AttributeKind::Scalar,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dimmer => "dimmer",
            Self::Color => "color",
            Self::Pan => "pan",
            Self::Tilt => "tilt",
            Self::Zoom => "zoom",
            Self::Focus => "focus",
            Self::Iris => "iris",
            Self::Frost => "frost",
            Self::Strobe => "strobe",
            Self::Gobo => "gobo",
            Self::Prism => "prism",
            Self::PrismRotation => "prismRotation",
            Self::Fog => "fog",
            Self::Fan => "fan",
            Self::Control => "control",
        }
    }
}

impl AttributePath {
    /// The attribute that sets a channel of this kind.
    pub fn attribute(self) -> Attribute {
        match self {
            Self::Dimmer => Attribute::Dimmer,
            Self::Color(_) => Attribute::Color,
            Self::Pan => Attribute::Pan,
            Self::Tilt => Attribute::Tilt,
            Self::Zoom => Attribute::Zoom,
            Self::Focus => Attribute::Focus,
            Self::Iris => Attribute::Iris,
            Self::Frost => Attribute::Frost,
            Self::Strobe => Attribute::Strobe,
            Self::Gobo => Attribute::Gobo,
            Self::Prism => Attribute::Prism,
            Self::PrismRotation => Attribute::PrismRotation,
            Self::Fog => Attribute::Fog,
            Self::Fan => Attribute::Fan,
            Self::Control => Attribute::Control,
        }
    }
}

impl fmt::Display for Attribute {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Attribute {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let found = Self::ALL.into_iter().find(|a| a.name() == text);
        found.ok_or_else(|| format!("there is no attribute '{text}'"))
    }
}

/// The value of an attribute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum AttributeValue {
    /// In the attribute's own unit.
    Scalar(f32),
    /// In degrees from the middle.
    Angle(f32),
    Color(Color),
    Strobe(Strobe),
    Slot(Slot),
    /// A command, by its number, which is given when the value changes to it. Or none.
    Action(Option<u16>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Strobe {
    Open,
    Closed,
    Hertz(f32),
}

/// One of several things, such as the gobos on a wheel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    /// From 0.
    pub index: u16,
    /// How fast it shakes, from 0 to 1, if at all.
    pub shake: Option<f32>,
}

impl AttributeValue {
    pub fn kind(&self) -> AttributeKind {
        match self {
            Self::Scalar(_) => AttributeKind::Scalar,
            Self::Angle(_) => AttributeKind::Angle,
            Self::Color(_) => AttributeKind::Color,
            Self::Strobe(_) => AttributeKind::Strobe,
            Self::Slot(_) => AttributeKind::Slot,
            Self::Action(_) => AttributeKind::Action,
        }
    }

    /// A value between two of the same kind, which is `self` if `t` is 0 and `other` if it is 1.
    /// What has no values in between changes halfway.
    pub fn mix(&self, other: &Self, t: f32) -> Self {
        let between = |a: f32, b: f32| a + (b - a) * t.clamp(0.0, 1.0);
        match (*self, *other) {
            (Self::Scalar(a), Self::Scalar(b)) => Self::Scalar(between(a, b)),
            (Self::Angle(a), Self::Angle(b)) => Self::Angle(between(a, b)),
            (Self::Color(a), Self::Color(b)) => Self::Color(a.mix(&b, t)),
            (Self::Strobe(Strobe::Hertz(a)), Self::Strobe(Strobe::Hertz(b))) => {
                Self::Strobe(Strobe::Hertz(between(a, b)))
            }
            (Self::Slot(a), Self::Slot(b)) if a.index == b.index => {
                let shake = match (a.shake, b.shake) {
                    (Some(a), Some(b)) => Some(between(a, b)),
                    (a, b) => {
                        if t < 0.5 {
                            a
                        } else {
                            b
                        }
                    }
                };
                Self::Slot(Slot { shake, ..a })
            }
            (a, b) => {
                if t < 0.5 {
                    a
                } else {
                    b
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_can_be_read_back() {
        for attribute in Attribute::ALL {
            assert_eq!(attribute.name().parse(), Ok(attribute));
            let json = serde_json::to_string(&attribute).unwrap();
            assert_eq!(json, format!("\"{attribute}\""));
        }
        assert!("color.red".parse::<Attribute>().is_err());
    }

    #[test]
    fn values_are_mixed() {
        use AttributeValue::*;
        let slot = |index, shake| Slot(super::Slot { index, shake });
        for (a, b, t, expected) in [
            (Scalar(0.0), Scalar(2.0), 0.25, Scalar(0.5)),
            (Scalar(0.0), Scalar(2.0), 9.0, Scalar(2.0)),
            (Angle(-90.0), Angle(90.0), 0.5, Angle(0.0)),
            (
                Strobe(super::Strobe::Hertz(1.0)),
                Strobe(super::Strobe::Hertz(3.0)),
                0.5,
                Strobe(super::Strobe::Hertz(2.0)),
            ),
            (
                Strobe(super::Strobe::Open),
                Strobe(super::Strobe::Hertz(3.0)),
                0.4,
                Strobe(super::Strobe::Open),
            ),
            (slot(1, None), slot(4, None), 0.4, slot(1, None)),
            (slot(1, None), slot(4, None), 0.6, slot(4, None)),
            (
                slot(1, Some(0.0)),
                slot(1, Some(1.0)),
                0.5,
                slot(1, Some(0.5)),
            ),
            (Action(None), Action(Some(1)), 0.6, Action(Some(1))),
            (
                Color(crate::Color::BLACK),
                Color(crate::Color::WHITE),
                1.0,
                Color(crate::Color::WHITE),
            ),
        ] {
            assert_eq!(a.mix(&b, t), expected);
        }
    }
}
