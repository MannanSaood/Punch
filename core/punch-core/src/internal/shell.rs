//! Remote terminal (v0.6)
//!
//! Device B (host) — spawns a PTY, owns all security controls:
//!   - Always prompts before allowing connection
//!   - Sees every command Device A submits in real time
//!   - Ctrl+K kills session instantly
//!   - Blocklist auto-rejects dangerous commands
//!   - Suspicious patterns trigger real-time alerts
//!   - Configures session persistence on disconnect
//!
//! Device A (client) — gets an interactive terminal:
//!   - Connects via Iroh QUIC (same as file transfer / port forward)
//!   - Two QUIC streams: data (stdin/stdout) + control (kill/alerts)
//!   - Line-mediated PTY — policy is enforced before submitted commands execute
//!
//! Transport: Iroh QUIC — hole punch + relay.iroh.network fallback

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use iroh::{Endpoint, EndpointAddr, Watcher};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::shell_config::{
    write_shell_log, CommandDisposition, CommandEntry, ShellConfig, ShellSessionLog, TerminatedBy,
};
use crate::{ConsentDecision, OperationContext, SessionEvent};

pub const SHELL_ALPN: &[u8] = b"punch/shell/1";
const MAX_CONTROL_FRAME_BYTES: usize = 64 * 1024;
const MAX_COMMAND_BYTES: usize = 64 * 1024;
const MAX_LOGGED_COMMANDS: usize = 10_000;

fn has_unsafe_terminal_controls(command: &[u8]) -> bool {
    command
        .iter()
        .any(|byte| byte.is_ascii_control() && !matches!(*byte, b'\r' | b'\n'))
}

struct ShellChild(Box<dyn portable_pty::Child + Send + Sync>);
impl Drop for ShellChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

/// Control messages sent over the control QUIC stream.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlMsg {
    /// Device B → Device A: session approved, shell starting
    Approved { shell: String },
    /// Device B → Device A: session rejected
    Rejected { reason: String },
    /// Device B → Device A: command was blocked
    CommandBlocked { command: String, pattern: String },
    /// Device B → Device A: suspicious command alert (allowed)
    SuspiciousAllowed {
        command: String,
        patterns: Vec<String>,
    },
    /// Device B → Device A: host killed the session
    HostKilled,
    /// Device A → Device B: client closing cleanly
    ClientClosing,
    /// Device B → Device A: terminal resize
    Resize { cols: u16, rows: u16 },
}

// ─── DEVICE B (HOST) ─────────────────────────────────────────────────────────

/// Metadata shared via signalling so Device A can connect.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellHandshake {
    pub endpoint_addr: String,
    pub session_fingerprint: String,
    pub token_type: String,
}

/// Prepare Iroh endpoint for the host side.
pub async fn prepare_host(token_type: &str) -> anyhow::Result<(ShellHandshake, Endpoint)> {
    prepare_host_with_context(token_type, OperationContext::default()).await
}

pub async fn prepare_host_with_context(
    token_type: &str,
    context: OperationContext,
) -> anyhow::Result<(ShellHandshake, Endpoint)> {
    tracing::debug!(" Starting Iroh endpoint... ");

    let endpoint = context
        .cancellable(async {
            Endpoint::builder()
                .alpns(vec![SHELL_ALPN.to_vec()])
                .bind()
                .await
                .context("Failed to create Iroh endpoint")
        })
        .await?;

    context
        .cancellable(async {
            endpoint.online().await;
            Ok(())
        })
        .await?;

    let addr: EndpointAddr = endpoint.watch_addr().get();

    tracing::debug!("done");
    tracing::debug!(" Node ID: {}", addr.id);

    let fingerprint = crate::forward::session_fingerprint(&addr);
    tracing::debug!(" Session fingerprint: {}", fingerprint);

    let addr_str = serde_json::to_string(&addr).context("serialize EndpointAddr")?;

    let handshake = ShellHandshake {
        endpoint_addr: addr_str,
        session_fingerprint: fingerprint,
        token_type: token_type.to_string(),
    };

    Ok((handshake, endpoint))
}

/// Run the host side — accept connection, show monitor, manage PTY.
pub async fn run_host(
    endpoint: Endpoint,
    handshake: &ShellHandshake,
    consent: ConsentDecision,
    persist_on_disconnect: bool,
    context: OperationContext,
) -> anyhow::Result<()> {
    let config = ShellConfig::load().await;

    tracing::debug!("\n Ready. Waiting for client...\n");

    // Accept Iroh connection
    let conn = context
        .cancellable(async {
            tokio::time::timeout(Duration::from_secs(120), async {
                loop {
                    match endpoint.accept().await {
                        Some(incoming) => match incoming.await {
                            Ok(c) => return Ok(c),
                            Err(e) => tracing::warn!("Accept error: {}", e),
                        },
                        None => anyhow::bail!("Endpoint closed"),
                    }
                }
            })
            .await
            .context("Timed out waiting for client")?
        })
        .await?;

    let peer_id = conn.remote_id().to_string();
    let peer_short = peer_id[..12.min(peer_id.len())].to_string();
    context.resolve_consent(consent);

    if !consent.is_accepted() {
        // Reject — send control message and close
        let (mut ctrl_send, _) = context
            .cancellable(async { Ok(conn.open_bi().await?) })
            .await?;
        let msg = serde_json::to_vec(&ControlMsg::Rejected {
            reason: "Host declined the connection.".to_string(),
        })?;
        ctrl_send.write_u32(msg.len() as u32).await?;
        ctrl_send.write_all(&msg).await?;
        write_shell_log(ShellSessionLog {
            session_id: Uuid::new_v4().to_string(),
            started_at: chrono::Utc::now(),
            ended_at: Some(chrono::Utc::now()),
            peer_node_id: peer_id,
            token_type: handshake.token_type.clone(),
            commands: vec![],
            terminated_by: TerminatedBy::ConsentRejected,
        })
        .await?;
        endpoint.close().await;
        tracing::debug!("Connection rejected.");
        return Ok(());
    }

    // ── Session persistence config ────────────────────────────────────────────
    let _persist = persist_on_disconnect;

    // Open control stream and send approval *before* waiting for the client's data stream.
    // Client waits on read_u32/read_exact here, then opens the data stream — ordering avoids deadlock.
    let (mut ctrl_send, _) = context
        .cancellable(async { Ok(conn.open_bi().await?) })
        .await?;

    let broker = match config.sandbox_broker() {
        Ok(broker) => broker.clone(),
        Err(error) => {
            let message = serde_json::to_vec(&ControlMsg::Rejected {
                reason: error.to_string(),
            })?;
            ctrl_send.write_u32(message.len() as u32).await?;
            ctrl_send.write_all(&message).await?;
            endpoint.close().await;
            return Ok(());
        }
    };
    let approve_msg = serde_json::to_vec(&ControlMsg::Approved {
        shell: broker.display_name.clone(),
    })?;
    ctrl_send.write_u32(approve_msg.len() as u32).await?;
    ctrl_send.write_all(&approve_msg).await?;

    // Accept data stream from client (client opens this after receiving approval)
    tracing::debug!("shell host: waiting for client data stream (accept_bi)");
    let (data_send, mut data_recv) = context
        .cancellable(async {
            conn.accept_bi()
                .await
                .context("Client did not open data stream")
        })
        .await?;
    tracing::debug!("shell host: data stream accepted");
    let marker = context
        .cancellable(async { Ok(data_recv.read_u8().await?) })
        .await?;
    anyhow::ensure!(marker == 0, "invalid shell data stream marker");

    // ── Spawn PTY ─────────────────────────────────────────────────────────────
    let pty_system = native_pty_system();
    let pty = pty_system.openpty(PtySize {
        rows: 24,
        cols: 80,
        pixel_width: 0,
        pixel_height: 0,
    })?;

    let mut cmd = CommandBuilder::new(&broker.program);
    cmd.env_clear();
    #[cfg(unix)]
    cmd.env("PATH", "/usr/bin:/bin");
    #[cfg(windows)]
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    for argument in &broker.args {
        cmd.arg(argument);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("PUNCH_SESSION", "1");

    let mut child = ShellChild(pty.slave.spawn_command(cmd)?);
    let mut workers = JoinSet::new();
    let pty_reader = pty.master.try_clone_reader()?;
    let pty_writer = pty.master.take_writer()?;

    let session_id = Uuid::new_v4().to_string();
    let session_start = chrono::Utc::now();

    crate::active_state::register_shell(crate::active_state::ActiveShell {
        id: session_id.clone(),
        peer_node_id: peer_id.clone(),
        token_type: handshake.token_type.clone(),
        fingerprint: handshake.session_fingerprint.clone(),
        started_at: session_start.to_rfc3339(),
        cmd_count: 0,
    })
    .await;

    // ── Command interceptor ───────────────────────────────────────────────────
    // We intercept input from Device A before it hits the PTY.
    // This is how we block/alert on commands.
    let commands_log: Arc<Mutex<Vec<CommandEntry>>> = Arc::new(Mutex::new(vec![]));

    tracing::debug!(peer = %peer_short, "shell session active");

    // PTY → QUIC (blocking read thread — MasterPty has no async I/O)
    let (pty_out_tx, mut pty_out_rx) = mpsc::channel::<Vec<u8>>(64);
    std::thread::spawn(move || {
        let mut r = pty_reader;
        let mut buf = vec![0u8; 4096];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if pty_out_tx.blocking_send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let data_send = Arc::new(Mutex::new(data_send));
    let data_send_pty = Arc::clone(&data_send);
    workers.spawn(async move {
        while let Some(chunk) = pty_out_rx.recv().await {
            let mut send = data_send_pty.lock().await;
            if send.write_all(&chunk).await.is_err() {
                break;
            }
        }
    });

    // QUIC → PTY (dedicated writer thread — `take_writer` is single-owner)
    let (pty_in_tx, mut pty_in_rx) = mpsc::channel::<Vec<u8>>(64);
    std::thread::spawn(move || {
        let mut w = pty_writer;
        while let Some(data) = pty_in_rx.blocking_recv() {
            if data.is_empty() {
                break;
            }
            if w.write_all(&data).is_err() {
                break;
            }
        }
    });

    // Spawn Device A → PTY + command interceptor
    let config_intercept = config.clone();
    let ctrl_send = Arc::new(Mutex::new(ctrl_send));
    let ctrl_send_intercept = Arc::clone(&ctrl_send);
    let pty_in_tx_intercept = pty_in_tx.clone();
    let commands_log_intercept = Arc::clone(&commands_log);
    let context_intercept = context.clone();
    let session_id_intercept = session_id.clone();
    let (peer_ended_tx, peer_ended_rx) = tokio::sync::oneshot::channel();

    workers.spawn(async move {
        let mut buf = vec![0u8; 4096];
        let mut line_buf = Vec::new();
        let mut discarding_overlong_line = false;

        loop {
            let n = match data_recv.read(&mut buf).await {
                Ok(Some(0)) | Ok(None) => break,
                Ok(Some(n)) => n,
                Err(_) => break,
            };

            for byte in &buf[..n] {
                if discarding_overlong_line {
                    if matches!(*byte, b'\r' | b'\n') {
                        discarding_overlong_line = false;
                    }
                    continue;
                }
                line_buf.push(*byte);
                if line_buf.len() > MAX_COMMAND_BYTES {
                    let message = serde_json::to_vec(&ControlMsg::CommandBlocked {
                        command: "<command too long>".into(),
                        pattern: "command length limit".into(),
                    })
                    .unwrap_or_default();
                    let mut ctrl = ctrl_send_intercept.lock().await;
                    let _ = ctrl.write_u32(message.len() as u32).await;
                    let _ = ctrl.write_all(&message).await;
                    line_buf.clear();
                    discarding_overlong_line = !matches!(*byte, b'\r' | b'\n');
                    continue;
                }
                if *byte != b'\r' && *byte != b'\n' {
                    continue;
                }

                let command_bytes = std::mem::take(&mut line_buf);
                let cmd = String::from_utf8_lossy(&command_bytes).trim().to_string();
                let timestamp = chrono::Utc::now();
                let (allowed, disposition, control) =
                    if has_unsafe_terminal_controls(&command_bytes) {
                        (
                            false,
                            CommandDisposition::Blocked,
                            Some(ControlMsg::CommandBlocked {
                                command: "<control sequence>".into(),
                                pattern: "terminal control sequences are not allowed".into(),
                            }),
                        )
                    } else if let Some(pattern) = config_intercept.is_blocked(&cmd) {
                        (
                            false,
                            CommandDisposition::Blocked,
                            Some(ControlMsg::CommandBlocked {
                                command: cmd.clone(),
                                pattern: pattern.to_string(),
                            }),
                        )
                    } else {
                        let suspicious = config_intercept.suspicious_matches(&cmd);
                        if suspicious.is_empty() {
                            (true, CommandDisposition::Allowed, None)
                        } else {
                            let patterns: Vec<String> =
                                suspicious.iter().map(|value| value.to_string()).collect();
                            let decision = context_intercept
                                .request_consent(
                                    "shell_command",
                                    format!(
                                        "Allow suspicious command '{cmd}' (matched: {})?",
                                        patterns.join(", ")
                                    ),
                                )
                                .await
                                .unwrap_or(ConsentDecision::Reject);
                            if decision.is_accepted() {
                                (
                                    true,
                                    CommandDisposition::SuspiciousAllowed,
                                    Some(ControlMsg::SuspiciousAllowed {
                                        command: cmd.clone(),
                                        patterns,
                                    }),
                                )
                            } else {
                                (
                                    false,
                                    CommandDisposition::SuspiciousBlocked,
                                    Some(ControlMsg::CommandBlocked {
                                        command: cmd.clone(),
                                        pattern: patterns.join(", "),
                                    }),
                                )
                            }
                        }
                    };

                if let Some(control) = control {
                    let message = serde_json::to_vec(&control).unwrap_or_default();
                    let mut ctrl = ctrl_send_intercept.lock().await;
                    let _ = ctrl.write_u32(message.len() as u32).await;
                    let _ = ctrl.write_all(&message).await;
                }

                let mut log = commands_log_intercept.lock().await;
                if log.len() < MAX_LOGGED_COMMANDS {
                    log.push(CommandEntry {
                        timestamp,
                        command: cmd.clone(),
                        disposition,
                    });
                }
                drop(log);
                crate::active_state::shell_command_event(
                    &session_id_intercept,
                    &cmd,
                    if allowed { "allowed" } else { "blocked" },
                )
                .await;
                if allowed && pty_in_tx_intercept.send(command_bytes).await.is_err() {
                    break;
                }
            }
        }
        let _ = peer_ended_tx.send(());
    });

    // Wait for kill signal or client close
    let cancellation = context.cancellation_token();
    let session_duration = Duration::from_secs(config.max_session_minutes.saturating_mul(60));
    let terminated_by = tokio::select! {
        _ = cancellation.cancelled() => {
            tracing::debug!("shell session cancelled by host");
            conn.close(0u32.into(), b"host cancelled");
            TerminatedBy::HostKilled
        }
        _ = peer_ended_rx, if !persist_on_disconnect => TerminatedBy::PeerDisconnected,
        _ = tokio::time::sleep(session_duration), if config.max_session_minutes > 0 => TerminatedBy::SessionTimeout,
    };

    // Kill child process
    conn.close(0u32.into(), b"shell ended");
    let _ = child.0.kill();
    workers.shutdown().await;
    let _ = pty_in_tx.try_send(Vec::new());
    drop(pty_in_tx);

    crate::active_state::deregister_shell(&session_id).await;

    // Write session audit log
    let commands = std::mem::take(&mut *commands_log.lock().await);
    write_shell_log(ShellSessionLog {
        session_id,
        started_at: session_start,
        ended_at: Some(chrono::Utc::now()),
        peer_node_id: peer_id,
        token_type: handshake.token_type.clone(),
        commands,
        terminated_by,
    })
    .await?;

    endpoint.close().await;

    tracing::debug!("Session ended. Log saved to ~/.punch/logs/shell_sessions.json");
    Ok(())
}

// ─── DEVICE A (CLIENT) ───────────────────────────────────────────────────────

/// Run the client side — connect to host, get interactive terminal.
pub async fn run_client<R, W>(
    handshake: &ShellHandshake,
    mut reader: R,
    mut writer: W,
    context: OperationContext,
) -> anyhow::Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    tracing::debug!("\n Connecting to host (Iroh QUIC)...");

    let addr: EndpointAddr = serde_json::from_str(&handshake.endpoint_addr)
        .context("Failed to parse endpoint address")?;

    let endpoint = context
        .cancellable(async {
            Endpoint::builder()
                .alpns(vec![SHELL_ALPN.to_vec()])
                .bind()
                .await
                .context("Failed to create Iroh endpoint")
        })
        .await?;

    context
        .cancellable(async {
            endpoint.online().await;
            Ok(())
        })
        .await?;

    let conn = context
        .cancellable(async {
            tokio::time::timeout(Duration::from_secs(120), endpoint.connect(addr, SHELL_ALPN))
                .await
                .context("Connection timed out")?
                .context("Failed to connect to host")
        })
        .await?;

    tracing::debug!(" Connected");
    tracing::debug!("   Fingerprint: {}", handshake.session_fingerprint);
    tracing::debug!("   Waiting for host to approve...\n");

    // Accept control stream from host
    let (_, mut ctrl_recv) = context
        .cancellable(async {
            conn.accept_bi()
                .await
                .context("No control stream from host")
        })
        .await?;

    // Read approval/rejection
    let msg_len = context
        .cancellable(async { Ok(ctrl_recv.read_u32().await?) })
        .await? as usize;
    anyhow::ensure!(
        msg_len <= MAX_CONTROL_FRAME_BYTES,
        "control frame is too large"
    );
    let mut msg_buf = vec![0u8; msg_len];
    context
        .cancellable(async {
            ctrl_recv.read_exact(&mut msg_buf).await?;
            Ok(())
        })
        .await?;
    let ctrl_msg: ControlMsg = serde_json::from_slice(&msg_buf)?;

    match ctrl_msg {
        ControlMsg::Rejected { reason } => {
            tracing::debug!(" Connection rejected: {}", reason);
            return Ok(());
        }
        ControlMsg::Approved { shell } => {
            tracing::debug!(" Shell approved ({})", shell);
            tracing::debug!("   Type normally. Host sees all commands.");
        }
        _ => anyhow::bail!("Unexpected control message"),
    }

    // Open data stream to host. Iroh/QUIC: the opener must write on SendStream before the
    // peer's accept_bi can complete (see iroh::endpoint::Connection::accept_bi). Without this,
    // the host blocks forever on accept_bi and the client never gets a working session.
    let (mut data_send, mut data_recv) = context
        .cancellable(async { Ok(conn.open_bi().await?) })
        .await?;
    data_send
        .write_u8(0)
        .await
        .context("data stream initial write (required for peer accept_bi)")?;
    tracing::debug!("shell client: data stream opened and ping written");

    let mut input = vec![0u8; 4096];
    let mut output = vec![0u8; 4096];
    let cancellation = context.cancellation_token();
    loop {
        tokio::select! {
            read = reader.read(&mut input) => {
                let n = read?;
                if n == 0 { break; }
                data_send.write_all(&input[..n]).await?;
            }
            read = data_recv.read(&mut output) => {
                match read? {
                    Some(0) | None => break,
                    Some(n) => {
                        writer.write_all(&output[..n]).await?;
                        writer.flush().await?;
                    }
                }
            }
            control = ctrl_recv.read_u32() => {
                let len = match control {
                    Ok(len) => len as usize,
                    Err(_) => break,
                };
                anyhow::ensure!(len <= MAX_CONTROL_FRAME_BYTES, "control frame is too large");
                let mut message = vec![0u8; len];
                ctrl_recv.read_exact(&mut message).await?;
                match serde_json::from_slice::<ControlMsg>(&message)? {
                    ControlMsg::HostKilled => break,
                    ControlMsg::CommandBlocked { command, pattern } => {
                        context.emit(SessionEvent::Warning {
                            message: format!("Blocked: '{command}' (matched: {pattern})"),
                        });
                    }
                    ControlMsg::SuspiciousAllowed { command, patterns } => {
                        context.emit(SessionEvent::Warning {
                            message: format!(
                                "Suspicious command allowed: '{command}' (matched: {})",
                                patterns.join(", ")
                            ),
                        });
                    }
                    _ => {}
                }
            }
            _ = cancellation.cancelled() => break,
        }
    }
    tracing::debug!("\nDisconnected.");

    endpoint.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone)]
    struct TestChild(Arc<std::sync::atomic::AtomicBool>);
    impl portable_pty::ChildKiller for TestChild {
        fn kill(&mut self) -> std::io::Result<()> {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
        fn clone_killer(&self) -> Box<dyn portable_pty::ChildKiller + Send + Sync> {
            Box::new(self.clone())
        }
    }
    impl portable_pty::Child for TestChild {
        fn try_wait(&mut self) -> std::io::Result<Option<portable_pty::ExitStatus>> {
            Ok(None)
        }
        fn wait(&mut self) -> std::io::Result<portable_pty::ExitStatus> {
            Err(std::io::Error::other("unused test wait"))
        }
        fn process_id(&self) -> Option<u32> {
            None
        }
        #[cfg(windows)]
        fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
            None
        }
    }

    #[test]
    fn dropping_the_host_future_owner_kills_its_child() {
        let killed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let child = ShellChild(Box::new(TestChild(killed.clone())));
        drop(child);
        assert!(killed.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn line_mediation_rejects_terminal_editing_controls() {
        assert!(!has_unsafe_terminal_controls(b"echo safe\r\n"));
        assert!(has_unsafe_terminal_controls(b"safe\x08dangerous\n"));
        assert!(has_unsafe_terminal_controls(b"echo\tcompleted\n"));
        assert!(has_unsafe_terminal_controls(b"\x1b[Decho\n"));
    }
}
