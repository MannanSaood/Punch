//! Sessions between devices that are paired already.
//!
//! A device that wants to be reached waits at the server under one secret name
//! for each device it knows. Both prove that they know the link key before they
//! exchange addresses. On the direct connection both prove who they are, and
//! only then the caller says what it wants.

use super::clipboard::{About, ClipboardRequest};
use super::find::{Battery, RingRequest};
use super::mirror::NotifyRequest;
use super::pair::{check_proof, export, prove, Role};
use super::unlock::{self, UnlockKey};
use super::{wire, Device, DeviceInfo, Devices, Need, Pass, Permission};
use crate::chat;
use crate::code::PairingCode;
use crate::forward::{ForwardOffer, ForwardProtocol, LocalPorts};
use crate::internal::peer::{Hosting, Joined, Patience, Purpose, CLOSE_DECLINED, CLOSE_FAILED};
use crate::internal::rendezvous::{Heard, Listener, RendezvousError};
use crate::safety;
use crate::transfer::{
    check_offer, fetch_files, offer, serve_files, Delivery, FileOffer, OnConflict, Prepared,
    Source, TransferMeta, Wanted,
};
use crate::{ConnectionResult, Failure, FailureKind, OperationContext, SessionEvent};
use anyhow::Context;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};

/// For a caller to prove itself, at the server and again on the connection.
const PROOF_TIMEOUT: Duration = Duration::from_secs(10);
/// For a person to answer. No answer means no.
pub const QUESTION_TIMEOUT: Duration = Duration::from_secs(120);
/// For the other device to say why it hung up.
const REASON_TIMEOUT: Duration = Duration::from_secs(2);
/// The caller waits a little longer, to be told so.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(150);
pub(super) const GOODBYE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SESSIONS: usize = 8;
const MAX_QUESTIONS: usize = 8;
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// How often port guessing may start for one device in [`GUESSING_PERIOD`].
const MAX_GUESSES: usize = 3;
const GUESSING_PERIOD: Duration = Duration::from_secs(5 * 60);
/// How many calls with notifications a device gets through within a minute.
const MAX_NOTIFIED: usize = 10;
/// Another device may be calling at this very moment.
const BUSY_RETRIES: u32 = 6;

const CLOSE_NOT_ALLOWED: u32 = 5;

/// What the caller wants. The only thing it can choose freely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Request {
    /// What may I do there?
    Look,
    Files {
        files: Vec<FileOffer>,
    },
    Port {
        port: u16,
    },
    Chat,
    Terminal {
        columns: u16,
        rows: u16,
    },
    /// The text follows once a person there said yes.
    Clipboard {
        bytes: u32,
        lines: u32,
        hidden: bool,
        /// Nobody sent it: it goes there because it was copied. So nobody there
        /// is asked either, and without a permission for that the answer is no.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        copied: bool,
        /// All of the text, if it is the address of a web page. So the person
        /// sees it before saying yes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<String>,
    },
    /// Make a sound there, to find it.
    Ring,
    /// Show notifications there. They follow once it agreed.
    Notify {
        bytes: u32,
    },
    /// Look for TVs there, and pass on what goes to one of them.
    Tv,
    /// See the screen of that phone, and use it.
    Phone,
    /// Use the keys for media there, or the pointer and the keyboard as well.
    Control {
        pointer: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Opening {
    pub proof: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    proof: String,
    request: Request,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Reply {
    NotAllowed,
    /// Too much is going on, or it was refused a moment ago.
    Busy,
    Declined,
    Accepted,
    /// All of it arrived and was taken.
    Received,
    View {
        view: View,
    },
    Port {
        protocol: ForwardProtocol,
    },
    /// Show that a person is there, by signing this.
    Unlock {
        #[serde(with = "super::hex")]
        challenge: [u8; 32],
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unlocked {
    #[serde(with = "super::hex_option")]
    pub signature: Option<Vec<u8>>,
}

/// What a device may do on another one, as that one tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub permissions: Vec<Permission>,
    pub ports: Vec<SharedPort>,
    /// Only for devices that may find this one, and only if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<Battery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedPort {
    pub port: u16,
    pub protocol: ForwardProtocol,
    pub name: String,
}

/// Why a call did not lead to a session. Programs can tell these apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallError {
    /// Off, not running Punch, or it no longer knows this device.
    NotReachable,
    NotAllowed,
    Busy,
    Declined,
    /// It was removed here while the call was going on.
    Removed,
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotReachable => {
                "the other device cannot be reached; Punch has to be open there (or `punch \
                 listen` running), and it must still be paired with this one"
            }
            Self::NotAllowed => "the other device does not allow that",
            Self::Busy => "the other device is busy, or refused a moment ago; try again later",
            Self::Declined => "the other device declined",
            Self::Removed => "the device was removed",
        })
    }
}

impl std::error::Error for CallError {}

// ─── NAMES AT THE SERVER ─────────────────────────────────────────────────────

/// Where `listener` waits for the device it shares this link key with. The name
/// is public to the server; the secret never leaves the two devices.
fn meeting_point(link: &[u8; 32], listener: &[u8; 32]) -> PairingCode {
    let hkdf = hkdf::Hkdf::<sha2::Sha256>::new(None, link);
    let derive = |label: &[u8]| {
        let mut key = zeroize::Zeroizing::new([0; 32]);
        hkdf.expand_multi_info(&[b"punch ", label, b" 1", listener], &mut *key)
            .expect("32 bytes is a valid HKDF length");
        data_encoding::HEXLOWER.encode(&*key)
    };
    PairingCode::between_devices(derive(b"box"), derive(b"box secret"))
}

/// See which of these devices could be called right now. This device's own names
/// are not needed for that.
pub async fn online(server: &str, devices: &Devices) -> anyhow::Result<Vec<String>> {
    let all = devices.all()?;
    let named: HashMap<_, _> = all
        .iter()
        .map(|it| (meeting_point(it.link(), &it.key).slot().to_string(), it))
        .collect();
    if named.is_empty() {
        return Ok(vec![]);
    }
    let mut asking = Listener::open(server, vec![]).await?;
    asking.check(named.keys().cloned().collect()).await?;
    let answer = tokio::time::timeout(PROOF_TIMEOUT, asking.hear());
    let Heard::Present(found) = answer.await.context("the server did not answer")?? else {
        anyhow::bail!("unexpected server message");
    };
    let found = found.iter().filter_map(|name| named.get(name));
    Ok(found.map(|device| device.id().to_string()).collect())
}

// ─── SHARED PORTS ────────────────────────────────────────────────────────────

/// A port of this device that one paired device may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub id: String,
    /// The [`DeviceInfo::id`] of the only device that may use it.
    pub device: String,
    pub port: u16,
    pub protocol: ForwardProtocol,
    pub name: String,
}

/// What is being shared right now. Ends with the program.
#[derive(Debug, Clone, Default)]
pub struct Shares(Arc<Sharing>);

#[derive(Default)]
struct Sharing {
    battery: std::sync::OnceLock<ReadBattery>,
    all: watch::Sender<Vec<Share>>,
    used: watch::Sender<HashMap<String, Use>>,
}

/// How a share is used right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Use {
    /// How many connected devices use it.
    pub calls: u32,
    /// How much went through it both ways, updated about once a second.
    pub bytes: u64,
}

/// Tells how full the battery is now. May block.
pub type ReadBattery = Arc<dyn Fn() -> Option<Battery> + Send + Sync>;

impl std::fmt::Debug for Sharing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sharing")
            .field("all", &self.all)
            .finish_non_exhaustive()
    }
}

impl Shares {
    /// Show the battery to devices that may find this one.
    pub fn show_battery(&self, read: ReadBattery) {
        let _ = self.0.battery.set(read);
    }

    async fn battery(&self) -> Option<Battery> {
        let read = Arc::clone(self.0.battery.get()?);
        let battery = tokio::task::spawn_blocking(move || read()).await;
        battery.ok().flatten().filter(|it| it.percent <= 100)
    }

    /// Share one port with one device. It also needs the permission.
    pub fn add(
        &self,
        device: &DeviceInfo,
        port: u16,
        protocol: ForwardProtocol,
        name: &str,
    ) -> anyhow::Result<Share> {
        anyhow::ensure!(port != 0, "port must be between 1 and 65535");
        let name = match name.trim() {
            "" => format!("Port {port}"),
            name => super::checked_name(name)?,
        };
        let share = Share {
            id: uuid::Uuid::new_v4().to_string(),
            device: device.id.clone(),
            port,
            protocol,
            name,
        };
        let mut result = Ok(share.clone());
        self.0.all.send_if_modified(|all| {
            let same = |it: &Share| it.device == share.device && it.port == port;
            if all.iter().any(same) {
                result = Err(anyhow::anyhow!("that port is already shared with it"));
            } else if all.iter().filter(|it| it.device == share.device).count() >= 32 {
                result = Err(anyhow::anyhow!("32 ports are already shared with it"));
            } else {
                all.push(share.clone());
            }
            result.is_ok()
        });
        result
    }

    /// Stop sharing, which also ends what uses the port.
    pub fn remove(&self, id: &str) {
        self.0
            .all
            .send_modify(|all| all.retain(|share| share.id != id));
        self.0.used.send_if_modified(|used| {
            used.get(id).is_some_and(|it| it.calls == 0) && used.remove(id).is_some()
        });
    }

    fn exists(&self, id: &str) -> bool {
        self.0.all.borrow().iter().any(|share| share.id == id)
    }

    pub fn list(&self) -> Vec<Share> {
        self.0.all.borrow().clone()
    }

    /// By [`Share::id`]. One that nobody has used is missing.
    pub fn used(&self) -> watch::Receiver<HashMap<String, Use>> {
        self.0.used.subscribe()
    }

    fn with(&self, device: &str) -> Vec<Share> {
        let all = self.0.all.borrow();
        let shares = all.iter().filter(|share| share.device == device);
        shares.cloned().collect()
    }

    async fn ended(&self, id: &str) {
        let mut all = self.0.all.subscribe();
        let gone = all.wait_for(|all| !all.iter().any(|share| share.id == id));
        let _ = gone.await;
    }
}

// ─── BEING CALLED ────────────────────────────────────────────────────────────

/// A question from a paired device. Dropping it means no.
pub enum Incoming {
    Files(FilesRequest),
    Chat(ChatRequest),
    Clipboard(ClipboardRequest),
    Ring(RingRequest),
    Notify(NotifyRequest),
    Tv(super::tv::TvRequest),
    Phone(super::phone::PhoneRequest),
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Terminal(super::shell::TerminalRequest),
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Control(super::controlled::ControlRequest),
}

impl Incoming {
    fn asked(&self) -> &Asked {
        match self {
            Self::Files(request) => &request.asked,
            Self::Chat(request) => &request.asked,
            Self::Clipboard(request) => &request.asked,
            Self::Ring(request) => &request.asked,
            Self::Notify(request) => &request.asked,
            Self::Tv(request) => &request.asked,
            Self::Phone(request) => &request.asked,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Self::Terminal(request) => request.asked(),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Self::Control(request) => &request.asked,
        }
    }

    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked().session.device)
    }

    /// Whether an answer still matters. Drop questions that are over: they keep
    /// others from being asked.
    pub fn is_open(&self) -> bool {
        let asked = self.asked();
        Instant::now() < asked.until && !asked.is_over()
    }
}

/// While this exists, paired devices can call this one.
pub struct Reachable {
    desk: Arc<Desk>,
    online: watch::Receiver<bool>,
    task: AbortHandle,
}

impl Drop for Reachable {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Reachable {
    /// Start listening. Every question arrives at the receiver. Cancelling the
    /// context also ends the sessions that came out of it.
    pub fn start(
        server: &str,
        devices: Devices,
        shares: Shares,
        context: OperationContext,
    ) -> (Self, mpsc::Receiver<Incoming>) {
        let (questions, receiver) = mpsc::channel(2 * MAX_QUESTIONS);
        let (online, watching) = watch::channel(false);
        let desk = Arc::new(Desk {
            devices,
            shares,
            context,
            questions,
            open: Mutex::default(),
            running: watch::Sender::new(0),
        });
        let reception = Reception {
            server: server.to_string(),
            desk: Arc::clone(&desk),
            online,
        };
        let task = tokio::spawn(reception.run()).abort_handle();
        let online = watching;
        let reachable = Self { desk, online, task };
        (reachable, receiver)
    }

    /// Whether the server knows about this device now, and every change of it.
    pub fn online(&self) -> watch::Receiver<bool> {
        self.online.clone()
    }

    /// Stop listening, and wait until everything has ended that ran without a
    /// person's answer. Cancel the context first, or it may take long.
    pub async fn finish(self) {
        self.task.abort();
        let _ = self.desk.running.subscribe().wait_for(|it| *it == 0).await;
    }
}

/// What all sessions of one [`Reachable`] have in common.
struct Desk {
    devices: Devices,
    shares: Shares,
    context: OperationContext,
    questions: mpsc::Sender<Incoming>,
    open: Mutex<Open>,
    /// How many calls are being served.
    running: watch::Sender<usize>,
}

/// Counts as one of [`Desk::running`].
struct Running(Arc<Desk>);

impl Running {
    fn new(desk: &Arc<Desk>) -> Self {
        desk.running.send_modify(|it| *it += 1);
        Self(Arc::clone(desk))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.running.send_modify(|it| *it -= 1);
    }
}

#[derive(Default)]
struct Open {
    /// By device id.
    sessions: HashMap<String, usize>,
    /// The devices that somebody is being asked about.
    questions: Vec<String>,
    /// The devices that want something now that nobody is asked about.
    unasked: Vec<String>,
    /// Devices whose calls led to nothing.
    strikes: HashMap<String, Strikes>,
    /// When port guessing was started for a device.
    guesses: HashMap<String, Vec<Instant>>,
    /// When a device showed notifications here.
    notified: HashMap<String, Vec<Instant>>,
}

impl Desk {
    fn open(&self) -> std::sync::MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn strike(&self, device: &str) {
        let mut open = self.open();
        let strikes = open.strikes.entry(device.to_string()).or_insert(Strikes {
            count: 0,
            until: Instant::now(),
        });
        strikes.count += 1;
        let pause = Duration::from_secs(1 << strikes.count.min(6));
        strikes.until = Instant::now() + pause.min(LONGEST_PAUSE);
    }

    /// Nobody is asked about notifications, so a device cannot fill the screen.
    fn may_notify(&self, device: &str) -> bool {
        let mut open = self.open();
        let calls = open.notified.entry(device.to_string()).or_default();
        calls.retain(|it| it.elapsed() < Duration::from_secs(60));
        let allowed = calls.len() < MAX_NOTIFIED;
        if allowed {
            calls.push(Instant::now());
        }
        allowed
    }

    /// Guessing ports sends thousands of packets to wherever a device says.
    fn may_guess(&self, device: &str) -> bool {
        let mut open = self.open();
        let guesses = open.guesses.entry(device.to_string()).or_default();
        guesses.retain(|it| it.elapsed() < GUESSING_PERIOD);
        let allowed = guesses.len() < MAX_GUESSES;
        if allowed {
            guesses.push(Instant::now());
        }
        allowed
    }
}

/// A place among the sessions or the questions, given back when dropped.
struct Place {
    desk: Arc<Desk>,
    device: String,
    kind: Kind,
}

#[derive(PartialEq)]
enum Kind {
    Session,
    Question,
    /// Text that was only copied, or a ring. It neither waits for questions nor
    /// keeps anybody from asking one.
    Unasked,
}

impl Place {
    fn session(desk: &Arc<Desk>, device: &str) -> Option<Self> {
        let mut open = desk.open();
        let count = open.sessions.entry(device.to_string()).or_default();
        if *count >= MAX_SESSIONS {
            return None;
        }
        *count += 1;
        Some(Self {
            desk: Arc::clone(desk),
            device: device.to_string(),
            kind: Kind::Session,
        })
    }

    fn question(desk: &Arc<Desk>, device: &str) -> Option<Self> {
        let mut open = desk.open();
        if open.questions.len() >= MAX_QUESTIONS || open.questions.iter().any(|it| it == device) {
            return None;
        }
        open.questions.push(device.to_string());
        Some(Self {
            desk: Arc::clone(desk),
            device: device.to_string(),
            kind: Kind::Question,
        })
    }

    fn unasked(desk: &Arc<Desk>, device: &str) -> Option<Self> {
        let mut open = desk.open();
        if open.unasked.len() >= MAX_QUESTIONS || open.unasked.iter().any(|it| it == device) {
            return None;
        }
        open.unasked.push(device.to_string());
        Some(Self {
            desk: Arc::clone(desk),
            device: device.to_string(),
            kind: Kind::Unasked,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut open = self.desk.open();
        if self.kind == Kind::Unasked {
            open.unasked.retain(|device| *device != self.device);
        } else if self.kind == Kind::Question {
            open.questions.retain(|device| *device != self.device);
        } else if let Some(count) = open.sessions.get_mut(&self.device) {
            *count -= 1;
            if *count == 0 {
                open.sessions.remove(&self.device);
            }
        }
    }
}

struct Strikes {
    count: u32,
    until: Instant,
}

struct Reception {
    server: String,
    desk: Arc<Desk>,
    online: watch::Sender<bool>,
}

impl Reception {
    async fn run(mut self) {
        let context = self.desk.context.clone();
        let cancelled = context.cancellation_token();
        tokio::select! {
            () = cancelled.cancelled() => {}
            () = self.keep_listening() => {}
        }
        self.online.send_replace(false);
    }

    async fn keep_listening(&mut self) {
        let mut pause = Duration::from_secs(1);
        // One connection is always ready, because opening it takes seconds.
        let mut ready = JoinSet::new();
        loop {
            let began = Instant::now();
            if let Err(error) = self.listen(&mut ready).await {
                tracing::debug!("not reachable for a moment: {error:#}");
            }
            self.online.send_replace(false);
            if began.elapsed() > LONGEST_PAUSE {
                pause = Duration::from_secs(1);
            }
            // Not all devices should come back at the same moment.
            tokio::time::sleep(pause.mul_f64(rand::random_range(0.5..1.0))).await;
            pause = (pause * 2).min(LONGEST_PAUSE);
        }
    }

    /// The device behind every name this one can be called by.
    fn names(&self) -> HashMap<String, Device> {
        let own = *self.desk.devices.public_key().as_bytes();
        let all = self.desk.devices.all().unwrap_or_default();
        let named = all.into_iter().map(|device| {
            let point = meeting_point(device.link(), &own);
            (point.slot().to_string(), device)
        });
        named.collect()
    }

    async fn listen(&mut self, ready: &mut JoinSet<Hosting>) -> anyhow::Result<()> {
        let mut changes = self.desk.devices.watch();
        let mut names = self.names();
        while names.is_empty() {
            changes.next().await;
            names = self.names();
        }
        let mut listener = Listener::open(&self.server, names.keys().cloned().collect()).await?;
        self.online.send_replace(true);
        loop {
            if ready.is_empty() {
                ready.spawn(prepare());
            }
            tokio::select! {
                heard = listener.hear() => if let Heard::Call(name) = heard? {
                    let met = match names.get(&name) {
                        Some(device) => self.answer(&mut listener, device, ready).await,
                        None => Ok(()),
                    };
                    listener.dismiss().await?;
                    met?;
                },
                () = changes.next() => {
                    let now = self.names();
                    if now.is_empty() {
                        return Ok(());
                    }
                    let same = now.len() == names.len() && now.keys().all(|it| names.contains_key(it));
                    names = now;
                    if !same {
                        listener.rename(names.keys().cloned().collect()).await?;
                    }
                }
            }
        }
    }

    pub(super) async fn answer(
        &mut self,
        listener: &mut Listener,
        device: &Device,
        ready: &mut JoinSet<Hosting>,
    ) -> anyhow::Result<()> {
        let id = device.id().to_string();
        let struck = |open: &Open| {
            let strikes = open.strikes.get(&id);
            strikes.is_some_and(|it| it.until > Instant::now())
        };
        if struck(&self.desk.open()) {
            return Ok(());
        }
        let Some(place) = Place::session(&self.desk, &id) else {
            return Ok(());
        };
        let own = *self.desk.devices.public_key().as_bytes();
        let point = meeting_point(device.link(), &own);
        let direct_only = self.desk.context.is_direct_only();
        // Not the caller's fault if this takes long, for example because an
        // earlier session still uses the only port.
        let taken = tokio::time::timeout(PROOF_TIMEOUT, ready.join_next()).await;
        let Ok(Some(Ok(mut hosting))) = taken else {
            tracing::debug!("a call came before a connection was ready");
            return Ok(());
        };
        let mut told = false;
        let meeting = async {
            let mut caller = listener.answer(&point).await?.context("wrong secret")?;
            told = true;
            hosting
                .introduce(&device.name, &mut caller, direct_only)
                .await
        };
        match tokio::time::timeout(PROOF_TIMEOUT, meeting).await {
            Ok(Ok(())) => {
                let running = Running::new(&self.desk);
                tokio::spawn(async move {
                    receive(hosting, place).await;
                    drop(running);
                });
            }
            failed => {
                tracing::debug!(?failed, "a call led to nothing");
                // If the device may know its address by now, the connection is
                // not used for anybody else.
                if !told {
                    ready.spawn(async { hosting });
                }
                self.desk.strike(&id);
            }
        }
        Ok(())
    }
}

async fn prepare() -> Hosting {
    loop {
        match Hosting::prepare(Purpose::Paired).await {
            Ok(hosting) => return hosting,
            // With a fixed port, only one session at a time is possible.
            Err(error) => tracing::debug!("cannot take calls yet: {error:#}"),
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// One caller that proved who it is, on this device.
pub(crate) struct Session {
    hosting: Hosting,
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
    pub device: Device,
    pub devices: Devices,
    pass: Pass,
    pub context: OperationContext,
    only_direct: bool,
    _place: Place,
}

async fn receive(hosting: Hosting, place: Place) {
    if let Err(error) = Box::pin(serve(hosting, place)).await {
        tracing::debug!("a call ended: {error:#}");
    }
}

/// Let the caller prove itself, look up what it may do, and do it or ask.
async fn serve(mut hosting: Hosting, place: Place) -> anyhow::Result<()> {
    let desk = Arc::clone(&place.desk);
    let context = desk.context.clone();
    let connection = match hosting.next(&(), Patience::None, &context).await {
        Ok(connection) => connection,
        Err(error) => {
            desk.strike(&place.device);
            return Err(error);
        }
    };
    let greeting = async {
        let (mut send, mut recv) = connection.open_bi().await?;
        desk.devices.refresh().await;
        let device = desk.devices.device(&place.device)?;
        let proof = prove(
            desk.devices.identity(),
            &connection,
            Role::Host,
            &device.key,
        )?;
        wire::send(&mut send, &Opening { proof }).await?;
        let call: Call = wire::recv(&mut recv).await?;
        let own = desk.devices.public_key();
        check_proof(&call.proof, &connection, Role::Guest, &own, &device.key)?;
        anyhow::Ok((send, recv, device, call.request))
    };
    let greeting = context.cancellable(async {
        tokio::time::timeout(PROOF_TIMEOUT, greeting)
            .await
            .context("the caller did not prove itself in time")?
    });
    let (mut send, recv, device, request) = match greeting.await {
        Ok(greeted) => greeted,
        Err(error) => {
            desk.strike(&place.device);
            connection.close(CLOSE_NOT_ALLOWED.into(), b"not allowed");
            hosting.close().await;
            return Err(error);
        }
    };
    desk.open().strikes.remove(&place.device);

    let permission = match request {
        Request::Look => None,
        Request::Files { .. } => Some(Permission::Files),
        Request::Port { .. } => Some(Permission::Ports),
        Request::Chat => Some(Permission::Chat),
        Request::Terminal { .. } => Some(Permission::Terminal),
        Request::Clipboard { .. } => Some(Permission::Clipboard),
        Request::Ring => Some(Permission::Find),
        Request::Notify { .. } => Some(Permission::Notifications),
        Request::Tv => Some(Permission::Tv),
        Request::Phone => Some(Permission::Phone),
        Request::Control { pointer: false } => Some(Permission::Media),
        Request::Control { pointer: true } => Some(Permission::Control),
    };
    let needs: Vec<_> = permission.map(Need::Permission).into_iter().collect();
    desk.devices.refresh().await;
    let Some(pass) = desk.devices.admit(device.id(), &needs) else {
        return refuse(hosting, &connection, &mut send, Reply::NotAllowed).await;
    };
    let mut session = Session {
        hosting,
        connection,
        send,
        recv,
        device,
        devices: desk.devices.clone(),
        pass,
        context,
        only_direct: false,
        _place: place,
    };
    match request {
        Request::Look => {
            let view = View {
                permissions: DeviceInfo::from(&session.device).permissions,
                ports: match session.device.grants.ports {
                    Some(_) => shared_ports(&desk.shares.with(session.device.id())),
                    None => vec![],
                },
                battery: match session.device.grants.find {
                    Some(_) => desk.shares.battery().await,
                    None => None,
                },
            };
            session.answer(Reply::View { view }).await;
        }
        Request::Port { port } => {
            let shares = desk.shares.with(session.device.id());
            match shares.into_iter().find(|share| share.port == port) {
                Some(share) => Box::pin(serve_port(session, share, &desk.shares)).await?,
                None => session.answer(Reply::NotAllowed).await,
            }
        }
        Request::Files { files } => {
            let files = check_offer(files)?;
            ask(&desk, session, Permission::Files, |asked| {
                Incoming::Files(FilesRequest {
                    asked,
                    files,
                    unasked: false,
                })
            })
            .await;
        }
        Request::Chat => {
            ask(&desk, session, Permission::Chat, |asked| {
                Incoming::Chat(ChatRequest { asked })
            })
            .await;
        }
        Request::Clipboard {
            bytes,
            lines,
            hidden,
            copied,
            link,
        } => {
            if copied && !DeviceInfo::from(&session.device).unasked_text {
                session.answer(Reply::NotAllowed).await;
                return Ok(());
            }
            let about = About {
                bytes,
                lines,
                hidden,
                link,
            };
            anyhow::ensure!(!copied || about.link.is_none(), UNEXPECTED);
            anyhow::ensure!(about.is_possible(), UNEXPECTED);
            if copied {
                let Some(place) = Place::unasked(&desk, session.device.id()) else {
                    session.answer(Reply::Busy).await;
                    return Ok(());
                };
                let asked = Asked::new(session, Permission::Clipboard, place);
                let request = ClipboardRequest {
                    asked,
                    about,
                    copied,
                    unasked: false,
                };
                let _ = desk.questions.try_send(Incoming::Clipboard(request));
                return Ok(());
            }
            ask(&desk, session, Permission::Clipboard, |asked| {
                Incoming::Clipboard(ClipboardRequest {
                    asked,
                    about,
                    copied: false,
                    unasked: false,
                })
            })
            .await;
        }
        Request::Ring => {
            let Some(place) = Place::unasked(&desk, session.device.id()) else {
                session.answer(Reply::Busy).await;
                return Ok(());
            };
            let asked = Asked::new(session, Permission::Find, place);
            let _ = desk
                .questions
                .try_send(Incoming::Ring(RingRequest { asked }));
        }
        Request::Tv => {
            let Some(place) = Place::unasked(&desk, session.device.id()) else {
                session.answer(Reply::Busy).await;
                return Ok(());
            };
            let asked = Asked::new(session, Permission::Tv, place);
            let _ = desk
                .questions
                .try_send(Incoming::Tv(super::tv::TvRequest { asked }));
        }
        Request::Phone => {
            ask(&desk, session, Permission::Phone, |asked| {
                Incoming::Phone(super::phone::PhoneRequest { asked })
            })
            .await;
        }
        Request::Notify { bytes } => {
            anyhow::ensure!((1..=super::mirror::MAX_BYTES).contains(&bytes), UNEXPECTED);
            if !desk.may_notify(session.device.id()) {
                session.answer(Reply::Busy).await;
                return Ok(());
            }
            let Some(place) = Place::unasked(&desk, session.device.id()) else {
                session.answer(Reply::Busy).await;
                return Ok(());
            };
            let asked = Asked::new(session, Permission::Notifications, place);
            let _ = desk
                .questions
                .try_send(Incoming::Notify(NotifyRequest { asked, bytes }));
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Request::Terminal { columns, rows } => {
            let prepared = super::shell::prepare(&mut session, columns, rows).await;
            match prepared {
                Err(reply) => session.answer(reply).await,
                Ok(prepared) if prepared.unattended => {
                    Box::pin(prepared.run_unattended(session)).await?;
                }
                Ok(prepared) => {
                    ask(&desk, session, Permission::Terminal, |asked| {
                        Incoming::Terminal(prepared.question(asked))
                    })
                    .await;
                }
            }
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Request::Control { pointer } => {
            use super::controlled::{check, ControlRequest};
            match check(&mut session, pointer).await {
                Err(reply) => session.answer(reply).await,
                Ok(checked) if pointer => {
                    ask(&desk, session, Permission::Control, |asked| {
                        Incoming::Control(ControlRequest { asked, checked })
                    })
                    .await;
                }
                Ok(checked) => {
                    let Some(place) = Place::unasked(&desk, session.device.id()) else {
                        session.answer(Reply::Busy).await;
                        return Ok(());
                    };
                    let asked = Asked::new(session, Permission::Media, place);
                    let request = ControlRequest { asked, checked };
                    let _ = desk.questions.try_send(Incoming::Control(request));
                }
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        Request::Terminal { .. } | Request::Control { .. } => {
            session.answer(Reply::NotAllowed).await
        }
    }
    Ok(())
}

fn shared_ports(shares: &[Share]) -> Vec<SharedPort> {
    let port = |share: &Share| SharedPort {
        port: share.port,
        protocol: share.protocol,
        name: share.name.clone(),
    };
    shares.iter().map(port).collect()
}

async fn refuse(
    hosting: Hosting,
    connection: &Connection,
    send: &mut SendStream,
    reply: Reply,
) -> anyhow::Result<()> {
    let _ = say(send, &reply).await;
    connection.close(CLOSE_DECLINED.into(), b"refused");
    hosting.close().await;
    Ok(())
}

/// Send the last message and wait until it has arrived.
async fn say(send: &mut SendStream, reply: &Reply) -> anyhow::Result<()> {
    let saying = async {
        wire::send(send, reply).await?;
        send.finish()?;
        let _ = send.stopped().await;
        Ok(())
    };
    tokio::time::timeout(GOODBYE_TIMEOUT, saying).await?
}

/// How often a person refused a device something, and when it may ask again.
static REFUSALS: Mutex<Option<HashMap<Refused, (u32, Instant)>>> = Mutex::new(None);

/// A device and what it wanted.
type Refused = (String, Permission);

pub(super) fn refusals<T>(work: impl FnOnce(&mut HashMap<Refused, (u32, Instant)>) -> T) -> T {
    let mut refusals = REFUSALS.lock().unwrap_or_else(PoisonError::into_inner);
    work(refusals.get_or_insert_default())
}

/// Nobody should be worn down by questions until they say yes.
pub(super) fn refused(device: &str, wanted: Permission) {
    refusals(|all| {
        let entry = all
            .entry((device.into(), wanted))
            .or_insert((0, Instant::now()));
        entry.0 += 1;
        let pause = if entry.0 >= 3 { 600 } else { 30 };
        entry.1 = Instant::now() + Duration::from_secs(pause);
    });
}

/// Like a refusal, but short, and nobody's.
fn pause(device: &str, wanted: Permission) {
    let end = Instant::now() + Duration::from_secs(10);
    refusals(|all| {
        let entry = all.entry((device.into(), wanted)).or_insert((0, end));
        entry.1 = entry.1.max(end);
    });
}

pub(super) fn may_ask(device: &str, wanted: Permission) -> bool {
    let key = (device.to_string(), wanted);
    refusals(|all| all.get(&key).is_none_or(|it| it.1 <= Instant::now()))
}

/// Put a question to the person, if there is room for one.
async fn ask(
    desk: &Arc<Desk>,
    session: Session,
    wanted: Permission,
    question: impl FnOnce(Asked) -> Incoming,
) {
    if !may_ask(session.device.id(), wanted) {
        return session.answer(Reply::Busy).await;
    }
    let Some(place) = Place::question(desk, session.device.id()) else {
        return session.answer(Reply::Busy).await;
    };
    let asked = Asked::new(session, wanted, place);
    // There is room for every question that got a place. If nobody listens any
    // more, dropping it tells the caller.
    let _ = desk.questions.try_send(question(asked));
}

impl Session {
    /// The last word to this caller.
    pub(super) async fn answer(mut self, reply: Reply) {
        let _ = refuse(self.hosting, &self.connection, &mut self.send, reply).await;
    }

    /// From now on, the session also depends on these.
    pub async fn also_needs(&mut self, needs: &[Need]) -> bool {
        self.devices.refresh().await;
        match self.devices.admit(self.device.id(), needs) {
            Some(pass) => {
                self.pass.marks.extend(pass.marks);
                true
            }
            None => false,
        }
    }

    pub async fn is_allowed(&self) -> bool {
        self.devices.refresh().await;
        self.pass.holds()
    }

    pub fn pass(&self) -> Pass {
        self.pass.clone()
    }

    /// The device is allowed to do something now, so look for a direct path
    /// with every means.
    /// If only direct connections are allowed, wait for that. Call this before
    /// anything of the session is sent.
    pub async fn go_direct(&self) -> anyhow::Result<()> {
        let allowed = self._place.desk.may_guess(self.device.id());
        self.hosting.decide_guessing(allowed);
        let direct = self
            .hosting
            .require_direct(&self.connection, self.only_direct, &self.context);
        let direct = self.context.cancellable(direct);
        while_allowed(&self.pass, &self.connection, direct).await
    }

    /// Never through a relay, whatever the settings here and there say. Call it
    /// before [`Session::go_direct`], and watch [`relayed`] after that.
    pub(super) fn only_direct(&mut self) {
        self.only_direct = true;
    }

    /// Do `work` for as long as the device is allowed to.
    async fn while_allowed<T>(
        &self,
        work: impl Future<Output = anyhow::Result<T>>,
    ) -> anyhow::Result<T> {
        while_allowed(&self.pass, &self.connection, work).await
    }

    pub async fn close(self) {
        self.hosting.close().await;
    }

    /// The other side hears why.
    pub async fn end(self, end: super::terminal::End) {
        self.connection.close(end.code(), b"ended");
        self.close().await;
    }
}

/// Resolves once what is sent goes through a relay.
pub(super) async fn relayed(connection: &Connection) {
    let is_relayed = || {
        let paths = connection.paths();
        let is_relayed = paths.iter().any(|it| it.is_selected() && it.is_relay());
        is_relayed
    };
    while !is_relayed() {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

pub(crate) async fn while_allowed<T>(
    pass: &Pass,
    connection: &Connection,
    work: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    tokio::select! {
        biased;
        () = pass.ended() => {
            connection.close(CLOSE_NOT_ALLOWED.into(), b"not allowed");
            Err(CallError::Removed.into())
        }
        done = work => done,
    }
}

/// A caller that waits for a person's answer.
pub(crate) struct Asked {
    pub session: Session,
    wanted: Permission,
    _question: Place,
    until: Instant,
}

impl Asked {
    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        tokio::select! {
            () = tokio::time::sleep_until(self.until.into()) => {}
            () = self.session.pass.ended() => {}
            _ = self.session.connection.closed() => {}
        }
    }

    /// A person said yes.
    pub async fn accept(self) -> anyhow::Result<Session> {
        refusals(|all| all.remove(&(self.session.device.id().to_string(), self.wanted)));
        self.let_in().await
    }

    fn new(session: Session, wanted: Permission, place: Place) -> Self {
        Self {
            session,
            wanted,
            _question: place,
            until: Instant::now() + QUESTION_TIMEOUT,
        }
    }

    /// The same, but nobody was asked. So earlier refusals still count.
    pub(super) async fn let_in(mut self) -> anyhow::Result<Session> {
        let session = &mut self.session;
        let refusal = if Instant::now() >= self.until {
            "it is too late to answer"
        } else if !session.is_allowed().await {
            "the device is no longer allowed to do this"
        } else if wire::send(&mut session.send, &Reply::Accepted)
            .await
            .is_err()
        {
            "the other device has left"
        } else {
            return match session.go_direct().await {
                Ok(()) => Ok(self.session),
                Err(error) => {
                    self.session.close().await;
                    Err(error)
                }
            };
        };
        self.session.answer(Reply::Declined).await;
        anyhow::bail!(refusal)
    }

    /// The device itself gave up, or may not ask any more. No answer is not a
    /// refusal then.
    fn is_over(&self) -> bool {
        self.session.connection.close_reason().is_some() || !self.session.pass.holds()
    }

    pub async fn decline(self) {
        if !self.is_over() {
            refused(self.session.device.id(), self.wanted);
        }
        self.session.answer(Reply::Declined).await;
    }

    /// This device cannot do that at all, and nobody was asked. So the pause is
    /// short and does not grow. It only keeps a program from asking without end.
    pub(super) async fn turn_away(self) {
        pause(self.session.device.id(), self.wanted);
        self.say(Reply::Declined).await;
    }

    /// For what nobody is asked about, so it says nothing about what comes next.
    pub(super) async fn say(self, reply: Reply) {
        // The next one may come as soon as the device hears the answer.
        drop(self._question);
        self.session.answer(reply).await;
    }
}

/// A paired device wants to send files.
pub struct FilesRequest {
    asked: Asked,
    files: Vec<TransferMeta>,
    /// Nobody will be asked.
    unasked: bool,
}

impl FilesRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    pub fn files(&self) -> &[TransferMeta] {
        &self.files
    }

    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        self.asked.gone().await;
    }

    /// Whether they are only pictures, sound, video and plain text.
    pub fn is_plain(&self) -> bool {
        self.files.iter().all(TransferMeta::is_plain)
    }

    /// Whether this device may send them without anybody being asked. If so, the
    /// session ends when that is turned off.
    pub async fn needs_no_answer(&mut self) -> bool {
        let needs = [Need::UnaskedFiles];
        self.unasked = self.is_plain() && self.asked.session.also_needs(&needs).await;
        self.unasked
    }

    /// Fetch the chosen files. Progress is reported to `context`.
    pub async fn accept(
        self,
        folder: &Path,
        chosen: &[usize],
        conflict: OnConflict,
        context: &OperationContext,
    ) -> anyhow::Result<Vec<PathBuf>> {
        let wanted = Wanted::new(&self.files, chosen, folder, conflict)?;
        let wanted = wanted
            .sent_by(&self.asked.session.device.key)
            .unasked(self.unasked);
        self.record(chosen, &folder.to_string_lossy()).await?;
        tokio::fs::create_dir_all(folder).await?;
        let session = match self.unasked {
            true => self.asked.let_in().await?,
            false => self.asked.accept().await?,
        };
        let fetching = fetch_files(&wanted, &session.connection, context);
        let fetching = session.context.cancellable(fetching);
        let result = session.while_allowed(fetching).await;
        session.close().await;
        result
    }

    pub async fn decline(self) -> anyhow::Result<()> {
        let recorded = match self.asked.is_over() {
            true => Ok(()),
            false => self.record(&[], "").await,
        };
        self.asked.decline().await;
        recorded
    }

    async fn record(&self, chosen: &[usize], folder: &str) -> anyhow::Result<()> {
        let device = &self.asked.session.device;
        for (index, meta) in self.files.iter().enumerate() {
            let sender = data_encoding::HEXLOWER.encode(&device.key);
            let consent = safety::TransferConsent::of(meta, &sender);
            let accepted = chosen.contains(&index);
            let folder = if accepted { folder } else { "" };
            let size = meta.total_size;
            let decision = match (accepted, self.unasked) {
                (true, true) => "accepted without asking",
                (true, false) => "accepted",
                (false, _) => "rejected",
            };
            safety::log_decision(&consent, size, decision, folder, &device.name).await?;
        }
        Ok(())
    }
}

/// A paired device wants to chat.
pub struct ChatRequest {
    asked: Asked,
}

impl ChatRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    pub async fn gone(&self) {
        self.asked.gone().await;
    }

    pub async fn decline(self) {
        self.asked.decline().await;
    }

    /// Chat until either side leaves. The end of `reader` means that this side
    /// does.
    pub async fn accept<R, W>(
        self,
        log: bool,
        mut reader: R,
        mut writer: W,
        context: &OperationContext,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let session = self.asked.accept().await?;
        let log = log.then_some(session.device.name.as_str());
        let talking = chat::with_device(
            &session.connection,
            chat::Role::Host,
            log,
            &mut reader,
            &mut writer,
            context,
        );
        let talking = session.context.cancellable(talking);
        let result = session.while_allowed(talking).await;
        session.close().await;
        result
    }
}

/// Counts one use of a share while it exists.
struct InUse<'a>(&'a Shares, String);

impl<'a> InUse<'a> {
    fn new(shares: &'a Shares, id: &str) -> Self {
        shares
            .0
            .used
            .send_modify(|used| used.entry(id.into()).or_default().calls += 1);
        Self(shares, id.into())
    }

    fn passed(&self, bytes: u64) {
        self.0 .0.used.send_if_modified(|used| {
            let known = used.get_mut(&self.1).filter(|_| bytes > 0);
            known.map(|it| it.bytes += bytes).is_some()
        });
    }
}

impl Drop for InUse<'_> {
    fn drop(&mut self) {
        self.0 .0.used.send_modify(|used| {
            let now = used.entry(self.1.clone()).or_default();
            now.calls = now.calls.saturating_sub(1);
            // What went through it counts until nothing is shared any more.
            if now.calls == 0 && !self.0.exists(&self.1) {
                used.remove(&self.1);
            }
        });
    }
}

async fn serve_port(mut session: Session, share: Share, shares: &Shares) -> anyhow::Result<()> {
    let protocol = share.protocol;
    wire::send(&mut session.send, &Reply::Port { protocol }).await?;
    if let Err(error) = session.go_direct().await {
        session.close().await;
        return Err(error);
    }
    let in_use = InUse::new(shares, &share.id);
    let offer = ForwardOffer {
        port: share.port,
        protocol,
        reusable: true,
    };
    let pass = session.pass();
    let context = session.context.clone();
    let allowed = || pass.holds();
    let passed = |bytes| in_use.passed(bytes);
    let sharing = crate::forward::share_with_device(
        &session.connection,
        &offer,
        &session.device.name,
        &allowed,
        &passed,
        &context,
    );
    let work = async {
        tokio::select! {
            shared = sharing => shared,
            () = shares.ended(&share.id) => {
                session.connection.close(CLOSE_NOT_ALLOWED.into(), b"no longer shared");
                Ok(())
            }
        }
    };
    let result = session.while_allowed(work).await;
    session.close().await;
    result
}

// ─── CALLING ─────────────────────────────────────────────────────────────────

/// The other device answered and proved who it is.
pub(crate) struct Called {
    joined: Joined<()>,
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
    pub device: Device,
    pub pass: Pass,
}

impl Called {
    async fn place(
        server: &str,
        devices: &Devices,
        name: &str,
        request: Request,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        let device = devices.device(name)?;
        // What goes there by itself also stops when that is turned off here, as
        // by another program.
        let needs: &[Need] = match request {
            Request::Clipboard { copied: true, .. } => &[Need::UnaskedText],
            Request::Notify { .. } => &[Need::Notified],
            _ => &[],
        };
        let by_itself = !needs.is_empty();
        if by_itself {
            devices.refresh().await;
        }
        let pass = devices
            .admit(device.id(), needs)
            .context(CallError::Removed)?;
        // There may be something newer until then.
        let retries = if by_itself { 2 } else { BUSY_RETRIES };
        let joined = reach(server, &device, retries, context).await?;
        let connection = joined.connect(context).await?;
        let greeting = async {
            let (mut send, mut recv) = connection.accept_bi().await?;
            let Opening { proof } = wire::recv(&mut recv).await?;
            let own = devices.public_key();
            check_proof(&proof, &connection, Role::Host, &own, &device.key)?;
            // Only now it is certain who learns what this device wants.
            let proof = prove(devices.identity(), &connection, Role::Guest, &device.key)?;
            wire::send(&mut send, &Call { proof, request }).await?;
            anyhow::Ok((send, recv))
        };
        let greeting = async {
            tokio::time::timeout(PROOF_TIMEOUT, greeting)
                .await
                .context("the other device did not answer in time")?
        };
        match context.cancellable(greeting).await {
            Ok((send, recv)) => Ok(Self {
                joined,
                connection,
                send,
                recv,
                device,
                pass,
            }),
            Err(error) => {
                let cancelled = context.cancellation_token();
                // Removed there a moment ago, for example. The end of the stream
                // can arrive before the reason does.
                let reason = tokio::select! {
                    reason = connection.closed() => Some(reason),
                    () = tokio::time::sleep(REASON_TIMEOUT) => None,
                    () = cancelled.cancelled() => None,
                };
                let refused = matches!(
                    reason,
                    Some(ConnectionError::ApplicationClosed(close))
                        if close.error_code == CLOSE_NOT_ALLOWED.into()
                );
                connection.close(CLOSE_FAILED.into(), b"call failed");
                joined.close().await;
                Err(match refused {
                    true => error.context(CallError::NotAllowed),
                    false => error,
                })
            }
        }
    }

    /// What the other device says to that, once a person there has decided.
    pub async fn reply(&mut self, context: &OperationContext) -> anyhow::Result<Reply> {
        context.emit(SessionEvent::State {
            state: "asking".into(),
        });
        let waiting = async {
            tokio::time::timeout(ANSWER_TIMEOUT, wire::recv(&mut self.recv))
                .await
                .context("the other device did not answer in time")?
                // It hung up without a word.
                .map_err(|_| CallError::Declined.into())
        };
        let waiting = context.cancellable(waiting);
        match while_allowed(&self.pass, &self.connection, waiting).await? {
            Reply::NotAllowed => Err(CallError::NotAllowed.into()),
            Reply::Busy => Err(CallError::Busy.into()),
            Reply::Declined => Err(CallError::Declined.into()),
            reply => {
                if matches!(reply, Reply::Accepted | Reply::Port { .. }) {
                    context.emit(SessionEvent::State {
                        state: "accepted".into(),
                    });
                    self.joined.allow_guessing();
                    let direct =
                        self.joined
                            .prefer_direct(&self.connection, Patience::None, context);
                    while_allowed(&self.pass, &self.connection, direct).await?;
                }
                Ok(reply)
            }
        }
    }

    /// Answer the question whether a person is here.
    pub async fn unlock(
        &mut self,
        key: Option<Arc<dyn UnlockKey>>,
        challenge: [u8; 32],
    ) -> anyhow::Result<()> {
        let message = unlock::message(&*export(&self.connection, "punch unlock")?, &challenge);
        let key = key.context("the other device wants an unlock, which this one cannot do")?;
        let computer = self.device.name.clone();
        let signing = tokio::task::spawn_blocking(move || key.sign(&message, &computer));
        let signature = Some(signing.await??);
        wire::send(&mut self.send, &Unlocked { signature }).await
    }

    /// Wait for a yes, and prove that a person is here if the other side wants
    /// that first.
    pub async fn agreed(
        &mut self,
        context: &OperationContext,
        key: Option<Arc<dyn UnlockKey>>,
    ) -> anyhow::Result<()> {
        match self.reply(context).await? {
            Reply::Accepted => Ok(()),
            Reply::Unlock { challenge } => {
                let unlocking = self.unlock(key, challenge);
                context.cancellable(unlocking).await?;
                self.accepted(context).await
            }
            _ => anyhow::bail!(UNEXPECTED),
        }
    }

    pub async fn close(self) {
        self.joined.close().await;
    }
}

pub(super) async fn reach(
    server: &str,
    device: &Device,
    retries: u32,
    context: &OperationContext,
) -> anyhow::Result<Joined<()>> {
    let point = meeting_point(device.link(), &device.key);
    let mut attempt = 0;
    loop {
        attempt += 1;
        let error = match Joined::join(server, &point, Some(Purpose::Paired), context).await {
            Ok(mut joined) => {
                joined.device.clone_from(&device.name);
                return Ok(joined);
            }
            Err(error) => error,
        };
        let busy = match error.downcast_ref::<RendezvousError>() {
            Some(RendezvousError::NoHost) => return Err(CallError::NotReachable.into()),
            Some(RendezvousError::Busy | RendezvousError::PeerLeft) => true,
            _ => false,
        };
        if !busy {
            return Err(error);
        }
        if attempt > retries {
            return Err(CallError::Busy.into());
        }
        let pause = Duration::from_millis(400 * u64::from(attempt));
        context
            .cancellable(async {
                tokio::time::sleep(pause).await;
                Ok(())
            })
            .await?;
    }
}

/// Everything another device can be asked for. `name` is the name or id of a
/// paired device.
#[derive(Clone, Debug)]
pub struct Caller {
    pub server: String,
    pub devices: Devices,
    pub context: OperationContext,
}

impl Caller {
    pub(crate) async fn call(&self, name: &str, request: Request) -> anyhow::Result<Called> {
        self.context.emit(SessionEvent::State {
            state: "calling".into(),
        });
        Called::place(&self.server, &self.devices, name, request, &self.context).await
    }

    /// Ask what this device may do there.
    pub async fn look(&self, name: &str) -> anyhow::Result<View> {
        let mut called = self.call(name, Request::Look).await?;
        let reply = called.reply(&self.context).await;
        called.close().await;
        match reply? {
            Reply::View { view } => {
                let names = view.ports.iter().map(|port| &port.name);
                for name in names {
                    super::checked_name(name)?;
                }
                let full = |it: Battery| it.percent <= 100;
                anyhow::ensure!(view.battery.is_none_or(full), UNEXPECTED);
                Ok(view)
            }
            _ => anyhow::bail!(UNEXPECTED),
        }
    }

    /// Offer files, and send those that the other person chooses.
    pub async fn send_files(&self, name: &str, sources: Vec<Source>) -> anyhow::Result<()> {
        let files = Prepared::new(sources, &self.context).await?;
        self.send_prepared(name, &files).await
    }

    /// The same, if the files go to others too.
    pub async fn send_prepared(&self, name: &str, files: &Prepared) -> anyhow::Result<()> {
        let files = &*files.0;
        let request = Request::Files {
            files: offer(&files.metas()),
        };
        let mut called = self.call(name, request).await?;
        let sent = async {
            called.accepted(&self.context).await?;
            let patience = files.patience();
            called
                .joined
                .prefer_direct(&called.connection, patience, &self.context)
                .await?;
            let serving = serve_files(files, &called.connection, &self.context);
            match while_allowed(&called.pass, &called.connection, serving).await? {
                Delivery::Delivered => Ok(()),
                Delivery::Declined => Err(CallError::Declined.into()),
                Delivery::Interrupted => anyhow::bail!(Failure::new(
                    FailureKind::Lost,
                    "the connection was lost; send the same files again to continue where it \
                     stopped"
                )),
            }
        }
        .await;
        called.close().await;
        sent
    }

    pub async fn chat<R, W>(
        &self,
        name: &str,
        log: bool,
        mut reader: R,
        mut writer: W,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut called = self.call(name, Request::Chat).await?;
        let talked = async {
            called.accepted(&self.context).await?;
            let log = log.then_some(called.device.name.as_str());
            let talking = chat::with_device(
                &called.connection,
                chat::Role::Guest,
                log,
                &mut reader,
                &mut writer,
                &self.context,
            );
            while_allowed(&called.pass, &called.connection, talking).await
        }
        .await;
        called.close().await;
        talked
    }

    /// Use a port that the other device shares, until either side stops.
    /// [`SessionEvent::ForwardReady`] tells the local port.
    pub async fn use_port(
        &self,
        name: &str,
        port: u16,
        local_port: Option<u16>,
    ) -> anyhow::Result<()> {
        let mut called = self.call(name, Request::Port { port }).await?;
        let used = async {
            let Reply::Port { protocol } = called.reply(&self.context).await? else {
                anyhow::bail!(UNEXPECTED);
            };
            let ports = LocalPorts::bind(protocol, local_port).await?;
            let offer = ForwardOffer {
                port,
                protocol,
                reusable: true,
            };
            self.context.emit(SessionEvent::ForwardReady {
                local_port: ports.port,
                remote_port: port,
                protocol,
            });
            let using = crate::forward::use_device_port(
                &called.connection,
                &ports,
                &offer,
                &called.device.name,
                &self.context,
            );
            while_allowed(&called.pass, &called.connection, using).await
        }
        .await;
        called.connection.close(CLOSE_FAILED.into(), b"stopped");
        called.close().await;
        used
    }
}

pub(crate) const UNEXPECTED: &str = "the other device gave an unexpected answer";

impl Called {
    pub async fn accepted(&mut self, context: &OperationContext) -> anyhow::Result<()> {
        match self.reply(context).await? {
            Reply::Accepted => Ok(()),
            _ => anyhow::bail!(UNEXPECTED),
        }
    }
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_messages(data: &[u8]) {
    if let Ok(Call {
        request: Request::Files { files },
        ..
    }) = wire::parse(data)
    {
        let _ = check_offer(files);
    }
    crate::folder::fuzz_list(data);
    let _ = wire::parse::<Opening>(data);
    let _ = wire::parse::<Reply>(data);
    let _ = wire::parse::<Unlocked>(data);
}
