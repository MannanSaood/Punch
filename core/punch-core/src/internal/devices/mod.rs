//! The devices this one is paired with, and what each of them may do.
//!
//! See `docs/apps/SECURITY_DESIGN.md`. The list is encrypted with a key derived
//! from the permanent key of this device. It is never replaced by an empty one
//! because it could not be read: then no paired device gets in.

#[cfg(test)]
mod attacks;
pub mod clipboard;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod controlled;
pub mod find;
pub mod keystore;
pub mod mirror;
pub mod pair;
pub mod phone;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod process;
pub mod reach;
pub mod remote;
pub mod screen;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod shell;
pub mod terminal;
pub mod tv;
pub mod unlock;
pub(crate) mod wire;

use super::private_fs;
use super::safety::is_hidden;
use anyhow::Context;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::XChaCha20Poly1305;
use chrono::{DateTime, Utc};
use iroh::{PublicKey, SecretKey};
pub use keystore::{KeyProtection, SecretStore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use zeroize::Zeroizing;

/// As many as the server lets one device listen for.
pub const MAX_DEVICES: usize = 64;
pub const MAX_NAME: usize = 40;
/// The longest a terminal may be left open to a device without asking.
pub const MAX_UNATTENDED: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The same for a device that cannot prove that a person is there.
pub const MAX_UNATTENDED_WITHOUT_UNLOCK: Duration = Duration::from_secs(24 * 60 * 60);
pub const MAX_TERMINAL_MINUTES: u32 = 8 * 60;

const ABOUT_FILE: &str = "devices.json";
const LIST_FILE: &str = "devices.punch";
const LOCK_FILE: &str = "devices.lock";
const MAX_LIST_BYTES: u64 = 1024 * 1024;
const NONCE_LENGTH: usize = 24;
/// How soon another program's changes are noticed.
const REFRESH: Duration = Duration::from_secs(1);
/// How long the list may be unreadable before nobody gets in any more.
const UNREADABLE: Duration = Duration::from_secs(3);

/// What a paired device may be allowed to do here. All of it is off at first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Offer files. This device is still asked about each of them.
    Files,
    /// Open the ports that this device is sharing with it.
    Ports,
    /// Ask for a chat.
    Chat,
    /// Ask for a terminal, which is full control of this account.
    Terminal,
    /// Offer text for the clipboard. This device is still asked each time.
    Clipboard,
    /// Make this device ring, and see how full its battery is. Nobody is asked.
    Find,
    /// Show its notifications here. Nobody is asked.
    Notifications,
    /// Show its screen on TVs near this device. Nobody is asked.
    Tv,
    /// Press the keys for music and video. Nobody is asked.
    Media,
    /// Ask to see and use the screen of this phone, which is full control of it.
    Phone,
    /// Ask for the pointer and the keyboard, which is full control of this
    /// account.
    Control,
}

impl Permission {
    /// In the order in which people see them.
    pub const ALL: [Self; 11] = [
        Self::Files,
        Self::Clipboard,
        Self::Ports,
        Self::Chat,
        Self::Find,
        Self::Notifications,
        Self::Tv,
        Self::Phone,
        Self::Media,
        Self::Control,
        Self::Terminal,
    ];
}

impl std::fmt::Display for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Files => "files",
            Self::Ports => "ports",
            Self::Chat => "chat",
            Self::Terminal => "terminal",
            Self::Clipboard => "clipboard",
            Self::Find => "find",
            Self::Notifications => "notifications",
            Self::Tv => "tv",
            Self::Phone => "phone",
            Self::Media => "media",
            Self::Control => "control",
        })
    }
}

/// A random number for one pairing, permission or switch. A session remembers
/// the ones it was let in with, so turning something off and on again still
/// ends it.
type Mark = String;

fn mark() -> Mark {
    data_encoding::HEXLOWER.encode(&rand::random::<[u8; 16]>())
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Grants {
    files: Option<Mark>,
    ports: Option<Mark>,
    chat: Option<Mark>,
    terminal: Option<Mark>,
    /// Missing in lists that an older version wrote.
    #[serde(default)]
    clipboard: Option<Mark>,
    #[serde(default)]
    find: Option<Mark>,
    #[serde(default)]
    notifications: Option<Mark>,
    #[serde(default)]
    tv: Option<Mark>,
    #[serde(default)]
    phone: Option<Mark>,
    #[serde(default)]
    media: Option<Mark>,
    #[serde(default)]
    control: Option<Mark>,
}

impl Grants {
    fn of(&self, permission: Permission) -> &Option<Mark> {
        match permission {
            Permission::Files => &self.files,
            Permission::Ports => &self.ports,
            Permission::Chat => &self.chat,
            Permission::Terminal => &self.terminal,
            Permission::Clipboard => &self.clipboard,
            Permission::Find => &self.find,
            Permission::Notifications => &self.notifications,
            Permission::Tv => &self.tv,
            Permission::Phone => &self.phone,
            Permission::Media => &self.media,
            Permission::Control => &self.control,
        }
    }

    fn of_mut(&mut self, permission: Permission) -> &mut Option<Mark> {
        match permission {
            Permission::Files => &mut self.files,
            Permission::Ports => &mut self.ports,
            Permission::Chat => &mut self.chat,
            Permission::Terminal => &mut self.terminal,
            Permission::Clipboard => &mut self.clipboard,
            Permission::Find => &mut self.find,
            Permission::Notifications => &mut self.notifications,
            Permission::Tv => &mut self.tv,
            Permission::Phone => &mut self.phone,
            Permission::Media => &mut self.media,
            Permission::Control => &mut self.control,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Unattended {
    mark: Mark,
    until: DateTime<Utc>,
}

/// A paired device. Contains a secret, so it has no `Debug`.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Device {
    id: Mark,
    pub name: String,
    pub platform: String,
    #[serde(with = "hex")]
    pub key: [u8; 32],
    #[serde(with = "hex")]
    link: [u8; 32],
    /// The public half of the key that needs a finger, a face or a PIN.
    #[serde(with = "hex_option")]
    pub unlock: Option<Vec<u8>>,
    paired_at: DateTime<Utc>,
    grants: Grants,
    unattended: Option<Unattended>,
    /// Pictures and the like are saved without asking. Missing in older lists.
    #[serde(default)]
    unasked: Option<Mark>,
    /// Text that was copied there goes onto the clipboard here without asking.
    #[serde(default)]
    unasked_text: Option<Mark>,
    /// Notifications of this device go there. Missing in older lists.
    #[serde(default)]
    notified: Option<Mark>,
    /// The name it gave itself when it was paired. The person here can give it
    /// another one. Missing in older lists.
    #[serde(default)]
    called_itself: Option<String>,
}

impl Device {
    pub fn link(&self) -> &[u8; 32] {
        &self.link
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    fn unattended(&self) -> Option<&Unattended> {
        self.unattended.as_ref().filter(|it| it.until > Utc::now())
    }
}

/// A device that both people have just approved.
pub(crate) struct NewDevice {
    pub name: String,
    pub platform: String,
    pub key: [u8; 32],
    pub link: Zeroizing<[u8; 32]>,
    pub unlock: Option<Vec<u8>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct List {
    version: u32,
    /// Goes up with every change.
    counter: u64,
    name: String,
    /// The switch "paired devices may ask for a terminal here".
    hosting: Option<Mark>,
    idle_minutes: u32,
    max_minutes: u32,
    /// Changed to end every terminal on this computer.
    terminals: Mark,
    devices: Vec<Device>,
}

impl List {
    const VERSION: u32 = 1;

    fn new() -> Self {
        Self {
            version: Self::VERSION,
            counter: 1,
            name: default_name(),
            hosting: None,
            idle_minutes: 10,
            max_minutes: 60,
            terminals: mark(),
            devices: Vec::new(),
        }
    }

    fn holds(&self, mark: &str) -> bool {
        self.terminals == mark
            || self.hosting.as_deref() == Some(mark)
            || self.devices.iter().any(|device| {
                device.id == mark
                    || device.unattended().is_some_and(|it| it.mark == mark)
                    || device.unasked.as_deref() == Some(mark)
                    || device.unasked_text.as_deref() == Some(mark)
                    || device.notified.as_deref() == Some(mark)
                    || Permission::ALL
                        .iter()
                        .any(|it| device.grants.of(*it).as_deref() == Some(mark))
            })
    }

    /// Leave out what was turned off, even if that could not be saved.
    fn without(mut self, refused: &HashSet<Mark>) -> Self {
        if refused.is_empty() {
            return self;
        }
        let refuse = |mark: &mut Option<Mark>| {
            if mark.as_ref().is_some_and(|mark| refused.contains(mark)) {
                *mark = None;
            }
        };
        refuse(&mut self.hosting);
        if refused.contains(&self.terminals) {
            self.terminals = mark();
        }
        self.devices.retain(|device| !refused.contains(&device.id));
        for device in &mut self.devices {
            refuse(&mut device.unasked);
            refuse(&mut device.unasked_text);
            refuse(&mut device.notified);
            for permission in Permission::ALL {
                refuse(device.grants.of_mut(permission));
            }
            if device
                .unattended
                .as_ref()
                .is_some_and(|it| refused.contains(&it.mark))
            {
                device.unattended = None;
            }
        }
        self
    }

    fn device(&mut self, id: &str) -> anyhow::Result<&mut Device> {
        self.devices
            .iter_mut()
            .find(|device| device.id == id)
            .context("that device is not paired with this one")
    }
}

/// What the rest of a program may know about a paired device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// Changes when the device is paired again.
    pub id: String,
    pub name: String,
    pub platform: String,
    pub paired_at: DateTime<Utc>,
    pub permissions: Vec<Permission>,
    /// Whether it can prove that a person is there before it gets a terminal.
    pub has_unlock: bool,
    /// Until when it may open a terminal here without anyone being asked.
    pub unattended_until: Option<DateTime<Utc>>,
    /// Whether it may send pictures, sound, video and plain text without anyone
    /// being asked.
    #[serde(default)]
    pub unasked_files: bool,
    /// Whether text that was copied there goes onto the clipboard here without
    /// anyone being asked.
    #[serde(default)]
    pub unasked_text: bool,
    /// Whether it gets the notifications of this device.
    #[serde(default)]
    pub notified: bool,
    /// The name it gave itself when it was paired, if it has another one here.
    #[serde(default)]
    pub called_itself: Option<String>,
}

impl From<&Device> for DeviceInfo {
    fn from(device: &Device) -> Self {
        Self {
            id: device.id.clone(),
            name: device.name.clone(),
            platform: device.platform.clone(),
            paired_at: device.paired_at,
            permissions: Permission::ALL
                .into_iter()
                .filter(|it| device.grants.of(*it).is_some())
                .collect(),
            has_unlock: device.unlock.is_some(),
            unattended_until: device.unattended().map(|it| it.until),
            unasked_files: device.unasked.is_some(),
            unasked_text: device.unasked_text.is_some(),
            notified: device.notified.is_some(),
            called_itself: device.called_itself.clone().filter(|it| *it != device.name),
        }
    }
}

/// What applies to this device itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The name that other devices see when pairing.
    pub name: String,
    /// Whether paired devices with the permission may ask for a terminal.
    pub hosting: bool,
    pub idle_minutes: u32,
    pub max_minutes: u32,
}

#[derive(Serialize, Deserialize)]
struct About {
    store: KeyProtection,
    entry: String,
}

struct Snapshot {
    list: List,
    /// Nobody gets in while the list cannot be read.
    readable: bool,
}

/// What was last seen on the disk.
struct Disk {
    raw: Vec<u8>,
    /// Without what was refused only in memory.
    list: List,
    counter: u64,
    failing_since: Option<Instant>,
}

/// The paired devices. Clones share their state, and other Punch programs of
/// this user are noticed within about a second.
#[derive(Clone)]
pub struct Devices(Arc<Inner>);

struct Inner {
    folder: PathBuf,
    identity: SecretKey,
    protection: KeyProtection,
    store: Arc<dyn SecretStore>,
    current: watch::Sender<Snapshot>,
    refused: Mutex<HashSet<Mark>>,
    disk: tokio::sync::Mutex<Disk>,
}

impl std::fmt::Debug for Devices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Devices")
    }
}

impl Devices {
    /// Whether this device was ever set up for pairing.
    pub fn exist() -> anyhow::Result<bool> {
        let folder = private_fs::state_directory(false)?;
        Ok([ABOUT_FILE, LIST_FILE]
            .iter()
            .any(|file| folder.join(file).exists()))
    }

    /// Open the list, or make a new permanent key the first time.
    pub async fn open() -> anyhow::Result<Self> {
        Self::load(private_fs::state_directory(false)?, None).await
    }

    /// The same, with a key that the app keeps itself.
    pub async fn open_with(store: Arc<dyn SecretStore>) -> anyhow::Result<Self> {
        Self::load(private_fs::state_directory(false)?, Some(store)).await
    }

    /// The same, in another folder than the usual one. For programs that are
    /// several devices at once, such as tests.
    pub async fn open_in(folder: PathBuf) -> anyhow::Result<Self> {
        private_fs::ensure_directory(&folder)?;
        Self::load(folder, None).await
    }

    async fn load(folder: PathBuf, own: Option<Arc<dyn SecretStore>>) -> anyhow::Result<Self> {
        let _lock = private_fs::lock(&folder.join(LOCK_FILE)).await?;
        let about = match private_fs::read(&folder.join(ABOUT_FILE), 4096).await {
            Ok(about) => serde_json::from_slice(&about).context(DAMAGED)?,
            // A list without it is damage, not a device that is new.
            Err(_) if !folder.join(ABOUT_FILE).exists() && !folder.join(LIST_FILE).exists() => {
                create(&folder, own.clone()).await?
            }
            Err(error) => return Err(error).context(DAMAGED),
        };
        let (protection, store) = match (own, about.store) {
            (Some(store), KeyProtection::App) => (KeyProtection::App, store),
            (Some(_), _) => anyhow::bail!("the key of this device is not kept by the app"),
            (None, protection) => {
                let folder = folder.clone();
                blocking(move || keystore::open(protection, &folder, &about.entry)).await?
            }
        };
        let kept = {
            let store = Arc::clone(&store);
            blocking(move || store.load()).await?.context(DAMAGED)?
        };
        let (identity, counter) = unpack(&kept)?;
        let (raw, list) = read_list(&folder, &identity, counter).await?;
        let devices = Self(Arc::new(Inner {
            folder,
            protection,
            current: watch::Sender::new(Snapshot {
                list: list.clone(),
                readable: true,
            }),
            refused: Mutex::default(),
            disk: tokio::sync::Mutex::new(Disk {
                raw,
                counter: list.counter,
                list,
                failing_since: None,
            }),
            identity,
            store,
        }));
        if devices.0.disk.lock().await.counter > counter {
            // Somebody was interrupted between the list and the counter.
            devices.keep_counter().await?;
        }
        devices.follow();
        Ok(devices)
    }

    /// Forget every device and this device's own key.
    pub async fn reset() -> anyhow::Result<()> {
        Self::forget(None).await
    }

    pub async fn reset_with(store: Arc<dyn SecretStore>) -> anyhow::Result<()> {
        Self::forget(Some(store)).await
    }

    async fn forget(own: Option<Arc<dyn SecretStore>>) -> anyhow::Result<()> {
        let folder = private_fs::state_directory(false)?;
        let _lock = private_fs::lock(&folder.join(LOCK_FILE)).await?;
        let about = private_fs::read(&folder.join(ABOUT_FILE), 4096).await;
        // First what makes it readable, so that nothing is left half usable.
        for file in [LIST_FILE, ABOUT_FILE] {
            match std::fs::remove_file(folder.join(file)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into())
                }
                _ => {}
            }
        }
        let about = about
            .ok()
            .and_then(|it| serde_json::from_slice::<About>(&it).ok());
        blocking(move || match (own, about) {
            (Some(store), _) => store.delete(),
            (None, Some(about)) => keystore::open(about.store, &folder, &about.entry)?
                .1
                .delete(),
            (None, None) => Ok(()),
        })
        .await
    }

    /// Notice what other programs change, as long as anyone uses this list.
    fn follow(&self) {
        let inner = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(REFRESH).await;
                let Some(inner) = inner.upgrade() else { return };
                Self(inner).refresh().await;
            }
        });
    }

    /// Read the list again. Done before anything is allowed, so that what another
    /// program took away a moment ago does not count any more.
    pub(crate) async fn refresh(&self) {
        let mut disk = self.0.disk.lock().await;
        let path = self.0.folder.join(LIST_FILE);
        let read = match private_fs::read(&path, MAX_LIST_BYTES).await {
            Ok(raw) if raw == disk.raw => Ok(None),
            Ok(raw) => decode(&raw, &self.0.identity, disk.counter).map(|list| Some((raw, list))),
            Err(error) => Err(error),
        };
        match read {
            Ok(None) if disk.failing_since.is_none() => {}
            Ok(news) => {
                if let Some((raw, list)) = news {
                    (disk.raw, disk.counter, disk.list) = (raw, list.counter, list);
                }
                disk.failing_since = None;
                self.publish(&disk);
            }
            Err(error) => {
                let since = *disk.failing_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= UNREADABLE && self.0.current.borrow().readable {
                    tracing::error!("paired devices are locked out: {error:#}");
                    self.0.current.send_modify(|now| now.readable = false);
                }
            }
        }
    }

    fn refused(&self) -> std::sync::MutexGuard<'_, HashSet<Mark>> {
        self.0
            .refused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn publish(&self, disk: &Disk) {
        let list = disk.list.clone().without(&self.refused());
        self.0.current.send_replace(Snapshot {
            list,
            readable: true,
        });
    }

    /// Stop honouring these marks at once, before anything is written.
    fn refuse(&self, marks: impl IntoIterator<Item = Mark>) {
        let mut refused = self.refused();
        refused.extend(marks);
        self.0
            .current
            .send_modify(|now| now.list = now.list.clone().without(&refused));
    }

    async fn change<R>(
        &self,
        edit: impl FnOnce(&mut List) -> anyhow::Result<R>,
    ) -> anyhow::Result<R> {
        let mut disk = self.0.disk.lock().await;
        let _lock = private_fs::lock(&self.0.folder.join(LOCK_FILE)).await?;
        let (_, mut list) = read_list(&self.0.folder, &self.0.identity, disk.counter).await?;
        let result = edit(&mut list)?;
        list.counter += 1;
        let raw = encode(&list, &self.0.identity)?;
        private_fs::replace(&self.0.folder.join(LIST_FILE), &raw).await?;
        *disk = Disk {
            raw,
            counter: list.counter,
            list,
            failing_since: None,
        };
        self.publish(&disk);
        self.save_counter(disk.counter).await?;
        Ok(result)
    }

    async fn keep_counter(&self) -> anyhow::Result<()> {
        let counter = self.0.disk.lock().await.counter;
        self.save_counter(counter).await
    }

    async fn save_counter(&self, counter: u64) -> anyhow::Result<()> {
        let kept = pack(&self.0.identity, counter);
        let store = Arc::clone(&self.0.store);
        blocking(move || store.save(&kept))
            .await
            .context("the change was saved, but an old copy of the list could undo it")
    }

    fn read<R>(&self, look: impl FnOnce(&List) -> R) -> anyhow::Result<R> {
        let now = self.0.current.borrow();
        anyhow::ensure!(now.readable, UNREADABLE_LIST);
        Ok(look(&now.list))
    }

    /// Where the permanent key of this device is kept.
    pub fn protection(&self) -> KeyProtection {
        self.0.protection
    }

    pub fn list(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        self.read(|list| list.devices.iter().map(DeviceInfo::from).collect())
    }

    /// Look a device up by its name or id. Upper and lower case do not matter.
    pub fn find(&self, name: &str) -> anyhow::Result<DeviceInfo> {
        self.device(name).map(|device| DeviceInfo::from(&device))
    }

    pub(crate) fn device(&self, name: &str) -> anyhow::Result<Device> {
        self.read(|list| {
            list.devices
                .iter()
                .find(|device| device.id == name || same_name(&device.name, name))
                .cloned()
        })?
        .with_context(|| format!("no paired device is called {name:?}"))
    }

    pub(crate) fn all(&self) -> anyhow::Result<Vec<Device>> {
        self.read(|list| list.devices.clone())
    }

    /// Resolves whenever something in the list changes.
    pub async fn changed(&self) {
        let mut current = self.0.current.subscribe();
        // The sender lives as long as this does.
        let _ = current.changed().await;
    }

    pub(crate) fn watch(&self) -> Changes {
        Changes(self.0.current.subscribe())
    }

    pub fn settings(&self) -> anyhow::Result<Settings> {
        self.read(|list| Settings {
            name: list.name.clone(),
            hosting: list.hosting.is_some(),
            idle_minutes: list.idle_minutes,
            max_minutes: list.max_minutes,
        })
    }

    pub async fn set_name(&self, name: &str) -> anyhow::Result<()> {
        let name = checked_name(name)?;
        self.change(|list| {
            list.name = name;
            Ok(())
        })
        .await
    }

    /// Call a paired device something else, only here. It does not learn that.
    /// Whatever runs with it goes on.
    pub async fn rename(&self, id: &str, name: &str) -> anyhow::Result<DeviceInfo> {
        let name = checked_name(name)?;
        self.change(|list| {
            let others = list.devices.iter().filter(|it| it.id != id);
            anyhow::ensure!(
                !others.into_iter().any(|it| same_name(&it.name, &name)),
                "another device already has this name"
            );
            let device = list.device(id)?;
            let before = std::mem::replace(&mut device.name, name);
            device.called_itself.get_or_insert(before);
            Ok(DeviceInfo::from(&*device))
        })
        .await
    }

    /// Turn the switch "paired devices may ask for a terminal here" on or off.
    pub async fn set_hosting(&self, on: bool) -> anyhow::Result<()> {
        if !on {
            let marks = self.0.current.borrow().list.hosting.clone();
            self.refuse(marks);
        }
        self.change(|list| {
            if on != list.hosting.is_some() {
                list.hosting = on.then(mark);
            }
            Ok(())
        })
        .await
    }

    pub async fn set_terminal_limits(&self, idle: u32, max: u32) -> anyhow::Result<()> {
        anyhow::ensure!(
            (1..=MAX_TERMINAL_MINUTES).contains(&max) && (1..=max).contains(&idle),
            "a terminal can stay open for 1 to {MAX_TERMINAL_MINUTES} minutes"
        );
        self.change(|list| {
            (list.idle_minutes, list.max_minutes) = (idle, max);
            Ok(())
        })
        .await
    }

    pub async fn allow(&self, id: &str, permission: Permission) -> anyhow::Result<()> {
        self.change(|list| {
            let grant = list.device(id)?.grants.of_mut(permission);
            grant.get_or_insert_with(mark);
            Ok(())
        })
        .await
    }

    /// Take a permission away and end what runs because of it.
    pub async fn deny(&self, id: &str, permission: Permission) -> anyhow::Result<()> {
        let marks: Vec<_> = match self.device(id) {
            Ok(device) => {
                let unasked = match permission {
                    Permission::Files => device.unasked.clone(),
                    Permission::Clipboard => device.unasked_text.clone(),
                    _ => None,
                };
                let grant = device.grants.of(permission).clone();
                grant.into_iter().chain(unasked).collect()
            }
            Err(_) => vec![],
        };
        self.refuse(marks);
        self.change(|list| {
            let device = list.device(id)?;
            *device.grants.of_mut(permission) = None;
            if permission == Permission::Terminal {
                device.unattended = None;
            }
            if permission == Permission::Files {
                device.unasked = None;
            }
            if permission == Permission::Clipboard {
                device.unasked_text = None;
            }
            Ok(())
        })
        .await
    }

    /// Let a device send pictures, sound, video and plain text without anyone
    /// here being asked. How much is up to the program that receives them.
    pub async fn allow_unasked_files(&self, id: &str) -> anyhow::Result<()> {
        self.change(|list| {
            let device = list.device(id)?;
            anyhow::ensure!(
                device.grants.files.is_some(),
                "allow {} to send files first",
                device.name
            );
            device.unasked.get_or_insert_with(mark);
            Ok(())
        })
        .await
    }

    /// Ask again. Ends what arrives because of it.
    pub async fn deny_unasked_files(&self, id: &str) -> anyhow::Result<()> {
        let marks = self.device(id).ok().and_then(|device| device.unasked);
        self.refuse(marks);
        self.change(|list| {
            list.device(id)?.unasked = None;
            Ok(())
        })
        .await
    }

    /// Let a device put what is copied there onto the clipboard here, without
    /// anyone here being asked.
    pub async fn allow_unasked_text(&self, id: &str) -> anyhow::Result<()> {
        self.change(|list| {
            let device = list.device(id)?;
            anyhow::ensure!(
                device.grants.clipboard.is_some(),
                "allow {} to send text first",
                device.name
            );
            device.unasked_text.get_or_insert_with(mark);
            Ok(())
        })
        .await
    }

    /// Ask again. Ends what arrives because of it.
    pub async fn deny_unasked_text(&self, id: &str) -> anyhow::Result<()> {
        let marks = self.device(id).ok().and_then(|device| device.unasked_text);
        self.refuse(marks);
        self.change(|list| {
            list.device(id)?.unasked_text = None;
            Ok(())
        })
        .await
    }

    /// Send the notifications of this device to another one.
    pub async fn send_notifications(&self, id: &str) -> anyhow::Result<()> {
        self.change(|list| {
            list.device(id)?.notified.get_or_insert_with(mark);
            Ok(())
        })
        .await
    }

    /// No more of them. Ends what is on its way.
    pub async fn stop_notifications(&self, id: &str) -> anyhow::Result<()> {
        let marks = self.device(id).ok().and_then(|device| device.notified);
        self.refuse(marks);
        self.change(|list| {
            list.device(id)?.notified = None;
            Ok(())
        })
        .await
    }

    /// Let a device open terminals for a while without asking anyone here.
    pub async fn allow_unattended(&self, id: &str, time: Duration) -> anyhow::Result<()> {
        self.change(|list| {
            let device = list.device(id)?;
            anyhow::ensure!(
                device.grants.terminal.is_some(),
                "allow {} to ask for a terminal first",
                device.name
            );
            let (longest, hint) = match device.unlock {
                Some(_) => (MAX_UNATTENDED, ""),
                None => (
                    MAX_UNATTENDED_WITHOUT_UNLOCK,
                    ", because this device cannot prove that a person is there",
                ),
            };
            anyhow::ensure!(
                !time.is_zero() && time <= longest,
                "at most {} hours are possible{hint}",
                longest.as_secs() / 3600
            );
            device.unattended = Some(Unattended {
                mark: mark(),
                until: Utc::now() + time,
            });
            Ok(())
        })
        .await
    }

    pub async fn deny_unattended(&self, id: &str) -> anyhow::Result<()> {
        let marks = self.device(id).ok().and_then(|device| device.unattended);
        self.refuse(marks.map(|it| it.mark));
        self.change(|list| {
            list.device(id)?.unattended = None;
            Ok(())
        })
        .await
    }

    /// Remove a device and end its sessions. Needs nobody's help, and works in
    /// this program even if the change cannot be saved.
    pub async fn remove(&self, id: &str) -> anyhow::Result<()> {
        self.refuse([id.to_string()]);
        self.change(|list| {
            list.devices.retain(|device| device.id != id);
            Ok(())
        })
        .await
        .context(
            "the device is locked out as long as this program runs, but that could not be saved",
        )
    }

    /// End every terminal on this computer, whichever program hosts it, and take
    /// the pointer back.
    pub async fn stop_terminals(&self) -> anyhow::Result<()> {
        let marks = self.0.current.borrow().list.terminals.clone();
        self.refuse([marks]);
        self.change(|list| {
            list.terminals = mark();
            Ok(())
        })
        .await
    }

    /// Keep a device that both people approved. Pairing again replaces the old
    /// entry and turns everything off. Only a name that a person here gave it stays.
    pub(crate) async fn add(&self, new: NewDevice) -> anyhow::Result<DeviceInfo> {
        let old = self.all()?;
        let old = old.iter().find(|device| device.key == new.key);
        self.refuse(old.map(|device| device.id.clone()));
        let given = old.map(DeviceInfo::from);
        let given = given.and_then(|it| it.called_itself.and(Some(it.name)));
        self.change(|list| {
            list.devices.retain(|device| device.key != new.key);
            anyhow::ensure!(
                list.devices.len() < MAX_DEVICES,
                "this device is paired with {MAX_DEVICES} others already; remove one first"
            );
            let device = Device {
                id: mark(),
                name: free_name(given.as_ref().unwrap_or(&new.name), &list.devices),
                platform: new.platform,
                key: new.key,
                link: *new.link,
                unlock: new.unlock,
                paired_at: Utc::now(),
                grants: Grants::default(),
                unattended: None,
                unasked: None,
                unasked_text: None,
                notified: None,
                called_itself: Some(new.name),
            };
            let info = DeviceInfo::from(&device);
            list.devices.push(device);
            Ok(info)
        })
        .await
    }

    pub(crate) fn identity(&self) -> &SecretKey {
        &self.0.identity
    }

    pub(crate) fn public_key(&self) -> PublicKey {
        self.0.identity.public()
    }

    /// Let a device in, for as long as nothing it depends on is turned off.
    pub(crate) fn admit(&self, id: &str, needs: &[Need]) -> Option<Pass> {
        let marks = self.read(|list| {
            let device = list.devices.iter().find(|device| device.id == id)?;
            let mut marks = vec![device.id.clone()];
            for need in needs {
                match need {
                    Need::Permission(it) => marks.push(device.grants.of(*it).clone()?),
                    Need::Hosting => {
                        marks.push(list.hosting.clone()?);
                        marks.push(list.terminals.clone());
                    }
                    Need::Control => marks.push(list.terminals.clone()),
                    Need::UnaskedFiles => marks.push(device.unasked.clone()?),
                    Need::UnaskedText => marks.push(device.unasked_text.clone()?),
                    Need::Notified => marks.push(device.notified.clone()?),
                    Need::Unattended => marks.push(device.unattended()?.mark.clone()),
                }
            }
            Some(marks)
        });
        Some(Pass {
            devices: self.clone(),
            marks: marks.ok()??,
        })
    }
}

/// What a session depends on, besides the pairing itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    Permission(Permission),
    Hosting,
    /// Ends together with the terminals.
    Control,
    Unattended,
    UnaskedFiles,
    UnaskedText,
    /// It was chosen here to get the notifications of this device.
    Notified,
}

pub(crate) struct Changes(watch::Receiver<Snapshot>);

impl Changes {
    pub async fn next(&mut self) {
        let _ = self.0.changed().await;
    }
}

/// Permission for one session. It never becomes valid again once it is not.
#[derive(Clone)]
pub(crate) struct Pass {
    devices: Devices,
    marks: Vec<Mark>,
}

impl Pass {
    pub fn holds(&self) -> bool {
        self.devices
            .read(|list| self.marks.iter().all(|mark| list.holds(mark)))
            .unwrap_or(false)
    }

    /// Resolves once the session has to end.
    pub async fn ended(&self) {
        let mut changes = self.devices.watch();
        while self.holds() {
            tokio::select! {
                () = changes.next() => {}
                // Time alone can end it too.
                () = tokio::time::sleep(REFRESH) => {}
            }
        }
    }
}

const DAMAGED: &str = "the list of paired devices is damaged, so no paired device can connect; \
                       `punch devices reset` starts again without any";
const UNREADABLE_LIST: &str =
    "the list of paired devices cannot be read, so no paired device can connect";

async fn blocking<R: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<R> + Send + 'static,
) -> anyhow::Result<R> {
    // A locked key store may wait for a person, who may not be there.
    tokio::time::timeout(Duration::from_secs(60), tokio::task::spawn_blocking(work))
        .await
        .context("the key store did not answer")??
}

/// Everything for a device that was never paired. What makes it count, the
/// `About` file, comes last.
async fn create(
    folder: &std::path::Path,
    own: Option<Arc<dyn SecretStore>>,
) -> anyhow::Result<About> {
    let entry = uuid::Uuid::new_v4().to_string();
    let (protection, store) = match own {
        Some(store) => (KeyProtection::App, store),
        None => {
            let (folder, entry) = (folder.to_path_buf(), entry.clone());
            blocking(move || keystore::choose(&folder, &entry)).await?
        }
    };
    let identity = SecretKey::generate();
    let list = List::new();
    let kept = pack(&identity, list.counter);
    let checked = blocking(move || {
        store.save(&kept)?;
        anyhow::ensure!(
            store
                .load()?
                .is_some_and(|it| it.as_slice() == kept.as_slice()),
            "the key store did not keep the key"
        );
        Ok(protection)
    });
    let about = match checked.await {
        Ok(store) => About { store, entry },
        // Only seen to fail when used: a server with half a desktop, say.
        Err(error)
            if cfg!(target_os = "linux")
                && protection == KeyProtection::System
                && std::env::var_os(keystore::KEY_STORE_VARIABLE).is_none() =>
        {
            tracing::debug!("the key store does not work: {error:#}");
            let (_, store) = keystore::open(KeyProtection::File, folder, &entry)?;
            let kept = pack(&identity, list.counter);
            blocking(move || store.save(&kept)).await?;
            About {
                store: KeyProtection::File,
                entry,
            }
        }
        Err(error) => return Err(error),
    };
    private_fs::replace(&folder.join(LIST_FILE), &encode(&list, &identity)?).await?;
    private_fs::replace(&folder.join(ABOUT_FILE), &serde_json::to_vec(&about)?).await?;
    Ok(about)
}

fn pack(identity: &SecretKey, counter: u64) -> Zeroizing<Vec<u8>> {
    let mut kept = Zeroizing::new(identity.to_bytes().to_vec());
    kept.extend_from_slice(&counter.to_be_bytes());
    kept
}

fn unpack(kept: &[u8]) -> anyhow::Result<(SecretKey, u64)> {
    let (key, counter) = kept.split_first_chunk::<32>().context(DAMAGED)?;
    let counter = u64::from_be_bytes(counter.try_into().context(DAMAGED)?);
    Ok((SecretKey::from_bytes(key), counter))
}

fn cipher(identity: &SecretKey) -> XChaCha20Poly1305 {
    let secret = Zeroizing::new(identity.to_bytes());
    let mut key = Zeroizing::new([0; 32]);
    hkdf::Hkdf::<Sha256>::new(None, &*secret)
        .expand(b"punch device list 1", &mut *key)
        .expect("32 bytes is a valid HKDF length");
    XChaCha20Poly1305::new((&*key).into())
}

fn encode(list: &List, identity: &SecretKey) -> anyhow::Result<Vec<u8>> {
    let nonce: [u8; NONCE_LENGTH] = rand::random();
    let plain = Zeroizing::new(serde_json::to_vec(list)?);
    let sealed = cipher(identity)
        .encrypt((&nonce).into(), plain.as_slice())
        .map_err(|_| anyhow::anyhow!("could not encrypt the list of devices"))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

fn decode(raw: &[u8], identity: &SecretKey, at_least: u64) -> anyhow::Result<List> {
    let (nonce, sealed) = raw.split_first_chunk::<NONCE_LENGTH>().context(DAMAGED)?;
    let plain = cipher(identity)
        .decrypt(nonce.into(), sealed)
        .map(Zeroizing::new)
        .map_err(|_| anyhow::anyhow!(DAMAGED))?;
    let list: List = serde_json::from_slice(&plain).context(DAMAGED)?;
    anyhow::ensure!(
        list.version == List::VERSION,
        "the list of paired devices was made by another version of Punch"
    );
    anyhow::ensure!(
        list.counter >= at_least,
        "the list of paired devices is an old copy, which could bring back removed devices; \
         `punch devices reset` starts again without any"
    );
    Ok(list)
}

async fn read_list(
    folder: &std::path::Path,
    identity: &SecretKey,
    at_least: u64,
) -> anyhow::Result<(Vec<u8>, List)> {
    let raw = private_fs::read(&folder.join(LIST_FILE), MAX_LIST_BYTES)
        .await
        .context(DAMAGED)?;
    let list = decode(&raw, identity, at_least)?;
    Ok((raw, list))
}

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// Two devices with the same name could be mistaken for each other.
fn free_name(wanted: &str, devices: &[Device]) -> String {
    let taken = |name: &str| devices.iter().any(|device| same_name(&device.name, name));
    if !taken(wanted) {
        return wanted.to_string();
    }
    let short: String = wanted.chars().take(MAX_NAME - 3).collect();
    (2..)
        .map(|number| format!("{} {number}", short.trim_end()))
        .find(|name| !taken(name))
        .expect("there are fewer devices than numbers")
}

/// A name that looks like what it is, on every screen.
pub fn checked_name(name: &str) -> anyhow::Result<String> {
    // Two names must not differ only in things that nobody can see: the kind of
    // a space, or how an emoji is drawn.
    let drawn = |it: &char| !matches!(it, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}');
    let name: String = name.chars().filter(drawn).collect();
    let name = name.split(char::is_whitespace);
    let name = name.filter(|it| !it.is_empty()).collect::<Vec<_>>();
    let name = name.join(" ");
    anyhow::ensure!(
        !name.is_empty() && name.chars().count() <= MAX_NAME,
        "a device name has 1 to {MAX_NAME} characters"
    );
    anyhow::ensure!(
        !name.chars().any(is_hidden),
        "a device name cannot contain invisible characters"
    );
    Ok(name)
}

fn default_name() -> String {
    let named = std::env::var(if cfg!(windows) {
        "COMPUTERNAME"
    } else {
        "HOSTNAME"
    })
    .ok()
    .or_else(|| std::fs::read_to_string("/etc/hostname").ok());
    let short: String = named.unwrap_or_default().chars().take(MAX_NAME).collect();
    checked_name(&short).unwrap_or_else(|_| "My device".into())
}

pub(crate) fn platform() -> &'static str {
    std::env::consts::OS
}

/// SHA-256 over several parts, each with its length in front, so that nothing
/// can move from one part to the next.
pub(crate) fn digest(label: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in std::iter::once(label.as_bytes()).chain(parts.iter().copied()) {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    hash.finalize().into()
}

mod hex {
    use data_encoding::HEXLOWER;
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &[u8; 32], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&HEXLOWER.encode(value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<[u8; 32], D::Error> {
        let text = String::deserialize(from)?;
        let bytes = HEXLOWER.decode(text.as_bytes()).map_err(Error::custom)?;
        bytes
            .try_into()
            .map_err(|_| Error::custom("expected 32 bytes"))
    }
}

mod hex_option {
    use data_encoding::HEXLOWER;
    use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<Vec<u8>>, to: S) -> Result<S::Ok, S::Error> {
        value.as_ref().map(|it| HEXLOWER.encode(it)).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<u8>>, D::Error> {
        Option::<String>::deserialize(from)?
            .map(|text| HEXLOWER.decode(text.as_bytes()).map_err(Error::custom))
            .transpose()
    }
}
