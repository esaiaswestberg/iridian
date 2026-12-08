//! What devices say about themselves.

use iridian_core::UniverseId;

use super::{
    RdmError, Sensor, StatusMessage, Uid,
    client::Client,
    message::{pid, text},
    status,
};

/// Something that can be changed on a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Its first channel, from 1.
    Address(u16),
    /// Its mode, from 1.
    Personality(u8),
    Label(String),
    /// Whether it shows where it is.
    Identify(bool),
}

/// The most bytes that a label can have.
const MAX_LABEL: usize = 32;
/// Which messages devices are asked for: all of them.
const ADVISORY: u8 = 2;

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
    pub sensors: Vec<Sensor>,
    pub messages: Vec<StatusMessage>,
    /// How many hours it has been on, if it says.
    pub hours: Option<u32>,
    pub lamp_hours: Option<u32>,
    /// How many things it still has to be told or asked.
    pub busy: usize,
    /// What it can be asked, if it says.
    parameters: Option<Vec<[u8; 2]>>,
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
            sensors: vec![],
            messages: vec![],
            hours: None,
            lamp_hours: None,
            busy: 0,
            parameters: None,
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
        let parameters = optional(client.get(pid::SUPPORTED_PARAMETERS, &[]))?;
        self.parameters = parameters.map(|data| data.as_chunks().0.to_vec());
        let parameters = self.parameters.clone();
        let mut ask = |pid, data: &[u8]| match has(&parameters, pid) {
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
        if self.sensors.len() != usize::from(info.sensors) {
            let mut sensors = Vec::new();
            for number in 0..info.sensors {
                let data = ask(pid::SENSOR_DEFINITION, &[number])?.unwrap_or_default();
                sensors.push(Sensor::parse(number, &data).unwrap_or_default());
            }
            self.sensors = sensors;
        }
        for (number, sensor) in (0..).zip(&mut self.sensors) {
            let data = ask(pid::SENSOR_VALUE, &[number])?.unwrap_or_default();
            sensor.set_value(number, &data);
        }
        for (pid, hours) in [
            (pid::DEVICE_HOURS, &mut self.hours),
            (pid::LAMP_HOURS, &mut self.lamp_hours),
        ] {
            let data = ask(pid, &[])?;
            *hours = data.and_then(|data| Some(u32::from_be_bytes(data.try_into().ok()?)));
        }
        if let Some(data) = ask(pid::STATUS_MESSAGES, &[ADVISORY])? {
            status::add_messages(&mut self.messages, &data, |id| {
                let data = ask(pid::STATUS_ID_DESCRIPTION, &id.to_be_bytes());
                data.ok().flatten().map(|data| text(&data))
            });
        }
        Ok(())
    }

    /// Whether its label can be changed, as far as is known.
    pub fn has_label(&self) -> bool {
        has(&self.parameters, pid::DEVICE_LABEL)
    }

    /// Says what is wrong with changing something.
    pub fn check(&self, setting: &Setting) -> Result<(), String> {
        let info = self.info;
        match setting {
            Setting::Address(address) => {
                let footprint = info.map_or(0, |info| info.footprint);
                if footprint == 0 {
                    return Err("This device has no channels".into());
                }
                let last = 513u16.saturating_sub(footprint).max(1);
                match (1..=last).contains(address) {
                    true => Ok(()),
                    false => Err(format!("The address must be from 1 to {last}")),
                }
            }
            Setting::Personality(number) => {
                let count = info.map_or(0, |info| info.personalities);
                match (1..=count).contains(number) {
                    true => Ok(()),
                    false => Err("This device has no such mode".into()),
                }
            }
            Setting::Label(_) if !self.has_label() => {
                Err("This device cannot be given a label".into())
            }
            Setting::Label(label) => {
                let plain = |byte: u8| (b' '..=b'~').contains(&byte);
                match label.len() <= MAX_LABEL && label.bytes().all(plain) {
                    true => Ok(()),
                    false => Err(format!(
                        "A label can have {MAX_LABEL} characters, and only plain letters, digits and symbols"
                    )),
                }
            }
            Setting::Identify(_) => Ok(()),
        }
    }

    /// Changes something, and reads it back.
    pub(super) fn set(&mut self, client: &mut Client, setting: &Setting) {
        self.problem = self.try_set(client, setting).err();
    }

    fn try_set(&mut self, client: &mut Client, setting: &Setting) -> Result<(), RdmError> {
        let refused = match setting {
            Setting::Address(address) => client.set(pid::DMX_START_ADDRESS, &address.to_be_bytes()),
            Setting::Personality(number) => client.set(pid::DMX_PERSONALITY, &[*number]),
            Setting::Label(label) => client.set(pid::DEVICE_LABEL, label.as_bytes()),
            Setting::Identify(on) => client.set(pid::IDENTIFY_DEVICE, &[u8::from(*on)]),
        };
        // If there was no answer, it may have done it all the same.
        let read = self.read_back(client, setting);
        refused?;
        match read? {
            true => Ok(()),
            false => Err(RdmError::Ignored),
        }
    }

    /// Reads what may have been changed. Whether that has worked.
    fn read_back(&mut self, client: &mut Client, setting: &Setting) -> Result<bool, RdmError> {
        match setting {
            Setting::Address(_) | Setting::Personality(_) => {
                let info = client.get(pid::DEVICE_INFO, &[])?;
                let info = DeviceInfo::parse(&info).ok_or(RdmError::Nonsense)?;
                self.info = Some(info);
                Ok(match setting {
                    Setting::Address(address) => info.address == Some(*address),
                    Setting::Personality(number) => info.personality == *number,
                    _ => true,
                })
            }
            Setting::Label(label) => {
                self.label = text(&client.get(pid::DEVICE_LABEL, &[])?);
                Ok(self.label == label.trim())
            }
            Setting::Identify(on) => {
                self.identifying = client.get(pid::IDENTIFY_DEVICE, &[])? == [1];
                Ok(self.identifying == *on)
            }
        }
    }
}

/// Whether a device can be asked something, as far as is known.
fn has(parameters: &Option<Vec<[u8; 2]>>, pid: u16) -> bool {
    // All devices have these, so they do not say so.
    let always = [pid::SOFTWARE_VERSION_LABEL, pid::IDENTIFY_DEVICE];
    let listed = |list: &Vec<_>| list.contains(&pid.to_be_bytes());
    always.contains(&pid) || parameters.as_ref().is_none_or(listed)
}

/// Nothing if the device does not have it.
fn optional(result: Result<Vec<u8>, RdmError>) -> Result<Option<Vec<u8>>, RdmError> {
    match result {
        Ok(data) => Ok(Some(data)),
        Err(RdmError::Refused(_) | RdmError::Nonsense) => Ok(None),
        Err(error) => Err(error),
    }
}
