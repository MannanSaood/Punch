//! punch-core — public API for Punch
//!
//! The library never owns terminal I/O. Callers provide streams, consent, and
//! cancellation, and subscribe to structured [`SessionEvent`] values.
//!
//! Function-based, minimal surface:
//!
//! ```rust,no_run
//! use punch_core as punch;
//!
//! # async fn example() -> anyhow::Result<()> {
//! punch::set_server("wss://your-server.com");
//!
//! let _code = punch::generate().await?;
//! punch::connect("4829", false).await?;
//! let _transfer_code = punch::send_file("video.mp4").await?;
//! let _saved_path = punch::receive_file(
//!     "4829",
//!     "./downloads",
//!     punch::ConsentDecision::Accept,
//! ).await?;
//! let _forward_code = punch::forward(8096, false).await?;
//! let _local_port = punch::forward_connect("4829", None).await?;
//! let (_pipe_code, _) = punch::pipe_send(tokio::io::empty()).await?;
//! punch::pipe_recv("4829", tokio::io::sink()).await?;
//! # Ok(())
//! # }
//! ```

mod api;
mod internal;

pub use api::{
    CancellationToken, ConnectionKind, ConnectionResult, ConsentDecision, ConsentOutcome,
    ConsentRequest, ConsentResponder, ForwardResult, OperationContext, OperationHandle,
    PunchClient, SessionEvent, TransferProgress, TransferResult,
};

// Intentional compatibility exports used by punch-cli. This replaces the former
// blanket `pub use internal::*` while the high-level client API is adopted.
pub(crate) use internal::{active_state, crypto, logger, stun};
pub use internal::{
    code, dashboard_server, forward, pairing, pipe, punch, rendezvous, safety, shell, shell_config,
    signaling, telemetry, token, token_store, transfer,
};

#[doc(hidden)]
pub use crossterm as cli_terminal;

// ── Public types consumers need ──────────────────────────────────────────────
pub use forward::{ForwardHandshake, ForwardProtocol};
pub use pipe::PipeHandshake;
pub use shell::ShellHandshake;
pub use token::TokenType;
pub use transfer::TransferMeta;

// ── Global server config ──────────────────────────────────────────────────────
use std::sync::OnceLock;
use std::sync::RwLock;

static SERVER: OnceLock<RwLock<String>> = OnceLock::new();

fn server_url() -> String {
    SERVER
        .get_or_init(|| RwLock::new("wss://129.159.21.6.nip.io".to_string()))
        .read()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "wss://129.159.21.6.nip.io".to_string())
}

/// Override the default signalling server.
/// Call once before any other function.
pub fn set_server(url: &str) {
    let lock = SERVER.get_or_init(|| RwLock::new(url.to_string()));
    if let Ok(mut w) = lock.write() {
        *w = url.to_string();
    }
}

// ── Connection ────────────────────────────────────────────────────────────────

/// Generate a T-No (single-use) code and wait for a peer.
/// Returns the generated code.
pub async fn generate() -> anyhow::Result<String> {
    let t = token::Token::generate(None, false);
    token_store::store_token(&t).await?;
    tracing::debug!(token_type = "T-No", "Generated token");
    Ok(t.code)
}

/// Generate a Q-No (N-use) code and wait for a peer.
pub async fn generate_uses(n: u32) -> anyhow::Result<String> {
    let t = token::Token::generate(Some(n), false);
    token_store::store_token(&t).await?;
    tracing::debug!(uses = n, token_type = "Q-No", "Generated token");
    Ok(t.code)
}

/// Generate a P-No (permanent) code.
/// Caller must call verify_token() before first use.
pub async fn generate_permanent() -> anyhow::Result<String> {
    let t = token::Token::generate(None, true);
    token_store::store_token(&t).await?;
    tracing::debug!(token_type = "P-No", "Generated permanent token");
    Ok(t.code)
}

/// Connect to a peer using their code.
pub async fn connect(code: &str, log: bool) -> anyhow::Result<()> {
    tracing::debug!("Connecting to peer");
    let mut client = signaling::SignalingClient::connect(&server_url(), code).await?;
    let engine = punch::PunchEngine::new();
    let mut reader = tokio::io::BufReader::new(tokio::io::empty());
    let mut writer = tokio::io::sink();
    engine
        .run_as_peer(
            &mut client,
            code,
            log,
            &mut reader,
            &mut writer,
            OperationContext::default(),
        )
        .await?;
    Ok(())
}

// ── Token management ──────────────────────────────────────────────────────────

/// Verify a P-No token, enabling it for use.
pub async fn verify_token(code: &str) -> anyhow::Result<()> {
    token_store::verify_pno_token(code).await?;
    tracing::debug!("Token verified");
    Ok(())
}

/// Revoke a token immediately.
pub async fn revoke_token(code: &str) -> anyhow::Result<()> {
    token_store::revoke_token(code).await?;
    tracing::debug!("Token revoked");
    Ok(())
}

/// List all active stored tokens.
pub async fn list_tokens() -> Vec<token_store::StoredToken> {
    token_store::list_tokens().await
}

// ── File transfer ─────────────────────────────────────────────────────────────

/// Send a file to a peer identified by code.
pub async fn send_file(file_path: &str) -> anyhow::Result<String> {
    let (code, _) = PunchClient::new(server_url()).send_file(file_path).await?;
    Ok(code)
}

/// Receive a file from a sender using their code.
/// Saves to dest_dir. Returns path of saved file.
pub async fn receive_file(
    code: &str,
    dest_dir: &str,
    decision: ConsentDecision,
) -> anyhow::Result<ConsentOutcome<TransferResult>> {
    PunchClient::new(server_url())
        .receive_file(code, dest_dir, decision)
        .await
}

impl PunchClient {
    pub async fn forward_expose(
        &self,
        port: u16,
        protocol: ForwardProtocol,
        uses: Option<u32>,
        permanent: bool,
    ) -> anyhow::Result<(String, ForwardResult)> {
        use std::sync::{atomic::AtomicU32, Arc};

        let token = token::Token::generate(uses, permanent);
        token_store::store_token(&token).await?;
        self.context().emit(SessionEvent::TokenGenerated {
            code: token.code.clone(),
            token_type: token.display_label().to_string(),
        });
        let (handshake, endpoint) = forward::prepare_exposer_with_context(
            port,
            protocol.clone(),
            token.display_label(),
            self.context(),
        )
        .await?;
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(
                self.server(),
                &token.code,
            ))
            .await?;
        let cancellation = self.cancellation_token();
        tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = signaling.wait_for_peer() => result?,
        }
        token_store::check_and_consume(&token.code).await?;
        signaling.send_forward_handshake(&handshake).await?;
        forward::run_exposer(
            endpoint,
            &handshake,
            Arc::new(AtomicU32::new(0)),
            self.context(),
        )
        .await?;
        Ok((
            token.code,
            ForwardResult {
                local_port: port,
                remote_port: port,
                protocol,
            },
        ))
    }

    pub async fn forward_connect(
        &self,
        code: &str,
        local_port: Option<u16>,
        decision: ConsentDecision,
    ) -> anyhow::Result<ConsentOutcome<ForwardResult>> {
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(self.server(), code))
            .await?;
        let cancellation = self.cancellation_token();
        let handshake = tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = signaling.wait_for_forward_handshake() => result?,
        };
        self.context().resolve_consent(decision);
        let local = match local_port {
            Some(port) => port,
            None => {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
                listener.local_addr()?.port()
            }
        };
        if !decision.is_accepted() {
            forward::write_forward_log(forward::ForwardAuditEntry {
                timestamp: chrono::Utc::now(),
                role: "connector".to_string(),
                port: handshake.allowed_port,
                protocol: handshake.protocol.to_string(),
                token_type: handshake.token_type.clone(),
                fingerprint: handshake.session_fingerprint.clone(),
                streams_opened: 0,
                bytes_forwarded: 0,
                ended_at: chrono::Utc::now(),
            })
            .await?;
            return Ok(ConsentOutcome::Rejected);
        }
        forward::run_connector(&handshake, local, self.context()).await?;
        Ok(ConsentOutcome::Accepted(ForwardResult {
            local_port: local,
            remote_port: handshake.allowed_port,
            protocol: handshake.protocol,
        }))
    }

    pub async fn send_file(
        &self,
        file_path: impl AsRef<std::path::Path>,
    ) -> anyhow::Result<(String, TransferResult)> {
        self.send_file_with_options(file_path, None, false).await
    }

    /// Send a file with an explicitly selected T-No, Q-No, or P-No token.
    pub async fn send_file_with_options(
        &self,
        file_path: impl AsRef<std::path::Path>,
        uses: Option<u32>,
        permanent: bool,
    ) -> anyhow::Result<(String, TransferResult)> {
        let path = file_path.as_ref();
        anyhow::ensure!(path.exists(), "File not found: {}", path.display());
        let (meta, endpoint) = transfer::prepare_send_with_context(path, self.context()).await?;
        let token = token::Token::generate(uses, permanent);
        token_store::store_token(&token).await?;
        self.context().emit(SessionEvent::TokenGenerated {
            code: token.code.clone(),
            token_type: token.display_label().to_string(),
        });
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(
                self.server(),
                &token.code,
            ))
            .await?;
        let cancellation = self.cancellation_token();
        tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = signaling.wait_for_peer() => result?,
        }
        token_store::check_and_consume(&token.code).await?;
        signaling.send_transfer_meta(&meta).await?;
        transfer::run_sender_with_context(path, endpoint, &meta, self.context()).await?;
        Ok((
            token.code,
            TransferResult {
                path: path.to_path_buf(),
                bytes_transferred: meta.total_size,
                resumed: false,
                checksum_verified: true,
            },
        ))
    }

    pub async fn connect<R, W>(
        &self,
        code: &str,
        log: bool,
        mut reader: R,
        mut writer: W,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: tokio::io::AsyncBufRead + Unpin,
        W: tokio::io::AsyncWrite + Unpin,
    {
        self.context().cancellation_token().check()?;
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(self.server(), code))
            .await?;
        punch::PunchEngine::new()
            .run_as_peer(
                &mut signaling,
                code,
                log,
                &mut reader,
                &mut writer,
                self.context(),
            )
            .await
    }

    pub async fn receive_file(
        &self,
        code: &str,
        dest_dir: &str,
        decision: ConsentDecision,
    ) -> anyhow::Result<ConsentOutcome<TransferResult>> {
        let dest = std::path::PathBuf::from(dest_dir);
        if !dest.exists() {
            tokio::fs::create_dir_all(&dest).await?;
        }
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(self.server(), code))
            .await?;
        let cancellation = self.cancellation_token();
        let meta = tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = signaling.wait_for_transfer_meta() => result?,
        };
        let consent = safety::TransferConsent::build(
            &meta.filename,
            meta.total_size,
            &meta.file_checksum,
            &meta.node_addr,
        );
        self.context().resolve_consent(decision);
        safety::log_acceptance(
            &consent,
            meta.total_size,
            decision.is_accepted(),
            dest.to_str().unwrap_or("."),
        )
        .await?;
        if !decision.is_accepted() {
            return Ok(ConsentOutcome::Rejected);
        }
        let partial = dest.join(format!("{}.punch_partial", meta.filename));
        let resumed = partial.exists();
        let path = transfer::run_receiver_with_context(&meta, &dest, self.context()).await?;
        Ok(ConsentOutcome::Accepted(TransferResult {
            path,
            bytes_transferred: meta.total_size,
            resumed,
            checksum_verified: true,
        }))
    }

    pub async fn pipe_send<R>(&self, reader: R) -> anyhow::Result<(String, u64)>
    where
        R: tokio::io::AsyncRead + Unpin,
    {
        self.pipe_send_with_options(reader, None, false).await
    }

    /// Stream input using an explicitly selected T-No, Q-No, or P-No token.
    pub async fn pipe_send_with_options<R>(
        &self,
        reader: R,
        uses: Option<u32>,
        permanent: bool,
    ) -> anyhow::Result<(String, u64)>
    where
        R: tokio::io::AsyncRead + Unpin,
    {
        let token = token::Token::generate(uses, permanent);
        token_store::store_token(&token).await?;
        self.context().emit(SessionEvent::TokenGenerated {
            code: token.code.clone(),
            token_type: token.display_label().to_string(),
        });
        let (handshake, endpoint) = pipe::prepare_pipe_with_context(self.context()).await?;
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(
                self.server(),
                &token.code,
            ))
            .await?;
        let cancellation = self.cancellation_token();
        tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = signaling.wait_for_peer() => result?,
        }
        token_store::check_and_consume(&token.code).await?;
        signaling.send_pipe_handshake(&handshake).await?;
        let copied = pipe::run_pipe_sender(endpoint, reader, self.context()).await?;
        Ok((token.code, copied))
    }

    pub async fn pipe_receive<W>(&self, code: &str, writer: W) -> anyhow::Result<u64>
    where
        W: tokio::io::AsyncWrite + Unpin,
    {
        let mut signaling = self
            .context()
            .cancellable(signaling::SignalingClient::connect(self.server(), code))
            .await?;
        let cancellation = self.cancellation_token();
        let handshake = tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = signaling.wait_for_pipe_handshake() => result?,
        };
        pipe::run_pipe_receiver(&handshake, writer, self.context()).await
    }
}

// ── Port forwarding ───────────────────────────────────────────────────────────

/// Expose a local TCP port to a peer.
/// Returns the generated code to share with the connector.
pub async fn forward(port: u16, udp: bool) -> anyhow::Result<String> {
    use std::sync::atomic::AtomicU32;
    use std::sync::Arc;

    let protocol = if udp {
        forward::ForwardProtocol::Both
    } else {
        forward::ForwardProtocol::Tcp
    };

    let t = token::Token::generate(None, false);
    token_store::store_token(&t).await?;

    let (handshake, endpoint) = forward::prepare_exposer(port, protocol, t.display_label()).await?;

    tracing::debug!(port, "Exposing port");

    let mut client = signaling::SignalingClient::connect(&server_url(), &t.code).await?;
    client.wait_for_peer().await?;
    token_store::check_and_consume(&t.code).await?;
    client.send_forward_handshake(&handshake).await?;

    let streams = Arc::new(AtomicU32::new(0));
    forward::run_exposer(endpoint, &handshake, streams, OperationContext::default()).await?;

    Ok(t.code)
}

/// Connect to a peer's forwarded port.
/// Returns the local port assigned.
pub async fn forward_connect(code: &str, local_port: Option<u16>) -> anyhow::Result<u16> {
    let mut client = signaling::SignalingClient::connect(&server_url(), code).await?;
    let handshake = client.wait_for_forward_handshake().await?;

    let local = match local_port {
        Some(p) => p,
        None => {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            l.local_addr()?.port()
        }
    };

    tracing::debug!(
        remote_port = handshake.allowed_port,
        local_port = local,
        "Connecting to forwarded port"
    );

    forward::run_connector(&handshake, local, OperationContext::default()).await?;
    Ok(local)
}

// ── Pipe ──────────────────────────────────────────────────────────────────────

/// Stream a caller-provided async reader to a peer.
pub async fn pipe_send<R>(reader: R) -> anyhow::Result<(String, u64)>
where
    R: tokio::io::AsyncRead + Unpin,
{
    PunchClient::new(server_url()).pipe_send(reader).await
}

/// Receive piped data from a peer into a caller-provided async writer.
pub async fn pipe_recv<W>(code: &str, writer: W) -> anyhow::Result<u64>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    PunchClient::new(server_url())
        .pipe_receive(code, writer)
        .await
}
