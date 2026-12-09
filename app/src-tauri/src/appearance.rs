//! How the window looks.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{menu, settings::Settings, state::State};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Dark,
    /// For dark rooms.
    LowLight,
}

/// How large everything in the window can be, in percent.
const SCALES: [u16; 9] = [75, 80, 90, 100, 110, 125, 150, 175, 200];

/// The next larger or smaller one.
fn next(scale: u16, larger: bool) -> u16 {
    let found = match larger {
        true => SCALES.into_iter().find(|s| *s > scale),
        false => SCALES.into_iter().rev().find(|s| *s < scale),
    };
    found.unwrap_or(scale)
}

/// Has the window look as the settings say. The window itself sets its colors.
pub fn update(app: &AppHandle) {
    let settings = app.state::<State>().settings.get();
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    // `settings.json` may say anything.
    let scale = settings.scale.clamp(SCALES[0], SCALES[SCALES.len() - 1]);
    let _ = window.set_zoom(f64::from(scale) / 100.0);
    // The title bar. Otherwise, it goes by the system's appearance.
    let _ = window.set_theme(match settings.theme {
        Theme::Dark => None,
        Theme::LowLight => Some(tauri::Theme::Dark),
    });
}

fn change(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let result = app.state::<State>().settings.change(change);
    update(app);
    menu::update(app);
    result
}

#[tauri::command(async)]
pub fn set_theme(app: AppHandle, theme: Theme) -> Result<(), String> {
    change(&app, |settings| settings.theme = theme)
}

#[tauri::command(async)]
pub fn set_scale(app: AppHandle, scale: u16) -> Result<(), String> {
    change(&app, |settings| settings.scale = scale)
}

/// Makes everything in the window larger or smaller.
pub fn zoom(app: &AppHandle, larger: bool) {
    let _ = change(app, |settings| {
        settings.scale = next(settings.scale, larger);
    });
}

pub fn reset_zoom(app: &AppHandle) {
    let _ = change(app, |settings| settings.scale = 100);
}

pub fn toggle_low_light(app: &AppHandle) {
    let _ = change(app, |settings| {
        settings.theme = match settings.theme {
            Theme::Dark => Theme::LowLight,
            Theme::LowLight => Theme::Dark,
        };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_stops_at_the_ends() {
        assert_eq!(next(100, true), 110);
        assert_eq!(next(100, false), 90);
        assert_eq!(next(200, true), 200);
        assert_eq!(next(75, false), 75);
        // Edited by hand.
        assert_eq!(next(104, true), 110);
    }
}
