//! The MCP server through which AI assistants program shows, and the bridge to it over stdio. See
//! ADR-0027.

mod bridge;
mod config;
mod docs;
mod files;
mod host;
mod server;
mod songs;

use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
};

pub use bridge::{BridgeError, Target, bridge, install_crypto};
pub use config::{
    DEFAULT_PORT, PATH, TOKEN_FILE, config_dir, new_token, read_port, read_token, token,
};
pub use host::{
    Camera, Diagnostics, Host, LoadReport, LogEntry, Project, Render, Span, SpanRequest, Time,
    TransportCommand, Universe,
};
use server::Shared;
use tokio_util::sync::CancellationToken;

/// The server, while it runs. Dropping it stops it, and ends every connection.
pub struct Server {
    runtime: Option<tokio::runtime::Runtime>,
    cancel: CancellationToken,
    address: SocketAddr,
    shared: Arc<Shared>,
}

impl Server {
    /// Listens on `127.0.0.1` at `port`, or at a free port if it is 0, on threads of its own.
    pub fn start(port: u16, token: String, host: Arc<dyn Host>) -> io::Result<Self> {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(8)
            .thread_name("mcp")
            .enable_all()
            .build()?;
        let cancel = CancellationToken::new();
        let shared = Arc::new(Shared::new(host, token));
        runtime.spawn(server::serve(listener, shared.clone(), cancel.clone()));
        runtime.spawn(server::watch_changes(shared.clone(), cancel.clone()));
        Ok(Self {
            runtime: Some(runtime),
            cancel,
            address,
            shared,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Whether a client has a session, or has asked something lately.
    pub fn connected(&self) -> bool {
        self.shared.connected()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.shared.drop_changes();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
