//! `iridian mcp`: MCP on stdio, for clients that start the servers they use, such as Claude Desktop.
//!
//! Such clients start it when they start, which may be before Iridian is running, and keep it until
//! they quit, while the app may quit, restart, or have AI integration turned off and on. So the
//! bridge is a server of its own: it always offers the same tools, prompt and docs, and reaches the
//! app only when a request needs it, connecting then, and again whenever the connection was lost.
//! The port and token are read from the app's settings at every connection, so that changing them
//! there needs no restart.

use std::{
    fmt,
    future::Future,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use rmcp::{
    ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ClientConfig, ContentBlock,
        GetPromptRequestParams, GetPromptResponse, GetPromptResult, Implementation,
        ListPromptsResult, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, ResourceContents,
        ServerCapabilities, ServerConfig,
    },
    service::{Peer, RequestContext, RunningService, ServiceError},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::Mutex,
};

use crate::{
    config::{DEFAULT_PORT, PATH, read_port, read_token},
    docs::Docs,
    server,
};

/// How long to wait for the app to accept a connection. It is on this Mac, so it answers at once
/// if it is there.
const CONNECT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct BridgeError(String);

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BridgeError {}

/// Where the app is, and its token.
#[derive(Clone, Debug, Default)]
pub struct Target {
    /// The port, if not the one in the settings.
    pub port: Option<u16>,
    /// The token, if not the one in the app's config directory.
    pub token: Option<String>,
    /// The app's config directory, which has its settings and token.
    pub dir: Option<PathBuf>,
}

impl Target {
    fn resolve(&self) -> (SocketAddr, Option<String>) {
        let port = self
            .port
            .unwrap_or_else(|| self.dir.as_deref().map_or(DEFAULT_PORT, read_port));
        let token = self.token.clone().or_else(|| {
            self.dir
                .as_deref()
                .and_then(|dir| read_token(dir).ok().flatten())
        });
        (SocketAddr::from((Ipv4Addr::LOCALHOST, port)), token)
    }
}

/// Serves a client on `input` and `output` until it leaves, passing on to the app at `target` what
/// needs the app.
pub async fn bridge<I, O>(input: I, output: O, target: Target) -> Result<(), BridgeError>
where
    I: AsyncRead + Send + Unpin + 'static,
    O: AsyncWrite + Send + Unpin + 'static,
{
    install_crypto();
    let running = Bridge::new(target)
        .serve((input, output))
        .await
        .map_err(|e| BridgeError(e.to_string()))?;
    let bridge = running.service().clone();
    let _ = running.waiting().await;
    if let Some(app) = bridge.app.lock().await.take() {
        let _ = app.cancel().await;
    }
    Ok(())
}

type App = RunningService<RoleClient, ClientConfig>;

#[derive(Clone)]
struct Bridge {
    target: Target,
    /// The guide and the guide for assistants, without the typings, which are the app's.
    docs: std::sync::Arc<Docs>,
    app: std::sync::Arc<Mutex<Option<App>>>,
}

/// Why something that needed the app was not done.
enum Problem {
    /// The app is not there, or could not be talked to.
    Unavailable(String),
    /// The app answered with an error.
    App(ErrorData),
}

impl Bridge {
    fn new(target: Target) -> Self {
        Self {
            target,
            docs: std::sync::Arc::new(Docs::new(&[])),
            app: Default::default(),
        }
    }

    async fn connect(&self) -> Result<App, String> {
        let (address, token) = self.target.resolve();
        let Some(token) = token else {
            return Err("AI integration has never been turned on in Iridian. Ask the user to turn it on in Iridian's settings (⌘,), under AI integration.".into());
        };
        let reachable =
            tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect(address)).await;
        if !matches!(reachable, Ok(Ok(_))) {
            return Err(format!(
                "Iridian is not running, or AI integration is off in its settings, as nothing answers at {address}. Ask the user to start Iridian and turn on AI integration in its settings (⌘,), then try again. There is no need to restart anything."
            ));
        }
        let config =
            StreamableHttpClientTransportConfig::with_uri(format!("http://{address}{PATH}"))
                .auth_header(token);
        let transport: StreamableHttpClientTransport<reqwest::Client> =
            StreamableHttpClientTransport::from_config(config);
        ClientConfig::default().serve(transport).await.map_err(|e| {
            let e = e.to_string();
            if e.contains("401") || e.to_lowercase().contains("unauthorized") {
                "Iridian refused the token. It was probably replaced in Iridian's settings with Make a new one. If this MCP server was set up with IRIDIAN_MCP_TOKEN, the user should copy the configuration again from Iridian's settings.".into()
            } else {
                format!("Iridian answers at {address}, but could not be talked to: {e}")
            }
        })
    }

    /// Does `request` with the app, connecting first if need be. A request that could not be sent
    /// because the connection was lost, as when the app restarted, is sent once more on a new one.
    async fn with_app<T, F, R>(&self, request: F) -> Result<T, Problem>
    where
        F: Fn(Peer<RoleClient>) -> R,
        R: Future<Output = Result<T, ServiceError>>,
    {
        let mut retried = false;
        loop {
            let peer = {
                let mut app = self.app.lock().await;
                if app.as_ref().is_some_and(|app| app.is_closed()) {
                    *app = None;
                }
                if app.is_none() {
                    *app = Some(self.connect().await.map_err(|e| {
                        eprintln!("{e}");
                        Problem::Unavailable(e)
                    })?);
                }
                app.as_ref().expect("connected").peer().clone()
            };
            match request(peer).await {
                Ok(answer) => return Ok(answer),
                Err(ServiceError::McpError(e)) => return Err(Problem::App(e)),
                Err(e) => {
                    self.app.lock().await.take();
                    let unsent = matches!(
                        e,
                        ServiceError::TransportSend(_) | ServiceError::TransportClosed
                    );
                    if !unsent || retried {
                        let message = format!(
                            "Lost the connection to Iridian ({e}). It may have quit, or AI integration was turned off. Ask the user to check, then try again."
                        );
                        eprintln!("{message}");
                        return Err(Problem::Unavailable(message));
                    }
                    retried = true;
                }
            }
        }
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_prompts()
            .enable_resources()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("iridian", env!("CARGO_PKG_VERSION")))
            .with_instructions(server::INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(server::tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let answer = self
            .with_app(|app| {
                let request = request.clone();
                async move { app.call_tool(request).await }
            })
            .await;
        match answer {
            Ok(result) => Ok(result.into()),
            Err(Problem::App(e)) => Err(e),
            // The docs are here too, so they can be searched without the app.
            Err(Problem::Unavailable(_)) if request.name == "search_docs" => {
                let arguments = request.arguments.unwrap_or_default();
                let query = arguments
                    .get("query")
                    .and_then(|query| query.as_str())
                    .unwrap_or_default();
                let limit = arguments
                    .get("limit")
                    .and_then(|limit| limit.as_u64())
                    .map_or(5, |limit| limit.min(20) as usize);
                let found = self.docs.search(query, limit);
                Ok(CallToolResult::success(vec![ContentBlock::text(found)]).into())
            }
            Err(Problem::Unavailable(reason)) => {
                Ok(CallToolResult::error(vec![ContentBlock::text(reason)]).into())
            }
        }
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(server::prompts()))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        if request.name != "program-show" {
            return Err(ErrorData::invalid_params(
                format!("There is no prompt {}", request.name),
                None,
            ));
        }
        let task = request
            .arguments
            .and_then(|arguments| arguments.get("task").cloned())
            .and_then(|task| task.as_str().map(str::to_owned));
        Ok(GetPromptResult::new(server::program_show(task)).into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        // The app's list has the typings too.
        let resources = match self
            .with_app(|app| async move { app.list_all_resources().await })
            .await
        {
            Ok(resources) => resources,
            Err(_) => server::resources(&self.docs),
        };
        Ok(ListResourcesResult::with_all_items(resources))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let answer = self
            .with_app(|app| {
                let request = request.clone();
                async move { app.read_resource(request).await }
            })
            .await;
        match answer {
            Ok(result) => Ok(result.into()),
            Err(Problem::App(e)) => Err(e),
            Err(Problem::Unavailable(reason)) => match self.docs.get(&request.uri) {
                Some(document) => {
                    let contents = ResourceContents::text(&document.text, request.uri);
                    Ok(ReadResourceResult::new(vec![contents]).into())
                }
                None => Err(ErrorData::internal_error(reason, None)),
            },
        }
    }
}

/// The bridge only speaks plain HTTP, but when another crate in the build turns on reqwest's
/// `rustls-no-provider` (the app's updater does), reqwest panics while it makes a client unless a
/// crypto provider is installed. This installs the one the updater uses, if there is none.
pub fn install_crypto() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // Deprecated for lacking post-quantum key exchange, which does not matter here: it is never
        // used for a connection, and aws-lc-rs would be a large native dependency for nothing.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}
