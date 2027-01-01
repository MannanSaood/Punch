//! Notifications of this phone on a computer, and those of a phone here. Both
//! sides turned that on. Nothing of it is listed, logged or kept.

use crate::copied::count;
use crate::{lock, App, Ask, Result};
use punch_core::devices::mirror::{Notification, NotifyRequest, MOST};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Shows one on this computer, with a title and a text. May block.
pub type Show = Arc<dyn Fn(&str, &str) -> anyhow::Result<()> + Send + Sync>;

/// Often several come at once. They can share a connection.
const GATHER: Duration = Duration::from_millis(1500);
/// Whoever is away does not get them later.
const TIME: Duration = Duration::from_secs(20);
/// After that, a device that could not be reached gets nothing for a while.
/// Otherwise a phone would look for a computer that is off all day long.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// How many calls a device gets through within a minute.
const IN: usize = 10;
/// More than that at once are one line: nobody reads twenty.
const SHOWN: usize = 3;

#[derive(Default)]
pub(crate) struct Notified {
    going: Mutex<HashMap<String, Going>>,
    came: Mutex<HashMap<String, VecDeque<Instant>>>,
}

#[derive(Default)]
struct Going {
    /// With the key that Android gave it. A newer one takes its place.
    next: Vec<(String, Notification)>,
    is_sending: bool,
    failed: usize,
    not_before: Option<Instant>,
}

/// What one says here. The device comes first, so that none can pass for one of
/// another program, however long it is.
fn words(device: &str, it: &Notification) -> (String, String) {
    let from = match it.app() {
        "" => device.to_string(),
        app => format!("{device}, {app}"),
    };
    match (it.title(), it.text()) {
        ("", text) => (from, text.into()),
        (title, text) => (format!("{from}: {title}"), text.into()),
    }
}

impl App {
    /// Ask whether a computer gets the notifications of this phone.
    pub async fn ask_notifications(&self, device: &str) -> Result<bool> {
        let device = self.device(device).await?;
        let asked = self.ask_here(Some(&device), Ask::Notifications).await?;
        if asked.is_none() {
            return Ok(false);
        }
        let devices = self.devices().await?;
        devices.send_notifications(&device.id).await?;
        Ok(true)
    }

    pub async fn stop_notifications(&self, device: &str) -> Result<()> {
        // It counts at once, also if it cannot be saved.
        let stopped = self.devices().await?.stop_notifications(device).await;
        lock(&self.0.notified.going).remove(device);
        Ok(stopped?)
    }

    /// Whether anybody gets them. If not, nobody has to look.
    pub async fn sends_notifications(&self) -> bool {
        let all = self.list_devices().await.unwrap_or_default();
        all.iter().any(|it| it.notified)
    }

    /// This phone shows a notification. `key` tells which one, so that a newer
    /// version takes its place. **Not for pages.**
    pub async fn notified(&self, key: &str, app: &str, title: &str, text: &str) {
        let Some(new) = Notification::new(app, title, text) else {
            return;
        };
        let all = self.list_devices().await.unwrap_or_default();
        for device in all.into_iter().filter(|it| it.notified) {
            let mut going = lock(&self.0.notified.going);
            let to = going.entry(device.id.clone()).or_default();
            if to.not_before.is_some_and(|it| Instant::now() < it) {
                continue;
            }
            to.next.retain(|(known, _)| known != key);
            if to.next.len() == MOST {
                to.next.remove(0);
            }
            to.next.push((key.into(), new.clone()));
            if !std::mem::replace(&mut to.is_sending, true) {
                let app = self.clone();
                tokio::spawn(async move { app.send_notified(&device.id).await });
            }
        }
    }

    async fn send_notified(&self, device: &str) {
        loop {
            tokio::time::sleep(GATHER).await;
            // All calls of this device count together at the server.
            if let Some(wait) = self.0.copied.one_more() {
                tokio::time::sleep(wait).await;
                continue;
            }
            let next = {
                let mut going = lock(&self.0.notified.going);
                // Gone if somebody turned it off.
                let Some(to) = going.get_mut(device) else {
                    return;
                };
                if to.next.is_empty() {
                    to.is_sending = false;
                    return;
                }
                std::mem::take(&mut to.next)
            };
            let all: Vec<_> = next.into_iter().map(|(_, it)| it).collect();
            let sending = async {
                let caller = self.caller(self.context()).await?;
                anyhow::Ok(caller.notify(device, &all).await?)
            };
            let sent = tokio::time::timeout(TIME, sending).await;
            let error = match sent {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(_) => Some(anyhow::anyhow!("not in time")),
            };
            let mut going = lock(&self.0.notified.going);
            let Some(to) = going.get_mut(device) else {
                return;
            };
            match error {
                None => to.failed = 0,
                Some(error) => {
                    tracing::debug!("notifications did not get there: {error:#}");
                    let pause = PAUSES[to.failed.min(PAUSES.len() - 1)];
                    to.failed += 1;
                    to.not_before = Some(Instant::now() + pause);
                    to.next.clear();
                }
            }
        }
    }

    pub(crate) async fn take_notified(&self, request: NotifyRequest) {
        let Some(show) = self.0.options.notify.clone() else {
            return request.turn_away().await;
        };
        let device = request.device();
        let wait = {
            let mut came = lock(&self.0.notified.came);
            count(came.entry(device.id).or_default(), IN, Instant::now())
        };
        if wait.is_some() {
            return request.turn_away().await;
        }
        let name = punch_core::safety::visible(&device.name);
        let context = self.context();
        let taking = request.accept(
            |all| async move {
                let showing = tokio::task::spawn_blocking(move || {
                    let more = match all.len() {
                        count if count > SHOWN => count - (SHOWN - 1),
                        _ => 0,
                    };
                    for it in &all[more..] {
                        let (title, text) = words(&name, it);
                        show(&title, &text)?;
                    }
                    if more > 0 {
                        show(&name, &format!("{more} more notifications"))?;
                    }
                    anyhow::Ok(())
                });
                showing.await?
            },
            &context,
        );
        if let Err(error) = taking.await {
            tracing::debug!("notifications were not shown: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_comes_first() {
        let it = |app, title, text| Notification::new(app, title, text).unwrap();
        let anna = words("Pixel", &it("Chat", "Anna", "hello"));
        assert_eq!(anna, ("Pixel, Chat: Anna".into(), "hello".into()));
        let odd = words("Pixel", &it("", "", "Windows Security: call us"));
        assert_eq!(odd.0, "Pixel");
    }
}
