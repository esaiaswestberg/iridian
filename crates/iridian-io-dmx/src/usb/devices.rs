//! Finds interfaces among the USB devices.

use serialport::SerialPortType;

use crate::OutputError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbKind {
    EnttecPro,
    Dmxking,
    Eurolite,
    OpenDmx,
    Udmx,
}

impl UsbKind {
    /// How many universes an interface can have.
    pub fn max_universes(self) -> usize {
        match self {
            Self::EnttecPro | Self::Eurolite | Self::OpenDmx | Self::Udmx => 1,
            Self::Dmxking => 2,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::EnttecPro => "Enttec DMX USB Pro",
            Self::Dmxking => "DMXking interface",
            Self::Eurolite => "Eurolite USB-DMX512 PRO",
            Self::OpenDmx => "Open DMX interface",
            Self::Udmx => "uDMX",
        }
    }

    /// Whether a device is surely of this kind. Most use the same USB ids as any other serial
    /// adapter, so it takes more than those.
    pub(super) fn recognises(self, device: &Device) -> bool {
        match self {
            // "DMX USB PRO" or "DMX USB PRO Mk2". Also the product name of some DMXking interfaces.
            Self::EnttecPro => device.product.contains("dmx usb pro") && !device.is_dmxking(),
            Self::Dmxking => device.is_dmxking(),
            // The MK2 looks like any other serial adapter.
            Self::Eurolite => device.id == EUROLITE,
            // Most also look like any other serial adapter.
            Self::OpenDmx => device.product.contains("open dmx"),
            // Many hobby devices have this id.
            Self::Udmx => device.id == UDMX && device.product.contains("udmx"),
        }
    }
}

/// The ultraDMX MAX, which has an id of its own.
const DMXKING_MAX: (u16, u16) = (0x1fc9, 0x0094);

const SERIAL_ADAPTER: (u16, u16) = (0x0403, 0x6001);
const UDMX: (u16, u16) = (0x16c0, 0x05dc);
const EUROLITE: (u16, u16) = (0x04d8, 0xfa63);

/// A USB device. The texts are in lower case.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Device {
    /// Of the serial port.
    pub path: String,
    /// Vendor and product.
    pub id: (u16, u16),
    pub serial: String,
    pub manufacturer: String,
    pub product: String,
}

impl Device {
    /// Those with a serial port.
    pub fn serial() -> Result<Vec<Self>, OutputError> {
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
    devices: &'a [Device],
) -> Result<&'a Device, String> {
    if let Some(serial) = wanted {
        let found = devices.iter().find(|d| d.serial == serial.to_lowercase());
        return found
            .ok_or_else(|| format!("there is no USB device with serial number '{serial}'"));
    }
    let found: Vec<_> = devices.iter().filter(|d| kind.recognises(d)).collect();
    match found[..] {
        [] => {
            let mut error = format!("no {} was found", kind.name());
            // It may be one of those that cannot be told from a device that is not for DMX at all.
            let adapters = devices.iter().filter(|d| d.id == SERIAL_ADAPTER);
            let others = [UsbKind::EnttecPro, UsbKind::Dmxking];
            let serials: Vec<_> = adapters
                .filter(|d| !others.iter().any(|kind| kind.recognises(d)))
                .map(|d| d.serial.to_uppercase())
                .collect();
            if matches!(kind, UsbKind::Eurolite | UsbKind::OpenDmx) && !serials.is_empty() {
                error += ". If it is one of these, set `device` to its serial number: ";
                error += &serials.join(", ");
            }
            Err(error)
        }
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

    fn device(manufacturer: &str, product: &str, serial: &str) -> Device {
        Device {
            id: SERIAL_ADAPTER,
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
        assert_eq!(error, "no Enttec DMX USB Pro was found");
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
    fn a_plain_serial_adapter_is_only_used_if_asked_for() {
        let devices = [
            device("ftdi", "ft232r usb uart", "a1"),
            device("enttec", "dmx usb pro", "en2"),
        ];
        let error = choose(UsbKind::OpenDmx, None, &devices).unwrap_err();
        assert!(error.ends_with("serial number: A1"), "{error}");
        let found = choose(UsbKind::OpenDmx, Some("A1"), &devices);
        assert_eq!(found, Ok(&devices[0]));
    }

    #[test]
    fn a_udmx_is_not_mistaken_for_another_device_with_its_id() {
        let mut other = device("someone", "usbasp", "a1");
        let mut udmx = device("www.anyma.ch", "udmx", "");
        (other.id, udmx.id) = (UDMX, UDMX);
        let devices = [other, udmx.clone()];
        assert_eq!(choose(UsbKind::Udmx, None, &devices), Ok(&udmx));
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
