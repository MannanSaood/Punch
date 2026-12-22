use crate::logger::{ConnectionType, SessionLog};
use crate::signaling::SignalingClient;
use crate::stun::StunClient;
use crate::token::Token;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::{ConnectionKind, ConnectionResult as SessionResult, OperationContext, SessionEvent};

const HOLE_PUNCH_TIMEOUT: Duration = Duration::from_secs(5);
const HOLE_PUNCH_ATTEMPTS: u32 = 10;

pub enum ConnectionResult {
    Direct(UdpSocket, SocketAddr),
    Relay,
}

pub struct PunchEngine;

impl Default for PunchEngine {
    fn default() -> Self {
        Self::new()
    }
}
impl PunchEngine {
    pub fn new() -> Self {
        PunchEngine
    }

    pub async fn run_as_host<R, W>(
        &self,
        client: &mut SignalingClient,
        token: &Token,
        log_enabled: bool,
        reader: &mut R,
        writer: &mut W,
        context: OperationContext,
    ) -> anyhow::Result<SessionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let session_start = chrono::Utc::now();

        let stun = StunClient::new();
        let discovered = context
            .cancellable(async { Ok(stun.discover().await) })
            .await?;
        match discovered {
            Some(my_endpoint) => {
                tracing::debug!("Public endpoint discovered: {}", my_endpoint);
                context
                    .cancellable(client.send_endpoint(&my_endpoint))
                    .await?;
                tracing::debug!("Exchanging endpoints with peer...");
                let peer_endpoint = context.cancellable(client.wait_for_peer_endpoint()).await?;
                tracing::debug!("Peer endpoint: {}", peer_endpoint);
                tracing::debug!("\nPunching...");

                match context
                    .cancellable(self.attempt_hole_punch(my_endpoint, peer_endpoint))
                    .await?
                {
                    ConnectionResult::Direct(socket, peer_addr) => {
                        tracing::debug!("Punched! Direct connection established.\n");
                        context.emit(SessionEvent::ConnectionEstablished {
                            connection: ConnectionKind::Direct,
                        });
                        client.notify_handshake_complete().await?;
                        let session_id = crate::telemetry::emit_session_start(
                            &token.code,
                            ConnectionType::Direct,
                            "host",
                        );
                        let result = self
                            .run_session(
                                socket,
                                peer_addr,
                                log_enabled,
                                session_start,
                                &token.code,
                                ConnectionType::Direct,
                                &session_id,
                                reader,
                                writer,
                                context,
                            )
                            .await?;
                        return Ok(result);
                    }
                    _ => {
                        tracing::debug!("Couldn't punch. Relaying encrypted traffic.\n");
                    }
                }
            }
            None => {
                tracing::debug!("Couldn't punch. Relaying encrypted traffic.\n");
                context.cancellable(client.signal_relay_fallback()).await?;
            }
        }

        tracing::debug!("Connected via encrypted relay.\n");
        context.emit(SessionEvent::ConnectionEstablished {
            connection: ConnectionKind::Relay,
        });
        let session_id =
            crate::telemetry::emit_session_start(&token.code, ConnectionType::Relay, "host");
        client
            .run_relay_session(
                log_enabled,
                session_start,
                &token.code,
                &session_id,
                reader,
                writer,
                context,
            )
            .await
    }

    pub async fn run_as_peer<R, W>(
        &self,
        client: &mut SignalingClient,
        code: &str,
        log_enabled: bool,
        reader: &mut R,
        writer: &mut W,
        context: OperationContext,
    ) -> anyhow::Result<SessionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        context.cancellable(client.wait_for_peer()).await?;
        let session_start = chrono::Utc::now();

        let stun = StunClient::new();
        let discovered = context
            .cancellable(async { Ok(stun.discover().await) })
            .await?;
        match discovered {
            Some(my_endpoint) => {
                context
                    .cancellable(client.send_endpoint(&my_endpoint))
                    .await?;
                let peer_endpoint = context.cancellable(client.wait_for_peer_endpoint()).await?;
                tracing::debug!("\nPunching...");

                match context
                    .cancellable(self.attempt_hole_punch(my_endpoint, peer_endpoint))
                    .await?
                {
                    ConnectionResult::Direct(socket, peer_addr) => {
                        tracing::debug!("Punched! Direct connection established.\n");
                        context.emit(SessionEvent::ConnectionEstablished {
                            connection: ConnectionKind::Direct,
                        });
                        client.notify_handshake_complete().await?;
                        let session_id = crate::telemetry::emit_session_start(
                            code,
                            ConnectionType::Direct,
                            "peer",
                        );
                        let result = self
                            .run_session(
                                socket,
                                peer_addr,
                                log_enabled,
                                session_start,
                                code,
                                ConnectionType::Direct,
                                &session_id,
                                reader,
                                writer,
                                context,
                            )
                            .await?;
                        return Ok(result);
                    }
                    _ => {
                        tracing::debug!("Couldn't punch. Relaying encrypted traffic.\n");
                    }
                }
            }
            None => {
                tracing::debug!("Couldn't punch. Relaying encrypted traffic.\n");
                context.cancellable(client.signal_relay_fallback()).await?;
            }
        }

        tracing::debug!("Connected via encrypted relay.\n");
        context.emit(SessionEvent::ConnectionEstablished {
            connection: ConnectionKind::Relay,
        });
        let session_id = crate::telemetry::emit_session_start(code, ConnectionType::Relay, "peer");
        client
            .run_relay_session(
                log_enabled,
                session_start,
                code,
                &session_id,
                reader,
                writer,
                context,
            )
            .await
    }

    async fn attempt_hole_punch(
        &self,
        _my_addr: std::net::SocketAddr,
        peer_addr: std::net::SocketAddr,
    ) -> anyhow::Result<ConnectionResult> {
        let socket = UdpSocket::bind("0.0.0.0:0").await?;

        let punch_result = timeout(HOLE_PUNCH_TIMEOUT, async {
            for i in 0..HOLE_PUNCH_ATTEMPTS {
                socket.send_to(b"PUNCH", peer_addr).await?;
                tokio::time::sleep(Duration::from_millis(200)).await;

                let mut buf = [0u8; 16];
                match timeout(Duration::from_millis(100), socket.recv_from(&mut buf)).await {
                    Ok(Ok((_, addr))) if addr == peer_addr && &buf[..5] == b"PUNCH" => {
                        return Ok(true);
                    }
                    _ => {}
                }
                tracing::debug!("Punch attempt {}/{}", i + 1, HOLE_PUNCH_ATTEMPTS);
            }
            Ok::<bool, anyhow::Error>(false)
        })
        .await;

        match punch_result {
            Ok(Ok(true)) => Ok(ConnectionResult::Direct(socket, peer_addr)),
            _ => Ok(ConnectionResult::Relay),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_session<R, W>(
        &self,
        socket: UdpSocket,
        peer_addr: SocketAddr,
        log_enabled: bool,
        session_start: chrono::DateTime<chrono::Utc>,
        code: &str,
        connection_type: ConnectionType,
        session_id: &str,
        reader: &mut R,
        writer: &mut W,
        context: OperationContext,
    ) -> anyhow::Result<SessionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut bytes_received: u64 = 0;
        let mut bytes_sent: u64 = 0;
        let mut buf = vec![0u8; 65536];

        let socket = Arc::new(socket);
        let send_sock = Arc::clone(&socket);
        let mut line = String::new();
        let cancellation = context.cancellation_token();

        loop {
            tokio::select! {
                result = socket.as_ref().recv_from(&mut buf) => {
                    match result {
                        Ok((n, from)) if from == peer_addr => {
                            bytes_received += n as u64;
                            if let Ok(text) = std::str::from_utf8(&buf[..n]) {
                                if !text.trim().is_empty() {
                                    writer.write_all(format!("< {}\n", text.trim_end()).as_bytes()).await?;
                                    writer.flush().await?;
                                    context.emit(SessionEvent::PeerMessage { direction: "received".into(), text: text.trim_end().into() });
                                }
                            } else {
                                tracing::debug!("Received {} bytes (binary)", n);
                            }
                        }
                        Ok(_) => {}
                        Err(e) => {
                            tracing::error!("Receive error: {}", e);
                            break;
                        }
                    }
                }
                read = reader.read_line(&mut line) => {
                    if read? > 0 {
                        let trimmed = line.trim_end().to_string();
                        if trimmed.is_empty() {
                            line.clear();
                            continue;
                        }
                        let payload = format!("{trimmed}\n");
                        if send_sock.send_to(payload.as_bytes(), peer_addr).await.is_ok() {
                            bytes_sent += payload.len() as u64;
                            context.emit(SessionEvent::PeerMessage { direction: "sent".into(), text: trimmed });
                        }
                        line.clear();
                    } else {
                        break;
                    }
                }
                _ = cancellation.cancelled() => {
                    break;
                }
            }
        }

        crate::telemetry::emit_session_end(
            session_id,
            code,
            connection_type,
            bytes_sent,
            bytes_received,
        );

        if log_enabled {
            let log = SessionLog {
                session_id: session_id.to_string(),
                token_code: code.to_string(),
                connection_type,
                started_at: session_start,
                ended_at: chrono::Utc::now(),
                bytes_sent,
                bytes_received,
            };
            crate::logger::write_log(log).await?;
            tracing::debug!("Session logged to ~/.punch/logs/sessions.json");
        }

        Ok(SessionResult {
            connection: ConnectionKind::Direct,
            bytes_sent,
            bytes_received,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ConnectionResult, PunchEngine};
    use tokio::net::UdpSocket;

    #[tokio::test]
    async fn hole_punch_succeeds_against_a_loopback_peer() {
        let peer = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let peer_addr = peer.local_addr().unwrap();
        let echo = tokio::spawn(async move {
            let mut buffer = [0u8; 16];
            let (size, sender) = peer.recv_from(&mut buffer).await.unwrap();
            assert_eq!(&buffer[..size], b"PUNCH");
            peer.send_to(&buffer[..size], sender).await.unwrap();
        });

        let result = PunchEngine::new()
            .attempt_hole_punch("127.0.0.1:0".parse().unwrap(), peer_addr)
            .await
            .unwrap();

        match result {
            ConnectionResult::Direct(_, connected_peer) => assert_eq!(connected_peer, peer_addr),
            ConnectionResult::Relay => panic!("loopback peer unexpectedly required relay"),
        }
        echo.await.unwrap();
    }
}
