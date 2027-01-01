//! Letting a paired device use a terminal of this computer.
//!
//! This is full control of the user's account. Everything here is about who may
//! start it, when it ends, and that it can always be stopped. Nothing limits
//! what is done with it.

use super::pair::export;
use super::process::{self, Account, Processes};
use super::reach::{may_ask, refused, Asked, Incoming, Reply, Session, Unlocked};
use super::screen::Filter;
use super::terminal::{End, FromCaller, FromHost};
use super::{unlock, wire, DeviceInfo, Need, Permission};
use crate::internal::private_fs;
use crate::{OperationContext, SessionEvent};
use anyhow::Context;
use chrono::{DateTime, Utc};
use portable_pty::{MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};

/// For the person at the other device to unlock it.
const UNLOCK_TIMEOUT: Duration = Duration::from_secs(60);
const LOCK_FILE: &str = "terminal.lock";
const LOG_FILE: &str = "terminal.json";
/// Chunks of output that wait for the network. The program waits meanwhile.
const WAITING: usize = 8;
/// Enough for a long text that is pasted into a slow program.
const WAITING_INPUT: usize = 256;
/// How long a program may take no input although there is more.
const MAX_STALL: Duration = Duration::from_secs(60);
const CHUNK: usize = 16 * 1024;
const CHECK: Duration = Duration::from_millis(100);
/// For the caller to open the stream of the terminal, which it does at once.
const OPENING_TIMEOUT: Duration = Duration::from_secs(10);
/// Windows starts by asking where the cursor is, and waits for the answer. The
/// other device should have no say in that.
const WHERE: &[u8] = b"\x1b[6n";
const HERE: &[u8] = b"\x1b[1;1R";
/// For the last output after the shell has ended.
const LAST_OUTPUT: Duration = Duration::from_millis(700);

/// Whether this computer can offer terminals at all, whatever is switched on.
pub fn availability() -> anyhow::Result<Availability> {
    match process::account()? {
        Account::Ordinary => Ok(Availability::Yes),
        Account::Administrator => Ok(Availability::Administrator),
        Account::Elevated => Ok(Availability::No),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Yes,
    /// Whoever gets a terminal can also become Administrator, without anybody
    /// at the screen noticing. People have to know that.
    Administrator,
    /// Punch runs as root, as Administrator or as a system service.
    No,
}

/// How a session came to be. Part of the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovedBy {
    Person,
    Unattended,
}

/// What a device had here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    Terminal,
    /// The pointer and the keyboard.
    Pointer,
}

/// One line of the log: who, when, how, and how it ended. Never what was typed
/// or shown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalRecord {
    pub id: String,
    /// Missing in older records, which are all about terminals.
    #[serde(default)]
    pub access: Access,
    pub time: DateTime<Utc>,
    pub device: String,
    /// The device's permanent public key.
    pub key: String,
    pub approved_by: ApprovedBy,
    /// Whether the device proved that a person was there.
    pub unlocked: bool,
    /// Missing in the record of the start.
    pub ended: Option<End>,
    pub seconds: u64,
}

/// A session in the log, which has to get its end. Without one, there is no
/// session.
pub(super) struct Record {
    record: TerminalRecord,
    began: Instant,
}

impl Record {
    pub async fn begin(
        session: &Session,
        access: Access,
        approved_by: ApprovedBy,
        unlocked: bool,
    ) -> anyhow::Result<Self> {
        let record = TerminalRecord {
            id: uuid::Uuid::new_v4().to_string(),
            access,
            time: Utc::now(),
            device: session.device.name.clone(),
            key: data_encoding::HEXLOWER.encode(&session.device.key),
            approved_by,
            unlocked,
            ended: None,
            seconds: 0,
        };
        crate::logger::append_log(LOG_FILE, record.clone())
            .await
            .context("the start could not be written to the log")?;
        let began = Instant::now();
        Ok(Self { record, began })
    }

    pub async fn end(mut self, end: End) -> anyhow::Result<()> {
        self.record.ended = Some(end);
        self.record.time = Utc::now();
        self.record.seconds = self.began.elapsed().as_secs();
        crate::logger::append_log(LOG_FILE, self.record).await
    }
}

/// Every terminal there was on this computer, and each time another device had
/// the pointer, oldest first.
pub async fn history() -> anyhow::Result<Vec<TerminalRecord>> {
    crate::logger::read_log(LOG_FILE).await
}

/// A caller that passed every check a machine can make.
pub(super) struct Prepared {
    size: PtySize,
    unlocked: bool,
    pub unattended: bool,
    administrator: bool,
    /// The only place for a terminal on this computer.
    _only: std::fs::File,
}

/// Check everything before a person is asked. The error is what the caller is
/// told, which is less than the log here says.
pub(super) async fn prepare(
    session: &mut Session,
    columns: u16,
    rows: u16,
) -> Result<Prepared, Reply> {
    let administrator = may_host()?;
    if !session.also_needs(&[Need::Hosting]).await {
        return Err(Reply::NotAllowed);
    }
    let size = checked_size(columns, rows).ok_or(Reply::NotAllowed)?;
    let id = session.device.id().to_string();
    if !may_ask(&id, Permission::Terminal) {
        return Err(Reply::Busy);
    }
    let only = only_one().map_err(|error| {
        tracing::debug!("no place for a terminal: {error:#}");
        Reply::Busy
    })?;
    let unlocked = prove_unlock(session, Permission::Terminal).await?;
    Ok(Prepared {
        size,
        unlocked,
        unattended: session.also_needs(&[Need::Unattended]).await,
        administrator,
        _only: only,
    })
}

/// Whether whoever controls this account could become Administrator.
pub(super) fn may_host() -> Result<bool, Reply> {
    match availability() {
        Ok(Availability::Yes) => Ok(false),
        Ok(Availability::Administrator) => Ok(true),
        Ok(Availability::No) => {
            tracing::warn!("control was refused: Punch runs with special rights");
            Err(Reply::NotAllowed)
        }
        Err(error) => {
            tracing::warn!("control was refused: {error:#}");
            Err(Reply::NotAllowed)
        }
    }
}

/// `false` if the device was paired without a key for that.
pub(super) async fn prove_unlock(session: &mut Session, wanted: Permission) -> Result<bool, Reply> {
    let Some(key) = session.device.unlock.clone() else {
        return Ok(false);
    };
    if matches!(is_unlocked(session, &key).await, Ok(true)) {
        return Ok(true);
    }
    tracing::warn!("{} did not prove an unlock", session.device.name);
    refused(session.device.id(), wanted);
    Err(Reply::NotAllowed)
}

fn checked_size(columns: u16, rows: u16) -> Option<PtySize> {
    let valid = 1..=1000;
    (valid.contains(&columns) && valid.contains(&rows)).then_some(PtySize {
        rows,
        cols: columns,
        pixel_width: 0,
        pixel_height: 0,
    })
}

/// Held as long as a terminal runs or somebody is asked about one.
fn only_one() -> anyhow::Result<std::fs::File> {
    let path = private_fs::state_directory(false)?.join(LOCK_FILE);
    let file = match private_fs::open(&path, true) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            private_fs::open(&path, false)?
        }
        file => file?,
    };
    file.try_lock()
        .map_err(|_| anyhow::anyhow!("another terminal is open already"))?;
    Ok(file)
}

async fn is_unlocked(session: &mut Session, key: &[u8]) -> anyhow::Result<bool> {
    let challenge = rand::random();
    wire::send(&mut session.send, &Reply::Unlock { challenge }).await?;
    let answer = wire::recv::<Unlocked>(&mut session.recv);
    let answer = tokio::time::timeout(UNLOCK_TIMEOUT, answer).await??;
    let message = unlock::message(&*export(&session.connection, "punch unlock")?, &challenge);
    let signature = answer.signature.unwrap_or_default();
    Ok(unlock::verify(key, &message, &signature))
}

impl Prepared {
    pub fn question(self, asked: Asked) -> TerminalRequest {
        TerminalRequest {
            asked,
            prepared: self,
        }
    }

    pub async fn run_unattended(self, mut session: Session) -> anyhow::Result<()> {
        wire::send(&mut session.send, &Reply::Accepted).await?;
        if let Err(error) = session.go_direct().await {
            session.close().await;
            return Err(error);
        }
        let context = session.context.clone();
        host(session, self, ApprovedBy::Unattended, &context)
            .await
            .map(drop)
    }
}

/// A paired device wants a terminal of this computer.
pub struct TerminalRequest {
    asked: Asked,
    prepared: Prepared,
}

impl From<TerminalRequest> for Incoming {
    fn from(request: TerminalRequest) -> Self {
        Self::Terminal(request)
    }
}

impl TerminalRequest {
    pub(super) fn asked(&self) -> &Asked {
        &self.asked
    }

    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    /// Whether the other device proved just now that a person is there.
    pub fn is_unlocked(&self) -> bool {
        self.prepared.unlocked
    }

    /// Whether this account can become Administrator. Say so when asking.
    pub fn is_administrator(&self) -> bool {
        self.prepared.administrator
    }

    /// The longest that the session can last, in minutes.
    pub fn max_minutes(&self) -> anyhow::Result<u32> {
        Ok(self.asked.session.devices.settings()?.max_minutes)
    }

    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        self.asked.gone().await;
    }

    /// Somebody at this computer approved exactly this session. Runs it to its
    /// end. Cancelling the context stops it.
    pub async fn accept(self, context: &OperationContext) -> anyhow::Result<End> {
        let session = self.asked.accept().await?;
        host(session, self.prepared, ApprovedBy::Person, context).await
    }

    pub async fn decline(self) {
        self.asked.decline().await;
    }
}

/// Run one terminal, with its records in the log.
async fn host(
    session: Session,
    prepared: Prepared,
    approved_by: ApprovedBy,
    context: &OperationContext,
) -> anyhow::Result<End> {
    let record = Record::begin(&session, Access::Terminal, approved_by, prepared.unlocked);
    let record = match record.await {
        Ok(record) => record,
        Err(error) => {
            session.end(End::Failed).await;
            return Err(error);
        }
    };
    let id = record.record.id.clone();
    let result = async {
        let settings = session.devices.settings()?;
        // Time has passed since these were checked, so check them again.
        anyhow::ensure!(
            session.is_allowed().await && availability()? != Availability::No,
            "the device is no longer allowed to do this"
        );
        let limits = Limits {
            idle: Duration::from_secs(60 * u64::from(settings.idle_minutes)),
            total: Duration::from_secs(60 * u64::from(settings.max_minutes)),
        };
        context.emit(SessionEvent::TerminalOpened {
            id: id.clone(),
            device: session.device.name.clone(),
            minutes: settings.max_minutes,
        });
        run(
            &session,
            prepared.unattended,
            prepared.size,
            limits,
            context,
        )
        .await
    }
    .await;

    // The programs have ended by now, however it came to this.
    let end = *result.as_ref().unwrap_or(&End::Failed);
    session.end(end).await;
    // First, because an app shows the log once it hears of the end.
    let written = record.end(end).await;
    context.emit(SessionEvent::TerminalClosed { id, end });
    written?;
    result
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    idle: Duration,
    total: Duration,
}

struct Terminal {
    /// Dropping it closes the terminal, which some programs only notice then.
    master: Option<Box<dyn MasterPty + Send>>,
    processes: Processes,
    output: mpsc::Receiver<Vec<u8>>,
    input: mpsc::Sender<Vec<u8>>,
}

impl Terminal {
    fn open(size: PtySize) -> anyhow::Result<Self> {
        let pair = process::open_pty(size)?;
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(process::shell()?)?;
        let processes = Processes::new(child)?;
        drop(pair.slave);

        // Reading and writing a terminal blocks, so each has its own thread.
        let (sender, output) = mpsc::channel(WAITING);
        std::thread::spawn(move || {
            let mut buffer = vec![0; CHUNK];
            let mut first = true;
            while let Ok(count @ 1..) = reader.read(&mut buffer) {
                let mut output = &buffer[..count];
                if std::mem::take(&mut first) && cfg!(windows) {
                    output = output.strip_prefix(WHERE).unwrap_or(output);
                }
                if sender.blocking_send(output.to_vec()).is_err() {
                    break;
                }
            }
        });
        if cfg!(windows) {
            writer.write_all(HERE)?;
        }
        let (input, mut receiver) = mpsc::channel::<Vec<u8>>(WAITING_INPUT);
        std::thread::spawn(move || {
            while let Some(bytes) = receiver.blocking_recv() {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            master: Some(pair.master),
            processes,
            output,
            input,
        })
    }
}

/// After [`Devices::stop_terminals`], the device may ask again.
fn still_allowed(session: &Session, unattended: bool) -> bool {
    let mut needs = vec![Need::Permission(Permission::Terminal), Need::Hosting];
    if unattended {
        needs.push(Need::Unattended);
    }
    let (devices, id) = (&session.devices, session.device.id());
    devices.admit(id, &needs).is_some()
}

async fn run(
    session: &Session,
    unattended: bool,
    size: PtySize,
    limits: Limits,
    context: &OperationContext,
) -> anyhow::Result<End> {
    let pass = session.pass();
    let connection = &session.connection;
    let stopped = context.cancellation_token();
    let program_stopped = session.context.cancellation_token();
    // Whatever goes on below, any of these ends it.
    let interrupted = async {
        tokio::select! {
            biased;
            () = pass.ended() => match still_allowed(session, unattended) {
                true => End::Stopped,
                false => End::Revoked,
            },
            () = stopped.cancelled() => End::Stopped,
            () = program_stopped.cancelled() => End::Stopped,
            reason = connection.closed() => {
                tracing::debug!(%reason, "the other device went away");
                End::Left
            }
        }
    };
    tokio::pin!(interrupted);
    let finish = Instant::now() + limits.total;

    // Not the stream of the questions: only this one is for the terminal. The
    // shell starts after it, so that a yes cannot be saved up for later.
    let opened = tokio::time::timeout(OPENING_TIMEOUT, connection.accept_bi());
    let (mut send, mut recv) = tokio::select! {
        biased;
        end = &mut interrupted => return Ok(end),
        opened = opened => opened.context("the other device did not open the terminal")??,
    };
    let mut terminal = Terminal::open(size)?;
    let last_input = watch::Sender::new(Instant::now());
    let mut typed = last_input.subscribe();
    // Not part of the work below, which can be stuck when nobody reads.
    let over = async {
        loop {
            let idle = *typed.borrow_and_update() + limits.idle;
            tokio::select! {
                () = tokio::time::sleep_until(finish.into()) => return End::TimeUp,
                () = tokio::time::sleep_until(idle.into()) => return End::Idle,
                Ok(()) = typed.changed() => {}
            }
        }
    };
    let mut watching = context.watcher().map(|show| (show, Filter::default()));
    let mut check = tokio::time::interval(CHECK);
    let (frames, mut from_caller) = mpsc::channel(WAITING);
    let reading = async move {
        loop {
            // Reading a frame cannot be interrupted halfway, so it is not part
            // of the big choice below.
            match FromCaller::read(&mut recv).await {
                Ok(frame) => {
                    if matches!(frame, FromCaller::Input(_)) {
                        last_input.send_replace(Instant::now());
                    }
                    if frames.send(frame).await.is_err() {
                        return std::future::pending::<()>().await;
                    }
                }
                Err(_) => return std::future::pending::<()>().await,
            }
        }
    };
    let serving = async {
        // What the program does not take, and since when.
        let mut unread: Option<(Vec<u8>, Instant)> = None;
        loop {
            tokio::select! {
                Some(bytes) = terminal.output.recv() => {
                    if let Some((show, filter)) = &mut watching {
                        show(filter.feed(&bytes));
                    }
                    FromHost::Output(bytes).write(&mut send).await?;
                }
                frame = from_caller.recv(), if unread.is_none() => match frame {
                    Some(FromCaller::Input(bytes)) => {
                        // Leaving out the middle could turn it into another
                        // command.
                        if let Err(TrySendError::Full(bytes)) = terminal.input.try_send(bytes) {
                            unread = Some((bytes, Instant::now()));
                        }
                    }
                    Some(FromCaller::Resize { columns, rows }) => {
                        let size = checked_size(columns, rows);
                        if let (Some(size), Some(master)) = (size, &mut terminal.master) {
                            master.resize(size)?;
                        }
                    }
                    Some(FromCaller::Leave) | None => return anyhow::Ok(End::Left),
                },
                _ = check.tick() => {
                    if let Some((bytes, since)) = unread.take() {
                        if let Err(TrySendError::Full(bytes)) = terminal.input.try_send(bytes) {
                            if since.elapsed() > MAX_STALL {
                                tracing::warn!("ended: a program did not read what was typed");
                                return Ok(End::Failed);
                            }
                            unread = Some((bytes, since));
                        }
                    }
                    if terminal.processes.shell_has_ended()? {
                        return Ok(End::Exited);
                    }
                }
            }
        }
    };
    let end = tokio::select! {
        biased;
        end = &mut interrupted => Ok(end),
        end = over => Ok(end),
        end = serving => end,
        () = reading => Ok(End::Left),
    };

    // First the programs, then the good manners.
    terminal.processes.end().await;
    let master = terminal.master.take();
    // Windows waits here until all output was read, which happens below or once
    // `terminal` is gone.
    tokio::task::spawn_blocking(move || drop(master));
    let end = end?;
    let farewell = async {
        while let Some(bytes) = terminal.output.recv().await {
            if end == End::Exited {
                FromHost::Output(bytes).write(&mut send).await?;
            }
        }
        anyhow::Ok(())
    };
    let _ = tokio::time::timeout(LAST_OUTPUT, farewell).await;
    let goodbye = async {
        FromHost::Ended(end).write(&mut send).await?;
        send.finish()?;
        let _ = send.stopped().await;
        anyhow::Ok(())
    };
    let _ = tokio::time::timeout(LAST_OUTPUT, goodbye).await;
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_shell_answers_and_its_programs_end_with_it() {
        let working = async {
            let size = checked_size(120, 30).unwrap();
            let mut terminal = Terminal::open(size).unwrap();
            assert!(!terminal.processes.shell_has_ended().unwrap());
            // What is typed is echoed, so the answer has to look different.
            let typed: &[u8] = match cfg!(windows) {
                true => b"echo punch$(1+1)works\r",
                false => b"echo punch$((1+1))works\r",
            };
            terminal.input.send(typed.to_vec()).await.unwrap();
            let mut seen = String::new();
            while !seen.contains("punch2works") {
                let output = terminal.output.recv().await.expect(&seen);
                seen.push_str(&String::from_utf8_lossy(&output));
                eprintln!("seen: {seen:?}");
            }
            assert!(!seen.starts_with("\u{1b}[6n"));
            terminal.processes.end().await;
            assert!(terminal.processes.shell_has_ended().unwrap());
            eprintln!("the shell has ended");
            let master = terminal.master.take();
            tokio::task::spawn_blocking(move || drop(master));
            while terminal.output.recv().await.is_some() {}
        };
        // PowerShell can take long to start on a busy computer.
        tokio::time::timeout(Duration::from_secs(60), working)
            .await
            .expect("timed out");
    }

    #[test]
    fn sizes_that_no_window_has_are_refused() {
        assert!(checked_size(80, 24).is_some());
        for (columns, rows) in [(0, 24), (80, 0), (1001, 24), (80, u16::MAX)] {
            assert!(checked_size(columns, rows).is_none());
        }
    }
}
