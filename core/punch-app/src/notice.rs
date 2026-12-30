//! The words of the notifications of the Android app, which has to show one as
//! long as something runs while nobody looks at it. A code is never in there.
//! What a locked phone shows says neither names of files nor of devices.

use crate::model::*;
use crate::Sheet;
use punch_core::safety::visible;
use punch_core::ConnectionKind;
use serde::Serialize;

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
        Kind::Pair => ("Pairing".into(), "Pairing"),
        Kind::SendClipboard => (with("Sending text", "to"), "Sending text"),
        Kind::ReceiveClipboard => (with("Text", "from"), "Receiving text"),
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

impl Session {
    /// Files that are here now although nobody was asked, so somebody has to be
    /// told.
    pub fn arrived(&self) -> Option<Notice> {
        // Also if only some of them came.
        if !self.unasked || !self.state.is_over() || self.saved.is_empty() {
            return None;
        }
        let peer = self.peer.as_ref()?;
        Some(Notice {
            title: match (self.files.as_slice(), self.saved.len()) {
                ([one], _) => format!("{} arrived", visible(&one.name)),
                (_, 1) => "1 file arrived".into(),
                (_, all) => format!("{all} files arrived"),
            },
            text: format!("From {}. You allowed that.", visible(&peer.name)),
            locked_title: "Files arrived".into(),
            locked_text: String::new(),
            percent: None,
            stop: String::new(),
            awake: false,
        })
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
            unasked: false,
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
        let asked = session(Kind::Receive, State::Done);
        assert_eq!(asked.arrived(), None);
        let mut unasked = asked.clone();
        unasked.unasked = true;
        assert_eq!(unasked.arrived(), None, "nothing came");
        unasked.saved = vec!["a.png".into()];
        let notice = unasked.arrived().unwrap();
        assert!(notice.title.ends_with(" arrived") && !notice.title.contains('\u{202e}'));
        assert!(notice.text.contains("Studio PC") && notice.stop.is_empty());
        assert!(!format!("{}{}", notice.locked_title, notice.locked_text).contains("Studio"));
        // The other device left before the rest came.
        unasked.state = State::Stopped;
        assert!(unasked.arrived().is_some());
        unasked.state = State::Running;
        assert_eq!(unasked.arrived(), None);
    }
}
