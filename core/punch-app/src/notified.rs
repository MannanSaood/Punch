//! Notifications of this phone on a computer, and those of a phone here. Both
//! sides turned that on. Nothing of it is listed, logged or kept.

use crate::{lock, App, Ask, Code, Error, Result};
use punch_core::devices::mirror::{Notification, NotifyRequest, MOST};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Shows one on this computer, with a title and a text. May block.
pub type Show = Arc<dyn Fn(&str, &str) -> anyhow::Result<()> + Send + Sync>;

/// Often several come at once. They can share a connection.
const GATHER: Duration = Duration::from_millis(1500);
/// Whoever is away does not get them later.
const TIME: Duration = Duration::from_secs(20);
/// Nor is one sent that waited so long, for example while the phone slept.
const LATE: Duration = Duration::from_secs(30);
/// A phone stays awake that long at most, unless there is more to send. It is
/// longer than any wait here.
const AWAKE: Duration = Duration::from_secs(70);
/// After that, a device that could not be reached gets nothing for a while.
/// Otherwise a phone would look for a computer that is off all day long.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// More than that at once are one line: nobody reads twenty.
const SHOWN: usize = 3;

#[derive(Default)]
pub(crate) struct Notified {
    going: Mutex<HashMap<String, Going>>,
    /// To how many devices something is on its way.
    awake: Mutex<usize>,
}

struct Waiting {
    /// From Android. A newer one with the same takes its place.
    key: String,
    since: SystemTime,
    it: Notification,
}

#[derive(Default)]
struct Going {
    next: Vec<Waiting>,
    is_sending: bool,
    failed: usize,
    pause: Option<(SystemTime, Duration)>,
}

/// By the clock of the system, which goes on while a phone sleeps. If somebody
/// sets it back, nothing is so short ago.
fn is_within(since: SystemTime, time: Duration, now: SystemTime) -> bool {
    now.duration_since(since).is_ok_and(|it| it < time)
}

impl Going {
    fn is_paused(&self, now: SystemTime) -> bool {
        self.pause
            .is_some_and(|(since, time)| is_within(since, time, now))
    }

    fn add(&mut self, key: &str, it: Notification, now: SystemTime) {
        self.next.retain(|known| known.key != key);
        if self.next.len() == MOST {
            self.next.remove(0);
        }
        self.next.push(Waiting {
            key: key.into(),
            since: now,
            it,
        });
    }

    /// Whether any of them are not too old. Otherwise this is the end.
    fn goes_on(&mut self, now: SystemTime) -> bool {
        self.next.retain(|it| is_within(it.since, LATE, now));
        self.is_sending = !self.next.is_empty();
        self.is_sending
    }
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
        if self.0.options.basic {
            let message = "this version of Punch cannot read notifications";
            return Err(Error::new(Code::Other, message));
        }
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
    pub async fn sends_notifications(&self) -> Result<bool> {
        Ok(self.list_devices().await?.iter().any(|it| it.notified))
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
            let now = SystemTime::now();
            if to.is_paused(now) {
                continue;
            }
            to.add(key, new.clone(), now);
            if !std::mem::replace(&mut to.is_sending, true) {
                let app = self.clone();
                tokio::spawn(async move {
                    app.stay_awake(|all| all + 1).await;
                    app.send_notified(&device.id).await;
                    app.stay_awake(|all| all - 1).await;
                });
            }
        }
    }

    /// For as long as something is on its way to a device. Each call starts the
    /// time again.
    async fn stay_awake(&self, change: fn(usize) -> usize) {
        let Some(awake) = self.0.options.awake.clone() else {
            return;
        };
        let app = self.clone();
        let done = tokio::task::spawn_blocking(move || {
            let mut all = lock(&app.0.notified.awake);
            *all = change(*all);
            awake(if *all > 0 { AWAKE } else { Duration::ZERO });
        });
        let _ = done.await;
    }

    /// Gone if somebody turned it off.
    fn goes_on(&self, device: &str) -> bool {
        let mut going = lock(&self.0.notified.going);
        let to = going.get_mut(device);
        to.is_some_and(|it| it.goes_on(SystemTime::now()))
    }

    async fn send_notified(&self, device: &str) {
        loop {
            tokio::time::sleep(GATHER).await;
            if !self.goes_on(device) {
                return;
            }
            self.stay_awake(|all| all).await;
            // All calls of this device count together at the server.
            if let Some(wait) = self.0.copied.one_more() {
                tokio::time::sleep(wait).await;
                continue;
            }
            let next = {
                let mut going = lock(&self.0.notified.going);
                let Some(to) = going.get_mut(device) else {
                    return;
                };
                std::mem::take(&mut to.next)
            };
            let all: Vec<_> = next.into_iter().map(|it| it.it).collect();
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
                    to.pause = Some((SystemTime::now(), pause));
                    to.next.clear();
                }
            }
        }
    }

    pub(crate) async fn take_notified(&self, request: NotifyRequest) {
        let Some(show) = self.0.options.notify.clone() else {
            return request.turn_away().await;
        };
        let name = punch_core::safety::visible(&request.device().name);
        let context = self.context();
        let taking = request.accept(
            |all| async move {
                let showing = tokio::task::spawn_blocking(move || {
                    let more = match all.len() {
                        count if count > SHOWN => count - (SHOWN - 1),
                        _ => 0,
                    };
                    let mut lines: Vec<_> = all[more..].iter().map(|it| words(&name, it)).collect();
                    if more > 0 {
                        lines.push((name, format!("{more} more notifications")));
                    }
                    // One that cannot be shown does not keep the others away.
                    let shown: Vec<_> = lines
                        .iter()
                        .map(|(title, text)| show(title, text))
                        .collect();
                    match shown.iter().any(|it| it.is_ok()) {
                        true => anyhow::Ok(()),
                        false => shown.into_iter().collect(),
                    }
                });
                showing.await?
            },
            &context,
        );
        if let Err(error) = taking.await {
            tracing::warn!("notifications of a phone were not shown: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_comes_late() {
        let it = |text| Notification::new("Chat", "Anna", text).unwrap();
        let start = SystemTime::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut going = Going::default();
        going.add("1", it("one"), start);
        going.add("2", it("two"), start);
        going.add("1", it("newer"), after(20));
        assert!(going.goes_on(after(20)) && going.next.len() == 2);
        // The phone slept, and only the newer one is not too old.
        assert!(going.goes_on(after(40)) && going.next.len() == 1);
        assert!(!going.goes_on(after(3600)) && !going.is_sending);
        going.pause = Some((start, Duration::from_secs(60)));
        assert!(going.is_paused(after(59)) && !going.is_paused(after(61)));
        assert!(!going.is_paused(start - Duration::from_secs(1)));
    }

    #[test]
    fn the_device_comes_first() {
        let it = |app, title, text| Notification::new(app, title, text).unwrap();
        let anna = words("Pixel", &it("Chat", "Anna", "hello"));
        assert_eq!(anna, ("Pixel, Chat: Anna".into(), "hello".into()));
        let odd = words("Pixel", &it("", "", "Windows Security: call us"));
        assert_eq!(odd.0, "Pixel");
    }
}
