//! What runs behind each session: it asks the person where that is needed, and
//! turns what the core reports into the state that the pages show.

use crate::history::Past;
use crate::model::*;
use crate::{lock, number, Again, App, Chosen, Code, Error, Files, Inner, Result};
use punch_core::chat::ChatHost;
use punch_core::devices::clipboard::{ClipboardRequest, Text};
use punch_core::devices::pair::{Introduction, PairingHost};
use punch_core::devices::reach::{Caller, ChatRequest, FilesRequest, Incoming, Reachable};
use punch_core::devices::terminal::{End, TerminalInput};
use punch_core::devices::{reach, DeviceInfo, Permission};
use punch_core::forward::{ForwardGuest, ForwardHost};
use punch_core::opened::{self, Opened};
use punch_core::transfer::{FileReceiver, FileSender, OnConflict, Prepared, Source, TransferMeta};
use punch_core::{
    safety, ConnectionKind, ForwardProtocol, OperationContext, SessionEvent, TransferProgress,
};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{broadcast, mpsc, watch, OnceCell, Semaphore};

/// As long as the core lets a caller wait.
pub(crate) const THEIR_QUESTION: Duration = Duration::from_secs(5 * 60);
/// How long a yes to a relay waits for the page of the next terminal.
const NEXT_TERMINAL: Duration = Duration::from_secs(30);
/// How long a session may take to end politely before it is cut off.
const GOODBYE: Duration = Duration::from_secs(4);
/// What the host can still look at when it opens the page of a terminal later.
const MAX_WATCHED: usize = 256 * 1024;
const LONGEST_MESSAGE: usize = 16 * 1024;
const LONGEST_INPUT: usize = 1024 * 1024;

/// Each of them connects to the server, which takes only so many at a time from
/// one network.
const MOST_AT_ONCE: usize = 16;

/// What several sessions send, once one of them has read it.
type Prepares = Arc<OnceCell<Prepared>>;

pub(crate) fn sources(files: &[(FileInfo, Chosen)]) -> anyhow::Result<Vec<Source>> {
    let sources = files.iter().map(|(info, chosen)| chosen.source(&info.name));
    Ok(sources.collect::<std::io::Result<Vec<_>>>()?)
}

/// Gets one part of what a terminal shows, already filtered.
pub type Screen = Box<dyn Fn(String) + Send + Sync>;

/// Everything that a running session needs.
pub(crate) struct Run {
    pub app: App,
    pub id: String,
    pub context: OperationContext,
}

/// How a question ended.
pub(crate) enum Answered {
    Yes(Answer),
    /// Or no answer in time.
    No,
    /// The other device does not wait for the answer any more.
    Gone,
}

/// Whether this computer can host a terminal, and whether that would also let
/// the other device become Administrator.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn hosting_here() -> (bool, bool) {
    use punch_core::devices::shell::{availability, Availability};
    match availability() {
        Ok(Availability::Yes) => (true, false),
        Ok(Availability::Administrator) => (true, true),
        Ok(Availability::No) | Err(_) => (false, false),
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn hosting_here() -> (bool, bool) {
    (false, false)
}

impl App {
    // ─── What a page can start ──────────────────────────────────────────────

    /// Send files that were picked before. `copies` counts for a code only.
    pub async fn send(&self, picked: &[String], to: &Target, copies: u32) -> Result<String> {
        let peer = self.target(to).await?;
        if peer.is_none() && !(1..=100).contains(&copies) {
            let message = "a code can be used by 1 to 100 devices";
            return Err(Error::new(Code::Other, message));
        }
        let files = self.take_picked(picked)?;
        let Some(peer) = peer else {
            return self.send_with_code(files, copies);
        };
        Ok(self.send_these(self.context(), files, peer, None, Prepares::default()))
    }

    /// Send the same files to several paired devices at once. Each of them
    /// decides for itself, and has a session of its own in the same group.
    pub async fn send_to_all(&self, picked: &[String], devices: &[String]) -> Result<String> {
        let mut peers: Vec<Peer> = vec![];
        for device in devices {
            let peer = Peer::from(&self.device(device).await?);
            if !peers.contains(&peer) {
                peers.push(peer);
            }
        }
        if peers.is_empty() || peers.len() > MOST_AT_ONCE {
            let message = format!("choose 1 to {MOST_AT_ONCE} devices");
            return Err(Error::new(Code::Other, message));
        }
        let files = self.take_picked(picked)?;
        let group = self.new_number().to_string();
        // They are read only once, however many devices get them.
        let prepared = Prepares::default();
        for peer in peers {
            let (files, prepared) = (Arc::clone(&files), Arc::clone(&prepared));
            self.send_these(self.context(), files, peer, Some(group.clone()), prepared);
        }
        Ok(group)
    }

    /// Send the same files to the same device again. Only for a session that
    /// failed; it continues where it stopped.
    pub async fn retry(&self, id: &str) -> Result<String> {
        self.send_again(self.context(), id)
    }

    fn send_again(&self, context: OperationContext, id: &str) -> Result<String> {
        let (peer, files, group) = {
            let mut list = self.list();
            let entry = list
                .sessions
                .get_mut(&number(id)?)
                .ok_or_else(Error::unknown)?;
            let Some(peer) = entry.session.peer.clone() else {
                return Err(Error::unknown());
            };
            if !entry.session.state.is_over() || entry.sources.is_empty() {
                return Err(Error::unknown());
            }
            let files = std::mem::take(&mut entry.sources);
            (peer, files, entry.session.group.clone())
        };
        let grouped = group.is_some();
        let started = self.send_these(context, files, peer, group, Prepares::default());
        if grouped {
            // The new one takes its place.
            self.dismiss(id)?;
        }
        Ok(started)
    }

    /// Ask whether a session that found no direct way may use a relay, and then
    /// start the same again. The setting stays as it is, and so does everything
    /// else. Nothing if the person said no. For a terminal this is the same
    /// session, and the next terminal to that device may use a relay, if it opens
    /// right away.
    pub async fn relay_once(&self, id: &str) -> Result<Option<String>> {
        let device = self.with_entry(id, |it| (it.session.can_relay, it.session.peer.clone()));
        let Some((true, peer)) = device else {
            return Err(Error::unknown());
        };
        let device = match peer {
            Some(peer) => Some(self.device(&peer.id).await?),
            None => None,
        };
        let asked = self.ask_here(device.as_ref(), Ask::RelayOnce).await?;
        if asked.is_none() {
            return Ok(None);
        }
        let context = OperationContext::default().with_direct_only(false);
        // Only once, also if a page asked more than once.
        let again = self.with_entry(id, |entry| {
            let again = entry.again.take().filter(|_| entry.session.can_relay);
            entry.session.can_relay = false;
            self.tell(Event::Session {
                session: entry.session.clone(),
            });
            again
        });
        let started = match again.flatten().ok_or_else(Error::unknown)? {
            Again::Files => self.send_again(context, id)?,
            Again::Code(code) => self.open_code_with(context, code),
            Again::Port(device, port, local_port) => {
                self.use_port_with(context, &device, port, local_port)
                    .await?
            }
            Again::Chat(with) => self.chat_with(context, &with).await?,
            Again::Page => {
                self.with_entry(id, |it| {
                    it.relay_next = Some(Instant::now() + NEXT_TERMINAL)
                });
                id.to_string()
            }
        };
        Ok(Some(started))
    }

    /// Whether somebody said yes to a relay for the next terminal of a device.
    pub(crate) fn take_relay(&self, device: &str, kind: Kind) -> bool {
        let mut list = self.list();
        let allowed = list.sessions.values_mut().find(|it| {
            it.relay_next.is_some()
                && it.session.kind == kind
                && it
                    .session
                    .peer
                    .as_ref()
                    .is_some_and(|peer| peer.id == device)
        });
        let until = allowed.and_then(|it| it.relay_next.take());
        until.is_some_and(|it| Instant::now() < it)
    }

    fn send_these(
        &self,
        context: OperationContext,
        files: Files,
        peer: Peer,
        group: Option<String>,
        prepared: Prepares,
    ) -> String {
        let shown = files.iter().map(|(info, _)| info.clone()).collect();
        let (again, to) = (Some(Again::Files), Some(peer.clone()));
        let picked = Arc::clone(&files);
        let id = self.begin_with(context, Kind::Send, to, again, move |run| async move {
            let caller = run.caller().await?;
            let prepare = || async { Prepared::new(sources(&picked)?, &run.context).await };
            // Whoever is first. If that one is stopped, the next one does it.
            let preparing = prepared.get_or_try_init(prepare);
            let files = run.context.cancellable(preparing).await?;
            caller.send_prepared(&peer.id, files).await
        });
        self.update(&id, |it| (it.files, it.group) = (shown, group));
        self.with_entry(&id, |entry| {
            // One that failed at once does not need them any more.
            entry.sources = files;
        });
        id
    }

    fn send_with_code(&self, files: Files, copies: u32) -> Result<String> {
        let sources = sources(&files)?;
        let shown = files.iter().map(|(info, _)| info.clone()).collect();
        let id = self.begin(Kind::Send, None, move |run| async move {
            let server = run.app.settings().server;
            let sender = FileSender::open_all(&server, sources, run.context.clone()).await?;
            let checked = sender.files().iter().map(FileInfo::from);
            let checked: Vec<_> = checked.collect();
            run.update(|it| {
                for (file, checked) in it.files.iter_mut().zip(checked) {
                    // The core does not tell again what stays here.
                    let left_out = file.folder.as_ref().map(|it| it.left_out);
                    *file = checked;
                    if let Some(folder) = &mut file.folder {
                        folder.left_out = left_out.unwrap_or_default();
                    }
                }
            });
            run.show_code(sender.code().reveal().to_string(), copies);
            sender.send(copies).await
        });
        self.update(&id, |it| it.files = shown);
        Ok(id)
    }

    /// Whatever somebody else's code is for: files, a port, a chat or pairing.
    pub fn open_code(&self, code: &str) -> Result<String> {
        let code = code.trim().to_string();
        // Before anything connects, so that a typo is noticed at once.
        punch_core::code::PairingCode::parse(&code)?;
        Ok(self.open_code_with(self.context(), code))
    }

    fn open_code_with(&self, context: OperationContext, code: String) -> String {
        let again = Some(Again::Code(code.clone()));
        self.begin_with(context, Kind::Open, None, again, move |run| async move {
            run.state(State::Calling);
            let server = run.app.settings().server;
            match opened::open(&server, &code, run.context.clone()).await? {
                Opened::Files(receiver) => run.receive(receiver).await,
                Opened::Port(guest) => run.use_code_port(guest).await,
                Opened::Chat(guest) => {
                    run.update(|it| it.kind = Kind::Chat);
                    let (reader, log) = (run.keyboard(), run.app.settings().chat_log);
                    run.state(State::Running);
                    guest.run(log, reader, tokio::io::sink()).await.map(drop)
                }
                Opened::Pairing(guest) => {
                    run.update(|it| it.kind = Kind::Pair);
                    let devices = run.app.devices().await?;
                    let unlock = run.app.unlock_key().await?;
                    let met = guest.meet(devices, unlock).await?;
                    run.introduce(met).await
                }
                Opened::Group(guest) => run.join(guest).await,
                Opened::Pipe(_) => {
                    let message = "This code is for the punch command. Use it with: punch receive";
                    Err(Error::new(Code::Other, message).into())
                }
            }
        })
    }

    /// Let someone use a port of this device, until the session is stopped.
    pub async fn share_port(&self, share: SharePort) -> Result<String> {
        let SharePort {
            port,
            protocol,
            name,
            to,
            uses,
        } = share;
        let peer = self.target(&to).await?;
        let shown = Port {
            port,
            protocol,
            name: name.clone(),
            local_port: None,
        };
        let Some(peer) = peer else {
            let id = self.begin(Kind::SharePort, None, move |run| async move {
                let (server, context) = (run.app.settings().server, run.context.clone());
                let host = ForwardHost::open(&server, port, protocol, uses, context).await?;
                run.show_code(host.code().reveal().to_string(), uses);
                host.run().await
            });
            self.update(&id, |it| it.port = Some(shown));
            return Ok(id);
        };
        let device = self.device(&peer.id).await?;
        if !device.permissions.contains(&Permission::Ports) {
            let message = format!("{} may not use ports of this device yet", device.name);
            return Err(Error::new(Code::NeedsPermission, message));
        }
        let share = self.0.shares.add(&device, port, protocol, &name)?;
        let shares = self.0.shares.clone();
        let id = self.begin(Kind::SharePort, Some(peer), move |run| async move {
            let _shared = Shared(shares.clone(), share.id.clone());
            let devices = run.app.devices().await?;
            run.state(State::Running);
            let mut used = shares.used();
            let cancelled = run.context.cancellation_token();
            loop {
                let now = used.borrow_and_update().get(&share.id).copied();
                let now = now.unwrap_or_default();
                run.update(|it| (it.streams, it.traffic) = (now.calls, now.bytes));
                if now.calls > 0 {
                    run.met();
                }
                let allowed = devices.find(&share.device);
                let allowed = allowed.is_ok_and(|it| it.permissions.contains(&Permission::Ports));
                let shared = shares.list().iter().any(|it| it.id == share.id);
                if !allowed || !shared {
                    return Ok(());
                }
                tokio::select! {
                    () = cancelled.cancelled() => return Ok(()),
                    _ = used.changed() => {}
                    () = devices.changed() => {}
                }
            }
        });
        self.update(&id, |it| it.port = Some(shown));
        Ok(id)
    }

    /// Use a port that a paired device shares with this one.
    pub async fn use_port(
        &self,
        device: &str,
        port: SharedPort,
        local_port: Option<u16>,
    ) -> Result<String> {
        self.use_port_with(self.context(), device, port, local_port)
            .await
    }

    async fn use_port_with(
        &self,
        context: OperationContext,
        device: &str,
        port: SharedPort,
        local_port: Option<u16>,
    ) -> Result<String> {
        let device = self.device(device).await?;
        let peer = Some(Peer::from(&device));
        let again = Some(Again::Port(device.id.clone(), port.clone(), local_port));
        let shown = Port {
            port: port.port,
            protocol: port.protocol,
            name: port.name,
            local_port: None,
        };
        let number = port.port;
        let id = self.begin_with(context, Kind::UsePort, peer, again, move |run| async move {
            let caller = run.caller().await?;
            caller.use_port(&device.id, number, local_port).await
        });
        self.update(&id, |it| it.port = Some(shown));
        Ok(id)
    }

    pub async fn chat(&self, with: &Target) -> Result<String> {
        self.chat_with(self.context(), with).await
    }

    async fn chat_with(&self, context: OperationContext, with: &Target) -> Result<String> {
        let peer = self.target(with).await?;
        let again = peer.is_some().then(|| Again::Chat(with.clone()));
        let to = peer.clone();
        let work = move |run: Run| async move {
            let (reader, log) = (run.keyboard(), run.app.settings().chat_log);
            let screen = tokio::io::sink();
            if let Some(peer) = peer {
                let caller = run.caller().await?;
                return caller.chat(&peer.id, log, reader, screen).await.map(drop);
            }
            let server = run.app.settings().server;
            let host = ChatHost::open(&server, run.context.clone()).await?;
            run.show_code(host.code().reveal().to_string(), 1);
            host.run(1, log, reader, screen).await.map(drop)
        };
        Ok(self.begin_with(context, Kind::Chat, to, again, work))
    }

    /// Say something in a chat that is running.
    pub fn say(&self, id: &str, text: &str) -> Result<()> {
        if text.len() > LONGEST_MESSAGE {
            let message = "this message is too long; send it as a file";
            return Err(Error::new(Code::Other, message));
        }
        let keyboard = self.with_entry(id, |it| match it.session.state {
            State::Running => it.chat.clone(),
            _ => None,
        });
        let keyboard = keyboard.flatten().ok_or_else(Error::unknown)?;
        keyboard.try_send(text.to_string()).map_err(|_| {
            let message = "the other device does not read; try again in a moment";
            Error::new(Code::Busy, message)
        })
    }

    pub fn messages(&self, id: &str) -> Result<Vec<Message>> {
        self.with_entry(id, |it| it.messages.clone())
            .ok_or_else(Error::unknown)
    }

    /// Send text to the clipboard of a paired device. **Not for pages:** the
    /// text comes from the clipboard here, after a person asked for that.
    pub async fn send_clipboard(&self, device: &str, copied: String) -> Result<String> {
        self.send_text(device, Text::new(copied)?).await
    }

    pub(crate) async fn send_text(&self, device: &str, text: Text) -> Result<String> {
        let peer = Peer::from(&self.device(device).await?);
        // Keys repeat while somebody holds them.
        let same = |it: &crate::Entry| {
            let it = &it.session;
            it.kind == Kind::SendClipboard && !it.state.is_over() && it.peer.as_ref() == Some(&peer)
        };
        if self.list().sessions.values().any(same) {
            let message = "the clipboard is on its way there already";
            return Err(Error::new(Code::Busy, message));
        }
        let device = peer.id.clone();
        Ok(
            self.begin(Kind::SendClipboard, Some(peer), move |run| async move {
                run.caller().await?.send_text(&device, &text).await
            }),
        )
    }

    /// Show a code that pairs another device with this one.
    pub fn pair(&self) -> String {
        self.begin(Kind::Pair, None, move |run| async move {
            let devices = run.app.devices().await?;
            let unlock = run.app.unlock_key().await?;
            let (server, context) = (run.app.settings().server, run.context.clone());
            let host = PairingHost::open(&server, devices, unlock, context).await?;
            run.show_code(host.code().reveal().to_string(), 1);
            let met = host.wait().await?;
            run.introduce(met).await
        })
    }

    /// Ask a paired computer for a terminal. `screen` gets what it shows.
    /// **Only for the page of that terminal.**
    pub async fn open_terminal(
        &self,
        device: &str,
        columns: u16,
        rows: u16,
        screen: Screen,
    ) -> Result<String> {
        let peer = Peer::from(&self.device(device).await?);
        let device = peer.id.clone();
        let context = match self.take_relay(&device, Kind::Terminal) {
            true => OperationContext::default().with_direct_only(false),
            false => self.context(),
        };
        let again = Some(Again::Page);
        Ok(self.begin_with(
            context,
            Kind::Terminal,
            Some(peer),
            again,
            move |run| async move {
                let (typing, input) = mpsc::channel(256);
                let room = run.app.with_entry(&run.id, |entry| {
                    entry.terminal = Some(typing);
                    Arc::clone(&entry.room)
                });
                let room = room.ok_or_else(Error::unknown)?;
                let caller = run.caller().await?;
                let unlock = run.app.0.options.unlock.clone();
                let remote = caller.terminal(&device, columns, rows, unlock).await?;
                run.state(State::Running);
                let (output, shown) = tokio::io::duplex(64 * 1024);
                let showing = tokio::spawn(show(shown, room, screen));
                let end = remote.run(input, output).await;
                let _ = tokio::time::timeout(GOODBYE, showing).await;
                let end = end?;
                run.update(|it| it.end = Some(end));
                Ok(())
            },
        ))
    }

    /// **Only for the page of that terminal.**
    pub fn type_keys(&self, id: &str, keys: &str) -> Result<()> {
        if keys.len() > LONGEST_INPUT {
            let message = "that is too much at once; send it as a file";
            return Err(Error::new(Code::Other, message));
        }
        self.input(id, TerminalInput::Keys(keys.as_bytes().to_vec()))
    }

    pub fn resize(&self, id: &str, columns: u16, rows: u16) -> Result<()> {
        self.input(id, TerminalInput::Resize { columns, rows })
    }

    fn input(&self, id: &str, input: TerminalInput) -> Result<()> {
        let keyboard = self.with_entry(id, |it| it.terminal.clone()).flatten();
        let keyboard = keyboard.ok_or_else(Error::unknown)?;
        keyboard.try_send(input).map_err(|_| {
            let message = "the other device does not read; try again in a moment";
            Error::new(Code::Busy, message)
        })
    }

    /// The page has shown this many bytes, so that many more may come.
    pub fn shown(&self, id: &str, bytes: usize) {
        self.with_entry(id, |it| {
            let free = it.room.available_permits();
            let window = crate::TERMINAL_WINDOW.saturating_sub(free);
            it.room.add_permits(bytes.min(window));
        });
    }

    /// What the terminal that another device has here showed until now. More
    /// arrives as [`Event::Watched`].
    pub fn watched(&self) -> String {
        lock(&self.0.watched).parts.iter().cloned().collect()
    }

    /// What this device may do there. Asks the other device.
    pub async fn look(&self, device: &str) -> Result<View> {
        let device = self.device(device).await?;
        let caller = self.caller(self.context()).await?;
        // On a task of its own: calling needs more stack than a page's command.
        let looking = tokio::spawn(async move { caller.look(&device.id).await });
        let view = looking.await.map_err(anyhow::Error::from)??;
        let ports = view.ports.into_iter().map(|it| SharedPort {
            port: it.port,
            protocol: it.protocol,
            // What the core calls one without a name. The pages show the number.
            name: match it.name == format!("Port {}", it.port) {
                true => String::new(),
                false => it.name,
            },
        });
        Ok(View {
            permissions: view.permissions,
            ports: ports.collect(),
            battery: view.battery,
        })
    }

    /// Which of the paired devices can be reached now, by their ids.
    pub async fn online(&self) -> Result<Vec<String>> {
        let Some(devices) = self.known_devices().await? else {
            return Ok(vec![]);
        };
        Ok(reach::online(&self.settings().server, &devices).await?)
    }

    pub async fn check_network(&self) -> Result<NetworkCheck> {
        let found = punch_core::doctor::diagnose().await?;
        use punch_core::doctor::Outlook as O;
        Ok(NetworkCheck {
            outlook: match found.outlook() {
                O::Good => Outlook::Good,
                O::Mixed => Outlook::Mixed,
                O::Poor => Outlook::Poor,
                O::Blocked => Outlook::Blocked,
                O::Unknown => Outlook::Unknown,
            },
            advice: found.advice().into_iter().map(str::to_string).collect(),
            found,
        })
    }

    // ─── What gives access: each asks first ─────────────────────────────────

    /// Ask what a device may do here, with `wanted` already chosen. `false` if
    /// nothing was changed.
    pub async fn ask_permissions(&self, device: &str, wanted: Vec<Permission>) -> Result<bool> {
        let device = self.device(device).await?;
        let ask = Ask::Permissions {
            now: device.permissions.clone(),
            unasked_files: device.unasked_files,
            unasked_text: device.unasked_text,
            wanted,
            administrator: hosting_here().1,
            clipboard: self.0.options.clipboard.is_some(),
            rings: self.0.options.ring.is_some(),
            controls: self.0.options.control.is_some(),
            shows: self.0.options.screen.is_some(),
            notifies: self.0.options.notify.is_some(),
            television: self.0.options.television,
            basic: self.0.options.basic,
        };
        let Some(answer) = self.ask_here(Some(&device), ask).await? else {
            return Ok(false);
        };
        let chosen = answer.permissions.ok_or_else(Error::unknown)?;
        let devices = self.devices().await?;
        for permission in Permission::ALL {
            match (
                device.permissions.contains(&permission),
                chosen.contains(&permission),
            ) {
                (false, true) => devices.allow(&device.id, permission).await?,
                (true, false) => self.deny(&device.id, permission).await?,
                _ => {}
            }
        }
        Ok(true)
    }

    /// Ask whether paired devices may ask for a terminal at all.
    pub async fn ask_hosting(&self) -> Result<bool> {
        let (possible, administrator) = hosting_here();
        if !possible {
            let message = "This account cannot host a terminal. Use an ordinary account.";
            return Err(Error::new(Code::CannotHost, message));
        }
        let ask = Ask::Hosting { administrator };
        let yes = self.ask_here(None, ask).await?.is_some();
        if yes {
            self.devices().await?.set_hosting(true).await?;
        }
        Ok(yes)
    }

    /// Ask whether a device may have terminals for `hours` without a person here
    /// being asked each time.
    pub async fn ask_unattended(&self, device: &str, hours: u32) -> Result<bool> {
        let device = self.device(device).await?;
        let ask = Ask::Unattended {
            hours,
            administrator: hosting_here().1,
        };
        let yes = self.ask_here(Some(&device), ask).await?.is_some();
        if yes {
            let time = Duration::from_secs(u64::from(hours) * 3600);
            let devices = self.devices().await?;
            devices.allow_unattended(&device.id, time).await?;
        }
        Ok(yes)
    }

    /// Ask whether a device may send pictures, sound, video and plain text
    /// without a question for each of them.
    pub async fn ask_unasked_files(&self, device: &str) -> Result<bool> {
        let device = self.device(device).await?;
        if !device.permissions.contains(&Permission::Files) {
            let message = "Allow this device to send files first.";
            return Err(Error::new(Code::NeedsPermission, message));
        }
        let bytes_a_day = crate::unasked::BYTES_A_DAY;
        let ask = Ask::UnaskedFiles { bytes_a_day };
        let yes = self.ask_here(Some(&device), ask).await?.is_some();
        if yes {
            let devices = self.devices().await?;
            devices.allow_unasked_files(&device.id).await?;
        }
        Ok(yes)
    }

    /// Ask whether to remove a device. Pairing again is the only way back.
    pub async fn ask_remove(&self, device: &str) -> Result<bool> {
        let device = self.device(device).await?;
        let yes = self.ask_here(Some(&device), Ask::Remove).await?.is_some();
        if yes {
            self.devices().await?.remove(&device.id).await?;
            self.forget_device(&device.id).await?;
        }
        Ok(yes)
    }

    pub async fn ask_clear_history(&self) -> Result<bool> {
        let yes = self.ask_here(None, Ask::ClearHistory).await?.is_some();
        if yes {
            punch_core::clear_history().await?;
        }
        Ok(yes)
    }

    /// Ask whether this app may be replaced by `version`. The app itself does it.
    pub async fn ask_update(&self, version: &str) -> Result<bool> {
        let ask = Ask::Update {
            version: version.into(),
            busy: self.is_busy(),
        };
        Ok(self.ask_here(None, ask).await?.is_some())
    }

    /// Ask whether paired devices may reach this phone while the app is not
    /// open. The app itself does it, and remembers it.
    pub async fn ask_stay_reachable(&self) -> Result<bool> {
        let television = self.0.options.television;
        let ask = Ask::StayReachable { television };
        Ok(self.ask_here(None, ask).await?.is_some())
    }

    /// A question that the person here started. One of a kind at a time, so
    /// that a page cannot pile them up.
    pub(crate) async fn ask_here(
        &self,
        device: Option<&DeviceInfo>,
        ask: Ask,
    ) -> Result<Option<Answer>> {
        let same = |it: &crate::Open| {
            it.question.session.is_none()
                && std::mem::discriminant(&it.question.ask) == std::mem::discriminant(&ask)
        };
        if self.list().questions.values().any(same) {
            return Err(Error::new(Code::Busy, "answer the open question first"));
        }
        let never = std::future::pending();
        let peer = device.map(Peer::from);
        let answered = self.ask(None, peer, ask, crate::OWN_QUESTION, never).await;
        Ok(match answered {
            Answered::Yes(answer) => Some(answer),
            Answered::No | Answered::Gone => None,
        })
    }

    // ─── Being reachable ────────────────────────────────────────────────────

    pub(crate) async fn listen(&self) -> Result<()> {
        let devices = self.devices().await?;
        let mut context = self.context().with_watcher(watcher(&self.0));
        let terminals = context.terminals();
        let server = self.settings().server;
        let mut reachable = self.reachable();
        if reachable.is_some() {
            return Ok(());
        }
        let (started, questions) =
            Reachable::start(&server, devices, self.0.shares.clone(), context);
        let online = started.online();
        *reachable = Some(started);
        let turn = self
            .0
            .turn
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        tokio::spawn(receive(
            Arc::downgrade(&self.0),
            turn,
            questions,
            online,
            terminals,
        ));
        Ok(())
    }

    fn incoming(&self, question: Incoming) {
        let peer = Some(Peer::from(&question.device()));
        match question {
            Incoming::Files(request) => {
                let shown = request.files().iter().map(FileInfo::from).collect();
                let id = self.begin(Kind::Receive, peer, move |run| run.fetch(request));
                self.update(&id, |it| it.files = shown);
            }
            Incoming::Chat(request) => {
                self.begin(Kind::Chat, peer, move |run| run.join_chat(request));
            }
            // Many a day, and nobody waits for them, so they are not in any list.
            Incoming::Clipboard(request) if request.is_copied() => {
                let app = self.clone();
                tokio::spawn(async move { app.take_copied(request).await });
            }
            Incoming::Notify(request) => {
                let app = self.clone();
                tokio::spawn(async move { app.take_notified(request).await });
            }
            Incoming::Tv(request) => {
                let app = self.clone();
                tokio::spawn(async move { app.help_with_tv(request).await });
            }
            Incoming::Phone(request) => {
                let app = self.clone();
                tokio::spawn(async move { app.phone_wanted(request).await });
            }
            Incoming::Ring(request) => {
                let app = self.clone();
                tokio::spawn(async move { app.rung(request).await });
            }
            Incoming::Clipboard(request) => {
                self.begin(Kind::ReceiveClipboard, peer, move |run| {
                    run.take_text(request)
                });
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Incoming::Control(request) => {
                let app = self.clone();
                tokio::spawn(async move { app.controlled(request).await });
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Incoming::Terminal(request) => {
                let context = self.context().with_watcher(watcher(&self.0));
                self.begin_with(context, Kind::HostedTerminal, peer, None, move |run| {
                    run.host_terminal(request)
                });
            }
        }
    }

    // ─── Running it ─────────────────────────────────────────────────────────

    async fn target(&self, to: &Target) -> Result<Option<Peer>> {
        Ok(match to {
            Target::Code => None,
            Target::Device { id } => Some(Peer::from(&self.device(id).await?)),
        })
    }

    pub(crate) async fn caller(&self, context: OperationContext) -> Result<Caller> {
        Ok(Caller {
            server: self.settings().server,
            devices: self.devices().await?,
            context,
        })
    }

    async fn unlock_key(&self) -> anyhow::Result<Option<Vec<u8>>> {
        let Some(key) = self.0.options.unlock.clone() else {
            return Ok(None);
        };
        // The system may take a while to make it.
        match tokio::task::spawn_blocking(move || key.public_key()).await? {
            Ok(key) => Ok(Some(key)),
            // A phone without a screen lock, for example. The computer then
            // shows that nobody proved to be there.
            Err(error) => {
                tracing::warn!("pairing without an unlock: {error:#}");
                Ok(None)
            }
        }
    }

    pub(crate) fn begin<F, R>(&self, kind: Kind, peer: Option<Peer>, work: F) -> String
    where
        F: FnOnce(Run) -> R,
        R: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.begin_with(self.context(), kind, peer, None, work)
    }

    pub(crate) fn begin_with<F, R>(
        &self,
        context: OperationContext,
        kind: Kind,
        peer: Option<Peer>,
        again: Option<Again>,
        work: F,
    ) -> String
    where
        F: FnOnce(Run) -> R,
        R: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let id = self.add(kind, peer, context.clone(), again);
        let events = context.subscribe();
        let run = Run {
            app: self.clone(),
            id: id.clone(),
            context,
        };
        let work = Box::pin(work(run));
        let (app, session) = (self.clone(), id.clone());
        tokio::spawn(async move {
            let result = app.follow(&session, events, work).await;
            app.finish(&session, result).await;
        });
        id
    }

    /// Tell the pages what happens while `work` runs.
    async fn follow(
        &self,
        id: &str,
        mut events: broadcast::Receiver<SessionEvent>,
        mut work: std::pin::Pin<Box<impl Future<Output = anyhow::Result<()>>>>,
    ) -> anyhow::Result<()> {
        let result = loop {
            tokio::select! {
                biased;
                event = events.recv() => match event {
                    Ok(event) => self.heard(id, event),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break work.as_mut().await,
                },
                result = work.as_mut() => break result,
            }
        };
        loop {
            match events.try_recv() {
                Ok(event) => self.heard(id, event),
                Err(TryRecvError::Lagged(_)) => {}
                Err(_) => return result,
            }
        }
    }

    fn heard(&self, id: &str, event: SessionEvent) {
        match event {
            SessionEvent::ConnectionEstablished { connection } => {
                // Who came with the code of a group has not been answered yet.
                self.with_entry(id, |it| {
                    it.met |= it.session.group.is_none() || it.session.peer.is_some();
                });
                self.update(id, |it| {
                    it.connection = Some(connection);
                    let direct = connection == ConnectionKind::Direct;
                    match it.state {
                        State::Code { .. } if it.kind == Kind::Pair => it.state = State::Calling,
                        State::Code { .. } | State::Lost { .. } => it.state = State::Running,
                        State::Trying if direct => it.state = State::Running,
                        _ => {}
                    }
                });
            }
            SessionEvent::SeekingDirectPath => self.update(id, |it| {
                if it.state == State::Running {
                    it.state = State::Trying;
                }
            }),
            SessionEvent::TransferProgress(TransferProgress {
                transferred, total, ..
            }) => self.update(id, |it| {
                it.progress = Some(Progress {
                    done: transferred,
                    total,
                });
                if matches!(it.state, State::Trying | State::Asking) {
                    it.state = State::Running;
                }
            }),
            SessionEvent::FileSaved { path, .. } => {
                if self.0.options.deliver.is_none() {
                    self.update(id, |it| it.saved.push(name_of(&path)));
                }
                self.with_entry(id, |it| it.arrived.push(path));
            }
            SessionEvent::ForwardReady { local_port, .. } => self.update(id, |it| {
                if let Some(port) = &mut it.port {
                    port.local_port = Some(local_port);
                }
                it.state = State::Running;
            }),
            SessionEvent::ForwardStream { count } => self.update(id, |it| it.streams = count),
            SessionEvent::ForwardTraffic { streams, bytes } => self.update(id, |it| {
                it.streams = streams;
                it.traffic += bytes;
            }),
            SessionEvent::PeerMessage { direction, text } => {
                let message = Message {
                    mine: direction == "sent",
                    text,
                    time: chrono::Utc::now(),
                };
                self.with_entry(id, |it| {
                    if it.messages.len() >= crate::MAX_MESSAGES {
                        it.messages.remove(0);
                    }
                    it.messages.push(message.clone());
                });
                let session = id.to_string();
                self.tell(Event::Message { session, message });
            }
            SessionEvent::TerminalClosed { end, .. } => self.update(id, |it| it.end = Some(end)),
            SessionEvent::State { state } => self.heard_state(id, &state),
            _ => {}
        }
    }

    fn heard_state(&self, id: &str, state: &str) {
        let code = self.with_entry(id, |it| (it.code.clone(), it.uses));
        let (code, uses) = code.unwrap_or_default();
        self.update(id, |it| match (state, code) {
            ("calling", _) => it.state = State::Calling,
            ("asking", _) if it.state == State::Calling => it.state = State::Asking,
            ("accepted", _) => it.state = State::Running,
            ("connection_lost", Some(code)) => {
                it.state = State::Lost { code };
                it.connection = None;
                it.streams = 0;
            }
            // Somebody else can use the same code now.
            ("peer_left", Some(code)) if uses > 1 => {
                it.state = State::Code { code };
                it.connection = None;
                it.streams = 0;
            }
            _ => {}
        });
    }

    async fn finish(&self, id: &str, result: anyhow::Result<()>) {
        let delivered = self.deliver(id).await;
        let result = result.map_err(Error::from).and(delivered);
        let stopped = self.with_entry(id, |it| it.stopped).unwrap_or_default();
        let relays = self.settings().relay != "disabled";
        let last = self.with_entry(id, |entry| {
            let mut last = entry.session.clone();
            let transfer = matches!(
                last.kind,
                Kind::Send
                    | Kind::Receive
                    | Kind::Pair
                    | Kind::SendClipboard
                    | Kind::ReceiveClipboard
            );
            last.state = match result {
                Ok(()) if stopped && !transfer => State::Stopped,
                Ok(()) => State::Done,
                Err(_) if stopped => State::Stopped,
                Err(error) if error.code == Code::Declined => State::Declined,
                Err(error) => State::Failed { error },
            };
            // They could be sent again, but only to a device.
            let failed = matches!(last.state, State::Failed { .. });
            if !failed || last.peer.is_none() {
                entry.sources = Files::default();
            }
            last.streams = 0;
            last.can_relay = relays
                && entry.again.is_some()
                && entry.context.is_direct_only()
                && matches!(&last.state, State::Failed { error } if error.code == Code::NoDirectPath);
            if !last.can_relay {
                entry.again = None;
            }
            (last, entry.met)
        });
        let Some((last, met)) = last else { return };
        // First, because a page looks there once it hears that this is over.
        if met {
            self.remember(Past::of(&last)).await;
        }
        self.update(id, |it| {
            (it.state, it.streams, it.can_relay) = (last.state, 0, last.can_relay);
        });
    }

    /// Take what has arrived to where the person finds it, even if the rest did
    /// not arrive.
    async fn deliver(&self, id: &str) -> Result<()> {
        let Some(deliver) = self.0.options.deliver.clone() else {
            return Ok(());
        };
        let arrived = self.with_entry(id, |it| std::mem::take(&mut it.arrived));
        let mut failed = None;
        for path in arrived.unwrap_or_default() {
            match deliver_one(&deliver, path).await {
                Ok(name) => self.update(id, |it| it.saved.push(name)),
                // The others may still fit.
                Err(error) => failed = Some(error),
            }
        }
        failed.map_or(Ok(()), |error| {
            let message = format!(
                "a file arrived but could not be saved: {error}. Punch tries again when it starts"
            );
            Err(Error::new(Code::Other, message))
        })
    }

    /// Files that arrived earlier and could not be taken to their place.
    pub(crate) fn deliver_rest(&self) {
        let Some(deliver) = self.0.options.deliver.clone() else {
            return;
        };
        let Ok(folder) = std::fs::read_dir(self.folder()) else {
            return;
        };
        let all = folder.flatten().map(|it| it.path());
        let (own, files): (Vec<_>, Vec<_>) = all.partition(|it| ends_with(it, &OWN));
        let app = self.clone();
        // A large folder takes a while, and nothing else has to wait for it.
        tokio::spawn(async move {
            // Folders that were delivered, but not completely deleted.
            for path in own.into_iter().filter(|it| ends_with(it, &[DONE])) {
                let _ = tokio::fs::remove_dir_all(path).await;
            }
            let mut saved = vec![];
            for path in files {
                // Of somebody whose files were being collected.
                if path.is_dir() && !clear_rests(&path).await {
                    continue;
                }
                match deliver_one(&deliver, path).await {
                    Ok(name) => saved.push(name),
                    Err(error) => tracing::warn!("a received file could not be saved: {error}"),
                }
            }
            if !saved.is_empty() {
                app.0.late.send_replace(saved);
            }
        });
    }
}

/// Put text on the clipboard here, unless nobody waits for that any more.
pub(crate) async fn put(put: crate::Clipboard, text: Text) -> anyhow::Result<()> {
    // Dropped when somebody stops this. What was started goes on alone.
    let wanted = Arc::new(());
    let still = Arc::downgrade(&wanted);
    let putting = move || put(text.reveal(), &|| still.strong_count() > 0);
    let put = tokio::task::spawn_blocking(putting).await?;
    drop(wanted);
    put
}

/// The endings of what is not complete yet, and of what is being deleted. Nothing
/// can arrive with one of these.
const OWN: [&str; 4] = [DONE, "punch_partial", "punch_state", "punch_tmp"];
const DONE: &str = "punch_done";

fn ends_with(path: &Path, endings: &[&str]) -> bool {
    let its = path.extension().and_then(|it| it.to_str());
    its.is_some_and(|it| endings.contains(&it))
}

/// Take away what did not arrive completely in the folder of a person, and the
/// folder if nothing else is there. Says whether it still exists.
pub(crate) async fn clear_rests(folder: &Path) -> bool {
    // A small file may still be on its way to the disk.
    for _ in 0..5 {
        if !clear_once(folder).await {
            return false;
        }
        if !has_rests(folder).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    true
}

async fn has_rests(folder: &Path) -> bool {
    let Ok(mut all) = tokio::fs::read_dir(folder).await else {
        return false;
    };
    while let Ok(Some(it)) = all.next_entry().await {
        if ends_with(&it.path(), &OWN) {
            return true;
        }
    }
    false
}

/// Says whether the folder is still there.
async fn clear_once(folder: &Path) -> bool {
    if let Ok(mut all) = tokio::fs::read_dir(folder).await {
        while let Ok(Some(it)) = all.next_entry().await {
            let path = it.path();
            if !ends_with(&path, &OWN) {
                continue;
            }
            // Of a link, only the link goes.
            let _ = match it.file_type().await {
                Ok(kind) if kind.is_dir() => tokio::fs::remove_dir_all(path).await,
                _ => tokio::fs::remove_file(path).await,
            };
        }
    }
    tokio::fs::remove_dir(folder).await.is_err()
}

async fn deliver_one(deliver: &crate::Deliver, path: PathBuf) -> anyhow::Result<String> {
    let deliver = Arc::clone(deliver);
    tokio::task::spawn_blocking(move || deliver(&path)).await?
}

impl Run {
    pub(crate) fn update(&self, change: impl FnOnce(&mut Session)) {
        self.app.update(&self.id, change);
    }

    pub(crate) fn state(&self, state: State) {
        self.update(|it| it.state = state);
    }

    pub(crate) fn met(&self) {
        self.app.with_entry(&self.id, |it| it.met = true);
    }

    pub(crate) fn show_code(&self, code: String, uses: u32) {
        self.app.with_entry(&self.id, |it| {
            it.code = Some(code.clone());
            it.uses = uses;
        });
        self.state(State::Code { code });
    }

    pub(crate) async fn caller(&self) -> Result<Caller> {
        self.app.caller(self.context.clone()).await
    }

    /// Ask the person here. Stopping the session counts as a no.
    pub(crate) async fn ask(
        &self,
        ask: Ask,
        time: Duration,
        gone: impl Future<Output = ()>,
    ) -> Answered {
        let app = &self.app;
        let peer = app.with_entry(&self.id, |it| it.session.peer.clone());
        let cancelled = self.context.cancellation_token();
        tokio::select! {
            answered = app.ask(Some(&self.id), peer.flatten(), ask, time, gone) => answered,
            () = cancelled.cancelled() => Answered::No,
        }
    }

    /// What is typed into a chat, until the session ends or is stopped.
    fn keyboard(&self) -> BufReader<DuplexStream> {
        let (mut typed, reader) = tokio::io::duplex(64 * 1024);
        let (keyboard, mut messages) = mpsc::channel::<String>(32);
        self.app
            .with_entry(&self.id, |entry| entry.chat = Some(keyboard));
        tokio::spawn(async move {
            while let Some(message) = messages.recv().await {
                for line in message.lines().filter(|line| !line.trim().is_empty()) {
                    if typed
                        .write_all(format!("{line}\n").as_bytes())
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
        });
        BufReader::new(reader)
    }

    pub(crate) fn files_question(&self, files: &[TransferMeta], folder: &Path) -> Ask {
        let taken = files.iter().enumerate();
        let taken = taken.filter(|(_, it)| folder.join(&it.filename).exists());
        Ask::Files {
            files: files.iter().map(FileInfo::from).collect(),
            folder: self.app.saved_in(),
            existing: taken.map(|(index, _)| index).collect(),
            guest: None,
        }
    }

    /// Files offered with a code.
    async fn receive(self, receiver: FileReceiver) -> anyhow::Result<()> {
        let files = receiver.files().to_vec();
        let shown = files.iter().map(FileInfo::from).collect();
        self.update(|it| (it.kind, it.files) = (Kind::Receive, shown));
        self.met();
        let folder = self.app.folder();
        let ask = self.files_question(&files, &folder);
        let answered = self
            .ask(ask, crate::OWN_QUESTION, std::future::pending())
            .await;
        let chosen = match answered {
            Answered::Yes(answer) => chosen(answer, files.len()),
            _ => vec![],
        };
        log_choice(&files, &chosen, &receiver.sender_id(), &folder).await?;
        if chosen.is_empty() {
            let _ = receiver.decline().await;
            return Err(declined());
        }
        self.state(State::Running);
        tokio::fs::create_dir_all(&folder).await?;
        let conflict = OnConflict::KeepBoth;
        receiver.accept_some(&folder, &chosen, conflict).await?;
        Ok(())
    }

    async fn costs_money(&self) -> bool {
        let Some(metered) = self.app.0.options.metered.clone() else {
            return false;
        };
        let metered = tokio::task::spawn_blocking(move || metered()).await;
        metered.unwrap_or(true)
    }

    /// Ends what nobody was asked about once the network costs money: a connection
    /// outlives the way from Wi-Fi to mobile data.
    async fn until_it_costs_money(&self) {
        while !self.costs_money().await {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        self.context.cancellation_token().cancel();
    }

    /// Whether a person allowed this device to send such files without a question,
    /// and it did not send too much yet.
    async fn is_unasked(&self, request: &mut FilesRequest) -> bool {
        let device = request.device();
        if !device.unasked_files || !request.is_plain() {
            return false;
        }
        if self.costs_money().await {
            return false;
        }
        let files = request.files().iter();
        let count = |it: &TransferMeta| {
            let inside = it.folder.as_ref();
            1 + inside.map_or(0, |it| u64::from(it.files) + u64::from(it.folders))
        };
        let (bytes, files) = files.fold((0u64, 0u64), |(bytes, files), it| {
            (bytes.saturating_add(it.total_size), files + count(it))
        });
        let fits = lock(&self.app.0.unasked).take(&device.id, bytes, files, Instant::now());
        // Last, because from then on the session ends with that permission.
        fits && request.needs_no_answer().await
    }

    /// Files offered by a paired device.
    async fn fetch(self, mut request: FilesRequest) -> anyhow::Result<()> {
        let folder = self.app.folder();
        let unasked = self.is_unasked(&mut request).await;
        let answered = if unasked {
            self.update(|it| it.unasked = true);
            Answered::Yes(Answer::default())
        } else {
            let ask = self.files_question(request.files(), &folder);
            self.ask(ask, THEIR_QUESTION, request.gone()).await
        };
        self.met();
        let chosen = match answered {
            Answered::Yes(answer) => chosen(answer, request.files().len()),
            Answered::No => vec![],
            Answered::Gone => {
                request.decline().await?;
                return Err(left());
            }
        };
        if chosen.is_empty() {
            request.decline().await?;
            return Err(declined());
        }
        self.state(State::Running);
        let conflict = OnConflict::KeepBoth;
        let taking = request.accept(&folder, &chosen, conflict, &self.context);
        let mut taking = std::pin::pin!(taking);
        if unasked && self.app.0.options.metered.is_some() {
            tokio::select! {
                taken = &mut taking => return taken.map(drop),
                () = self.until_it_costs_money() => {}
            }
            // It ends by itself now, and keeps what is there to go on later.
            if taking.await.is_err() {
                let message = "The network costs money now, so Punch stopped. If it is sent again, Punch asks you first.";
                return Err(Error::new(Code::Other, message).into());
            }
            return Ok(());
        }
        taking.await.map(drop)
    }

    async fn join_chat(self, request: ChatRequest) -> anyhow::Result<()> {
        match self.ask(Ask::Chat, THEIR_QUESTION, request.gone()).await {
            Answered::Yes(_) => {}
            answered => {
                request.decline().await;
                return Err(refusal(&answered));
            }
        }
        self.met();
        let (reader, log) = (self.keyboard(), self.app.settings().chat_log);
        self.state(State::Running);
        let chatting = request.accept(log, reader, tokio::io::sink(), &self.context);
        chatting.await.map(drop)
    }

    async fn take_text(self, request: ClipboardRequest) -> anyhow::Result<()> {
        let Some(put) = self.app.0.options.clipboard.clone() else {
            request.turn_away().await;
            let message = "Punch cannot use the clipboard of this device.";
            return Err(Error::new(Code::Other, message).into());
        };
        let about = request.about();
        let ask = Ask::Clipboard {
            bytes: about.bytes,
            lines: about.lines,
            hidden: about.hidden,
            opens: about.link.is_some() && self.app.0.options.open_link.is_some(),
            link: about.link.clone(),
        };
        let open = match self.ask(ask, THEIR_QUESTION, request.gone()).await {
            Answered::Yes(answer) => answer.open,
            answered => {
                request.decline().await;
                return Err(refusal(&answered));
            }
        };
        self.met();
        self.state(State::Running);
        request
            .accept(|text| crate::work::put(put, text), &self.context)
            .await?;
        // What arrived is exactly what the question showed.
        let opener = self.app.0.options.open_link.clone().filter(|_| open);
        if let (Some(opener), Some(link)) = (opener, about.link) {
            let opening = tokio::task::spawn_blocking(move || opener(&link));
            opening.await?.map_err(|_| {
                // What the system says can repeat the address.
                tracing::warn!("the link cannot be opened");
                let message = "The link is on your clipboard, but it could not be opened.";
                Error::new(Code::Other, message)
            })?;
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    async fn host_terminal(
        self,
        request: punch_core::devices::shell::TerminalRequest,
    ) -> anyhow::Result<()> {
        let settings = self.app.devices().await?.settings()?;
        let ask = Ask::Terminal {
            unlocked: request.is_unlocked(),
            administrator: request.is_administrator(),
            idle_minutes: settings.idle_minutes,
            max_minutes: settings.max_minutes,
        };
        match self.ask(ask, THEIR_QUESTION, request.gone()).await {
            Answered::Yes(_) => {}
            answered => {
                request.decline().await;
                return Err(refusal(&answered));
            }
        }
        lock(&self.app.0.watched).clear();
        self.state(State::Running);
        let end = request.accept(&self.context).await?;
        self.update(|it| it.end = Some(end));
        Ok(())
    }

    /// Use a port offered with a code.
    async fn use_code_port(self, guest: ForwardGuest) -> anyhow::Result<()> {
        let offer = *guest.offer();
        let port = Port {
            port: offer.port,
            protocol: offer.protocol,
            name: crate::services::name_of(offer.port).to_string(),
            local_port: None,
        };
        self.update(|it| (it.kind, it.port) = (Kind::UsePort, Some(port.clone())));
        self.met();
        let never = std::future::pending();
        let answered = self.ask(Ask::Port { port }, crate::OWN_QUESTION, never);
        let Answered::Yes(_) = answered.await else {
            let _ = guest.decline().await;
            return Err(declined());
        };
        self.state(State::Calling);
        guest.bind(None).await?.run().await
    }

    /// Compare the words, and then keep the device or not.
    async fn introduce(self, met: Introduction) -> anyhow::Result<()> {
        self.met();
        let ask = Ask::Pair {
            name: met.name().to_string(),
            platform: met.platform().to_string(),
            words: met.words().iter().map(|word| word.to_string()).collect(),
            replaces: met.replaces().map(|device| device.name),
        };
        match self.ask(ask, crate::OWN_QUESTION, met.gone()).await {
            Answered::Yes(_) => {}
            answered => {
                met.reject().await;
                return Err(refusal(&answered));
            }
        }
        // Until the other person has compared them as well.
        self.state(State::Asking);
        let device = met.approve().await?;
        self.update(|it| it.peer = Some(Peer::from(&device)));
        self.app.listen().await?;
        let app = self.app.clone();
        tokio::spawn(async move {
            let asked = app.ask_permissions(&device.id, vec![]).await;
            if let Err(error) = asked {
                tracing::warn!("no permissions were given: {error}");
            }
        });
        Ok(())
    }
}

/// Keep which files a person took from somebody who is not paired.
pub(crate) async fn log_choice(
    files: &[TransferMeta],
    chosen: &[usize],
    sender: &str,
    folder: &Path,
) -> anyhow::Result<()> {
    for (index, meta) in files.iter().enumerate() {
        let consent = safety::TransferConsent::of(meta, sender);
        let (size, accepted) = (meta.total_size, chosen.contains(&index));
        safety::log_acceptance(&consent, size, accepted, &folder.to_string_lossy()).await?;
    }
    Ok(())
}

/// Which files somebody chose. Nothing said means all of them.
pub(crate) fn chosen(answer: Answer, count: usize) -> Vec<usize> {
    let mut chosen = answer.files.unwrap_or_else(|| (0..count).collect());
    chosen.retain(|index| *index < count);
    chosen.sort_unstable();
    chosen.dedup();
    chosen
}

pub(crate) fn declined() -> anyhow::Error {
    Error::new(Code::Declined, "It was declined on this device.").into()
}

pub(crate) fn left() -> anyhow::Error {
    Error::new(Code::OtherLeft, "The other device did not wait any longer.").into()
}

pub(crate) fn refusal(answered: &Answered) -> anyhow::Error {
    match answered {
        Answered::Gone => left(),
        _ => declined(),
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Stops sharing when the session is over, however that happens.
struct Shared(reach::Shares, String);

impl Drop for Shared {
    fn drop(&mut self) {
        self.0.remove(&self.1);
    }
}

/// What a terminal of this computer showed last.
#[derive(Default)]
pub(crate) struct Watched {
    parts: std::collections::VecDeque<String>,
    bytes: usize,
}

impl Watched {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn add(&mut self, part: String) {
        self.bytes += part.len();
        self.parts.push_back(part);
        while self.bytes > MAX_WATCHED {
            let Some(old) = self.parts.pop_front() else {
                return;
            };
            self.bytes -= old.len();
        }
    }
}

fn watcher(app: &Arc<Inner>) -> impl Fn(String) + Send + Sync + 'static {
    let app = Arc::downgrade(app);
    move |text| {
        let Some(app) = app.upgrade() else { return };
        lock(&app.watched).add(text.clone());
        App(app).tell(Event::Watched { text });
    }
}

/// Take what paired devices want, for as long as this device is reachable, and
/// what it started until then.
async fn receive(
    app: Weak<Inner>,
    turn: u64,
    mut questions: mpsc::Receiver<Incoming>,
    mut online: watch::Receiver<bool>,
    mut terminals: mpsc::UnboundedReceiver<SessionEvent>,
) {
    let (mut asking, mut telling) = (true, true);
    // Terminals that nobody here was asked about, with their sessions.
    let mut unattended: Vec<(String, String)> = vec![];
    loop {
        tokio::select! {
            question = questions.recv(), if asking => {
                let Some(app) = app.upgrade().map(App) else { return };
                match question {
                    Some(question) => app.incoming(question),
                    None => asking = false,
                }
            }
            changed = online.changed(), if telling => {
                let Some(app) = app.upgrade().map(App) else { return };
                let current = app.0.turn.load(std::sync::atomic::Ordering::SeqCst) == turn;
                match changed {
                    Ok(()) if current => app.set_online(*online.borrow_and_update()),
                    Ok(()) => telling = false,
                    Err(_) => {
                        telling = false;
                        if current {
                            app.set_online(false);
                        }
                    }
                }
            }
            event = terminals.recv() => {
                let Some(app) = app.upgrade().map(App) else { return };
                match event {
                    Some(SessionEvent::TerminalOpened { id, device, .. }) => {
                        let session = app.unattended(&device).await;
                        unattended.push((id, session));
                    }
                    Some(SessionEvent::TerminalClosed { id, end }) => {
                        let found = unattended.iter().position(|(it, _)| *it == id);
                        if let Some(found) = found {
                            let (_, session) = unattended.swap_remove(found);
                            app.update(&session, |it| {
                                it.end = Some(end);
                                it.state = match end {
                                    End::Stopped => State::Stopped,
                                    _ => State::Done,
                                };
                            });
                        }
                    }
                    Some(_) => {}
                    None => return,
                }
            }
        }
    }
}

impl App {
    /// The person here has to see this one too.
    async fn unattended(&self, device: &str) -> String {
        lock(&self.0.watched).clear();
        let all = self.list_devices().await.unwrap_or_default();
        let known = all.iter().find(|it| it.name == device).map(Peer::from);
        let peer = known.unwrap_or_else(|| Peer {
            id: String::new(),
            name: device.to_string(),
        });
        let id = self.add(Kind::HostedTerminal, Some(peer), self.context(), None);
        self.update(&id, |it| it.state = State::Running);
        id
    }
}

/// Hand the output of a terminal to its page, as fast as that can show it.
async fn show(mut output: DuplexStream, room: Arc<Semaphore>, screen: Screen) {
    let mut buffer = vec![0; 16 * 1024];
    // A character that is not complete yet.
    let mut kept: Vec<u8> = vec![];
    while let Ok(length @ 1..) = output.read(&mut buffer).await {
        kept.extend_from_slice(&buffer[..length]);
        let whole = match std::str::from_utf8(&kept) {
            Ok(text) => text.len(),
            Err(error) => error.valid_up_to(),
        };
        let rest = kept.split_off(whole);
        let text = String::from_utf8(std::mem::replace(&mut kept, rest)).unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let Ok(permits) = room.acquire_many(text.len() as u32).await else {
            return;
        };
        permits.forget();
        screen(text);
    }
}

/// Only so that the type is part of what a page can ask for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharePort {
    pub port: u16,
    pub protocol: ForwardProtocol,
    #[serde(default)]
    pub name: String,
    pub to: Target,
    /// How many devices may use the code, one after another.
    #[serde(default = "one")]
    pub uses: u32,
}

fn one() -> u32 {
    1
}

impl App {
    /// Stop one session. The other side is told.
    pub async fn stop(&self, id: &str) -> Result<()> {
        let (kind, context, polite) = {
            let mut list = self.list();
            let entry = list
                .sessions
                .get_mut(&number(id)?)
                .ok_or_else(Error::unknown)?;
            entry.stopped = true;
            // Closing the keyboard is how one leaves a chat or a terminal.
            let left = [
                entry.chat.take().is_some(),
                entry.terminal.take().is_some(),
                entry.hands.take().is_some(),
                entry.phone.take().is_some(),
            ];
            entry.room.close();
            let running = entry.session.state == State::Running;
            let polite = running && left.contains(&true);
            (entry.session.kind, entry.context.clone(), polite)
        };
        if matches!(kind, Kind::HostedTerminal | Kind::HostedPointer) {
            self.stop_terminals().await?;
        }
        if polite {
            tokio::spawn(async move {
                tokio::time::sleep(GOODBYE).await;
                context.cancellation_token().cancel();
            });
        } else {
            context.cancellation_token().cancel();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_relay_for_once_is_asked_for_and_changes_no_setting() {
        let folder = std::env::temp_dir().join(format!("punch-once-{}", uuid::Uuid::new_v4()));
        let home = folder.join("home");
        std::fs::create_dir(&folder).unwrap();
        punch_core::private_fs::ensure_directory(&home).unwrap();
        // Nobody listens there.
        let settings = r#"{"server":"ws://127.0.0.1:9","direct_only":true}"#;
        std::fs::write(home.join("app.json"), settings).unwrap();
        let app = App::new(crate::Options {
            downloads: folder.join("downloads"),
            home: Some(home),
            ..Default::default()
        });
        let app = app.unwrap();
        let fail = |kind, direct_only| {
            let context = OperationContext::default().with_direct_only(direct_only);
            let again = Some(Again::Code("7421-K7M-Q2X".into()));
            app.begin_with(context, Kind::Open, None, again, move |_| async move {
                Err(Error::new(kind, "no way").into())
            })
        };
        let over = |id: String| {
            let app = app.clone();
            async move {
                loop {
                    let session = app.session(&id).unwrap();
                    if session.state.is_over() {
                        return session;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        };
        // Another reason, or the other device is the one that wants no relay.
        for (kind, direct_only) in [(Code::NoDirectPath, false), (Code::Lost, true)] {
            let session = over(fail(kind, direct_only)).await;
            assert!(!session.can_relay);
            assert!(app.relay_once(&session.id).await.is_err());
        }

        let refused = over(fail(Code::NoDirectPath, true)).await;
        assert!(refused.can_relay);
        let reply = |yes| {
            let app = app.clone();
            async move {
                let question = loop {
                    if let Some(question) = app.overview().questions.into_iter().next() {
                        break question;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                };
                assert_eq!(question.ask, Ask::RelayOnce);
                tokio::time::sleep(Duration::from_millis(600)).await;
                let answer = Answer {
                    yes,
                    ..Default::default()
                };
                app.answer(&question.id, answer).unwrap();
            }
        };
        let (no, ()) = tokio::join!(app.relay_once(&refused.id), reply(false));
        assert_eq!(no.unwrap(), None);
        assert!(app.session(&refused.id).unwrap().can_relay);

        let (yes, ()) = tokio::join!(app.relay_once(&refused.id), reply(true));
        let again = yes.unwrap().unwrap();
        assert_ne!(again, refused.id);
        let direct_only = app.with_entry(&again, |it| it.context.is_direct_only());
        assert_eq!(direct_only, Some(false));
        assert!(app.settings().direct_only && app.context().is_direct_only());
        assert!(app.relay_once(&refused.id).await.is_err());
        app.stop_all().await;
        let _ = std::fs::remove_dir_all(folder);
    }
}
