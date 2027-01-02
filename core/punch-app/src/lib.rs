//! What the desktop and Android apps of Punch share, without any user
//! interface.
//!
//! [`App`] owns everything that runs. A page asks it for something, gets a
//! session number back at once, and then hears about it in [`Event`]s. Whatever
//! gives access or cannot be undone becomes a [`Question`] first, and
//! [`App::answer`] must only be reachable from a question window or a native
//! dialog, never from the main page.
//!
//! A page never names a file or a folder. It gets numbers for files that a
//! person chose in a system dialog, dropped, or shared from another app.

mod copied;
mod error;
mod group;
mod history;
mod model;
mod nearby;
mod notice;
mod notified;
pub mod phone;
mod ports;
mod remote;
mod services;
mod settings;
mod sheet;
pub mod tv;
mod unasked;
mod work;

pub use error::{Code, Error, Result};
pub use history::{Outcome, Past, PastFile};
pub use model::*;
pub use nearby::{Offered, OpenLink, Ring};
pub use notice::{Arrivals, Notice};
pub use notified::Show;
pub use phone::Display;
pub use remote::{Hands, TakeHands};
pub use settings::{Change, HapticPart, Haptics, SavedPort, Settings, DEFAULT_SERVER};
pub use sheet::{size, Choice, Reply, Sheet};
pub use tv::Filming;
pub use work::{Screen, SharePort};

use punch_core::devices::reach::{Reachable, Shares};
use punch_core::devices::remote::Action;
use punch_core::devices::terminal::TerminalInput;
use punch_core::devices::unlock::UnlockKey;
use punch_core::devices::{DeviceInfo, Devices, Permission, SecretStore};
use punch_core::folder::Folder;
use punch_core::transfer::Source;
use punch_core::OperationContext;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::future::Future;
use std::io::Seek;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot, watch, Semaphore};
use work::Answered;

/// How long a question about something this side started stays open.
const OWN_QUESTION: Duration = Duration::from_secs(5 * 60);
/// Nobody reads a question faster. A click that was meant for something else
/// must not answer it.
const TOO_SOON: Duration = Duration::from_millis(500);
/// Sessions that are over and still in the list.
const MAX_OVER: usize = 30;
const MAX_MESSAGES: usize = 1000;
const MAX_PICKED: usize = 200;
/// Terminal output that a page has not shown yet. More waits at the other side.
const TERMINAL_WINDOW: usize = 512 * 1024;

#[derive(Default)]
pub struct Options {
    /// Where received files go until the person chooses another folder.
    pub downloads: PathBuf,
    /// Instead of `~/.punch`.
    pub home: Option<PathBuf>,
    /// Keeps the key of this device, on systems where Punch cannot.
    pub key_store: Option<Arc<dyn SecretStore>>,
    /// A key that needs a finger, face or the screen lock for each use.
    pub unlock: Option<Arc<dyn UnlockKey>>,
    /// Takes every file and whole folder that has arrived to where the person finds it, and
    /// tells its name there. For systems where Punch cannot write to that
    /// place itself. May block.
    pub deliver: Option<Deliver>,
    /// Puts text on the clipboard. Without it, nobody can send any here. May
    /// block. It must not keep the text anywhere else.
    pub clipboard: Option<Clipboard>,
    /// Without it, links can only be copied.
    pub open_link: Option<OpenLink>,
    /// For phones. Without it, nobody can make this device ring.
    pub ring: Option<Ring>,
    /// For computers. Without it, nobody can control this one.
    pub control: Option<TakeHands>,
    /// For phones. Without it, nobody can see or use this one.
    pub screen: Option<Arc<dyn Display>>,
    /// For phones. Without it, this one cannot show its screen on a TV.
    pub film: Option<Arc<dyn Filming>>,
    /// For computers. Without it, no phone can show its notifications here.
    pub notify: Option<Show>,
    /// For phones. Keeps a locked one from sleeping for that long, and nothing
    /// lets it sleep again. May block.
    pub awake: Option<Arc<dyn Fn(std::time::Duration) + Send + Sync>>,
    /// For devices that may find this one. May block.
    pub battery: Option<punch_core::devices::reach::ReadBattery>,
    /// Whether using the network costs money now. Then files are only taken after
    /// a question. May block.
    pub metered: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// This runs on a TV. Then others can show their screen on it, and nothing
    /// else.
    pub television: bool,
    /// The version for phones that can neither read notifications nor let a
    /// computer see and use the screen.
    pub basic: bool,
    /// What to call that place, for example "Downloads/Punch".
    pub delivered_to: Option<String>,
}

/// Gets the text, and tells whether it is still wanted. That has to be asked
/// right before the text is put there: a person can stop it meanwhile.
pub type Clipboard = Arc<dyn Fn(&str, &dyn Fn() -> bool) -> anyhow::Result<()> + Send + Sync>;
pub type Deliver = Arc<dyn Fn(&Path) -> anyhow::Result<String> + Send + Sync>;

#[derive(Clone)]
pub struct App(Arc<Inner>);

struct Inner {
    options: Options,
    home: PathBuf,
    settings: Mutex<Settings>,
    /// Held from reading settings or terminal limits until the new ones are stored.
    changing: tokio::sync::Mutex<()>,
    /// Opened at the first need, because opening makes the key of this device.
    devices: tokio::sync::Mutex<Option<Devices>>,
    shares: Shares,
    reachable: Mutex<Option<Reachable>>,
    events: broadcast::Sender<Event>,
    list: Mutex<List>,
    numbers: AtomicU64,
    started: AtomicBool,
    /// Counts how often this device became reachable, so that an earlier time
    /// does not say anything about the current one.
    turn: AtomicU64,
    /// What a terminal of this computer showed last.
    watched: Mutex<work::Watched>,
    /// What each device sent without anybody being asked.
    unasked: Mutex<unasked::Allowance>,
    /// Text on its way because it was copied.
    copied: copied::Copied,
    rung: nearby::Rung,
    tvs: Mutex<tv::Tvs>,
    notified: notified::Notified,
    /// Devices that use the keys for media here.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    media: Mutex<HashMap<String, OperationContext>>,
    /// Files of an earlier run that could only be saved now.
    late: watch::Sender<Vec<String>>,
}

#[derive(Default)]
struct List {
    sessions: BTreeMap<u64, Entry>,
    questions: BTreeMap<u64, Open>,
    picked: HashMap<String, (FileInfo, Chosen)>,
    offered: Option<(Offered, punch_core::devices::clipboard::Text)>,
    online: bool,
}

/// What a person picked. Several sessions can send the same.
type Files = Arc<Vec<(FileInfo, Chosen)>>;

enum Chosen {
    File(File),
    Folder(Folder),
}

impl Chosen {
    /// To send it. It can be sent again afterwards.
    fn source(&self, name: &str) -> std::io::Result<Source> {
        Ok(match self {
            Self::File(file) => {
                let mut again = file.try_clone()?;
                again.rewind()?;
                Source::new(name, again)
            }
            Self::Folder(folder) => Source::folder(folder.clone()),
        })
    }
}

struct Entry {
    session: Session,
    context: OperationContext,
    /// Progress is told a few times a second, not for every packet.
    told: Instant,
    messages: Vec<Message>,
    chat: Option<mpsc::Sender<String>>,
    terminal: Option<mpsc::Sender<TerminalInput>>,
    hands: Option<mpsc::Sender<Action>>,
    phone: Option<mpsc::Sender<punch_core::devices::phone::Hand>>,
    /// For a code for a group: who the person here is, and what they send.
    join: Option<oneshot::Sender<(String, Files)>>,
    /// How much more output the page can take.
    room: Arc<Semaphore>,
    /// The person here stopped it.
    stopped: bool,
    /// The other side was there at some point.
    met: bool,
    code: Option<String>,
    /// How many devices can use the code.
    uses: u32,
    /// How to start the same again with a relay, if there is no direct way.
    again: Option<Again>,
    /// For a terminal or a pointer: until when the next one to this device may use a relay.
    relay_next: Option<Instant>,
    /// What is being sent, to try again.
    sources: Files,
    /// Files that are complete.
    arrived: Vec<PathBuf>,
}

/// What a person started, to start it again.
enum Again {
    /// With [`Entry::sources`].
    Files,
    Code(String),
    Port(String, SharedPort, Option<u16>),
    Chat(Target),
    /// The page of the terminal or the pointer starts it.
    Page,
}

struct Open {
    question: Question,
    since: Instant,
    answer: oneshot::Sender<Answer>,
}

fn number(id: &str) -> Result<u64> {
    id.parse().map_err(|_| Error::unknown())
}

impl App {
    /// Does not connect to anything yet; see [`App::start`]. Call it before
    /// anything else of Punch runs.
    pub fn new(options: Options) -> anyhow::Result<Self> {
        let home = match &options.home {
            Some(home) => {
                punch_core::private_fs::ensure_directory(home)?;
                home.clone()
            }
            None => punch_core::private_fs::state_directory(false)?,
        };
        let settings = Settings::read(&home);
        let relay = punch_core::peer::RELAY_VARIABLE;
        if !settings.relay.is_empty() && std::env::var_os(relay).is_none() {
            std::env::set_var(relay, &settings.relay);
        }
        let shares = Shares::default();
        if let Some(battery) = &options.battery {
            shares.show_battery(Arc::clone(battery));
        }
        Ok(Self(Arc::new(Inner {
            settings: Mutex::new(settings),
            changing: tokio::sync::Mutex::default(),
            options,
            home,
            devices: tokio::sync::Mutex::new(None),
            shares,
            reachable: Mutex::new(None),
            events: broadcast::channel(4096).0,
            list: Mutex::default(),
            numbers: AtomicU64::new(1),
            started: AtomicBool::new(false),
            turn: AtomicU64::new(0),
            watched: Mutex::default(),
            unasked: Mutex::default(),
            copied: copied::Copied::default(),
            rung: nearby::Rung::default(),
            tvs: Mutex::default(),
            notified: notified::Notified::default(),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            media: Mutex::default(),
            late: watch::Sender::default(),
        })))
    }

    /// Be reachable for paired devices, if there are any. Call it once the app
    /// is on the screen, and again when it comes back to it.
    pub async fn start(&self) -> Result<()> {
        // Later, files could be there that are only just arriving.
        if !self.0.started.swap(true, Ordering::SeqCst) {
            self.deliver_rest();
        }
        let known = match &self.0.options.home {
            Some(home) => home.join("devices.json").exists(),
            None => Devices::exist()?,
        };
        if known {
            self.devices().await?;
            self.listen().await?;
        }
        Ok(())
    }

    /// Paired devices cannot reach this one any more. What runs goes on.
    pub fn pause(&self) {
        *self.reachable() = None;
        self.set_online(false);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }

    /// Files that arrived before Punch was closed, once they are saved. No session
    /// tells about them any more.
    pub fn late(&self) -> watch::Receiver<Vec<String>> {
        self.0.late.subscribe()
    }

    pub fn overview(&self) -> Overview {
        let list = self.list();
        Overview {
            sessions: list
                .sessions
                .values()
                .map(|it| it.session.clone())
                .collect(),
            questions: list
                .questions
                .values()
                .map(|it| it.question.clone())
                .collect(),
            picked: list
                .picked
                .iter()
                .map(|(id, (file, _))| Picked {
                    id: id.clone(),
                    file: file.clone(),
                })
                .collect(),
            offered: list.offered.as_ref().map(|it| it.0.clone()),
            online: list.online,
        }
    }

    // ─── Sessions ───────────────────────────────────────────────────────────

    pub fn session(&self, id: &str) -> Result<Session> {
        let list = self.list();
        let entry = list.sessions.get(&number(id)?).ok_or_else(Error::unknown)?;
        Ok(entry.session.clone())
    }

    /// End every terminal of this computer, also those that `punch listen` or
    /// another app hosts. For the kill switch.
    pub async fn stop_terminals(&self) -> Result<()> {
        Ok(self.devices().await?.stop_terminals().await?)
    }

    pub async fn stop_all(&self) {
        let contexts: Vec<_> = {
            let mut list = self.list();
            let open = list.sessions.values_mut();
            let open = open.filter(|it| !it.session.state.is_over());
            let stop = |it: &mut Entry| {
                it.stopped = true;
                it.context.clone()
            };
            open.map(stop).collect()
        };
        for context in contexts {
            context.cancellation_token().cancel();
        }
        if let Some(devices) = self.0.devices.lock().await.as_ref() {
            let _ = devices.stop_terminals().await;
        }
    }

    /// Whether something would stop if the app closed now.
    pub fn is_busy(&self) -> bool {
        self.list()
            .sessions
            .values()
            .any(|it| !it.session.state.is_over())
    }

    /// Take a session that is over off the list.
    pub fn dismiss(&self, id: &str) -> Result<()> {
        let number = number(id)?;
        let mut list = self.list();
        if list
            .sessions
            .get(&number)
            .is_some_and(|it| it.session.state.is_over())
        {
            list.sessions.remove(&number);
            self.tell(Event::SessionRemoved { id: id.into() });
        }
        Ok(())
    }

    // ─── Files ──────────────────────────────────────────────────────────────

    /// Remember a file that a person chose. **Not for pages:** call it with what
    /// a system dialog, a drop or another app's share menu gave.
    pub fn pick(&self, name: &str, file: File) -> Result<Picked> {
        let meta = file.metadata().map_err(anyhow::Error::from)?;
        if !meta.is_file() {
            let message = format!("{name} is not a file");
            return Err(Error::new(Code::Other, message));
        }
        self.keep(FileInfo::new(name, meta.len(), None), Chosen::File(file))
    }

    /// The same for a whole folder.
    pub fn pick_folder(&self, folder: Folder) -> Result<Picked> {
        self.keep(FileInfo::of_folder(&folder), Chosen::Folder(folder))
    }

    fn keep(&self, file: FileInfo, chosen: Chosen) -> Result<Picked> {
        let picked = Picked {
            id: uuid::Uuid::new_v4().to_string(),
            file,
        };
        let mut list = self.list();
        if list.picked.len() >= MAX_PICKED {
            return Err(Error::new(
                Code::Other,
                "too many files are waiting to be sent",
            ));
        }
        list.picked
            .insert(picked.id.clone(), (picked.file.clone(), chosen));
        Ok(picked)
    }

    /// The same for a file or a folder with a path.
    pub async fn pick_path(&self, path: PathBuf) -> Result<Picked> {
        if tokio::fs::metadata(&path).await.is_ok_and(|it| it.is_dir()) {
            return self.pick_folder(Folder::scan(path).await?);
        }
        let name = path.file_name().map(|it| it.to_string_lossy().into_owned());
        let name = name.unwrap_or_default();
        let opened = tokio::task::spawn_blocking(move || File::open(&path)).await;
        let opened = opened.map_err(anyhow::Error::from)?;
        let file = opened.map_err(|error| {
            Error::new(Code::Other, format!("{name} cannot be opened: {error}"))
        })?;
        self.pick(&name, file)
    }

    /// Tell the pages about files that the person did not choose there.
    pub fn offer(&self, picked: Vec<Result<Picked>>) {
        let (mut files, mut problems) = (vec![], vec![]);
        for it in picked {
            match it {
                Ok(file) => files.push(file),
                Err(problem) => problems.push(problem),
            }
        }
        self.tell(Event::Picked { files, problems });
    }

    pub fn dragging(&self, over: bool) {
        self.tell(Event::Dragging { over });
    }

    pub fn unpick(&self, id: &str) {
        self.list().picked.remove(id);
    }

    fn take_picked(&self, ids: &[String]) -> Result<Files> {
        let mut list = self.list();
        if ids.is_empty() || !ids.iter().all(|id| list.picked.contains_key(id)) {
            return Err(Error::unknown());
        }
        let taken = ids.iter().filter_map(|id| list.picked.remove(id));
        Ok(Arc::new(taken.collect()))
    }

    /// Where a received file is, to open or show it. **Not for pages.** Nothing
    /// if the app that delivers files took it elsewhere.
    pub fn saved_at(&self, session: &str, index: usize) -> Option<PathBuf> {
        self.with_entry(session, |it| it.arrived.get(index).cloned())
            .flatten()
    }

    /// The same, to show to a person.
    pub fn saved_in(&self) -> String {
        let shown = self.0.options.delivered_to.clone();
        shown.unwrap_or_else(|| self.folder().to_string_lossy().into_owned())
    }

    /// Where received files go now.
    pub fn folder(&self) -> PathBuf {
        let chosen = self.settings().folder;
        chosen.unwrap_or_else(|| self.0.options.downloads.clone())
    }

    /// **Not for pages:** only a native dialog may choose the folder.
    pub async fn set_folder(&self, folder: PathBuf) -> Result<()> {
        let _one = self.0.changing.lock().await;
        let mut settings = self.settings();
        settings.folder = Some(folder);
        self.save(settings).await
    }

    /// Which device gets the clipboard with a shortcut. Choosing one asks first,
    /// because pressing it does not. `false` if the person did not want that.
    pub async fn set_clipboard_to(&self, device: Option<String>) -> Result<bool> {
        if let Some(device) = &device {
            let device = self.device(device).await?;
            let yes = self.ask_here(Some(&device), Ask::ClipboardKey).await?;
            if yes.is_none() {
                return Ok(false);
            }
        }
        let _one = self.0.changing.lock().await;
        let mut settings = self.settings();
        settings.clipboard_to = device;
        self.save(settings).await?;
        Ok(true)
    }

    // ─── Settings ───────────────────────────────────────────────────────────

    pub fn settings(&self) -> Settings {
        lock(&self.0.settings).clone()
    }

    /// Asks first if this gives up some protection. `false` if the person did
    /// not want that, and then nothing at all is changed.
    pub async fn change_settings(&self, change: Change) -> Result<bool> {
        let asked = self.settings().weaker(&change)?;
        if let Some(ask) = asked.clone() {
            if self.ask_here(None, ask).await?.is_none() {
                return Ok(false);
            }
        }
        let one = self.0.changing.lock().await;
        let old = self.settings();
        if old.weaker(&change)? != asked {
            return Err(changed_meanwhile());
        }
        let new = old.changed(change)?;
        let elsewhere = new.server != old.server || new.direct_only != old.direct_only;
        self.save(new).await?;
        drop(one);
        if elsewhere && self.reachable().is_some() {
            *self.reachable() = None;
            self.listen().await?;
        }
        Ok(true)
    }

    async fn save(&self, settings: Settings) -> Result<()> {
        settings.write(&self.0.home).await?;
        *lock(&self.0.settings) = settings;
        self.tell(Event::Settings);
        Ok(())
    }

    // ─── Devices ────────────────────────────────────────────────────────────

    pub async fn list_devices(&self) -> Result<Vec<DeviceInfo>> {
        match self.known_devices().await? {
            Some(devices) => Ok(devices.list()?),
            None => Ok(vec![]),
        }
    }

    pub async fn this_device(&self) -> Result<ThisDevice> {
        let settings = self.devices().await?.settings()?;
        let (can_host, administrator) = work::hosting_here();
        Ok(ThisDevice {
            name: settings.name,
            hosting: settings.hosting,
            can_host,
            can_paste: self.0.options.clipboard.is_some(),
            can_control: self.0.options.control.is_some(),
            television: self.0.options.television,
            basic: self.0.options.basic,
            administrator,
            idle_minutes: settings.idle_minutes,
            max_minutes: settings.max_minutes,
        })
    }

    pub async fn set_name(&self, name: &str) -> Result<()> {
        Ok(self.devices().await?.set_name(name).await?)
    }

    /// Call a paired device something else, only on this one.
    pub async fn rename_device(&self, device: &str, name: &str) -> Result<()> {
        let device = self.device(device).await?;
        let renamed = self.devices().await?.rename(&device.id, name).await?;
        // Also those that are over, which the person may look at just now.
        for entry in self.list().sessions.values_mut() {
            let peer = entry.session.peer.as_mut();
            if let Some(peer) = peer.filter(|peer| peer.id == renamed.id) {
                peer.name.clone_from(&renamed.name);
                let session = entry.session.clone();
                self.tell(Event::Session { session });
            }
        }
        Ok(())
    }

    /// Asks first if terminals can stay open longer than before. `false` if
    /// nothing was changed.
    pub async fn set_terminal_limits(&self, idle: u32, max: u32) -> Result<bool> {
        let devices = self.devices().await?;
        let now = devices.settings()?;
        if idle > now.idle_minutes || max > now.max_minutes {
            let ask = Ask::Limits {
                idle_minutes: idle,
                max_minutes: max,
            };
            if self.ask_here(None, ask).await?.is_none() {
                return Ok(false);
            }
        }
        let _one = self.0.changing.lock().await;
        let still = devices.settings()?;
        if (still.idle_minutes, still.max_minutes) != (now.idle_minutes, now.max_minutes) {
            return Err(changed_meanwhile());
        }
        devices.set_terminal_limits(idle, max).await?;
        Ok(true)
    }

    /// Taking something away needs no question, and works at once.
    pub async fn deny(&self, device: &str, permission: Permission) -> Result<()> {
        // It counts at once, also if it cannot be saved.
        let denied = self.devices().await?.deny(device, permission).await;
        if permission == Permission::Clipboard {
            self.stop_copied(device);
        }
        Ok(denied?)
    }

    /// Ask about every file of that device again.
    pub async fn deny_unasked_files(&self, device: &str) -> Result<()> {
        Ok(self.devices().await?.deny_unasked_files(device).await?)
    }

    pub async fn deny_unattended(&self, device: &str) -> Result<()> {
        Ok(self.devices().await?.deny_unattended(device).await?)
    }

    pub async fn stop_hosting(&self) -> Result<()> {
        Ok(self.devices().await?.set_hosting(false).await?)
    }

    /// Programs here whose port could be shared. Takes up to a second.
    pub async fn services(&self) -> Result<Vec<Service>> {
        let found = tokio::task::spawn_blocking(services::running).await;
        Ok(found.map_err(anyhow::Error::from)?)
    }

    // ─── Questions ──────────────────────────────────────────────────────────

    pub fn question(&self, id: &str) -> Result<Question> {
        let list = self.list();
        let open = list
            .questions
            .get(&number(id)?)
            .ok_or_else(Error::unknown)?;
        Ok(open.question.clone())
    }

    /// **Not for the main page.** Only a question window or a native dialog may
    /// answer. [`Question::answer`] makes the answer from what was ticked.
    pub fn answer(&self, id: &str, answer: Answer) -> Result<()> {
        let number = number(id)?;
        let mut list = self.list();
        let late = || Error::new(Code::TooLate, "this question is not open any more");
        let open = list.questions.get(&number).ok_or_else(late)?;
        if answer.yes && open.since.elapsed() < TOO_SOON {
            return Err(Error::new(Code::TooSoon, "please read the question first"));
        }
        let open = list.questions.remove(&number).ok_or_else(late)?;
        self.tell(Event::QuestionClosed { id: id.into() });
        open.answer.send(answer).map_err(|_| late())
    }

    /// Ask, and wait until there is an answer, `gone` resolves, or time is up.
    async fn ask(
        &self,
        session: Option<&str>,
        peer: Option<Peer>,
        ask: Ask,
        time: Duration,
        gone: impl Future<Output = ()>,
    ) -> Answered {
        let number = self.0.numbers.fetch_add(1, Ordering::Relaxed);
        let id = number.to_string();
        let now = chrono::Utc::now();
        let question = Question {
            id: id.clone(),
            session: session.map(str::to_string),
            peer,
            ask,
            asked: now,
            until: now + time,
        };
        let (answer, answered) = oneshot::channel();
        let closing = Closing(self, number);
        self.list().questions.insert(
            number,
            Open {
                question: question.clone(),
                since: Instant::now(),
                answer,
            },
        );
        self.tell(Event::Question { question });
        if let Some(session) = session {
            self.update(session, |it| it.state = State::Question { id });
        }
        let answer = tokio::select! {
            answer = answered => match answer {
                Ok(answer) if answer.yes => Answered::Yes(answer),
                _ => Answered::No,
            },
            () = gone => Answered::Gone,
            () = tokio::time::sleep(time) => Answered::No,
        };
        drop(closing);
        answer
    }

    // ─── Inside ─────────────────────────────────────────────────────────────

    async fn known_devices(&self) -> Result<Option<Devices>> {
        if let Some(devices) = self.0.devices.lock().await.as_ref() {
            return Ok(Some(devices.clone()));
        }
        let known = match &self.0.options.home {
            Some(home) => home.join("devices.json").exists(),
            None => Devices::exist()?,
        };
        match known {
            true => self.devices().await.map(Some),
            false => Ok(None),
        }
    }

    /// Makes the key of this device if there is none.
    pub(crate) async fn devices(&self) -> Result<Devices> {
        let mut opened = self.0.devices.lock().await;
        if let Some(devices) = opened.as_ref() {
            return Ok(devices.clone());
        }
        let devices = match (&self.0.options.home, &self.0.options.key_store) {
            (_, Some(store)) => Devices::open_with(Arc::clone(store)).await?,
            (Some(home), None) => Devices::open_in(home.clone()).await?,
            (None, None) => Devices::open().await?,
        };
        *opened = Some(devices.clone());
        let app = Arc::downgrade(&self.0);
        let watched = devices.clone();
        tokio::spawn(async move {
            loop {
                watched.changed().await;
                let Some(app) = app.upgrade() else { return };
                App(app).tell(Event::Devices);
            }
        });
        Ok(devices)
    }

    /// The device as it is now, for something that is about to start.
    async fn device(&self, id: &str) -> Result<DeviceInfo> {
        let all = self.list_devices().await?;
        let found = all.into_iter().find(|it| it.id == id);
        found.ok_or_else(|| Error::new(Code::Removed, "this device is not paired any more"))
    }

    fn context(&self) -> OperationContext {
        OperationContext::default().with_direct_only(self.settings().direct_only)
    }

    fn list(&self) -> MutexGuard<'_, List> {
        lock(&self.0.list)
    }

    fn reachable(&self) -> MutexGuard<'_, Option<Reachable>> {
        lock(&self.0.reachable)
    }

    fn tell(&self, event: Event) {
        let _ = self.0.events.send(event);
    }

    fn set_online(&self, online: bool) {
        let mut list = self.list();
        if std::mem::replace(&mut list.online, online) != online {
            self.tell(Event::Reachable { online });
        }
    }

    /// Nothing else gets the same one while this runs.
    fn new_number(&self) -> u64 {
        self.0.numbers.fetch_add(1, Ordering::Relaxed)
    }

    fn add(
        &self,
        kind: Kind,
        peer: Option<Peer>,
        context: OperationContext,
        again: Option<Again>,
    ) -> String {
        let number = self.new_number();
        let session = Session {
            id: number.to_string(),
            group: None,
            kind,
            peer,
            guest: None,
            words: vec![],
            state: State::Preparing,
            connection: None,
            files: vec![],
            progress: None,
            saved: vec![],
            port: None,
            streams: 0,
            traffic: 0,
            end: None,
            since: chrono::Utc::now(),
            ended: None,
            can_relay: false,
            unasked: false,
            paused: false,
            touches: false,
            types: false,
        };
        let entry = Entry {
            session: session.clone(),
            context,
            told: Instant::now(),
            messages: vec![],
            chat: None,
            terminal: None,
            hands: None,
            phone: None,
            join: None,
            room: Arc::new(Semaphore::new(TERMINAL_WINDOW)),
            stopped: false,
            met: false,
            code: None,
            uses: 1,
            again,
            relay_next: None,
            sources: Files::default(),
            arrived: vec![],
        };
        let mut list = self.list();
        let open = |group: &String| {
            let host = list.sessions.values().find(|it| it.session.id == *group);
            host.is_some_and(|it| !it.session.state.is_over())
        };
        let over = list.sessions.iter().filter_map(|(number, it)| {
            let group = it
                .session
                .group
                .as_ref()
                .filter(|_| it.session.peer.is_none());
            match (it.session.state.is_over(), group) {
                (false, _) => None,
                // Whoever was answered stays as long as the code of their group,
                (true, Some(group)) if it.met => (!open(group)).then_some((1, *number)),
                // and whoever only came and went is the first to go.
                (true, Some(_)) => Some((0, *number)),
                (true, None) => Some((1, *number)),
            }
        });
        let mut over: Vec<(u8, u64)> = over.collect();
        over.sort_unstable();
        for (_, old) in over.iter().take((over.len() + 1).saturating_sub(MAX_OVER)) {
            list.sessions.remove(old);
            self.tell(Event::SessionRemoved {
                id: old.to_string(),
            });
        }
        let id = session.id.clone();
        list.sessions.insert(number, entry);
        self.tell(Event::Session { session });
        id
    }

    /// Change a session and tell the pages. One that is over stays as it is.
    fn update(&self, id: &str, change: impl FnOnce(&mut Session)) {
        self.with_entry(id, |entry| {
            if entry.session.state.is_over() {
                return;
            }
            let before = entry.session.clone();
            change(&mut entry.session);
            if entry.session.state.is_over() {
                entry.session.ended = Some(chrono::Utc::now());
                entry.chat = None;
                entry.terminal = None;
                entry.room.close();
                entry.code = None;
            }
            if entry.session == before {
                return;
            }
            let mut same = entry.session.clone();
            same.progress = before.progress;
            let finished = entry.session.progress.is_some_and(|it| it.done >= it.total);
            let only_progress = same == before && !finished;
            if only_progress && entry.told.elapsed() < Duration::from_millis(100) {
                return;
            }
            entry.told = Instant::now();
            let session = entry.session.clone();
            self.tell(Event::Session { session });
        });
    }

    fn with_entry<T>(&self, id: &str, work: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        let mut list = self.list();
        list.sessions.get_mut(&id.parse().ok()?).map(work)
    }
}

/// Takes the question away, whichever way it ended.
struct Closing<'a>(&'a App, u64);

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        if self.0.list().questions.remove(&self.1).is_some() {
            let id = self.1.to_string();
            self.0.tell(Event::QuestionClosed { id });
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a person agreed to, or did not have to be asked, may not be true any more.
fn changed_meanwhile() -> Error {
    let message = "the settings changed in the meantime, so try again";
    Error::new(Code::Busy, message)
}
