//! Finding a phone that rings, and text or a link that another app shared with
//! this one.

use crate::copied::count;
use crate::{lock, App, Error, Event, Result};
use punch_core::devices::clipboard::Text;
use punch_core::devices::find::RingRequest;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Makes this device ring for a while, because a device with this name wants it.
/// May block.
pub type Ring = Arc<dyn Fn(&str) -> anyhow::Result<()> + Send + Sync>;
/// Opens the address of a web page that a person agreed to. May block.
pub type OpenLink = Arc<dyn Fn(&str) -> anyhow::Result<()> + Send + Sync>;

/// How often a device can make this one ring within a minute.
const RINGS: usize = 3;

#[derive(Default)]
pub(crate) struct Rung(Mutex<HashMap<String, VecDeque<Instant>>>);

/// Text that another app shared, and that was not sent yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offered {
    pub id: String,
    pub bytes: u32,
    pub lines: u32,
    /// All of it, if it is the address of a web page.
    pub link: Option<String>,
}

impl App {
    /// Make a paired device ring. It does by the time this returns.
    pub async fn ring(&self, device: &str) -> Result<()> {
        let device = self.device(device).await?.id;
        let caller = self.caller(self.context()).await?;
        // On a task of its own: calling needs more stack than a page's command.
        let ringing = tokio::spawn(async move { caller.ring(&device).await });
        Ok(ringing.await.map_err(anyhow::Error::from)??)
    }

    pub(crate) async fn rung(&self, request: RingRequest) {
        let device = request.device();
        let Some(ring) = self.0.options.ring.clone() else {
            return request.turn_away().await;
        };
        let wait = {
            let mut rung = lock(&self.0.rung.0);
            count(rung.entry(device.id).or_default(), RINGS, Instant::now())
        };
        if wait.is_some() || !request.is_allowed().await {
            return request.turn_away().await;
        }
        let name = punch_core::safety::visible(&device.name);
        match tokio::task::spawn_blocking(move || ring(&name)).await {
            Ok(Ok(())) => request.rings().await,
            failed => {
                tracing::warn!("this device does not ring: {failed:?}");
                request.turn_away().await;
            }
        }
    }

    /// Another app shared this. It waits for a person to choose a device. Only
    /// the latest does.
    pub fn offer_text(&self, text: String) -> Result<()> {
        let text = Text::new(text)?;
        let about = text.about();
        let offered = Offered {
            id: self
                .0
                .numbers
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                .to_string(),
            bytes: about.bytes,
            lines: about.lines,
            link: about.link,
        };
        self.list().offered = Some((offered.clone(), text));
        self.tell(Event::Offered {
            text: Some(offered),
        });
        Ok(())
    }

    pub async fn send_offered(&self, id: &str, device: &str) -> Result<String> {
        let text = match &self.list().offered {
            Some((offered, text)) if offered.id == id => text.clone(),
            _ => return Err(Error::unknown()),
        };
        let sent = self.send_text(device, text).await?;
        self.forget_offered(id);
        Ok(sent)
    }

    pub fn forget_offered(&self, id: &str) {
        let mut list = self.list();
        let forgotten = list.offered.take_if(|(offered, _)| offered.id == id);
        drop(list);
        if forgotten.is_some() {
            self.tell(Event::Offered { text: None });
        }
    }
}
