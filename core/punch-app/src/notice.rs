//! The words of the notifications of the Android app, which has to show one as
//! long as something runs while nobody looks at it. A code is never in there.
//! What a locked phone shows says neither names of files nor of devices.

use crate::model::*;
use crate::Sheet;
use punch_core::safety::visible;
use punch_core::ConnectionKind;
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub title: String,
    pub text: String,
    /// Instead of `title` and `text` while the phone is locked.
    pub locked_title: String,
    pub locked_text: String,
    pub percent: Option<u8>,
    /// What the button says that stops all of it. Empty if there is none.
    pub stop: String,
    /// The phone must not sleep now. Waiting for somebody does not need that.
    pub awake: bool,
}

fn files(session: &Session) -> String {
    match session.files.as_slice() {
        [] => "files".into(),
        [one] => visible(&one.name),
        all => format!("{} files", all.len()),
    }
}

/// What a session does, with names and without.
fn doing(session: &Session) -> (String, &'static str) {
    let with = |what: &str, word: &str| match &session.peer {
        Some(peer) => format!("{what} {word} {}", visible(&peer.name)),
        None => what.to_string(),
    };
    match session.kind {
        Kind::Send => (format!("Sending {}", files(session)), "Sending files"),
        Kind::Receive => (format!("Receiving {}", files(session)), "Receiving files"),
        Kind::SharePort => (with("Sharing a port", "with"), "Sharing a port"),
        Kind::UsePort => (with("Using a port", "of"), "Using a port"),
        Kind::Chat => (with("Chat", "with"), "Chat"),
        Kind::Terminal => (with("Terminal", "on"), "Terminal"),
        Kind::HostedTerminal => (with("Terminal", "for"), "Terminal"),
        Kind::Media => (with("Remote", "for"), "Remote"),
        Kind::Pointer => (with("Touchpad", "for"), "Touchpad"),
        Kind::HostedPointer => (with("Pointer", "for"), "Pointer"),
        Kind::Phone => (with("Screen", "of"), "A phone"),
        Kind::HostedPhone => (with("This phone", "on"), "This phone is shown"),
        Kind::Tv => {
            let tv = session.guest.as_deref().map_or("a TV".into(), visible);
            (format!("This phone on {tv}"), "This phone is shown")
        }
        Kind::Pair => ("Pairing".into(), "Pairing"),
        Kind::SendClipboard => (with("Sending text", "to"), "Sending text"),
        Kind::ReceiveClipboard => (with("Text", "from"), "Receiving text"),
        Kind::Collect => ("Collecting files".into(), "Collecting files"),
        Kind::HandOut => ("Files for several people".into(), "Sending files"),
        Kind::Open => ("Checking a code".into(), "Checking a code"),
    }
}

fn is_moving(session: &Session) -> bool {
    match session.state {
        State::Code { .. } | State::Lost { .. } | State::Question { .. } => false,
        _ => !session.state.is_over(),
    }
}

fn percent(session: &Session) -> Option<u8> {
    let progress = session.progress.filter(|it| it.total > 0)?;
    let done = u128::from(progress.done.min(progress.total)) * 100 / u128::from(progress.total);
    u8::try_from(done).ok()
}

fn state(session: &Session) -> &'static str {
    match session.state {
        State::Preparing => "Checking the file",
        State::Code { .. } => "Waiting for the other device",
        State::Calling => "Looking for the other device",
        State::Joining => "Waiting for a name",
        State::Asking => "Waiting for approval",
        State::Question { .. } => "Punch asks you",
        State::Trying => "Trying a direct connection",
        State::Lost { .. } => "Connection lost. The code still works",
        _ => match session.connection {
            Some(ConnectionKind::Direct) => "Direct",
            Some(ConnectionKind::Relay) => "Through a relay (encrypted)",
            None => "",
        },
    }
}

impl Overview {
    /// What runs now, or nothing.
    pub fn notice(&self) -> Option<Notice> {
        let running = self.sessions.iter().filter(|it| !it.state.is_over());
        let running: Vec<_> = running.collect();
        let awake = running.iter().any(|it| is_moving(it));
        let [one] = running.as_slice() else {
            let count = running.len();
            return (count > 0).then(|| {
                let all: Vec<_> = running.iter().map(|it| doing(it).1).collect();
                Notice {
                    title: format!("{count} things are running"),
                    text: all.join(", "),
                    locked_title: format!("{count} things are running"),
                    locked_text: String::new(),
                    percent: None,
                    stop: "Stop all".into(),
                    awake,
                }
            });
        };
        let (title, locked) = doing(one);
        let percent = percent(one).filter(|_| one.state == State::Running);
        let moves = matches!(one.kind, Kind::Send | Kind::Receive);
        let parts = [percent.map(|it| format!("{it}%")).unwrap_or_default()];
        let text = parts.into_iter().chain([state(one).to_string()]);
        let text: Vec<_> = text.filter(|it| !it.is_empty()).collect();
        Some(Notice {
            title,
            text: text.join(", "),
            locked_title: locked.into(),
            locked_text: percent.map(|it| format!("{it}%")).unwrap_or_default(),
            percent,
            stop: if moves { "Cancel transfer" } else { "Stop" }.into(),
            awake,
        })
    }
}

/// Files that are here now although nobody was asked, so somebody has to be told.
/// They add up until the notification is gone: a second one must not hide what
/// the first one said.
#[derive(Debug, Default)]
pub struct Arrivals {
    seen: HashSet<String>,
    names: Vec<String>,
    folders: bool,
    from: BTreeSet<String>,
    late: bool,
}

impl Arrivals {
    /// Whether something new came with it. Also if the rest of it never arrived.
    pub fn add(&mut self, session: &Session) -> bool {
        let new = session.unasked
            && session.state.is_over()
            && !session.saved.is_empty()
            && self.seen.insert(session.id.clone());
        if new {
            self.names.extend(session.saved.iter().cloned());
            self.folders |= session.files.iter().any(|it| it.folder.is_some());
            let peer = session.peer.iter().map(|it| visible(&it.name));
            self.from.extend(peer);
        }
        new
    }

    /// Files that could only be saved now, because Punch ended before.
    pub fn add_late(&mut self, names: Vec<String>) -> bool {
        self.late |= !names.is_empty();
        let new = !names.is_empty();
        self.names.extend(names);
        new
    }

    /// The notification is gone, so somebody knows about these.
    pub fn told(&mut self) {
        let seen = std::mem::take(&mut self.seen);
        *self = Self {
            seen,
            ..Self::default()
        };
    }

    pub fn notice(&self) -> Notice {
        let mut from = self.from.iter();
        let mut text = match (from.next(), from.count()) {
            (Some(one), 0) => format!("From {one}. You allowed that."),
            (Some(one), more) => format!("From {one} and {more} more. You allowed that."),
            (None, _) => String::new(),
        };
        if self.late {
            text += match text.is_empty() {
                true => "Punch was closed before it could save this.",
                false => " Some came before Punch was closed.",
            };
        }
        Notice {
            title: match self.names.as_slice() {
                [one] => format!("{} arrived", visible(one)),
                all if self.folders => format!("{} files and folders arrived", all.len()),
                all => format!("{} files arrived", all.len()),
            },
            text,
            locked_title: "Files arrived".into(),
            locked_text: String::new(),
            percent: None,
            stop: String::new(),
            awake: false,
        }
    }
}

impl Sheet {
    /// For somebody who does not see the question. It can only be opened from
    /// there, and never answered.
    pub fn notice(&self) -> Notice {
        Notice {
            title: self.title.clone(),
            text: "Open Punch to answer. No answer means no.".into(),
            locked_title: "Punch asks you something".into(),
            locked_text: "Unlock to see it. No answer means no.".into(),
            percent: None,
            stop: String::new(),
            awake: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(kind: Kind, state: State) -> Session {
        Session {
            id: "1".into(),
            kind,
            peer: Some(Peer {
                id: "p".into(),
                name: "Studio PC".into(),
            }),
            state,
            connection: Some(ConnectionKind::Direct),
            files: vec![FileInfo::new("setup\u{202e}fdp.exe", 200, None)],
            progress: Some(Progress {
                done: 125,
                total: 200,
            }),
            saved: vec![],
            port: None,
            streams: 0,
            traffic: 0,
            can_relay: false,
            group: None,
            guest: None,
            words: vec![],
            unasked: false,
            paused: false,
            touches: false,
            types: false,
            end: None,
            since: chrono::Utc::now(),
            ended: None,
        }
    }

    fn notice(sessions: Vec<Session>) -> Option<Notice> {
        let overview = Overview {
            sessions,
            questions: vec![],
            picked: vec![],
            offered: None,
            online: false,
        };
        overview.notice()
    }

    #[test]
    fn a_locked_phone_shows_no_names() {
        let one = notice(vec![session(Kind::Receive, State::Running)]).unwrap();
        assert_eq!(one.title, "Receiving setup\u{fffd}fdp.exe");
        assert_eq!((one.text.as_str(), one.percent), ("62%, Direct", Some(62)));
        assert_eq!(one.locked_title, "Receiving files");
        assert_eq!(one.locked_text, "62%");
        assert_eq!(one.stop, "Cancel transfer");
        assert!(one.awake);
        let port = notice(vec![session(Kind::UsePort, State::Running)]).unwrap();
        assert_eq!(port.title, "Using a port of Studio PC");
        assert!(!format!("{}{}", port.locked_title, port.locked_text).contains("Studio"));
    }

    #[test]
    fn a_code_is_never_shown() {
        let code = "7421-K7M-Q2X".to_string();
        let kinds = [Kind::Send, Kind::SharePort, Kind::Chat, Kind::Pair];
        for kind in kinds {
            for state in [
                State::Code { code: code.clone() },
                State::Lost { code: code.clone() },
            ] {
                let one = session(kind, state);
                for all in [vec![one.clone()], vec![one.clone(), one]] {
                    let notice = notice(all).unwrap();
                    assert!(!notice.awake);
                    let shown = format!("{notice:?}");
                    assert!(!shown.contains("7421") && !shown.contains("K7M"), "{shown}");
                }
            }
        }
    }

    #[test]
    fn nothing_runs_when_everything_is_over() {
        assert_eq!(notice(vec![]), None);
        assert_eq!(notice(vec![session(Kind::Send, State::Done)]), None);
        let many = vec![
            session(Kind::Send, State::Running),
            session(Kind::Chat, State::Running),
            session(Kind::Receive, State::Done),
        ];
        let many = notice(many).unwrap();
        assert_eq!(many.title, "2 things are running");
        assert_eq!(many.text, "Sending files, Chat");
        assert_eq!(many.stop, "Stop all");
    }

    #[test]
    fn only_files_that_nobody_was_asked_about_are_told_afterwards() {
        let mut all = Arrivals::default();
        let mut one = session(Kind::Receive, State::Done);
        one.saved = vec!["a\u{202e}gpj.jpg".into()];
        assert!(!all.add(&one));
        one.unasked = true;
        one.state = State::Running;
        assert!(!all.add(&one));
        // Also if the other device left before the rest.
        one.state = State::Stopped;
        assert!(all.add(&one) && !all.add(&one));
        let notice = all.notice();
        assert_eq!(notice.title, "a\u{fffd}gpj.jpg arrived");
        assert_eq!(notice.text, "From Studio PC. You allowed that.");
        let locked = format!("{}{}", notice.locked_title, notice.locked_text);
        assert!(!locked.contains("Studio") && !locked.contains("gpj"));

        // Nothing arrived.
        (one.id, one.saved) = ("2".into(), vec![]);
        assert!(!all.add(&one));
        // The next one does not hide the first.
        (one.id, one.saved) = ("3".into(), vec!["b.jpg".into(), "c.jpg".into()]);
        one.peer.as_mut().unwrap().name = "Laptop".into();
        assert!(all.add(&one));
        let notice = all.notice();
        assert_eq!(notice.title, "3 files arrived");
        assert_eq!(notice.text, "From Laptop and 1 more. You allowed that.");

        all.told();
        assert!(!all.add(&one) && !all.add_late(vec![]));
        assert!(all.add_late(vec!["d.jpg".into()]));
        assert_eq!(all.notice().title, "d.jpg arrived");
        assert!(!all.notice().text.contains("allowed"));
    }
}
