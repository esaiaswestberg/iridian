//! `iridian mcp`: MCP on stdio, passed on to the app's server and back, for clients that start the
//! servers they use, such as Claude Desktop.

use std::{fmt, net::SocketAddr, time::Duration};

use rmcp::{
    RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::{Implementation, ServerCapabilities, ServerConfig},
    transport::{
        IntoTransport, StreamableHttpClientTransport, Transport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::PATH;

#[derive(Debug)]
pub enum BridgeError {
    /// Talking to the client.
    Io(std::io::Error),
    /// Talking to the app.
    App(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::App(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for BridgeError {}

/// Passes messages between a client on `input` and `output` and the server at `address`, until either
/// ends. If the app is not there, says so to the client, and offers no tools.
pub async fn bridge<I, O>(
    input: I,
    output: O,
    address: SocketAddr,
    token: Option<String>,
) -> Result<(), BridgeError>
where
    I: AsyncRead + Send + Unpin + 'static,
    O: AsyncWrite + Send + Unpin + 'static,
{
    let unavailable = match &token {
        None => Some("AI integration has never been turned on in Iridian. Turn it on in Iridian's settings, then restart this MCP server.".to_owned()),
        Some(_) => match tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::TcpStream::connect(address),
        )
        .await
        {
            Ok(Ok(_)) => None,
            _ => Some(format!("Iridian is not running, or AI integration is off in its settings, as nothing answers at {address}. Start Iridian, turn on AI integration, then restart this MCP server.")),
        },
    };
    if let Some(reason) = unavailable {
        eprintln!("{reason}");
        let running = Unavailable { reason }
            .serve((input, output))
            .await
            .map_err(|e| BridgeError::App(e.to_string()))?;
        let _ = running.waiting().await;
        return Ok(());
    }
    install_crypto();
    let config = StreamableHttpClientTransportConfig::with_uri(format!("http://{address}{PATH}"))
        .auth_header(token.unwrap_or_default());
    let mut app: StreamableHttpClientTransport<reqwest::Client> =
        StreamableHttpClientTransport::from_config(config);
    let mut client =
        IntoTransport::<RoleServer, std::io::Error, _>::into_transport((input, output));
    let result = pump(&mut client, &mut app).await;
    let _ = Transport::<RoleClient>::close(&mut app).await;
    let _ = Transport::<RoleServer>::close(&mut client).await;
    result
}

async fn pump(
    client: &mut impl Transport<RoleServer, Error = std::io::Error>,
    app: &mut impl Transport<RoleClient>,
) -> Result<(), BridgeError> {
    loop {
        tokio::select! {
            message = client.receive() => match message {
                Some(message) => app.send(message).await.map_err(|e| BridgeError::App(format!("Could not reach Iridian: {e}. If the token is wrong, copy the configuration again from Iridian's settings")))?,
                None => return Ok(()),
            },
            message = app.receive() => match message {
                Some(message) => client.send(message).await.map_err(BridgeError::Io)?,
                None => return Err(BridgeError::App("Iridian closed the connection. It may have quit, or AI integration was turned off".into())),
            },
        }
    }
}

/// What the client sees when the app is not there: no tools, and why.
#[derive(Clone)]
struct Unavailable {
    reason: String,
}

impl ServerHandler for Unavailable {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().build())
            .with_server_info(Implementation::new("iridian", env!("CARGO_PKG_VERSION")))
            .with_instructions(&self.reason)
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
