//! IDM-style chunked parallel file transfer over Iroh QUIC.
//!
//! Iroh handles hole punching, QUIC streams, and relay fallback automatically.
//! Their relay network (iroh.network) is used — not your Render instance.
//!
//! Key fixes from v1:
//! - NodeAddr from iroh::NodeAddr
//! - node_addr via endpoint.watch_addr().get()  
//! - Endpoint::builder().alpns().bind() — correct API
//! - recv.read_u32() returns Result<u32> not Result<Option<u32>>
//! - Connection type via conn.paths() not PathType (removed in 0.96)

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;

use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(test)]
use tokio::io::AsyncSeekExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::{OperationContext, SessionEvent, TransferProgress};

#[derive(Clone)]
struct ProgressTracker {
    total: Arc<AtomicU64>,
    emit: Arc<AtomicBool>,
    context: OperationContext,
}

impl ProgressTracker {
    fn new(total: u64) -> Self {
        Self {
            total: Arc::new(AtomicU64::new(total)),
            emit: Arc::new(AtomicBool::new(false)),
            context: OperationContext::default(),
        }
    }

    fn with_context(mut self, context: OperationContext) -> Self {
        self.context = context;
        self
    }

    fn set_prefix(&self, prefix: impl Into<String>) {
        self.emit.store(prefix.into() == "Total", Ordering::Relaxed);
    }
    fn set_length(&self, total: u64) {
        self.total.store(total, Ordering::Relaxed);
    }
    fn set_position(&self, transferred: u64) {
        if self.emit.load(Ordering::Relaxed) {
            self.context
                .emit(SessionEvent::TransferProgress(TransferProgress {
                    transferred,
                    total: self.total.load(Ordering::Relaxed),
                    chunk: None,
                }));
        }
    }
    fn inc(&self, amount: u64) {
        let _ = amount;
    }
    fn check_cancelled(&self) -> anyhow::Result<()> {
        self.context.cancellation_token().check()
    }
    fn retrying(&self, attempt: u32) {
        self.context.emit(SessionEvent::Retrying {
            operation: "file_transfer".to_string(),
            attempt,
        });
    }
    async fn wait_retry(&self) -> anyhow::Result<()> {
        self.context
            .cancellable(async {
                tokio::time::sleep(RETRY_DELAY).await;
                Ok(())
            })
            .await
    }
    async fn cancellable<T, F>(&self, future: F) -> anyhow::Result<T>
    where
        F: Future<Output = anyhow::Result<T>>,
    {
        self.context.cancellable(future).await
    }
    fn finish_with_message(&self, _message: impl Into<String>) {}
}

struct ProgressGroup {
    context: OperationContext,
}

impl ProgressGroup {
    fn add(&self, tracker: ProgressTracker) -> ProgressTracker {
        tracker.with_context(self.context.clone())
    }

    fn with_context(context: OperationContext) -> Self {
        Self { context }
    }
}

/// Concurrent bidirectional streams (each handles a slice of chunk indices).
/// More streams help fill the pipe on high-latency or relay paths; very high values
/// can increase disk contention—8 is a practical default.
pub const PARALLEL_STREAMS: u64 = 8;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
pub const RETRY_ATTEMPTS: u32 = 5;
pub const RETRY_DELAY: Duration = Duration::from_secs(3);
pub const SAVE_INTERVAL_BYTES: u64 = 512 * 1024;

/// Read/write buffer per copy loop (larger = fewer syscalls; ~256KiB is a good QUIC sweet spot).
pub const IO_COPY_BUFFER: usize = 256 * 1024;
pub const MAX_TRANSFER_SIZE: u64 = 1024 * 1024 * 1024 * 1024;
pub const MAX_TRANSFER_STREAMS: u64 = 32;
pub const MAX_TRANSFER_CHUNKS: u64 = 1_000_000;
const MAX_RESUME_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

pub const PUNCH_TRANSFER_ALPN: &[u8] = b"punch/file-transfer/1";

pub fn chunk_size_for(file_size: u64) -> u64 {
    const MB: u64 = 1024 * 1024;
    match file_size {
        0..=104_857_600 => MB,
        104_857_601..=1_073_741_824 => 4 * MB,
        1_073_741_825..=10_737_418_240 => 16 * MB,
        _ => 64 * MB,
    }
}

pub fn chunk_size_label(file_size: u64) -> &'static str {
    match file_size {
        0..=104_857_600 => "1MB",
        104_857_601..=1_073_741_824 => "4MB",
        1_073_741_825..=10_737_418_240 => "16MB",
        _ => "64MB",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferMeta {
    pub filename: String,
    pub total_size: u64,
    pub chunk_count: u64,
    pub chunk_size: u64,
    pub file_checksum: String,
    /// JSON-serialized iroh::endpoint::EndpointAddr — contains NodeId + relay URL + direct addrs
    pub node_addr: String,
    pub parallel_streams: u64,
}

impl TransferMeta {
    /// Validate all peer-controlled transfer metadata before consent or allocation.
    pub fn validate(&self) -> anyhow::Result<()> {
        validate_portable_filename(&self.filename)?;
        anyhow::ensure!(
            self.total_size <= MAX_TRANSFER_SIZE,
            "transfer exceeds the 1 TiB safety limit"
        );
        let expected_chunk_size = chunk_size_for(self.total_size);
        anyhow::ensure!(
            self.chunk_size == expected_chunk_size,
            "invalid transfer chunk size"
        );
        let expected_chunks = self.total_size.div_ceil(expected_chunk_size).max(1);
        anyhow::ensure!(
            self.chunk_count == expected_chunks && self.chunk_count <= MAX_TRANSFER_CHUNKS,
            "invalid transfer chunk count"
        );
        anyhow::ensure!(
            (1..=MAX_TRANSFER_STREAMS).contains(&self.parallel_streams),
            "invalid transfer stream count"
        );
        anyhow::ensure!(
            self.file_checksum.len() == 64
                && self
                    .file_checksum
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit()),
            "invalid SHA-256 checksum"
        );
        anyhow::ensure!(
            self.node_addr.len() <= 64 * 1024,
            "endpoint metadata is too large"
        );
        Ok(())
    }
}

fn validate_portable_filename(filename: &str) -> anyhow::Result<()> {
    let stem = filename
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    anyhow::ensure!(
        !reserved && !filename.ends_with(['.', ' ']),
        "filename is a reserved platform alias"
    );
    let invalid_char = filename.chars().any(|ch| {
        ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    });
    anyhow::ensure!(
        !filename.is_empty()
            && filename != "."
            && filename != ".."
            && filename.len() <= 255
            && !invalid_char
            && Path::new(filename)
                .file_name()
                .is_some_and(|name| name == filename),
        "filename must be a single portable path component"
    );
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkState {
    pub index: u64,
    pub offset: u64,
    pub size: u64,
    pub received: u64,
    pub checksum: String,
    pub done: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct ResumeManifest {
    version: u8,
    file_checksum: String,
    chunks: Vec<ChunkState>,
}

// ─── SENDER ──────────────────────────────────────────────────────────────────

pub async fn prepare_send(path: &Path) -> anyhow::Result<(TransferMeta, Endpoint)> {
    prepare_send_with_context(path, OperationContext::default()).await
}

pub async fn prepare_send_with_context(
    path: &Path,
    context: OperationContext,
) -> anyhow::Result<(TransferMeta, Endpoint)> {
    let file = open_regular_no_follow(path, true, false, false)
        .await
        .with_context(|| format!("Could not open: {}", path.display()))?;

    let total_size = file.metadata().await?.len();
    let filename = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Invalid filename"))?
        .to_string_lossy()
        .to_string();

    tracing::debug!(
        " File: {} ({:.1} MB)",
        filename,
        total_size as f64 / (1024.0 * 1024.0)
    );
    tracing::debug!(" Computing checksum... ");
    let file_checksum = context.cancellable(checksum_handle(&file)).await?;
    tracing::debug!("done");

    let chunk_size = chunk_size_for(total_size);
    let chunk_count = total_size.div_ceil(chunk_size).max(1);
    tracing::debug!(
        " {} chunks × {} (dynamic sizing)",
        chunk_count,
        chunk_size_label(total_size)
    );

    tracing::debug!(" Starting Iroh endpoint... ");

    // Build endpoint with our ALPN
    let endpoint = context
        .cancellable(async {
            Endpoint::builder()
                .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
                .bind()
                .await
                .context("Failed to create Iroh endpoint")
        })
        .await?;

    // Wait for endpoint to come online (connects to home relay)
    context
        .cancellable(async {
            endpoint.online().await;
            Ok(())
        })
        .await?;

    // Get NodeAddr via watcher — correct API in iroh 0.96
    let node_addr: EndpointAddr = endpoint.watch_addr().get();
    tracing::debug!("done");
    tracing::debug!(" Node ID: {}", node_addr.id);

    let node_addr_str =
        serde_json::to_string(&node_addr).context("Failed to serialize NodeAddr")?;

    let meta = TransferMeta {
        filename,
        total_size,
        chunk_count,
        chunk_size,
        file_checksum,
        node_addr: node_addr_str,
        parallel_streams: PARALLEL_STREAMS,
    };

    Ok((meta, endpoint))
}

pub async fn run_sender(
    path: &Path,
    endpoint: Endpoint,
    meta: &TransferMeta,
) -> anyhow::Result<()> {
    run_sender_with_context(path, endpoint, meta, OperationContext::default()).await
}

pub async fn run_sender_with_context(
    path: &Path,
    endpoint: Endpoint,
    meta: &TransferMeta,
    context: OperationContext,
) -> anyhow::Result<()> {
    let operation_context = context.clone();
    let mp = ProgressGroup::with_context(context);
    let total_bar = Arc::new(mp.add(ProgressTracker::new(meta.total_size)));
    total_bar.set_prefix("Total");

    let source = open_regular_no_follow(path, true, false, false).await?;
    anyhow::ensure!(
        source.metadata().await?.len() == meta.total_size
            && checksum_handle(&source).await? == meta.file_checksum,
        "source file changed after transfer authorization"
    );
    let source = Arc::new(source.into_std().await);
    let bytes_sent = Arc::new(AtomicU64::new(0));
    let total_file_size = meta.total_size;

    tracing::debug!("Waiting for receiver to connect...\n");

    // Accept one QUIC connection from receiver
    let conn = operation_context
        .cancellable(async {
            tokio::time::timeout(Duration::from_secs(120), async {
                loop {
                    match endpoint.accept().await {
                        Some(incoming) => match incoming.await {
                            Ok(conn) => return Ok(conn),
                            Err(e) => tracing::warn!("Accept error: {}", e),
                        },
                        None => anyhow::bail!("Endpoint closed"),
                    }
                }
            })
            .await
            .context("Timed out waiting for receiver")?
        })
        .await?;

    tracing::debug!("Receiver connected");

    let mut handles = tokio::task::JoinSet::new();

    let chunks_per_stream = meta.chunk_count.div_ceil(meta.parallel_streams.max(1));
    for i in 0..meta.chunk_count.div_ceil(chunks_per_stream) {
        let conn = conn.clone();
        let source = Arc::clone(&source);
        let total_bar = Arc::clone(&total_bar);
        let bytes_sent = Arc::clone(&bytes_sent);
        let pb = mp.add(ProgressTracker::new(0));
        pb.set_prefix(format!("Stream {}", i));

        handles.spawn(async move {
            match conn.accept_bi().await {
                Ok((send, recv)) => {
                    serve_chunk_stream(
                        send,
                        recv,
                        source,
                        pb,
                        total_bar,
                        bytes_sent,
                        total_file_size,
                    )
                    .await
                }
                Err(e) => Err(anyhow::anyhow!("Stream accept: {}", e)),
            }
        });
    }

    let joined = operation_context
        .cancellable(async {
            while let Some(result) = handles.join_next().await {
                result.context("Task panicked")?.context("Stream error")?;
            }
            Ok(())
        })
        .await;
    if let Err(error) = joined {
        handles.shutdown().await;
        endpoint.close().await;
        return Err(error);
    }

    total_bar.set_position(meta.total_size);
    total_bar.finish_with_message("All chunks sent");
    tracing::debug!("\n Transfer complete.");
    endpoint.close().await;
    Ok(())
}

async fn serve_chunk_stream(
    mut send: iroh::endpoint::SendStream,
    mut recv: iroh::endpoint::RecvStream,
    source: Arc<std::fs::File>,
    pb: ProgressTracker,
    total_bar: Arc<ProgressTracker>,
    bytes_sent: Arc<AtomicU64>,
    total_file_size: u64,
) -> anyhow::Result<()> {
    let file_size = source.metadata()?.len();
    let chunk_size = chunk_size_for(file_size);

    loop {
        let chunk_index = match pb.cancellable(async { Ok(recv.read_u64().await?) }).await {
            Ok(index) => index,
            Err(error) => {
                pb.check_cancelled()?;
                tracing::debug!(%error, "sender stream ended");
                break;
            }
        };
        let resume_offset = pb.cancellable(async { Ok(recv.read_u64().await?) }).await?;

        let chunk_count = file_size.div_ceil(chunk_size).max(1);
        anyhow::ensure!(chunk_index < chunk_count, "invalid chunk index");
        let chunk_start = chunk_index
            .checked_mul(chunk_size)
            .context("invalid chunk offset")?;
        let chunk_end = ((chunk_index + 1) * chunk_size).min(file_size);
        anyhow::ensure!(
            resume_offset <= chunk_end - chunk_start,
            "invalid resume offset"
        );
        let file_offset = chunk_start + resume_offset;
        let remaining = chunk_end.saturating_sub(file_offset);

        pb.set_prefix(format!("Chunk {}", chunk_index));
        pb.set_length(remaining);
        pb.set_position(0);

        // Chunk hash is always over [chunk_start, chunk_end). On resume, hash the prefix from disk
        // without sending, then send and hash the rest in one pass.
        let mut hasher = Sha256::new();
        if resume_offset > 0 {
            let mut prefix_left = resume_offset;
            let mut pbuf = vec![0u8; IO_COPY_BUFFER];
            while prefix_left > 0 {
                let take = (prefix_left as usize).min(pbuf.len());
                pbuf[..take].copy_from_slice(
                    &read_at(&source, chunk_start + resume_offset - prefix_left, take).await?,
                );
                hasher.update(&pbuf[..take]);
                prefix_left -= take as u64;
            }
        }

        let mut buf = vec![0u8; IO_COPY_BUFFER];
        let mut sent = 0u64;

        while sent < remaining {
            let to_read = ((remaining - sent) as usize).min(buf.len());
            let data = read_at(&source, file_offset + sent, to_read).await?;
            let n = data.len();
            buf[..n].copy_from_slice(&data);
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            pb.cancellable(async {
                send.write_all(&buf[..n]).await?;
                Ok(())
            })
            .await?;
            sent += n as u64;
            pb.inc(n as u64);
            pb.check_cancelled()?;
            let total = bytes_sent.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
            total_bar.set_position(total.min(total_file_size));
        }

        let cs = format!("{:x}", hasher.finalize());
        pb.cancellable(async {
            send.write_u32(cs.len() as u32).await?;
            send.write_all(cs.as_bytes()).await?;
            Ok(())
        })
        .await?;

        pb.finish_with_message(format!("chunk {} done", chunk_index));

        let ack = pb.cancellable(async { Ok(recv.read_u8().await?) }).await?;
        if ack != 1 {
            tracing::warn!("Chunk {} rejected", chunk_index);
        }
    }
    Ok(())
}

// ─── RECEIVER ────────────────────────────────────────────────────────────────

pub async fn run_receiver(meta: &TransferMeta, dest_dir: &Path) -> anyhow::Result<PathBuf> {
    run_receiver_with_context(meta, dest_dir, OperationContext::default()).await
}

pub async fn run_receiver_with_context(
    meta: &TransferMeta,
    dest_dir: &Path,
    context: OperationContext,
) -> anyhow::Result<PathBuf> {
    run_receiver_inner(meta, dest_dir, context, None).await
}

async fn run_receiver_inner(
    meta: &TransferMeta,
    dest_dir: &Path,
    context: OperationContext,
    endpoint_override: Option<Endpoint>,
) -> anyhow::Result<PathBuf> {
    meta.validate()?;
    let operation_context = context.clone();
    let dest = dest_dir.join(&meta.filename);
    let partial = dest_dir.join(format!("{}.punch_partial", meta.filename));
    anyhow::ensure!(!dest.exists(), "destination file already exists");
    ensure_regular_or_absent(&partial).await?;
    ensure_regular_or_absent(&partial.with_extension("punch_state")).await?;

    tracing::debug!(
        " Receiving: {} ({:.1} MB)",
        meta.filename,
        meta.total_size as f64 / (1024.0 * 1024.0)
    );
    tracing::debug!("📂 Saving to: {}", dest.display());

    let node_addr: EndpointAddr =
        serde_json::from_str(&meta.node_addr).context("Failed to parse sender NodeAddr")?;

    tracing::debug!(" Sender node: {}", node_addr.id);

    tracing::debug!(" Starting Iroh endpoint... ");
    let endpoint = if let Some(endpoint) = endpoint_override {
        endpoint
    } else {
        let endpoint = operation_context
            .cancellable(async {
                Endpoint::builder()
                    .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
                    .bind()
                    .await
                    .context("Failed to create Iroh endpoint")
            })
            .await?;
        operation_context
            .cancellable(async {
                endpoint.online().await;
                Ok(())
            })
            .await?;
        endpoint
    };
    tracing::debug!("done");

    tracing::debug!(" Connecting (hole punch or relay, automatic)...");
    let conn = operation_context
        .cancellable(async {
            tokio::time::timeout(
                CONNECT_TIMEOUT,
                endpoint.connect(node_addr, PUNCH_TRANSFER_ALPN),
            )
            .await
            .context("Connection timed out")?
            .context("Failed to connect to sender")
        })
        .await?;

    // Show connection type — simplified, works regardless of API version
    tracing::debug!(" QUIC connection established via Iroh");

    let chunk_states = Arc::new(Mutex::new(
        load_or_create_chunk_states(&partial, meta).await?,
    ));

    let partial_file = open_regular_no_follow(&partial, true, true, true).await?;
    partial_file.set_len(meta.total_size).await?;
    let partial_file = Arc::new(partial_file.into_std().await);

    let mp = ProgressGroup::with_context(context);
    let total_bar = Arc::new(mp.add(ProgressTracker::new(meta.total_size)));
    total_bar.set_prefix("Total");

    {
        let states = chunk_states.lock().await;
        total_bar.set_position(bytes_completed(&states).min(meta.total_size));
    }

    let n_streams = meta.parallel_streams.max(1);
    let chunks_per_stream = meta.chunk_count.div_ceil(n_streams);
    let mut handles = tokio::task::JoinSet::new();

    for stream_id in 0..n_streams {
        let start_chunk = stream_id * chunks_per_stream;
        let end_chunk = ((stream_id + 1) * chunks_per_stream).min(meta.chunk_count);
        if start_chunk >= meta.chunk_count {
            break;
        }

        let conn = conn.clone();
        let partial = partial.clone();
        let partial_file = Arc::clone(&partial_file);
        let chunk_states = Arc::clone(&chunk_states);
        let total_bar = Arc::clone(&total_bar);
        let pb = mp.add(ProgressTracker::new(0));
        pb.set_prefix(format!("Stream {}", stream_id));
        let meta = meta.clone();

        handles.spawn(async move {
            receive_chunk_stream(
                conn,
                start_chunk,
                end_chunk,
                partial,
                partial_file,
                chunk_states,
                pb,
                total_bar,
                meta,
            )
            .await
        });
    }

    let joined = operation_context
        .cancellable(async {
            while let Some(result) = handles.join_next().await {
                result.context("Task panicked")?.context("Stream error")?;
            }
            Ok(())
        })
        .await;
    if let Err(error) = joined {
        handles.shutdown().await;
        endpoint.close().await;
        return Err(error);
    }

    {
        let states = chunk_states.lock().await;
        let completed = bytes_completed(&states);
        total_bar.set_position(completed.min(meta.total_size));
    }
    total_bar.finish_with_message("Verifying...");

    tracing::debug!("\n Verifying file integrity... ");
    partial_file.sync_all()?;
    let verification_file = tokio::fs::File::from_std(partial_file.try_clone()?);
    let final_checksum = operation_context
        .cancellable(checksum_handle(&verification_file))
        .await?;
    if final_checksum != meta.file_checksum {
        anyhow::bail!(
            "File checksum mismatch.\nExpected: {}\nGot:      {}",
            meta.file_checksum,
            final_checksum
        );
    }
    tracing::debug!(" Verified.");

    finalize_received_file(&partial, &dest, &meta.file_checksum).await?;
    let state_file = dest_dir.join(format!("{}.punch_state", meta.filename));
    let _ = tokio::fs::remove_file(state_file).await;
    total_bar.set_position(meta.total_size);
    total_bar.finish_with_message("Complete");
    tracing::debug!("Saved to: {}", dest.display());

    conn.close(0u32.into(), b"transfer complete");
    endpoint.close().await;
    Ok(dest)
}

#[allow(clippy::too_many_arguments)]
async fn receive_chunk_stream(
    conn: Connection,
    start_chunk: u64,
    end_chunk: u64,
    partial: PathBuf,
    partial_file: Arc<std::fs::File>,
    chunk_states: Arc<Mutex<Vec<ChunkState>>>,
    pb: ProgressTracker,
    total_bar: Arc<ProgressTracker>,
    meta: TransferMeta,
) -> anyhow::Result<()> {
    let mut attempt = 0;

    'retry: loop {
        attempt += 1;
        if attempt > RETRY_ATTEMPTS {
            anyhow::bail!("Too many retries for chunks {}-{}", start_chunk, end_chunk);
        }

        if attempt > 1 {
            pb.retrying(attempt);
            tracing::debug!(
                "\n Retrying stream (attempt {}/{})...",
                attempt,
                RETRY_ATTEMPTS
            );
            pb.wait_retry().await?;
        }

        let (mut send, mut recv) = match pb.cancellable(async { Ok(conn.open_bi().await?) }).await {
            Ok(s) => s,
            Err(e) => {
                pb.check_cancelled()?;
                tracing::warn!("Failed to open QUIC stream: {}", e);
                tracing::debug!("  Stream failed — retrying (data preserved)");
                continue 'retry;
            }
        };

        for chunk_index in start_chunk..end_chunk {
            let (done, mut resume_from, saved_checksum) = {
                let states = chunk_states.lock().await;
                let s = &states[chunk_index as usize];
                (s.done, s.received, s.checksum.clone())
            };

            if done {
                let chunk_start = chunk_index * meta.chunk_size;
                let chunk_end = (chunk_start + meta.chunk_size).min(meta.total_size);
                if !saved_checksum.is_empty()
                    && checksum_range_handle(&partial_file, chunk_start, chunk_end)
                        .await
                        .is_ok_and(|actual| actual == saved_checksum)
                {
                    sync_total_progress(&total_bar, &chunk_states, meta.total_size).await;
                    continue;
                }
                let mut states = chunk_states.lock().await;
                states[chunk_index as usize].done = false;
                states[chunk_index as usize].received = 0;
                states[chunk_index as usize].checksum.clear();
                save_chunk_states(&partial, &meta.file_checksum, &states).await?;
                resume_from = 0;
            }

            let chunk_start = chunk_index * meta.chunk_size;
            let chunk_end = (chunk_start + meta.chunk_size).min(meta.total_size);
            let chunk_size = chunk_end - chunk_start;

            // Idempotent check — skip if already verified on disk
            if resume_from == chunk_size {
                if let Ok(on_disk_cs) =
                    checksum_range_handle(&partial_file, chunk_start, chunk_end).await
                {
                    tracing::debug!("Chunk {} fully on disk — skipping", chunk_index);
                    let mut states = chunk_states.lock().await;
                    states[chunk_index as usize].done = true;
                    states[chunk_index as usize].received = chunk_size;
                    states[chunk_index as usize].checksum = on_disk_cs;
                    save_chunk_states(&partial, &meta.file_checksum, &states).await?;
                    drop(states);
                    sync_total_progress(&total_bar, &chunk_states, meta.total_size).await;
                    continue;
                }
            }

            let remaining = chunk_size - resume_from;
            pb.set_prefix(format!("Chunk {}", chunk_index));
            pb.set_length(remaining);
            pb.set_position(0);

            // Request chunk — connection drop handled by stream error
            if let Err(e) = pb
                .cancellable(async {
                    send.write_u64(chunk_index).await?;
                    Ok(())
                })
                .await
            {
                pb.check_cancelled()?;
                tracing::warn!("Write failed (connection drop): {}", e);
                save_progress(
                    &chunk_states,
                    chunk_index,
                    resume_from,
                    &partial,
                    &meta.file_checksum,
                )
                .await?;
                tracing::debug!("  Connection dropped — data preserved, retrying");
                continue 'retry;
            }
            if let Err(e) = pb
                .cancellable(async {
                    send.write_u64(resume_from).await?;
                    Ok(())
                })
                .await
            {
                pb.check_cancelled()?;
                save_progress(
                    &chunk_states,
                    chunk_index,
                    resume_from,
                    &partial,
                    &meta.file_checksum,
                )
                .await?;
                tracing::warn!("Write failed: {}", e);
                continue 'retry;
            }

            let write_offset = chunk_start + resume_from;
            let mut received = resume_from;

            let mut buf = vec![0u8; IO_COPY_BUFFER];
            let mut since_last_save = 0u64;

            let mut hasher = Sha256::new();
            if resume_from > 0 {
                let mut left = resume_from;
                let mut hbuf = vec![0u8; IO_COPY_BUFFER];
                while left > 0 {
                    let take = (left as usize).min(hbuf.len());
                    hbuf[..take].copy_from_slice(
                        &read_at(&partial_file, chunk_start + resume_from - left, take).await?,
                    );
                    hasher.update(&hbuf[..take]);
                    left -= take as u64;
                }
            }

            while received < chunk_size {
                let to_read = ((chunk_size - received) as usize).min(buf.len());

                // Iroh RecvStream read() returns Result<Option<usize>>
                // Ok(Some(n)) = got n bytes, Ok(None) = stream closed
                let n = match pb
                    .cancellable(async { Ok(recv.read(&mut buf[..to_read]).await?) })
                    .await
                {
                    Ok(Some(0)) | Ok(None) => {
                        // Stream ended mid-chunk = connection drop
                        save_progress(
                            &chunk_states,
                            chunk_index,
                            received,
                            &partial,
                            &meta.file_checksum,
                        )
                        .await?;
                        tracing::debug!(
                            "  Stream closed at {}/{} bytes — resuming",
                            received,
                            chunk_size
                        );
                        continue 'retry;
                    }
                    Ok(Some(n)) => n,
                    Err(e) => {
                        pb.check_cancelled()?;
                        tracing::warn!("Read error (connection drop): {}", e);
                        save_progress(
                            &chunk_states,
                            chunk_index,
                            received,
                            &partial,
                            &meta.file_checksum,
                        )
                        .await?;
                        tracing::debug!("  Connection error — data preserved, retrying");
                        continue 'retry;
                    }
                };

                if let Err(e) = write_at(
                    &partial_file,
                    write_offset + received - resume_from,
                    &buf[..n],
                )
                .await
                {
                    anyhow::bail!("Disk write failed: {} — check available space", e);
                }

                hasher.update(&buf[..n]);
                received += n as u64;
                since_last_save += n as u64;
                pb.inc(n as u64);
                pb.check_cancelled()?;
                {
                    let mut states = chunk_states.lock().await;
                    states[chunk_index as usize].received = received;
                    let pos = bytes_completed(&states);
                    total_bar.set_position(pos.min(meta.total_size));
                }

                if since_last_save >= SAVE_INTERVAL_BYTES {
                    save_progress(
                        &chunk_states,
                        chunk_index,
                        received,
                        &partial,
                        &meta.file_checksum,
                    )
                    .await?;
                    since_last_save = 0;
                }
            }

            // read_u32 returns Result<u32> — NOT Result<Option<u32>>
            let cs_len = match pb.cancellable(async { Ok(recv.read_u32().await?) }).await {
                Ok(64) => 64,
                Ok(_) => anyhow::bail!("invalid chunk checksum length"),
                Err(e) => {
                    pb.check_cancelled()?;
                    tracing::warn!("Lost connection reading checksum: {}", e);
                    save_progress(
                        &chunk_states,
                        chunk_index,
                        received,
                        &partial,
                        &meta.file_checksum,
                    )
                    .await?;
                    tracing::debug!("  Lost connection before checksum — will re-verify on retry");
                    continue 'retry;
                }
            };

            let mut cs_buf = vec![0u8; cs_len];
            if let Err(e) = pb
                .cancellable(async {
                    recv.read_exact(&mut cs_buf).await?;
                    Ok(())
                })
                .await
            {
                pb.check_cancelled()?;
                tracing::warn!("Lost connection reading checksum bytes: {}", e);
                save_progress(
                    &chunk_states,
                    chunk_index,
                    received,
                    &partial,
                    &meta.file_checksum,
                )
                .await?;
                continue 'retry;
            }

            let expected_cs = String::from_utf8(cs_buf)?;
            let actual_cs = format!("{:x}", hasher.finalize());

            if actual_cs != expected_cs {
                // DATA corruption — reset chunk
                tracing::warn!("Chunk {} DATA corrupt — resetting", chunk_index);
                tracing::debug!("  Chunk {} data corrupt — resetting", chunk_index);
                let _ = send.write_u8(0).await; // NAK
                {
                    let mut states = chunk_states.lock().await;
                    states[chunk_index as usize].received = 0;
                    states[chunk_index as usize].done = false;
                    save_chunk_states(&partial, &meta.file_checksum, &states).await?;
                }
                continue 'retry;
            }

            // ACK — connection drop here is safe, idempotent check handles it
            if let Err(e) = pb
                .cancellable(async {
                    send.write_u8(1).await?;
                    Ok(())
                })
                .await
            {
                pb.check_cancelled()?;
                tracing::warn!("Lost connection sending ACK: {}", e);
                let mut states = chunk_states.lock().await;
                states[chunk_index as usize].done = true;
                states[chunk_index as usize].received = chunk_size;
                states[chunk_index as usize].checksum = actual_cs;
                save_chunk_states(&partial, &meta.file_checksum, &states).await?;
                tracing::debug!("  Connection dropped after verify — chunk safe, retrying");
                continue 'retry;
            }

            {
                let mut states = chunk_states.lock().await;
                states[chunk_index as usize].done = true;
                states[chunk_index as usize].received = chunk_size;
                states[chunk_index as usize].checksum = actual_cs;
                save_chunk_states(&partial, &meta.file_checksum, &states).await?;
            }
            sync_total_progress(&total_bar, &chunk_states, meta.total_size).await;

            pb.finish_with_message(format!("chunk {}", chunk_index));
        }

        break 'retry;
    }

    Ok(())
}

// ─── HELPERS ─────────────────────────────────────────────────────────────────

fn bytes_completed(states: &[ChunkState]) -> u64 {
    states
        .iter()
        .map(|c| {
            if c.done {
                c.size
            } else {
                c.received.min(c.size)
            }
        })
        .sum()
}

async fn sync_total_progress(
    total_bar: &ProgressTracker,
    chunk_states: &Arc<Mutex<Vec<ChunkState>>>,
    total_size: u64,
) {
    let pos = {
        let states = chunk_states.lock().await;
        bytes_completed(&states)
    };
    total_bar.set_position(pos.min(total_size));
}

async fn save_progress(
    chunk_states: &Arc<Mutex<Vec<ChunkState>>>,
    chunk_index: u64,
    received: u64,
    partial: &Path,
    file_checksum: &str,
) -> anyhow::Result<()> {
    let mut states = chunk_states.lock().await;
    states[chunk_index as usize].received = received;
    save_chunk_states(partial, file_checksum, &states).await
}

async fn load_or_create_chunk_states(
    partial: &Path,
    meta: &TransferMeta,
) -> anyhow::Result<Vec<ChunkState>> {
    let state_file = partial.with_extension("punch_state");

    match open_regular_no_follow(&state_file, true, false, false).await {
        Ok(file) => {
            anyhow::ensure!(
                file.metadata().await?.len() <= MAX_RESUME_MANIFEST_BYTES,
                "resume manifest is too large"
            );
            let mut file = file.take(MAX_RESUME_MANIFEST_BYTES + 1);
            let mut content = String::new();
            file.read_to_string(&mut content).await?;
            anyhow::ensure!(
                content.len() as u64 <= MAX_RESUME_MANIFEST_BYTES,
                "resume manifest is too large"
            );
            if let Ok(manifest) = serde_json::from_str::<ResumeManifest>(&content) {
                let states = manifest.chunks;
                if manifest.version == 1
                    && manifest.file_checksum == meta.file_checksum
                    && valid_chunk_states(&states, meta)
                {
                    let done_count = states.iter().filter(|c| c.done).count();
                    if done_count > 0 {
                        tracing::debug!(
                            "  Resuming: {}/{} chunks already verified",
                            done_count,
                            states.len()
                        );
                    }
                    return Ok(states);
                }
            }
        }
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) => {}
        Err(error) => return Err(error),
    }

    Ok((0..meta.chunk_count)
        .map(|i| {
            let offset = i * meta.chunk_size;
            let size = meta.chunk_size.min(meta.total_size - offset);
            ChunkState {
                index: i,
                offset,
                size,
                received: 0,
                checksum: String::new(),
                done: false,
            }
        })
        .collect())
}

fn valid_chunk_states(states: &[ChunkState], meta: &TransferMeta) -> bool {
    states.len() == meta.chunk_count as usize
        && states.iter().enumerate().all(|(index, state)| {
            let index = index as u64;
            let offset = index.saturating_mul(meta.chunk_size);
            let size = meta.chunk_size.min(meta.total_size.saturating_sub(offset));
            state.index == index
                && state.offset == offset
                && state.size == size
                && state.received <= size
                && (!state.done || state.received == size)
                && (state.checksum.is_empty()
                    || (state.checksum.len() == 64
                        && state.checksum.bytes().all(|byte| byte.is_ascii_hexdigit())))
        })
}

async fn save_chunk_states(
    partial: &Path,
    file_checksum: &str,
    states: &[ChunkState],
) -> anyhow::Result<()> {
    let state_file = partial.with_extension("punch_state");
    let manifest = ResumeManifest {
        version: 1,
        file_checksum: file_checksum.to_string(),
        chunks: states.to_vec(),
    };
    let mut file = open_regular_no_follow(&state_file, false, true, true).await?;
    file.set_len(0).await?;
    file.write_all(serde_json::to_string(&manifest)?.as_bytes())
        .await?;
    file.sync_all().await?;
    Ok(())
}

async fn finalize_received_file(
    partial: &Path,
    destination: &Path,
    expected_checksum: &str,
) -> anyhow::Result<()> {
    tokio::fs::hard_link(partial, destination)
        .await
        .context("destination file already exists or cannot be created safely")?;
    let destination_file = open_regular_no_follow(destination, true, false, false).await;
    let verified = match destination_file {
        Ok(file) => checksum_handle(&file).await? == expected_checksum,
        Err(_) => false,
    };
    if !verified {
        let _ = tokio::fs::remove_file(destination).await;
        anyhow::bail!("receive work file changed before finalization");
    }
    tokio::fs::remove_file(partial).await?;
    Ok(())
}

async fn ensure_regular_or_absent(path: &Path) -> anyhow::Result<()> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(metadata) => anyhow::ensure!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "receive work path is not a regular file"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

/// Open the final path component without following a symlink/reparse point.
/// Creation is exclusive first, so an attacker cannot substitute a link between
/// an existence check and creation. Existing files are validated through the
/// returned handle rather than through a separate pathname lookup.
async fn open_regular_no_follow(
    path: &Path,
    read: bool,
    write: bool,
    create_if_missing: bool,
) -> anyhow::Result<tokio::fs::File> {
    let path = path.to_path_buf();
    let file = tokio::task::spawn_blocking(move || -> std::io::Result<std::fs::File> {
        fn options(read: bool, write: bool) -> std::fs::OpenOptions {
            let mut options = std::fs::OpenOptions::new();
            options.read(read).write(write);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
                options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
            }
            options
        }

        let file = if create_if_missing {
            match options(read, write).create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    options(read, write).open(&path)?
                }
                Err(error) => return Err(error),
            }
        } else {
            options(read, write).open(&path)?
        };
        let metadata = file.metadata()?;
        let unsafe_file_type = !metadata.is_file() || metadata.file_type().is_symlink();
        #[cfg(windows)]
        let unsafe_file_type = {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
            unsafe_file_type || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        };
        if unsafe_file_type {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "path is not a regular non-link file",
            ));
        }
        Ok(file)
    })
    .await
    .context("secure file open task failed")??;
    Ok(tokio::fs::File::from_std(file))
}

#[cfg(test)]
async fn checksum_file(path: &Path) -> anyhow::Result<String> {
    let file = open_regular_no_follow(path, true, false, false).await?;
    checksum_handle(&file).await
}

async fn checksum_handle(file: &tokio::fs::File) -> anyhow::Result<String> {
    let file = file.try_clone().await?.into_std().await;
    checksum_range_handle(&file, 0, file.metadata()?.len()).await
}

async fn checksum_range_handle(
    file: &std::fs::File,
    start: u64,
    end: u64,
) -> anyhow::Result<String> {
    let mut offset = start;
    let mut hasher = Sha256::new();
    while offset < end {
        let count = ((end - offset) as usize).min(IO_COPY_BUFFER);
        let data = read_at(file, offset, count).await?;
        hasher.update(&data);
        offset += count as u64;
    }
    Ok(format!("{:x}", hasher.finalize()))
}

// File::try_clone shares the file cursor. Every parallel operation must supply
// its own offset, including checksums of completed chunks during resume.
async fn read_at(file: &std::fs::File, offset: u64, count: usize) -> anyhow::Result<Vec<u8>> {
    let file = file.try_clone()?;
    Ok(
        tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
            let mut data = vec![0u8; count];
            let mut done = 0;
            while done < count {
                #[cfg(unix)]
                let size = {
                    use std::os::unix::fs::FileExt;
                    file.read_at(&mut data[done..], offset + done as u64)?
                };
                #[cfg(windows)]
                let size = {
                    use std::os::windows::fs::FileExt;
                    file.seek_read(&mut data[done..], offset + done as u64)?
                };
                if size == 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                done += size;
            }
            Ok(data)
        })
        .await??,
    )
}

async fn write_at(file: &std::fs::File, offset: u64, data: &[u8]) -> anyhow::Result<()> {
    let file = file.try_clone()?;
    let data = data.to_vec();
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let mut done = 0;
        while done < data.len() {
            #[cfg(unix)]
            let size = {
                use std::os::unix::fs::FileExt;
                file.write_at(&data[done..], offset + done as u64)?
            };
            #[cfg(windows)]
            let size = {
                use std::os::windows::fs::FileExt;
                file.seek_write(&data[done..], offset + done as u64)?
            };
            if size == 0 {
                return Err(std::io::ErrorKind::WriteZero.into());
            }
            done += size;
        }
        Ok(())
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    #[tokio::test]
    async fn oversized_resume_manifest_is_rejected_before_parsing() {
        let directory =
            std::env::temp_dir().join(format!("punch-manifest-limit-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&directory).await.unwrap();
        let partial = directory.join("work.punch_partial");
        let state =
            open_regular_no_follow(&partial.with_extension("punch_state"), false, true, true)
                .await
                .unwrap();
        state.set_len(MAX_RESUME_MANIFEST_BYTES + 1).await.unwrap();
        drop(state);
        assert!(load_or_create_chunk_states(&partial, &valid_meta())
            .await
            .unwrap_err()
            .to_string()
            .contains("too large"));
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    #[tokio::test]
    async fn parallel_positional_io_keeps_disjoint_chunks_intact() {
        let directory =
            std::env::temp_dir().join(format!("punch-positional-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&directory).await.unwrap();
        let file = open_regular_no_follow(&directory.join("work"), true, true, true)
            .await
            .unwrap();
        file.set_len(8 * IO_COPY_BUFFER as u64).await.unwrap();
        let file = Arc::new(file.into_std().await);
        let mut tasks = Vec::new();
        for index in 0..8u64 {
            let file = file.clone();
            tasks.push(tokio::spawn(async move {
                let payload = vec![index as u8; IO_COPY_BUFFER];
                let offset = index * IO_COPY_BUFFER as u64;
                for _ in 0..4 {
                    write_at(&file, offset, &payload).await.unwrap();
                    assert_eq!(
                        read_at(&file, offset, payload.len()).await.unwrap(),
                        payload
                    );
                }
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        drop(file);
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    #[tokio::test]
    async fn parallel_transfer_and_fully_received_chunk_resume_offline() {
        use iroh::RelayMode;
        let directory =
            std::env::temp_dir().join(format!("punch-parallel-{}", uuid::Uuid::new_v4()));
        let destination = directory.join("destination");
        tokio::fs::create_dir_all(&destination).await.unwrap();
        let payload: Vec<u8> = (0..9 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        let source = directory.join("source.bin");
        tokio::fs::write(&source, &payload).await.unwrap();
        let sender = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let receiver = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let meta = TransferMeta {
            filename: "received.bin".into(),
            total_size: payload.len() as u64,
            chunk_count: 9,
            chunk_size: chunk_size_for(payload.len() as u64),
            file_checksum: format!("{:x}", Sha256::digest(&payload)),
            node_addr: serde_json::to_string(&sender.watch_addr().get()).unwrap(),
            parallel_streams: 8,
        };
        let partial = destination.join("received.bin.punch_partial");
        let mut states = load_or_create_chunk_states(&partial, &meta).await.unwrap();
        // Entire first chunk arrived but completion/ACK state was lost.
        states[0].received = states[0].size;
        // A different chunk was verified before its ACK was lost. Both forms
        // must remain idempotent when the transfer restarts.
        states[2].received = states[2].size;
        states[2].done = true;
        states[2].checksum = format!(
            "{:x}",
            Sha256::digest(&payload[2 * meta.chunk_size as usize..3 * meta.chunk_size as usize])
        );
        tokio::fs::write(&partial, &payload[..3 * meta.chunk_size as usize])
            .await
            .unwrap();
        save_chunk_states(&partial, &meta.file_checksum, &states)
            .await
            .unwrap();
        let send_meta = meta.clone();
        let sending = tokio::spawn(async move { run_sender(&source, sender, &send_meta).await });
        let path = tokio::time::timeout(
            Duration::from_secs(30),
            run_receiver_inner(
                &meta,
                &destination,
                OperationContext::default(),
                Some(receiver),
            ),
        )
        .await
        .expect("parallel/resume transfer stalled")
        .unwrap();
        assert_eq!(tokio::fs::read(path).await.unwrap(), payload);
        tokio::time::timeout(Duration::from_secs(5), sending)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(!partial.exists());
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    fn valid_meta() -> TransferMeta {
        TransferMeta {
            filename: "report.txt".into(),
            total_size: 5,
            chunk_count: 1,
            chunk_size: chunk_size_for(5),
            file_checksum: "a".repeat(64),
            node_addr: "{}".into(),
            parallel_streams: PARALLEL_STREAMS,
        }
    }

    #[test]
    fn transfer_metadata_accepts_sender_shape() {
        assert!(valid_meta().validate().is_ok());
    }

    #[test]
    fn transfer_metadata_rejects_traversal_overwrite_and_resource_shapes() {
        for filename in [
            "",
            ".",
            "..",
            "../secret",
            "a/b",
            "a\\b",
            "C:secret",
            "bad\nname",
            "NUL",
            "con.txt",
            "LPT1.txt",
            "COM¹",
            "report.",
            "report ",
        ] {
            let mut meta = valid_meta();
            meta.filename = filename.into();
            assert!(meta.validate().is_err(), "accepted {filename:?}");
        }
        let mut meta = valid_meta();
        meta.file_checksum = "short".into();
        assert!(meta.validate().is_err());
        let mut meta = valid_meta();
        meta.chunk_count = u64::MAX;
        assert!(meta.validate().is_err());
        let mut meta = valid_meta();
        meta.parallel_streams = MAX_TRANSFER_STREAMS + 1;
        assert!(meta.validate().is_err());
        let mut meta = valid_meta();
        meta.total_size = MAX_TRANSFER_SIZE + 1;
        assert!(meta.validate().is_err());
    }

    #[test]
    fn resume_state_must_match_validated_geometry() {
        let meta = valid_meta();
        let good = vec![ChunkState {
            index: 0,
            offset: 0,
            size: 5,
            received: 5,
            checksum: "b".repeat(64),
            done: true,
        }];
        assert!(valid_chunk_states(&good, &meta));
        let mut bad = good;
        bad[0].received = 6;
        assert!(!valid_chunk_states(&bad, &meta));
    }

    #[tokio::test]
    async fn resume_manifest_is_bound_to_the_expected_file_checksum() {
        let directory =
            std::env::temp_dir().join(format!("punch-resume-id-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&directory).await.unwrap();
        let partial = directory.join("file.punch_partial");
        let meta = valid_meta();
        let states = vec![ChunkState {
            index: 0,
            offset: 0,
            size: 5,
            received: 5,
            checksum: "b".repeat(64),
            done: true,
        }];
        save_chunk_states(&partial, &meta.file_checksum, &states)
            .await
            .unwrap();
        let mut different_transfer = meta;
        different_transfer.file_checksum = "c".repeat(64);
        let loaded = load_or_create_chunk_states(&partial, &different_transfer)
            .await
            .unwrap();
        assert_eq!(loaded[0].received, 0);
        assert!(!loaded[0].done);
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    #[tokio::test]
    async fn finalization_never_overwrites_and_cleans_partial_on_success() {
        let directory =
            std::env::temp_dir().join(format!("punch-finalize-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&directory).await.unwrap();
        let partial = directory.join("file.punch_partial");
        let destination = directory.join("file");
        tokio::fs::write(&partial, b"new").await.unwrap();
        tokio::fs::write(&destination, b"existing").await.unwrap();
        let expected = format!("{:x}", Sha256::digest(b"new"));
        assert!(finalize_received_file(&partial, &destination, &expected)
            .await
            .is_err());
        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"existing");
        assert!(partial.exists());

        tokio::fs::remove_file(&destination).await.unwrap();
        finalize_received_file(&partial, &destination, &expected)
            .await
            .unwrap();
        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"new");
        assert!(!partial.exists());
        tokio::fs::remove_dir_all(&directory).await.unwrap();
    }

    #[tokio::test]
    async fn secure_open_rejects_symlink_substitution() {
        let directory = std::env::temp_dir().join(format!("punch-link-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&directory).await.unwrap();
        let target = directory.join("target");
        let link = directory.join("work");
        tokio::fs::write(&target, b"do not overwrite")
            .await
            .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(&target, &link).is_err() {
            tokio::fs::remove_dir_all(directory).await.unwrap();
            return;
        }
        assert!(open_regular_no_follow(&link, false, true, true)
            .await
            .is_err());
        assert_eq!(tokio::fs::read(&target).await.unwrap(), b"do not overwrite");
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    #[tokio::test]
    async fn interrupted_transfer_resumes_offline_and_preserves_integrity() {
        use iroh::RelayMode;

        let directory =
            std::env::temp_dir().join(format!("punch-offline-transfer-{}", uuid::Uuid::new_v4()));
        let destination = directory.join("destination");
        tokio::fs::create_dir_all(&destination).await.unwrap();
        let source_path = directory.join("source.bin");
        let payload: Vec<u8> = (0..3_000_000).map(|index| (index % 251) as u8).collect();
        tokio::fs::write(&source_path, &payload).await.unwrap();

        let sender = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let receiver = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let addr = sender.watch_addr().get();
        assert!(addr.relay_urls().next().is_none());
        assert!(addr.ip_addrs().all(|address| address.ip().is_loopback()));

        let checksum = checksum_file(&source_path).await.unwrap();
        let meta = TransferMeta {
            filename: "received.bin".into(),
            total_size: payload.len() as u64,
            chunk_count: (payload.len() as u64).div_ceil(chunk_size_for(payload.len() as u64)),
            chunk_size: chunk_size_for(payload.len() as u64),
            file_checksum: checksum.clone(),
            node_addr: serde_json::to_string(&addr).unwrap(),
            parallel_streams: 1,
        };
        let partial = destination.join("received.bin.punch_partial");
        let first_context = OperationContext::default();
        let mut first_events = first_context.subscribe();
        let send_path = source_path.clone();
        let send_meta = meta.clone();
        let sender_control = sender.clone();
        let sender_task =
            tokio::spawn(async move { run_sender(&send_path, sender, &send_meta).await });
        let first_meta = meta.clone();
        let first_destination = destination.clone();
        let first_context_task = first_context.clone();
        let receiver_control = receiver.clone();
        let receiver_task = tokio::spawn(async move {
            run_receiver_inner(
                &first_meta,
                &first_destination,
                first_context_task,
                Some(receiver),
            )
            .await
        });
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(SessionEvent::TransferProgress(progress)) = first_events.recv().await {
                    if progress.transferred >= 1_500_000 {
                        break;
                    }
                }
            }
        })
        .await
        .expect("first transfer did not make resumable progress");
        first_context.cancellation_token().cancel();
        receiver_control.close().await;
        sender_control.close().await;
        receiver_task.abort();
        sender_task.abort();
        let persisted = load_or_create_chunk_states(&partial, &meta).await.unwrap();
        assert!(bytes_completed(&persisted) > 0);
        assert!(bytes_completed(&persisted) < meta.total_size);
        assert!(persisted[0].done);
        let mut corrupted = open_regular_no_follow(&partial, false, true, false)
            .await
            .unwrap();
        corrupted.seek(std::io::SeekFrom::Start(0)).await.unwrap();
        corrupted.write_all(b"X").await.unwrap();
        corrupted.sync_all().await.unwrap();
        drop(corrupted);

        let sender = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let receiver = Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![PUNCH_TRANSFER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let mut resumed_meta = meta.clone();
        resumed_meta.node_addr = serde_json::to_string(&sender.watch_addr().get()).unwrap();
        let send_path = source_path.clone();
        let send_meta = resumed_meta.clone();
        let sender_task =
            tokio::spawn(async move { run_sender(&send_path, sender, &send_meta).await });
        let received = tokio::time::timeout(
            Duration::from_secs(15),
            run_receiver_inner(
                &resumed_meta,
                &destination,
                OperationContext::default(),
                Some(receiver),
            ),
        )
        .await
        .expect("offline transfer timed out")
        .unwrap();
        tokio::time::timeout(Duration::from_secs(5), sender_task)
            .await
            .expect("resumed sender did not terminate")
            .unwrap()
            .unwrap();

        assert_eq!(tokio::fs::read(received).await.unwrap(), payload);
        assert!(!partial.exists());
        assert!(!partial.with_extension("punch_state").exists());
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }
}
