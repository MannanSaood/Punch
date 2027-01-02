//! The words of every question, so that the question window of the desktop and
//! the native dialogs of Android say the same. The warning comes right after the
//! title, so that a long list of files cannot push it off the screen.

use crate::model::*;
use crate::{Answer, Error, Result};
use punch_core::devices::clipboard::server_of;
use punch_core::devices::Permission;
use punch_core::safety::{visible, visible_line};
use punch_core::ForwardProtocol;
use serde::{Deserialize, Serialize};

/// Everything is plain text. Hidden characters are already replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sheet {
    /// The number of the question.
    pub id: String,
    pub title: String,
    /// Paragraphs, in this order.
    pub lines: Vec<String>,
    /// Shown one below the other and large: verification words.
    pub words: Vec<String>,
    pub choices: Vec<Choice>,
    /// Paragraphs that are only shown after a tap on "Details". Nothing that
    /// somebody needs to know before saying yes may be only here.
    pub details: Vec<String>,
    /// Shown directly below the title, in the warning colour. Starts with a word
    /// that says what it is.
    pub warning: Option<String>,
    pub yes: String,
    pub no: String,
    /// "No" is the button that stands out. "Yes" never has the focus, not even
    /// when this is `false`: whoever is typing must not accept anything.
    pub careful: bool,
}

/// Something to tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub text: String,
    pub detail: String,
    pub chosen: bool,
    pub careful: bool,
}

/// What a person answered to a [`Sheet`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub yes: bool,
    /// Which of [`Sheet::choices`] were ticked.
    #[serde(default)]
    pub chosen: Vec<usize>,
}

const ADMINISTRATOR: &str =
    "This account can become Administrator, so the device could control everything on this computer.";
const WHOLE_ACCOUNT: &str = "It can then do everything that you can do here: read, change and \
                             delete your files, and start programs.";
const NO_ANSWER: &str = "Closing this, or not answering in time, means no.";

fn sentence(permission: Permission) -> (&'static str, &'static str) {
    match permission {
        Permission::Files => ("Can send files to this device", "You accept each time."),
        Permission::Ports => (
            "Can open ports that you share with it",
            "Only those that you choose, one by one.",
        ),
        Permission::Chat => ("Can start a chat with you", "You accept each time."),
        Permission::Clipboard => (
            "Can send you text to paste",
            "You accept each time. It never gets to read your clipboard.",
        ),
        Permission::Find => (
            "Can find this phone",
            "It can make it ring, also when it is silent, and sees the battery. Nobody is asked.",
        ),
        Permission::Notifications => (
            "Can show its notifications here",
            "Nobody is asked. They start with the name of that device.",
        ),
        Permission::Tv => (
            "Can show its screen on TVs near this device",
            "Nobody is asked, and everybody there sees it.",
        ),
        Permission::Phone => (
            "Can ask to see and use this phone",
            "You accept each time. It then sees everything on the screen, and can do everything \
             that you can do here.",
        ),
        Permission::Media => (
            "Can play, pause and change the volume here",
            "Nobody is asked.",
        ),
        Permission::Control => (
            "Can ask to use the pointer and the keyboard here",
            "You accept each time. With them, it can do everything that you can do here.",
        ),
        Permission::Terminal => (
            "Can ask to open a terminal on this computer",
            "A terminal can do everything that you can do here.",
        ),
    }
}

/// Whoever has this can do everything that the person here can.
fn gives_account(permission: Permission) -> bool {
    matches!(
        permission,
        Permission::Terminal | Permission::Control | Permission::Phone
    )
}

/// "2.4 MB", in steps of 1000 like most systems show it.
pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "bytes";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 999.95 {
            break;
        }
        value /= 1000.0;
        unit = next;
    }
    match unit {
        "bytes" => format!("{bytes} bytes"),
        unit => format!("{value:.1} {unit}"),
    }
}

fn port(port: &Port) -> String {
    let protocol = match port.protocol {
        ForwardProtocol::Tcp => "TCP",
        ForwardProtocol::Udp => "UDP",
        ForwardProtocol::Both => "TCP and UDP",
    };
    match visible(&port.name) {
        name if name.is_empty() => format!("Port {} ({protocol})", port.port),
        name => format!("{name}, port {} ({protocol})", port.port),
    }
}

/// Never like the name of a paired device.
fn typed(guest: &Stranger) -> String {
    format!("\u{201c}{}\u{201d}", visible(&guest.name))
}

fn unproven(guest: &Stranger) -> String {
    let words = guest.words.iter().map(|it| visible(it));
    let words = words.collect::<Vec<_>>().join(" ");
    format!(
        "This is not a paired device. Anyone with your code can type any name. If it matters who \
         it is, ask them for the words on their screen: {words}"
    )
}

fn is_careful(file: &FileInfo) -> bool {
    file.disguised || file.risk == Risk::High
}

/// The files that need care come first, so that nobody overlooks them.
fn in_order(files: &[FileInfo]) -> Vec<usize> {
    let mut order: Vec<_> = (0..files.len()).collect();
    order.sort_by_key(|index| !is_careful(&files[*index]));
    order
}

impl Question {
    /// What a device can do here at all, for the choices of
    /// [`Ask::Permissions`].
    fn permissions(
        can_host: bool,
        clipboard: bool,
        rings: bool,
        controls: bool,
        shows: bool,
        notifies: bool,
    ) -> Vec<Permission> {
        let possible = |it: &Permission| match it {
            Permission::Terminal => can_host,
            Permission::Clipboard => clipboard,
            Permission::Find => rings,
            Permission::Notifications => notifies,
            Permission::Phone => shows,
            Permission::Media => controls,
            Permission::Control => controls && can_host,
            _ => true,
        };
        Permission::ALL.into_iter().filter(possible).collect()
    }

    pub fn sheet(&self) -> Sheet {
        self.sheet_on(crate::work::hosting_here().0)
    }

    /// The same while using the network costs money. Only here does anybody know
    /// how large the files are.
    pub fn sheet_on_mobile_data(&self) -> Sheet {
        let mut sheet = self.sheet();
        if let Ask::Files { files, .. } = &self.ask {
            let total = files.iter().map(|it| it.size).sum();
            let text = format!(
                "This phone is on mobile data, or on Wi-Fi with a limit. This uses up to {}, and \
                 your provider may charge for it.",
                size(total)
            );
            sheet.lines.insert(0, text);
        }
        sheet
    }

    fn sheet_on(&self, can_host: bool) -> Sheet {
        let who = match &self.peer {
            Some(peer) => visible(&peer.name),
            // Whoever typed a code here got it from there.
            None => "The person who gave you this code".to_string(),
        };
        let mut sheet = Sheet {
            id: self.id.clone(),
            title: String::new(),
            lines: vec![],
            words: vec![],
            choices: vec![],
            details: vec![],
            warning: None,
            yes: "Accept".into(),
            no: "Decline".into(),
            careful: false,
        };
        match &self.ask {
            Ask::Files {
                files,
                folder,
                existing,
                guest,
            } => {
                let who = match guest {
                    Some(guest) => typed(guest),
                    None => who,
                };
                let folders = files.iter().filter(|it| it.folder.is_some()).count();
                sheet.title = match (files.len(), folders) {
                    (1, 0) => format!("{who} sends you a file"),
                    (1, _) => format!("{who} sends you a folder"),
                    (count, 0) => format!("{who} sends you {count} files"),
                    (count, all) if all == count => format!("{who} sends you {count} folders"),
                    (count, _) => format!("{who} sends you {count} files and folders"),
                };
                sheet.details = vec![format!("Saved in: {}", visible(folder))];
                sheet.lines.extend(guest.as_ref().map(unproven));
                for index in in_order(files) {
                    let file = &files[index];
                    let risk = match file.risk {
                        Risk::High => format!("High risk. {}.", file.about),
                        Risk::Medium => format!("Some risk. {}.", file.about),
                        Risk::Low => format!("{}.", file.about),
                    };
                    let size = size(file.size);
                    let mut detail = match &file.folder {
                        None => vec![size, risk],
                        Some(folder) => {
                            let mut count = match folder.files {
                                1 => "1 file".to_string(),
                                count => format!("{count} files"),
                            };
                            match folder.folders {
                                0 => {}
                                1 => count.push_str(" and 1 folder"),
                                more => count.push_str(&format!(" and {more} folders")),
                            }
                            let mut detail = vec![format!("Folder with {count}, {size}"), risk];
                            if !folder.risky.is_empty() {
                                let risky = folder.risky.iter().map(|it| visible(it));
                                let risky = risky.collect::<Vec<_>>().join("\n");
                                detail.push(format!("The riskiest:\n{risky}"));
                            }
                            detail
                        }
                    };
                    if file.disguised {
                        detail.insert(
                            1,
                            "The name has hidden characters, shown as \u{fffd}".into(),
                        );
                    }
                    if existing.contains(&index) {
                        let what = if file.folder.is_some() {
                            "folder"
                        } else {
                            "file"
                        };
                        detail.push(format!("A {what} with this name exists. Both are kept."));
                    }
                    sheet.details.push(match files.len() {
                        1 => format!("Fingerprint: {}", file.fingerprint),
                        _ => format!("{}\n{}", visible(&file.name), file.fingerprint),
                    });
                    let careful = is_careful(file);
                    sheet.choices.push(Choice {
                        text: visible(&file.name),
                        detail: detail.join("\n"),
                        chosen: true,
                        careful,
                    });
                    sheet.careful |= careful;
                }
                sheet.details.push(
                    "The sender should see the same fingerprint. It shows that this is the \
                     same, not who sent it."
                        .into(),
                );
                if sheet.careful {
                    let text = "High risk. Accept only if you know the sender and expected this.";
                    sheet.warning = Some(text.into());
                }
            }
            Ask::LetIn {
                guest,
                files,
                bytes,
            } => {
                let files = match files {
                    1 => "your file".to_string(),
                    files => format!("your {files} files"),
                };
                sheet.title = format!("Send {files} to {}?", typed(guest));
                sheet.lines = vec![format!("{} in total.", size(*bytes)), unproven(guest)];
                sheet.yes = "Send".into();
                sheet.no = "Do not send".into();
            }
            Ask::Port { port: offered } => {
                sheet.title = format!("{who} offers you a port");
                sheet.lines = vec![
                    port(offered),
                    "Programs on this device will be able to use that service. The other device \
                     cannot reach yours."
                        .into(),
                ];
            }
            Ask::Chat => {
                sheet.title = format!("{who} wants to chat");
                sheet.lines = vec!["The chat is not saved on this device.".into()];
            }
            Ask::ClipboardKey => {
                sheet.title = format!("Send your clipboard to {who} with a shortcut?");
                sheet.lines = vec![
                    "It then works from any program, also while the window of Punch is closed. \
                     Nobody here is asked again."
                        .into(),
                    "Only one device can have it. It has to allow text from this one.".into(),
                ];
                sheet.yes = "Turn on".into();
                sheet.no = "Keep as it is".into();
                sheet.careful = true;
            }
            Ask::Clipboard {
                link: Some(link),
                opens,
                ..
            } => {
                sheet.title = format!("{who} sends you a link");
                // Said before any of it, because it can be very long.
                let server = server_of(link).unwrap_or_default();
                sheet.lines = vec![
                    format!("A page of {}. It goes on your clipboard.", server),
                    // All of it: nobody can agree to what was left out.
                    visible_line(link),
                ];
                if *opens {
                    sheet.choices.push(Choice {
                        text: "Open it too".into(),
                        detail: "Only if you expected it.".into(),
                        // With a single choice that is made already, yes would
                        // mean that one.
                        chosen: false,
                        careful: false,
                    });
                }
                sheet.yes = "Take it".into();
            }
            Ask::Clipboard {
                bytes,
                lines,
                hidden,
                ..
            } => {
                sheet.title = format!("{who} sends you text to paste");
                let lines = match lines {
                    1 => "One line".to_string(),
                    lines => format!("{lines} lines"),
                };
                sheet.lines = vec![
                    format!(
                        "{lines}, {}. It replaces what is on your clipboard.",
                        size((*bytes).into())
                    ),
                    "Paste it only where you expect it. A terminal can run each line as a command."
                        .into(),
                ];
                if *hidden {
                    let text = "It has characters that nobody can see. Some languages and emoji \
                                need them, but they can also hide what it does.";
                    sheet.warning = Some(text.into());
                }
                sheet.yes = "Put on clipboard".into();
            }
            Ask::Terminal {
                unlocked,
                administrator,
                idle_minutes,
                max_minutes,
            }
            | Ask::Pointer {
                unlocked,
                administrator,
                idle_minutes,
                max_minutes,
            } => {
                let wants = match &self.ask {
                    Ask::Pointer { .. } => "wants to use the pointer and the keyboard here",
                    _ => "wants to control this computer",
                };
                sheet.title = format!("{who} {wants}");
                sheet.lines = vec![
                    WHOLE_ACCOUNT.into(),
                    format!(
                        "It ends after {idle_minutes} minutes without use, or {max_minutes} \
                         minutes in total. You can stop it at any time."
                    ),
                    match unlocked {
                        true => "The person there unlocked the device for this just now.",
                        false => {
                            "Nobody proved to be at that device. Someone else could be using it."
                        }
                    }
                    .into(),
                ];
                sheet.warning = Some(match administrator {
                    true => format!("Full access. {ADMINISTRATOR}"),
                    false => "Full access to your account.".into(),
                });
                sheet.yes = "Allow this once".into();
                sheet.careful = true;
            }
            Ask::Phone {
                touches,
                types,
                basic,
            } => {
                sheet.title = match basic {
                    true => format!("{who} wants to see this phone"),
                    false => format!("{who} wants to see and use this phone"),
                };
                sheet.lines = vec![
                    "It sees everything on the screen, also messages, codes and what you type, and \
                     hears what apps play."
                        .into(),
                    match (touches, types) {
                        (true, true) => "It can touch and type like you.",
                        (true, false) => "It can touch like you. Typing needs Android 13.",
                        _ if *basic => "It can only look.",
                        (false, _) => {
                            "It can only look. Punch may not touch the screen before you allow \
                             that in the settings of Android."
                        }
                    }
                    .into(),
                    "Android asks you once more after this, and maybe about recording audio. \
                     Punch only takes the sound of apps for that, never the microphone."
                        .into(),
                    "It ends when you lock the phone, and you can stop it at any time.".into(),
                ];
                sheet.warning = Some(match touches {
                    true => "Full access to this phone.".into(),
                    false => "It sees all of this phone.".into(),
                });
                sheet.yes = "Allow this once".into();
                sheet.careful = true;
            }
            Ask::Pair {
                name,
                platform,
                words,
                replaces,
            } => {
                sheet.title = format!("Does {} show the same words?", visible(name));
                sheet.words = words.iter().map(|word| visible(word)).collect();
                sheet.lines = vec![
                    format!(
                        "The other device calls itself {} ({}).",
                        visible(name),
                        visible(platform)
                    ),
                    "Compare the words face to face or on a call. Do not send them in a message."
                        .into(),
                ];
                if let Some(old) = replaces {
                    sheet.lines.push(format!(
                        "It is paired already, as {}. This replaces it and turns everything it may \
                         do off.",
                        visible(old)
                    ));
                }
                sheet.warning = Some(
                    "Did you start this? The words do not help if you pair with a stranger. If \
                     someone asked you to do this, stop."
                        .into(),
                );
                sheet.yes = "They match".into();
                sheet.no = "They do not match".into();
                sheet.careful = true;
            }
            Ask::Permissions {
                television: true, ..
            } => {
                sheet.title = format!("May {who} show its screen here?");
                sheet.lines = vec![
                    "It can then do that at any time. Nobody is asked, and everybody in front of \
                     this TV sees it."
                        .into(),
                    "You can change this at any time.".into(),
                ];
                sheet.yes = "Allow".into();
                sheet.no = "Not now".into();
                sheet.careful = true;
            }
            Ask::Permissions {
                now,
                unasked_files,
                unasked_text,
                wanted,
                administrator,
                clipboard,
                rings,
                controls,
                shows,
                notifies,
                television: false,
                basic,
            } => {
                sheet.title = format!("What may {who} do?");
                sheet.lines = vec!["You can change this at any time.".into()];
                let all =
                    Self::permissions(can_host, *clipboard, *rings, *controls, *shows, *notifies);
                let new =
                    |it: &Permission| gives_account(*it) && all.contains(it) && !now.contains(it);
                let is_new = wanted.iter().any(new);
                for permission in all {
                    let (mut text, mut detail) = sentence(permission);
                    if permission == Permission::Phone && *basic {
                        text = "Can ask to see this phone";
                        detail = "You accept each time. It then sees everything on the screen.";
                    }
                    if permission == Permission::Files && *unasked_files {
                        detail = "You accept each time, except for pictures and the like.";
                    }
                    if permission == Permission::Clipboard && *unasked_text {
                        detail = "You share the clipboard with it, so nobody is asked.";
                    }
                    sheet.choices.push(Choice {
                        text: text.into(),
                        detail: detail.into(),
                        chosen: now.contains(&permission) || wanted.contains(&permission),
                        careful: gives_account(permission),
                    });
                }
                let mut warnings = vec![];
                if is_new {
                    warnings.push(
                        "Did a caller, a message or a website tell you to allow this? \
                         Then cancel this."
                            .to_string(),
                    );
                }
                if can_host && *administrator {
                    warnings.push(format!("With a terminal or the pointer: {ADMINISTRATOR}"));
                }
                if !warnings.is_empty() {
                    sheet.warning = Some(warnings.join(" "));
                }
                sheet.yes = "Save".into();
                sheet.no = "Cancel".into();
                sheet.careful = wanted.iter().any(|it| !now.contains(it));
            }
            Ask::Hosting { administrator } => {
                sheet.title = "Let paired devices ask for a terminal?".into();
                sheet.lines = vec![
                    "Only devices that you allowed this as well. You are asked every time.".into(),
                    WHOLE_ACCOUNT.into(),
                ];
                sheet.warning = Some(match administrator {
                    true => format!("Full access. {ADMINISTRATOR}"),
                    false => "Full access to your account.".into(),
                });
                sheet.yes = "Turn on".into();
                sheet.no = "Keep off".into();
                sheet.careful = true;
            }
            Ask::Unattended {
                hours,
                administrator,
            } => {
                sheet.title = format!("Let {who} open terminals without asking?");
                sheet.lines = vec![
                    match hours {
                        1 => "For the next hour, nobody here is asked.".to_string(),
                        hours => format!("For the next {hours} hours, nobody here is asked."),
                    },
                    WHOLE_ACCOUNT.into(),
                    "Whoever holds that device can do this too.".into(),
                ];
                sheet.warning = Some(match administrator {
                    true => format!("Full access without a question. {ADMINISTRATOR}"),
                    false => "Full access to your account without a question.".into(),
                });
                sheet.yes = "Allow".into();
                sheet.no = "Keep asking".into();
                sheet.careful = true;
            }
            Ask::Remove => {
                sheet.title = format!("Remove {who}?");
                sheet.lines = vec![
                    "Everything it does here ends at once. It cannot connect again until you pair \
                     it with a new code."
                        .into(),
                    "Files you already received stay.".into(),
                ];
                sheet.yes = "Remove device".into();
                sheet.no = "Keep device".into();
                sheet.careful = true;
            }
            Ask::Settings {
                server,
                relay,
                allow_relay,
            } => {
                sheet.title = "Change how this device connects?".into();
                if let Some(server) = server {
                    sheet.lines.push(format!(
                        "New server: {}. It learns which devices look for each other and when, \
                         but not what you send.",
                        visible(server)
                    ));
                }
                match relay.as_deref() {
                    None => {}
                    Some("") => sheet.lines.push("The public relays are used again.".into()),
                    Some("disabled") => sheet.lines.push("No relay is used any more.".into()),
                    Some(relay) => sheet.lines.push(format!("New relay: {}.", visible(relay))),
                }
                if *allow_relay {
                    let text = "Sessions may go through a relay again if there is no direct way.";
                    sheet.lines.push(text.into());
                }
                if *allow_relay || relay.as_deref().is_some_and(|it| it != "disabled") {
                    let text = "A relay learns how much you send and when, but not what.";
                    sheet.lines.push(text.into());
                }
                sheet.yes = "Change".into();
                sheet.no = "Keep as it is".into();
                sheet.careful = true;
            }
            Ask::UnaskedFiles { bytes_a_day } => {
                sheet.title = format!("Save pictures and the like from {who} without asking?");
                sheet.lines = vec![
                    format!(
                        "Only pictures, sound, video and plain text, up to {} a day. Everything \
                         else still asks.",
                        size(*bytes_a_day)
                    ),
                    "Whoever uses that device can then put such files here at any time. A picture \
                     can attack the program that opens it, if that has a flaw."
                        .into(),
                ];
                sheet.yes = "Do not ask".into();
                sheet.no = "Keep asking".into();
                sheet.careful = true;
            }
            Ask::SharedClipboard { sends, phone } => {
                sheet.title = format!("Share the clipboard with {who}?");
                sheet.lines = vec![format!(
                    "Text that is copied on {who} replaces what is on your clipboard. Nobody is \
                     asked each time."
                )];
                if *sends {
                    let when = match phone {
                        true => ", when you open Punch within two minutes",
                        false => "",
                    };
                    sheet.lines.push(format!(
                        "Text that you copy here goes to {who} by itself{when}. What a password \
                         manager marks as secret stays here. Everything else goes, also passwords \
                         that you copy from somewhere else."
                    ));
                }
                sheet.lines.push(
                    "It starts once it is turned on there too. This also allows that device to \
                     send you text, which stays allowed when you turn this off."
                        .into(),
                );
                sheet.yes = "Share it".into();
                sheet.no = "Do not share".into();
                sheet.careful = true;
            }
            Ask::Notifications => {
                sheet.title = format!("Show the notifications of this phone on {who}?");
                sheet.lines = vec![
                    "What an app shows with a sound goes there: who wrote, and what. That \
                     includes messages, and codes for signing in unless Android hides them."
                        .into(),
                    "That is also what a locked phone shows without its text. Only what an app \
                     keeps off that screen completely stays here, and everything from a work \
                     profile."
                        .into(),
                    "Everybody who sees that screen can read it, also while this phone is \
                     locked. Punch keeps none of it, but that computer may."
                        .into(),
                    "It starts once that computer allows it too, and Android lets Punch read \
                     notifications."
                        .into(),
                ];
                sheet.yes = "Show them there".into();
                sheet.no = "Do not show".into();
                sheet.careful = true;
            }
            Ask::RelayOnce => {
                sheet.title = match &self.peer {
                    Some(_) => format!("Use a relay with {who} this one time?"),
                    None => "Use a relay this one time?".into(),
                };
                sheet.lines = vec![
                    "You allow only direct connections, and there was no direct way.".into(),
                    "A relay learns how much you send and when, but not what. The setting stays \
                     as it is."
                        .into(),
                ];
                sheet.yes = "Use it once".into();
                sheet.no = "Do not use it".into();
                sheet.careful = true;
            }
            Ask::Limits {
                idle_minutes,
                max_minutes,
            } => {
                sheet.title = "Let terminals stay open longer?".into();
                sheet.lines = vec![format!(
                    "Every terminal of this computer then ends after {idle_minutes} minutes \
                     without use, or {max_minutes} minutes in total."
                )];
                sheet.yes = "Change".into();
                sheet.no = "Keep as it is".into();
                sheet.careful = true;
            }
            Ask::ClearHistory => {
                sheet.title = "Clear the history?".into();
                sheet.lines = vec![
                    "This also clears it for the punch command on this device. It cannot be undone."
                        .into(),
                ];
                sheet.yes = "Clear history".into();
                sheet.no = "Keep history".into();
                sheet.careful = true;
            }
            Ask::Update { version, busy } => {
                sheet.title = format!("Install Punch {}?", visible(version));
                sheet.lines = vec![
                    "It comes from the releases of Punch on GitHub, and is only installed if it \
                     has the signature of Punch."
                        .into(),
                    "Punch ends, with everything that runs then, and starts again as the new version."
                        .into(),
                ];
                if *busy {
                    sheet.warning = Some("Something is running now. It will stop.".into());
                }
                sheet.yes = "Install".into();
                sheet.no = "Not now".into();
                sheet.careful = true;
            }
            Ask::StayReachable { television: true } => {
                sheet.title = "Stay reachable while Punch is closed?".into();
                sheet.lines = vec![
                    "Paired devices can then reach this TV at any time, also after it was \
                     restarted. They can only do what you allowed."
                        .into(),
                    "It stays connected to the server, which learns when this TV is online.".into(),
                    "Some TVs end it anyway, or have no network in standby.".into(),
                ];
                sheet.yes = "Stay reachable".into();
                sheet.no = "Only while open".into();
                sheet.careful = true;
            }
            Ask::StayReachable { television: false } => {
                sheet.title = "Stay reachable while Punch is closed?".into();
                sheet.lines = vec![
                    "Paired devices can then call this phone at any time, also after it was \
                     restarted. A notification tells you when Punch has a question."
                        .into(),
                    "It uses more battery, because the phone stays connected to the server. The \
                     server learns when this phone is online."
                        .into(),
                    "Some phones end it anyway to save battery. A notification shows that it is \
                     on, and turns it off."
                        .into(),
                ];
                sheet.yes = "Stay reachable".into();
                sheet.no = "Only while open".into();
                sheet.careful = true;
            }
        }
        if self.session.is_some() {
            sheet.details.push(NO_ANSWER.into());
        }
        sheet
    }

    /// The answer that belongs to what was ticked.
    pub fn answer(&self, reply: &Reply) -> Result<Answer> {
        self.answer_on(crate::work::hosting_here().0, reply)
    }

    fn answer_on(&self, can_host: bool, reply: &Reply) -> Result<Answer> {
        let count = self.sheet_on(can_host).choices.len();
        if reply.chosen.iter().any(|index| *index >= count) {
            return Err(Error::unknown());
        }
        let mut answer = Answer {
            yes: reply.yes,
            ..Answer::default()
        };
        match &self.ask {
            Ask::Files { files, .. } => {
                let order = in_order(files);
                answer.files = Some(reply.chosen.iter().map(|it| order[*it]).collect());
                // Nothing chosen is a no.
                answer.yes &= !reply.chosen.is_empty();
            }
            Ask::Clipboard { .. } => answer.open = !reply.chosen.is_empty(),
            Ask::Permissions {
                television: true, ..
            } => answer.permissions = Some(vec![Permission::Tv]),
            Ask::Permissions {
                clipboard,
                rings,
                controls,
                shows,
                notifies,
                ..
            } => {
                let all =
                    Self::permissions(can_host, *clipboard, *rings, *controls, *shows, *notifies);
                answer.permissions = Some(reply.chosen.iter().map(|it| all[*it]).collect());
            }
            _ => {}
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(ask: Ask) -> Question {
        Question {
            id: "7".into(),
            session: Some("6".into()),
            peer: None,
            ask,
            asked: chrono::Utc::now(),
            until: chrono::Utc::now(),
        }
    }

    #[test]
    fn nobody_passes_for_a_paired_device_by_typing_its_name() {
        let guest = || Stranger {
            name: "Pixel\u{202e}".into(),
            words: ["apple", "river"].map(String::from).to_vec(),
        };
        let files = question(Ask::Files {
            files: vec![FileInfo::new("a.txt", 5, None)],
            folder: "Downloads/Pixel".into(),
            existing: vec![],
            guest: Some(guest()),
        });
        let let_in = question(Ask::LetIn {
            guest: guest(),
            files: 2,
            bytes: 2_400_000,
        });
        let (files, let_in) = (files.sheet_on(true), let_in.sheet_on(true));
        assert_eq!(
            files.title,
            "\u{201c}Pixel\u{fffd}\u{201d} sends you a file"
        );
        assert_eq!(
            let_in.title,
            "Send your 2 files to \u{201c}Pixel\u{fffd}\u{201d}?"
        );
        for sheet in [files, let_in] {
            let about = sheet.lines.last().unwrap();
            assert!(about.contains("not a paired device") && about.ends_with("apple river"));
        }
    }

    #[test]
    fn a_disguised_program_is_not_accepted_by_accident() {
        let files = ["photo.jpg", "invoice\u{202e}fdp.exe"];
        let asked = question(Ask::Files {
            files: files.map(|it| FileInfo::new(it, 2_400_000, None)).to_vec(),
            folder: "Downloads".into(),
            existing: vec![0],
            guest: None,
        });
        let sheet = asked.sheet_on(true);
        assert!(sheet.careful && sheet.warning.is_some());
        assert_eq!(
            sheet.title,
            "The person who gave you this code sends you 2 files"
        );
        assert_eq!(sheet.choices[0].text, "invoice\u{fffd}fdp.exe");
        assert!(sheet.choices[0]
            .detail
            .starts_with("2.4 MB\nThe name has hidden"));
        assert!(sheet.choices[1].detail.ends_with("Both are kept."));
        assert!(!sheet.choices[1].careful);
        // What a person has to know is not behind "Details".
        assert!(sheet.choices[0].detail.contains("High risk."));
        assert!(!sheet.details.iter().any(|it| it.contains("risk")));
        assert!(sheet.details[0].contains("Downloads"));

        let reply = |yes, chosen: &[usize]| {
            let chosen = chosen.to_vec();
            asked.answer_on(true, &Reply { yes, chosen })
        };
        // The first one in the question is the second one that was offered.
        assert_eq!(reply(true, &[1]).unwrap().files, Some(vec![0]));
        assert_eq!(reply(true, &[0]).unwrap().files, Some(vec![1]));
        assert!(!reply(true, &[]).unwrap().yes);
        assert!(!reply(false, &[0]).unwrap().yes);
        assert!(reply(true, &[2]).is_err());
    }

    #[test]
    fn a_folder_says_what_is_the_riskiest_in_it() {
        let folder = FolderInfo {
            files: 312,
            folders: 14,
            risky: vec!["tools/a\u{202e}b.exe".into(), "b.zip".into()],
            left_out: 0,
        };
        let mut file = FileInfo::new("trip", 2_400_000_000, None);
        (file.risk, file.folder) = (Risk::High, Some(folder));
        let asked = question(Ask::Files {
            files: vec![file],
            folder: "Downloads".into(),
            existing: vec![0],
            guest: None,
        });
        let sheet = asked.sheet_on(true);
        assert!(sheet.careful && sheet.warning.is_some());
        assert!(sheet.title.ends_with("sends you a folder"));
        let detail = &sheet.choices[0].detail;
        assert!(detail.starts_with("Folder with 312 files and 14 folders, 2.4 GB\nHigh risk."));
        assert!(detail.contains("The riskiest:\ntools/a\u{fffd}b.exe\nb.zip"));
        assert!(detail.ends_with("A folder with this name exists. Both are kept."));
    }

    #[test]
    fn mobile_data_is_mentioned_for_files_only() {
        let files = question(Ask::Files {
            files: vec![FileInfo::new("a.iso", 42_000_000, None)],
            folder: "Downloads".into(),
            existing: vec![],
            guest: None,
        });
        assert!(files.sheet_on_mobile_data().lines[0].contains("up to 42.0 MB"));
        assert!(files.sheet().lines.is_empty());
        let chat = question(Ask::Chat);
        assert_eq!(chat.sheet_on_mobile_data(), chat.sheet());
    }

    #[test]
    fn a_phone_is_never_asked_about_its_terminal() {
        let asked = question(Ask::Permissions {
            now: vec![Permission::Chat],
            unasked_files: false,
            unasked_text: false,
            wanted: vec![],
            administrator: false,
            clipboard: false,
            rings: false,
            notifies: false,
            controls: false,
            shows: false,
            television: false,
            basic: false,
        });
        let phone = asked.sheet_on(false);
        assert_eq!(phone.choices.len(), 4);
        assert_eq!(asked.sheet_on(true).choices.len(), 5);
        let warned = |wanted| {
            let asked = question(Ask::Permissions {
                now: vec![],
                unasked_files: false,
                unasked_text: false,
                wanted: vec![wanted],
                administrator: false,
                clipboard: false,
                rings: false,
                notifies: false,
                controls: false,
                shows: false,
                television: false,
                basic: false,
            });
            (
                asked.sheet_on(true).warning.is_some(),
                asked.sheet_on(false).warning.is_some(),
            )
        };
        assert_eq!(warned(Permission::Terminal), (true, false));
        assert_eq!(warned(Permission::Files), (false, false));
        let chosen = phone.choices.iter().position(|it| it.chosen).unwrap();
        let reply = Reply {
            yes: true,
            chosen: vec![chosen],
        };
        let answer = asked.answer_on(false, &reply).unwrap();
        assert_eq!(answer.permissions, Some(vec![Permission::Chat]));
    }

    #[test]
    fn the_basic_version_never_speaks_of_using_the_phone() {
        let all = |basic| {
            let ask = question(Ask::Phone {
                touches: false,
                types: true,
                basic,
            });
            let may = question(Ask::Permissions {
                now: vec![],
                unasked_files: false,
                unasked_text: false,
                wanted: vec![Permission::Phone],
                administrator: false,
                clipboard: true,
                rings: true,
                notifies: false,
                controls: false,
                shows: true,
                television: false,
                basic,
            });
            (ask.sheet(), may.sheet_on(false))
        };
        let (ask, may) = all(true);
        assert!(ask.title.ends_with("wants to see this phone"));
        assert!(ask.lines.contains(&"It can only look.".to_string()));
        assert!(ask.careful && ask.warning.is_some() && may.warning.is_some());
        let phone = |it: &Sheet| {
            it.choices
                .iter()
                .find(|it| it.text.contains("see"))
                .cloned()
        };
        let found = phone(&may).unwrap();
        assert_eq!(found.text, "Can ask to see this phone");
        assert!(found.careful && !found.detail.contains("do everything"));
        let (ask, may) = all(false);
        assert!(ask.title.ends_with("wants to see and use this phone"));
        assert!(ask
            .lines
            .iter()
            .any(|it| it.contains("settings of Android")));
        assert!(phone(&may).unwrap().text.contains("see and use"));
    }

    #[test]
    fn a_tv_can_only_be_asked_for_its_screen() {
        let asked = question(Ask::Permissions {
            now: vec![],
            unasked_files: false,
            unasked_text: false,
            wanted: Permission::ALL.to_vec(),
            administrator: false,
            clipboard: true,
            rings: true,
            notifies: true,
            controls: true,
            shows: true,
            television: true,
            basic: false,
        });
        let sheet = asked.sheet_on(true);
        assert!(sheet.choices.is_empty() && sheet.careful);
        assert!(sheet.lines[0].contains("Nobody is asked"));
        let yes = |yes| Reply {
            yes,
            chosen: vec![],
        };
        let answer = asked.answer_on(true, &yes(true)).unwrap();
        assert!(answer.yes);
        assert_eq!(answer.permissions, Some(vec![Permission::Tv]));
        assert!(!asked.answer_on(true, &yes(false)).unwrap().yes);
        let sheet = question(Ask::StayReachable { television: true }).sheet();
        assert!(sheet.lines.iter().all(|it| !it.contains("phone")));
    }

    #[test]
    fn staying_reachable_says_what_it_costs() {
        let sheet = question(Ask::StayReachable { television: false }).sheet();
        assert!(sheet.careful && sheet.details.len() < 2);
        let all = sheet.lines.join(" ");
        for cost in ["battery", "server learns", "Some phones end it"] {
            assert!(all.contains(cost), "{cost}");
        }
    }

    #[test]
    fn a_relay_for_once_says_what_it_learns_and_what_stays() {
        let sheet = question(Ask::RelayOnce).sheet();
        let all = sheet.lines.join(" ");
        assert!(sheet.careful && all.contains("learns how much") && all.contains("stays as it is"));
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(1000), "1.0 KB");
        assert_eq!(size(999_999), "1.0 MB");
        assert_eq!(size(42_000_000), "42.0 MB");
    }
}
