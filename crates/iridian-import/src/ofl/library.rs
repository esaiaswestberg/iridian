//! A copy of the whole library.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Origin, convert, manufacturer_of_key};
use crate::{
    import::{Import, ImportError},
    zip::Zip,
};

/// From here, as a zip file.
pub const URL: &str = "https://open-fixture-library.org/download.ofl";

/// The largest file had a quarter of this in 2026.
const MAX_FILE: usize = 4_000_000;

/// There were 653 in 2026.
const MAX_FIXTURES: usize = 20_000;

/// All fixtures of the library, as it can be downloaded.
pub struct OflLibrary {
    zip: Vec<u8>,
    entries: Vec<Entry>,
}

/// A fixture of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Such as `martin/mac-aura`.
    pub key: String,
    pub manufacturer: String,
    pub name: String,
    pub categories: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    name: String,
    #[serde(default)]
    categories: Vec<String>,
    redirect_to: Option<String>,
}

#[derive(Deserialize)]
struct Manufacturer {
    name: String,
}

impl OflLibrary {
    /// Reads what is in it. The error is a message for people.
    pub fn new(zip: Vec<u8>) -> Result<Self, String> {
        let files = Zip::new(&zip)?;
        let names = manufacturers(&files);
        let mut entries = Vec::new();
        for file in files.names() {
            let Some((manufacturer, fixture)) = keys(file) else {
                continue;
            };
            // Those that cannot be read are left out: the rest is fine.
            let Ok(json) = files.read(file, MAX_FILE) else {
                continue;
            };
            let Ok(summary) = serde_json::from_slice::<Summary>(&json) else {
                continue;
            };
            if summary.redirect_to.is_some() {
                continue;
            }
            entries.push(Entry {
                key: format!("{manufacturer}/{fixture}"),
                manufacturer: name_of(&names, manufacturer),
                name: summary.name,
                categories: summary.categories,
            });
            if entries.len() == MAX_FIXTURES {
                break;
            }
        }
        if entries.is_empty() {
            return Err("there are no fixtures in it".into());
        }
        let order = |entry: &Entry| (entry.manufacturer.to_lowercase(), entry.name.to_lowercase());
        entries.sort_by_cached_key(order);
        Ok(Self { zip, entries })
    }

    /// All fixtures, by manufacturer and name.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Converts one.
    pub fn import(&self, key: &str) -> Result<Import, ImportError> {
        let files = Zip::new(&self.zip).map_err(ImportError::Damaged)?;
        let file = files.names().find(|file| {
            keys(file).is_some_and(|(manufacturer, fixture)| {
                key.split_once('/') == Some((manufacturer, fixture))
            })
        });
        let file = file.ok_or_else(|| ImportError::Damaged(format!("there is no {key} in it")))?;
        let json = files.read(file, MAX_FILE).map_err(ImportError::Damaged)?;
        let json = String::from_utf8(json).map_err(|e| ImportError::Damaged(e.to_string()))?;
        let keys = keys(file);
        let manufacturer = keys.map_or("", |(manufacturer, _)| manufacturer);
        convert(
            &json,
            Some(Origin {
                manufacturer: &name_of(&manufacturers(&files), manufacturer),
                keys,
            }),
        )
    }
}

/// What the manufacturer and the fixture of a file are called in links. Nothing if it is something else.
fn keys(file: &str) -> Option<(&str, &str)> {
    let (manufacturer, fixture) = file.split_once('/')?;
    let fixture = fixture.strip_suffix(".json")?;
    let fine = |key: &str| {
        let fine = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
        !key.is_empty() && key.bytes().all(fine)
    };
    (fine(manufacturer) && fine(fixture)).then_some((manufacturer, fixture))
}

fn manufacturers(files: &Zip) -> BTreeMap<String, serde_json::Value> {
    let json = files.read("manufacturers.json", MAX_FILE).ok();
    json.and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

fn name_of(names: &BTreeMap<String, serde_json::Value>, key: &str) -> String {
    let manufacturer = names
        .get(key)
        .and_then(|value| Manufacturer::deserialize(value).ok());
    manufacturer.map_or_else(|| manufacturer_of_key(key), |m| m.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::zip;

    const SPOT: &[u8] = br#"{ "name": "Spot", "categories": ["Moving Head"],
        "availableChannels": { "Dimmer": { "capability": { "type": "Intensity" } } },
        "modes": [{ "name": "One", "shortName": "1ch", "channels": ["Dimmer"] }] }"#;

    #[test]
    fn all_fixtures_are_found() {
        let library = OflLibrary::new(zip(&[
            (
                "manufacturers.json",
                br#"{ "$schema": "x", "acme": { "name": "ACME!" } }"#,
            ),
            ("acme/spot.json", SPOT),
            ("aa-bb/spot.json", SPOT),
            ("acme/", b""),
            ("acme/damaged.json", b"{"),
            (
                "acme/old.json",
                br#"{ "name": "x", "modes": [], "redirectTo": "acme/spot" }"#,
            ),
            ("../acme/evil.json", SPOT),
            ("acme/..json", SPOT),
            ("acme/a/b.json", SPOT),
        ]))
        .unwrap();
        let keys: Vec<_> = library.entries().iter().map(|e| &*e.key).collect();
        assert_eq!(keys, ["aa-bb/spot", "acme/spot"]);
        let entry = &library.entries()[1];
        assert_eq!((&*entry.manufacturer, &*entry.name), ("ACME!", "Spot"));
        assert_eq!(library.entries()[0].manufacturer, "Aa Bb");

        let import = library.import("acme/spot").unwrap();
        assert_eq!(import.path(), "fixtures/ofl/acme/spot.ts");
        assert!(import.origin[0].ends_with("https://open-fixture-library.org/acme/spot"));
        assert!(library.import("../acme/evil").is_err());
        assert!(library.import("manufacturers").is_err());
    }

    #[test]
    fn something_else_is_an_error() {
        assert!(OflLibrary::new(b"<html>".to_vec()).is_err());
        assert!(OflLibrary::new(zip(&[("a.txt", b"x")])).is_err());
    }

    /// With `OFL_ZIP` set to a download, all of it. It is not in the repository.
    #[test]
    fn all_of_a_download_can_be_imported() {
        let Some(path) = std::env::var_os("OFL_ZIP") else {
            return;
        };
        let library = OflLibrary::new(std::fs::read(path).unwrap()).unwrap();
        assert!(library.entries().len() > 600);
        for entry in library.entries() {
            library
                .import(&entry.key)
                .unwrap_or_else(|e| panic!("{}: {e}", entry.key));
        }
    }
}
