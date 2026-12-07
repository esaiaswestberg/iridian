//! Controls for when something goes wrong on stage.

use std::sync::atomic::Ordering::Relaxed;

use crate::state::State;

#[tauri::command]
pub fn set_blackout(state: tauri::State<State>, on: bool) {
    if let Some(open) = &*state.open.lock().unwrap() {
        open.session.set_blackout(on);
    }
}

/// Stops all effects, releases all cue stacks, and clears the programmer.
#[tauri::command]
pub fn release_all(state: tauri::State<State>) {
    if let Some(open) = &*state.open.lock().unwrap() {
        open.session.release_all();
    }
}

#[tauri::command]
pub fn set_outputs_enabled(state: tauri::State<State>, enabled: bool) {
    // Locked first, so that it cannot change while a project is being opened.
    let open = state.open.lock().unwrap();
    state.outputs_enabled.store(enabled, Relaxed);
    if let Some(open) = &*open {
        open.session.set_outputs_enabled(enabled);
    }
}
