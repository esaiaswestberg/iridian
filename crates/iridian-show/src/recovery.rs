//! What is needed to carry on if Iridian has ended unexpectedly.

use std::sync::Arc;

use iridian_core::playback::SavedPlayback;
use iridian_project::SavedState;
use iridian_script::Code;
use serde::{Deserialize, Serialize};

use crate::lock::Files;

/// How a show is doing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Recovery {
    pub playback: SavedPlayback,
    /// The values of controls.
    pub controls: SavedState,
    pub blackout: bool,
    /// Whether Show Lock is on.
    pub locked: bool,
    /// What is running then. As it hardly ever changes, it is to be kept elsewhere.
    #[serde(skip)]
    pub code: Option<Arc<LockedCode>>,
}

/// What is running while Show Lock is on, whatever the files on disk are.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LockedCode {
    pub(crate) files: Files,
    pub(crate) entry: String,
    pub(crate) code: Code,
}
