//! What a channel does.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// What a channel controls, such as `dimmer` or `color.red`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum AttributePath {
    Dimmer,
    Color(ColorChannel),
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

/// One of the channels that together make a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorChannel {
    /// Adds light.
    Emitter(EmitterKind),
    /// These take light away.
    Cyan,
    Magenta,
    Yellow,
    /// A wheel of filters.
    Wheel,
    /// Makes white light warmer.
    Cto,
    /// Makes white light cooler.
    Ctb,
}

/// The colour of a light source inside a fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EmitterKind {
    Red,
    Green,
    Blue,
    White,
    WarmWhite,
    CoolWhite,
    Amber,
    Lime,
    Uv,
}

impl EmitterKind {
    pub const ALL: [Self; 9] = [
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::White,
        Self::WarmWhite,
        Self::CoolWhite,
        Self::Amber,
        Self::Lime,
        Self::Uv,
    ];

    pub fn is_white(self) -> bool {
        matches!(self, Self::White | Self::WarmWhite | Self::CoolWhite)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::White => "white",
            Self::WarmWhite => "warmWhite",
            Self::CoolWhite => "coolWhite",
            Self::Amber => "amber",
            Self::Lime => "lime",
            Self::Uv => "uv",
        }
    }
}

const PATHS: [(&str, AttributePath); 20] = [
    ("dimmer", AttributePath::Dimmer),
    ("pan", AttributePath::Pan),
    ("tilt", AttributePath::Tilt),
    ("zoom", AttributePath::Zoom),
    ("focus", AttributePath::Focus),
    ("iris", AttributePath::Iris),
    ("frost", AttributePath::Frost),
    ("strobe", AttributePath::Strobe),
    ("gobo", AttributePath::Gobo),
    ("prism", AttributePath::Prism),
    ("prismRotation", AttributePath::PrismRotation),
    ("fog", AttributePath::Fog),
    ("fan", AttributePath::Fan),
    ("control", AttributePath::Control),
    ("color.cyan", AttributePath::Color(ColorChannel::Cyan)),
    ("color.magenta", AttributePath::Color(ColorChannel::Magenta)),
    ("color.yellow", AttributePath::Color(ColorChannel::Yellow)),
    ("color.wheel", AttributePath::Color(ColorChannel::Wheel)),
    ("color.cto", AttributePath::Color(ColorChannel::Cto)),
    ("color.ctb", AttributePath::Color(ColorChannel::Ctb)),
];

impl fmt::Display for AttributePath {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Self::Color(ColorChannel::Emitter(emitter)) = self {
            return write!(f, "color.{}", emitter.name());
        }
        let path = PATHS.iter().find(|(_, path)| path == self);
        f.write_str(path.map_or("", |(name, _)| name))
    }
}

impl FromStr for AttributePath {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if let Some((_, path)) = PATHS.iter().find(|(name, _)| *name == text) {
            return Ok(*path);
        }
        let emitter = text.strip_prefix("color.").and_then(|color| {
            let mut all = EmitterKind::ALL.into_iter();
            all.find(|emitter| emitter.name() == color)
        });
        match emitter {
            Some(emitter) => Ok(Self::Color(ColorChannel::Emitter(emitter))),
            None => Err(format!("there is no attribute '{text}'")),
        }
    }
}

impl TryFrom<String> for AttributePath {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<AttributePath> for String {
    fn from(path: AttributePath) -> Self {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_can_be_read_back() {
        let emitters = EmitterKind::ALL.map(|e| AttributePath::Color(ColorChannel::Emitter(e)));
        for path in PATHS.map(|(_, path)| path).into_iter().chain(emitters) {
            assert_eq!(path.to_string().parse(), Ok(path));
        }
        for wrong in ["", "color", "color.", "color.dimmer", "red", "Dimmer"] {
            assert!(wrong.parse::<AttributePath>().is_err(), "{wrong}");
        }
    }
}
