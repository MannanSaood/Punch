//! Text from the clipboard of one paired device for that of another. A person
//! sends it, and a person takes it, each time, unless people on both sides said
//! that the two share what is copied. It is not logged anywhere.

use super::reach::{Asked, Caller, Reply, Request, UNEXPECTED};
use super::{wire, DeviceInfo, Need};
use crate::OperationContext;
use anyhow::Context;
use std::future::Future;
use std::time::Duration;
use zeroize::Zeroizing;

/// Android takes less than 1 MB for all that an app hands to the system at once.
pub const MAX_TEXT: usize = 512 * 1024;
/// For all of it to arrive and be taken, also through a slow relay.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Text that may be sent and pasted. It is wiped from memory, and has no
/// `Debug`, so that it cannot end up in a log.
#[derive(Clone)]
pub struct Text(Zeroizing<String>);

impl Text {
    /// Take what is on the clipboard here. Control characters are left out:
    /// office programs add some, and terminals could take them as commands.
    pub fn new(copied: String) -> anyhow::Result<Self> {
        let copied = Zeroizing::new(copied);
        anyhow::ensure!(copied.len() <= MAX_TEXT, TOO_LONG);
        // Never longer than before, so no copy of it is left behind by growing.
        let mut text = Zeroizing::new(String::with_capacity(copied.len()));
        for (index, character) in copied.char_indices() {
            match character {
                '\r' if !copied[index + 1..].starts_with('\n') => text.push('\n'),
                it if is_command(it) => {}
                it => text.push(it),
            }
        }
        anyhow::ensure!(!text.is_empty(), "there is no text on the clipboard");
        Ok(Self(text))
    }

    /// What another device sent has to be clean already.
    fn received(bytes: Zeroizing<Vec<u8>>, offered: &About) -> anyhow::Result<Self> {
        let text = std::str::from_utf8(&bytes).ok().context(UNEXPECTED)?;
        let text = Self(Zeroizing::new(text.to_string()));
        anyhow::ensure!(!text.0.chars().any(is_command), UNEXPECTED);
        // Alone, it is also a line, which nobody would have counted.
        let returns = text.0.matches('\r').count();
        anyhow::ensure!(returns == text.0.matches("\r\n").count(), UNEXPECTED);
        // The person agreed to exactly this.
        anyhow::ensure!(text.about() == *offered, UNEXPECTED);
        Ok(text)
    }

    pub fn about(&self) -> About {
        About {
            bytes: self.0.len() as u32,
            lines: self.0.lines().count() as u32,
            hidden: self.0.chars().any(is_unseen),
        }
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

const TOO_LONG: &str =
    "this text is too long for the clipboard of another device (512 KB); send it \
                        as a file";

fn is_command(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
}

fn is_unseen(character: char) -> bool {
    !character.is_control() && crate::safety::is_hidden(character)
}

/// What a person gets to know before taking it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About {
    pub bytes: u32,
    pub lines: u32,
    /// It has characters that cannot be seen or that change the direction. Some
    /// languages and emoji need them, but they can also hide what is pasted.
    pub hidden: bool,
}

impl About {
    pub(super) fn is_possible(&self) -> bool {
        (1..=MAX_TEXT as u32).contains(&self.bytes) && (1..=self.bytes).contains(&self.lines)
    }
}

/// A paired device wants to put text on the clipboard here.
pub struct ClipboardRequest {
    pub(super) asked: Asked,
    pub(super) about: About,
    pub(super) copied: bool,
    /// Nobody is asked.
    pub(super) unasked: bool,
}

impl ClipboardRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    pub fn about(&self) -> About {
        self.about
    }

    /// Nobody sent it. It is here because it was copied there, and must not
    /// lead to a question.
    pub fn is_copied(&self) -> bool {
        self.copied
    }

    /// Whether this device may put it on the clipboard without anybody being
    /// asked. If so, the session ends when that is turned off.
    pub async fn needs_no_answer(&mut self) -> bool {
        self.unasked = self.asked.session.also_needs(&[Need::UnaskedText]).await;
        self.unasked
    }

    pub async fn gone(&self) {
        self.asked.gone().await;
    }

    pub async fn decline(self) {
        self.asked.decline().await;
    }

    /// This device has no clipboard, and nobody was asked.
    pub async fn turn_away(self) {
        match self.copied {
            true => self.asked.no().await,
            false => self.asked.turn_away().await,
        }
    }

    /// Fetch the text and hand it to `take`. The other device only hears that it
    /// arrived if that worked.
    pub async fn accept<F, R>(self, take: F, context: &OperationContext) -> anyhow::Result<()>
    where
        F: FnOnce(Text) -> R,
        R: Future<Output = anyhow::Result<()>>,
    {
        let about = self.about;
        let mut session = match self.unasked {
            true => self.asked.let_in().await?,
            false => self.asked.accept().await?,
        };
        let (pass, connection) = (session.pass(), session.connection.clone());
        let ending = session.context.clone();
        let work = async {
            // One byte more than agreed is an error, not cut off.
            let bytes = session.recv.read_to_end(about.bytes as usize).await?;
            take(Text::received(Zeroizing::new(bytes), &about)?).await
        };
        let work = async {
            tokio::time::timeout(TIMEOUT, work)
                .await
                .context("the text did not arrive in time")?
        };
        let work = context.cancellable(ending.cancellable(work));
        let result = super::reach::while_allowed(&pass, &connection, work).await;
        if result.is_ok() {
            // The text is there now, whatever the other device does.
            let telling = async {
                wire::send(&mut session.send, &Reply::Received).await?;
                session.send.finish()?;
                let _ = session.send.stopped().await;
                anyhow::Ok(())
            };
            let _ = tokio::time::timeout(Duration::from_secs(5), telling).await;
        }
        session.close().await;
        result
    }
}

impl Caller {
    /// Offer text for the clipboard there, and send it once the person says yes.
    pub async fn send_text(&self, name: &str, text: &Text) -> anyhow::Result<()> {
        self.send_clipboard(name, text, false).await
    }

    /// The same for text that was copied here and that nobody sent. It only gets
    /// there if somebody there allowed exactly that before, and asks nobody.
    pub async fn share_copied(&self, name: &str, text: &Text) -> anyhow::Result<()> {
        self.send_clipboard(name, text, true).await
    }

    async fn send_clipboard(&self, name: &str, text: &Text, copied: bool) -> anyhow::Result<()> {
        let About {
            bytes,
            lines,
            hidden,
        } = text.about();
        let request = Request::Clipboard {
            bytes,
            lines,
            hidden,
            copied,
        };
        let mut called = self.call(name, request).await?;
        let sent = async {
            called.accepted(&self.context).await?;
            let sending = async {
                called.send.write_all(text.reveal().as_bytes()).await?;
                called.send.finish()?;
                match wire::recv(&mut called.recv).await? {
                    Reply::Received => Ok(()),
                    _ => anyhow::bail!(UNEXPECTED),
                }
            };
            let sending = async {
                tokio::time::timeout(TIMEOUT, sending)
                    .await
                    .context("the other device did not take the text in time")?
            };
            let sending = self.context.cancellable(sending);
            super::reach::while_allowed(&called.pass, &called.connection, sending).await
        }
        .await;
        called.close().await;
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_a_terminal_obeys_gets_through() {
        let text = Text::new("a\u{1b}[201~b\u{9b}\u{b}\r\n\tc\u{7f}\0".into()).unwrap();
        assert_eq!(text.reveal(), "a[201~b\r\n\tc");
        assert_eq!(text.about().lines, 2);
        assert_eq!(
            Text::new("a\rb\r\r\n".into()).unwrap().reveal(),
            "a\nb\n\r\n"
        );
        assert!(Text::new("\u{1b}\0".into()).is_err());
        assert!(Text::new(String::new()).is_err());
        assert!(Text::new("a".repeat(MAX_TEXT + 1)).is_err());

        let about = |bytes, lines| About {
            bytes,
            lines,
            hidden: false,
        };
        let received = |text: &str, about| {
            Text::received(Zeroizing::new(text.as_bytes().to_vec()), &about).is_ok()
        };
        assert!(received("ls\n", about(3, 1)));
        assert!(!received("ls\nrm", about(5, 1)), "more lines than it said");
        assert!(!received("ls", about(3, 1)), "less text than it said");
        assert!(!received("a\u{1b}", about(2, 1)));
        assert!(!received("ls\rrm", about(5, 1)));
        assert!(Text::received(Zeroizing::new(vec![0xff]), &about(1, 1)).is_err());
        let turned = Text::new("abc\u{202e}def".into()).unwrap();
        assert!(turned.about().hidden);
        assert!(!received(turned.reveal(), about(9, 1)), "nobody was told");
        assert!(about(1, 1).is_possible());
        for (bytes, lines) in [(0, 0), (0, 1), (3, 0), (3, 4), (MAX_TEXT as u32 + 1, 1)] {
            assert!(!about(bytes, lines).is_possible());
        }
    }
}
