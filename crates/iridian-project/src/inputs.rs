//! The inputs in a manifest.

use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr},
};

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
    pub osc: OscConfig,
    pub timecode: TimecodeConfig,
    /// What `audio` in the code hears.
    pub audio: AudioInputConfig,
}

/// Where timecode comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct TimecodeConfig {
    /// The MIDI device that MTC is from: a name from `midi`, or that of the device itself. Any, if left
    /// out.
    pub mtc: Option<String>,
    pub artnet: ArtNetTimecodeConfig,
    /// The audio input that LTC is from.
    pub ltc: AudioInputConfig,
}

/// Where sound comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct AudioInputConfig {
    /// The name of a device. If left out, the input that is chosen in the system settings.
    pub device: Option<String>,
    /// Which of its channels. 1 if left out.
    #[schemars(range(min = 1))]
    pub channel: Option<usize>,
}

/// How Art-Net timecode is received.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct ArtNetTimecodeConfig {
    /// The IP address that it has to be from. Any, if left out.
    #[schemars(with = "Option<String>")]
    pub from: Option<Ipv4Addr>,
    /// The UDP port, if it is not the standard 6454.
    #[schemars(range(min = 1))]
    pub port: Option<u16>,
    /// The address of the network to listen on, such as `127.0.0.1` for this computer only. Only for
    /// other ports than 6454.
    #[schemars(with = "Option<String>")]
    pub host: Option<Ipv4Addr>,
}

/// How OSC messages are received.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct OscConfig {
    /// The port to listen on.
    #[schemars(range(min = 1))]
    pub port: u16,
    /// The address of the network to listen on, such as `127.0.0.1` for this computer only. Any, if
    /// left out.
    #[schemars(with = "Option<String>")]
    pub host: Option<IpAddr>,
    /// The port that others listen on for what controls are set to. If left out, that is sent to the
    /// port that they send from.
    #[schemars(range(min = 1))]
    pub feedback_port: Option<u16>,
}

impl Default for OscConfig {
    fn default() -> Self {
        Self {
            port: 9000,
            host: None,
            feedback_port: None,
        }
    }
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
        if self.osc.port == 0 || self.osc.feedback_port == Some(0) {
            return Err("inputs.osc: a port must be at least 1".into());
        }
        if self.timecode.artnet.port == Some(0) {
            return Err("inputs.timecode.artnet: a port must be at least 1".into());
        }
        let audio = [("timecode.ltc", &self.timecode.ltc), ("audio", &self.audio)];
        for (name, input) in audio {
            if input.channel == Some(0) {
                return Err(format!("inputs.{name}: channels count from 1"));
            }
        }
        Ok(())
    }
}
