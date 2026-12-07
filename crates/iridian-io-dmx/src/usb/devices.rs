//! Finds interfaces among the serial ports.

use serialport::SerialPortType;

use crate::OutputError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbKind {
    EnttecPro,
    Dmxking,
    Eurolite,
}

impl UsbKind {
    /// How many universes an interface can have.
    pub fn max_universes(self) -> usize {
        match self {
            Self::EnttecPro | Self::Eurolite => 1,
            Self::Dmxking => 2,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::EnttecPro => "Enttec DMX USB Pro",
            Self::Dmxking => "DMXking interface",
            Self::Eurolite => "Eurolite USB-DMX512 PRO",
        }
    }

    /// Whether a device is surely of this kind. Most use the same USB ids as any other serial
    /// adapter, so it takes more than those.
    fn recognises(self, device: &SerialDevice) -> bool {
        match self {
            // "DMX USB PRO" or "DMX USB PRO Mk2". Also the product name of some DMXking interfaces.
            Self::EnttecPro => device.product.contains("dmx usb pro") && !device.is_dmxking(),
            Self::Dmxking => device.is_dmxking(),
            // The MK2 looks like any other serial adapter.
            Self::Eurolite => device.id == EUROLITE,
        }
    }
}

/// The ultraDMX MAX, which has an id of its own.
const DMXKING_MAX: (u16, u16) = (0x1fc9, 0x0094);

const EUROLITE: (u16, u16) = (0x04d8, 0xfa63);

/// A USB device with a serial port. The texts are in lower case.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SerialDevice {
    pub path: String,
    /// Vendor and product.
    pub id: (u16, u16),
    pub serial: String,
    pub manufacturer: String,
    pub product: String,
}

impl SerialDevice {
    pub fn all() -> Result<Vec<Self>, OutputError> {
        let ports = serialport::available_ports().map_err(|e| OutputError(e.to_string()))?;
        let devices = ports.into_iter().filter_map(|port| match port.port_type {
            // On macOS each port is listed twice. Opening `tty` would wait for a modem to answer.
            SerialPortType::UsbPort(usb) if !port.port_name.starts_with("/dev/tty.") => {
                let lower = |text: Option<String>| text.unwrap_or_default().to_lowercase();
                Some(Self {
                    path: port.port_name,
                    id: (usb.vid, usb.pid),
                    serial: lower(usb.serial_number),
                    manufacturer: lower(usb.manufacturer),
                    product: lower(usb.product),
                })
            }
            _ => None,
        });
        Ok(devices.collect())
    }

    fn is_dmxking(&self) -> bool {
        self.manufacturer.contains("dmxking")
            || self.product.contains("ultradmx")
            || self.id == DMXKING_MAX
    }
}

/// The device with the wanted serial number, or else the only one of its kind.
pub(super) fn choose<'a>(
    kind: UsbKind,
    wanted: Option<&str>,
    devices: &'a [SerialDevice],
) -> Result<&'a SerialDevice, String> {
    if let Some(serial) = wanted {
        let found = devices.iter().find(|d| d.serial == serial.to_lowercase());
        return found
            .ok_or_else(|| format!("there is no USB device with serial number '{serial}'"));
    }
    let found: Vec<_> = devices.iter().filter(|d| kind.recognises(d)).collect();
    match found[..] {
        [] => Err(format!("no {} is plugged in", kind.name())),
        [device] => Ok(device),
        // Guessing could send a universe to the wrong fixtures.
        _ => {
            let serials: Vec<_> = found.iter().map(|d| d.serial.to_uppercase()).collect();
            Err(format!(
                "there are several of these. Set `device` to a serial number: {}",
                serials.join(", ")
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(manufacturer: &str, product: &str, serial: &str) -> SerialDevice {
        SerialDevice {
            id: (0x0403, 0x6001),
            path: format!("/dev/cu.usbserial-{serial}"),
            serial: serial.into(),
            manufacturer: manufacturer.into(),
            product: product.into(),
        }
    }

    #[test]
    fn an_enttec_pro_is_found_among_other_devices() {
        let devices = [
            device("ftdi", "ft232r usb uart", "a1"),
            device("dmxking", "dmx usb pro", "b2"),
            device("enttec", "dmx usb pro mk2", "en3"),
        ];
        let found = choose(UsbKind::EnttecPro, None, &devices).unwrap();
        assert_eq!(found.serial, "en3");
        let error = choose(UsbKind::EnttecPro, None, &devices[..2]).unwrap_err();
        assert_eq!(error, "no Enttec DMX USB Pro is plugged in");
    }

    #[test]
    fn dmxking_interfaces_are_found() {
        let pro = device("enttec", "dmx usb pro", "en1");
        let mut max = device("", "", "c3");
        max.id = DMXKING_MAX;
        for dmxking in [
            device("dmxking.com", "dmx usb pro", "a1"),
            device("ftdi", "ultradmx micro", "b2"),
            max,
        ] {
            let devices = [pro.clone(), dmxking.clone()];
            assert_eq!(choose(UsbKind::Dmxking, None, &devices), Ok(&dmxking));
            assert_eq!(choose(UsbKind::EnttecPro, None, &devices), Ok(&pro));
        }
    }

    #[test]
    fn a_eurolite_is_found_unless_it_is_an_mk2() {
        let mut first = device("eurolite", "eurolite dmx512 pro", "");
        first.id = EUROLITE;
        let mk2 = device("ftdi", "ft232r usb uart", "a1");
        let devices = [mk2.clone(), first.clone()];
        assert_eq!(choose(UsbKind::Eurolite, None, &devices), Ok(&first));
        choose(UsbKind::Eurolite, None, &devices[..1]).unwrap_err();
        assert_eq!(choose(UsbKind::Eurolite, Some("A1"), &devices), Ok(&mk2));
    }

    #[test]
    fn a_serial_number_picks_one_of_several() {
        let devices = [
            device("enttec", "dmx usb pro", "en1"),
            device("enttec", "dmx usb pro", "en2"),
        ];
        let error = choose(UsbKind::EnttecPro, None, &devices).unwrap_err();
        assert!(error.ends_with("EN1, EN2"), "{error}");
        let found = choose(UsbKind::EnttecPro, Some("EN2"), &devices).unwrap();
        assert_eq!(found.serial, "en2");
        let error = choose(UsbKind::EnttecPro, Some("EN3"), &devices).unwrap_err();
        assert!(error.contains("'EN3'"), "{error}");
    }
}
