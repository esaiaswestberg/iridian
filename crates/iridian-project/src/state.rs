//! What is kept between launches.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where it is kept.
pub const STATE_FILE: &str = ".iridian/state.json";
/// Where it is moved if it makes no sense.
const DAMAGED_FILE: &str = ".iridian/state.damaged.json";

/// What is kept between launches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedState {
    /// The values of controls, by the name of their surface and their id.
    pub controls: BTreeMap<String, BTreeMap<String, Value>>,
}

impl SavedState {
    /// Empty if there is none. If it cannot be read, it is moved out of the way, if possible.
    pub fn load(project: &Path) -> io::Result<Self> {
        let path = project.join(STATE_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        serde_json::from_str(&text).map_err(|error| {
            let _ = fs::rename(&path, project.join(DAMAGED_FILE));
            io::Error::new(io::ErrorKind::InvalidData, error)
        })
    }

    /// Whatever happens meanwhile, the file has either what it had before or all of this.
    pub fn save(&self, project: &Path) -> io::Result<()> {
        let path = project.join(STATE_FILE);
        let temporary = path.with_extension("json.new");
        fs::create_dir_all(project.join(".iridian"))?;
        let mut file = File::create(&temporary)?;
        file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temporary, &path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_can_be_loaded() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(SavedState::load(dir.path()).unwrap(), SavedState::default());
        let mut state = SavedState::default();
        for value in [Value::from(0.1 + 0.2), Value::from("text")] {
            let main = state.controls.entry("Main".into()).or_default();
            main.insert("Master".into(), value);
            state.save(dir.path()).unwrap();
            assert_eq!(SavedState::load(dir.path()).unwrap(), state);
        }
        assert_eq!(
            fs::read_dir(dir.path().join(".iridian")).unwrap().count(),
            1
        );
    }

    #[test]
    fn a_damaged_file_is_an_error_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".iridian")).unwrap();
        fs::write(dir.path().join(STATE_FILE), "{ \"controls\": ").unwrap();
        assert!(SavedState::load(dir.path()).is_err());
        assert_eq!(SavedState::load(dir.path()).unwrap(), SavedState::default());
        let damaged = fs::read_to_string(dir.path().join(DAMAGED_FILE)).unwrap();
        assert_eq!(damaged, "{ \"controls\": ");
    }
}
