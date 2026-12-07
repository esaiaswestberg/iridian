//! Anyma uDMX and clones, which are not serial ports.

use iridian_core::Slots;
use nusb::{
    MaybeFuture,
    transfer::{ControlOut, ControlType, Recipient, TransferError},
};

use super::{
    Link, WRITE_TIMEOUT,
    devices::{self, Device, UsbKind},
};
use crate::OutputError;

const SET_CHANNEL_RANGE: u8 = 2;

pub(super) struct UdmxLink(nusb::Device);

impl UdmxLink {
    pub fn open(serial: Option<&str>) -> Result<Self, OutputError> {
        let failed = |e: nusb::Error| OutputError(e.to_string());
        let infos = nusb::list_devices().wait().map_err(failed)?;
        // A serial number alone is not enough, as nothing else must get these messages.
        let udmx: Vec<_> = infos
            .map(|info| (Device::from(&info), info))
            .filter(|(device, _)| UsbKind::Udmx.recognises(device))
            .collect();
        let (devices, infos): (Vec<_>, Vec<_>) = udmx.into_iter().unzip();
        let found = devices::choose(UsbKind::Udmx, serial, &devices).map_err(OutputError)?;
        let index = devices.iter().position(|d| std::ptr::eq(d, found));
        let info = &infos[index.expect("it is one of these")];
        Ok(Self(info.open().wait().map_err(failed)?))
    }
}

impl From<&nusb::DeviceInfo> for Device {
    fn from(info: &nusb::DeviceInfo) -> Self {
        let lower = |text: Option<&str>| text.unwrap_or_default().to_lowercase();
        Self {
            path: String::new(),
            id: (info.vendor_id(), info.product_id()),
            serial: lower(info.serial_number()),
            manufacturer: lower(info.manufacturer_string()),
            product: lower(info.product_string()),
        }
    }
}

impl Link for UdmxLink {
    fn send(&mut self, ports: &[Option<&Slots>]) -> Result<(), OutputError> {
        let Some(slots) = ports.first().copied().flatten() else {
            return Ok(());
        };
        match self.0.control_out(request(slots), WRITE_TIMEOUT).wait() {
            // They sometimes answer with this after a frame that they did take.
            Ok(()) | Err(TransferError::Stall) => Ok(()),
            Err(error) => Err(OutputError(error.to_string())),
        }
    }
}

fn request(slots: &Slots) -> ControlOut<'_> {
    ControlOut {
        control_type: ControlType::Vendor,
        recipient: Recipient::Device,
        request: SET_CHANNEL_RANGE,
        // How many channels, and the first.
        value: slots.len() as u16,
        index: 0,
        data: slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_sets_all_channels() {
        let slots: Slots = std::array::from_fn(|i| i as u8);
        let request = request(&slots);
        assert_eq!((request.request, request.value, request.index), (2, 512, 0));
        assert_eq!(request.data, slots);
    }
}
