//! Letting a paired device use a terminal of this computer.
//!
//! This is full control of the user's account. Everything here is about who may
//! start it, when it ends, and that it can always be stopped. Nothing limits
//! what is done with it.

use super::pair::export;
use super::process::{self, Account, Processes};
use super::reach::{Asked, Incoming, Reply, Session, Unlocked};
use super::terminal::{End, FromCaller, FromHost};
use super::{unlock, wire, DeviceInfo, Need};
use crate::internal::private_fs;
use crate::{OperationContext, SessionEvent};
use anyhow::Context;
use chrono::{DateTime, Utc};
use portable_pty::{MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// For the person at the other device to unlock it.
const UNLOCK_TIMEOUT: Duration = Duration::from_secs(60);
const LOCK_FILE: &str = "terminal.lock";
const LOG_FILE: &str = "terminal.json";
/// Chunks of output that wait for the network. The program waits meanwhile.
const WAITING: usize = 8;
const CHUNK: usize = 16 * 1024;
const CHECK: Duration = Duration::from_millis(100);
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

/// One line of the log: who, when, how, and how it ended. Never what was typed
/// or shown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalRecord {
    pub id: String,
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

/// Every terminal there was on this computer, oldest first.
pub async fn history() -> anyhow::Result<Vec<TerminalRecord>> {
    crate::logger::read_log(LOG_FILE).await
}

/// How often a device was refused, and when it may ask again.
static REFUSALS: Mutex<Option<HashMap<String, (u32, Instant)>>> = Mutex::new(None);

fn refusals<T>(work: impl FnOnce(&mut HashMap<String, (u32, Instant)>) -> T) -> T {
    let mut refusals = REFUSALS.lock().unwrap_or_else(PoisonError::into_inner);
    work(refusals.get_or_insert_default())
}

fn refused(device: &str) {
    refusals(|all| {
        let entry = all.entry(device.into()).or_insert((0, Instant::now()));
        entry.0 += 1;
        let pause = if entry.0 >= 3 { 600 } else { 30 };
        entry.1 = Instant::now() + Duration::from_secs(pause);
    });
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
    let administrator = match availability() {
        Ok(Availability::Yes) => false,
        Ok(Availability::Administrator) => true,
        Ok(Availability::No) => {
            tracing::warn!("a terminal was refused: Punch runs with special rights");
            return Err(Reply::NotAllowed);
        }
        Err(error) => {
            tracing::warn!("a terminal was refused: {error:#}");
            return Err(Reply::NotAllowed);
        }
    };
    if !session.also_needs(&[Need::Hosting]).await {
        return Err(Reply::NotAllowed);
    }
    let size = checked_size(columns, rows).ok_or(Reply::NotAllowed)?;
    let id = session.device.id().to_string();
    if refusals(|all| all.get(&id).is_some_and(|it| it.1 > Instant::now())) {
        return Err(Reply::Busy);
    }
    let only = only_one().map_err(|error| {
        tracing::debug!("no place for a terminal: {error:#}");
        Reply::Busy
    })?;
    let unlocked = match session.device.unlock.clone() {
        None => false,
        Some(key) => match is_unlocked(session, &key).await {
            Ok(true) => true,
            _ => {
                tracing::warn!("{} did not prove an unlock", session.device.name);
                refused(&id);
                return Err(Reply::NotAllowed);
            }
        },
    };
    Ok(Prepared {
        size,
        unlocked,
        unattended: session.also_needs(&[Need::Unattended]).await,
        administrator,
        _only: only,
    })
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
        refusals(|all| all.remove(self.asked.session.device.id()));
        let session = self.asked.accept().await?;
        host(session, self.prepared, ApprovedBy::Person, context).await
    }

    pub async fn decline(self) {
        refused(self.asked.session.device.id());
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
    let began = Instant::now();
    let mut record = TerminalRecord {
        id: uuid::Uuid::new_v4().to_string(),
        time: Utc::now(),
        device: session.device.name.clone(),
        key: data_encoding::HEXLOWER.encode(&session.device.key),
        approved_by,
        unlocked: prepared.unlocked,
        ended: None,
        seconds: 0,
    };
    let result = async {
        // Without a record of it, there is no session.
        crate::logger::append_log(LOG_FILE, record.clone())
            .await
            .context("the start could not be written to the log")?;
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
            id: record.id.clone(),
            device: record.device.clone(),
            minutes: settings.max_minutes,
        });
        run(&session, prepared.size, limits, context).await
    }
    .await;

    // The programs have ended by now, however it came to this.
    let end = *result.as_ref().unwrap_or(&End::Failed);
    session.connection.close(end.code(), b"terminal ended");
    session.close().await;
    context.emit(SessionEvent::TerminalClosed {
        id: record.id.clone(),
        end,
    });
    record.ended = Some(end);
    record.time = Utc::now();
    record.seconds = began.elapsed().as_secs();
    crate::logger::append_log(LOG_FILE, record).await?;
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
        let pair = portable_pty::native_pty_system().openpty(size)?;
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
        let (input, mut receiver) = mpsc::channel::<Vec<u8>>(WAITING);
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

async fn run(
    session: &Session,
    size: PtySize,
    limits: Limits,
    context: &OperationContext,
) -> anyhow::Result<End> {
    let pass = session.pass();
    let mut terminal = Terminal::open(size)?;
    let connection = &session.connection;
    // Not the stream of the questions: only this one is for the terminal.
    let (mut send, mut recv) = connection.accept_bi().await?;

    let finish = Instant::now() + limits.total;
    let mut last_input = Instant::now();
    let mut check = tokio::time::interval(CHECK);
    let (frames, mut from_caller) = mpsc::channel(WAITING);
    let reading = async move {
        loop {
            // Reading a frame cannot be interrupted halfway, so it is not part
            // of the big choice below.
            match FromCaller::read(&mut recv).await {
                Ok(frame) => {
                    if frames.send(frame).await.is_err() {
                        return std::future::pending::<()>().await;
                    }
                }
                Err(_) => return std::future::pending::<()>().await,
            }
        }
    };
    let stopped = context.cancellation_token();
    let program_stopped = session.context.cancellation_token();
    let serving = async {
        loop {
            tokio::select! {
                Some(bytes) = terminal.output.recv() => {
                    FromHost::Output(bytes).write(&mut send).await?;
                }
                frame = from_caller.recv() => match frame {
                    Some(FromCaller::Input(bytes)) => {
                        last_input = Instant::now();
                        // Never waits for a program that does not read.
                        if terminal.input.try_send(bytes).is_err() {
                            tracing::debug!("input was dropped: the program does not read it");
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
                    if terminal.processes.shell_has_ended()? {
                        return Ok(End::Exited);
                    }
                    if Instant::now() >= finish {
                        return Ok(End::TimeUp);
                    }
                    if last_input.elapsed() >= limits.idle {
                        return Ok(End::Idle);
                    }
                }
            }
        }
    };
    let end = tokio::select! {
        biased;
        () = pass.ended() => Ok(End::Revoked),
        () = stopped.cancelled() => Ok(End::Stopped),
        () = program_stopped.cancelled() => Ok(End::Stopped),
        reason = connection.closed() => {
            tracing::debug!(%reason, "the other device went away");
            Ok(End::Left)
        }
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
            }
            assert!(!seen.starts_with("\u{1b}[6n"));
            terminal.processes.end().await;
            assert!(terminal.processes.shell_has_ended().unwrap());
            let master = terminal.master.take();
            tokio::task::spawn_blocking(move || drop(master));
            while terminal.output.recv().await.is_some() {}
        };
        tokio::time::timeout(Duration::from_secs(20), working)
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
