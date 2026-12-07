//! Output configuration, as written in the manifest.

use std::{borrow::Cow, net::Ipv4Addr};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de};
use serde_json::Value;

/// Where some of the universes are sent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum OutputConfig {
    /// Art-Net 4, over the network.
    Artnet(ArtnetConfig),
    /// sACN (E1.31), over the network.
    Sacn(SacnConfig),
    /// Enttec DMX USB Pro or Pro Mk2.
    EnttecPro(UsbConfig),
    /// Enttec Open DMX or another plain FTDI adapter.
    OpenDmx(UsbConfig),
    /// DMXking ultraDMX.
    Dmxking(UsbConfig),
    /// Anyma uDMX or a clone.
    Udmx(UsbConfig),
    /// Eurolite USB-DMX512 PRO.
    Eurolite(UsbConfig),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtnetConfig {
    /// A name for this output.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the output is in use.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// The universe to send.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub universe: Option<u32>,
    /// The universes to send, instead of `universe`.
    #[serde(default)]
    pub universes: Option<UniverseList>,
    /// The node's IP address. Packets are broadcast if this is left out.
    #[serde(default)]
    pub host: Option<Ipv4Addr>,
    /// The UDP port, if it is not the standard 6454.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub port: Option<u16>,
    /// The network interface to broadcast on: a name such as `en0`, or its IP address.
    #[serde(default)]
    pub interface: Option<String>,
    /// The Art-Net universe, from 0, that `universe` goes to.
    #[serde(default)]
    #[schemars(range(max = 32767))]
    pub artnet_universe: Option<u16>,
    /// The Art-Net universe, from 0, that the first of `universes` goes to. The rest follow it.
    #[serde(default)]
    #[schemars(range(max = 32767))]
    pub start_universe: Option<u16>,
    /// Send ArtSync after each frame.
    #[serde(default)]
    pub sync: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SacnConfig {
    /// A name for this output.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the output is in use.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// The universe to send.
    #[serde(default)]
    #[schemars(range(min = 1, max = 63999))]
    pub universe: Option<u32>,
    /// The universes to send, instead of `universe`.
    #[serde(default)]
    pub universes: Option<UniverseList>,
    /// A receiver's IP address. Packets are multicast if this is left out.
    #[serde(default)]
    pub host: Option<Ipv4Addr>,
    /// The UDP port, if it is not the standard 5568.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub port: Option<u16>,
    /// The network interface to multicast on: a name such as `en0`, or its IP address.
    #[serde(default)]
    pub interface: Option<String>,
    /// Receivers follow the source with the highest priority.
    #[serde(default = "default_priority")]
    #[schemars(range(max = 200))]
    pub priority: u8,
    /// The name that receivers show. Defaults to the name of the show.
    #[serde(default)]
    pub source_name: Option<String>,
    /// Makes receivers show all universes of a frame at the same moment, using this universe
    /// number for synchronisation.
    #[serde(default)]
    #[schemars(range(min = 1, max = 63999))]
    pub sync_universe: Option<u16>,
}

/// A USB interface.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsbConfig {
    /// A name for this output.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the output is in use.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// The universe to send.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub universe: Option<u32>,
    /// The universes to send, instead of `universe`.
    #[serde(default)]
    pub universes: Option<UniverseList>,
    /// The interface's serial number, the path of its serial port, or `auto`.
    #[serde(default)]
    pub device: Option<String>,
}

fn enabled() -> bool {
    true
}

fn default_priority() -> u8 {
    100
}

impl OutputConfig {
    /// The value of `type`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Artnet(_) => "artnet",
            Self::Sacn(_) => "sacn",
            Self::EnttecPro(_) => "enttec-pro",
            Self::OpenDmx(_) => "open-dmx",
            Self::Dmxking(_) => "dmxking",
            Self::Udmx(_) => "udmx",
            Self::Eurolite(_) => "eurolite",
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Artnet(c) => c.name.as_deref(),
            Self::Sacn(c) => c.name.as_deref(),
            Self::EnttecPro(c)
            | Self::OpenDmx(c)
            | Self::Dmxking(c)
            | Self::Udmx(c)
            | Self::Eurolite(c) => c.name.as_deref(),
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            Self::Artnet(c) => c.enabled,
            Self::Sacn(c) => c.enabled,
            Self::EnttecPro(c)
            | Self::OpenDmx(c)
            | Self::Dmxking(c)
            | Self::Udmx(c)
            | Self::Eurolite(c) => c.enabled,
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        match &mut self {
            Self::Artnet(c) => c.enabled = enabled,
            Self::Sacn(c) => c.enabled = enabled,
            Self::EnttecPro(c)
            | Self::OpenDmx(c)
            | Self::Dmxking(c)
            | Self::Udmx(c)
            | Self::Eurolite(c) => c.enabled = enabled,
        }
        self
    }

    /// The universes to send, in order. Never empty in a valid manifest.
    pub fn universes(&self) -> Vec<u32> {
        let (one, many) = match self {
            Self::Artnet(c) => (c.universe, &c.universes),
            Self::Sacn(c) => (c.universe, &c.universes),
            Self::EnttecPro(c)
            | Self::OpenDmx(c)
            | Self::Dmxking(c)
            | Self::Udmx(c)
            | Self::Eurolite(c) => (c.universe, &c.universes),
        };
        match many {
            Some(UniverseList(list)) => list.clone(),
            None => one.into_iter().collect(),
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        let (one, many) = match self {
            Self::Artnet(c) => (c.universe.is_some(), c.universes.is_some()),
            Self::Sacn(c) => (c.universe.is_some(), c.universes.is_some()),
            Self::EnttecPro(c)
            | Self::OpenDmx(c)
            | Self::Dmxking(c)
            | Self::Udmx(c)
            | Self::Eurolite(c) => (c.universe.is_some(), c.universes.is_some()),
        };
        if one == many {
            return Err("needs either `universe` or `universes`".into());
        }
        let universes = self.universes();
        if universes.contains(&0) {
            return Err("universes are numbered from 1".into());
        }
        match self {
            Self::Artnet(c) => c.check(),
            Self::Sacn(c) => c.check(&universes),
            _ => Ok(()),
        }
    }
}

impl ArtnetConfig {
    /// Each universe with the Art-Net universe it goes to.
    pub fn mapping(&self) -> Vec<(u32, u32)> {
        match (&self.universes, self.universe) {
            (Some(UniverseList(list)), _) => {
                let targets = list.iter().enumerate().map(|(i, universe)| {
                    let target = match self.start_universe {
                        Some(start) => u32::from(start) + i as u32,
                        None => universe.saturating_sub(1),
                    };
                    (*universe, target)
                });
                targets.collect()
            }
            (None, Some(universe)) => {
                let target = self.artnet_universe.map(u32::from);
                vec![(universe, target.unwrap_or(universe.saturating_sub(1)))]
            }
            (None, None) => Vec::new(),
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.universes.is_some() && self.artnet_universe.is_some() {
            return Err("`artnetUniverse` goes with `universe`. Use `startUniverse`".into());
        }
        if self.universe.is_some() && self.start_universe.is_some() {
            return Err("`startUniverse` goes with `universes`. Use `artnetUniverse`".into());
        }
        if let Some((universe, target)) = self.mapping().iter().find(|(_, t)| *t > 32_767) {
            return Err(format!(
                "universe {universe} would go to Art-Net universe {target}, but they end at 32767"
            ));
        }
        if self.port == Some(0) {
            return Err("port: must not be 0".into());
        }
        Ok(())
    }
}

impl SacnConfig {
    fn check(&self, universes: &[u32]) -> Result<(), String> {
        if let Some(universe) = universes.iter().find(|u| **u > 63_999) {
            return Err(format!(
                "universe {universe} is too high: sACN universes end at 63999"
            ));
        }
        if self.priority > 200 {
            return Err(format!(
                "priority: must be between 0 and 200, not {}",
                self.priority
            ));
        }
        if !self.sync_universe.is_none_or(|u| (1..=63_999).contains(&u)) {
            return Err("syncUniverse: must be between 1 and 63999".into());
        }
        if self.port == Some(0) {
            return Err("port: must not be 0".into());
        }
        Ok(())
    }
}

/// Universe numbers, written as a list such as `[1, 2, 5]` or a string such as `"1-4, 7"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniverseList(pub Vec<u32>);

impl UniverseList {
    /// The most universes that one output can have.
    const MAX: usize = 32_768;

    fn parse(text: &str) -> Option<Self> {
        let mut universes = Vec::new();
        for part in text.split(',') {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let first: u32 = first.trim().parse().ok()?;
            let last: u32 = last.trim().parse().ok()?;
            if first > last || (last - first) as usize >= Self::MAX {
                return None;
            }
            universes.extend(first..=last);
        }
        Some(Self(universes))
    }
}

impl<'de> Deserialize<'de> for UniverseList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let list = match &value {
            Value::String(text) => Self::parse(text),
            Value::Array(_) => serde_json::from_value(value.clone()).ok().map(Self),
            _ => None,
        };
        let valid = list.filter(|list| {
            let mut sorted = list.0.clone();
            sorted.sort_unstable();
            sorted.dedup();
            sorted.len() == list.0.len() && !sorted.is_empty() && sorted.len() <= Self::MAX
        });
        valid.ok_or_else(|| {
            de::Error::custom(format!(
                "expected different universe numbers, such as [1, 2, 5] or \"1-4, 7\", not {value}"
            ))
        })
    }
}

impl JsonSchema for UniverseList {
    fn schema_name() -> Cow<'static, str> {
        "UniverseList".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Universe numbers, such as [1, 2, 5] or \"1-4, 7\".",
            "oneOf": [
                {
                    "type": "array",
                    "items": { "type": "integer", "minimum": 1 },
                    "minItems": 1,
                    "uniqueItems": true,
                },
                { "type": "string", "pattern": r"^\s*\d+\s*(-\s*\d+\s*)?(,\s*\d+\s*(-\s*\d+\s*)?)*$" },
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<OutputConfig, String> {
        let config: OutputConfig = serde_json::from_str(json).map_err(|e| e.to_string())?;
        config.check()?;
        Ok(config)
    }

    #[test]
    fn universes_can_be_written_in_several_ways() {
        for (json, expected) in [
            (r#""universe": 3"#, vec![3]),
            (r#""universes": [4, 2]"#, vec![4, 2]),
            (r#""universes": "2""#, vec![2]),
            (r#""universes": "5-7""#, vec![5, 6, 7]),
            (r#""universes": "1 - 2, 9""#, vec![1, 2, 9]),
        ] {
            let config = parse(&format!(r#"{{ "type": "sacn", {json} }}"#)).unwrap();
            assert_eq!(config.universes(), expected);
        }
    }

    #[test]
    fn invalid_universes_are_rejected() {
        for json in [
            r#""name": "none""#,
            r#""universe": 1, "universes": [2]"#,
            r#""universe": 0"#,
            r#""universe": -1"#,
            r#""universe": 64000"#,
            r#""universes": []"#,
            r#""universes": [1, 1]"#,
            r#""universes": "0-3""#,
            r#""universes": "3-1""#,
            r#""universes": "1-4000000000""#,
            r#""universes": "one""#,
            r#""universes": """#,
        ] {
            let result = parse(&format!(r#"{{ "type": "sacn", {json} }}"#));
            assert!(result.is_err(), "{json}");
        }
    }

    #[test]
    fn art_net_universes_are_mapped() {
        for (json, expected) in [
            (r#""universe": 1"#, vec![(1, 0)]),
            (r#""universe": 1, "artnetUniverse": 9"#, vec![(1, 9)]),
            (r#""universes": [2, 5]"#, vec![(2, 1), (5, 4)]),
            (
                r#""universes": [2, 5], "startUniverse": 0"#,
                vec![(2, 0), (5, 1)],
            ),
        ] {
            match parse(&format!(r#"{{ "type": "artnet", {json} }}"#)).unwrap() {
                OutputConfig::Artnet(config) => assert_eq!(config.mapping(), expected),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn values_that_make_no_sense_are_rejected() {
        for (json, expected) in [
            (
                r#""type": "sacn", "universe": 1, "priority": 201"#,
                "priority",
            ),
            (
                r#""type": "sacn", "universe": 1, "syncUniverse": 0"#,
                "syncUniverse",
            ),
            (r#""type": "sacn", "universe": 1, "host": "node""#, "IPv4"),
            (
                r#""type": "artnet", "universes": "1-3", "artnetUniverse": 1"#,
                "startUniverse",
            ),
            (
                r#""type": "artnet", "universe": 1, "startUniverse": 1"#,
                "artnetUniverse",
            ),
            (
                r#""type": "artnet", "universes": "1-3", "startUniverse": 32766"#,
                "32767",
            ),
        ] {
            let error = parse(&format!("{{ {json} }}")).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}
