//! Port forwarding over Iroh QUIC (same stack as file transfer — hole punch + relay).
//!
//! TCP: each local TCP connection = one Iroh bidirectional stream.
//! UDP: unreliable datagrams on the connection (when enabled).

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::{OperationContext, SessionEvent};
use anyhow::Context;
use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Mutex as TokioMutex, Semaphore};
use tokio::task::JoinSet;

pub const MAX_STREAMS: u32 = 50;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(120);
pub const UDP_MAX_DATAGRAM: usize = 65535;
pub const FORWARD_ALPN: &[u8] = b"punch/forward/1";
const MAX_HANDSHAKE_FRAME_BYTES: u32 = 64 * 1024;

/// Copy buffer for TCP tunnel (matches transfer tuning).
pub const IO_COPY_BUFFER: usize = 256 * 1024;

/// Connect to `port` on loopback. Tries IPv4 then IPv6 — tools like Vite often bind `[::1]` only.
async fn tcp_connect_loopback(port: u16) -> anyhow::Result<TcpStream> {
    let candidates = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ];
    let mut last = None;
    for addr in candidates {
        match TcpStream::connect(addr).await {
            Ok(tcp) => return Ok(tcp),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no loopback candidate")))
        .with_context(|| {
            format!(
                "Could not connect to 127.0.0.1:{} or [::1]:{} — is a server listening? (Vite: try `vite --host 127.0.0.1` if this keeps failing)",
                port, port
            )
        })
}

// ─── METADATA ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForwardHandshake {
    pub allowed_port: u16,
    pub protocol: ForwardProtocol,
    pub max_streams: u32,
    /// User-verifiable fingerprint (short hash of endpoint identity).
    pub session_fingerprint: String,
    pub token_type: String,
    /// JSON-serialized [`EndpointAddr`] for the connector to dial.
    pub endpoint_addr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ForwardProtocol {
    Tcp,
    Udp,
    Both,
}

impl std::fmt::Display for ForwardProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ForwardProtocol::Tcp => write!(f, "TCP"),
            ForwardProtocol::Udp => write!(f, "UDP"),
            ForwardProtocol::Both => write!(f, "TCP+UDP"),
        }
    }
}

/// Short verbal fingerprint from endpoint identity (stable for a session).
pub fn session_fingerprint(addr: &EndpointAddr) -> String {
    let hash = Sha256::digest(format!("{}", addr.id).as_bytes());
    let hex = format!("{:x}", hash);
    format!("{}-{}-{}", &hex[0..4], &hex[4..8], &hex[8..12])
}

// ─── EXPOSER ─────────────────────────────────────────────────────────────────

pub async fn prepare_exposer(
    port: u16,
    protocol: ForwardProtocol,
    token_type: &str,
) -> anyhow::Result<(ForwardHandshake, Endpoint)> {
    prepare_exposer_with_context(port, protocol, token_type, OperationContext::default()).await
}

pub async fn prepare_exposer_with_context(
    port: u16,
    protocol: ForwardProtocol,
    token_type: &str,
    context: OperationContext,
) -> anyhow::Result<(ForwardHandshake, Endpoint)> {
    tracing::debug!(" Starting Iroh endpoint... ");
    let endpoint = context
        .cancellable(async {
            Endpoint::builder()
                .alpns(vec![FORWARD_ALPN.to_vec()])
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

    let fingerprint = session_fingerprint(&addr);
    tracing::debug!(" Session fingerprint: {}", fingerprint);
    tracing::debug!("   Ask connector to verify this fingerprint before accepting.");

    let endpoint_addr = serde_json::to_string(&addr).context("serialize EndpointAddr")?;

    let handshake = ForwardHandshake {
        allowed_port: port,
        protocol,
        max_streams: MAX_STREAMS,
        session_fingerprint: fingerprint,
        token_type: token_type.to_string(),
        endpoint_addr,
    };

    Ok((handshake, endpoint))
}

pub async fn run_exposer(
    endpoint: Endpoint,
    handshake: &ForwardHandshake,
    active_streams: Arc<AtomicU32>,
    context: OperationContext,
) -> anyhow::Result<()> {
    let started_at = chrono::Utc::now();
    let mut workers = JoinSet::new();
    tracing::debug!("\n Ready. Waiting for connector...\n");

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
            .context("Timed out waiting for connector")?
        })
        .await?;

    tracing::debug!(
        " Connector connected — forwarding port {} ({})",
        handshake.allowed_port,
        handshake.protocol
    );
    tracing::debug!("   Session: {}", handshake.session_fingerprint);

    context
        .cancellable(verify_handshake_exposer(&conn, handshake))
        .await?;

    let forward_id = uuid::Uuid::new_v4().to_string();
    crate::active_state::register_forward(crate::active_state::ActiveForward {
        id: forward_id.clone(),
        port: handshake.allowed_port,
        protocol: handshake.protocol.to_string(),
        token_type: handshake.token_type.clone(),
        fingerprint: handshake.session_fingerprint.clone(),
        started_at: chrono::Utc::now().to_rfc3339(),
        stream_count: 0,
    })
    .await;

    let port = handshake.allowed_port;
    let protocol = handshake.protocol.clone();

    if protocol == ForwardProtocol::Tcp || protocol == ForwardProtocol::Both {
        let conn_tcp = conn.clone();
        let streams_tcp = Arc::clone(&active_streams);
        let forward_id_tcp = forward_id.clone();
        let context_tcp = context.clone();
        workers.spawn(async move {
            let mut streams = JoinSet::new();
            loop {
                while streams.try_join_next().is_some() {}
                match conn_tcp.accept_bi().await {
                    Ok((mut send, recv)) => {
                        let count = streams_tcp.fetch_add(1, Ordering::SeqCst) + 1;
                        if count > MAX_STREAMS {
                            streams_tcp.fetch_sub(1, Ordering::SeqCst);
                            let _ = send.finish();
                            tracing::warn!(
                                "Rejected TCP stream above the {} stream limit",
                                MAX_STREAMS
                            );
                            continue;
                        }
                        context_tcp.emit(crate::SessionEvent::ForwardStream { count });
                        crate::active_state::update_forward_streams(&forward_id_tcp, count).await;
                        tracing::debug!("  → TCP stream opened ({} active)", count);
                        let streams_clone = Arc::clone(&streams_tcp);
                        let fid_spawn = forward_id_tcp.clone();
                        streams.spawn(async move {
                            if let Err(e) = forward_tcp_stream(send, recv, port).await {
                                tracing::warn!(
                                    "    TCP tunnel ended: {} — check 127.0.0.1:{} and [::1]:{} (some dev servers listen on IPv6 only).",
                                    e, port, port
                                );
                                tracing::warn!(error = %e, "TCP forward stream");
                            }
                            let remaining = streams_clone.fetch_sub(1, Ordering::SeqCst) - 1;
                            crate::active_state::update_forward_streams(&fid_spawn, remaining)
                                .await;
                            tracing::debug!("  ← TCP stream closed ({} active)", remaining);
                        });
                    }
                    Err(e) => {
                        tracing::debug!("TCP accept ended: {}", e);
                        break;
                    }
                }
            }
        });
    }

    if protocol == ForwardProtocol::Udp || protocol == ForwardProtocol::Both {
        let conn_udp = conn.clone();
        workers.spawn(async move {
            if let Err(e) = forward_udp_exposer(conn_udp, port).await {
                tracing::debug!("UDP forwarder ended: {}", e);
            }
        });
    }

    let cancellation = context.cancellation_token();
    tokio::select! { _ = cancellation.cancelled() => {}, _ = conn.closed() => {} }
    conn.close(0u32.into(), b"forward closed");
    workers.shutdown().await;
    tracing::debug!("\nStopping port forward.");
    crate::active_state::deregister_forward(&forward_id).await;
    write_forward_log(ForwardAuditEntry {
        timestamp: started_at,
        role: "exposer".to_string(),
        port: handshake.allowed_port,
        protocol: handshake.protocol.to_string(),
        token_type: handshake.token_type.clone(),
        fingerprint: handshake.session_fingerprint.clone(),
        streams_opened: active_streams.load(Ordering::SeqCst),
        bytes_forwarded: 0,
        ended_at: chrono::Utc::now(),
    })
    .await?;
    endpoint.close().await;
    Ok(())
}

async fn forward_tcp_stream(
    mut quinn_send: iroh::endpoint::SendStream,
    mut quinn_recv: iroh::endpoint::RecvStream,
    port: u16,
) -> anyhow::Result<()> {
    let tcp = tcp_connect_loopback(port).await?;

    let (mut tcp_read, mut tcp_write) = tcp.into_split();

    let quinn_to_tcp = async move {
        let mut buf = vec![0u8; IO_COPY_BUFFER];
        loop {
            let n = match quinn_recv.read(&mut buf).await {
                Ok(Some(0)) | Ok(None) => break,
                Ok(Some(n)) => n,
                Err(e) => {
                    tracing::warn!(error = %e, "quinn→tcp read (exposer)");
                    break;
                }
            };
            tcp_write.write_all(&buf[..n]).await?;
        }
        let _ = tcp_write.shutdown().await;
        Ok::<_, anyhow::Error>(())
    };

    let tcp_to_quinn = async move {
        let mut buf = vec![0u8; IO_COPY_BUFFER];
        loop {
            let n = tcp_read.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            quinn_send.write_all(&buf[..n]).await?;
        }
        let _ = quinn_send.finish();
        Ok::<_, anyhow::Error>(())
    };

    let (r1, r2) = tokio::join!(quinn_to_tcp, tcp_to_quinn);
    r1.context("quinn→tcp task")?;
    r2.context("tcp→quinn task")?;
    Ok(())
}

async fn forward_udp_exposer(conn: Connection, port: u16) -> anyhow::Result<()> {
    let local_udp = UdpSocket::bind("127.0.0.1:0").await?;
    local_udp.connect(format!("127.0.0.1:{}", port)).await?;
    let local_udp = Arc::new(local_udp);

    tracing::debug!("   UDP forwarding active on local port {}", port);

    let udp_recv = Arc::clone(&local_udp);
    let conn_send = conn.clone();

    let local_to_quinn = async move {
        let mut buf = vec![0u8; UDP_MAX_DATAGRAM];
        loop {
            let n = udp_recv.recv(&mut buf).await?;
            conn_send.send_datagram(bytes::Bytes::copy_from_slice(&buf[..n]))?;
        }
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    };

    let quinn_to_local = async move {
        loop {
            let data = conn.read_datagram().await?;
            local_udp.send(&data).await?;
        }
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    };

    tokio::select! {
        r = local_to_quinn => r?,
        r = quinn_to_local => r?,
    }

    Ok(())
}

// ─── CONNECTOR ───────────────────────────────────────────────────────────────

pub async fn run_connector(
    handshake: &ForwardHandshake,
    local_port: u16,
    context: OperationContext,
) -> anyhow::Result<()> {
    let started_at = chrono::Utc::now();
    let mut workers = JoinSet::new();
    tracing::debug!("\n Connecting to exposer (Iroh)...");

    let endpoint_addr: EndpointAddr = serde_json::from_str(&handshake.endpoint_addr)
        .context("Invalid EndpointAddr in handshake")?;

    tracing::debug!(" Starting Iroh endpoint... ");
    let endpoint = context
        .cancellable(async {
            Endpoint::builder()
                .alpns(vec![FORWARD_ALPN.to_vec()])
                .bind()
                .await
                .context("Failed to bind Iroh client")
        })
        .await?;
    context
        .cancellable(async {
            endpoint.online().await;
            Ok(())
        })
        .await?;
    tracing::debug!("done");

    let conn = context
        .cancellable(async {
            tokio::time::timeout(
                CONNECT_TIMEOUT,
                endpoint.connect(endpoint_addr, FORWARD_ALPN),
            )
            .await
            .context("Connection timed out")?
            .context("Failed to connect to exposer")
        })
        .await?;

    tracing::debug!(" Connected (Iroh QUIC)");

    context
        .cancellable(verify_handshake_connector(&conn, handshake))
        .await?;

    let proto = &handshake.protocol;
    let port = handshake.allowed_port;

    tracing::debug!(" Forwarding:");
    if *proto == ForwardProtocol::Tcp || *proto == ForwardProtocol::Both {
        tracing::warn!("   TCP: http://127.0.0.1:{} → remote {}", local_port, port);
    }
    if *proto == ForwardProtocol::Udp || *proto == ForwardProtocol::Both {
        tracing::debug!("   UDP: localhost:{} → remote:{}", local_port, port);
    }
    tracing::debug!("   Fingerprint: {}", handshake.session_fingerprint);

    if *proto == ForwardProtocol::Tcp || *proto == ForwardProtocol::Both {
        let conn_tcp = conn.clone();
        let stream_limit = Arc::new(Semaphore::new(MAX_STREAMS as usize));
        let tcp_listener = TcpListener::bind(format!("127.0.0.1:{}", local_port))
            .await
            .with_context(|| format!("Could not bind local port {}", local_port))?;

        workers.spawn(async move {
            let mut streams = JoinSet::new();
            loop {
                while streams.try_join_next().is_some() {}
                match tcp_listener.accept().await {
                    Ok((tcp, _)) => {
                        let Ok(permit) = Arc::clone(&stream_limit).try_acquire_owned() else {
                            tracing::warn!("Rejected local TCP connection above the stream limit");
                            drop(tcp);
                            continue;
                        };
                        let conn_clone = conn_tcp.clone();
                        streams.spawn(async move {
                            let _permit = permit;
                            if let Err(e) = handle_local_tcp(tcp, conn_clone).await {
                                tracing::warn!(error = %e, "local TCP handler");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("TCP listener error: {}", e);
                        break;
                    }
                }
            }
        });
    }

    if *proto == ForwardProtocol::Udp || *proto == ForwardProtocol::Both {
        let conn_udp = conn.clone();
        let udp_local = UdpSocket::bind(format!("127.0.0.1:{}", local_port))
            .await
            .with_context(|| format!("Could not bind local UDP port {}", local_port))?;

        workers.spawn(async move {
            if let Err(e) = handle_local_udp(udp_local, conn_udp).await {
                tracing::debug!("UDP handler ended: {}", e);
            }
        });
    }

    context.emit(SessionEvent::State {
        state: "forwarding".to_string(),
    });
    let cancellation = context.cancellation_token();
    tokio::select! { _ = cancellation.cancelled() => {}, _ = conn.closed() => {} }
    conn.close(0u32.into(), b"forward closed");
    workers.shutdown().await;
    tracing::debug!("\n Disconnecting.");
    write_forward_log(ForwardAuditEntry {
        timestamp: started_at,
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
    endpoint.close().await;
    Ok(())
}

async fn handle_local_tcp(tcp: TcpStream, conn: Connection) -> anyhow::Result<()> {
    let (mut quinn_send, mut quinn_recv) = conn
        .open_bi()
        .await
        .context("Could not open Iroh stream — may be at stream limit")?;

    let (mut tcp_read, mut tcp_write) = tcp.into_split();

    let tcp_to_quinn = async move {
        let mut buf = vec![0u8; IO_COPY_BUFFER];
        loop {
            let n = tcp_read.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            quinn_send.write_all(&buf[..n]).await?;
        }
        let _ = quinn_send.finish();
        Ok::<_, anyhow::Error>(())
    };

    let quinn_to_tcp = async move {
        let mut buf = vec![0u8; IO_COPY_BUFFER];
        loop {
            let n = match quinn_recv.read(&mut buf).await {
                Ok(Some(0)) | Ok(None) => break,
                Ok(Some(n)) => n,
                Err(e) => {
                    tracing::warn!(error = %e, "quinn→tcp read (connector)");
                    break;
                }
            };
            tcp_write.write_all(&buf[..n]).await?;
        }
        let _ = tcp_write.shutdown().await;
        Ok::<_, anyhow::Error>(())
    };

    let (r1, r2) = tokio::join!(tcp_to_quinn, quinn_to_tcp);
    r1.context("tcp→quinn task")?;
    r2.context("quinn→tcp task")?;
    Ok(())
}

async fn handle_local_udp(socket: UdpSocket, conn: Connection) -> anyhow::Result<()> {
    let socket = Arc::new(socket);
    let last_peer: Arc<TokioMutex<Option<std::net::SocketAddr>>> = Arc::new(TokioMutex::new(None));

    let udp_recv = Arc::clone(&socket);
    let conn_send = conn.clone();
    let last_peer_tx = Arc::clone(&last_peer);

    let local_to_quinn = async move {
        let mut buf = vec![0u8; UDP_MAX_DATAGRAM];
        loop {
            let (n, peer) = udp_recv.recv_from(&mut buf).await?;
            let mut selected = last_peer_tx.lock().await;
            match *selected {
                Some(expected) if expected != peer => continue,
                None => *selected = Some(peer),
                _ => {}
            }
            drop(selected);
            conn_send.send_datagram(bytes::Bytes::copy_from_slice(&buf[..n]))?;
        }
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    };

    let socket_rx = Arc::clone(&socket);
    let last_peer_rx = Arc::clone(&last_peer);

    let quinn_to_local = async move {
        loop {
            let data = conn.read_datagram().await?;
            let peer = *last_peer_rx.lock().await;
            if let Some(peer) = peer {
                socket_rx.send_to(&data, peer).await?;
            }
        }
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    };

    tokio::select! {
        r = local_to_quinn => r?,
        r = quinn_to_local => r?,
    }

    Ok(())
}

// ─── HANDSHAKE (in-band over first bidi stream) ──────────────────────────────

async fn verify_handshake_exposer(
    conn: &Connection,
    handshake: &ForwardHandshake,
) -> anyhow::Result<()> {
    let (mut send, mut recv) = conn.open_bi().await?;

    let json = serde_json::to_vec(handshake)?;
    send.write_u32(json.len() as u32).await?;
    send.write_all(&json).await?;

    let ack_len = recv.read_u32().await.context("Handshake failed — no ACK")?;
    anyhow::ensure!(
        ack_len <= MAX_HANDSHAKE_FRAME_BYTES,
        "handshake ACK is too large"
    );
    let mut ack_buf = vec![0u8; ack_len as usize];
    recv.read_exact(&mut ack_buf).await?;

    let acked_port: u16 = serde_json::from_slice(&ack_buf).context("Invalid handshake ACK")?;

    if acked_port != handshake.allowed_port {
        anyhow::bail!(
            "Port mismatch in handshake — expected {}, got {}",
            handshake.allowed_port,
            acked_port
        );
    }

    let _ = send.finish();
    tracing::debug!("Handshake verified — port {} confirmed", acked_port);
    Ok(())
}

async fn verify_handshake_connector(
    conn: &Connection,
    expected: &ForwardHandshake,
) -> anyhow::Result<()> {
    let (mut send, mut recv) = conn.accept_bi().await?;

    let len = recv.read_u32().await.context("No handshake received")?;
    anyhow::ensure!(len <= MAX_HANDSHAKE_FRAME_BYTES, "handshake is too large");
    let mut buf = vec![0u8; len as usize];
    recv.read_exact(&mut buf).await?;

    let received: ForwardHandshake = serde_json::from_slice(&buf).context("Invalid handshake")?;

    if received.allowed_port != expected.allowed_port {
        anyhow::bail!(
            "  Port mismatch — expected {}, server claims {}. Possible MITM.",
            expected.allowed_port,
            received.allowed_port
        );
    }

    if received.session_fingerprint != expected.session_fingerprint {
        anyhow::bail!("  Fingerprint mismatch — possible MITM attack. Aborting.");
    }

    if received.endpoint_addr != expected.endpoint_addr {
        tracing::warn!("EndpointAddr in handshake differed from signalling copy (ignored if connect succeeded)");
    }

    let ack = serde_json::to_vec(&received.allowed_port)?;
    send.write_u32(ack.len() as u32).await?;
    send.write_all(&ack).await?;
    let _ = send.finish();

    tracing::debug!(
        " Handshake verified — port {} confirmed",
        received.allowed_port
    );
    Ok(())
}

// ─── AUDIT LOG ───────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
pub struct ForwardAuditEntry {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub role: String,
    pub port: u16,
    pub protocol: String,
    pub token_type: String,
    pub fingerprint: String,
    pub streams_opened: u32,
    pub bytes_forwarded: u64,
    pub ended_at: chrono::DateTime<chrono::Utc>,
}

pub async fn write_forward_log(entry: ForwardAuditEntry) -> anyhow::Result<()> {
    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    let path = home.join(".punch").join("logs").join("forward.json");

    crate::logger::append_json(path, entry).await
}

#[cfg(test)]
mod tests {
    use super::{forward_udp_exposer, handle_local_udp, tcp_connect_loopback, FORWARD_ALPN};
    use iroh::{Endpoint, RelayMode, Watcher};
    use std::time::Duration;
    use tokio::net::{TcpListener, UdpSocket};

    #[tokio::test]
    async fn loopback_connector_supports_ipv4() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let connect = tcp_connect_loopback(port);
        let accept = listener.accept();
        let (connected, accepted) = tokio::join!(connect, accept);
        connected.unwrap();
        accepted.unwrap();
    }

    #[tokio::test]
    async fn loopback_connector_falls_back_to_ipv6() {
        let listener = match TcpListener::bind("[::1]:0").await {
            Ok(listener) => listener,
            Err(_) => return,
        };
        let port = listener.local_addr().unwrap().port();
        let connect = tcp_connect_loopback(port);
        let accept = listener.accept();
        let (connected, accepted) = tokio::join!(connect, accept);
        connected.unwrap();
        accepted.unwrap();
    }

    #[tokio::test]
    async fn udp_forward_round_trip_offline() {
        let exposer = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![FORWARD_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let connector = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![FORWARD_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let addr = exposer.watch_addr().get();
        assert!(addr.relay_urls().next().is_none());
        assert!(addr.ip_addrs().all(|address| address.ip().is_loopback()));

        let connect = connector.connect(addr, FORWARD_ALPN);
        let accept = async {
            loop {
                if let Some(incoming) = exposer.accept().await {
                    break incoming.await.unwrap();
                }
            }
        };
        let (connector_connection, exposer_connection) =
            tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(connect, accept)
            })
            .await
            .expect("offline QUIC connection timed out");
        let connector_connection = connector_connection.unwrap();

        let echo = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo.local_addr().unwrap().port();
        let echo_task = tokio::spawn(async move {
            let mut buffer = [0u8; 1024];
            for _ in 0..2 {
                let (length, peer) = echo.recv_from(&mut buffer).await.unwrap();
                echo.send_to(&buffer[..length], peer).await.unwrap();
            }
        });

        let connector_socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let connector_port = connector_socket.local_addr().unwrap().port();
        let exposer_task = tokio::spawn(forward_udp_exposer(exposer_connection, echo_port));
        let connector_task = tokio::spawn(handle_local_udp(connector_socket, connector_connection));

        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        client
            .send_to(
                b"offline-udp-integrity",
                (std::net::Ipv4Addr::LOCALHOST, connector_port),
            )
            .await
            .unwrap();
        let mut received = [0u8; 64];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut received))
                .await
                .expect("offline UDP forward timed out")
                .unwrap();
        assert_eq!(&received[..length], b"offline-udp-integrity");

        let other = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        other
            .send_to(
                b"second-local-client",
                (std::net::Ipv4Addr::LOCALHOST, connector_port),
            )
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(200), other.recv_from(&mut received))
                .await
                .is_err()
        );
        client
            .send_to(
                b"original-client-still-associated",
                (std::net::Ipv4Addr::LOCALHOST, connector_port),
            )
            .await
            .unwrap();
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut received))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(&received[..length], b"original-client-still-associated");

        tokio::time::timeout(Duration::from_secs(5), echo_task)
            .await
            .expect("UDP echo task timed out")
            .unwrap();
        exposer_task.abort();
        connector_task.abort();
        exposer.close().await;
        connector.close().await;
    }
}
