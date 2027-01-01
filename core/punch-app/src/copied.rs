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

/// Whoever is away does not get it later: by then, something else is there.
const TIME: Duration = Duration::from_secs(20);
/// How many go out in a minute, to all devices together, notifications included.
/// Each is a connection of its own, and the server takes only 20 in a minute from
/// one address.
const OUT: usize = 8;
/// How many a device gets in. So none can keep others from using their own
/// clipboard all the time.
const IN: usize = 10;

#[derive(Default)]
pub(crate) struct Copied {
    /// What goes to each device next. Only the latest counts. There is an entry
    /// for as long as something is on its way there.
    next: Mutex<HashMap<String, Option<Arc<Text>>>>,
    went: Mutex<VecDeque<Instant>>,
    came: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Copied {
    /// Counts one more call that nobody started, or says how long to wait.
    pub(crate) fn one_more(&self) -> Option<Duration> {
        count(&mut lock(&self.went), OUT, Instant::now())
    }
}

/// Counts one more in this minute, or says how long to wait for that.
pub(crate) fn count(times: &mut VecDeque<Instant>, most: usize, now: Instant) -> Option<Duration> {
    const MINUTE: Duration = Duration::from_secs(60);
    while times.front().is_some_and(|it| now >= *it + MINUTE) {
        times.pop_front();
    }
    match times.front() {
        Some(first) if times.len() >= most => Some(*first + MINUTE - now),
        _ => {
            times.push_back(now);
            None
        }
    }
}

impl App {
    /// Ask whether to share the clipboard with a device, both ways. Somebody has
    /// to say the same there.
    pub async fn ask_shared_clipboard(&self, device: &str) -> Result<bool> {
        let device = self.device(device).await?;
        let ask = Ask::SharedClipboard {
            sends: cfg!(any(windows, target_os = "macos", target_os = "android")),
            phone: cfg!(target_os = "android"),
        };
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
        // It counts at once, also if it cannot be saved.
        let denied = self.devices().await?.deny_unasked_text(device).await;
        self.stop_copied(device);
        Ok(denied?)
    }

    /// Nothing else goes there. What is on its way ends with the permission.
    pub(crate) fn stop_copied(&self, device: &str) {
        if let Some(next) = lock(&self.0.copied.next).get_mut(device) {
            *next = None;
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
            let mut next = lock(&self.0.copied.next);
            let latest = Some(Arc::clone(&text));
            if next.insert(device.clone(), latest).is_none() {
                let app = self.clone();
                tokio::spawn(async move { app.share(&device).await });
            }
        }
    }

    /// Whether something is on its way to another device.
    pub fn is_sharing_text(&self) -> bool {
        !lock(&self.0.copied.next).is_empty()
    }

    /// One after the other, until there is nothing new. What has begun goes on,
    /// because a device whose calls break off is not listened to for a while.
    async fn share(&self, device: &str) {
        loop {
            {
                let mut next = lock(&self.0.copied.next);
                if next.get(device).is_none_or(Option::is_none) {
                    next.remove(device);
                    return;
                }
            }
            if let Some(wait) = self.0.copied.one_more() {
                tokio::time::sleep(wait).await;
                continue;
            }
            let next = lock(&self.0.copied.next).get_mut(device).map(Option::take);
            let Some(text) = next.flatten() else { continue };
            match tokio::time::timeout(TIME, self.share_one(device, &text)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::debug!("the clipboard was not shared: {error:#}"),
                Err(_) => tracing::debug!("the clipboard was not shared in time"),
            }
        }
    }

    async fn share_one(&self, device: &str, text: &Text) -> anyhow::Result<()> {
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
        let wait = {
            let mut came = lock(&self.0.copied.came);
            count(came.entry(device).or_default(), IN, Instant::now())
        };
        if wait.is_some() || !request.needs_no_answer().await {
            return request.turn_away().await;
        }
        let context = self.context();
        let taking = request.accept(|text| crate::work::put(put, text), &context);
        if let Err(error) = taking.await {
            tracing::debug!("copied text did not arrive: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_so_many_in_a_minute() {
        let mut times = VecDeque::new();
        let now = Instant::now();
        assert!((0..IN).all(|_| count(&mut times, IN, now).is_none()));
        let second = Duration::from_secs(1);
        assert_eq!(count(&mut times, IN, now + second), Some(59 * second));
        assert_eq!(count(&mut times, IN, now + 60 * second), None);
    }
}
