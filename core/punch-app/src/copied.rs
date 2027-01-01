//! A clipboard that paired devices share. Both sides turned that on, and then
//! what somebody copies on one of them is there on the other.
//!
//! Nothing of it is listed or kept. Whoever watches the clipboard of the system
//! leaves out what is marked as secret, and what Punch itself put there.

use crate::{lock, App, Ask, Result};
use punch_core::devices::clipboard::{ClipboardRequest, Text};
use punch_core::devices::{reach::Caller, Permission};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::AbortHandle;

/// Whoever is away does not get it later: by then, something else is there.
const TIME: Duration = Duration::from_secs(20);
/// More than a person copies. So no device can keep others from using their own
/// clipboard.
const A_MINUTE: usize = 30;

/// Between two of them for the same device. Each is a connection of its own, and
/// the server takes only so many in a minute.
const PAUSE: Duration = Duration::from_secs(5);

struct Going {
    task: AbortHandle,
    start: Instant,
}

#[derive(Default)]
pub(crate) struct Copied {
    /// For each device, the text on its way there. Only the latest counts.
    going: Mutex<HashMap<String, Going>>,
    /// When each device sent something.
    came: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Copied {
    fn may_come(&self, device: &str, now: Instant) -> bool {
        let mut came = lock(&self.came);
        let times = came.entry(device.into()).or_default();
        while times
            .front()
            .is_some_and(|it| now.duration_since(*it) >= Duration::from_secs(60))
        {
            times.pop_front();
        }
        let may = times.len() < A_MINUTE;
        if may {
            times.push_back(now);
        }
        may
    }
}

impl App {
    /// Ask whether to share the clipboard with a device, both ways. Somebody has
    /// to say the same there.
    pub async fn ask_shared_clipboard(&self, device: &str) -> Result<bool> {
        let device = self.device(device).await?;
        let ask = Ask::SharedClipboard;
        if self.ask_here(Some(&device), ask).await?.is_none() {
            return Ok(false);
        }
        let devices = self.devices().await?;
        devices.allow(&device.id, Permission::Clipboard).await?;
        devices.allow_unasked_text(&device.id).await?;
        Ok(true)
    }

    /// Both ways, and at once. Text that somebody sends can still be accepted.
    pub async fn stop_sharing_clipboard(&self, device: &str) -> Result<()> {
        self.stop_copied(device);
        Ok(self.devices().await?.deny_unasked_text(device).await?)
    }

    /// Nothing that is on its way gets there any more.
    pub(crate) fn stop_copied(&self, device: &str) {
        if let Some(going) = lock(&self.0.copied.going).remove(device) {
            going.task.abort();
        }
    }

    /// The devices that get what is copied here. The one switch is for both ways.
    async fn clipboard_devices(&self) -> Vec<String> {
        let all = self.list_devices().await.unwrap_or_default();
        let shared = all.into_iter().filter(|it| it.unasked_text);
        shared.map(|it| it.id).collect()
    }

    /// Whether anybody gets what is copied here. If not, nobody has to look.
    pub async fn shares_clipboard(&self) -> bool {
        !self.clipboard_devices().await.is_empty()
    }

    /// Somebody copied this here. **Not for pages**, and not for what is marked
    /// as secret.
    pub async fn copied(&self, text: String) {
        // Too long, or nothing that can be sent. Nobody asked for it, so nobody
        // has to know.
        let Ok(text) = Text::new(text) else { return };
        let text = Arc::new(text);
        for device in self.clipboard_devices().await {
            let mut going = lock(&self.0.copied.going);
            let now = Instant::now();
            let mut start = now;
            if let Some(before) = going.get(&device) {
                before.task.abort();
                start = start.max(before.start + PAUSE);
            }
            let (app, to, text) = (self.clone(), device.clone(), Arc::clone(&text));
            let task = tokio::spawn(async move {
                tokio::time::sleep(start - now).await;
                match tokio::time::timeout(TIME, app.share(&to, &text)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => tracing::debug!("the clipboard was not shared: {error:#}"),
                    Err(_) => tracing::debug!("the clipboard was not shared in time"),
                }
            });
            let task = task.abort_handle();
            going.insert(device, Going { task, start });
        }
    }

    async fn share(&self, device: &str, text: &Text) -> anyhow::Result<()> {
        // It may have been turned off while this waited.
        if !self.device(device).await?.unasked_text {
            return Ok(());
        }
        let caller = Caller {
            server: self.settings().server,
            devices: self.devices().await?,
            context: self.context(),
        };
        caller.share_copied(device, text).await
    }

    pub(crate) async fn take_copied(&self, mut request: ClipboardRequest) {
        let Some(put) = self.0.options.clipboard.clone() else {
            return request.turn_away().await;
        };
        let device = request.device().id;
        if !self.0.copied.may_come(&device, Instant::now()) || !request.needs_no_answer().await {
            return request.turn_away().await;
        }
        let taking = request.accept(|text| crate::work::put(put, text), &self.context());
        if let Err(error) = taking.await {
            tracing::debug!("copied text did not arrive: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_loses_the_clipboard_to_a_device_that_sends_without_end() {
        let copied = Copied::default();
        let now = Instant::now();
        assert!((0..A_MINUTE).all(|_| copied.may_come("a", now)));
        assert!(!copied.may_come("a", now));
        assert!(copied.may_come("b", now));
        assert!(copied.may_come("a", now + Duration::from_secs(60)));
    }
}
