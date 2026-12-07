//! Show Lock.

use iridian_core::{Location, Problem};
use iridian_show::LockStatus;
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::state::State;

#[derive(Clone, Default, PartialEq, Serialize)]
pub struct LockView {
    locked: bool,
    /// The files that have changed.
    pending: Vec<String>,
    /// Whether changes are being checked.
    applying: bool,
    /// Why changes were not applied.
    problems: Vec<ProblemView>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct ProblemView {
    message: String,
    location: Option<Location>,
}

#[derive(Serialize)]
pub struct ChangeView {
    file: String,
    before: Option<String>,
    after: Option<String>,
}

impl From<Problem> for ProblemView {
    fn from(Problem { message, location }: Problem) -> Self {
        Self { message, location }
    }
}

impl From<LockStatus> for LockView {
    fn from(status: LockStatus) -> Self {
        Self {
            locked: status.locked,
            pending: status.pending,
            applying: status.applying,
            problems: status.problems.into_iter().map(Into::into).collect(),
        }
    }
}

/// Turns Show Lock on or off. Asks first if that loads changes.
#[tauri::command]
pub fn set_locked(app: AppHandle, locked: bool) {
    let state = app.state::<State>();
    let open = state.open.lock().unwrap();
    let Some(open) = &*open else { return };
    let pending = open.session.lock().pending.len();
    if locked || pending == 0 {
        return open.session.set_locked(locked);
    }
    let files = match pending {
        1 => "1 file has".into(),
        n => format!("{n} files have"),
    };
    let mut dialog = app
        .dialog()
        .message(format!(
            "{files} changed. Without Show Lock, the changes are loaded at once, even if they have type errors. To have them checked first, apply them before you unlock."
        ))
        .title("Turn Show Lock off?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Turn Off and Load".into(),
            "Cancel".into(),
        ));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let id = open.id;
    let app = app.clone();
    dialog.show(move |confirmed| {
        let state = app.state::<State>();
        let open = state.open.lock().unwrap();
        if let Some(open) = open.as_ref().filter(|open| confirmed && open.id == id) {
            open.session.set_locked(false);
        }
    });
}

#[tauri::command]
pub fn apply_changes(state: tauri::State<State>) {
    if let Some(open) = &*state.open.lock().unwrap() {
        open.session.apply_changes();
    }
}

/// What Show Lock has not applied.
#[tauri::command(async)]
pub fn pending_changes(state: tauri::State<State>) -> Vec<ChangeView> {
    let changes = match &*state.open.lock().unwrap() {
        Some(open) => open.session.pending_changes(),
        None => Vec::new(),
    };
    let changes = changes.into_iter().map(|change| ChangeView {
        file: change.file,
        before: change.before,
        after: change.after,
    });
    changes.collect()
}
