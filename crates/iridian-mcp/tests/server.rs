//! The server with a pretend app, through rmcp's own client, over HTTP and through the bridge.

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
};

use iridian_mcp::{
    Diagnostics, Host, LoadReport, LogEntry, Project, Render, Server, Span, SpanRequest, Time,
    TransportCommand, Universe,
};
use rmcp::{
    RoleClient, ServiceExt,
    model::{
        CallToolRequestParams, ClientConfig, GetPromptRequestParams, ReadResourceRequestParams,
    },
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};

const TOKEN: &str = "secret-token";

#[derive(Default)]
struct App {
    project: Mutex<Option<PathBuf>>,
    locked: AtomicBool,
    unsaved: Mutex<Vec<String>>,
    held: AtomicBool,
    /// How often the code was loaded for changes.
    loads: AtomicUsize,
    /// Whether the user agrees.
    agree: AtomicBool,
    asked: AtomicUsize,
    /// What was asked of the show, as text.
    asked_for: Mutex<Vec<String>>,
}

impl Host for App {
    fn project(&self) -> Option<Project> {
        let path = self.project.lock().unwrap().clone()?;
        Some(Project {
            path,
            locked: self.locked.load(SeqCst),
        })
    }
    fn unsaved(&self) -> Vec<String> {
        self.unsaved.lock().unwrap().clone()
    }
    fn hold_reloads(&self) {
        self.held.store(true, SeqCst);
    }
    fn finish_changes(&self) -> LoadReport {
        assert!(self.held.swap(false, SeqCst), "finished without holding");
        self.loads.fetch_add(1, SeqCst);
        LoadReport {
            state: "failed".into(),
            problems: vec!["src/main.ts:1:1: oops".into()],
            type_errors: Some(2),
        }
    }
    fn release_reloads(&self) {
        self.held.store(false, SeqCst);
    }
    fn confirm(&self, _title: &str, _message: &str) -> bool {
        self.asked.fetch_add(1, SeqCst);
        self.agree.load(SeqCst)
    }
    fn analyse(&self, file: &str, _provider: Option<&str>) -> Result<String, String> {
        let path = iridian_core::analysis::path_for(file);
        let analysis = r#"{ "version": 1, "duration": 8, "provider": { "name": "test" }, "tempo": [{ "at": 0, "bpm": 120, "bar": 1 }], "sections": [{ "bar": 1, "kind": "intro", "confidence": 0.5 }, { "bar": 3, "kind": "chorus", "confidence": 0.8 }] }"#;
        let project = self.project.lock().unwrap().clone().ok_or("no project")?;
        std::fs::write(project.join(&path), analysis).map_err(|e| e.to_string())?;
        Ok(path)
    }
    fn fixtures(&self) -> Result<Value, String> {
        Ok(json!({ "Generic RGB": { "modes": ["3ch"] } }))
    }
    fn typings(&self) -> Vec<(String, String)> {
        vec![(
            "sdk/index.d.ts".into(),
            "/** Declares a cue stack. */\nexport declare function cueStack(name: string): void;\n"
                .into(),
        )]
    }
    fn diagnostics(&self, since: Option<u64>) -> Result<Diagnostics, String> {
        let records = (1..=3)
            .filter(|number| Some(*number) > since)
            .map(|number| LogEntry {
                number,
                level: "error".into(),
                source: "script".into(),
                message: format!("record {number}"),
                location: Some("src/main.ts:2:3".into()),
            });
        Ok(Diagnostics {
            script: "running".into(),
            type_errors: vec![
                "src/main.ts:1:7: Type 'string' is not assignable to type 'number'.".into(),
            ],
            types_checked: true,
            records: records.collect(),
            last: 3,
        })
    }
    fn state(&self, fixtures: &[String], at: Option<Time>) -> Result<Value, String> {
        self.ask(format!("state {fixtures:?} {at:?}"));
        Ok(json!({ "fixtures": fixtures, "at": at }))
    }
    fn dmx(&self, universe: u16) -> Result<Universe, String> {
        self.ask(format!("dmx {universe}"));
        let mut values = vec![0; 512];
        values[0] = 255;
        values[99] = 7;
        Ok(Universe {
            values,
            owners: vec![(1, "par dimmer".into()), (2, "par color.red".into())],
        })
    }
    fn render(&self, render: Render) -> Result<Vec<u8>, String> {
        self.ask(format!(
            "render {:?} {}x{} {:?}",
            render.camera, render.width, render.height, render.at
        ));
        Ok(b"PNG".to_vec())
    }
    fn render_span(&self, span: SpanRequest) -> Result<Span, String> {
        self.ask(format!(
            "span {:?} {} {} {}",
            span.camera, span.from, span.to, span.every
        ));
        Ok(Span {
            image: b"PNG".to_vec(),
            summary: "0:00.0: nothing runs".into(),
        })
    }
    fn transport(&self, command: TransportCommand) -> Result<String, String> {
        self.ask(format!("transport {command:?}"));
        Ok("The transport is at 00:00:00:00".into())
    }
}

impl App {
    fn ask(&self, what: String) {
        self.asked_for.lock().unwrap().push(what);
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    project: PathBuf,
    app: Arc<App>,
    server: Server,
}

fn setup() -> Setup {
    setup_at(0)
}

/// The app, with AI integration on at `port`, or at a free one if it is 0.
fn setup_at(port: u16) -> Setup {
    // The tests make reqwest clients of their own too.
    iridian_mcp::install_crypto();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap().join("show");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(project.join("src/main.ts"), "const a = 1\nconst b = 2\n").unwrap();
    let app = Arc::new(App::default());
    *app.project.lock().unwrap() = Some(project.clone());
    let server = Server::start(port, TOKEN.into(), app.clone()).unwrap();
    Setup {
        _dir: dir,
        project,
        app,
        server,
    }
}

async fn connect(setup: &Setup) -> RunningService<RoleClient, ClientConfig> {
    let url = format!("http://{}/mcp", setup.server.address());
    let config = StreamableHttpClientTransportConfig::with_uri(url).auth_header(TOKEN);
    let transport: StreamableHttpClientTransport<reqwest::Client> =
        StreamableHttpClientTransport::from_config(config);
    ClientConfig::default().serve(transport).await.unwrap()
}

/// The text of a tool's result, and whether it is an error.
async fn call(
    client: &RunningService<RoleClient, ClientConfig>,
    tool: &str,
    args: Value,
) -> (String, bool) {
    let params = CallToolRequestParams::new(tool.to_owned())
        .with_arguments(args.as_object().cloned().unwrap_or_default());
    let result = serde_json::to_value(client.call_tool(params).await.unwrap()).unwrap();
    let text = result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    (text, result["isError"] == json!(true))
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_without_the_token_or_from_web_pages_are_refused() {
    let setup = setup();
    let url = format!("http://{}/mcp", setup.server.address());
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let post = |token: Option<&str>, origin: Option<&str>| {
        let mut request = reqwest::Client::new()
            .post(&url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(body);
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        request.send()
    };
    assert_eq!(post(None, None).await.unwrap().status(), 401);
    assert_eq!(post(Some("wrong"), None).await.unwrap().status(), 401);
    let page = post(Some(TOKEN), Some("http://evil.example"))
        .await
        .unwrap();
    assert_eq!(page.status(), 403);
    assert!(!setup.server.connected());
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_read_and_changed_and_each_change_loads() {
    let setup = setup();
    let client = connect(&setup).await;
    assert!(setup.server.connected());
    let tools: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect();
    for tool in [
        "list_files",
        "read_file",
        "write_file",
        "edit_file",
        "delete_file",
        "begin_changes",
        "commit_changes",
        "search_docs",
    ] {
        assert!(tools.contains(&tool.to_owned()), "{tool}");
    }

    let (listed, _) = call(&client, "list_files", json!({})).await;
    assert_eq!(listed, "src/main.ts (24 bytes)\n");
    let (read, _) = call(
        &client,
        "read_file",
        json!({ "path": "src/main.ts", "offset": 2 }),
    )
    .await;
    assert_eq!(read, "src/main.ts, lines 2 to 2 of 2:\n2\tconst b = 2\n");

    let (edited, error) = call(
        &client,
        "edit_file",
        json!({ "path": "src/main.ts", "old_text": "const b = 2", "new_text": "const b = 3" }),
    )
    .await;
    assert!(!error, "{edited}");
    assert!(
        edited.contains("could not be loaded") && edited.contains("oops"),
        "{edited}"
    );
    assert_eq!(
        fs::read_to_string(setup.project.join("src/main.ts")).unwrap(),
        "const a = 1\nconst b = 3\n"
    );
    assert_eq!(setup.app.loads.load(SeqCst), 1);

    let (_, error) = call(
        &client,
        "write_file",
        json!({ "path": "src/new.ts", "content": "x" }),
    )
    .await;
    assert!(!error);
    assert_eq!(setup.app.loads.load(SeqCst), 2);

    let (outside, error) = call(
        &client,
        "write_file",
        json!({ "path": "../x.ts", "content": "x" }),
    )
    .await;
    assert!(
        error && outside.contains("not inside the project"),
        "{outside}"
    );
    assert!(!setup.project.join("../x.ts").exists());
    assert!(!setup.app.held.load(SeqCst));
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_that_belong_together_load_once() {
    let setup = setup();
    let client = connect(&setup).await;
    call(&client, "begin_changes", json!({})).await;
    assert!(setup.app.held.load(SeqCst));
    for file in ["src/a.ts", "src/b.ts"] {
        let (text, error) = call(
            &client,
            "write_file",
            json!({ "path": file, "content": "x" }),
        )
        .await;
        assert!(!error && text.contains("commit_changes"), "{text}");
    }
    assert_eq!(setup.app.loads.load(SeqCst), 0);
    fs::write(setup.project.join("src/b.ts"), "by hand").unwrap();
    let (committed, error) = call(&client, "commit_changes", json!({})).await;
    assert!(!error, "{committed}");
    assert!(
        committed.contains("2 files") && committed.contains("src/b.ts"),
        "{committed}"
    );
    assert_eq!(setup.app.loads.load(SeqCst), 1);
    let (_, error) = call(&client, "commit_changes", json!({})).await;
    assert!(error);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_done_in_show_lock_or_to_unsaved_files() {
    let setup = setup();
    let client = connect(&setup).await;
    setup.unsaved_main();
    let (text, error) = call(
        &client,
        "write_file",
        json!({ "path": "src/main.ts", "content": "x" }),
    )
    .await;
    assert!(error && text.contains("not saved"), "{text}");

    setup.app.locked.store(true, SeqCst);
    for (tool, args) in [
        ("list_files", json!({})),
        ("read_file", json!({ "path": "src/main.ts" })),
        (
            "write_file",
            json!({ "path": "src/other.ts", "content": "x" }),
        ),
        ("begin_changes", json!({})),
        ("get_diagnostics", json!({})),
        ("get_state", json!({})),
        ("get_dmx", json!({ "universe": 1 })),
        ("render_view", json!({})),
        ("render_span", json!({ "from": 0, "to": 4 })),
        ("transport_play", json!({})),
        ("transport_loop", json!({ "from": 0, "to": 4 })),
    ] {
        let (text, error) = call(&client, tool, args).await;
        assert!(error && text.contains("Show Lock"), "{tool}: {text}");
    }
    let fixtures = ReadResourceRequestParams::new("iridian://project/fixtures");
    assert!(client.read_resource(fixtures).await.is_err());
    // The docs touch neither the project nor the show.
    let (found, error) = call(&client, "search_docs", json!({ "query": "cue stack" })).await;
    assert!(!error && found.contains("cueStack"), "{found}");
    assert_eq!(
        fs::read_to_string(setup.project.join("src/main.ts")).unwrap(),
        "const a = 1\nconst b = 2\n"
    );
    assert!(!setup.project.join("src/other.ts").exists());
    assert_eq!(setup.app.loads.load(SeqCst), 0);
    assert!(setup.app.asked_for.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_show_can_be_checked() {
    let setup = setup();
    let client = connect(&setup).await;

    // Writes say whether there are type errors.
    let (text, _) = call(
        &client,
        "write_file",
        json!({ "path": "src/a.ts", "content": "x" }),
    )
    .await;
    assert!(text.contains("2 type errors"), "{text}");

    let (text, error) = call(&client, "get_diagnostics", json!({})).await;
    assert!(!error, "{text}");
    for part in [
        "running",
        "1 type error:",
        "src/main.ts:1:7",
        "#1 console error src/main.ts:2:3: record 1",
        "since=3",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let (text, _) = call(&client, "get_diagnostics", json!({ "since": 2 })).await;
    assert!(
        text.contains("record 3") && !text.contains("record 2"),
        "{text}"
    );

    let (text, _) = call(
        &client,
        "get_state",
        json!({ "fixtures": ["pars"], "at": { "bar": 17 } }),
    )
    .await;
    assert!(text.contains("\"bar\": 17"), "{text}");

    let (text, _) = call(&client, "get_dmx", json!({ "universe": 1 })).await;
    assert!(
        text.contains("1: 255 (par dimmer)") && text.contains("2: 0 (par color.red)"),
        "{text}"
    );
    assert!(text.contains("not 0: 100: 7"), "{text}");

    // Pictures are images.
    let params = CallToolRequestParams::new("render_view").with_arguments(
        json!({ "camera": { "position": [0, 2, 10], "target": [0, 1, 0] }, "width": 5000 })
            .as_object()
            .cloned()
            .unwrap(),
    );
    let result = serde_json::to_value(client.call_tool(params).await.unwrap()).unwrap();
    assert_eq!(result["content"][0]["type"], "image");
    assert_eq!(result["content"][0]["mimeType"], "image/png");
    assert_eq!(result["content"][0]["data"], "UE5H");
    let (text, error) = call(
        &client,
        "render_span",
        json!({ "from": "00:00:10:00", "to": 20, "every": 0.01 }),
    )
    .await;
    assert!(error && text.contains("0.04"), "{text}");
    let params = CallToolRequestParams::new("render_span").with_arguments(
        json!({ "from": { "marker": "chorus" }, "to": 20, "camera": "top" })
            .as_object()
            .cloned()
            .unwrap(),
    );
    let result = serde_json::to_value(client.call_tool(params).await.unwrap()).unwrap();
    assert_eq!(result["content"][1]["text"], "0:00.0: nothing runs");

    for (tool, args) in [
        ("transport_play", json!({})),
        ("transport_seek", json!({ "to": { "marker": "verse" } })),
        ("transport_loop", json!({ "from": 4, "to": "00:00:08:00" })),
        ("transport_clear_loop", json!({})),
        ("transport_pause", json!({})),
    ] {
        let (text, error) = call(&client, tool, args).await;
        assert!(!error && text.contains("00:00:00:00"), "{tool}: {text}");
    }
    let asked = setup.app.asked_for.lock().unwrap().clone();
    assert_eq!(
        asked,
        [
            r#"state ["pars"] Some(Object {"bar": Number(17)})"#,
            "dmx 1",
            "render At { position: [0.0, 2.0, 10.0], target: [0.0, 1.0, 0.0], fov: 50.0 } 1600x540 None",
            r#"span Named("top") {"marker":"chorus"} 20 1"#,
            "transport Play",
            r#"transport Seek(Object {"marker": String("verse")})"#,
            r#"transport Loop(Number(4), String("00:00:08:00"))"#,
            "transport ClearLoop",
            "transport Pause",
        ]
    );
}

impl Setup {
    fn unsaved_main(&self) {
        self.app.unsaved.lock().unwrap().push("src/main.ts".into());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_deleted_only_if_the_user_agrees() {
    let setup = setup();
    let client = connect(&setup).await;
    let (text, error) = call(&client, "delete_file", json!({ "path": "src/main.ts" })).await;
    assert!(error && text.contains("did not agree"), "{text}");
    assert!(setup.project.join("src/main.ts").exists());
    setup.app.agree.store(true, SeqCst);
    let (text, error) = call(&client, "delete_file", json!({ "path": "src/main.ts" })).await;
    assert!(!error, "{text}");
    assert!(!setup.project.join("src/main.ts").exists());
    assert_eq!(setup.app.asked.load(SeqCst), 2);
}

/// Serves `body` once, over plain HTTP, and returns its URL.
fn serve_once(body: &'static [u8]) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
    });
    format!("http://{address}/songs/Other%20Song.flac")
}

#[tokio::test(flavor = "multi_thread")]
async fn songs_are_imported_analysed_and_read() {
    let setup = setup();
    let client = connect(&setup).await;
    let outside = setup.project.parent().unwrap().join("song.wav");
    fs::write(&outside, b"RIFF....WAVE").unwrap();
    let source = outside.to_str().unwrap();
    let (text, error) = call(&client, "import_audio", json!({ "source": source })).await;
    assert!(!error, "{text}");
    assert!(text.contains("Put assets/song.wav"), "{text}");
    assert_eq!(
        fs::read(setup.project.join("assets/song.wav")).unwrap(),
        b"RIFF....WAVE"
    );
    let (text, error) = call(&client, "import_audio", json!({ "source": source })).await;
    assert!(error && text.contains("already"), "{text}");

    // A download, once the user agrees.
    let url = serve_once(b"fLaC");
    let (text, error) = call(&client, "import_audio", json!({ "source": url })).await;
    assert!(error && text.contains("did not agree"), "{text}");
    setup.app.agree.store(true, SeqCst);
    let (text, error) = call(&client, "import_audio", json!({ "source": url })).await;
    assert!(!error, "{text}");
    assert_eq!(
        fs::read(setup.project.join("assets/Other Song.flac")).unwrap(),
        b"fLaC"
    );

    let (text, error) = call(
        &client,
        "get_analysis",
        json!({ "file": "assets/song.wav" }),
    )
    .await;
    assert!(error && text.contains("analyze_audio"), "{text}");
    let (text, error) = call(
        &client,
        "analyze_audio",
        json!({ "file": "assets/song.wav" }),
    )
    .await;
    assert!(!error, "{text}");
    assert!(text.contains("wrote assets/song.analysis.json"), "{text}");
    assert!(
        text.contains("intro at bar 1 (0.5), chorus at bar 3 (0.8)"),
        "{text}"
    );
    let args = json!({ "file": "assets/song.analysis.json", "from": { "bar": 3 }, "features": ["sections", "bars"] });
    let (text, error) = call(&client, "get_analysis", args).await;
    assert!(!error, "{text}");
    let found: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(found["song"], "assets/song.wav");
    assert_eq!(found["from"], 4.0);
    assert_eq!(found["bars"], json!([[3, 4.0], [4, 6.0]]));
    assert_eq!(found["sections"][0]["kind"], "chorus");
    assert!(found.get("tempo").is_none());

    setup.app.locked.store(true, SeqCst);
    let (text, error) = call(
        &client,
        "analyze_audio",
        json!({ "file": "assets/song.wav" }),
    )
    .await;
    assert!(error && text.contains("Show Lock"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn docs_typings_fixtures_and_prompts_are_given() {
    let setup = setup();
    let client = connect(&setup).await;
    let resources = client.list_all_resources().await.unwrap();
    let uris: Vec<&str> = resources.iter().map(|r| r.uri.as_str()).collect();
    for uri in [
        "iridian://docs/ai/authoring",
        "iridian://docs/guide/cues",
        "iridian://sdk/types",
        "iridian://project/fixtures",
    ] {
        assert!(uris.contains(&uri), "{uri}");
    }
    let read = |uri: &str| client.read_resource(ReadResourceRequestParams::new(uri.to_owned()));
    let fixtures = serde_json::to_value(read("iridian://project/fixtures").await.unwrap()).unwrap();
    assert!(
        fixtures["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Generic RGB")
    );
    let types = serde_json::to_value(read("iridian://sdk/types").await.unwrap()).unwrap();
    assert!(
        types["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("cueStack")
    );
    assert!(read("iridian://docs/nothing").await.is_err());
    let prompt = client
        .get_prompt(GetPromptRequestParams::new("program-show"))
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&prompt)
            .unwrap()
            .contains("iridian://docs/ai/authoring")
    );
}

/// A bridge to the app at `port`, as `iridian mcp` is, with `token`.
fn bridge(
    port: u16,
    token: Option<&str>,
) -> (tokio::io::DuplexStream, tokio::task::JoinHandle<()>) {
    let (client_end, bridge_end) = tokio::io::duplex(64 * 1024);
    let (input, output) = tokio::io::split(bridge_end);
    let target = iridian_mcp::Target {
        port: Some(port),
        token: token.map(str::to_owned),
        dir: None,
    };
    let bridge = tokio::spawn(async move {
        iridian_mcp::bridge(input, output, target).await.unwrap();
    });
    (client_end, bridge)
}

/// A port that nothing listens on, as it was just free.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_bridge_passes_everything_on() {
    let setup = setup();
    let (client_end, bridge) = bridge(setup.server.address().port(), Some(TOKEN));
    let client = ClientConfig::default().serve(client_end).await.unwrap();
    let (read, error) = call(&client, "read_file", json!({ "path": "src/main.ts" })).await;
    assert!(!error && read.contains("const a = 1"), "{read}");
    let (_, error) = call(
        &client,
        "write_file",
        json!({ "path": "src/x.ts", "content": "x" }),
    )
    .await;
    assert!(!error);
    assert_eq!(setup.app.loads.load(SeqCst), 1);
    // The app's resources, typings included.
    let resources = client.list_all_resources().await.unwrap();
    assert!(
        resources
            .iter()
            .any(|r| r.uri == "iridian://sdk/types/sdk/index.d.ts")
    );
    client.cancel().await.unwrap();
    bridge.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_bridge_offers_everything_before_the_app_runs_and_finds_it_when_it_does() {
    let port = free_port();
    let (client_end, bridge) = bridge(port, Some(TOKEN));
    let client = ClientConfig::default().serve(client_end).await.unwrap();

    // Without the app: the same tools, the prompt and the docs, and tools that say why they fail.
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 21);
    assert_eq!(client.list_all_prompts().await.unwrap().len(), 1);
    let resources = client.list_all_resources().await.unwrap();
    assert!(
        resources
            .iter()
            .any(|r| r.uri == "iridian://docs/ai/authoring")
    );
    let guide = client
        .read_resource(ReadResourceRequestParams::new(
            "iridian://docs/ai/authoring",
        ))
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&guide)
            .unwrap()
            .contains("Programming Iridian shows")
    );
    let (found, error) = call(&client, "search_docs", json!({ "query": "cue stack" })).await;
    assert!(!error && found.contains("cue"), "{found}");
    let (text, error) = call(&client, "list_files", json!({})).await;
    assert!(error && text.contains("not running"), "{text}");

    // The app starts: the next call reaches it, with no restart.
    let setup = setup_at(port);
    let (read, error) = call(&client, "read_file", json!({ "path": "src/main.ts" })).await;
    assert!(!error && read.contains("const a = 1"), "{read}");

    // It quits, and then starts again.
    drop(setup);
    let (text, error) = call(&client, "list_files", json!({})).await;
    assert!(error, "{text}");
    let _setup = setup_at(port);
    let (read, error) = call(&client, "read_file", json!({ "path": "src/main.ts" })).await;
    assert!(!error && read.contains("const a = 1"), "{read}");

    client.cancel().await.unwrap();
    bridge.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_bridge_says_when_the_token_is_missing_or_wrong() {
    let setup = setup();
    let port = setup.server.address().port();
    for (token, says) in [
        (None, "never been turned on"),
        (Some("old"), "refused the token"),
    ] {
        let (client_end, bridge) = bridge(port, token);
        let client = ClientConfig::default().serve(client_end).await.unwrap();
        let (text, error) = call(&client, "list_files", json!({})).await;
        assert!(error && text.contains(says), "{text}");
        client.cancel().await.unwrap();
        bridge.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn clients_of_the_newest_version_work_through_the_bridge() {
    use rmcp::{ClientLifecycleMode, ClientServiceExt, model::ProtocolVersion};
    let setup = setup();
    let (client_end, bridge) = bridge(setup.server.address().port(), Some(TOKEN));
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            client_end,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .unwrap();
    let (read, error) = call(&client, "read_file", json!({ "path": "src/main.ts" })).await;
    assert!(!error && read.contains("const a = 1"), "{read}");
    client.cancel().await.unwrap();
    bridge.await.unwrap();
}
