//! Notifications of a phone on a computer. A person on each side turned that on:
//! the phone sends them only to devices that were chosen there, and the computer
//! only shows those of devices with the permission. Nobody is asked each time,
//! so none of it may look like something else or lead to more.

use super::reach::{Asked, Caller, Reply, Request, UNEXPECTED};
use super::{wire, DeviceInfo};
use crate::OperationContext;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use zeroize::Zeroizing;

/// In one call.
pub const MOST: usize = 20;
pub(super) const MAX_BYTES: u32 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// It can be private, so it has no `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notification {
    app: String,
    title: String,
    text: String,
}

impl Notification {
    /// Nothing if there is nothing to read.
    pub fn new(app: &str, title: &str, text: &str) -> Option<Self> {
        let it = Self {
            app: clean(app, 40),
            title: clean(title, 100),
            text: clean(text, 400),
        };
        (!it.title.is_empty() || !it.text.is_empty()).then_some(it)
    }

    /// The app that showed it there.
    pub fn app(&self) -> &str {
        &self.app
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whoever sent it did the same as [`Self::new`].
    fn is_clean(&self) -> bool {
        Self::new(&self.app, &self.title, &self.text).as_ref() == Some(self)
    }
}

/// One line, without anything that changes the direction or cannot be seen. What
/// joins or separates letters stays: some languages and emoji need it.
fn clean(text: &str, most: usize) -> String {
    let joins = |it: char| matches!(it, '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}');
    let seen = text
        .chars()
        .map(|it| if it.is_whitespace() { ' ' } else { it })
        // The last two are no characters, and Windows cannot show them.
        .filter(|it| !matches!(it, '\u{fffe}' | '\u{ffff}'))
        .filter(|it| joins(*it) || !(it.is_control() || crate::safety::is_hidden(*it)));
    let mut line = String::new();
    let mut count = 0;
    for it in seen {
        if it == ' ' && (line.is_empty() || line.ends_with(' ')) {
            continue;
        }
        if count == most {
            break;
        }
        line.push(it);
        count += 1;
    }
    line.truncate(line.trim_end().len());
    line
}

fn read(bytes: &[u8]) -> anyhow::Result<Vec<Notification>> {
    // The message of the parser could repeat some of it.
    let all: Vec<Notification> =
        serde_json::from_slice(bytes).map_err(|_| anyhow::anyhow!(UNEXPECTED))?;
    let fits = (1..=MOST).contains(&all.len()) && all.iter().all(Notification::is_clean);
    anyhow::ensure!(fits, UNEXPECTED);
    Ok(all)
}

/// A paired device wants to show its notifications here.
pub struct NotifyRequest {
    pub(super) asked: Asked,
    pub(super) bytes: u32,
}

impl NotifyRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    /// This device cannot, or there were too many.
    pub async fn turn_away(self) {
        self.asked.say(Reply::Declined).await;
    }

    /// Fetch them and hand them to `show`, if the device still may do that.
    pub async fn accept<F, R>(self, show: F, context: &OperationContext) -> anyhow::Result<()>
    where
        F: FnOnce(Vec<Notification>) -> R,
        R: std::future::Future<Output = anyhow::Result<()>>,
    {
        let bytes = self.bytes as usize;
        let mut session = self.asked.let_in().await?;
        let (pass, connection) = (session.pass(), session.connection.clone());
        let ending = session.context.clone();
        let work = async {
            // One byte more than agreed is an error, not cut off.
            let all = Zeroizing::new(session.recv.read_to_end(bytes).await?);
            show(read(&all)?).await
        };
        let work = async {
            tokio::time::timeout(TIMEOUT, work)
                .await
                .context("the notifications did not arrive in time")?
        };
        let work = context.cancellable(ending.cancellable(work));
        let result = super::reach::while_allowed(&pass, &connection, work).await;
        match &result {
            Ok(()) => session.answer(Reply::Received).await,
            Err(_) => session.close().await,
        }
        result
    }
}

impl Caller {
    /// Show these there. Nothing leaves this device unless somebody chose that
    /// device here, and the other side only gets them once it agreed.
    pub async fn notify(&self, name: &str, all: &[Notification]) -> anyhow::Result<()> {
        let sent = Zeroizing::new(serde_json::to_vec(all)?);
        let bytes = u32::try_from(sent.len()).unwrap_or(u32::MAX);
        anyhow::ensure!(
            (1..=MOST).contains(&all.len()) && bytes <= MAX_BYTES,
            "too many notifications at once"
        );
        let mut called = self.call(name, Request::Notify { bytes }).await?;
        let sending = async {
            called.accepted(&self.context).await?;
            let sending = async {
                called.send.write_all(&sent).await?;
                called.send.finish()?;
                match wire::recv(&mut called.recv).await? {
                    Reply::Received => Ok(()),
                    _ => anyhow::bail!(UNEXPECTED),
                }
            };
            let sending = async {
                tokio::time::timeout(TIMEOUT, sending)
                    .await
                    .context("the other device did not take the notifications in time")?
            };
            let sending = self.context.cancellable(sending);
            super::reach::while_allowed(&called.pass, &called.connection, sending).await
        }
        .await;
        called.close().await;
        sending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_hides_in_a_notification() {
        let it = Notification::new(
            "Chat\0",
            " Anna\n\u{202e}gpj\u{ffff} ",
            "a\u{1b}[2J\tb\r\n\nc",
        )
        .unwrap();
        assert_eq!(
            (it.app(), it.title(), it.text()),
            ("Chat", "Anna gpj", "a[2J b c")
        );
        assert!(Notification::new("Chat", "\u{202e}\n", " ").is_none());
        let long = Notification::new(&"a".repeat(99), &"b ".repeat(99), &"c".repeat(999)).unwrap();
        assert_eq!(long.app().len() + long.text().len(), 440);
        assert!(long.is_clean() && !long.title().ends_with(' '));
        // Hindi, and a family
        let text = "\u{915}\u{94d}\u{200d}\u{937} \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(Notification::new("", "", text).unwrap().text(), text);
    }

    #[test]
    fn only_clean_ones_are_taken() {
        let one = |text: &str| format!(r#"{{"app":"a","title":"b","text":"{text}"}}"#);
        assert!(read(format!("[{}]", one("c")).as_bytes()).is_ok());
        for bad in [
            "[]".to_string(),
            one("c"),
            format!("[{}]", one("c\u{202e}")),
            format!("[{}]", one(&"c".repeat(401))),
            format!("[{}]", vec![one("c"); MOST + 1].join(",")),
            r#"[{"app":"a","title":"b","text":"c","more":1}]"#.to_string(),
            r#"[{"app":"a","title":"","text":""}]"#.to_string(),
        ] {
            assert!(read(bad.as_bytes()).is_err(), "{bad}");
        }
        // As many and as long as possible still fit.
        let wide = "\u{1f468}".repeat(400);
        let most = vec![Notification::new(&wide, &wide, &wide).unwrap(); MOST];
        assert!(serde_json::to_vec(&most).unwrap().len() <= MAX_BYTES as usize);
    }
}
