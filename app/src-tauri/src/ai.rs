//! AI integration: the MCP server through which AI assistants program the open project (ADR-0027).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use iridian_mcp::{Host, LoadReport, Project, Server};
use iridian_script::LogLevel;
use iridian_show::{ScriptState, Session};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::state::State;

/// How long to wait for the user to answer whether something may be done.
const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// How long to wait for the code to load after changes.
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);

/// The server while AI integration is on, and what went wrong if it could not start.
#[derive(Default)]
pub struct Ai {
    server: Mutex<Option<(u16, Server)>>,
    error: Mutex<Option<String>>,
    /// The files with changes in the editor that are not saved, and of which project.
    unsaved: Arc<Mutex<(PathBuf, Vec<String>)>>,
}

/// What the UI shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiView {
    /// Whether the server runs.
    running: bool,
    connected: bool,
    error: Option<String>,
}

impl Ai {
    /// Ends every connection.
    pub fn stop(&self) {
        let server = self.server.lock().unwrap().take();
        drop(server);
    }

    pub fn view(&self) -> AiView {
        let server = self.server.lock().unwrap();
        AiView {
            running: server.is_some(),
            connected: server
                .as_ref()
                .is_some_and(|(_, server)| server.connected()),
            error: self.error.lock().unwrap().clone(),
        }
    }
}

/// Starts or stops the server as the settings say.
pub fn apply(app: &AppHandle) {
    let state = app.state::<State>();
    let settings = state.settings.get();
    let mut server = state.ai.server.lock().unwrap();
    let wanted = settings.ai_integration.then_some(settings.ai_port);
    if server.as_ref().map(|(port, _)| *port) == wanted {
        return;
    }
    // The old one first, as the new one may want its port. Stopping it takes the project's lock,
    // which others take before this one.
    if let Some(old) = server.take() {
        drop(server);
        drop(old);
        server = state.ai.server.lock().unwrap();
    }
    *state.ai.error.lock().unwrap() = None;
    let Some(port) = wanted else {
        return;
    };
    let started = config_dir(app)
        .and_then(|dir| {
            iridian_mcp::token(&dir).map_err(|e| format!("Could not make a token: {e}"))
        })
        .and_then(|token| {
            let host = Arc::new(AppHost {
                app: app.clone(),
                unsaved: state.ai.unsaved.clone(),
            });
            Server::start(port, token, host).map_err(|e| match e.kind() {
                std::io::ErrorKind::AddrInUse => {
                    format!("Port {port} is used by another program. Choose another one")
                }
                _ => format!("Could not start: {e}"),
            })
        });
    match started {
        Ok(started) => *server = Some((port, started)),
        Err(error) => {
            state
                .log
                .write(LogLevel::Error, format!("AI integration: {error}"));
            *state.ai.error.lock().unwrap() = Some(error);
        }
    }
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn set_ai_integration(app: AppHandle, on: bool) -> Result<(), String> {
    let result = app
        .state::<State>()
        .settings
        .change(|settings| settings.ai_integration = on);
    apply(&app);
    result
}

#[tauri::command(async)]
pub fn set_ai_port(app: AppHandle, port: u16) -> Result<(), String> {
    if port < 1024 {
        return Err("Choose a port from 1024 to 65535".into());
    }
    let result = app
        .state::<State>()
        .settings
        .change(|settings| settings.ai_port = port);
    apply(&app);
    result
}

/// Makes a new token. Clients with the old one are no longer answered.
#[tauri::command(async)]
pub fn new_ai_token(app: AppHandle) -> Result<(), String> {
    iridian_mcp::new_token(&config_dir(&app)?).map_err(|e| e.to_string())?;
    // With the new token.
    app.state::<State>().ai.stop();
    apply(&app);
    Ok(())
}

/// What to paste into clients.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    claude_code: String,
    claude_desktop: String,
}

#[tauri::command(async)]
pub fn ai_config(app: AppHandle) -> Result<AiConfig, String> {
    let token = iridian_mcp::token(&config_dir(&app)?).map_err(|e| e.to_string())?;
    let port = app.state::<State>().settings.get().ai_port;
    let url = format!("http://127.0.0.1:{port}{}", iridian_mcp::PATH);
    let cli = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("iridian");
    let desktop = json!({
        "mcpServers": { "iridian": { "command": cli, "args": ["mcp"] } }
    });
    Ok(AiConfig {
        claude_code: format!(
            "claude mcp add --transport http iridian {url} --header \"Authorization: Bearer {token}\""
        ),
        claude_desktop: serde_json::to_string_pretty(&desktop).unwrap_or_default(),
    })
}

/// The editor says which files have changes that are not saved.
#[tauri::command]
pub fn set_unsaved_files(state: tauri::State<State>, project: PathBuf, files: Vec<String>) {
    *state.ai.unsaved.lock().unwrap() = (project, files);
}

/// The app, as the server sees it.
struct AppHost {
    app: AppHandle,
    unsaved: Arc<Mutex<(PathBuf, Vec<String>)>>,
}

impl AppHost {
    fn with_session<T>(&self, f: impl FnOnce(&Session) -> T) -> Option<T> {
        let state = self.app.state::<State>();
        let open = state.open.lock().unwrap();
        open.as_ref().map(|open| f(&open.session))
    }
}

impl Host for AppHost {
    fn project(&self) -> Option<Project> {
        self.with_session(|session| Project {
            path: session
                .project()
                .canonicalize()
                .unwrap_or_else(|_| session.project().to_owned()),
            locked: session.lock().locked,
        })
    }

    fn unsaved(&self) -> Vec<String> {
        let unsaved = self.unsaved.lock().unwrap();
        let project = self.with_session(|session| session.project().to_owned());
        match project {
            Some(project) if project == unsaved.0 => unsaved.1.clone(),
            _ => Vec::new(),
        }
    }

    fn hold_reloads(&self) {
        self.with_session(Session::hold_reloads);
    }

    fn release_reloads(&self) {
        self.with_session(|session| session.release_reloads(false));
    }

    fn finish_changes(&self) -> LoadReport {
        let state = self.app.state::<State>();
        let log = state.log.clone();
        let first = log.last();
        let Some(settled) = self.with_session(|session| {
            let settled = session.settled();
            session.release_reloads(true);
            settled
        }) else {
            return LoadReport {
                state: "closed".into(),
                problems: vec!["The project was closed".into()],
            };
        };
        let started = Instant::now();
        let script = loop {
            let status = self.with_session(|session| (session.settled(), session.script().state));
            match status {
                None => break None,
                Some((now, state)) if now > settled && state != ScriptState::Loading => {
                    break Some(state);
                }
                _ if started.elapsed() > LOAD_TIMEOUT => break Some(ScriptState::Loading),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let problems = log
            .since(first)
            .into_iter()
            .filter(|record| matches!(record.level, LogLevel::Warn | LogLevel::Error))
            .map(|record| match record.location {
                Some(location) => format!("{location}: {}", record.message),
                None => record.message,
            })
            .collect();
        let state = match script {
            None => "closed",
            Some(ScriptState::Running) => "running",
            Some(ScriptState::Failed) => "failed",
            Some(ScriptState::Stopped) => "stopped",
            Some(ScriptState::Loading) => "loading",
        };
        LoadReport {
            state: state.into(),
            problems,
        }
    }

    fn confirm(&self, title: &str, message: &str) -> bool {
        // A sheet on the window. Without a parent, rfd uses CFUserNotificationDisplayAlert, whose
        // "default button" answer is 0, which is also what it reads when no answer came: that would
        // count as consent.
        let Some(window) = self.app.get_webview_window("main") else {
            return false;
        };
        let (tx, rx) = mpsc::channel();
        self.app
            .dialog()
            .message(message)
            .parent(&window)
            .title(title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Allow".into(),
                "Don't Allow".into(),
            ))
            .show(move |yes| {
                let _ = tx.send(yes);
            });
        rx.recv_timeout(ASK_TIMEOUT).unwrap_or(false)
    }

    fn fixtures(&self) -> Result<Value, String> {
        let show = self
            .with_session(Session::show)
            .ok_or("No project is open")?;
        // By manufacturer and name.
        let mut types: BTreeMap<(String, String), (Value, Vec<Value>)> = BTreeMap::new();
        for fixture in &show.fixtures {
            let definition = &fixture.definition;
            let key = (definition.manufacturer.clone(), definition.name.clone());
            let entry = types.entry(key).or_insert_with(|| {
                let json = serde_json::to_value(&**definition).unwrap_or_default();
                (json, Vec::new())
            });
            entry.1.push(json!({
                "id": fixture.id,
                "mode": fixture.mode,
                "universe": fixture.universe.get(),
                "address": fixture.address,
            }));
        }
        let types: Vec<Value> = types
            .into_values()
            .map(|(definition, fixtures)| json!({ "definition": definition, "fixtures": fixtures }))
            .collect();
        Ok(json!({ "fixtureTypes": types }))
    }

    fn typings(&self) -> Vec<(String, String)> {
        let Ok(resources) = self.app.path().resource_dir() else {
            return Vec::new();
        };
        let mut typings = Vec::new();
        let Ok(packages) = std::fs::read_dir(resources.join("types")) else {
            return typings;
        };
        for package in packages.flatten() {
            let Ok(files) = std::fs::read_dir(package.path()) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if name.ends_with(".d.ts")
                    && let Ok(text) = std::fs::read_to_string(file.path())
                {
                    let package = package.file_name().to_string_lossy().into_owned();
                    typings.push((format!("{package}/{name}"), text));
                }
            }
        }
        typings.sort();
        typings
    }
}
