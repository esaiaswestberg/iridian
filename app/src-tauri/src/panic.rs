//! Controls for when something goes wrong on stage. They never wait for anything, so that they work even while a
//! project is being opened or closed.

use std::sync::atomic::Ordering::SeqCst;

use crate::state::State;

pub fn blackout(state: &State) -> bool {
    let panic = state.panic.load();
    panic.as_ref().is_some_and(|panic| panic.blackout())
}

pub fn toggle_blackout(state: &tauri::State<State>) {
    set_blackout(state.clone(), !blackout(state));
}

pub fn toggle_outputs(state: &tauri::State<State>) {
    set_outputs_enabled(state.clone(), !state.outputs_enabled.load(SeqCst));
}

#[tauri::command]
pub fn set_blackout(state: tauri::State<State>, on: bool) {
    if let Some(panic) = &*state.panic.load() {
        panic.set_blackout(on);
    }
}

/// Stops all effects, releases all cue stacks, and clears the programmer.
#[tauri::command]
pub fn release_all(state: tauri::State<State>) {
    if let Some(panic) = &*state.panic.load() {
        panic.release_all();
    }
}

#[tauri::command]
pub fn set_outputs_enabled(state: tauri::State<State>, enabled: bool) {
    // First, so that a project that is being opened knows.
    state.outputs_enabled.store(enabled, SeqCst);
    if let Some(panic) = &*state.panic.load() {
        panic.set_outputs_enabled(enabled);
    }
}
