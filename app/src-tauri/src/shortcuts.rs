//! Shortcuts for the panic controls that work in other apps as well, and whatever the window does.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{
    GlobalShortcutExt, Modifiers, Shortcut, ShortcutEvent, ShortcutState,
};

use crate::{panic, state::State};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Blackout,
    ReleaseAll,
    OutputEnabled,
}

const ACTIONS: [Action; 3] = [Action::Blackout, Action::ReleaseAll, Action::OutputEnabled];

/// The keys for each, or nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcuts {
    blackout: Option<String>,
    release_all: Option<String>,
    output_enabled: Option<String>,
}

impl Default for Shortcuts {
    /// Hardly anything uses these three keys together.
    fn default() -> Self {
        let keys = |key| Some(format!("Control+Alt+Super+{key}"));
        Self {
            blackout: keys("KeyB"),
            release_all: keys("KeyR"),
            output_enabled: keys("KeyE"),
        }
    }
}

impl Shortcuts {
    pub fn get(&self, action: Action) -> Option<&str> {
        match action {
            Action::Blackout => self.blackout.as_deref(),
            Action::ReleaseAll => self.release_all.as_deref(),
            Action::OutputEnabled => self.output_enabled.as_deref(),
        }
    }

    pub fn get_mut(&mut self, action: Action) -> &mut Option<String> {
        match action {
            Action::Blackout => &mut self.blackout,
            Action::ReleaseAll => &mut self.release_all,
            Action::OutputEnabled => &mut self.output_enabled,
        }
    }

    /// Checks that keys can be used for an action.
    fn check(&self, action: Action, keys: &str) -> Result<Shortcut, String> {
        let shortcut = parse(keys)?;
        let taken = ACTIONS.into_iter().filter(|other| *other != action);
        let mut taken = taken.filter_map(|other| parse(self.get(other)?).ok());
        if taken.any(|other| other == shortcut) {
            return Err("Another panic control already has these keys".into());
        }
        Ok(shortcut)
    }
}

fn parse(keys: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = keys
        .parse()
        .map_err(|_| "These keys cannot be used".to_owned())?;
    // Those with fewer are used a lot in other apps, where they would no longer work.
    let modifiers = [Modifiers::CONTROL, Modifiers::ALT, Modifiers::SUPER];
    let count = modifiers.iter().filter(|m| shortcut.mods.contains(**m));
    if count.count() < 2 {
        return Err("Use at least two of ⌃, ⌥ and ⌘, as other apps use the rest".into());
    }
    Ok(shortcut)
}

/// Why shortcuts do not work, for those that do not.
#[derive(Default)]
pub struct Problems(Mutex<Vec<(Action, String)>>);

impl Problems {
    pub fn get(&self) -> Vec<(Action, String)> {
        self.0.lock().unwrap().clone()
    }
}

fn act(app: &AppHandle, action: Action) {
    let state = app.state::<State>();
    match action {
        Action::Blackout => panic::toggle_blackout(&state),
        Action::ReleaseAll => panic::release_all(state),
        Action::OutputEnabled => panic::toggle_outputs(&state),
    }
}

/// Has the system listen for shortcuts if a project is open. Otherwise, they are left to other apps.
pub fn update(app: &AppHandle) {
    let state = app.state::<State>();
    let shortcuts = match state.panic.load().is_some() {
        true => Some(state.settings.get().shortcuts),
        false => None,
    };
    let system = app.global_shortcut();
    let _ = system.unregister_all();
    let mut problems = Vec::new();
    for action in ACTIONS {
        let Some(keys) = shortcuts.as_ref().and_then(|s| s.get(action)) else {
            continue;
        };
        let result = parse(keys).and_then(|shortcut| {
            let handler = move |app: &AppHandle, _: &_, event: ShortcutEvent| {
                if event.state == ShortcutState::Pressed {
                    act(app, action);
                }
            };
            let result = system.on_shortcut(shortcut, handler);
            result.map_err(|_| "Another app already uses these keys".to_owned())
        });
        if let Err(problem) = result {
            problems.push((action, problem));
        }
    }
    *state.shortcut_problems.0.lock().unwrap() = problems;
}

/// Sets the keys of an action, or that it has none.
#[tauri::command(async)]
pub fn set_shortcut(app: AppHandle, action: Action, keys: Option<String>) -> Result<(), String> {
    let state = app.state::<State>();
    if let Some(keys) = &keys {
        state.settings.get().shortcuts.check(action, keys)?;
    }
    let result = state
        .settings
        .change(|settings| *settings.shortcuts.get_mut(action) = keys);
    update(&app);
    result
}

/// Stops listening while the user chooses other keys, which may be those of another action.
#[tauri::command(async)]
pub fn choose_shortcut(app: AppHandle, choosing: bool) {
    match choosing {
        true => drop(app.global_shortcut().unregister_all()),
        false => update(&app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_ones_can_be_used() {
        let shortcuts = Shortcuts::default();
        for action in ACTIONS {
            let keys = shortcuts.get(action).unwrap();
            assert!(shortcuts.check(action, keys).is_ok(), "{keys}");
        }
    }

    #[test]
    fn those_of_others_are_left_alone() {
        let shortcuts = Shortcuts::default();
        let check = |keys| shortcuts.check(Action::Blackout, keys);
        for keys in [
            "KeyB",
            "Shift+KeyB",
            "Super+KeyB",
            "Shift+Super+KeyB",
            "Alt+F4",
            "F5",
            "",
        ] {
            assert!(check(keys).is_err(), "{keys}");
        }
        for keys in [
            "Control+Super+KeyB",
            "Alt+Super+F5",
            "Control+Alt+Shift+Digit0",
        ] {
            assert!(check(keys).is_ok(), "{keys}");
        }
        assert!(
            check("Super+Alt+Control+KeyR")
                .unwrap_err()
                .contains("Another")
        );
    }
}
