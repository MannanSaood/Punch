//! HTTP and in-memory session foundation for the Punch sidecar.

pub mod error;
pub mod events;
pub mod operations;
pub mod routes;
pub mod session;

use std::{
    error::Error,
    fmt,
    future::Future,
    io,
    net::{Ipv4Addr, SocketAddr},
};

pub use events::{Event, EventHub, EventKind};
pub use routes::{app, AppState, CreateSessionRequest, HealthResponse};
pub use session::{
    LifecycleState, OperationType, Progress, SessionSnapshot, SessionStore, TokenKind,
    MAX_ACTIVE_SESSIONS,
};

pub const DEFAULT_PORT: u16 = 7778;
pub const DEFAULT_SERVER: &str = "wss://129.159.21.6.nip.io";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarConfig {
    pub port: u16,
    pub server: String,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            server: DEFAULT_SERVER.to_string(),
        }
    }
}

#[derive(Debug)]
pub struct SidecarStartError {
    address: SocketAddr,
    source: io::Error,
}

impl fmt::Display for SidecarStartError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.source.kind() == io::ErrorKind::AddrInUse {
            write!(
                formatter,
                "sidecar port {} is already in use; choose another port with --port <PORT>",
                self.address.port()
            )
        } else {
            write!(
                formatter,
                "failed to bind the sidecar to {}: {}",
                self.address, self.source
            )
        }
    }
}

impl Error for SidecarStartError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

/// A configured sidecar whose local listener is ready to accept requests.
pub struct BoundSidecar {
    listener: tokio::net::TcpListener,
    state: AppState,
    local_address: SocketAddr,
}

impl BoundSidecar {
    /// Bind a sidecar to localhost and configure its signalling server.
    pub async fn bind(config: SidecarConfig) -> Result<Self, SidecarStartError> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port));
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .map_err(|source| SidecarStartError { address, source })?;
        let local_address = listener
            .local_addr()
            .map_err(|source| SidecarStartError { address, source })?;
        punch_core::set_server(&config.server);
        Ok(Self {
            listener,
            state: AppState::new(config.server),
            local_address,
        })
    }

    pub fn local_address(&self) -> SocketAddr {
        self.local_address
    }

    /// Capability token for native HTTP clients. Browser clients authenticate by Origin.
    pub fn api_token(&self) -> &str {
        self.state.api_token()
    }

    /// Serve requests until shutdown resolves, then clean up active sessions.
    pub async fn serve(
        self,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> io::Result<()> {
        serve(self.listener, self.state, shutdown).await
    }
}

/// Serve the sidecar on an already-bound listener until shutdown resolves.
pub async fn serve(
    listener: tokio::net::TcpListener,
    state: AppState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    let cleanup_state = state.clone();
    let (stop_accepting, stopped) = tokio::sync::oneshot::channel();
    let cleanup = tokio::spawn(async move {
        shutdown.await;
        // Completing this signal makes axum stop accepting before cleanup begins.
        let _ = stop_accepting.send(());
        cleanup_state.shutdown().await;
    });
    let result = axum::serve(listener, app(state))
        .with_graceful_shutdown(async {
            let _ = stopped.await;
        })
        .await;
    let _ = cleanup.await;
    result
}
