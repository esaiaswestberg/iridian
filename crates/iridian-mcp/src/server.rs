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
        Implementation, ListResourcesResult, PaginatedRequestParams, Prompt, PromptMessage,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
        ResourceContents, Role, ServerCapabilities, ServerConfig, Tool,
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
    host::{Host, LoadReport},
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

const NO_PROJECT: &str = "No project is open in Iridian. Ask the user to open one in the app.";
const LOCKED: &str = "Show Lock is on in Iridian, so the AI tools are off and nothing was done. The user can turn Show Lock off in the app (⌘L) to carry on programming.";

pub(crate) const INSTRUCTIONS: &str = "Iridian is a lighting console in which the show is a TypeScript program. These tools read and change the files of the project that is open in the Iridian app, which reloads the code when they change, while DMX output carries on. Before writing show code, read iridian://docs/ai/authoring, and look up the SDK with search_docs or iridian://sdk/types. Read a file before changing it, as the user may have changed it. To change several files, call begin_changes first and commit_changes at the end, so that the show reloads once. Nothing works while Show Lock is on.";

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
    text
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
        "Help me program the lighting show that is open in Iridian, using the Iridian tools. First read the resource iridian://docs/ai/authoring and follow it. Then list the project's files and read the ones that matter, before changing anything. Keep to the project's style. Group changes to several files with begin_changes and commit_changes, and fix whatever the result says did not load.",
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
