//! Finding a phone: a paired device that may do that makes it ring, and sees how
//! full its battery is. Nobody is asked there, because nobody may be near it.

use super::reach::{Asked, Caller, Reply, Request, UNEXPECTED};
use super::DeviceInfo;
use serde::{Deserialize, Serialize};

/// How full the battery of a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// A paired device wants this one to ring.
pub struct RingRequest {
    pub(super) asked: Asked,
}

impl RingRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    /// Whether it still may. Ask right before it gets loud.
    pub async fn is_allowed(&self) -> bool {
        self.asked.session.is_allowed().await
    }

    pub async fn rings(self) {
        self.asked.say(Reply::Received).await;
    }

    /// This device cannot, or it did too often.
    pub async fn turn_away(self) {
        self.asked.say(Reply::Declined).await;
    }
}

impl Caller {
    /// Make a paired device ring. It does by the time this returns.
    pub async fn ring(&self, name: &str) -> anyhow::Result<()> {
        let mut called = self.call(name, Request::Ring).await?;
        let reply = called.reply(&self.context).await;
        called.close().await;
        match reply? {
            Reply::Received => Ok(()),
            _ => anyhow::bail!(UNEXPECTED),
        }
    }
}
