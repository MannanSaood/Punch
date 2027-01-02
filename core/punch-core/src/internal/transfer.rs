//! Chunked, parallel and resumable transfer of files between two devices.
//!
//! The sender offers a list of files. The receiver opens streams and asks for
//! chunks of them, so it alone decides what to fetch, retry or skip. The sender
//! counts a transfer as delivered only after the receiver has verified
//! everything it wanted and said so.
//!
//! Every stream starts with the number of its file. The receiver's first stream
//! has [`CONTROL`] there and says how much it wants, and later that it has it.
//!
//! An item of the list can also be a whole folder. Then the number of a file in
//! it follows, or [`LIST`] for the list of all of them. See [`super::folder`].

use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::Context;

use futures_util::{FutureExt, StreamExt, TryStreamExt};
use iroh::endpoint::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(test)]
use tokio::io::AsyncSeekExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Mutex, Notify};

use super::folder::{self, Folder, FolderEntry, FolderFile, FolderList, FolderMeta, MAX_FOLDERS};
use super::hash;
use super::peer::{
    check_uses, Hosting, Joined, Patience, Purpose, CLOSE_DECLINED, CLOSE_DONE, CLOSE_FAILED,
};
use super::safety::{self, RiskLevel};
use crate::code::PairingCode;
use crate::{Failure, FailureKind, OperationContext, SessionEvent, TransferProgress};

#[derive(Clone)]
struct ProgressTracker {
    total: Arc<AtomicU64>,
    emit: Arc<AtomicBool>,
    context: OperationContext,
    /// What the files before the current one add to every position.
    before: u64,
}

impl ProgressTracker {
    fn new(total: u64) -> Self {
        Self {
            total: Arc::new(AtomicU64::new(total)),
            emit: Arc::new(AtomicBool::new(false)),
            context: OperationContext::default(),
            before: 0,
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
                    transferred: self.before + transferred,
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
pub const RETRY_ATTEMPTS: u32 = 5;
pub const RETRY_DELAY: Duration = Duration::from_secs(3);
/// How often the receiver notes on disk how far it is. What arrived after the
/// last note is fetched again if the program or the system crashes.
const SAVE_INTERVAL: Duration = Duration::from_secs(1);

/// Read/write buffer per copy loop (larger = fewer syscalls; ~256KiB is a good QUIC sweet spot).
pub const IO_COPY_BUFFER: usize = 256 * 1024;
pub const MAX_TRANSFER_SIZE: u64 = 1024 * 1024 * 1024 * 1024;
pub const MAX_TRANSFER_STREAMS: u64 = 32;
pub const MAX_TRANSFER_CHUNKS: u64 = 1_000_000;
const MAX_RESUME_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

/// More would not fit in an invitation.
pub const MAX_FILES: usize = 100;

/// In place of a file's number, on the stream that is about all of them.
const CONTROL: u32 = u32::MAX;
/// Sent on that stream once every file is complete and verified.
const TRANSFER_COMPLETE: u64 = u64::MAX;
/// In place of the number of a file in a folder.
const LIST: u32 = u32::MAX;
/// Files of a folder up to this size are fetched whole, many at a time.
const SMALL_FILE: u64 = 1024 * 1024;
const PARALLEL_FILES: usize = 32;
/// Files of a folder, and parts of a file, that are read at the same time.
const PARALLEL_READS: usize = 4;
const MAX_SERVED_STREAMS: usize = 2 * MAX_TRANSFER_STREAMS as usize;
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(5);
/// Smaller ones are through a relay before a direct path would be found.
const LARGE_FILE: u64 = 4 * 1024 * 1024;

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
    pub parallel_streams: u64,
    /// This is a whole folder: `total_size` is that of all its files, and
    /// `file_checksum` is that of their list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderMeta>,
}

/// What travels in an invitation. The rest follows from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileOffer {
    name: String,
    size: u64,
    sha512: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<FolderMeta>,
}

pub(crate) fn offer(files: &[TransferMeta]) -> Vec<FileOffer> {
    let offer = |meta: &TransferMeta| FileOffer {
        name: meta.filename.clone(),
        size: meta.total_size,
        sha512: meta.file_checksum.clone(),
        folder: meta.folder.clone(),
    };
    files.iter().map(offer).collect()
}

/// Check everything another device says about its files.
pub(crate) fn check_offer(offers: Vec<FileOffer>) -> anyhow::Result<Vec<TransferMeta>> {
    anyhow::ensure!(
        (1..=MAX_FILES).contains(&offers.len()),
        "the other device offered an invalid number of files"
    );
    let folders = offers.iter().filter(|offer| offer.folder.is_some());
    anyhow::ensure!(
        folders.count() <= MAX_FOLDERS,
        "the other device offered too many folders"
    );
    let metas = offers.into_iter().map(|offer| {
        let mut meta = TransferMeta::new(offer.name, offer.size, offer.sha512);
        meta.folder = offer.folder;
        meta.validate().map(|()| meta)
    });
    metas.collect()
}

/// What to do about a file whose name is taken already.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnConflict {
    #[default]
    Refuse,
    /// Save the new one as `name (2).ext`.
    KeepBoth,
}

impl TransferMeta {
    pub(crate) fn new(filename: String, total_size: u64, file_checksum: String) -> Self {
        let chunk_size = chunk_size_for(total_size);
        Self {
            filename,
            total_size,
            chunk_count: total_size.div_ceil(chunk_size).max(1),
            chunk_size,
            file_checksum,
            parallel_streams: PARALLEL_STREAMS,
            folder: None,
        }
    }

    /// Of a folder, that of its riskiest file.
    pub fn risk(&self) -> RiskLevel {
        let Some(folder) = &self.folder else {
            return safety::classify(&self.filename);
        };
        safety::classify_folder(&self.filename).max(folder.risk())
    }

    /// Only pictures, sound, video and plain text. See [`safety::is_plain`].
    pub fn is_plain(&self) -> bool {
        match &self.folder {
            None => !self.filename.contains('/') && safety::is_plain(&self.filename),
            Some(folder) => safety::is_plain_folder(&self.filename) && folder.is_plain(),
        }
    }

    /// Validate all peer-controlled transfer metadata before consent or allocation.
    pub fn validate(&self) -> anyhow::Result<()> {
        match &self.folder {
            None => validate_portable_filename(&self.filename)?,
            Some(about) => {
                folder::check_folder_name(&self.filename)?;
                about.validate()?;
            }
        }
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
            self.file_checksum.len() == hash::LENGTH
                && self
                    .file_checksum
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit()),
            "invalid checksum"
        );
        Ok(())
    }
}

/// The ending of files that Punch would continue or delete.
pub(crate) fn is_punchs_own(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    let own = [
        ".punch_partial",
        ".punch_state",
        ".punch_tmp",
        ".punch_done",
    ];
    own.iter().any(|ending| lower.ends_with(ending))
}

pub(crate) fn validate_portable_filename(filename: &str) -> anyhow::Result<()> {
    let stem = filename
        .split('.')
        .next()
        .unwrap_or("")
        // Older versions of Windows also mean the device with `NUL .txt`.
        .trim_end_matches(' ')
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
    anyhow::ensure!(!is_punchs_own(filename), "filename is used by Punch itself");
    let invalid_char = filename.chars().any(|ch| {
        ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    });
    anyhow::ensure!(
        !filename.chars().any(super::safety::changes_direction),
        "filename contains characters that hide its real type"
    );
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

/// The first version had other checksums.
const MANIFEST: u8 = 2;

#[derive(Debug, Serialize, Deserialize)]
struct ResumeManifest {
    version: u8,
    file_checksum: String,
    chunks: Vec<ChunkState>,
}

// ─── SENDER ──────────────────────────────────────────────────────────────────

/// A file to send, already open, or a folder. A phone's apps get files without
/// a path.
#[derive(Debug)]
pub struct Source(Kind);

#[derive(Debug)]
enum Kind {
    File(String, tokio::fs::File),
    Folder(Folder),
}

impl Source {
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        if tokio::fs::metadata(path).await.is_ok_and(|it| it.is_dir()) {
            return Ok(Self::folder(Folder::scan(path.to_path_buf()).await?));
        }
        let name = path.file_name().context("Invalid filename")?;
        let file = open_regular_no_follow(path, true, false, false)
            .await
            .with_context(|| format!("Could not open: {}", path.display()))?;
        Ok(Self(Kind::File(name.to_string_lossy().to_string(), file)))
    }

    /// `file` must be a real file, which can be read at any position.
    pub fn new(name: impl Into<String>, file: std::fs::File) -> Self {
        Self(Kind::File(name.into(), tokio::fs::File::from_std(file)))
    }

    pub fn folder(folder: Folder) -> Self {
        Self(Kind::Folder(folder))
    }

    /// Links and other things in a folder that are not sent.
    pub fn left_out(&self) -> u32 {
        match &self.0 {
            Kind::File(..) => 0,
            Kind::Folder(folder) => folder.left_out(),
        }
    }
}

/// Something that was offered.
struct Offered {
    meta: TransferMeta,
    content: Content,
}

/// Every file is checked again when it is first asked for.
#[derive(Clone)]
enum Content {
    File(Arc<std::fs::File>),
    Folder(Arc<OfferedFolder>),
}

struct OfferedFolder {
    source: Folder,
    list: FolderList,
    /// The list as it is sent, so that it always has the same hash.
    bytes: Vec<u8>,
}

/// The files of one offer, each of them read once to describe it.
pub(crate) struct Outgoing(Vec<Offered>);

/// Files that were read once to describe them, and can go to several devices.
#[derive(Clone)]
pub struct Prepared(pub(crate) Arc<Outgoing>);

impl Prepared {
    pub async fn new(sources: Vec<Source>, context: &OperationContext) -> anyhow::Result<Self> {
        let files = Outgoing::describe(sources, context).await?;
        Ok(Self(Arc::new(files)))
    }
}

/// Read all files of a folder once.
async fn describe_folder(
    source: Folder,
    context: &OperationContext,
) -> anyhow::Result<(TransferMeta, OfferedFolder)> {
    let read = async |file: FolderFile| {
        let failed = || format!("Could not read: {}", file.path);
        let opening = file.open;
        let reading = async {
            let opened = tokio::task::spawn_blocking(move || opening()).await??;
            let size = opened.metadata()?.len();
            let sha512 = checksum_of(&Arc::new(opened), size).await?;
            anyhow::Ok((size, sha512))
        };
        let (size, sha512) = reading.await.with_context(failed)?;
        anyhow::Ok(FolderEntry {
            path: file.path,
            size,
            sha512,
        })
    };
    let reading = futures_util::stream::iter(source.files().to_vec())
        .map(read)
        .buffered(PARALLEL_READS);
    let files: Vec<_> = context.cancellable(reading.try_collect()).await?;
    let list = FolderList {
        files,
        empty: source.empty().to_vec(),
    };
    let bytes = serde_json::to_vec(&list)?;
    let size = list
        .files
        .iter()
        .try_fold(0u64, |sum, it| sum.checked_add(it.size));
    let hash = hash::of(&bytes);
    let size = size.context("the folder is too large")?;
    let mut meta = TransferMeta::new(source.name().into(), size, hash);
    meta.folder = Some(list.describe());
    // What every receiver would refuse is better said here.
    meta.validate()
        .and_then(|()| FolderList::read(&bytes, &meta).map(drop))
        .with_context(|| format!("cannot send {:?}", meta.filename))?;
    let offered = OfferedFolder {
        source,
        list,
        bytes,
    };
    Ok((meta, offered))
}

impl Outgoing {
    pub async fn describe(
        sources: Vec<Source>,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (1..=MAX_FILES).contains(&sources.len()),
            "1 to {MAX_FILES} files can be sent at once"
        );
        let folders = sources.iter().filter(|it| matches!(it.0, Kind::Folder(_)));
        anyhow::ensure!(
            folders.count() <= MAX_FOLDERS,
            "at most {MAX_FOLDERS} folders can be sent at once"
        );
        let mut files = Vec::new();
        for source in sources {
            let (name, file) = match source.0 {
                Kind::File(name, file) => (name, file),
                Kind::Folder(folder) => {
                    let (meta, folder) = describe_folder(folder, context).await?;
                    let content = Content::Folder(Arc::new(folder));
                    files.push(Offered { meta, content });
                    continue;
                }
            };
            let size = file.metadata().await?.len();
            let mut meta = TransferMeta::new(name, size, "0".repeat(hash::LENGTH));
            // Every receiver would refuse a bad name, so say so before hashing.
            meta.validate()
                .with_context(|| format!("cannot send {:?}", meta.filename))?;
            let file = Arc::new(file.into_std().await);
            meta.file_checksum = context.cancellable(checksum_of(&file, size)).await?;
            let content = Content::File(file);
            files.push(Offered { meta, content });
        }
        Ok(Self(files))
    }

    pub fn metas(&self) -> Vec<TransferMeta> {
        self.0.iter().map(|file| file.meta.clone()).collect()
    }

    pub fn total_size(&self) -> u64 {
        self.0.iter().map(|file| file.meta.total_size).sum()
    }

    pub fn patience(&self) -> Patience {
        match self.total_size() {
            LARGE_FILE.. => Patience::Some,
            _ => Patience::None,
        }
    }
}

/// The sending side, once its code is ready to share.
pub struct FileSender {
    hosting: Hosting,
    files: Outgoing,
    metas: Vec<TransferMeta>,
    context: OperationContext,
}

impl FileSender {
    pub async fn open(
        server: &str,
        path: &Path,
        context: OperationContext,
    ) -> anyhow::Result<Self> {
        Self::open_all(server, vec![Source::open(path).await?], context).await
    }

    /// Offer several files with one code.
    pub async fn open_all(
        server: &str,
        sources: Vec<Source>,
        context: OperationContext,
    ) -> anyhow::Result<Self> {
        let files = Outgoing::describe(sources, &context).await?;
        Ok(Self {
            hosting: Hosting::open(server, Purpose::File, &context).await?,
            metas: files.metas(),
            files,
            context,
        })
    }

    pub fn code(&self) -> &PairingCode {
        self.hosting.code()
    }

    /// The files on offer. There is at least one.
    pub fn files(&self) -> &[TransferMeta] {
        &self.metas
    }

    /// Serve the files until `copies` receivers have all they want. A transfer
    /// that breaks off does not count, so its receiver can resume with the same
    /// code.
    pub async fn send(mut self, copies: u32) -> anyhow::Result<()> {
        check_uses(copies)?;
        let result = self.serve(copies).await;
        self.hosting.close().await;
        result
    }

    async fn serve(&mut self, copies: u32) -> anyhow::Result<()> {
        let offer = offer(&self.metas);
        let mut remaining = copies;
        while remaining > 0 {
            let connection = self
                .hosting
                .next(&offer, self.files.patience(), &self.context)
                .await?;
            let serving = serve_files(&self.files, &connection, &self.context);
            match self.hosting.while_hosting(serving).await? {
                Delivery::Delivered => remaining -= 1,
                Delivery::Declined if copies == 1 => {
                    anyhow::bail!(Failure::new(
                        FailureKind::Declined,
                        "the receiver declined the file"
                    ))
                }
                Delivery::Declined => self.warn("A receiver declined the file."),
                Delivery::Interrupted => {
                    self.context.emit(SessionEvent::State {
                        state: "connection_lost".into(),
                    });
                    self.warn(
                        "The connection was lost. The code still works: the receiver can run \
                         the same command again to continue where it stopped.",
                    );
                }
            }
        }
        Ok(())
    }

    fn warn(&self, message: &str) {
        self.context.emit(SessionEvent::Warning {
            message: message.into(),
        });
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Delivered,
    Declined,
    Interrupted,
}

#[derive(Debug, PartialEq, Eq)]
enum StreamEnd {
    Ended,
    TransferComplete,
    /// This file is not what was offered.
    Changed(String),
}

/// Answer one receiver's requests until it has the files or goes away.
pub(crate) async fn serve_files(
    files: &Outgoing,
    conn: &Connection,
    context: &OperationContext,
) -> anyhow::Result<Delivery> {
    let result = serve_requests(files, conn, context).await;
    match &result {
        Ok(_) => conn.close(CLOSE_DONE.into(), b"done"),
        Err(_) => conn.close(CLOSE_FAILED.into(), b"sender failed"),
    }
    result
}

struct ServedItem {
    offered: Offered,
    states: Vec<FileState>,
}

/// What the streams that send the same file share.
#[derive(Default)]
struct FileState {
    /// How it looked when it was last found to be what was offered.
    intact: Mutex<Option<Stamp>>,
    /// A file of a folder, while a stream still has it open. Some apps of a phone
    /// make a new copy each time, which would have to be read again.
    open: Mutex<Weak<std::fs::File>>,
}

impl FileState {
    async fn open(&self, opener: folder::Opener) -> anyhow::Result<Arc<std::fs::File>> {
        let mut open = self.open.lock().await;
        if let Some(file) = open.upgrade() {
            return Ok(file);
        }
        let file = Arc::new(tokio::task::spawn_blocking(move || opener()).await??);
        *open = Arc::downgrade(&file);
        Ok(file)
    }
}

/// Changes when somebody replaces a file or writes to it: its volume and number,
/// its size and when it was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    place: (u64, u64),
    size: u64,
    changed: std::time::SystemTime,
    /// Of anything about it. Programs cannot set this one.
    #[cfg(unix)]
    touched: (i64, i64),
}

impl Stamp {
    fn of(file: &std::fs::File) -> std::io::Result<Self> {
        let about = file.metadata()?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            place: place_of(file)?,
            size: about.len(),
            changed: about.modified()?,
            #[cfg(unix)]
            touched: (about.ctime(), about.ctime_nsec()),
        })
    }
}

/// The volume and the number of a file, which no other file has.
fn place_of(file: &std::fs::File) -> std::io::Result<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let about = file.metadata()?;
        Ok((about.dev(), about.ino()))
    }
    #[cfg(windows)]
    {
        let about = information(file)?;
        let high = u64::from(about.nFileIndexHigh) << 32;
        let volume = about.dwVolumeSerialNumber.into();
        Ok((volume, high | u64::from(about.nFileIndexLow)))
    }
}

/// An open file to send, and what was offered.
struct Served<'a> {
    file: Arc<std::fs::File>,
    name: &'a str,
    size: u64,
    checksum: &'a str,
    seen: &'a Mutex<Option<Stamp>>,
}

impl Served<'_> {
    /// Whether this is still what was offered. It is read again if it looks
    /// different from the last time.
    async fn is_intact(&self) -> anyhow::Result<bool> {
        let mut seen = self.seen.lock().await;
        let now = Stamp::of(&self.file)?;
        if *seen == Some(now) {
            return Ok(true);
        }
        let intact = now.size == self.size
            && checksum_of(&self.file, self.size).await? == self.checksum
            && Stamp::of(&self.file)? == now;
        *seen = intact.then_some(now);
        Ok(intact)
    }
}

impl ServedItem {
    fn new(offered: &Offered) -> Self {
        let count = match &offered.content {
            Content::File(_) => 1,
            Content::Folder(folder) => folder.list.files.len(),
        };
        Self {
            offered: Offered {
                meta: offered.meta.clone(),
                content: offered.content.clone(),
            },
            states: std::iter::repeat_with(Default::default)
                .take(count)
                .collect(),
        }
    }
}

/// What the streams of one transfer share.
struct Serving {
    files: Vec<ServedItem>,
    progress: ProgressGroup,
    total_bar: ProgressTracker,
    bytes_sent: AtomicU64,
}

async fn serve_requests(
    files: &Outgoing,
    conn: &Connection,
    context: &OperationContext,
) -> anyhow::Result<Delivery> {
    let progress = ProgressGroup::with_context(context.clone());
    let total_bar = progress.add(ProgressTracker::new(files.total_size()));
    total_bar.set_prefix("Total");
    let serving = Arc::new(Serving {
        files: files.0.iter().map(ServedItem::new).collect(),
        progress,
        total_bar,
        bytes_sent: AtomicU64::new(0),
    });

    // Dropping the set, on any way out of here, stops its tasks.
    let mut streams = tokio::task::JoinSet::new();
    let cancellation = context.cancellation_token();
    loop {
        tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            accepted = conn.accept_bi(), if streams.len() < MAX_SERVED_STREAMS => match accepted {
                Ok((send, recv)) => {
                    streams.spawn(serve_stream(send, recv, Arc::clone(&serving)));
                }
                Err(iroh::endpoint::ConnectionError::ApplicationClosed(close))
                    if close.error_code == CLOSE_DECLINED.into() =>
                {
                    return Ok(Delivery::Declined);
                }
                Err(error) => {
                    tracing::debug!(%error, "receiver went away");
                    return Ok(Delivery::Interrupted);
                }
            },
            Some(ended) = streams.join_next() => match ended.context("Task panicked")? {
                Ok(StreamEnd::TransferComplete) => {
                    let bar = &serving.total_bar;
                    bar.set_position(bar.total.load(Ordering::Relaxed));
                    return Ok(Delivery::Delivered);
                }
                Ok(StreamEnd::Ended) => {}
                Ok(StreamEnd::Changed(name)) => {
                    anyhow::bail!("the file changed after it was offered: {name}")
                }
                // The receiver retries a broken stream, or gives up and closes.
                Err(error) => tracing::debug!(%error, "stream ended early"),
            },
        }
    }
}

/// Find out what a stream is for, and do that.
async fn serve_stream(
    mut send: iroh::endpoint::SendStream,
    mut recv: iroh::endpoint::RecvStream,
    serving: Arc<Serving>,
) -> anyhow::Result<StreamEnd> {
    let index = recv.read_u32().await?;
    if index == CONTROL {
        let wanted = recv.read_u64().await?;
        let offered = serving.total_bar.total.load(Ordering::Relaxed);
        serving.total_bar.set_length(wanted.min(offered));
        return Ok(match recv.read_u64().await {
            Ok(TRANSFER_COMPLETE) => StreamEnd::TransferComplete,
            _ => StreamEnd::Ended,
        });
    }
    const UNKNOWN: &str = "no such file was offered";
    let item = serving.files.get(index as usize).context(UNKNOWN)?;
    let meta = &item.offered.meta;
    let (number, name, size, checksum, file) = match &item.offered.content {
        Content::File(file) => (
            0,
            &meta.filename,
            meta.total_size,
            &meta.file_checksum,
            Some(Arc::clone(file)),
        ),
        Content::Folder(folder) => {
            let number = recv.read_u32().await?;
            if number == LIST {
                send.write_u32(folder.bytes.len() as u32).await?;
                send.write_all(&folder.bytes).await?;
                send.finish()?;
                return Ok(StreamEnd::Ended);
            }
            let number = number as usize;
            let entry = folder.list.files.get(number).context(UNKNOWN)?;
            let source = folder.source.files().get(number).context(UNKNOWN)?;
            // Only now: there can be more files than a program may have open.
            let file = item.states[number].open(Arc::clone(&source.open)).await;
            (number, &entry.path, entry.size, &entry.sha512, file.ok())
        }
    };
    let Some(file) = file else {
        return Ok(StreamEnd::Changed(name.clone()));
    };
    let source = Served {
        file,
        name,
        size,
        checksum,
        seen: &item.states[number].intact,
    };
    serve_chunk_stream(
        send,
        recv,
        source,
        serving.progress.add(ProgressTracker::new(0)),
        &serving.total_bar,
        &serving.bytes_sent,
    )
    .await
}

async fn serve_chunk_stream(
    mut send: iroh::endpoint::SendStream,
    mut recv: iroh::endpoint::RecvStream,
    served: Served<'_>,
    pb: ProgressTracker,
    total_bar: &ProgressTracker,
    bytes_sent: &AtomicU64,
) -> anyhow::Result<StreamEnd> {
    let (source, file_size) = (Arc::clone(&served.file), served.size);
    let changed = || Ok(StreamEnd::Changed(served.name.to_string()));
    if !matches!(served.is_intact().await, Ok(true)) {
        return changed();
    }
    let chunk_size = chunk_size_for(file_size);

    loop {
        let chunk_index = match pb.cancellable(async { Ok(recv.read_u64().await?) }).await {
            Ok(index) => index,
            Err(error) => {
                pb.check_cancelled()?;
                tracing::debug!(%error, "sender stream ended");
                return Ok(StreamEnd::Ended);
            }
        };
        if chunk_index == TRANSFER_COMPLETE {
            return Ok(StreamEnd::TransferComplete);
        }
        let resume_offset = pb.cancellable(async { Ok(recv.read_u64().await?) }).await?;

        // The other device decides how long it waits before it asks.
        if !matches!(served.is_intact().await, Ok(true)) {
            return changed();
        }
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

        // Always of the whole chunk, also if its start is there already.
        let mut part = hash_range(&source, chunk_start, resume_offset).await?;
        let mut sent = 0u64;
        while sent < remaining {
            let count = (remaining - sent).min(IO_COPY_BUFFER as u64) as usize;
            let (data, hashed) = read_hashed(&source, part, file_offset + sent, count).await?;
            part = hashed;
            // Somebody may write into it while it is sent.
            if !matches!(served.is_intact().await, Ok(true)) {
                return changed();
            }
            pb.cancellable(async { Ok(send.write_chunk(data.into()).await?) })
                .await?;
            sent += count as u64;
            pb.inc(count as u64);
            pb.check_cancelled()?;
            let total = bytes_sent.fetch_add(count as u64, Ordering::Relaxed) + count as u64;
            total_bar.set_position(total.min(total_bar.total.load(Ordering::Relaxed)));
        }
        let hash = part.finish();
        pb.cancellable(async { Ok(send.write_all(&hash).await?) })
            .await?;
        pb.finish_with_message(format!("chunk {} done", chunk_index));
    }
}

// ─── RECEIVER ────────────────────────────────────────────────────────────────

/// The receiving side: paired and told about the files, but not connected yet.
pub struct FileReceiver {
    joined: Joined<Vec<FileOffer>>,
    files: Vec<TransferMeta>,
    context: OperationContext,
}

impl FileReceiver {
    /// Whether accepting would continue something that was interrupted.
    pub fn resumes_in(&self, folder: &Path) -> bool {
        let mut files = self.files().iter();
        files.any(|meta| work_file(folder, meta, &[]).exists())
    }

    pub async fn open(server: &str, code: &str, context: OperationContext) -> anyhow::Result<Self> {
        Self::new(
            Joined::open(server, code, Purpose::File, &context).await?,
            context,
        )
    }

    pub(crate) fn new(
        mut joined: Joined<Vec<FileOffer>>,
        context: OperationContext,
    ) -> anyhow::Result<Self> {
        let files = check_offer(std::mem::take(&mut joined.details))?;
        Ok(Self {
            joined,
            files,
            context,
        })
    }

    /// The files on offer. There is at least one.
    pub fn files(&self) -> &[TransferMeta] {
        &self.files
    }

    /// The sending device's public key, for the local safety log.
    pub fn sender_id(&self) -> String {
        self.joined.peer_id()
    }

    /// Fetch every file, continuing an earlier attempt if there is one.
    pub async fn accept(self, dest_dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
        let all: Vec<_> = (0..self.files.len()).collect();
        self.accept_some(dest_dir, &all, OnConflict::Refuse).await
    }

    /// Fetch only these files, by their position in [`FileReceiver::files`].
    pub async fn accept_some(
        self,
        dest_dir: &Path,
        chosen: &[usize],
        conflict: OnConflict,
    ) -> anyhow::Result<Vec<PathBuf>> {
        let wanted = Wanted::new(&self.files, chosen, dest_dir, conflict)?;
        let connection = self.joined.connect(&self.context).await?;
        let result = fetch_files(&wanted, &connection, &self.context).await;
        self.joined.close().await;
        result
    }

    /// Tell the sender, so that it does not keep waiting.
    pub async fn decline(self) -> anyhow::Result<()> {
        self.joined.decline(&self.context).await
    }
}

/// What the receiver chose, and where it goes.
pub(crate) struct Wanted {
    files: Vec<(u32, TransferMeta)>,
    folder: PathBuf,
    conflict: OnConflict,
    /// The permanent key of the device they come from, if it is paired.
    sender: Vec<u8>,
    /// Nobody was asked, so nothing may come that needs a question.
    only_plain: bool,
}

impl Wanted {
    pub fn new(
        offered: &[TransferMeta],
        chosen: &[usize],
        folder: &Path,
        conflict: OnConflict,
    ) -> anyhow::Result<Self> {
        let mut chosen = chosen.to_vec();
        chosen.sort_unstable();
        chosen.dedup();
        anyhow::ensure!(!chosen.is_empty(), "no file was chosen");
        let files = chosen.into_iter().map(|index| {
            let meta = offered.get(index).context("no such file was offered")?;
            Ok((u32::try_from(index)?, meta.clone()))
        });
        Ok(Self {
            files: files.collect::<anyhow::Result<_>>()?,
            folder: folder.to_path_buf(),
            conflict,
            sender: vec![],
            only_plain: false,
        })
    }

    pub fn sent_by(mut self, key: &[u8; 32]) -> Self {
        self.sender = key.to_vec();
        self
    }

    pub fn unasked(mut self, unasked: bool) -> Self {
        self.only_plain = unasked;
        self
    }

    fn total_size(&self) -> u64 {
        self.files.iter().map(|(_, meta)| meta.total_size).sum()
    }
}

/// Where a file grows until it is complete. No other device, and no other file
/// with the same name, gets the same place.
fn work_file(folder: &Path, meta: &TransferMeta, sender: &[u8]) -> PathBuf {
    let mut hash = Sha256::new();
    hash.update(sender);
    hash.update(meta.file_checksum.to_ascii_lowercase());
    hash.update(&meta.filename);
    let hash = data_encoding::HEXLOWER.encode(&hash.finalize()[..16]);
    // The longest names would leave no room for the rest.
    let mut end = meta.filename.len().min(150);
    while !meta.filename.is_char_boundary(end) {
        end -= 1;
    }
    folder.join(format!("{}.{hash}.punch_partial", &meta.filename[..end]))
}

/// Fetch, verify and save the files, then tell the sender that they arrived.
pub(crate) async fn fetch_files(
    wanted: &Wanted,
    conn: &Connection,
    context: &OperationContext,
) -> anyhow::Result<Vec<PathBuf>> {
    let result = fetch_each(wanted, conn, context).await;
    match &result {
        Ok((_, control)) => {
            // Everything is safely stored, so trouble here is not a failure.
            let goodbye = async {
                let mut control = control.lock().await;
                control.write_u64(TRANSFER_COMPLETE).await?;
                control.finish()?;
                conn.closed().await;
                anyhow::Ok(())
            };
            let _ = tokio::time::timeout(GOODBYE_TIMEOUT, goodbye).await;
            conn.close(CLOSE_DONE.into(), b"done");
        }
        Err(_) => conn.close(CLOSE_FAILED.into(), b"receiver stopped"),
    }
    result.map(|(paths, _)| paths)
}

async fn fetch_each(
    wanted: &Wanted,
    conn: &Connection,
    context: &OperationContext,
) -> anyhow::Result<(Vec<PathBuf>, Mutex<iroh::endpoint::SendStream>)> {
    // A file that arrived before the connection broke is not fetched again, and
    // a name that is taken is reported before anything is fetched.
    let mut present = Vec::new();
    let mut lists = Vec::new();
    for (index, meta) in &wanted.files {
        let list = match meta.folder {
            Some(_) => Some(context.cancellable(fetch_list(*index, meta, conn)).await?),
            None => None,
        };
        anyhow::ensure!(
            !wanted.only_plain
                || (meta.is_plain() && list.as_ref().is_none_or(FolderList::is_plain)),
            "the folder is not what the other device announced"
        );
        let place = wanted.folder.join(&meta.filename);
        let taken = tokio::fs::symlink_metadata(&place).await.is_ok();
        let same = taken
            && match &list {
                Some(list) => context.cancellable(is_same_folder(&place, list)).await?,
                None => context.cancellable(is_same(&place, meta)).await?,
            };
        anyhow::ensure!(
            same || !taken || wanted.conflict == OnConflict::KeepBoth,
            "destination file already exists: {}",
            meta.filename
        );
        present.push(same);
        lists.push(list);
    }

    let (mut control, _) = context
        .cancellable(async { Ok(conn.open_bi().await?) })
        .await?;
    control.write_u32(CONTROL).await?;
    control.write_u64(wanted.total_size()).await?;

    let progress = ProgressGroup::with_context(context.clone());
    let mut total_bar = progress.add(ProgressTracker::new(wanted.total_size()));
    total_bar.set_prefix("Total");
    let mut paths = Vec::new();
    for (((index, meta), present), list) in wanted.files.iter().zip(present).zip(lists) {
        let bar = total_bar.clone();
        let path = match list {
            _ if present => wanted.folder.join(&meta.filename),
            Some(list) => fetch_folder(*index, meta, &list, wanted, conn, bar, context).await?,
            None => {
                let place = Place {
                    index: *index,
                    inside: None,
                    folder: &wanted.folder,
                    sender: &wanted.sender,
                    conflict: wanted.conflict,
                };
                fetch_chunks(place, meta, conn, bar, context).await?
            }
        };
        total_bar.set_position(meta.total_size);
        total_bar.before += meta.total_size;
        context.emit(SessionEvent::FileSaved {
            index: *index,
            path: path.clone(),
        });
        paths.push(path);
    }
    Ok((paths, Mutex::new(control)))
}

/// Whether this very file is there already.
async fn is_same(path: &Path, meta: &TransferMeta) -> anyhow::Result<bool> {
    let Ok(file) = open_regular_no_follow(path, true, false, false).await else {
        return Ok(false);
    };
    Ok(file.metadata().await?.len() == meta.total_size
        && checksum_of(&Arc::new(file.into_std().await), meta.total_size).await?
            == meta.file_checksum)
}

/// Whether this very folder is there already, with nothing else in it.
async fn is_same_folder(path: &Path, list: &FolderList) -> anyhow::Result<bool> {
    let is_folder = tokio::fs::symlink_metadata(path)
        .await
        .is_ok_and(|it| folder::is_real_folder(&it));
    if !is_folder {
        return Ok(false);
    }
    let Ok(there) = Folder::scan(path.to_path_buf()).await else {
        return Ok(false);
    };
    let files = there.files().iter().map(|it| (it.path.as_str(), it.size));
    let (files, empty): (HashSet<_>, HashSet<_>) =
        (files.collect(), there.empty().iter().collect());
    let wanted = list.files.iter().map(|it| (it.path.as_str(), it.size));
    if there.left_out() > 0 || files != wanted.collect() || empty != list.empty.iter().collect() {
        return Ok(false);
    }
    for file in &list.files {
        if !is_same(&file.place(path), &file.meta()).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Ask what is in a folder, and check all of it.
async fn fetch_list(
    index: u32,
    meta: &TransferMeta,
    conn: &Connection,
) -> anyhow::Result<FolderList> {
    let fetching = async {
        let (mut send, mut recv) = conn.open_bi().await?;
        send.write_u32(index).await?;
        send.write_u32(LIST).await?;
        send.finish()?;
        let length = recv.read_u32().await? as usize;
        anyhow::ensure!(
            length <= folder::MAX_LIST,
            "the other device sent an invalid list of a folder"
        );
        let mut bytes = vec![0; length];
        recv.read_exact(&mut bytes).await?;
        anyhow::Ok(bytes)
    };
    let bytes = fetching.await.map_err(|error| lost(conn, error))?;
    anyhow::ensure!(
        hash::of(&bytes) == meta.file_checksum,
        "the folder is not what the other device announced"
    );
    let meta = meta.clone();
    tokio::task::spawn_blocking(move || FolderList::read(&bytes, &meta)).await?
}

/// What to say about a stream that broke.
fn lost(conn: &Connection, error: anyhow::Error) -> anyhow::Error {
    match conn.close_reason() {
        None => error,
        Some(_) => error.context(Failure::new(FailureKind::Lost, LOST)),
    }
}

const LOST: &str = "the connection was lost; run the same command again to continue";

/// Fetch a folder into a work folder, and give it its name once it is complete.
/// Nothing is ever put into a folder that was there before.
async fn fetch_folder(
    index: u32,
    meta: &TransferMeta,
    list: &FolderList,
    wanted: &Wanted,
    conn: &Connection,
    total_bar: ProgressTracker,
    context: &OperationContext,
) -> anyhow::Result<PathBuf> {
    let work = work_file(&wanted.folder, meta, &wanted.sender);
    // Beside the folder, because Windows does not rename one with an open file.
    let lock_path = work.with_extension("lock.punch_partial");
    ensure_regular_or_absent(&lock_path).await?;
    // Whoever writes into the folder holds this as well.
    let lock = Arc::new(open_work_file(&lock_path).await?.into_std().await);
    let filled = fill_folder(index, meta, list, wanted, conn, total_bar, (&lock, context)).await;
    // What began to write goes on without the rest. Until that is over, nobody
    // could tell what is there, to continue.
    while Arc::strong_count(&lock) > 1 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let work = filled?;
    let place = finalize_folder(&work, &wanted.folder, &meta.filename, wanted.conflict).await?;
    // First the name, or somebody could lock a file that is about to go.
    let _ = tokio::fs::remove_file(&lock_path).await;
    drop(lock);
    Ok(place)
}

/// Fetch what is still missing into the work folder, and return that.
async fn fill_folder(
    index: u32,
    meta: &TransferMeta,
    list: &FolderList,
    wanted: &Wanted,
    conn: &Connection,
    mut total_bar: ProgressTracker,
    (lock, context): (&Arc<std::fs::File>, &OperationContext),
) -> anyhow::Result<PathBuf> {
    let work = work_file(&wanted.folder, meta, &wanted.sender);
    let preparing = prepare_folder(&work, list, &wanted.sender, lock, context);
    let rest = context.cancellable(preparing).await?;
    let missing: u64 = rest.iter().map(|it| list.files[*it].size).sum();
    let done = AtomicU64::new(meta.total_size - missing);
    total_bar.set_position(done.load(Ordering::Relaxed));

    let (small, large): (Vec<_>, Vec<_>) = rest
        .into_iter()
        .partition(|it| list.files[*it].size <= SMALL_FILE);
    let fetching = futures_util::stream::iter(small)
        .map(Ok)
        .try_for_each_concurrent(PARALLEL_FILES, |number| {
            let (work, done, total_bar) = (&work, &done, &total_bar);
            async move {
                let entry = &list.files[number];
                fetch_small(index, number, entry, work, conn, (lock, context)).await?;
                let now = done.fetch_add(entry.size, Ordering::Relaxed) + entry.size;
                total_bar.set_position(now);
                anyhow::Ok(())
            }
        });
    context.cancellable(fetching).await?;

    let before = total_bar.before;
    for number in large {
        let entry = &list.files[number];
        let place = entry.place(&work);
        let place = Place {
            index,
            inside: Some(u32::try_from(number)?),
            folder: place.parent().context("invalid place")?,
            sender: &wanted.sender,
            conflict: OnConflict::Refuse,
        };
        total_bar.before = before + done.load(Ordering::Relaxed);
        fetch_chunks(place, &entry.meta(), conn, total_bar.clone(), context).await?;
        done.fetch_add(entry.size, Ordering::Relaxed);
    }

    let (counted, expected) = (work.clone(), list.clone());
    let counting = move || folder::is_complete(&counted, &expected);
    anyhow::ensure!(
        tokio::task::spawn_blocking(counting).await??,
        "this system cannot keep all files of the folder apart"
    );
    Ok(work)
}

/// Make all folders, and find out which files are still missing.
async fn prepare_folder(
    work: &Path,
    list: &FolderList,
    sender: &[u8],
    lock: &Arc<std::fs::File>,
    context: &OperationContext,
) -> anyhow::Result<Vec<usize>> {
    let (root, wanted) = (work.to_path_buf(), list.clone());
    let (cancelled, held) = (context.cancellation_token(), Arc::clone(lock));
    tokio::task::spawn_blocking(move || {
        let _held = held;
        folder::make_folder(&root)?;
        let mut made = HashSet::new();
        let paths = wanted.files.iter().map(|it| it.path.as_str());
        let paths = paths.flat_map(folder::parents);
        let empty = wanted.empty.iter();
        let empty = empty.flat_map(|it| folder::parents(it).chain([it.as_str()]));
        for path in paths.chain(empty) {
            if made.insert(path) {
                cancelled.check()?;
                folder::make_folder(&folder::below(&root, path))?;
            }
        }
        anyhow::Ok(())
    })
    .await??;
    let mut missing = Vec::new();
    for (number, entry) in list.files.iter().enumerate() {
        let place = entry.place(work);
        match tokio::fs::symlink_metadata(&place).await {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing.push(number),
            Err(error) => return Err(error.into()),
            Ok(_) if is_same(&place, &entry.meta()).await? => {}
            // Interrupted while it was written. A folder is not deleted, and
            // then this fails.
            Ok(_) => {
                tokio::fs::remove_file(&place).await?;
                missing.push(number);
            }
        }
    }
    // A program that was killed could not clean up after itself.
    let keep = missing.iter().flat_map(|number| {
        let entry = &list.files[*number];
        let place = entry.place(work);
        let partial = work_file(place.parent().unwrap_or(work), &entry.meta(), sender);
        [partial.with_extension("punch_state"), partial]
    });
    let (keep, root, held) = (keep.collect(), work.to_path_buf(), Arc::clone(lock));
    tokio::task::spawn_blocking(move || {
        let _held = held;
        folder::remove_leftovers(&root, &keep)
    })
    .await??;
    Ok(missing)
}

/// Fetch one file of a folder in one piece.
async fn fetch_small(
    index: u32,
    number: usize,
    entry: &FolderEntry,
    work: &Path,
    conn: &Connection,
    (lock, context): (&Arc<std::fs::File>, &OperationContext),
) -> anyhow::Result<()> {
    let number = u32::try_from(number)?;
    let mut attempt = 1;
    let content = loop {
        let fetching = async {
            let (mut send, mut recv) = conn.open_bi().await?;
            send.write_u32(index).await?;
            send.write_u32(number).await?;
            // The first chunk, from its start.
            send.write_u64(0).await?;
            send.write_u64(0).await?;
            // At most SMALL_FILE, and checked against what was announced.
            let mut content = vec![0; usize::try_from(entry.size)?];
            recv.read_exact(&mut content).await?;
            recv.read_exact(&mut [0; size_of::<hash::Hash>()]).await?;
            send.finish()?;
            anyhow::Ok(content)
        };
        match fetching.await {
            Ok(content) => break content,
            Err(error) if conn.close_reason().is_some() || attempt == RETRY_ATTEMPTS => {
                return Err(lost(conn, error));
            }
            Err(error) => tracing::debug!(%error, "a file of a folder is fetched again"),
        }
        attempt += 1;
        context.emit(SessionEvent::Retrying {
            operation: "file_transfer".to_string(),
            attempt,
        });
        tokio::time::sleep(RETRY_DELAY).await;
    };
    let (place, expected) = (entry.place(work), entry.sha512.clone());
    let held = Arc::clone(lock);
    tokio::task::spawn_blocking(move || {
        let _held = held;
        anyhow::ensure!(
            checksum_of_small(&content) == expected,
            "a file of the folder arrived damaged"
        );
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&place)
            .context("a file of the folder cannot be created")?;
        std::io::Write::write_all(&mut file, &content)
            .context("Disk write failed; check the available space")?;
        drop(file);
        anyhow::ensure!(
            std::fs::read(&place)? == content,
            "a file of the folder was saved damaged"
        );
        Ok(())
    })
    .await?
}

/// Give a complete folder its name, without ever touching one that is there.
async fn finalize_folder(
    work: &Path,
    folder: &Path,
    name: &str,
    conflict: OnConflict,
) -> anyhow::Result<PathBuf> {
    let (work, folder, name) = (work.to_path_buf(), folder.to_path_buf(), name.to_string());
    tokio::task::spawn_blocking(move || {
        let mut place = folder.join(&name);
        for number in 2..10_000 {
            match claim_folder(&work, &place) {
                Ok(()) => return Ok(place),
                Err(error)
                    if error.kind() == std::io::ErrorKind::AlreadyExists
                        && conflict == OnConflict::KeepBoth =>
                {
                    place = folder.join(with_number(&name, number, ""));
                }
                Err(error) => {
                    return Err(error)
                        .context("destination folder already exists or cannot be created safely")
                }
            }
        }
        anyhow::bail!("too many folders have this name")
    })
    .await?
}

/// Fails if `place` is taken.
#[cfg(not(windows))]
fn claim_folder(work: &Path, place: &Path) -> std::io::Result<()> {
    // Reserves the name. Renaming a folder only ever replaces an empty folder.
    std::fs::create_dir(place)?;
    let renamed = std::fs::rename(work, place);
    if renamed.is_err() {
        let _ = std::fs::remove_dir(place);
    }
    renamed
}

/// Fails if `place` is taken. Not with [`std::fs::rename`], which would replace
/// a file of that name with the folder.
#[cfg(windows)]
fn claim_folder(work: &Path, place: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    const BACKSLASH: u16 = b'\\' as u16;
    // Without `\\?\` in front, 260 characters are the most.
    let wide = |path: &Path| -> std::io::Result<Vec<u16>> {
        let path: Vec<u16> = std::path::absolute(path)?
            .as_os_str()
            .encode_wide()
            .collect();
        let (start, rest) = match path.as_slice() {
            [BACKSLASH, BACKSLASH, 0x2e | 0x3f, ..] => ("", path.as_slice()),
            [BACKSLASH, BACKSLASH, rest @ ..] => (r"\\?\UNC\", rest),
            all => (r"\\?\", all),
        };
        let long = start.encode_utf16().chain(rest.iter().copied());
        Ok(long.chain([0]).collect())
    };
    let (from, to) = (wide(work)?, wide(place)?);
    let mut attempts = 0;
    loop {
        // SAFETY: both are strings that end with a zero.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        // A virus scanner looks at the new files.
        if error.kind() != std::io::ErrorKind::PermissionDenied || attempts == 100 {
            return Err(error);
        }
        attempts += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Which file this is, and where it goes.
struct Place<'a> {
    index: u32,
    /// Its number in the folder that `index` is.
    inside: Option<u32>,
    folder: &'a Path,
    sender: &'a [u8],
    conflict: OnConflict,
}

async fn fetch_chunks(
    place: Place<'_>,
    meta: &TransferMeta,
    conn: &Connection,
    total_bar: ProgressTracker,
    operation_context: &OperationContext,
) -> anyhow::Result<PathBuf> {
    meta.validate()?;
    let dest_dir = place.folder;
    let dest = dest_dir.join(&meta.filename);
    let partial = work_file(dest_dir, meta, place.sender);
    ensure_regular_or_absent(&partial).await?;
    ensure_regular_or_absent(&partial.with_extension("punch_state")).await?;

    tracing::debug!(
        " Receiving: {} ({:.1} MB)",
        meta.filename,
        meta.total_size as f64 / (1024.0 * 1024.0)
    );
    tracing::debug!("📂 Saving to: {}", dest.display());

    // Before anything about it is read: nobody else may be writing to it.
    let partial_file = open_work_file(&partial).await?;
    let chunk_states = Arc::new(Mutex::new(
        load_or_create_chunk_states(&partial, meta).await?,
    ));
    partial_file.set_len(meta.total_size).await?;
    let partial_file = Arc::new(partial_file.into_std().await);

    let mp = ProgressGroup::with_context(operation_context.clone());
    let arrived = bytes_completed(&chunk_states.lock().await);
    total_bar.set_position(arrived);

    let saver = Saver::start(&partial, &meta.file_checksum, Arc::clone(&chunk_states));
    let fetching = Arc::new(Fetching {
        conn: conn.clone(),
        file: (place.index, place.inside),
        meta: meta.clone(),
        partial: Arc::clone(&partial_file),
        states: Arc::clone(&chunk_states),
        next: AtomicU64::new(0),
        arrived: AtomicU64::new(arrived),
        total_bar: total_bar.clone(),
    });
    let mut handles = tokio::task::JoinSet::new();
    for _ in 0..meta.parallel_streams.clamp(1, meta.chunk_count) {
        let pb = mp.add(ProgressTracker::new(0));
        handles.spawn(Arc::clone(&fetching).fetch(pb));
    }

    let joined = operation_context
        .cancellable(async {
            while let Some(result) = handles.join_next().await {
                result.context("Task panicked")?.context("Stream error")?;
            }
            Ok(())
        })
        .await;
    if joined.is_err() {
        handles.shutdown().await;
        drop(fetching);
        // What a stream began to read or write goes on without it. Until that is
        // over, nobody could open the file to continue.
        while Arc::strong_count(&partial_file) > 1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    // Before the note is written for the last time, or removed.
    saver.stop().await;
    if let Err(error) = joined {
        // Keep what arrived since the last save, so that the next run continues here.
        let states = chunk_states.lock().await;
        if let Err(error) = save_chunk_states(&partial, &meta.file_checksum, &states).await {
            tracing::warn!("the transfer's progress could not be saved: {error}");
        }
        drop(states);
        // A stream may notice a cancellation first and report it as its own error.
        operation_context.cancellation_token().check()?;
        return Err(error);
    }

    total_bar.set_position(meta.total_size);
    total_bar.finish_with_message("Verifying...");

    // Each part was hashed as it arrived and again from the disk. The checksum of
    // the file follows from them.
    let parts: Option<Vec<hash::Hash>> = {
        let states = chunk_states.lock().await;
        let part = |it: &ChunkState| hash::read(&it.checksum);
        states.iter().map(part).collect()
    };
    let parts = parts.context("a part of the file has no checksum")?;
    let final_checksum = hash::text(&hash::whole(&parts, meta.chunk_size, meta.total_size));
    if final_checksum != meta.file_checksum {
        // Every chunk was verified, so continuing would fail the same way.
        let _ = tokio::fs::remove_file(partial.with_extension("punch_state")).await;
        anyhow::bail!(
            "File checksum mismatch.\nExpected: {}\nGot:      {}",
            meta.file_checksum,
            final_checksum
        );
    }
    tracing::debug!(" Verified.");
    let file = Arc::clone(&partial_file);
    tokio::task::spawn_blocking(move || file.sync_all()).await??;

    let dest = finalize_received_file(&partial, &dest, &meta.file_checksum, place.conflict).await?;
    let _ = tokio::fs::remove_file(partial.with_extension("punch_state")).await;
    total_bar.finish_with_message("Complete");
    tracing::debug!("Saved to: {}", dest.display());

    Ok(dest)
}

/// The next chunk is asked for before this one has arrived, or the line would be
/// empty for the time that it takes to ask.
const ASKED_AHEAD: usize = 2;

/// What the streams that fetch the same file share.
struct Fetching {
    conn: Connection,
    /// Its number, and that in the folder.
    file: (u32, Option<u32>),
    meta: TransferMeta,
    partial: Arc<std::fs::File>,
    states: Arc<Mutex<Vec<ChunkState>>>,
    /// The first chunk that no stream has taken.
    next: AtomicU64,
    arrived: AtomicU64,
    total_bar: ProgressTracker,
}

/// A chunk that the other device was asked for.
struct Asked {
    index: u64,
    offset: u64,
    size: u64,
    received: u64,
    /// Of what was received.
    part: hash::Part,
}

/// How a stream ended. Errors that are not here end the whole transfer.
enum Stream {
    Done,
    Broken(anyhow::Error),
}

impl Fetching {
    /// Fetch chunks until none is left.
    async fn fetch(self: Arc<Self>, pb: ProgressTracker) -> anyhow::Result<()> {
        // Those that this stream has to fetch, in order.
        let mut mine = VecDeque::new();
        for attempt in 1..=RETRY_ATTEMPTS {
            if attempt > 1 {
                // Progress is saved. A new connection needs the code again.
                anyhow::ensure!(
                    self.conn.close_reason().is_none(),
                    Failure::new(FailureKind::Lost, LOST)
                );
                pb.retrying(attempt);
                pb.wait_retry().await?;
            }
            match self.fetch_on_a_stream(&mut mine, &pb).await? {
                Stream::Done => return Ok(()),
                Stream::Broken(error) => {
                    pb.check_cancelled()?;
                    tracing::warn!(
                        "a stream broke (attempt {attempt}/{RETRY_ATTEMPTS}): {error:#}"
                    );
                }
            }
        }
        anyhow::bail!("Too many retries")
    }

    async fn fetch_on_a_stream(
        &self,
        mine: &mut VecDeque<u64>,
        pb: &ProgressTracker,
    ) -> anyhow::Result<Stream> {
        let opening = async {
            let (mut send, recv) = self.conn.open_bi().await?;
            send.write_u32(self.file.0).await?;
            if let Some(number) = self.file.1 {
                send.write_u32(number).await?;
            }
            Ok((send, recv))
        };
        let (mut send, mut recv) = match pb.cancellable(opening).await {
            Ok(opened) => opened,
            Err(error) => return Ok(Stream::Broken(error)),
        };
        // First what an earlier stream did not finish.
        let mut left = mine.clone();
        let mut asked = VecDeque::new();
        loop {
            while asked.len() < ASKED_AHEAD {
                let index = match left.pop_front() {
                    Some(index) => index,
                    None => {
                        let index = self.next.fetch_add(1, Ordering::Relaxed);
                        if index >= self.meta.chunk_count {
                            break;
                        }
                        mine.push_back(index);
                        index
                    }
                };
                let Some(chunk) = pb.cancellable(self.prepare(index)).await? else {
                    mine.retain(|it| *it != index);
                    continue;
                };
                let asking = async {
                    send.write_u64(index).await?;
                    Ok(send.write_u64(chunk.received).await?)
                };
                if let Err(error) = pb.cancellable(asking).await {
                    return Ok(Stream::Broken(error));
                }
                asked.push_back(chunk);
            }
            let Some(chunk) = asked.pop_front() else {
                let _ = send.finish();
                return Ok(Stream::Done);
            };
            let index = chunk.index;
            if let Stream::Broken(error) = self.receive(chunk, &mut recv, pb).await? {
                return Ok(Stream::Broken(error));
            }
            mine.retain(|it| *it != index);
        }
    }

    /// Find out how much of a chunk is there from an earlier time. Nothing if
    /// that is all of it.
    async fn prepare(&self, index: u64) -> anyhow::Result<Option<Asked>> {
        let state = self.states.lock().await[index as usize].clone();
        let (offset, size) = (state.offset, state.size);
        let part = hash_range(&self.partial, offset, state.received).await?;
        let mut chunk = Asked {
            index,
            offset,
            size,
            received: state.received,
            part,
        };
        if chunk.received < size {
            return Ok(Some(chunk));
        }
        // It was written, but perhaps not checked. Then the checksum of the whole
        // file shows whether it is right.
        let checksum = hash::text(&chunk.part.finish());
        if !state.done || state.checksum == checksum {
            self.finished(index, checksum).await;
            return Ok(None);
        }
        self.start_again(&chunk).await;
        (chunk.received, chunk.part) = (0, hash::Part::default());
        Ok(Some(chunk))
    }

    async fn receive(
        &self,
        mut chunk: Asked,
        recv: &mut iroh::endpoint::RecvStream,
        pb: &ProgressTracker,
    ) -> anyhow::Result<Stream> {
        let mut buffer = vec![0u8; IO_COPY_BUFFER];
        while chunk.received < chunk.size {
            let room = (chunk.size - chunk.received).min(IO_COPY_BUFFER as u64) as usize;
            let count = match pb
                .cancellable(read_arrived(recv, &mut buffer[..room]))
                .await
            {
                Ok(Some(count)) if count > 0 => count,
                Ok(_) => return Ok(Stream::Broken(anyhow::anyhow!("it ended too early"))),
                Err(error) => return Ok(Stream::Broken(error)),
            };
            let at = chunk.offset + chunk.received;
            (buffer, chunk.part) = write_hashed(&self.partial, chunk.part, at, buffer, count)
                .await
                .context("Disk write failed; check the available space")?;
            chunk.received += count as u64;
            self.states.lock().await[chunk.index as usize].received = chunk.received;
            let arrived = self.arrived.fetch_add(count as u64, Ordering::Relaxed) + count as u64;
            self.total_bar
                .set_position(arrived.min(self.meta.total_size));
            pb.check_cancelled()?;
        }
        let mut expected = [0; size_of::<hash::Hash>()];
        let reading = async { Ok(recv.read_exact(&mut expected).await?) };
        if let Err(error) = pb.cancellable(reading).await {
            return Ok(Stream::Broken(error));
        }
        let hash = chunk.part.finish();
        if hash != expected {
            self.start_again(&chunk).await;
            return Ok(Stream::Broken(anyhow::anyhow!("a part arrived damaged")));
        }
        // And this is what the disk has of it, before the file gets its name.
        let there = hash_range(&self.partial, chunk.offset, chunk.size).await?;
        if there.finish() != hash {
            self.start_again(&chunk).await;
            return Ok(Stream::Broken(anyhow::anyhow!("a part was saved damaged")));
        }
        self.finished(chunk.index, hash::text(&hash)).await;
        Ok(Stream::Done)
    }

    async fn finished(&self, index: u64, checksum: String) {
        let state = &mut self.states.lock().await[index as usize];
        state.done = true;
        state.checksum = checksum;
    }

    async fn start_again(&self, chunk: &Asked) {
        let state = &mut self.states.lock().await[chunk.index as usize];
        state.done = false;
        state.received = 0;
        state.checksum.clear();
        self.arrived.fetch_sub(chunk.received, Ordering::Relaxed);
    }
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

/// Wait for data, and then take everything that has arrived already. On a fast
/// connection that is a lot, and each piece costs a trip to the disk.
async fn read_arrived(
    recv: &mut iroh::endpoint::RecvStream,
    buffer: &mut [u8],
) -> anyhow::Result<Option<usize>> {
    let Some(mut count) = recv.read(buffer).await? else {
        return Ok(None);
    };
    while count < buffer.len() {
        // An end or an error comes again with the next call.
        match recv.read(&mut buffer[count..]).now_or_never() {
            Some(Ok(Some(more))) if more > 0 => count += more,
            _ => break,
        }
    }
    Ok(Some(count))
}

/// Notes on disk how far a file is, next to the streams that fetch it. They
/// would otherwise all wait for the disk each time.
struct Saver {
    stop: Arc<Notify>,
    /// Ends with this.
    task: tokio::task::JoinSet<()>,
}

impl Saver {
    fn start(partial: &Path, file_checksum: &str, states: Arc<Mutex<Vec<ChunkState>>>) -> Self {
        let stop = Arc::new(Notify::new());
        let (partial, file_checksum) = (partial.to_path_buf(), file_checksum.to_string());
        let stopped = Arc::clone(&stop);
        let mut task = tokio::task::JoinSet::new();
        task.spawn(async move {
            let mut saved = 0;
            while tokio::time::timeout(SAVE_INTERVAL, stopped.notified())
                .await
                .is_err()
            {
                let states = states.lock().await.clone();
                let completed = bytes_completed(&states);
                if completed == saved {
                    continue;
                }
                match save_chunk_states(&partial, &file_checksum, &states).await {
                    Ok(()) => saved = completed,
                    Err(error) => {
                        tracing::warn!("the transfer's progress could not be saved: {error}");
                    }
                }
            }
        });
        Self { stop, task }
    }

    /// Returns once nothing is being written any more.
    async fn stop(mut self) {
        self.stop.notify_one();
        while self.task.join_next().await.is_some() {}
    }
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
                if manifest.version == MANIFEST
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
                    || (state.checksum.len() == hash::LENGTH
                        && state.checksum.bytes().all(|byte| byte.is_ascii_hexdigit())))
        })
}

/// Replace the resume manifest in one step. A transfer can be stopped at any
/// moment, and a half-written manifest would lose all of its progress.
async fn save_chunk_states(
    partial: &Path,
    file_checksum: &str,
    states: &[ChunkState],
) -> anyhow::Result<()> {
    let state_file = partial.with_extension("punch_state");
    let manifest = ResumeManifest {
        version: MANIFEST,
        file_checksum: file_checksum.to_string(),
        chunks: states.to_vec(),
    };
    let json = serde_json::to_vec(&manifest)?;
    let temporary = partial.with_extension(format!("{}.punch_tmp", uuid::Uuid::new_v4()));
    // Runs to its end even if the transfer is stopped meanwhile.
    tokio::task::spawn_blocking(move || {
        let result =
            write_new_file(&temporary, &json).and_then(|()| replace_file(&temporary, &state_file));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    })
    .await??;
    Ok(())
}

fn write_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Windows refuses to replace a file while another program, such as a virus
/// scanner, has it open, so try for a moment.
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut attempts = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && attempts < 20 =>
            {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            result => return result,
        }
    }
}

/// Give a complete file its name, without ever replacing another one.
async fn finalize_received_file(
    partial: &Path,
    destination: &Path,
    expected_checksum: &str,
    conflict: OnConflict,
) -> anyhow::Result<PathBuf> {
    let mut place = destination.to_path_buf();
    let mut number = 2;
    loop {
        match claim(partial, &place).await {
            Ok(()) => break,
            Err(error)
                if error.kind() == std::io::ErrorKind::AlreadyExists
                    && conflict == OnConflict::KeepBoth
                    && number < 10_000 =>
            {
                place = numbered(destination, number);
                number += 1;
            }
            Err(error) => {
                return Err(error)
                    .context("destination file already exists or cannot be created safely")
            }
        }
    }
    // At once: as long as both names exist, whoever continues the work file
    // would write into the finished one.
    match tokio::fs::remove_file(partial).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    // All parts were right when they were written. Once more for what has the
    // name now.
    let reading = async {
        let file = open_regular_no_follow(&place, true, false, false).await?;
        let file = Arc::new(file.into_std().await);
        let size = file.metadata()?.len();
        let checksum = checksum_of(&file, size).await?;
        anyhow::ensure!(
            checksum == expected_checksum,
            "receive work file changed before finalization"
        );
        anyhow::Ok(())
    };
    if let Err(error) = reading.await {
        let _ = tokio::fs::remove_file(&place).await;
        return Err(error);
    }
    Ok(place)
}

/// Fails if `place` is taken.
async fn claim(partial: &Path, place: &Path) -> std::io::Result<()> {
    match tokio::fs::hard_link(partial, place).await {
        Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
            // Android and USB sticks have no hard links. Reserve the name with
            // an empty file, and replace only that.
            tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(place)
                .await?;
            let renamed = tokio::fs::rename(partial, place).await;
            if renamed.is_err() {
                let _ = tokio::fs::remove_file(place).await;
            }
            renamed
        }
        linked => linked,
    }
}

/// `report.pdf` becomes `report (2).pdf`.
fn numbered(path: &Path, number: u32) -> PathBuf {
    let part = |part: Option<&std::ffi::OsStr>| {
        part.map(|it| it.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let name = match part(path.extension()) {
        extension if extension.is_empty() => with_number(&part(path.file_name()), number, ""),
        extension => with_number(&part(path.file_stem()), number, &format!(".{extension}")),
    };
    path.with_file_name(name)
}

/// The longest names lose their end, or no system would take the result.
fn with_number(name: &str, number: u32, ending: &str) -> String {
    let ending = format!(" ({number}){ending}");
    let mut end = name.len().min(255usize.saturating_sub(ending.len()));
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ending}", &name[..end])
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

/// Open the work file so that no other transfer can write to it, in this program
/// or another one, until it is closed.
async fn open_work_file(path: &Path) -> anyhow::Result<tokio::fs::File> {
    const BUSY: &str = "this file is being received already";
    for _ in 0..3 {
        let file = open_regular_no_follow(path, true, true, true).await;
        // Windows keeps others out by itself, see the options there.
        #[cfg(windows)]
        if let Err(error) = &file {
            const ERROR_SHARING_VIOLATION: i32 = 32;
            let cause = error.downcast_ref::<std::io::Error>();
            let code = cause.and_then(std::io::Error::raw_os_error);
            anyhow::ensure!(code != Some(ERROR_SHARING_VIOLATION), BUSY);
        }
        let file = file?.into_std().await;
        #[cfg(not(windows))]
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => anyhow::bail!(BUSY),
            // Some file systems have no locks. The name is still its own.
            Ok(()) | Err(std::fs::TryLockError::Error(_)) => {}
        }
        // Somebody who had it may have finished just now. Then it is gone, or
        // the name belongs to a new file.
        let named = open_regular_no_follow(path, true, false, false).await;
        let Ok(named) = named else { continue };
        if place_of(&named.into_std().await)? != place_of(&file)? {
            continue;
        }
        match names_of(&file)? {
            // Some systems do not count.
            0 | 1 => return Ok(tokio::fs::File::from_std(file)),
            _ => {}
        }
        // An interrupted end left it as a second name of a finished file.
        drop(file);
        tokio::fs::remove_file(path).await?;
    }
    anyhow::bail!("the receive work file has several names")
}

#[cfg(unix)]
fn names_of(file: &std::fs::File) -> std::io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink())
}

#[cfg(windows)]
fn names_of(file: &std::fs::File) -> std::io::Result<u64> {
    Ok(information(file)?.nNumberOfLinks.into())
}

#[cfg(windows)]
fn information(
    file: &std::fs::File,
) -> std::io::Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open, and the structure is written on success.
    match unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut about) } {
        0 => Err(std::io::Error::last_os_error()),
        _ => Ok(about),
    }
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
    let opening = move || open_no_follow(&path, read, write, create_if_missing);
    let file = tokio::task::spawn_blocking(opening).await;
    let file = file.context("secure file open task failed")??;
    Ok(tokio::fs::File::from_std(file))
}

pub(crate) fn open_no_follow(
    path: &Path,
    read: bool,
    write: bool,
    create_if_missing: bool,
) -> std::io::Result<std::fs::File> {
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
            if write {
                // Others may read, rename and delete it, but not write.
                const FILE_SHARE_READ_AND_DELETE: u32 = 1 | 4;
                options.share_mode(FILE_SHARE_READ_AND_DELETE);
            }
        }
        options
    }

    let file = if create_if_missing {
        match options(read, write).create_new(true).open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                options(read, write).open(path)?
            }
            Err(error) => return Err(error),
        }
    } else {
        options(read, write).open(path)?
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
}

/// All parts are read again, several at a time.
async fn checksum_of(file: &Arc<std::fs::File>, size: u64) -> anyhow::Result<String> {
    let part_size = chunk_size_for(size);
    let count = size.div_ceil(part_size).max(1);
    let read = async |index: u64| {
        let start = index * part_size;
        let part = hash_range(file, start, part_size.min(size - start)).await?;
        anyhow::Ok(part.finish())
    };
    let parts: Vec<_> = futures_util::stream::iter(0..count)
        .map(read)
        .buffered(PARALLEL_READS)
        .try_collect()
        .await?;
    Ok(hash::text(&hash::whole(&parts, part_size, size)))
}

/// Of a file with only one part.
fn checksum_of_small(content: &[u8]) -> String {
    let mut part = hash::Part::default();
    part.update(content);
    let size = content.len() as u64;
    hash::text(&hash::whole(&[part.finish()], chunk_size_for(size), size))
}

/// What is in a file from `offset` on.
async fn hash_range(
    file: &Arc<std::fs::File>,
    mut offset: u64,
    size: u64,
) -> anyhow::Result<hash::Part> {
    // Often enough that somebody who stops it does not wait.
    const AT_ONCE: u64 = 16 * 1024 * 1024;
    let end = offset + size;
    let mut part = hash::Part::default();
    while offset < end {
        let (file, count) = (Arc::clone(file), (end - offset).min(AT_ONCE));
        part = tokio::task::spawn_blocking(move || -> std::io::Result<hash::Part> {
            let mut buffer = vec![0u8; IO_COPY_BUFFER.min(count as usize)];
            let mut done = 0;
            while done < count {
                let piece = ((count - done) as usize).min(buffer.len());
                read_at(&file, offset + done, &mut buffer[..piece])?;
                part.update(&buffer[..piece]);
                done += piece as u64;
            }
            Ok(part)
        })
        .await??;
        offset += count;
    }
    Ok(part)
}

async fn read_hashed(
    file: &Arc<std::fs::File>,
    mut part: hash::Part,
    offset: u64,
    count: usize,
) -> anyhow::Result<(Vec<u8>, hash::Part)> {
    let file = Arc::clone(file);
    Ok(tokio::task::spawn_blocking(move || {
        let mut data = vec![0u8; count];
        read_at(&file, offset, &mut data)?;
        part.update(&data);
        std::io::Result::Ok((data, part))
    })
    .await??)
}

/// Write the first bytes of the buffer, and give it back.
async fn write_hashed(
    file: &Arc<std::fs::File>,
    mut part: hash::Part,
    offset: u64,
    buffer: Vec<u8>,
    count: usize,
) -> anyhow::Result<(Vec<u8>, hash::Part)> {
    let file = Arc::clone(file);
    Ok(tokio::task::spawn_blocking(move || {
        write_at(&file, offset, &buffer[..count])?;
        part.update(&buffer[..count]);
        std::io::Result::Ok((buffer, part))
    })
    .await??)
}

// All streams share the cursor of the file, so each says where it reads.
fn read_at(file: &std::fs::File, offset: u64, data: &mut [u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::read_exact_at(file, data, offset);
    #[cfg(windows)]
    {
        let mut done = 0;
        while done < data.len() {
            let more = &mut data[done..];
            match std::os::windows::fs::FileExt::seek_read(file, more, offset + done as u64)? {
                0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                size => done += size,
            }
        }
        Ok(())
    }
}

fn write_at(file: &std::fs::File, offset: u64, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::write_all_at(file, data, offset);
    #[cfg(windows)]
    {
        let mut done = 0;
        while done < data.len() {
            let more = &data[done..];
            match std::os::windows::fs::FileExt::seek_write(file, more, offset + done as u64)? {
                0 => return Err(std::io::ErrorKind::WriteZero.into()),
                size => done += size,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::*;
    use crate::peer::testing::connected;

    #[tokio::test]
    async fn a_work_file_has_one_writer_and_one_name() {
        let folder = std::env::temp_dir().join(format!("punch-work-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let mut meta = TransferMeta::new("report.pdf".into(), 3, "a".repeat(hash::LENGTH));
        let place = work_file(&folder, &meta, &[1; 32]);
        assert_ne!(place, work_file(&folder, &meta, &[2; 32]));
        meta.filename = "ü".repeat(127);
        assert_ne!(place, work_file(&folder, &meta, &[1; 32]));
        let name = work_file(&folder, &meta, &[]);
        assert!(name.file_name().unwrap().len() + 50 < 255);
        for ending in ["punch_partial", "PUNCH_STATE", "punch_tmp", "punch_done"] {
            meta.filename = format!("a.txt.{ending}");
            assert!(meta.validate().is_err());
        }

        let first = open_work_file(&place).await.unwrap();
        let second = open_work_file(&place).await.unwrap_err();
        assert!(second.to_string().contains("already"), "{second:#}");
        drop(first.into_std().await);

        // An interrupted end leaves the finished file with two names.
        std::fs::write(&place, b"one").unwrap();
        let finished = folder.join("report.pdf");
        if std::fs::hard_link(&place, &finished).is_ok() {
            let file = open_work_file(&place).await.unwrap();
            file.set_len(0).await.unwrap();
            assert_eq!(std::fs::read(&finished).unwrap(), b"one");
            drop(file.into_std().await);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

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
                    write_at(&file, offset, &payload).unwrap();
                    let mut read = vec![0; payload.len()];
                    read_at(&file, offset, &mut read).unwrap();
                    assert_eq!(read, payload);
                }
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        drop(file);
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    fn payload(size: usize) -> Vec<u8> {
        (0..size).map(|index| (index % 251) as u8).collect()
    }

    /// A temporary folder with a source file and an empty destination.
    struct Files {
        root: PathBuf,
        source: PathBuf,
        destination: PathBuf,
        meta: TransferMeta,
    }

    async fn outgoing(path: &Path) -> anyhow::Result<Outgoing> {
        let source = Source::open(path).await?;
        Outgoing::describe(vec![source], &OperationContext::default()).await
    }

    async fn fetch_file(
        meta: &TransferMeta,
        folder: &Path,
        conn: &Connection,
        context: &OperationContext,
    ) -> anyhow::Result<PathBuf> {
        let wanted = Wanted::new(std::slice::from_ref(meta), &[0], folder, OnConflict::Refuse)?;
        Ok(fetch_files(&wanted, conn, context).await?.remove(0))
    }

    impl Files {
        async fn new(content: &[u8]) -> Self {
            let root = std::env::temp_dir().join(format!("punch-file-{}", uuid::Uuid::new_v4()));
            let destination = root.join("destination");
            tokio::fs::create_dir_all(&destination).await.unwrap();
            let source = root.join("received.bin");
            tokio::fs::write(&source, content).await.unwrap();
            let meta = outgoing(&source).await.unwrap().metas().remove(0);
            Self {
                root,
                source,
                destination,
                meta,
            }
        }

        fn partial(&self) -> PathBuf {
            work_file(&self.destination, &self.meta, &[])
        }

        /// One connection, with a caller-supplied receiver.
        async fn deliver<F, Fut, T>(&self, receive: F) -> (anyhow::Result<Delivery>, T)
        where
            F: FnOnce(Connection) -> Fut,
            Fut: Future<Output = T>,
        {
            let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
            let context = OperationContext::default();
            let mut offered = outgoing(&self.source).await.unwrap();
            offered.0[0].meta = self.meta.clone();
            tokio::time::timeout(Duration::from_secs(40), async {
                tokio::join!(
                    serve_files(&offered, &sending, &context),
                    receive(receiving)
                )
            })
            .await
            .expect("transfer stalled")
        }

        async fn deliver_normally(&self) -> anyhow::Result<PathBuf> {
            let (delivery, received) = self
                .deliver(|conn| async move {
                    let context = OperationContext::default();
                    fetch_file(&self.meta, &self.destination, &conn, &context).await
                })
                .await;
            assert_eq!(
                delivery.unwrap(),
                if received.is_ok() {
                    Delivery::Delivered
                } else {
                    Delivery::Interrupted
                }
            );
            received
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[tokio::test]
    async fn parallel_transfer_and_fully_received_chunk_resume_offline() {
        let payload = payload(9 * 1024 * 1024);
        let files = Files::new(&payload).await;
        let (meta, partial) = (&files.meta, files.partial());
        assert_eq!((meta.chunk_count, meta.parallel_streams), (9, 8));
        let mut states = load_or_create_chunk_states(&partial, meta).await.unwrap();
        // Entire first chunk arrived but completion/ACK state was lost.
        states[0].received = states[0].size;
        // A different chunk was verified before its ACK was lost. Both forms
        // must remain idempotent when the transfer restarts.
        states[2].received = states[2].size;
        states[2].done = true;
        let size = meta.chunk_size;
        let mut part = hash::Part::default();
        part.update(&payload[2 * size as usize..3 * size as usize]);
        states[2].checksum = hash::text(&part.finish());
        tokio::fs::write(&partial, &payload[..3 * meta.chunk_size as usize])
            .await
            .unwrap();
        save_chunk_states(&partial, &meta.file_checksum, &states)
            .await
            .unwrap();
        let path = files.deliver_normally().await.unwrap();
        assert_eq!(tokio::fs::read(path).await.unwrap(), payload);
        assert!(!partial.exists());
    }

    #[tokio::test]
    async fn empty_and_tiny_files_arrive() {
        for content in [&b""[..], b"x"] {
            let files = Files::new(content).await;
            let path = files.deliver_normally().await.unwrap();
            assert_eq!(tokio::fs::read(path).await.unwrap(), content);
        }
    }

    #[tokio::test]
    async fn only_a_verified_file_counts_as_delivered() {
        let files = Files::new(&payload(100_000)).await;
        // Fetches everything, then vanishes without saying it was verified.
        let (delivery, ()) = files
            .deliver(|conn| async move {
                let (mut send, mut recv) = conn.open_bi().await.unwrap();
                send.write_u32(0).await.unwrap();
                send.write_u64(0).await.unwrap();
                send.write_u64(0).await.unwrap();
                let mut all = vec![0u8; 100_000 + size_of::<hash::Hash>()];
                recv.read_exact(&mut all).await.unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
                conn.close(CLOSE_DONE.into(), b"");
            })
            .await;
        assert_eq!(delivery.unwrap(), Delivery::Interrupted);

        let (delivery, ()) = files
            .deliver(|conn| async move {
                conn.close(CLOSE_DECLINED.into(), b"declined");
                conn.closed().await;
            })
            .await;
        assert_eq!(delivery.unwrap(), Delivery::Declined);
    }

    #[tokio::test]
    async fn a_broken_stream_can_be_retried_on_the_same_connection() {
        let files = Files::new(&payload(300_000)).await;
        let (delivery, received) = files
            .deliver(|conn| async {
                // More broken streams than a transfer normally opens.
                for bad_chunk in 0..20u64 {
                    let (mut send, mut recv) = conn.open_bi().await.unwrap();
                    send.write_u32(bad_chunk as u32 % 2).await.unwrap();
                    let _ = send.write_u64(1000 + bad_chunk).await;
                    let _ = send.write_u64(0).await;
                    assert!(recv.read_u8().await.is_err());
                }
                let context = OperationContext::default();
                let result = fetch_file(&files.meta, &files.destination, &conn, &context).await;
                drop(conn);
                result
            })
            .await;
        assert_eq!(delivery.unwrap(), Delivery::Delivered);
        assert!(received.is_ok());
    }

    #[tokio::test]
    async fn a_source_changed_after_sharing_is_not_sent() {
        let files = &Files::new(b"original").await;
        tokio::fs::write(&files.source, b"replaced").await.unwrap();
        let (delivery, received) = files
            .deliver(|conn| async move {
                let context = OperationContext::default();
                fetch_file(&files.meta, &files.destination, &conn, &context).await
            })
            .await;
        assert!(delivery.unwrap_err().to_string().contains("changed"));
        assert!(received.is_err());
    }

    #[tokio::test]
    async fn names_that_receivers_refuse_are_reported_to_the_sender() {
        let root = std::env::temp_dir().join(format!("punch-name-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&root).await.unwrap();
        let source = root.join("com1.backup");
        // Some systems refuse to create this name, which is equally fine.
        let _ = tokio::fs::write(&source, b"x").await;
        assert!(outgoing(&source).await.is_err());
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn some_of_several_files_arrive_and_keep_what_is_there() {
        let root = std::env::temp_dir().join(format!("punch-several-{}", uuid::Uuid::new_v4()));
        let folder = root.join("destination");
        tokio::fs::create_dir_all(&folder).await.unwrap();
        let mut sources = Vec::new();
        for (name, content) in [
            ("a.txt", b"one".to_vec()),
            ("big.bin", payload(2_500_000)),
            ("c", b"three".to_vec()),
            ("unwanted", b"four".to_vec()),
        ] {
            let path = root.join(name);
            tokio::fs::write(&path, content).await.unwrap();
            sources.push(Source::open(&path).await.unwrap());
        }
        tokio::fs::write(folder.join("a.txt"), b"mine")
            .await
            .unwrap();
        tokio::fs::write(folder.join("c"), b"three").await.unwrap();

        let context = OperationContext::default();
        let offered = Outgoing::describe(sources, &context).await.unwrap();
        let metas = check_offer(offer(&offered.metas())).unwrap();
        let mut events = context.subscribe();
        for conflict in [OnConflict::Refuse, OnConflict::KeepBoth] {
            let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
            let wanted = Wanted::new(&metas, &[2, 0, 1, 1], &folder, conflict).unwrap();
            let sender = OperationContext::default();
            let (delivery, saved) = tokio::join!(
                serve_files(&offered, &sending, &sender),
                fetch_files(&wanted, &receiving, &context)
            );
            if conflict == OnConflict::Refuse {
                assert!(saved.unwrap_err().to_string().contains("a.txt"));
                assert_eq!(delivery.unwrap(), Delivery::Interrupted);
                continue;
            }
            assert_eq!(delivery.unwrap(), Delivery::Delivered);
            let places = ["a (2).txt", "big.bin", "c"].map(|name| folder.join(name));
            assert_eq!(saved.unwrap(), places);
        }
        let read = |name: &str| std::fs::read(folder.join(name)).unwrap();
        assert_eq!(
            (read("a.txt"), read("a (2).txt")),
            (b"mine".to_vec(), b"one".to_vec())
        );
        assert_eq!(read("big.bin"), payload(2_500_000));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4);
        let mut last = None;
        loop {
            match events.try_recv() {
                Ok(SessionEvent::TransferProgress(progress)) => {
                    last = Some((progress.transferred, progress.total));
                }
                Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        assert_eq!(last, Some((2_500_008, 2_500_008)));
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    /// A folder with small, large and empty things in it.
    fn some_folder(root: &Path) -> PathBuf {
        let folder = root.join("trip v1.2");
        std::fs::create_dir_all(folder.join("photos/empty")).unwrap();
        for number in 0..40u8 {
            let place = folder.join(format!("photos/{number}.jpg"));
            std::fs::write(place, vec![number; 1000 * usize::from(number)]).unwrap();
        }
        std::fs::write(folder.join("photos/film.mp4"), payload(3_500_000)).unwrap();
        std::fs::write(folder.join("notes.txt"), b"notes").unwrap();
        folder
    }

    fn content(folder: &Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut found = std::collections::BTreeMap::new();
        let mut rest = vec![folder.to_path_buf()];
        while let Some(next) = rest.pop() {
            for entry in std::fs::read_dir(next).unwrap() {
                let path = entry.unwrap().path();
                let inside = path.strip_prefix(folder).unwrap().to_path_buf();
                match path.is_dir() {
                    true => {
                        rest.push(path);
                        found.insert(inside, None);
                    }
                    false => {
                        found.insert(inside, Some(std::fs::read(path).unwrap()));
                    }
                }
            }
        }
        found
    }

    async fn deliver_folder(
        source: &Path,
        to: &Path,
        conflict: OnConflict,
        context: &OperationContext,
    ) -> (anyhow::Result<Delivery>, anyhow::Result<Vec<PathBuf>>) {
        let offered = outgoing(source).await.unwrap();
        let metas = check_offer(offer(&offered.metas())).unwrap();
        let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
        let wanted = Wanted::new(&metas, &[0], to, conflict).unwrap();
        let sender = OperationContext::default();
        tokio::time::timeout(Duration::from_secs(60), async {
            tokio::join!(
                serve_files(&offered, &sending, &sender),
                fetch_files(&wanted, &receiving, context)
            )
        })
        .await
        .expect("transfer stalled")
    }

    #[tokio::test]
    async fn a_folder_arrives_whole_and_never_changes_one_that_is_there() {
        let root = std::env::temp_dir().join(format!("punch-folder-{}", uuid::Uuid::new_v4()));
        let to = root.join("destination");
        std::fs::create_dir_all(&to).unwrap();
        let source = some_folder(&root);
        let context = OperationContext::default();
        let mut events = context.subscribe();

        let (delivery, saved) = deliver_folder(&source, &to, OnConflict::Refuse, &context).await;
        assert_eq!(saved.unwrap(), [to.join("trip v1.2")]);
        assert_eq!(delivery.unwrap(), Delivery::Delivered);
        assert_eq!(content(&to.join("trip v1.2")), content(&source));
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
        let (mut last, mut saves) = (None, 0);
        // The oldest ones are gone if there were many.
        loop {
            match events.try_recv() {
                Ok(SessionEvent::TransferProgress(it)) => {
                    last = Some((it.transferred, it.total));
                }
                Ok(SessionEvent::FileSaved { .. }) => saves += 1,
                Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        assert_eq!((last, saves), (Some((4_280_005, 4_280_005)), 1));

        // The very same folder counts as received already.
        let again = deliver_folder(&source, &to, OnConflict::Refuse, &context).await;
        assert_eq!(again.1.unwrap(), [to.join("trip v1.2")]);
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);

        // One that differs is neither replaced nor added to.
        std::fs::write(to.join("trip v1.2/notes.txt"), b"mine!").unwrap();
        std::fs::remove_file(to.join("trip v1.2/photos/3.jpg")).unwrap();
        let mine = content(&to.join("trip v1.2"));
        let refused = deliver_folder(&source, &to, OnConflict::Refuse, &context).await;
        assert!(refused.1.unwrap_err().to_string().contains("exists"));
        let both = deliver_folder(&source, &to, OnConflict::KeepBoth, &context).await;
        assert_eq!(both.1.unwrap(), [to.join("trip v1.2 (2)")]);
        assert_eq!(content(&to.join("trip v1.2")), mine);
        assert_eq!(content(&to.join("trip v1.2 (2)")), content(&source));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn an_interrupted_folder_continues() {
        let root = std::env::temp_dir().join(format!("punch-again-{}", uuid::Uuid::new_v4()));
        let to = root.join("destination");
        std::fs::create_dir_all(&to).unwrap();
        let source = some_folder(&root);
        let context = OperationContext::default();
        let meta = outgoing(&source).await.unwrap().metas().remove(0);
        // What an earlier run left: a complete file, and half of another one.
        let work = work_file(&to, &meta, &[]);
        std::fs::create_dir_all(work.join("photos")).unwrap();
        std::fs::write(work.join("photos/39.jpg"), vec![39; 39_000]).unwrap();
        std::fs::write(work.join("photos/38.jpg"), vec![38; 100]).unwrap();
        // It was killed while it saved its progress, and after it was done with
        // a file.
        for left in ["photos/film.1.punch_tmp", "photos/39.jpg.1.punch_state"] {
            std::fs::write(work.join(left), b"{").unwrap();
        }
        let mut events = context.subscribe();
        let first = async {
            loop {
                if let Ok(SessionEvent::TransferProgress(it)) = events.recv().await {
                    break it.transferred;
                }
            }
        };
        let delivering = deliver_folder(&source, &to, OnConflict::Refuse, &context);
        let ((_, saved), first) = tokio::join!(delivering, first);
        assert_eq!(first, 39_000);
        assert_eq!(content(&saved.unwrap()[0]), content(&source));
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn a_link_in_the_place_of_the_work_folder_is_refused() {
        let root = std::env::temp_dir().join(format!("punch-link-{}", uuid::Uuid::new_v4()));
        let (to, elsewhere) = (root.join("destination"), root.join("elsewhere"));
        std::fs::create_dir_all(&to).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let source = some_folder(&root);
        let meta = outgoing(&source).await.unwrap().metas().remove(0);
        let work = work_file(&to, &meta, &[]);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&elsewhere, &work).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&work, &elsewhere])
            .output()
            .unwrap()
            .status
            .success());
        let context = OperationContext::default();
        let (_, saved) = deliver_folder(&source, &to, OnConflict::Refuse, &context).await;
        assert!(saved.is_err());
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        let _ = std::fs::remove_dir(&work);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn a_folder_that_changed_after_it_was_offered_does_not_arrive() {
        let root = std::env::temp_dir().join(format!("punch-swap-{}", uuid::Uuid::new_v4()));
        let to = root.join("destination");
        std::fs::create_dir_all(&to).unwrap();
        let source = some_folder(&root);
        let offered = outgoing(&source).await.unwrap();
        std::fs::write(source.join("notes.txt"), b"other").unwrap();
        let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
        let wanted = Wanted::new(&offered.metas(), &[0], &to, OnConflict::Refuse).unwrap();
        let context = OperationContext::default();
        let (delivery, saved) = tokio::join!(
            serve_files(&offered, &sending, &context),
            fetch_files(&wanted, &receiving, &context)
        );
        assert!(delivery.unwrap_err().to_string().contains("notes.txt"));
        assert!(saved.is_err() && !to.join("trip v1.2").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Otherwise a file could still turn up while the next run looks what is there.
    #[tokio::test]
    async fn nothing_is_written_any_more_after_a_folder_was_stopped() {
        let root = std::env::temp_dir().join(format!("punch-still-{}", uuid::Uuid::new_v4()));
        let source = root.join("many");
        std::fs::create_dir_all(&source).unwrap();
        for number in 0..PARALLEL_FILES {
            std::fs::write(source.join(format!("{number}.bin")), payload(1_000_000)).unwrap();
        }
        let offered = outgoing(&source).await.unwrap();
        let to = root.join("destination");
        std::fs::create_dir_all(&to).unwrap();
        let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
        let wanted = Wanted::new(&offered.metas(), &[0], &to, OnConflict::Refuse).unwrap();
        let (sender, context) = (OperationContext::default(), OperationContext::default());
        let fetching = async {
            let saved = fetch_files(&wanted, &receiving, &context).await;
            (saved, content(&to))
        };
        // Most files are being written when the first one is there.
        let mut events = context.subscribe();
        let stopping = async {
            while let Ok(event) = events.recv().await {
                if matches!(event, SessionEvent::TransferProgress(it) if it.transferred > 0) {
                    break;
                }
            }
            context.cancellation_token().cancel();
        };
        let (_, (saved, before), ()) =
            tokio::join!(serve_files(&offered, &sending, &sender), fetching, stopping);
        assert!(saved.is_err());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(content(&to) == before, "something was still written");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn a_file_in_a_folder_is_checked_again_when_it_changed() {
        let root = std::env::temp_dir().join(format!("punch-later-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let source = some_folder(&root);
        let offered = outgoing(&source).await.unwrap();
        let Content::Folder(folder) = &offered.0[0].content else {
            panic!("not a folder");
        };
        let number = folder
            .list
            .files
            .iter()
            .position(|it| it.path == "notes.txt");
        let number = number.unwrap() as u32;
        let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
        let context = OperationContext::default();
        let ask = || async {
            let (mut send, mut recv) = receiving.open_bi().await?;
            send.write_u32(0).await?;
            send.write_u32(number).await?;
            send.write_u64(0).await?;
            send.write_u64(0).await?;
            let mut content = vec![0; 5];
            recv.read_exact(&mut content).await?;
            anyhow::Ok(content)
        };
        let asking = async {
            assert_eq!(ask().await.unwrap(), b"notes");
            // As long as before, and the connection is still the same.
            std::fs::remove_file(source.join("notes.txt")).unwrap();
            std::fs::write(source.join("notes.txt"), b"diary").unwrap();
            // The first stream may still have the old one open for a moment.
            while let Ok(content) = ask().await {
                assert_eq!(content, b"notes");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let (served, ()) = tokio::join!(serve_files(&offered, &sending, &context), asking);
        assert!(served.unwrap_err().to_string().contains("notes.txt"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Some apps of a phone do this.
    #[tokio::test]
    async fn a_file_that_is_another_copy_each_time_is_opened_only_twice() {
        let root = std::env::temp_dir().join(format!("punch-copies-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("copies")).unwrap();
        let film = payload(6_500_000);
        let opened = Arc::new(AtomicU64::new(0));
        let (count, copies, bytes) = (Arc::clone(&opened), root.join("copies"), film.clone());
        let open = move || {
            let number = count.fetch_add(1, Ordering::Relaxed);
            let copy = copies.join(number.to_string());
            std::fs::write(&copy, &bytes)?;
            std::fs::File::open(copy)
        };
        let file = FolderFile {
            path: "film.mp4".into(),
            size: film.len() as u64,
            open: Arc::new(open),
        };
        let folder = Folder::new("trip", vec![file], vec![], 0).unwrap();
        let context = OperationContext::default();
        let offered = Outgoing::describe(vec![Source::folder(folder)], &context);
        let offered = offered.await.unwrap();
        let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
        let wanted = Wanted::new(&offered.metas(), &[0], &root, OnConflict::Refuse).unwrap();
        let (delivery, saved) = tokio::join!(
            serve_files(&offered, &sending, &context),
            fetch_files(&wanted, &receiving, &context)
        );
        saved.unwrap();
        assert_eq!(delivery.unwrap(), Delivery::Delivered);
        assert_eq!(std::fs::read(root.join("trip/film.mp4")).unwrap(), film);
        // Once for its checksum, and once for all streams together.
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn nothing_written_later_is_sent_on_a_stream_that_stays_open() {
        let root = std::env::temp_dir().join(format!("punch-open-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let place = root.join("notes.txt");
        std::fs::write(&place, b"notes").unwrap();
        let offered = outgoing(&place).await.unwrap();
        let (_host, sending, _guest, receiving) = connected(Purpose::File).await;
        let context = OperationContext::default();
        let asking = async {
            let (mut send, mut recv) = receiving.open_bi().await.unwrap();
            send.write_u32(0).await.unwrap();
            for expected in [Some(b"notes"), None] {
                send.write_u64(0).await.unwrap();
                send.write_u64(0).await.unwrap();
                let mut content = [0; 5 + size_of::<hash::Hash>()];
                let read = recv.read_exact(&mut content).await;
                match expected {
                    Some(notes) => assert_eq!(&content[..5], notes),
                    None => assert!(read.is_err() && !content.starts_with(b"diary")),
                }
                // In place, and as long as before.
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .open(&place)
                    .unwrap();
                std::io::Write::write_all(&mut file, b"diary").unwrap();
            }
        };
        let (served, ()) = tokio::join!(serve_files(&offered, &sending, &context), asking);
        assert!(served.unwrap_err().to_string().contains("notes.txt"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_folder_never_takes_the_place_of_a_file() {
        let root = std::env::temp_dir().join(format!("punch-claim-{}", uuid::Uuid::new_v4()));
        let work = root.join("work");
        std::fs::create_dir_all(work.join("inside")).unwrap();
        std::fs::write(root.join("report.docx"), b"mine").unwrap();
        std::fs::create_dir(root.join("empty")).unwrap();
        for taken in ["report.docx", "empty"] {
            let error = claim_folder(&work, &root.join(taken)).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists, "{taken}");
        }
        assert_eq!(std::fs::read(root.join("report.docx")).unwrap(), b"mine");
        let long = root.join("x".repeat(240));
        claim_folder(&work, &long).unwrap();
        assert!(long.join("inside").is_dir() && !work.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn offers_with_no_too_many_or_misleading_files_are_refused() {
        let file = offer(&[valid_meta()]).remove(0);
        assert!(check_offer(vec![file.clone(); MAX_FILES]).is_ok());
        assert!(check_offer(vec![file.clone(); MAX_FILES + 1]).is_err());
        assert!(check_offer(vec![]).is_err());
        let hidden = FileOffer {
            name: "invoice\u{202e}fdp.exe".into(),
            ..file
        };
        assert!(check_offer(vec![hidden]).is_err());
    }

    #[test]
    fn a_second_file_of_the_same_name_gets_a_number() {
        for (name, second) in [("a.pdf", "a (2).pdf"), ("a", "a (2)"), (".env", ".env (2)")] {
            assert_eq!(numbered(Path::new(name), 2), Path::new(second));
        }
        let long = numbered(Path::new(&format!("{}.pdf", "é".repeat(125))), 10);
        let long = long.to_str().unwrap();
        assert!(long.len() <= 255 && long.ends_with("é (10).pdf"));
    }

    fn valid_meta() -> TransferMeta {
        TransferMeta {
            filename: "report.txt".into(),
            total_size: 5,
            chunk_count: 1,
            chunk_size: chunk_size_for(5),
            file_checksum: "a".repeat(hash::LENGTH),
            parallel_streams: PARALLEL_STREAMS,
            folder: None,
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
            checksum: "b".repeat(hash::LENGTH),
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
            checksum: "b".repeat(hash::LENGTH),
            done: true,
        }];
        save_chunk_states(&partial, &meta.file_checksum, &states)
            .await
            .unwrap();
        let mut different_transfer = meta;
        different_transfer.file_checksum = "c".repeat(hash::LENGTH);
        let loaded = load_or_create_chunk_states(&partial, &different_transfer)
            .await
            .unwrap();
        assert_eq!(loaded[0].received, 0);
        assert!(!loaded[0].done);
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    #[tokio::test]
    async fn stopping_while_progress_is_saved_keeps_a_usable_manifest() {
        let directory =
            std::env::temp_dir().join(format!("punch-resume-stop-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&directory).await.unwrap();
        let partial = directory.join("file.punch_partial");
        let meta = valid_meta();
        let mut states = load_or_create_chunk_states(&partial, &meta).await.unwrap();
        states[0].received = 3;
        save_chunk_states(&partial, &meta.file_checksum, &states)
            .await
            .unwrap();
        for step in 0..40 {
            let save = save_chunk_states(&partial, &meta.file_checksum, &states);
            let _ = tokio::time::timeout(Duration::from_micros(step * 100), save).await;
            let loaded = load_or_create_chunk_states(&partial, &meta).await.unwrap();
            assert_eq!(loaded[0].received, 3, "progress was lost at step {step}");
        }
        // Saves that were still running finish and leave nothing else behind.
        for _ in 0..200 {
            if std::fs::read_dir(&directory).unwrap().count() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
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
        let expected = checksum_of_small(b"new");
        assert!(
            finalize_received_file(&partial, &destination, &expected, OnConflict::Refuse)
                .await
                .is_err()
        );
        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"existing");
        assert!(partial.exists());

        tokio::fs::remove_file(&destination).await.unwrap();
        finalize_received_file(&partial, &destination, &expected, OnConflict::Refuse)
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
        let payload = payload(3_000_000);
        let mut files = Files::new(&payload).await;
        files.meta.parallel_streams = 1;
        let partial = files.partial();

        let (delivery, received) = files
            .deliver(|conn| async {
                let conn = conn;
                let context = OperationContext::default();
                let mut events = context.subscribe();
                let cancellation = context.cancellation_token();
                tokio::spawn(async move {
                    while let Ok(event) = events.recv().await {
                        if matches!(event, SessionEvent::TransferProgress(p) if p.transferred >= 1_500_000)
                        {
                            cancellation.cancel();
                        }
                    }
                });
                fetch_file(&files.meta, &files.destination, &conn, &context).await
            })
            .await;
        assert!(received.unwrap_err().to_string().contains("cancelled"));
        assert_eq!(delivery.unwrap(), Delivery::Interrupted);

        let persisted = load_or_create_chunk_states(&partial, &files.meta)
            .await
            .unwrap();
        assert!(bytes_completed(&persisted) >= 1_500_000);
        assert!(bytes_completed(&persisted) < files.meta.total_size);
        assert!(persisted[0].done);
        let mut corrupted = open_regular_no_follow(&partial, false, true, false)
            .await
            .unwrap();
        corrupted.seek(std::io::SeekFrom::Start(0)).await.unwrap();
        corrupted.write_all(b"X").await.unwrap();
        corrupted.sync_all().await.unwrap();
        drop(corrupted);

        let path = files.deliver_normally().await.unwrap();
        assert_eq!(tokio::fs::read(path).await.unwrap(), payload);
        assert!(!partial.exists());
        assert!(!partial.with_extension("punch_state").exists());
    }
}
