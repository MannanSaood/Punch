//! punch pipe — stream stdin/stdout between two devices
//! pipe: stdin → QUIC stream → stdout (one direction)

use anyhow::Context;
use iroh::endpoint::Endpoint;
use iroh::{EndpointAddr, Watcher};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{OperationContext, SessionEvent};

pub const PIPE_ALPN: &[u8] = b"punch/pipe/1";

/// Shared over signalling so the receiver can connect.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipeHandshake {
    pub endpoint_addr: String,
}

// ─── PIPE SENDER (Device A) ──────────────────────────────────────────────────

/// Bind Iroh endpoint and return handshake to share via signalling.
pub async fn prepare_pipe() -> anyhow::Result<(PipeHandshake, Endpoint)> {
    prepare_pipe_with_context(OperationContext::default()).await
}

pub async fn prepare_pipe_with_context(
    context: OperationContext,
) -> anyhow::Result<(PipeHandshake, Endpoint)> {
    let endpoint = context
        .cancellable(async {
            Endpoint::builder()
                .alpns(vec![PIPE_ALPN.to_vec()])
                .bind()
                .await
                .context("Failed to bind Iroh endpoint")
        })
        .await?;

    // In Iroh 0.96+, the EndpointAddr is never null, so we just get() it directly
    // instead of waiting for it to be initialized.
    let addr = endpoint.watch_addr().get();

    let handshake = PipeHandshake {
        endpoint_addr: serde_json::to_string(&addr)?,
    };

    Ok((handshake, endpoint))
}

/// Sender side — copy a caller-provided asynchronous reader to the QUIC stream.
pub async fn run_pipe_sender<R>(
    endpoint: Endpoint,
    reader: R,
    context: OperationContext,
) -> anyhow::Result<u64>
where
    R: tokio::io::AsyncRead + Unpin,
{
    context.emit(SessionEvent::State {
        state: "waiting_for_pipe_receiver".to_string(),
    });

    let cancellation = context.cancellation_token();
    let conn = tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
        result = tokio::time::timeout(Duration::from_secs(120), async {
            loop {
                match endpoint.accept().await {
                    Some(inc) => match inc.await {
                        Ok(c) => return Ok(c),
                        Err(e) => tracing::warn!("Accept: {}", e),
                    },
                    None => anyhow::bail!("Endpoint closed"),
                }
            }
        }) => result.context("Timed out")??,
    };

    let (mut send, _) = context
        .cancellable(async { Ok(conn.open_bi().await?) })
        .await?;

    context.emit(SessionEvent::State {
        state: "pipe_connected".to_string(),
    });

    let mut reader = reader;
    let mut buf = vec![0u8; 16 * 1024];
    let mut copied = 0;

    loop {
        let n = tokio::select! {
            _ = cancellation.cancelled() => {
                endpoint.close().await;
                anyhow::bail!("operation cancelled");
            }
            result = reader.read(&mut buf) => result?,
        };
        if n == 0 {
            break;
        }
        send.write_all(&buf[..n]).await?;
        copied += n as u64;
    }

    send.finish()?;
    conn.close(0u32.into(), b"done");
    endpoint.close().await;
    context.emit(SessionEvent::Completed {
        operation: "pipe_send".to_string(),
    });
    Ok(copied)
}

// ─── PIPE RECEIVER (Device B) ────────────────────────────────────────────────

/// Receiver side — copy the QUIC stream to a caller-provided asynchronous writer.
pub async fn run_pipe_receiver<W>(
    handshake: &PipeHandshake,
    writer: W,
    context: OperationContext,
) -> anyhow::Result<u64>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    let addr: EndpointAddr = serde_json::from_str(&handshake.endpoint_addr)?;

    let endpoint = Endpoint::bind().await?;

    let cancellation = context.cancellation_token();
    let conn = tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
        result = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(addr, PIPE_ALPN)) => {
            result.context("Connection timed out")?.context("Failed to connect")?
        }
    };

    let (_, mut recv) = context
        .cancellable(async { Ok(conn.accept_bi().await?) })
        .await?;

    let mut writer = writer;
    let mut buf = vec![0u8; 16 * 1024];
    let mut copied = 0;

    loop {
        let read = tokio::select! {
            _ = cancellation.cancelled() => {
                endpoint.close().await;
                anyhow::bail!("operation cancelled");
            }
            result = recv.read(&mut buf) => result?,
        };
        match read {
            Some(0) | None => break,
            Some(n) => {
                writer.write_all(&buf[..n]).await?;
                copied += n as u64;
            }
        }
    }

    writer.flush().await?;
    conn.close(0u32.into(), b"done");
    endpoint.close().await;
    context.emit(SessionEvent::Completed {
        operation: "pipe_receive".to_string(),
    });
    Ok(copied)
}

/// In-memory/embedded transport primitive used by bindings and tests.
pub async fn copy_async<R, W>(
    mut reader: R,
    mut writer: W,
    context: OperationContext,
) -> anyhow::Result<u64>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    let cancellation = context.cancellation_token();
    let copied = tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
        result = tokio::io::copy(&mut reader, &mut writer) => result?,
    };
    writer.flush().await?;
    Ok(copied)
}
