//! What the user has chosen, in `settings.json` in the app's config directory.

use std::{path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};

use crate::{appearance::Theme, files, shortcuts::Shortcuts};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub shortcuts: Shortcuts,
    pub theme: Theme,
    /// How large everything in the window is, in percent.
    pub scale: u16,
    /// Whether to look for updates.
    pub check_updates: bool,
    /// Whether AI assistants may program the open project, through the MCP server.
    pub ai_integration: bool,
    /// Where the MCP server listens, on 127.0.0.1.
    pub ai_port: u16,
    /// The programs that projects name to analyse songs with, which the user has allowed to run.
    pub allowed_providers: Vec<AllowedProvider>,
}

/// A program that a project names to analyse songs with, which the user has allowed to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedProvider {
    pub project: PathBuf,
    /// As it is written in `iridian.json`.
    pub command: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts: Shortcuts::default(),
            theme: Theme::default(),
            scale: 100,
            check_updates: true,
            ai_integration: false,
            ai_port: iridian_mcp::DEFAULT_PORT,
            allowed_providers: Vec::new(),
        }
    }
}

/// The settings, and where they are kept.
pub struct Store {
    file: PathBuf,
    settings: Mutex<Settings>,
}

impl Store {
    /// Reads them. What cannot be read is as it is by default.
    pub fn load(file: PathBuf) -> Self {
        let json = files::read(&file).ok().flatten();
        let settings = json.and_then(|json| serde_json::from_str(&json).ok());
        Self {
            file,
            settings: Mutex::new(settings.unwrap_or_default()),
        }
    }

    pub fn get(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// Changes and saves them.
    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut settings = self.settings.lock().unwrap();
        change(&mut settings);
        let json = serde_json::to_string_pretty(&*settings).map_err(|e| e.to_string())?;
        files::write(&self.file, &json).map_err(|e| format!("Could not save the settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Action;

    #[test]
    fn they_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let store = Store::load(file.clone());
        assert_eq!(store.get(), Settings::default());
        store
            .change(|settings| *settings.shortcuts.get_mut(Action::Blackout) = None)
            .unwrap();
        assert_ne!(store.get(), Settings::default());
        assert_eq!(Store::load(file.clone()).get(), store.get());
        std::fs::write(&file, "{").unwrap();
        assert_eq!(Store::load(file.clone()).get(), Settings::default());
        // From an earlier or a later version.
        std::fs::write(&file, r#"{ "shortcuts": { "blackout": null }, "new": 1 }"#).unwrap();
        assert_eq!(Store::load(file).get(), store.get());
    }
}
