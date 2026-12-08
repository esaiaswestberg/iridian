//! What devices say about themselves.

use iridian_core::UniverseId;

use super::{
    RdmError, Uid,
    client::Client,
    message::{pid, text},
};

/// A device that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub universe: UniverseId,
    pub uid: Uid,
    /// Nothing until it has been asked.
    pub info: Option<DeviceInfo>,
    /// Empty if it does not say.
    pub manufacturer: String,
    pub model: String,
    /// What somebody has called it.
    pub label: String,
    pub software: String,
    /// Its modes.
    pub personalities: Vec<Personality>,
    /// Whether it is showing where it is.
    pub identifying: bool,
    /// What went wrong when it was last asked.
    pub problem: Option<RdmError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// How many channels it has.
    pub footprint: u16,
    /// Its mode, from 1, or 0 if it has none.
    pub personality: u8,
    pub personalities: u8,
    /// Its first channel, from 1, unless it has none.
    pub address: Option<u16>,
    pub sensors: u8,
}

/// A mode of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Personality {
    /// From 1.
    pub number: u8,
    /// Empty if the device does not say.
    pub name: String,
    /// How many channels it has, if the device says.
    pub footprint: Option<u16>,
}

impl DeviceInfo {
    fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 19 {
            return None;
        }
        let word = |i: usize| u16::from_be_bytes([data[i], data[i + 1]]);
        Some(Self {
            footprint: word(10),
            personality: data[12],
            personalities: data[13],
            address: Some(word(14)).filter(|address| (1..=512).contains(address)),
            sensors: data[18],
        })
    }
}

impl Device {
    pub(super) fn new(universe: UniverseId, uid: Uid) -> Self {
        Self {
            universe,
            uid,
            info: None,
            manufacturer: String::new(),
            model: String::new(),
            label: String::new(),
            software: String::new(),
            personalities: vec![],
            identifying: false,
            problem: None,
        }
    }

    /// Asks it about everything. This changes nothing on the device.
    pub(super) fn read(&mut self, client: &mut Client) {
        self.problem = self.try_read(client).err();
    }

    fn try_read(&mut self, client: &mut Client) -> Result<(), RdmError> {
        let info = client.get(pid::DEVICE_INFO, &[])?;
        let info = DeviceInfo::parse(&info).ok_or(RdmError::Nonsense)?;
        self.info = Some(info);
        // If it refuses this, although it should not, there is nothing like just asking.
        let supported = optional(client.get(pid::SUPPORTED_PARAMETERS, &[]))?;
        let has = |pid: u16| {
            let contains = |data: &Vec<u8>| data.as_chunks().0.contains(&pid.to_be_bytes());
            // All devices have these, so they do not say so.
            let always = [pid::SOFTWARE_VERSION_LABEL, pid::IDENTIFY_DEVICE];
            always.contains(&pid) || supported.as_ref().is_none_or(contains)
        };
        let mut ask = |pid, data: &[u8]| match has(pid) {
            true => optional(client.get(pid, data)),
            false => Ok(None),
        };
        for (pid, value) in [
            (pid::MANUFACTURER_LABEL, &mut self.manufacturer),
            (pid::DEVICE_MODEL_DESCRIPTION, &mut self.model),
            (pid::DEVICE_LABEL, &mut self.label),
            (pid::SOFTWARE_VERSION_LABEL, &mut self.software),
        ] {
            *value = ask(pid, &[])?.map_or(String::new(), |data| text(&data));
        }
        self.identifying = ask(pid::IDENTIFY_DEVICE, &[])?.is_some_and(|data| data == [1]);
        // They do not change.
        if self.personalities.len() != usize::from(info.personalities) {
            let mut personalities = Vec::new();
            for number in 1..=info.personalities {
                let data = ask(pid::DMX_PERSONALITY_DESCRIPTION, &[number])?;
                personalities.push(match data.as_deref() {
                    Some([n, high, low, name @ ..]) if *n == number => Personality {
                        number,
                        name: text(name),
                        footprint: Some(u16::from_be_bytes([*high, *low])),
                    },
                    _ => Personality {
                        number,
                        name: String::new(),
                        footprint: None,
                    },
                });
            }
            self.personalities = personalities;
        }
        Ok(())
    }
}

/// Nothing if the device does not have it.
fn optional(result: Result<Vec<u8>, RdmError>) -> Result<Option<Vec<u8>>, RdmError> {
    match result {
        Ok(data) => Ok(Some(data)),
        Err(RdmError::Refused(_) | RdmError::Nonsense) => Ok(None),
        Err(error) => Err(error),
    }
}
