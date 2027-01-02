//! What the pages get to see. Everything here can be sent to them as JSON, and
//! nothing here is a secret of this device.

use chrono::{DateTime, Utc};
use punch_core::devices::find::Battery;
use punch_core::devices::terminal::End;
use punch_core::devices::{DeviceInfo, Permission};
use punch_core::doctor::Diagnosis;
use punch_core::folder::Folder;
use punch_core::safety::{self, RiskLevel};
use punch_core::{ConnectionKind, ForwardProtocol, TransferMeta};
use serde::{Deserialize, Serialize};

use crate::Error;

/// Who is on the other side. `None` instead of this means "someone with your
/// code".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
}

impl From<&DeviceInfo> for Peer {
    fn from(device: &DeviceInfo) -> Self {
        Self {
            id: device.id.clone(),
            name: device.name.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    /// Never shown as it is: hidden characters have to become visible marks.
    pub name: String,
    pub size: u64,
    pub risk: Risk,
    /// Why, as a sentence.
    pub about: String,
    /// The name has characters that cannot be seen, or that change its order.
    pub disguised: bool,
    /// Empty until the file was checked.
    pub fingerprint: String,
    /// This is a whole folder. Then `risk` is that of its riskiest file, and
    /// `size` that of all of them.
    pub folder: Option<FolderInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderInfo {
    pub files: u32,
    /// Inside of it, on every level.
    pub folders: u32,
    /// Paths of the riskiest files in it, if any has a risk. Never shown as they
    /// are, like the name.
    pub risky: Vec<String>,
    /// Links and special files in a folder to send. They stay here.
    pub left_out: u32,
}

impl FileInfo {
    pub(crate) fn new(name: &str, size: u64, checksum: Option<&str>) -> Self {
        let risk = safety::classify(name);
        Self {
            name: name.to_string(),
            size,
            about: risk.description().to_string(),
            disguised: name.chars().any(safety::is_hidden),
            risk: match risk {
                RiskLevel::High => Risk::High,
                RiskLevel::Medium => Risk::Medium,
                RiskLevel::Low => Risk::Low,
            },
            fingerprint: checksum
                .map(safety::session_fingerprint)
                .unwrap_or_default(),
            folder: None,
        }
    }

    pub(crate) fn of_folder(folder: &Folder) -> Self {
        let mut info = Self::from(&folder.preview());
        info.fingerprint.clear();
        if let Some(about) = &mut info.folder {
            about.left_out = folder.left_out();
        }
        info
    }
}

impl From<&TransferMeta> for FileInfo {
    fn from(meta: &TransferMeta) -> Self {
        let mut info = Self::new(&meta.filename, meta.total_size, Some(&meta.file_checksum));
        let Some(folder) = &meta.folder else {
            return info;
        };
        let (risk, about) = match meta.risk() {
            RiskLevel::High => (
                Risk::High,
                "Has programs or scripts in it. They can run code on your system",
            ),
            RiskLevel::Medium => (Risk::Medium, "Could have programs or scripts in it"),
            RiskLevel::Low => (Risk::Low, "No known risk. Open it only if you expected it"),
        };
        let risky = folder.riskiest.iter();
        let risky = risky.filter(|it| safety::classify_path(it) != RiskLevel::Low);
        info.disguised |= folder
            .riskiest
            .iter()
            .any(|it| it.chars().any(safety::is_hidden));
        info.folder = Some(FolderInfo {
            files: folder.files,
            folders: folder.folders,
            risky: risky.cloned().collect(),
            left_out: 0,
        });
        Self {
            risk,
            about: about.into(),
            ..info
        }
    }
}

/// A file that a person chose. The pages only know its number, so that they
/// cannot ask for any other file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Picked {
    pub id: String,
    pub file: FileInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub port: u16,
    pub protocol: ForwardProtocol,
    /// What it is, if known. Written by the other side for a port of theirs.
    pub name: String,
    /// Where it can be used on this device, once it can.
    pub local_port: Option<u16>,
}

/// Who something is for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "with", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    /// Whoever gets the code that this makes.
    Code,
    Device {
        id: String,
    },
}

/// A port that another device shares with this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPort {
    pub port: u16,
    pub protocol: ForwardProtocol,
    /// Written by the person there.
    #[serde(default)]
    pub name: String,
}

/// What this device may do on another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub permissions: Vec<Permission>,
    pub ports: Vec<SharedPort>,
    /// Only phones tell it, and only to devices that may find them.
    pub battery: Option<Battery>,
}

/// What to expect of direct connections from this network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outlook {
    Good,
    /// Depends on the network of the other device.
    Mixed,
    Poor,
    Blocked,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkCheck {
    pub outlook: Outlook,
    /// Whole sentences, most useful first.
    pub advice: Vec<String>,
    pub found: Diagnosis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A code was entered, and it is not known yet what it is for.
    Open,
    Send,
    Receive,
    SharePort,
    UsePort,
    Chat,
    /// This device controls another one.
    Terminal,
    /// Another device controls this one.
    HostedTerminal,
    /// The keys for music and video of another computer. Nothing is listed there.
    Media,
    /// The pointer and the keyboard of another computer.
    Pointer,
    /// Another device has those of this one.
    HostedPointer,
    /// The screen of a phone, which can be used here.
    Phone,
    /// Another device sees this phone, and can use it.
    HostedPhone,
    /// A TV shows this phone. Its name is in [`Session::guest`].
    Tv,
    Pair,
    /// Text of this clipboard for that of a paired device.
    SendClipboard,
    ReceiveClipboard,
    /// A code with which several people send files to this device. Each of them
    /// has a session of their own in the same group.
    Collect,
    /// A code with which several people get the same files.
    HandOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum State {
    /// Opening it, or reading the files once before a code appears.
    Preparing,
    /// The code can be used now.
    Code {
        code: String,
    },
    /// Looking for the other device.
    Calling,
    /// With a code for a group: the person who entered it types a name, and
    /// chooses files for [`Kind::Send`]. See [`crate::App::join_group`].
    Joining,
    /// The other side has to say yes.
    Asking,
    /// A question for the person here is open. See [`Question`].
    Question {
        id: String,
    },
    /// Waiting a moment for a direct connection.
    Trying,
    Running,
    /// The connection was lost. The code still works.
    Lost {
        code: String,
    },
    /// Over, and everything went well.
    Done,
    /// This side stopped it.
    Stopped,
    /// Somebody said no, or did not answer.
    Declined,
    Failed {
        error: Error,
    },
}

impl State {
    pub fn is_over(&self) -> bool {
        matches!(
            self,
            Self::Done | Self::Stopped | Self::Declined | Self::Failed { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// One thing that runs, or ran. The pages replace what they have for this `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    /// What was started together with one tap has the same one: the same files
    /// for several devices, for example.
    pub group: Option<String>,
    pub kind: Kind,
    pub peer: Option<Peer>,
    /// Somebody who is not paired and came with a code for a group, or whoever
    /// made that code. They chose the name themselves, and it proves nothing.
    pub guest: Option<String>,
    /// The same ones are on the device of that person, unless somebody is in
    /// between.
    pub words: Vec<String>,
    pub state: State,
    pub connection: Option<ConnectionKind>,
    pub files: Vec<FileInfo>,
    pub progress: Option<Progress>,
    /// Names of the files as they were saved, in the download folder.
    pub saved: Vec<String>,
    pub port: Option<Port>,
    /// How many connections use the port.
    pub streams: u32,
    /// How many bytes went through the port, both ways.
    pub traffic: u64,
    /// Why a terminal or a pointer is over.
    pub end: Option<End>,
    /// The other computer ignores the pointer for now, because Punch asks the
    /// person there something.
    pub paused: bool,
    /// The phone can be used here, and not only seen.
    pub touches: bool,
    /// The phone can also be typed on.
    pub types: bool,
    pub since: DateTime<Utc>,
    pub ended: Option<DateTime<Utc>>,
    /// Files that were saved without anybody being asked.
    pub unasked: bool,
    /// It failed because only direct connections are allowed here, and can be
    /// tried once more over a relay. See [`crate::App::relay_once`].
    pub can_relay: bool,
}

/// Something that gives access or cannot be undone. Only a question window or a
/// native dialog may answer, never the main page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Question {
    pub id: String,
    /// What it belongs to, if anything.
    pub session: Option<String>,
    pub peer: Option<Peer>,
    pub ask: Ask,
    pub asked: DateTime<Utc>,
    /// No answer until then means no.
    pub until: DateTime<Utc>,
}

/// Somebody who is not paired.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stranger {
    /// They typed it themselves.
    pub name: String,
    /// To compare, if it matters who it is.
    pub words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Ask {
    /// Save these files?
    Files {
        files: Vec<FileInfo>,
        folder: String,
        /// Which of them have a name that exists there already. Both are kept.
        existing: Vec<usize>,
        /// Who sends them, if they came with a code for a group.
        guest: Option<Stranger>,
    },
    /// Give these files to somebody who came with a code for a group?
    LetIn {
        guest: Stranger,
        files: u32,
        bytes: u64,
    },
    /// Open this port of the other device here?
    Port {
        port: Port,
    },
    Chat,
    /// Replace what is on the clipboard with text of that device?
    Clipboard {
        bytes: u32,
        lines: u32,
        /// With characters that cannot be seen or that change the direction.
        hidden: bool,
        /// All of it, if it is the address of a web page.
        link: Option<String>,
        /// That page can be opened here.
        opens: bool,
    },
    /// Let a shortcut send the clipboard to that device, from any program?
    ClipboardKey,
    /// Give a terminal of this computer?
    Terminal {
        /// The person there proved with a finger, face or lock that they are
        /// there.
        unlocked: bool,
        /// This account can become Administrator without anybody noticing.
        administrator: bool,
        idle_minutes: u32,
        max_minutes: u32,
    },
    /// Give the pointer and the keyboard of this computer?
    Pointer {
        unlocked: bool,
        administrator: bool,
        idle_minutes: u32,
        max_minutes: u32,
    },
    /// Show the screen of this phone there, and let it be used there?
    Phone {
        /// The person allowed Punch in the settings to touch the screen.
        touches: bool,
        types: bool,
    },
    /// Show the screen of this phone on this TV? The person here chose it.
    Tv {
        /// **Anybody in that network can say that they are a TV, with any name.**
        name: String,
        /// The paired device near it, if it is in another network.
        through: Option<String>,
        /// Google vouches for it.
        is_real: bool,
    },
    /// Do both devices show these words?
    Pair {
        name: String,
        platform: String,
        words: Vec<String>,
        /// This key is known already, as a device of this name.
        replaces: Option<String>,
    },
    /// What may this device do here? `wanted` is what to preselect.
    Permissions {
        now: Vec<Permission>,
        /// It already sends pictures and the like without a question.
        unasked_files: bool,
        unasked_text: bool,
        wanted: Vec<Permission>,
        administrator: bool,
        /// Text from other devices can be put on the clipboard here.
        clipboard: bool,
        /// This device can ring.
        rings: bool,
        /// Other devices can control this one.
        controls: bool,
        /// This is a phone, whose screen can be seen and used elsewhere.
        shows: bool,
        /// Notifications of other devices can be shown here.
        notifies: bool,
        /// This is a TV, which only shows screens.
        television: bool,
    },
    /// Let paired devices ask for a terminal at all?
    Hosting {
        administrator: bool,
    },
    /// Let this device have terminals without anybody being asked?
    Unattended {
        hours: u32,
        administrator: bool,
    },
    /// Remove this device, with everything it may do? Undone only by pairing.
    Remove,
    /// Use another server or relay, or relays at all again?
    Settings {
        server: Option<String>,
        relay: Option<String>,
        allow_relay: bool,
    },
    /// Save pictures, sound, video and plain text of that device without asking?
    UnaskedFiles {
        bytes_a_day: u64,
    },
    /// Share everything that is copied with that device, both ways?
    SharedClipboard {
        /// Not on Linux, where nothing says what is a password.
        sends: bool,
        phone: bool,
    },
    /// Show the notifications of this phone on that computer?
    Notifications,
    /// Let one session use a relay, although only direct connections are allowed?
    RelayOnce,
    /// Let terminals of this computer stay open longer?
    Limits {
        idle_minutes: u32,
        max_minutes: u32,
    },
    /// Delete the history of the app and of the `punch` command?
    ClearHistory,
    /// Let paired devices reach this phone while the app is not open?
    StayReachable {
        television: bool,
    },
    /// Replace this app by a newer one? `busy` if that would stop something.
    Update {
        version: String,
        busy: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub yes: bool,
    /// For [`Ask::Files`]: which ones. Nothing means all.
    #[serde(default)]
    pub files: Option<Vec<usize>>,
    /// For [`Ask::Permissions`]: all that it may do from now on.
    #[serde(default)]
    pub permissions: Option<Vec<Permission>>,
    /// For [`Ask::Clipboard`] with a link: also open it.
    #[serde(default)]
    pub open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub mine: bool,
    /// Plain text. Never to be shown as markup.
    pub text: String,
    pub time: DateTime<Utc>,
}

/// Sent to the pages as it happens. Whoever missed some asks for everything
/// again with [`crate::App::overview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Session {
        session: Session,
    },
    /// It is gone from the list.
    SessionRemoved {
        id: String,
    },
    Question {
        question: Question,
    },
    QuestionClosed {
        id: String,
    },
    Message {
        session: String,
        message: Message,
    },
    /// What the controlled computer shows, for the person who sits there.
    Watched {
        text: String,
    },
    /// Files that were dropped onto the window, or shared from another app. They
    /// can be sent like files from the dialog.
    Picked {
        files: Vec<Picked>,
        /// Why some of them cannot be sent.
        problems: Vec<Error>,
    },
    /// Text that another app shared, or nothing if it was sent or forgotten.
    Offered {
        text: Option<crate::Offered>,
    },
    /// Somebody holds files over the window.
    Dragging {
        over: bool,
    },
    /// The list of devices or their permissions changed.
    Devices,
    Settings,
    Reachable {
        online: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Overview {
    pub sessions: Vec<Session>,
    pub questions: Vec<Question>,
    /// Files that were chosen or shared from another app, and not sent yet.
    pub picked: Vec<Picked>,
    /// The same for text.
    pub offered: Option<crate::Offered>,
    /// Paired devices can reach this one now.
    pub online: bool,
}

/// This device, as other devices see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThisDevice {
    pub name: String,
    pub hosting: bool,
    /// A terminal can be hosted at all: not on a phone, and not as root or
    /// Administrator.
    pub can_host: bool,
    /// Other devices can send text for the clipboard here, if they are allowed.
    pub can_paste: bool,
    /// Other devices can press keys and move the pointer here, if they are
    /// allowed.
    pub can_control: bool,
    /// It is a TV, which only shows the screens of others.
    pub television: bool,
    /// The version for phones that can neither touch the screen nor read
    /// notifications.
    pub basic: bool,
    pub administrator: bool,
    pub idle_minutes: u32,
    pub max_minutes: u32,
}

/// A program on this computer that waits for connections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Service {
    pub port: u16,
    pub protocol: ForwardProtocol,
    /// What usually runs on that port, if that is well known.
    pub name: String,
    pub program: String,
}
