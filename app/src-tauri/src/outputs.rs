//! The outputs, as the UI shows them.

use std::net::Ipv4Addr;

use iridian_project::Manifest;
use iridian_script::LogLevel;
use iridian_show::{OutputInfo, OutputState, Session};
use serde::Serialize;
use serde_json::Value;

use crate::state::State;

#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputsView {
    list: Vec<OutputView>,
    /// Whether the outputs cannot be edited, as they come from this machine's overrides.
    overridden: bool,
    nodes: Vec<NodeView>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputView {
    name: String,
    destination: String,
    universes: Vec<u32>,
    enabled: bool,
    /// `idle`, `connected`, `failing` or `disabled`.
    state: &'static str,
    /// Frames sent per second, rounded.
    fps: u32,
    /// What is wrong, if the state is `failing`.
    error: Option<String>,
    /// As it is written in the manifest.
    json: Value,
}

/// An Art-Net node that was found.
#[derive(Clone, PartialEq, Serialize)]
struct NodeView {
    ip: Ipv4Addr,
    name: String,
}

impl OutputsView {
    pub fn of(session: &Session) -> Self {
        let nodes = session.artnet_nodes().into_iter();
        Self {
            list: session.outputs().into_iter().map(Into::into).collect(),
            overridden: session.outputs_overridden(),
            nodes: nodes
                .map(|node| NodeView {
                    ip: node.ip,
                    name: node.short_name,
                })
                .collect(),
        }
    }
}

impl From<OutputInfo> for OutputView {
    fn from(info: OutputInfo) -> Self {
        let (state, fps, error) = match info.status {
            Err(error) => ("failing", 0, Some(error)),
            Ok(status) => {
                let fps = status.fps.round() as u32;
                match status.state {
                    OutputState::Idle => ("idle", 0, None),
                    OutputState::Connected => ("connected", fps, None),
                    OutputState::Failing => ("failing", fps, status.last_error),
                    OutputState::Disabled => ("disabled", 0, None),
                }
            }
        };
        Self {
            name: info.name,
            destination: info.destination,
            universes: info.config.universes(),
            enabled: info.enabled,
            state,
            fps,
            error,
            json: info.json,
        }
    }
}

/// Changes an output in the manifest. The change takes effect once the watcher notices it.
#[tauri::command]
pub fn edit_output(
    state: tauri::State<State>,
    index: usize,
    old: Option<Value>,
    new: Option<Value>,
) -> Result<(), String> {
    let open = state.open.lock().unwrap();
    let open = open.as_ref().ok_or("No project is open")?;
    Manifest::edit_output(open.session.project(), index, old.as_ref(), new)
        .map_err(|e| e.to_string())
}

/// Enables or disables an output, at once and in the manifest. `old` is how it is written there.
#[tauri::command]
pub fn set_output_enabled(state: tauri::State<State>, index: usize, old: Value, enabled: bool) {
    let open = state.open.lock().unwrap();
    let Some(open) = open.as_ref() else { return };
    let session = &open.session;
    session.set_output_enabled(index, &old, enabled);
    if session.outputs_overridden() {
        // Until it is closed.
        return;
    }
    let mut new = old.clone();
    if let Some(output) = new.as_object_mut() {
        if enabled {
            output.shift_remove("enabled");
        } else {
            output.insert("enabled".into(), false.into());
        }
    }
    if let Err(error) = Manifest::edit_output(session.project(), index, Some(&old), Some(new)) {
        state.log.write(LogLevel::Warn, error.to_string());
    }
}
