//! What is on the stage besides fixtures. It is only there to be seen.

use serde::{Deserialize, Serialize};

use crate::Location;

/// Something on the stage. Lengths are in metres, and rotations in degrees, around the thing's own Y
/// axis, then X, then Z. The SDK has checked them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageElement {
    /// For people.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(flatten)]
    pub kind: StageKind,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum StageKind {
    Floor {
        /// The middle of its front edge.
        position: [f64; 3],
        /// Width and depth.
        size: [f64; 2],
    },
    /// A platform.
    Deck {
        /// The middle of its bottom.
        position: [f64; 3],
        rotation: [f64; 3],
        /// Width, height and depth.
        size: [f64; 3],
    },
    Box {
        /// The middle of its bottom.
        position: [f64; 3],
        rotation: [f64; 3],
        /// Width, height and depth.
        size: [f64; 3],
    },
    Screen {
        /// Its middle.
        position: [f64; 3],
        rotation: [f64; 3],
        /// Width and height.
        size: [f64; 2],
    },
    Truss {
        /// The middle of its ends.
        from: [f64; 3],
        to: [f64; 3],
        profile: TrussProfile,
    },
    /// A 3D model, such as of a venue.
    Model {
        /// Its path, from the project.
        file: String,
        /// Where its origin is.
        position: [f64; 3],
        rotation: [f64; 3],
        /// How many metres its unit is.
        scale: f64,
        up: UpAxis,
    },
}

/// Which axis of a model points up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpAxis {
    Y,
    Z,
}

/// How a truss looks from its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrussProfile {
    #[serde(rename = "box-30")]
    Box30,
    #[serde(rename = "box-40")]
    Box40,
    #[serde(rename = "triangle-30")]
    Triangle30,
    #[serde(rename = "ladder-30")]
    Ladder30,
    #[serde(rename = "pipe")]
    Pipe,
}
