//! Controlling a computer from a paired device: the keys for music and video, or
//! the pointer and the keyboard.
//!
//! This is the controlling side, and what both sides say. The other one is in
//! `controlled.rs`.

use super::reach::{while_allowed, Called, Caller, Request};
use super::terminal::End;
use super::unlock::UnlockKey;
use super::wire;
use crate::OperationContext;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;

const LONGEST_TEXT: usize = 1000;
/// Lines at once.
const LONGEST_SCROLL: i16 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
    Louder,
    Quieter,
    Mute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// Keys that write nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Enter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// One thing that a hand does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Media {
        key: MediaKey,
    },
    /// By this many pixels.
    Move {
        x: i16,
        y: i16,
    },
    /// By this many lines.
    Scroll {
        x: i16,
        y: i16,
    },
    Press {
        button: Button,
    },
    Release {
        button: Button,
    },
    Key {
        key: Key,
    },
    Type {
        text: String,
    },
}

impl Action {
    /// Whether it makes sense, and belongs to what was allowed.
    pub(super) fn is_possible(&self, pointer: bool) -> bool {
        match self {
            Self::Media { .. } => true,
            _ if !pointer => false,
            Self::Scroll { x, y } => [x, y]
                .iter()
                .all(|it| it.unsigned_abs() <= LONGEST_SCROLL.unsigned_abs()),
            Self::Type { text } => {
                text.len() <= LONGEST_TEXT && !text.chars().any(|it| it.is_control())
            }
            _ => true,
        }
    }
}

/// What the controlling side says.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum FromCaller {
    /// The other side only learns about a stream once it carries something.
    Begin,
    Act {
        action: Action,
    },
    Leave,
}

/// What the computer says meanwhile: whether it ignores everything for now,
/// because a person there has to answer something.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FromHost {
    pub paused: bool,
}

/// Control of another computer.
pub struct RemoteControl {
    called: Called,
    context: OperationContext,
}

impl Caller {
    /// Control a paired computer: its pointer and keyboard, which a person there
    /// has to approve, or only its keys for media. `key` proves that a person is
    /// here, and is needed for the pointer if this device was paired with one.
    pub async fn control(
        &self,
        name: &str,
        pointer: bool,
        key: Option<Arc<dyn UnlockKey>>,
    ) -> anyhow::Result<RemoteControl> {
        let mut called = self.call(name, Request::Control { pointer }).await?;
        match called.agreed(&self.context, key).await {
            Ok(()) => Ok(RemoteControl {
                called,
                context: self.context.clone(),
            }),
            Err(error) => {
                called.close().await;
                Err(error)
            }
        }
    }
}

impl RemoteControl {
    /// Do what comes from `actions` there, until that ends or the other side
    /// does. `paused` hears when the other side ignores it for now.
    pub async fn run(
        self,
        mut actions: mpsc::Receiver<Action>,
        paused: impl Fn(bool) + Send,
    ) -> anyhow::Result<End> {
        let Self { called, context } = self;
        let connection = called.connection.clone();
        let controlling = async {
            let (mut send, mut recv) = connection.open_bi().await?;
            wire::send(&mut send, &FromCaller::Begin).await?;
            let doing = async {
                while let Some(action) = actions.recv().await {
                    wire::send(&mut send, &FromCaller::Act { action }).await?;
                }
                wire::send(&mut send, &FromCaller::Leave).await?;
                send.finish()?;
                let _ = tokio::time::timeout(super::reach::GOODBYE_TIMEOUT, send.stopped()).await;
                anyhow::Ok(End::Left)
            };
            let hearing = async {
                loop {
                    paused(wire::recv::<FromHost>(&mut recv).await?.paused);
                }
            };
            tokio::select! {
                end = doing => end,
                end = hearing => end,
            }
        };
        let controlling = context.cancellable(controlling);
        let result = while_allowed(&called.pass, &connection, controlling).await;
        let result = result.or_else(|error| End::told_by(&connection).ok_or(error));
        connection.close(End::Left.code(), b"left");
        called.close().await;
        result
    }
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_actions(data: &[u8]) {
    if let Ok(FromCaller::Act { action }) = wire::parse(data) {
        for pointer in [false, true] {
            action.is_possible(pointer);
        }
    }
    let _ = wire::parse::<FromHost>(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_for_media_are_all_that_goes_without_the_pointer() {
        let media = Action::Media {
            key: MediaKey::PlayPause,
        };
        let typed = |text: &str| Action::Type { text: text.into() };
        let others = [
            Action::Move { x: 1, y: -1 },
            Action::Scroll { x: 0, y: 3 },
            Action::Press {
                button: Button::Left,
            },
            Action::Release {
                button: Button::Left,
            },
            Action::Key { key: Key::Enter },
            typed("a"),
        ];
        assert!(media.is_possible(false) && media.is_possible(true));
        for action in others {
            assert!(!action.is_possible(false), "{action:?}");
            assert!(action.is_possible(true), "{action:?}");
        }
        for action in [
            typed("a\nb"),
            typed("\u{1b}[A"),
            typed(&"a".repeat(LONGEST_TEXT + 1)),
            Action::Scroll { x: i16::MIN, y: 0 },
        ] {
            assert!(!action.is_possible(true), "{action:?}");
        }
    }

    #[test]
    fn only_what_is_known_is_understood() {
        let good = br#"{"say":"act","action":{"do":"move","x":3,"y":-4}}"#;
        let read = wire::parse::<FromCaller>(good).unwrap();
        let action = Action::Move { x: 3, y: -4 };
        assert_eq!(read, FromCaller::Act { action });
        for bad in [
            r#"{"say":"act","action":{"do":"move","x":40000,"y":0}}"#,
            r#"{"say":"act","action":{"do":"key","key":"power"}}"#,
            r#"{"say":"act","action":{"do":"move","x":1,"y":1,"z":1}}"#,
            r#"{"say":"act"}"#,
        ] {
            assert!(wire::parse::<FromCaller>(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
