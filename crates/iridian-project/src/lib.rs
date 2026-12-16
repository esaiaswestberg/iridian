//! Manifest, file watching, state persistence.

mod cid;
pub mod files;
mod inputs;
mod manifest;
mod outputs;
mod state;
mod watcher;

pub use cid::sacn_cid;
pub use inputs::{
    ArtNetTimecodeConfig, AudioInputConfig, InputsConfig, MidiDeviceConfig, OscConfig,
};
pub use manifest::{
    AnalysisConfig, LOCAL_FILE, MANIFEST_FILE, Manifest, ManifestError, ProviderCommand,
    json_schema,
};
pub use outputs::{ArtnetConfig, OutputConfig, SacnConfig, UniverseList, UsbConfig};
pub use state::{STATE_FILE, SavedState};
pub use watcher::{ChangeSet, Watcher};
