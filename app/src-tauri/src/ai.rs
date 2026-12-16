//! AI integration: the MCP server through which AI assistants program the open project (ADR-0027).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use iridian_core::playback::PlaybackCommand;
use iridian_mcp::{
    Diagnostics, Host, LoadReport, Project, Render, Server, Span, SpanRequest, TransportCommand,
    Universe,
};
use iridian_script::LogLevel;
use iridian_show::{ScriptState, Session};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use iridian_core::transport::TimeInput;

use crate::{inspect, state::State};

/// How long to wait for the user to answer whether something may be done.
const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// How long to wait for the code to load after changes.
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// How long to wait for types to be checked after changes. The first check takes longest.
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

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

/// Asks the user in a sheet on the window, with buttons `yes` and `no`. Blocks until they answer.
/// False if they say no, or do not answer in time.
pub fn ask(app: &AppHandle, title: &str, message: &str, yes: &str, no: &str) -> bool {
    // A sheet on the window. Without a parent, rfd uses CFUserNotificationDisplayAlert, whose
    // "default button" answer is 0, which is also what it reads when no answer came: that would
    // count as consent.
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    let (tx, rx) = mpsc::channel();
    app.dialog()
        .message(message)
        .parent(&window)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(yes.into(), no.into()))
        .show(move |yes| {
            let _ = tx.send(yes);
        });
    rx.recv_timeout(ASK_TIMEOUT).unwrap_or(false)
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

    fn session<T>(&self, f: impl FnOnce(&Session) -> T) -> Result<T, String> {
        self.with_session(f)
            .ok_or_else(|| "No project is open".into())
    }

    /// Waits for the types of the code on disk to be checked. False if they are not checked, or it
    /// takes too long.
    fn wait_for_types(&self) -> bool {
        let Some(Some((requested, _))) = self.with_session(Session::type_checks) else {
            return false;
        };
        let started = Instant::now();
        while started.elapsed() < CHECK_TIMEOUT {
            match self.with_session(Session::type_checks) {
                Some(Some((_, done))) if done >= requested => return true,
                Some(Some(_)) => std::thread::sleep(Duration::from_millis(50)),
                _ => return false,
            }
        }
        false
    }
}

pub fn script_state(state: ScriptState) -> &'static str {
    match state {
        ScriptState::Running => "running",
        ScriptState::Failed => "failed",
        ScriptState::Stopped => "stopped",
        ScriptState::Loading => "loading",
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
                type_errors: None,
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
        let checked = self.wait_for_types();
        let problems = log
            .since(first)
            .into_iter()
            .filter(|record| matches!(record.level, LogLevel::Warn | LogLevel::Error))
            .map(|record| match record.location {
                Some(location) => format!("{location}: {}", record.message),
                None => record.message,
            })
            .collect();
        let state = script.map_or("closed", script_state);
        let type_errors = checked
            .then(|| self.with_session(|session| session.script().type_errors))
            .flatten();
        LoadReport {
            state: state.into(),
            problems,
            type_errors,
        }
    }

    fn confirm(&self, title: &str, message: &str) -> bool {
        ask(&self.app, title, message, "Allow", "Don't Allow")
    }

    fn analyse(&self, file: &str, provider: Option<&str>) -> Result<String, String> {
        crate::analysis::analyse_song(&self.app, file, provider)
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

    fn diagnostics(&self, since: Option<u64>) -> Result<Diagnostics, String> {
        let log = self.app.state::<State>().log.clone();
        self.session(|session| inspect::diagnostics(session, &log, since))
    }

    fn state(&self, fixtures: &[String], at: Option<Value>) -> Result<Value, String> {
        // Offline, it may take a while, so not while the project is held.
        let session = self.with_session(|session| {
            (
                session.project().to_owned(),
                session.kept_values(),
                session.playback(),
            )
        });
        let Some((project, kept, moment)) = session else {
            return Err("No project is open".into());
        };
        match at {
            None => self.session(|session| inspect::state(session, fixtures))?,
            Some(at) => inspect::state_at(&project, kept, &moment, fixtures, &at),
        }
    }

    fn dmx(&self, universe: u16) -> Result<Universe, String> {
        self.session(|session| inspect::dmx(session, universe))?
    }

    fn render(&self, render: Render) -> Result<Vec<u8>, String> {
        crate::render::render(&self.app, render)
    }

    fn render_span(&self, span: SpanRequest) -> Result<Span, String> {
        crate::render::render_span(&self.app, span)
    }

    fn transport(&self, command: TransportCommand) -> Result<String, String> {
        let (show, moment, locked) =
            self.session(|session| (session.show(), session.playback(), session.lock().locked))?;
        let source = moment.transport.source;
        if source.is_external() && !matches!(command, TransportCommand::ClearLoop) {
            return Err(format!(
                "The transport follows {} timecode, so it goes where that says, and cannot be told to play, pause, go somewhere or loop here. get_state with at shows the show at any time",
                serde_json::to_value(source)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_uppercase))
                    .unwrap_or_default()
            ));
        }
        let seconds = |time: &Value| inspect::time(time, &show).map(TimeInput::Seconds);
        let command = match &command {
            TransportCommand::Play => PlaybackCommand::TransportPlay { initial: false },
            TransportCommand::Pause => PlaybackCommand::TransportPause { initial: false },
            TransportCommand::Seek(to) => PlaybackCommand::TransportSeek {
                to: seconds(to)?,
                initial: false,
            },
            TransportCommand::Loop(_, _) if locked => {
                return Err("Sections cannot be looped in Show Lock".into());
            }
            TransportCommand::Loop(from, to) => {
                let (from, to) = (seconds(from)?, seconds(to)?);
                if let (TimeInput::Seconds(a), TimeInput::Seconds(b)) = (&from, &to)
                    && b - a < 0.1
                {
                    return Err("The end of a section must be after its start".into());
                }
                PlaybackCommand::TransportLoop { from, to }
            }
            TransportCommand::ClearLoop => PlaybackCommand::TransportClearLoop,
        };
        let seek = match &command {
            PlaybackCommand::TransportLoop { from, .. } => Some(from.clone()),
            _ => None,
        };
        self.session(|session| {
            session.play(command);
            // A loop plays from its start.
            if let Some(to) = seek {
                session.play(PlaybackCommand::TransportSeek { to, initial: false });
                session.play(PlaybackCommand::TransportPlay { initial: false });
            }
        })?;
        // For the engine to follow it.
        std::thread::sleep(Duration::from_millis(100));
        let transport = self.session(|session| session.playback().transport.clone())?;
        let mut text = format!(
            "The transport is at {} ({:.2} s), {}.",
            transport.timecode(),
            transport.position,
            if transport.playing {
                "playing"
            } else {
                "paused"
            }
        );
        if let Some((from, to)) = transport.looped {
            text.push_str(&format!(" It loops from {from:.2} s to {to:.2} s."));
        }
        Ok(text)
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
