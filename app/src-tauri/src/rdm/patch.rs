//! Compares devices with the patch.

use std::collections::{BTreeSet, HashSet};

use iridian_core::Fixture;
use iridian_fixtures::FixtureDefinition;
use serde::Serialize;

use super::{DeviceView, SettingView};

/// How a device is patched.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Patch {
    /// The id of the fixture that it is, or that it could be.
    pub fixture: Option<String>,
    /// Whether nothing in the show uses its channels.
    pub unpatched: bool,
    pub problems: Vec<Mismatch>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mismatch {
    pub text: String,
    /// What to change on the device, and how to call that.
    pub fix: Option<(String, SettingView)>,
}

/// Finds out how devices are patched. Returns the ids of fixtures that have no device, in universes that all devices
/// are known of.
pub fn compare(
    fixtures: &[Fixture],
    devices: &mut [DeviceView],
    searched: &BTreeSet<u32>,
) -> Vec<String> {
    // Positions of fixtures that have a device.
    let mut taken = HashSet::new();
    // Positions of devices that could be another fixture.
    let mut lost = Vec::new();

    for i in 0..devices.len() {
        let device = &devices[i];
        if !device.known || device.footprint == 0 {
            continue;
        }
        let mut patch = Patch::default();
        let same_place =
            |f: &Fixture| f.universe.get() == device.universe && Some(f.address) == device.address;
        match fixtures.iter().position(same_place) {
            Some(position) => {
                let fixture = &fixtures[position];
                patch.fixture = Some(fixture.id.clone());
                patch.problems.extend(wrong_mode(device, fixture));
                if !taken.insert(position) {
                    patch.problems.extend(same_address(devices, i));
                    lost.push(i);
                }
            }
            None => lost.push(i),
        }
        devices[i].patch = patch;
    }

    let mut overlapped = HashSet::new();
    for i in lost {
        let device = &devices[i];
        let mut patch = device.patch.clone();
        let shared = patch.fixture.is_some();
        let here = |f: &Fixture| f.universe.get() == device.universe;
        let overlaps = |f: &Fixture| {
            let channels = device.channels();
            here(f) && channels.is_some_and(|(first, last)| f.address <= last && first <= f.end())
        };
        let overlapping = fixtures.iter().position(overlaps).filter(|_| !shared);
        let could_be = |position: &usize| {
            let fixture = &fixtures[*position];
            let same_size = fixture.channels.len() == usize::from(device.footprint);
            let is_free = here(fixture) && !taken.contains(position);
            let is_near = overlapping == Some(*position) && same_size;
            is_free && (is_near || is_kind(device, &fixture.definition))
        };
        // Rather one that it is already close to.
        let mut candidates = overlapping.into_iter().chain(0..fixtures.len());
        if let Some(position) = candidates.find(could_be) {
            taken.insert(position);
            let fixture = &fixtures[position];
            let place = format!("{}.{}", fixture.universe, fixture.address);
            patch.problems.push(Mismatch {
                text: match device.address {
                    _ if shared => format!("Could be {}, which is patched at {place}", fixture.id),
                    Some(address) => format!(
                        "Is at {}.{address}, but {} is patched at {place}",
                        device.universe, fixture.id
                    ),
                    None => format!("Has no address, but {} is patched at {place}", fixture.id),
                },
                fix: Some((
                    format!("Set address {}", fixture.address),
                    SettingView::Address(fixture.address),
                )),
            });
            patch.fixture = Some(fixture.id.clone());
        } else if let Some(position) = overlapping {
            overlapped.insert(position);
            let fixture = &fixtures[position];
            patch.problems.push(Mismatch {
                text: format!(
                    "Uses channels of {}, which is patched at {}.{}–{}",
                    fixture.id,
                    fixture.universe,
                    fixture.address,
                    fixture.end()
                ),
                fix: None,
            });
        } else if !shared {
            patch.unpatched = device.address.is_some();
            if !patch.unpatched {
                patch.problems.push(Mismatch {
                    text: "Has no address".into(),
                    fix: None,
                });
            }
            patch.problems.extend(same_address(devices, i));
        }
        devices[i].patch = patch;
    }

    let missing = fixtures.iter().enumerate().filter(|(position, fixture)| {
        searched.contains(&fixture.universe.get())
            && !taken.contains(position)
            && !overlapped.contains(position)
    });
    missing.map(|(_, fixture)| fixture.id.clone()).collect()
}

/// Whether one of the devices before it has the same address.
fn same_address(devices: &[DeviceView], i: usize) -> Option<Mismatch> {
    let device = &devices[i];
    let address = device.address?;
    let mut others = devices[..i].iter();
    let other = others.find(|d| {
        d.known && d.footprint > 0 && (d.universe, d.address) == (device.universe, Some(address))
    })?;
    Some(Mismatch {
        text: format!("Has the same address as {}", other.name()),
        fix: None,
    })
}

/// What is wrong with the mode of a device that has the address of a fixture.
fn wrong_mode(device: &DeviceView, fixture: &Fixture) -> Option<Mismatch> {
    let channels = fixture.channels.len();
    let name = device.mode().map_or("", |mode| &mode.name);
    let text = if usize::from(device.footprint) != channels {
        format!(
            "Has {} channels, but {} is patched with {channels} (mode {})",
            device.footprint, fixture.id, fixture.mode
        )
    } else {
        // As many channels, but they may be others.
        let is_other = |mode: &String| is_same(mode, name) && !is_same(mode, &fixture.mode);
        if !fixture.definition.modes.keys().any(is_other) {
            return None;
        }
        format!(
            "Is in mode {name}, but {} is patched in mode {}",
            fixture.id, fixture.mode
        )
    };
    let fitting = device.personalities.iter().filter(|mode| {
        mode.number != device.personality && mode.footprint.map(usize::from) == Some(channels)
    });
    let fitting: Vec<_> = fitting.collect();
    let same_name = fitting.iter().find(|m| is_same(&m.name, &fixture.mode));
    let fix = same_name.or(match &fitting[..] {
        // If there are several, it is not clear which.
        [only] => Some(only),
        _ => None,
    });
    Some(Mismatch {
        text,
        fix: fix.map(|mode| {
            let name = match &*mode.name {
                "" => mode.number.to_string(),
                name => name.into(),
            };
            let setting = SettingView::Personality(mode.number);
            (format!("Set mode {name}"), setting)
        }),
    })
}

/// Whether a definition is that of a device, going by their names.
pub fn is_kind(device: &DeviceView, definition: &FixtureDefinition) -> bool {
    let [own, other] = [&device.manufacturer, &definition.manufacturer].map(|name| plain(name));
    // Companies have long and short names.
    let same_maker = own.contains(&other) || other.contains(&own);
    same_maker && is_same(&device.model, &definition.name)
}

/// Whether two names are the same but for how they are written.
pub fn is_same(a: &str, b: &str) -> bool {
    let a = plain(a);
    !a.is_empty() && a == plain(b)
}

fn plain(name: &str) -> String {
    let name = name.chars().filter(|c| c.is_alphanumeric());
    name.flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            PersonalityView,
            tests::{CODE, device},
        },
        *,
    };
    use crate::fixtures::tests::open;

    fn check(devices: &mut [DeviceView], searched: &[u32]) -> Vec<String> {
        let (_dir, session) = open(CODE);
        let searched = searched.iter().copied().collect();
        compare(&session.show().fixtures, devices, &searched)
    }

    fn texts(device: &DeviceView) -> Vec<&str> {
        let problems = device.patch.problems.iter();
        problems.map(|problem| &*problem.text).collect()
    }

    #[test]
    fn devices_that_are_as_patched_are_fine() {
        let mut devices = [
            device("Moving Wash", 1, 1, 11),
            // The name does not matter.
            device("XY 1000", 1, 101, 4),
            device("RGBW Par", 1, 120, 5),
        ];
        let missing = check(&mut devices, &[1]);
        for (device, id) in devices.iter().zip(["wash", "par1", "par2"]) {
            let expected = Patch {
                fixture: Some(id.into()),
                ..Patch::default()
            };
            assert_eq!(device.patch, expected);
        }
        assert_eq!(missing, ["par3"]);
        assert!(check(&mut devices, &[2]).is_empty(), "not looked for there");
    }

    #[test]
    fn a_wrong_mode_is_found() {
        let mut devices = [device("RGBW Par", 1, 101, 5)];
        devices[0].personality = 2;
        devices[0].personalities = [(1, "4 ch", 4), (2, "5 ch", 5)]
            .map(|(number, name, footprint)| PersonalityView {
                number,
                name: name.into(),
                footprint: Some(footprint),
            })
            .into();
        check(&mut devices, &[]);
        let patch = &devices[0].patch;
        assert_eq!(patch.fixture.as_deref(), Some("par1"));
        let text = "Has 5 channels, but par1 is patched with 4 (mode 4ch)";
        assert_eq!(texts(&devices[0]), [text]);
        let fix = ("Set mode 4 ch".to_owned(), SettingView::Personality(1));
        assert_eq!(patch.problems[0].fix, Some(fix));
    }

    #[test]
    fn a_wrong_address_is_found() {
        let mut devices = [
            device("RGBW Par", 1, 101, 4),
            device("RGBW Par", 1, 300, 5),
            // Not the same name, but nearly the same channels.
            device("XY 1000", 1, 2, 11),
        ];
        let missing = check(&mut devices, &[1]);
        assert!(texts(&devices[0]).is_empty());
        let text = "Is at 1.300, but par2 is patched at 1.120";
        assert_eq!(texts(&devices[1]), [text]);
        let fix = ("Set address 120".to_owned(), SettingView::Address(120));
        assert_eq!(devices[1].patch.problems[0].fix, Some(fix));
        let text = "Is at 1.2, but wash is patched at 1.1";
        assert_eq!(texts(&devices[2]), [text]);
        assert_eq!(missing, ["par3"]);
    }

    #[test]
    fn devices_at_the_same_address_are_found() {
        let mut devices = [1, 2].map(|_| device("RGBW Par", 1, 120, 5));
        devices[0].label = "Left".into();
        check(&mut devices, &[]);
        assert!(texts(&devices[0]).is_empty());
        let expected = [
            "Has the same address as Left",
            "Could be par1, which is patched at 1.101",
        ];
        assert_eq!(texts(&devices[1]), expected);

        // Also where there is no fixture.
        let mut devices = [1, 2].map(|_| device("Strobe", 2, 50, 2));
        check(&mut devices, &[]);
        assert!(texts(&devices[0]).is_empty());
        assert_eq!(texts(&devices[1]), ["Has the same address as Strobe"]);
    }

    #[test]
    fn unpatched_devices_are_found() {
        let mut devices = [
            device("Strobe", 1, 200, 2),
            // The last channel of the wash is 11.
            device("Strobe", 1, 11, 2),
            device("RGBW Par", 2, 101, 4),
            device("Splitter", 1, 1, 0),
            device("Unknown", 1, 500, 2),
        ];
        devices[3].address = None;
        devices[4].known = false;
        check(&mut devices, &[]);
        let unpatched = devices.each_ref().map(|d| d.patch.unpatched);
        assert_eq!(unpatched, [true, false, true, false, false]);
        assert!(texts(&devices[0]).is_empty());
        let text = "Uses channels of wash, which is patched at 1.1–11";
        assert_eq!(texts(&devices[1]), [text]);
        assert_eq!(devices[3].patch, Patch::default());
        assert_eq!(devices[4].patch, Patch::default());
    }
}
