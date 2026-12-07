//! Shows the UI the surfaces and the values of their controls, and operates them.

use std::{sync::Arc, time::Duration};

use iridian_core::{
    ControlKey, ControlKind, Surfaces,
    control::{ControlInput, ControlValue},
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, ipc::Channel};

use crate::state::State;

/// How often values are sent, at most.
const INTERVAL: Duration = Duration::from_millis(16);

/// The connection to the UI, with what it knows.
pub struct Watcher {
    channel: Channel<SurfacesEvent>,
    /// Which project, if any.
    project: Option<u64>,
    generation: u64,
    changes: u64,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum SurfacesEvent {
    /// They are new, or others than before.
    Surfaces(Vec<SurfaceView>),
    /// The values of controls that have changed.
    Values(Vec<(usize, ControlValue)>),
}

#[derive(Clone, Serialize)]
pub struct SurfaceView {
    name: String,
    /// Columns and rows.
    grid: [u32; 2],
    color: Option<String>,
    controls: Vec<ControlView>,
}

#[derive(Clone, Serialize)]
pub struct ControlView {
    number: usize,
    id: String,
    label: String,
    at: [u32; 2],
    size: [u32; 2],
    key: Option<String>,
    kind: ControlKind,
}

/// In the order of the code.
fn view(surfaces: &Surfaces) -> Vec<SurfaceView> {
    let views = surfaces.surfaces.iter().enumerate().map(|(i, surface)| {
        let controls = surfaces.controls.iter().enumerate();
        let controls = controls.filter(|(_, control)| control.surface == i);
        SurfaceView {
            name: surface.name.clone(),
            grid: surface.grid,
            color: surface.color.clone(),
            controls: controls
                .map(|(number, control)| ControlView {
                    number,
                    id: control.id.clone(),
                    label: control.label.clone(),
                    at: control.at,
                    size: control.size,
                    key: control.key.clone(),
                    kind: control.kind.clone(),
                })
                .collect(),
        }
    });
    views.collect()
}

/// Keeps the UI up to date for as long as the app runs.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            update(&app.state::<State>());
            std::thread::sleep(INTERVAL);
        }
    });
}

fn update(state: &State) {
    let mut watcher = state.surfaces.lock().unwrap();
    let Some(watcher) = &mut *watcher else { return };
    let open = state.open.lock().unwrap();
    let project = open.as_ref().map(|open| open.id);
    let same = project == watcher.project;
    // The first generation is 1.
    let (generation, known) = match same {
        true => (watcher.generation, watcher.changes),
        false => (u64::MAX, 0),
    };
    let changes = open
        .as_ref()
        .map(|open| open.session.control_changes(generation, known));
    drop(open);
    watcher.project = project;
    let Some(changes) = changes else {
        if !same {
            let _ = watcher.channel.send(SurfacesEvent::Surfaces(vec![]));
        }
        return;
    };
    watcher.generation = changes.generation;
    watcher.changes = changes.now;
    if let Some(surfaces) = changes.surfaces {
        let _ = watcher
            .channel
            .send(SurfacesEvent::Surfaces(view(&Arc::unwrap_or_clone(
                surfaces,
            ))));
    }
    if !changes.values.is_empty() {
        let _ = watcher.channel.send(SurfacesEvent::Values(changes.values));
    }
}

/// Sends all surfaces, and then what changes, to the UI. Replaces any earlier connection.
#[tauri::command]
pub fn watch_surfaces(state: tauri::State<State>, channel: Channel<SurfacesEvent>) {
    *state.surfaces.lock().unwrap() = Some(Watcher {
        channel,
        // None has this id.
        project: Some(0),
        generation: 0,
        changes: 0,
    });
}

#[derive(Deserialize)]
pub struct Operation {
    #[serde(flatten)]
    control: ControlKey,
    input: ControlInput,
}

/// Moves controls and presses buttons.
#[tauri::command]
pub fn operate_controls(state: tauri::State<State>, operations: Vec<Operation>) {
    let open = state.open.lock().unwrap();
    let Some(open) = &*open else { return };
    for Operation { control, input } in operations {
        open.session.operate(&control, input);
    }
}
