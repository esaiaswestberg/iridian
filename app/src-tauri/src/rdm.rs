//! Shows the UI RDM devices next to the patch, and configures them.

mod code;
mod patch;

use std::collections::{BTreeSet, HashSet};

use iridian_core::{ShowGraph, UniverseId};
use iridian_project::files;
use iridian_show::{
    RdmInfo, Session,
    rdm::{Device, Setting, Severity},
};
use serde::{Deserialize, Serialize};

use crate::state::State;

#[derive(Default, Serialize)]
pub struct RdmView {
    /// Those that can have devices.
    outputs: Vec<OutputView>,
    /// By universe and address.
    devices: Vec<DeviceView>,
    /// The ids of fixtures that no device was found for.
    missing: Vec<String>,
}

#[derive(Serialize)]
struct OutputView {
    name: String,
    enabled: bool,
    searching: bool,
    /// How many devices that has found so far.
    found: usize,
    searched: bool,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceView {
    uid: String,
    universe: u32,
    /// Whether it has said what it is.
    known: bool,
    manufacturer: String,
    model: String,
    label: String,
    software: String,
    /// Nothing if it has no channels.
    address: Option<u16>,
    footprint: u16,
    /// The number of its mode.
    personality: u8,
    personalities: Vec<PersonalityView>,
    identifying: bool,
    has_label: bool,
    sensors: Vec<SensorView>,
    messages: Vec<MessageView>,
    hours: Option<u32>,
    lamp_hours: Option<u32>,
    /// Whether it is being told or asked something.
    busy: bool,
    /// What went wrong when it was last told or asked something.
    problem: Option<String>,
    patch: patch::Patch,
}

#[derive(Clone, Debug, Serialize)]
struct PersonalityView {
    number: u8,
    name: String,
    footprint: Option<u16>,
}

#[derive(Clone, Debug, Serialize)]
struct SensorView {
    name: String,
    value: Option<f64>,
    unit: &'static str,
    /// Whether the value is not as it should be.
    abnormal: bool,
}

#[derive(Clone, Debug, Serialize)]
struct MessageView {
    /// `advisory`, `warning` or `error`.
    severity: &'static str,
    text: String,
}

/// Something that can be changed on a device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum SettingView {
    Address(u16),
    Personality(u8),
    Label(String),
    Identify(bool),
}

impl From<SettingView> for Setting {
    fn from(view: SettingView) -> Self {
        match view {
            SettingView::Address(address) => Self::Address(address),
            SettingView::Personality(number) => Self::Personality(number),
            SettingView::Label(label) => Self::Label(label),
            SettingView::Identify(on) => Self::Identify(on),
        }
    }
}

impl From<&Device> for DeviceView {
    fn from(device: &Device) -> Self {
        let personalities = device.personalities.iter().map(|p| PersonalityView {
            number: p.number,
            name: p.name.clone(),
            footprint: p.footprint,
        });
        let sensors = device.sensors.iter().map(|sensor| SensorView {
            name: sensor.name.clone(),
            value: sensor.value,
            unit: sensor.unit,
            abnormal: match (sensor.value, sensor.normal) {
                (Some(value), Some([low, high])) => value < low || value > high,
                _ => false,
            },
        });
        let messages = device.messages.iter().map(|message| MessageView {
            severity: match message.severity {
                Severity::Advisory => "advisory",
                Severity::Warning => "warning",
                Severity::Error => "error",
            },
            text: message.text.clone(),
        });
        Self {
            uid: device.uid.to_string(),
            universe: device.universe.get(),
            known: device.info.is_some(),
            manufacturer: device.manufacturer.clone(),
            model: device.model.clone(),
            label: device.label.clone(),
            software: device.software.clone(),
            address: device.info.and_then(|info| info.address),
            footprint: device.info.map_or(0, |info| info.footprint),
            personality: device.info.map_or(0, |info| info.personality),
            personalities: personalities.collect(),
            identifying: device.identifying,
            has_label: device.has_label(),
            sensors: sensors.collect(),
            messages: messages.collect(),
            hours: device.hours,
            lamp_hours: device.lamp_hours,
            busy: device.busy > 0,
            problem: device.problem.as_ref().map(ToString::to_string),
            patch: patch::Patch::default(),
        }
    }
}

impl DeviceView {
    /// What to call it.
    fn name(&self) -> &str {
        let names = [&self.label, &self.model, &self.uid];
        let mut names = names.into_iter().filter(|name| !name.is_empty());
        names.next().map_or("", |name| name)
    }

    /// The mode that it is in.
    fn mode(&self) -> Option<&PersonalityView> {
        let mut modes = self.personalities.iter();
        modes.find(|mode| mode.number == self.personality)
    }

    /// Its first and its last channel, if it has any.
    fn channels(&self) -> Option<(u16, u16)> {
        let address = self.address?;
        let last = address.saturating_add(self.footprint.checked_sub(1)?);
        Some((address, last))
    }
}

impl RdmView {
    fn of(session: &Session) -> Self {
        Self::new(&session.rdm(), &session.show())
    }

    fn new(outputs: &[RdmInfo], show: &ShowGraph) -> Self {
        // Several outputs may have the same universe, and so the same devices.
        let mut seen = HashSet::new();
        let devices = outputs.iter().flat_map(|output| &output.state.devices);
        let devices = devices.filter(|device| seen.insert((device.universe, device.uid)));
        let mut devices: Vec<_> = devices.map(DeviceView::from).collect();
        devices.sort_by(|a, b| {
            let key = |device: &DeviceView| (device.universe, device.address.unwrap_or(u16::MAX));
            key(a).cmp(&key(b)).then_with(|| a.uid.cmp(&b.uid))
        });
        let searched = outputs.iter().filter(|output| {
            let state = &output.state;
            output.enabled && state.searched && !state.searching && state.error.is_none()
        });
        let searched: BTreeSet<_> = searched.flat_map(|o| o.universes.clone()).collect();
        let missing = patch::compare(&show.fixtures, &mut devices, &searched);
        let outputs = outputs.iter().map(|output| OutputView {
            name: output.output.clone(),
            enabled: output.enabled,
            searching: output.state.searching,
            found: output.state.found,
            searched: output.state.searched,
            error: output.state.error.clone(),
        });
        Self {
            outputs: outputs.collect(),
            devices,
            missing,
        }
    }
}

/// The devices, as far as they are known. This sends nothing.
#[tauri::command(async)]
pub fn rdm(state: tauri::State<State>) -> RdmView {
    let open = state.open.lock().unwrap();
    let open = open.as_ref();
    open.map(|open| RdmView::of(&open.session))
        .unwrap_or_default()
}

/// Looks for devices on all outputs. This changes nothing on them.
#[tauri::command]
pub fn search_rdm(state: tauri::State<State>) {
    if let Some(open) = &*state.open.lock().unwrap() {
        open.session.search_rdm();
    }
}

/// Changes something on a device. Without a setting, the device is just asked about itself again.
#[tauri::command]
pub fn tell_rdm(
    state: tauri::State<State>,
    universe: u32,
    uid: String,
    setting: Option<SettingView>,
) -> Result<(), String> {
    let open = state.open.lock().unwrap();
    let open = open.as_ref().ok_or("No project is open")?;
    let universe = UniverseId::new(universe).map_err(|e| e.to_string())?;
    let uid = uid.parse()?;
    match setting {
        Some(setting) => open.session.set_rdm(universe, uid, setting.into()),
        None => open.session.read_rdm(universe, uid),
    }
}

/// Code for the devices that are not patched.
#[tauri::command(async)]
pub fn rdm_code(state: tauri::State<State>) -> String {
    let (devices, show, project) = {
        let open = state.open.lock().unwrap();
        let Some(open) = &*open else {
            return String::new();
        };
        let session = &open.session;
        let devices = RdmView::of(session).devices;
        (devices, session.show(), session.project().to_owned())
    };
    code::generate(&devices, &show.fixtures, |file| {
        files::read(&project, file).ok()
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::fixtures::tests::open;

    /// A device with a mode of so many channels.
    pub fn device(model: &str, universe: u32, address: u16, footprint: u16) -> DeviceView {
        DeviceView {
            uid: format!("7ff0:{universe:04}{address:04}"),
            universe,
            known: true,
            manufacturer: "Generic".into(),
            model: model.into(),
            address: Some(address),
            footprint,
            personality: 1,
            personalities: vec![PersonalityView {
                number: 1,
                name: format!("{footprint}ch"),
                footprint: Some(footprint),
            }],
            ..DeviceView::default()
        }
    }

    pub const CODE: &str = "import { fixture } from '@iridian-dmx/sdk'
import {
  MovingWash,
  RgbwPar as Par,
} from '@iridian-dmx/fixtures-generic'
export const wash = fixture(MovingWash, { id: 'wash', patch: '1.1' })
export const par1 = fixture(Par, { id: 'par1', patch: '1.101', mode: '4ch' })
const pars = [2, 3].map((i) =>
  fixture(Par, { id: `par${i}`, patch: `1.${100 + i * 10}`, mode: '5ch' }),
)";

    #[test]
    fn unpatched_devices_become_code_that_works() {
        let (dir, session) = open(CODE);
        let show = session.show();
        let mut devices = vec![
            device("RGBW Par", 2, 1, 5),
            device("RGBW Par", 2, 6, 4),
            device("Moving Wash", 2, 101, 11),
        ];
        devices[1].label = "Back left".into();
        patch::compare(&show.fixtures, &mut devices, &BTreeSet::new());
        let read = |file: &str| fs::read_to_string(dir.path().join(file)).ok();
        let code = code::generate(&devices, &show.fixtures, read);
        let (_dir, session) = open(&code);
        let show = session.show();
        let fixtures: Vec<_> = show
            .fixtures
            .iter()
            .map(|f| (&*f.id, f.universe.get(), f.address, f.channels.len()))
            .collect();
        let expected = [
            ("rgbwPar1", 2, 1, 5),
            ("backLeft1", 2, 6, 4),
            ("movingWash1", 2, 101, 11),
        ];
        assert_eq!(fixtures, expected, "{code}");
    }

    #[test]
    fn settings_come_from_the_ui() {
        let parse = |json| serde_json::from_str::<SettingView>(json).unwrap();
        let address = parse(r#"{ "type": "address", "value": 12 }"#);
        assert_eq!(address, SettingView::Address(12));
        let identify = parse(r#"{ "type": "identify", "value": true }"#);
        assert_eq!(identify, SettingView::Identify(true));
    }
}
