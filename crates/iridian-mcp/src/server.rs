//! The tools, resources and prompts, and the HTTP server that gives them.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::{
        router::{prompt::PromptRouter, tool::ToolRouter},
        wrapper::Parameters,
    },
    model::{
        CallToolResult, ContentBlock, Implementation, ListResourcesResult, PaginatedRequestParams,
        Prompt, PromptMessage, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult,
        Resource, ResourceContents, Role, ServerCapabilities, ServerConfig, Tool,
    },
    prompt, prompt_handler, prompt_router,
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use schemars::JsonSchema;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::{
    config::{PATH, same_token},
    docs::{self, Docs},
    files::{self, ProjectPath},
    host::{Camera, Host, LoadReport, Render, SpanRequest, Time, TransportCommand},
    songs::{self, ImportAudio, SongTime},
};

/// A client counts as connected for this long after it asked something.
const RECENT: Duration = Duration::from_secs(30);
/// Changes that were begun are committed after this long without any more.
const BATCH_IDLE: Duration = Duration::from_secs(120);
/// How long to wait after a write before loading, so that the file watcher has seen it. It waits
/// 100 ms for files to be left alone.
const SETTLE: Duration = Duration::from_millis(300);
/// The most lines that `read_file` gives at once.
const MAX_LINES: usize = 2000;

/// The most type errors that get_diagnostics lists.
const MAX_TYPE_ERRORS: usize = 50;

/// The size of a picture, by default and at most, in pixels.
const PICTURE: (u32, u32) = (960, 540);
const TILE: (u32, u32) = (480, 270);
const LARGEST: u32 = 1600;

const NO_PROJECT: &str = "No project is open in Iridian. Ask the user to open one in the app.";
const LOCKED: &str = "Show Lock is on in Iridian, so the AI tools are off and nothing was done. The user can turn Show Lock off in the app (⌘L) to carry on programming.";

pub(crate) const INSTRUCTIONS: &str = "Iridian is a lighting console in which the show is a TypeScript program. These tools read and change the files of the project that is open in the Iridian app, which reloads the code when they change, while DMX output carries on. Before writing show code, read iridian://docs/ai/authoring, and look up the SDK with search_docs or iridian://sdk/types. Read a file before changing it, as the user may have changed it. To change several files, call begin_changes first and commit_changes at the end, so that the show reloads once. Check your work with get_diagnostics, get_state and render_view; render_span shows a section of the show. Nothing works while Show Lock is on.";

/// What all sessions share.
pub struct Shared {
    host: Arc<dyn Host>,
    token: String,
    docs: Docs,
    /// Changes that were begun and not yet committed.
    batch: Mutex<Option<Batch>>,
    /// Changes outside a batch, one at a time.
    single: tokio::sync::Mutex<()>,
    sessions: Arc<LocalSessionManager>,
    last_request: Mutex<Option<Instant>>,
}

struct Batch {
    project: PathBuf,
    /// What each file was made, or nothing if it was deleted.
    changed: BTreeMap<ProjectPath, Option<String>>,
    last: Instant,
}

impl Shared {
    pub fn new(host: Arc<dyn Host>, token: String) -> Self {
        let docs = Docs::new(&host.typings());
        Self {
            host,
            token,
            docs,
            batch: Mutex::new(None),
            single: tokio::sync::Mutex::new(()),
            sessions: Arc::new(LocalSessionManager::default()),
            last_request: Mutex::new(None),
        }
    }

    pub fn connected(&self) -> bool {
        let recent = self
            .last_request
            .lock()
            .unwrap()
            .is_some_and(|last| last.elapsed() < RECENT);
        recent
            || self
                .sessions
                .sessions
                .try_read()
                .is_ok_and(|s| !s.is_empty())
    }

    /// Lets the code reload again, if changes were begun.
    pub fn drop_changes(&self) {
        if self.batch.lock().unwrap().take().is_some() {
            self.host.release_reloads();
        }
    }

    /// The project, unless there is none or Show Lock is on.
    fn project(&self) -> Result<PathBuf, String> {
        match self.host.project() {
            None => Err(NO_PROJECT.into()),
            Some(project) if project.locked => Err(LOCKED.into()),
            Some(project) => Ok(project.path),
        }
    }

    /// Refuses to change a file that has changes in the editor that are not saved.
    fn check_unsaved(&self, file: &ProjectPath) -> Result<(), String> {
        match self.host.unsaved().iter().any(|path| path == file.as_str()) {
            true => Err(format!(
                "{file} is open in Iridian's editor with changes that are not saved, so it was not changed. Ask the user to save or revert it first"
            )),
            false => Ok(()),
        }
    }

    async fn finish(&self) -> LoadReport {
        let host = self.host.clone();
        tokio::task::spawn_blocking(move || host.finish_changes())
            .await
            .unwrap_or_default()
    }

    /// Changes a file, as part of the changes begun, or else on its own and loads the code. `change`
    /// is given the project and returns what the file is now, or nothing if it is deleted.
    async fn change(
        &self,
        file: &ProjectPath,
        what: &str,
        change: impl FnOnce(&Path) -> Result<Option<String>, String>,
    ) -> Result<String, String> {
        let project = self.project()?;
        self.check_unsaved(file)?;
        {
            let mut batch = self.batch.lock().unwrap();
            if let Some(batch) = batch.as_mut().filter(|batch| batch.project == project) {
                let now = change(&project)?;
                batch.changed.insert(file.clone(), now);
                batch.last = Instant::now();
                return Ok(format!(
                    "{what} {file}. The code loads when commit_changes is called."
                ));
            }
        }
        let _single = self.single.lock().await;
        self.host.hold_reloads();
        if let Err(error) = change(&project) {
            self.host.release_reloads();
            return Err(error);
        }
        tokio::time::sleep(SETTLE).await;
        let report = self.finish().await;
        Ok(format!("{what} {file}. {}", describe(&report)))
    }
}

/// How loading went, for the model.
fn describe(report: &LoadReport) -> String {
    let mut text = match report.state.as_str() {
        "running" => "The code loaded, and runs.".to_owned(),
        "failed" => "The code could not be loaded, so the last version that worked keeps running. Fix the problems below.".to_owned(),
        "stopped" => "The code loaded, but then stopped. Fix the problems below.".to_owned(),
        "loading" => "The code is still loading. Check the app's log if it matters.".to_owned(),
        other => format!("The code is {other}."),
    };
    for problem in &report.problems {
        text.push_str("\n- ");
        text.push_str(problem);
    }
    text.push_str(&match report.type_errors {
        Some(0) => "\nThere are no type errors.".to_owned(),
        Some(1) => "\nThe project has 1 type error. get_diagnostics lists it. Fix it: Show Lock refuses code with type errors.".to_owned(),
        Some(count) => format!("\nThe project has {count} type errors. get_diagnostics lists them. Fix them: Show Lock refuses code with type errors."),
        None => "\nTypes are still being checked. Call get_diagnostics in a moment to see whether there are type errors.".to_owned(),
    });
    text
}

/// Runs something of the host's that may block, off the server's threads.
async fn blocking<T: Send + 'static>(
    host: &Arc<dyn Host>,
    f: impl FnOnce(&dyn Host) -> T + Send + 'static,
) -> Result<T, String> {
    let host = host.clone();
    tokio::task::spawn_blocking(move || f(&*host))
        .await
        .map_err(|e| format!("Iridian could not answer: {e}"))
}

fn picture(png: Vec<u8>, text: String) -> CallToolResult {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    CallToolResult::success(vec![
        ContentBlock::image(data, "image/png"),
        ContentBlock::text(text),
    ])
}

/// A width and height in pixels, within limits.
fn size(width: Option<u32>, height: Option<u32>, default: (u32, u32)) -> (u32, u32) {
    let fit = |value: Option<u32>, default: u32| value.unwrap_or(default).clamp(64, LARGEST);
    (fit(width, default.0), fit(height, default.1))
}

/// Answers 403 to web pages and 401 without the token, before rmcp sees the request.
async fn guard(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    if request.headers().contains_key(header::ORIGIN) {
        return (StatusCode::FORBIDDEN, "Iridian does not answer web pages").into_response();
    }
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim);
    if !token.is_some_and(|token| same_token(token.as_bytes(), shared.token.as_bytes())) {
        let message =
            "The token is missing or wrong. Copy the configuration again from Iridian's settings";
        return (StatusCode::UNAUTHORIZED, message).into_response();
    }
    *shared.last_request.lock().unwrap() = Some(Instant::now());
    next.run(request).await
}

pub async fn serve(
    listener: std::net::TcpListener,
    shared: Arc<Shared>,
    cancel: CancellationToken,
) {
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let config = StreamableHttpServerConfig::default()
        .enforce_origin_validation()
        .with_cancellation_token(cancel.child_token());
    let service = StreamableHttpService::new(
        {
            let shared = shared.clone();
            move || Ok(Iridian::new(shared.clone()))
        },
        shared.sessions.clone(),
        config,
    );
    let router = axum::Router::new()
        .route_service(PATH, service)
        .layer(middleware::from_fn_with_state(shared, guard));
    let _ = axum::serve(listener, router)
        .with_graceful_shutdown(cancel.cancelled_owned())
        .await;
}

/// Drops changes that were begun if their project closes or Show Lock is turned on, and commits them
/// if nothing more comes.
pub async fn watch_changes(shared: Arc<Shared>, cancel: CancellationToken) {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            _ = interval.tick() => {}
        }
        let project = shared.host.project();
        // What to do, decided without holding the lock across an await.
        let commit = {
            let mut batch = shared.batch.lock().unwrap();
            let Some(open) = batch.as_ref() else {
                continue;
            };
            let gone = project.is_none_or(|project| project.locked || project.path != open.project);
            if gone {
                batch.take();
                Some(false)
            } else if open.last.elapsed() > BATCH_IDLE {
                batch.take();
                Some(true)
            } else {
                None
            }
        };
        match commit {
            Some(true) => {
                shared.finish().await;
            }
            Some(false) => shared.host.release_reloads(),
            None => {}
        }
    }
}

/// The server, for one session.
#[derive(Clone)]
pub struct Iridian {
    shared: Arc<Shared>,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

#[derive(Deserialize, JsonSchema)]
pub struct ListFiles {
    /// A folder of the project, such as `src`. The whole project if left out.
    folder: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct ReadFile {
    /// From the project's folder, such as `src/main.ts`.
    path: String,
    /// The first line to read, from 1.
    offset: Option<usize>,
    /// The most lines to read. At most 2000.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
pub struct WriteFile {
    /// From the project's folder, such as `src/songs/intro.ts`. Folders are created.
    path: String,
    /// The whole new text of the file.
    content: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct EditFile {
    /// From the project's folder, such as `src/main.ts`.
    path: String,
    /// The exact text to replace, without line numbers. It must be in the file once, unless
    /// replace_all is set.
    old_text: String,
    /// What to put in its place.
    new_text: String,
    /// Replace every place where old_text is.
    replace_all: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
pub struct DeleteFile {
    /// From the project's folder.
    path: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct SearchDocs {
    /// Words to look for, such as `cue stack fade` or `moving head pan tilt`.
    query: String,
    /// How many sections to return. 5 if left out, at most 20.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
pub struct GetDiagnostics {
    /// Only what was logged after the record with this number, as the last answer gave it. The
    /// last 50 records if left out.
    since: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
pub struct GetState {
    /// Only these fixtures: ids of fixtures, or names of groups or tags. All if left out.
    fixtures: Option<Vec<String>>,
    /// A time of the transport, to see the show as it would be then, worked out offline without
    /// sending anything: seconds, a timecode such as "00:01:30:00", {"bar": 17, "beat": 1} or
    /// {"marker": "chorus"}. Now if left out.
    at: Option<Time>,
}

#[derive(Deserialize, JsonSchema)]
pub struct GetDmx {
    /// The universe's number, as in the patch.
    universe: u16,
}

/// Where a picture is taken from.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum CameraInput {
    /// "audience", "front", "top", "side", or the name of a camera saved in the app's stage view.
    Named(String),
    /// Metres in stage coordinates (+X stage left, +Y up, +Z towards the audience), and the
    /// vertical field of view in degrees, 50 if left out.
    At {
        position: [f64; 3],
        target: [f64; 3],
        fov: Option<f64>,
    },
}

impl CameraInput {
    fn camera(input: Option<Self>) -> Camera {
        match input {
            None => Camera::Named("audience".into()),
            Some(Self::Named(name)) => Camera::Named(name),
            Some(Self::At {
                position,
                target,
                fov,
            }) => Camera::At {
                position,
                target,
                fov: fov.unwrap_or(50.0).clamp(5.0, 120.0),
            },
        }
    }
}

#[derive(Deserialize, JsonSchema)]
pub struct RenderView {
    /// "audience" if left out.
    camera: Option<CameraInput>,
    /// In pixels, 960 by 540 if left out, at most 1600 each.
    width: Option<u32>,
    height: Option<u32>,
    /// A time of the transport, to see the look then, worked out offline: as in get_state. Now if
    /// left out.
    at: Option<Time>,
}

#[derive(Deserialize, JsonSchema)]
pub struct RenderSpan {
    /// The start and end of the section, as in get_state.
    from: Time,
    to: Time,
    /// Seconds between pictures, 1 if left out. At most 24 pictures.
    every: Option<f64>,
    /// "audience" if left out.
    camera: Option<CameraInput>,
    /// Of each picture, in pixels, 480 by 270 if left out.
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Seek {
    /// As in get_state: seconds, a timecode, {"bar", "beat"} or {"marker"}.
    to: Time,
}

#[derive(Deserialize, JsonSchema)]
pub struct Loop {
    /// The start and end of the section, as in get_state.
    from: Time,
    to: Time,
}

#[derive(Deserialize, JsonSchema)]
pub struct AnalyzeAudio {
    /// The song, from the project's folder, such as `assets/song.wav`.
    file: String,
    /// `iridian` for Iridian's own analyser, or `project` for the program that iridian.json names.
    /// If left out, that program if there is one, or else Iridian's.
    provider: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct GetAnalysis {
    /// The song, such as `assets/song.wav`, or its analysis, such as `assets/song.analysis.json`.
    file: String,
    /// Where to start, in the song: seconds from its start, or {"bar": 17}. Its start if left out.
    from: Option<SongTime>,
    /// Where to end, as from, not included. Its end if left out.
    to: Option<SongTime>,
    /// Which of tempo, bars, sections, levels, hits and beats. All but beats if left out.
    features: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Task {
    /// What the user wants to do, if known.
    task: Option<String>,
}

#[tool_router]
impl Iridian {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    #[tool(
        description = "Lists the files of the Iridian project that is open in the app, with their sizes in bytes. Leaves out hidden folders and node_modules. Give a folder to list only that part.",
        annotations(read_only_hint = true)
    )]
    async fn list_files(&self, Parameters(input): Parameters<ListFiles>) -> Result<String, String> {
        let project = self.shared.project()?;
        let folder = input
            .folder
            .as_deref()
            .map(ProjectPath::parse)
            .transpose()?;
        let listed = files::list(&project, folder.as_ref())?;
        if listed.is_empty() {
            return Ok("There are no files.".into());
        }
        Ok(listed
            .iter()
            .map(|file| format!("{} ({} bytes)\n", file.path, file.size))
            .collect())
    }

    #[tool(
        description = "Reads a file of the open project. Lines are numbered, with a tab after the number; the numbers are not part of the file. Read a file again before changing it, as the user may have changed it. Ask for a range of lines with offset and limit for long files. The project's typings of the SDK are in .iridian/types.",
        annotations(read_only_hint = true)
    )]
    async fn read_file(&self, Parameters(input): Parameters<ReadFile>) -> Result<String, String> {
        let project = self.shared.project()?;
        let file = ProjectPath::parse(&input.path)?;
        let Some(text) = files::read(&project, &file)? else {
            return Err(format!(
                "There is no file {file}. list_files shows which there are"
            ));
        };
        let limit = input.limit.unwrap_or(MAX_LINES).clamp(1, MAX_LINES);
        let (lines, start, total) = files::numbered(&text, input.offset.unwrap_or(1), limit);
        let end = start - 1 + lines.lines().count();
        Ok(match total {
            0 => format!("{file} is empty."),
            _ => format!("{file}, lines {start} to {end} of {total}:\n{lines}"),
        })
    }

    #[tool(
        description = "Creates a file in the open project, or replaces all of its text. The show reloads it at once, unless begin_changes was called, and the result says whether the code loaded. Use edit_file for small changes to a file that is there. Refused for files with unsaved changes in Iridian's editor, and in hidden folders and node_modules.",
        annotations(destructive_hint = true, idempotent_hint = true)
    )]
    async fn write_file(&self, Parameters(input): Parameters<WriteFile>) -> Result<String, String> {
        let file = ProjectPath::parse(&input.path)?;
        let content = input.content;
        self.shared
            .change(&file, "Wrote", |project| {
                let before = files::read(project, &file)?;
                files::write(project, &file, before.as_deref(), &content)?;
                Ok(Some(content.clone()))
            })
            .await
    }

    #[tool(
        description = "Changes a file of the open project by replacing old_text with new_text. old_text must be in the file exactly once (copied without line numbers), unless replace_all is set. The show reloads it at once, unless begin_changes was called, and the result says whether the code loaded. Refused for files with unsaved changes in Iridian's editor.",
        annotations(destructive_hint = true)
    )]
    async fn edit_file(&self, Parameters(input): Parameters<EditFile>) -> Result<String, String> {
        let file = ProjectPath::parse(&input.path)?;
        let all = input.replace_all.unwrap_or(false);
        self.shared
            .change(&file, "Changed", |project| {
                let Some(before) = files::read(project, &file)? else {
                    return Err(format!("There is no file {file}"));
                };
                let after = files::replace(&before, &input.old_text, &input.new_text, all)?;
                files::write(project, &file, Some(&before), &after)?;
                Ok(Some(after))
            })
            .await
    }

    #[tool(
        description = "Deletes a file of the open project, once the user has agreed to it in the app. The show reloads at once, unless begin_changes was called.",
        annotations(destructive_hint = true)
    )]
    async fn delete_file(
        &self,
        Parameters(input): Parameters<DeleteFile>,
    ) -> Result<String, String> {
        let file = ProjectPath::parse(&input.path)?;
        let project = self.shared.project()?;
        file.check_writable()?;
        files::found(&project, &file)?;
        self.shared.check_unsaved(&file)?;
        let host = self.shared.host.clone();
        let message = format!("An AI assistant wants to delete {file} from the project.");
        let agreed = tokio::task::spawn_blocking(move || host.confirm("Delete a file?", &message))
            .await
            .unwrap_or(false);
        if !agreed {
            return Err(format!(
                "The user did not agree to delete {file}, so it is still there"
            ));
        }
        self.shared
            .change(&file, "Deleted", |project| {
                files::delete(project, &file)?;
                Ok(None)
            })
            .await
    }

    #[tool(
        description = "Analyses a song of the open project, and writes what was found next to it, as assets/song.analysis.json for assets/song.wav: its tempo and bars, sections with a guess of each one's kind, levels (mix, low, mid, high) and hits (kick, snare, hat, accent, riser, silence). The show reloads with it, so that the song's bars and sections can be used in code. Iridian asks the user first if the song has an analysis already, as corrections made to it would be lost, and before a program that iridian.json names runs for the first time. Can take minutes with a provider other than Iridian's own.",
        annotations(destructive_hint = true)
    )]
    async fn analyze_audio(
        &self,
        Parameters(input): Parameters<AnalyzeAudio>,
    ) -> Result<String, String> {
        let project = self.shared.project()?;
        let file = ProjectPath::parse(&input.file)?;
        files::found(&project, &file)?;
        let song = file.as_str().to_owned();
        let provider = input.provider;
        let written = blocking(&self.shared.host, move |host| {
            host.analyse(&song, provider.as_deref())
        })
        .await??;
        let analysis = songs::read(&project, &written)?;
        let provider = analysis
            .provider
            .as_ref()
            .map(|p| format!(" with {}", p.name))
            .unwrap_or_default();
        Ok(format!(
            "Analysed {file}{provider}, and wrote {written}. The show reloads with it.\n{}The kinds of sections are guesses, each with a confidence from 0 to 1. Listen, and correct sections (and the tempo, if bars are off) in {written} with edit_file. get_analysis gives the details of a part of the song.",
            songs::summary(&analysis)
        ))
    }

    #[tool(
        description = "What the analysis of a song says, for a part of it: the tempo, where bars start, sections with their kinds and bars, levels (from 0 to 1, a few values a second) and the times of hits, in seconds from the start of the song. Narrow it down with from, to and features, as all of a song is long.",
        annotations(read_only_hint = true)
    )]
    async fn get_analysis(
        &self,
        Parameters(input): Parameters<GetAnalysis>,
    ) -> Result<String, String> {
        let project = self.shared.project()?;
        let file = ProjectPath::parse(&input.file)?;
        let (song, path) = songs::song_and_analysis(&file);
        let analysis = songs::read(&project, &path)?;
        let song = match file.as_str().ends_with(".analysis.json") {
            true => songs::find_song(&project, &song),
            false => Some(song),
        };
        let from = input.from.map(|t| t.seconds(&analysis)).transpose()?;
        let to = input.to.map(|t| t.seconds(&analysis)).transpose()?;
        let features = input.features.unwrap_or_default();
        let mut found = songs::report(&analysis, from, to, &features)?;
        let mut head = serde_json::Map::new();
        if let Some(song) = &song {
            head.insert("song".into(), song.clone().into());
        }
        head.insert("analysis".into(), path.clone().into());
        if let Some(provider) = &analysis.provider {
            head.insert("provider".into(), provider.name.clone().into());
        }
        if let Some(duration) = analysis.end() {
            head.insert("duration".into(), duration.into());
        }
        if song.and_then(|song| songs::stale(&project, &song, &analysis)) == Some(true) {
            head.insert(
                "stale".into(),
                "The song changed since it was analysed, so this may be off. Analyse it again with analyze_audio".into(),
            );
        }
        head.append(&mut found);
        Ok(serde_json::to_string(&head).unwrap_or_default())
    }

    #[tool(
        description = "Puts an audio file into the open project, from a path on this Mac or a URL, so that it can be played and analysed. It goes in assets/ by default. A download asks the user first.",
        annotations(destructive_hint = false)
    )]
    async fn import_audio(
        &self,
        Parameters(input): Parameters<ImportAudio>,
    ) -> Result<String, String> {
        let project = self.shared.project()?;
        let source = input.source.trim().to_owned();
        let file = songs::destination(&project, &source, input.to.as_deref())?;
        let size = if source.starts_with("http://") || source.starts_with("https://") {
            let host = self.shared.host.clone();
            let message =
                format!("An AI assistant wants to download {source} into the project, as {file}.");
            let agreed =
                tokio::task::spawn_blocking(move || host.confirm("Download a song?", &message))
                    .await
                    .unwrap_or(false);
            if !agreed {
                return Err(format!(
                    "The user did not agree to download {source}, so nothing was downloaded"
                ));
            }
            songs::download(&project, &source, &file).await?
        } else {
            songs::copy(&project, &source, &file)?
        };
        let megabytes = size as f64 / 1e6;
        Ok(format!(
            "Put {file} ({megabytes:.1} MB) in the project. Play it with song('{file}') or track('{file}'), and analyse it with analyze_audio."
        ))
    }

    #[tool(
        description = "Begins changes to several files of the open project that belong together. Until commit_changes, writes go to disk but the show does not reload, so it never runs half of them. Call commit_changes when done; if it is not called, the changes are committed after two minutes without more."
    )]
    async fn begin_changes(&self) -> Result<String, String> {
        let project = self.shared.project()?;
        let mut batch = self.shared.batch.lock().unwrap();
        if batch.is_some() {
            return Ok(
                "Changes were already begun. Carry on, and call commit_changes when done.".into(),
            );
        }
        self.shared.host.hold_reloads();
        *batch = Some(Batch {
            project,
            changed: BTreeMap::new(),
            last: Instant::now(),
        });
        Ok("Begun. Change the files, then call commit_changes.".into())
    }

    #[tool(
        description = "Commits the changes begun with begin_changes: the show reloads once, with all of them, and the result says whether the code loaded."
    )]
    async fn commit_changes(&self) -> Result<String, String> {
        let project = self.shared.project()?;
        let Some(batch) = self.shared.batch.lock().unwrap().take() else {
            return Err(
                "No changes were begun. Each change loads by itself without begin_changes.".into(),
            );
        };
        if batch.project != project {
            self.shared.host.release_reloads();
            return Err("Another project was opened meanwhile, so nothing was loaded.".into());
        }
        tokio::time::sleep(SETTLE.saturating_sub(batch.last.elapsed())).await;
        let others: Vec<String> = batch
            .changed
            .iter()
            .filter(|(file, now)| files::read(&project, file).ok().flatten() != **now)
            .map(|(file, _)| file.to_string())
            .collect();
        let report = self.shared.finish().await;
        let mut text = format!(
            "Committed changes to {} files. {}",
            batch.changed.len(),
            describe(&report)
        );
        if !others.is_empty() {
            text.push_str(&format!(
                "\nSomeone else changed these files meanwhile, so they are not as they were written: {}. Read them again.",
                others.join(", ")
            ));
        }
        Ok(text)
    }

    #[tool(
        description = "Searches Iridian's guide, its guide for AI assistants and the typings of the SDK, and returns the sections that fit best. Use few, specific words.",
        annotations(read_only_hint = true)
    )]
    async fn search_docs(&self, Parameters(input): Parameters<SearchDocs>) -> String {
        self.shared
            .docs
            .search(&input.query, input.limit.unwrap_or(5).min(20))
    }

    #[tool(
        description = "What is wrong with the show's code, and what it logged: every type error with its file, line and column, whether the script runs, and the log (runtime errors, functions the watchdog stopped, console output, warnings). Pass the number the last answer gave as since to see only what is new.",
        annotations(read_only_hint = true)
    )]
    async fn get_diagnostics(
        &self,
        Parameters(input): Parameters<GetDiagnostics>,
    ) -> Result<String, String> {
        self.shared.project()?;
        let found =
            blocking(&self.shared.host, move |host| host.diagnostics(input.since)).await??;
        let mut text = format!("The script is {}.\n", found.script);
        match found.type_errors.len() {
            0 => text.push_str("There are no type errors"),
            1 => text.push_str("1 type error:"),
            count => text.push_str(&format!("{count} type errors:")),
        }
        if !found.types_checked {
            text.push_str(" (the latest changes are still being checked)");
        }
        text.push('\n');
        for error in found.type_errors.iter().take(MAX_TYPE_ERRORS) {
            text.push_str(&format!("- {error}\n"));
        }
        if found.type_errors.len() > MAX_TYPE_ERRORS {
            let more = found.type_errors.len() - MAX_TYPE_ERRORS;
            text.push_str(&format!("- and {more} more\n"));
        }
        match found.records.is_empty() {
            true => text.push_str("Nothing was logged since.\n"),
            false => text.push_str("The log:\n"),
        }
        for record in &found.records {
            let source = match record.source.as_str() {
                "script" => "console ",
                _ => "",
            };
            let location = record
                .location
                .as_deref()
                .map(|l| format!("{l}: "))
                .unwrap_or_default();
            text.push_str(&format!(
                "#{} {source}{} {location}{}\n",
                record.number, record.level, record.message
            ));
        }
        text.push_str(&format!(
            "The last record is #{}: pass since={} to see only what comes after.",
            found.last, found.last
        ));
        Ok(text)
    }

    #[tool(
        description = "How the show is: the value of each attribute of each fixture (after layers are merged and the grand master, before DMX), the effects that run, where each cue stack is, layers, the transport and the tempo. With at, as the show would be at that time of the transport, worked out offline from the code on disk without sending anything; script functions given to at() are not chased there. Narrow it down with fixtures.",
        annotations(read_only_hint = true)
    )]
    async fn get_state(&self, Parameters(input): Parameters<GetState>) -> Result<String, String> {
        self.shared.project()?;
        let fixtures = input.fixtures.unwrap_or_default();
        let state = blocking(&self.shared.host, move |host| {
            host.state(&fixtures, input.at)
        })
        .await??;
        Ok(serde_json::to_string_pretty(&state).unwrap_or_default())
    }

    #[tool(
        description = "The values of a DMX universe as they are sent now, with the fixture and attribute each patched channel is for. Use get_state for attributes; this is for checking the patch and channel mapping.",
        annotations(read_only_hint = true)
    )]
    async fn get_dmx(&self, Parameters(input): Parameters<GetDmx>) -> Result<String, String> {
        self.shared.project()?;
        let number = input.universe;
        let universe = blocking(&self.shared.host, move |host| host.dmx(number)).await??;
        let mut text = format!("Universe {number}, as it is sent now.\n");
        let owners: BTreeMap<usize, &str> = universe
            .owners
            .iter()
            .map(|(channel, owner)| (*channel, owner.as_str()))
            .collect();
        let mut stray = Vec::new();
        for (i, value) in universe.values.iter().enumerate() {
            let channel = i + 1;
            match owners.get(&channel) {
                Some(owner) => text.push_str(&format!("{channel}: {value} ({owner})\n")),
                None if *value != 0 => stray.push(format!("{channel}: {value}")),
                None => {}
            }
        }
        if owners.is_empty() {
            text.push_str("No fixture is patched in it.\n");
        }
        if !stray.is_empty() {
            text.push_str(&format!(
                "Channels that no fixture has, and are not 0: {}\n",
                stray.join(", ")
            ));
        }
        Ok(text)
    }

    #[tool(
        description = "A picture of the show in Iridian's 3D view, as a PNG: the stage, the fixtures and their beams. From a preset camera, one saved in the app, or a position, target and field of view, such as one that matches a photo. With at, the look at that time of the transport, worked out offline.",
        annotations(read_only_hint = true)
    )]
    async fn render_view(
        &self,
        Parameters(input): Parameters<RenderView>,
    ) -> Result<CallToolResult, String> {
        self.shared.project()?;
        let (width, height) = size(input.width, input.height, PICTURE);
        let render = Render {
            camera: CameraInput::camera(input.camera),
            width,
            height,
            at: input.at,
        };
        let png = blocking(&self.shared.host, move |host| host.render(render)).await??;
        Ok(picture(png, format!("The 3D view, {width} by {height}.")))
    }

    #[tool(
        description = "Pictures of a section of the show, worked out offline without sending anything, in one PNG with each picture's time on it, and what runs at each time: the cues stacks are at and the effects that run. For checking how a song's programming plays out. At most 24 pictures.",
        annotations(read_only_hint = true)
    )]
    async fn render_span(
        &self,
        Parameters(input): Parameters<RenderSpan>,
    ) -> Result<CallToolResult, String> {
        self.shared.project()?;
        let (width, height) = size(input.width, input.height, TILE);
        let every = input.every.unwrap_or(1.0);
        if !(every.is_finite() && every >= 0.04) {
            return Err("every must be at least 0.04 seconds".into());
        }
        let span = SpanRequest {
            camera: CameraInput::camera(input.camera),
            from: input.from,
            to: input.to,
            every,
            width,
            height,
        };
        let span = blocking(&self.shared.host, move |host| host.render_span(span)).await??;
        Ok(picture(span.image, span.summary))
    }

    #[tool(
        description = "Plays the transport in the app, with audio, the 3D view and, if outputs are on, the real fixtures. For previewing while the user watches. Not possible while the transport follows timecode."
    )]
    async fn transport_play(&self) -> Result<String, String> {
        self.transport(TransportCommand::Play).await
    }

    #[tool(description = "Pauses the transport in the app.")]
    async fn transport_pause(&self) -> Result<String, String> {
        self.transport(TransportCommand::Pause).await
    }

    #[tool(
        description = "Sends the transport in the app to a time. It plays on from there if it was playing."
    )]
    async fn transport_seek(&self, Parameters(input): Parameters<Seek>) -> Result<String, String> {
        self.transport(TransportCommand::Seek(input.to)).await
    }

    #[tool(
        description = "Plays a section over and over in the app, from its start, while the user watches: at its end, the transport goes back to its start, and audio follows. Ends with transport_clear_loop. Only while programming, and not while the transport follows timecode."
    )]
    async fn transport_loop(&self, Parameters(input): Parameters<Loop>) -> Result<String, String> {
        self.transport(TransportCommand::Loop(input.from, input.to))
            .await
    }

    #[tool(description = "Stops looping a section. The transport plays on.")]
    async fn transport_clear_loop(&self) -> Result<String, String> {
        self.transport(TransportCommand::ClearLoop).await
    }
}

impl Iridian {
    async fn transport(&self, command: TransportCommand) -> Result<String, String> {
        self.shared.project()?;
        blocking(&self.shared.host, move |host| host.transport(command)).await?
    }
}

#[prompt_router]
impl Iridian {
    /// Sets an assistant up to program the show that is open in Iridian.
    #[prompt(name = "program-show")]
    async fn program_show(&self, Parameters(input): Parameters<Task>) -> Vec<PromptMessage> {
        program_show(input.task)
    }
}

/// The tools, as the bridge offers them while the app is not there.
pub(crate) fn tools() -> Vec<Tool> {
    Iridian::tool_router().list_all()
}

pub(crate) fn prompts() -> Vec<Prompt> {
    Iridian::prompt_router().list_all()
}

/// The `program-show` prompt, for a task, if there is one.
pub(crate) fn program_show(task: Option<String>) -> Vec<PromptMessage> {
    let mut text = String::from(
        "Help me program the lighting show that is open in Iridian, using the Iridian tools. First read the resource iridian://docs/ai/authoring and follow it. Then list the project's files and read the ones that matter, before changing anything. Keep to the project's style. Group changes to several files with begin_changes and commit_changes, and fix whatever the result says did not load, and every type error. Before saying that you are done, check that it looks as asked: render_view after a change to a look or to positions, or render_span over a section of a song, and get_diagnostics for runtime errors.",
    );
    if let Some(task) = task.filter(|task| !task.trim().is_empty()) {
        text.push_str("\n\nThe task: ");
        text.push_str(&task);
    }
    vec![PromptMessage::new_text(Role::User, text)]
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for Iridian {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_prompts()
            .enable_resources()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("iridian", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(resources(
            &self.shared.docs,
        )))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let uri = request.uri;
        if uri == docs::FIXTURES {
            self.shared
                .project()
                .map_err(|e| ErrorData::invalid_request(e, None))?;
            let fixtures = self
                .shared
                .host
                .fixtures()
                .map_err(|e| ErrorData::internal_error(e, None))?;
            let text = serde_json::to_string_pretty(&fixtures).unwrap_or_default();
            let contents = ResourceContents::text(text, uri).with_mime_type("application/json");
            return Ok(ReadResourceResult::new(vec![contents]).into());
        }
        match self.shared.docs.get(&uri) {
            Some(document) => {
                let contents = ResourceContents::text(&document.text, uri);
                Ok(ReadResourceResult::new(vec![contents]).into())
            }
            None => Err(ErrorData::resource_not_found(
                format!("There is no {uri}. List the resources to see which there are"),
                None,
            )),
        }
    }
}

/// The docs, and the fixture types of the open project.
pub(crate) fn resources(docs: &Docs) -> Vec<Resource> {
    let mut resources: Vec<Resource> = docs
        .documents
        .iter()
        .map(|document| {
            let mime = match document.uri.starts_with(docs::TYPES) {
                true => "text/plain",
                false => "text/markdown",
            };
            Resource::new(&document.uri, &document.title).with_mime_type(mime)
        })
        .collect();
    resources.push(
        Resource::new(docs::FIXTURES, "Fixture types of the open project")
            .with_description("The modes, channels, attributes and ranges of every fixture type that the open project uses")
            .with_mime_type("application/json"),
    );
    resources
}
