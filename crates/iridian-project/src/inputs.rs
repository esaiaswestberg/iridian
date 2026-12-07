//! The inputs in a manifest.

use std::collections::BTreeMap;

use regex::Regex;
use schemars::JsonSchema;
use serde::Deserialize;

// Others are for later versions, so they are not errors.
/// What a show is controlled with.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct InputsConfig {
    /// MIDI devices, by the names that the code knows them by.
    pub midi: BTreeMap<String, MidiDeviceConfig>,
}

/// How a MIDI device is recognised.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "must be the name of a device, or { \"match\": \"a pattern\" }"
)]
pub enum MidiDeviceConfig {
    /// Its name.
    Name(String),
    Match {
        /// A regular expression that is found in its name.
        #[serde(rename = "match")]
        pattern: String,
    },
}

impl InputsConfig {
    pub(crate) fn check(&self) -> Result<(), String> {
        for (name, device) in &self.midi {
            if let MidiDeviceConfig::Match { pattern } = device
                && let Err(error) = Regex::new(pattern)
            {
                return Err(format!(
                    "inputs.midi.{name}: is not a valid pattern: {error}"
                ));
            }
        }
        Ok(())
    }
}
