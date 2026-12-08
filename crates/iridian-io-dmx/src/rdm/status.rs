//! What devices say about how they are.

use super::message::text;

/// Something that a device measures, such as a temperature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sensor {
    /// Empty if the device does not say.
    pub name: String,
    /// Nothing if it could not be read.
    pub value: Option<f64>,
    /// Such as `°C`. Empty if it has none.
    pub unit: &'static str,
    /// Between which values all is well, if the device says.
    pub normal: Option<[f64; 2]>,
    /// What a value of the device has to be multiplied with.
    scale: f64,
}

impl Sensor {
    /// Reads the definition of a sensor.
    pub(super) fn parse(number: u8, data: &[u8]) -> Option<Self> {
        let [n, _type, unit, prefix, rest @ ..] = data else {
            return None;
        };
        // The lowest and the highest value, and between which all is well.
        let range = rest.first_chunk::<8>()?;
        let word = |i: usize| i16::from_be_bytes([range[i], range[i + 1]]);
        let scale = 10f64.powi(exponent(*prefix));
        // The lowest and the highest number stand for anything.
        let normal = [word(4), word(6)];
        let is_known = normal[0] < normal[1] && normal != [i16::MIN, i16::MAX];
        // After a byte about what else it measures, which is not read.
        let name = data.get(13..).unwrap_or_default();
        (*n == number).then(|| Self {
            name: text(name),
            value: None,
            unit: unit_name(*unit),
            normal: is_known.then(|| normal.map(|value| f64::from(value) * scale)),
            scale,
        })
    }

    /// Reads what it measures.
    pub(super) fn set_value(&mut self, number: u8, data: &[u8]) {
        self.value = match data {
            [n, high, low, ..] if *n == number => {
                Some(f64::from(i16::from_be_bytes([*high, *low])) * self.scale)
            }
            _ => None,
        };
    }
}

fn exponent(prefix: u8) -> i32 {
    let steps = |step: u8| match step {
        0 => 0,
        1..=3 => i32::from(step),
        _ => i32::from(step - 2) * 3,
    };
    match prefix {
        0x00..=0x0a => -steps(prefix),
        0x11..=0x1a => steps(prefix - 0x10),
        _ => 0,
    }
}

fn unit_name(unit: u8) -> &'static str {
    match unit {
        0x01 => "°C",
        0x02..=0x04 => "V",
        0x05..=0x07 => "A",
        0x08 => "Hz",
        0x09 => "Ω",
        0x0a => "W",
        0x0b => "kg",
        0x0c => "m",
        0x0d => "m²",
        0x0e => "m³",
        0x0f => "kg/m³",
        0x10 => "m/s",
        0x11 => "m/s²",
        0x12 => "N",
        0x13 => "J",
        0x14 => "Pa",
        0x15 => "s",
        0x16 => "°",
        0x17 => "sr",
        0x18 => "cd",
        0x19 => "lm",
        0x1a => "lx",
        _ => "",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Advisory,
    Warning,
    Error,
}

/// Something that a device has to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusMessage {
    pub severity: Severity,
    pub text: String,
    pub(super) id: u16,
}

/// How many are kept.
const MAX_MESSAGES: usize = 20;

/// Adds messages to those that there are. A device says each thing once, and then once more when it is over.
/// `describe` finds out what a number stands for that only the manufacturer knows.
pub(super) fn add_messages(
    messages: &mut Vec<StatusMessage>,
    data: &[u8],
    mut describe: impl FnMut(u16) -> Option<String>,
) {
    for message in data.as_chunks::<9>().0 {
        let id = u16::from_be_bytes([message[3], message[4]]);
        messages.retain(|other| other.id != id);
        let severity = match message[2] {
            0x02 => Severity::Advisory,
            0x03 => Severity::Warning,
            0x04 => Severity::Error,
            // Over, or nothing.
            _ => continue,
        };
        let standard = standard_text(id).map(str::to_owned);
        let text = standard.or_else(|| describe(id));
        messages.push(StatusMessage {
            severity,
            text: text.unwrap_or_else(|| format!("Status {id:#06x}")),
            id,
        });
    }
    let surplus = messages.len().saturating_sub(MAX_MESSAGES);
    messages.drain(..surplus);
}

fn standard_text(id: u16) -> Option<&'static str> {
    Some(match id {
        0x0001 => "Calibration failed",
        0x0002 => "A sensor was not found",
        0x0003 => "A sensor is always on",
        0x0011 => "The lamp is doused",
        0x0012 => "The lamp failed to strike",
        0x0021 => "Too hot",
        0x0022 => "Too cold",
        0x0023 => "A sensor is out of range",
        0x0031 => "The voltage is too high",
        0x0032 => "The voltage is too low",
        0x0033 => "The current is too high",
        0x0034 => "The current is too low",
        0x0035 => "The phase is off",
        0x0036 => "There is an error in the phase",
        0x0041 => "A dimmer's slot is occupied",
        0x0042 => "A breaker has tripped",
        0x0044 => "A dimmer has failed",
        0x0045 => "A dimmer is in panic mode",
        0x0050 => "Ready",
        0x0051 => "Not ready",
        0x0052 => "Low on fluid",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sensor_has_a_unit() {
        // A temperature in tenths of a degree, from -20 to 100, and 0 to 80 when all is well.
        let mut data = vec![2, 0, 1, 1];
        for value in [-200i16, 1000, 0, 800] {
            data.extend(value.to_be_bytes());
        }
        data.push(0);
        data.extend(b"Head");
        let mut sensor = Sensor::parse(2, &data).unwrap();
        assert_eq!((&*sensor.name, sensor.unit), ("Head", "°C"));
        assert_eq!(sensor.normal, Some([0.0, 80.0]));
        sensor.set_value(2, &[2, 0xff, 0xce, 0, 0]);
        assert_eq!(sensor.value, Some(-5.0));
        sensor.set_value(2, &[1, 0, 1]);
        assert_eq!(sensor.value, None);
        assert_eq!(Sensor::parse(1, &data), None);
        for length in 0..12 {
            assert_eq!(Sensor::parse(2, &data[..length]), None);
        }
    }

    #[test]
    fn prefixes_are_powers_of_ten() {
        let exponents = [0, 1, 3, 4, 10, 0x11, 0x13, 0x14, 0x16].map(exponent);
        assert_eq!(exponents, [0, -1, -3, -6, -24, 1, 3, 6, 12]);
    }

    #[test]
    fn messages_go_away_once_they_are_over() {
        let mut messages = vec![];
        let message = |severity, id: u16| {
            let [high, low] = id.to_be_bytes();
            vec![0, 0, severity, high, low, 0, 0, 0, 0]
        };
        let mut add = |data: Vec<u8>| {
            add_messages(&mut messages, &data, |_| Some("Own".into()));
            let texts = messages.iter().map(|m| (m.severity, m.text.clone()));
            texts.collect::<Vec<_>>()
        };
        let hot = (Severity::Warning, "Too hot".to_owned());
        let own = (Severity::Error, "Own".to_owned());
        let both = [message(3, 0x21), message(4, 0x8001)].concat();
        assert_eq!(add(both), [hot.clone(), own.clone()]);
        assert_eq!(add(vec![1, 2, 3]), [hot, own.clone()]);
        assert_eq!(add(message(0x13, 0x21)), [own]);
    }
}
