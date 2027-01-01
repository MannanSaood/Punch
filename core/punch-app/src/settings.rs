//! The settings of the app, in `app.json` of the Punch folder. What paired
//! devices may do is not among them; see [`punch_core::devices`].

use crate::model::Ask;
use punch_core::ForwardProtocol;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "app.json";
pub const DEFAULT_SERVER: &str = "wss://129.159.21.6.nip.io";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub server: String,
    /// Own relays, separated by commas. Empty for the public ones, `disabled`
    /// for none. Counts from the next start of the app.
    pub relay: String,
    pub direct_only: bool,
    /// Record that a chat took place. Never the messages.
    pub chat_log: bool,
    /// Whether the app lists what it did. Terminals that this computer gave are
    /// always listed.
    pub keep_history: bool,
    /// Ask before sending or receiving much over mobile data. For the Android
    /// app.
    pub warn_mobile_data: bool,
    /// Where a touch can be felt. For the Android app.
    pub haptics: Haptics,
    /// Closing the window keeps Punch running. For the desktop app.
    pub keep_running: bool,
    /// Look for a new version now and then, and only say so. For the desktop app.
    pub look_for_updates: bool,
    /// Where received files go. Only a native dialog sets it.
    pub folder: Option<PathBuf>,
    /// The id of the device that gets the clipboard when a person presses the
    /// shortcut for that. Without one there is no such shortcut.
    pub clipboard_to: Option<String>,
    /// Ports of paired devices that are opened often.
    pub saved_ports: Vec<SavedPort>,
}

/// What of the app can be felt with a finger. The phone has a setting of its own
/// too, and nothing can be felt if that is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Haptics {
    /// What moves in the app when somebody touches it, and when something is done.
    pub animations: bool,
    /// Clicks and dragging on the touchpad for a computer.
    pub touchpad: bool,
    /// Scrolling there.
    pub scrolling: bool,
    /// The remote of a computer.
    pub remote: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HapticPart {
    Animations,
    Touchpad,
    Scrolling,
    Remote,
}

impl Default for Haptics {
    fn default() -> Self {
        Self {
            animations: true,
            touchpad: true,
            scrolling: true,
            remote: true,
        }
    }
}

impl Haptics {
    pub fn is_on(self, part: HapticPart) -> bool {
        match part {
            HapticPart::Animations => self.animations,
            HapticPart::Touchpad => self.touchpad,
            HapticPart::Scrolling => self.scrolling,
            HapticPart::Remote => self.remote,
        }
    }
}

/// A port of a paired device, with a name of its own, such as "Jellyfin". It
/// gives no access: opening it asks the other device like the first time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPort {
    pub id: String,
    /// The id of the device.
    pub device: String,
    pub port: u16,
    pub protocol: ForwardProtocol,
    pub name: String,
    /// Where it was before, so that bookmarks keep working.
    #[serde(default)]
    pub local_port: Option<u16>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: DEFAULT_SERVER.into(),
            relay: String::new(),
            direct_only: false,
            chat_log: false,
            keep_history: true,
            warn_mobile_data: true,
            haptics: Haptics::default(),
            keep_running: true,
            look_for_updates: false,
            folder: None,
            clipboard_to: None,
            saved_ports: vec![],
        }
    }
}

/// What a page may change. Everything that is missing stays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub server: Option<String>,
    pub relay: Option<String>,
    pub direct_only: Option<bool>,
    pub chat_log: Option<bool>,
    pub keep_history: Option<bool>,
    pub warn_mobile_data: Option<bool>,
    pub haptics: Option<Haptics>,
    pub keep_running: Option<bool>,
    pub look_for_updates: Option<bool>,
}

impl Settings {
    /// Settings that cannot be read are not worth stopping for.
    pub(crate) fn read(folder: &Path) -> Self {
        let read = std::fs::read(folder.join(FILE)).ok();
        read.and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    pub(crate) async fn write(&self, folder: &Path) -> anyhow::Result<()> {
        let raw = serde_json::to_vec_pretty(self)?;
        punch_core::private_fs::replace(&folder.join(FILE), &raw).await
    }

    /// What to ask before `change`, if this device is less protected after it.
    pub(crate) fn weaker(&self, change: &Change) -> anyhow::Result<Option<Ask>> {
        let new = self.changed(change.clone())?;
        let server = (new.server != self.server).then_some(new.server);
        let relay = (new.relay != self.relay).then_some(new.relay);
        let allow_relay = self.direct_only && !new.direct_only;
        let asked = server.is_some() || relay.is_some() || allow_relay;
        Ok(asked.then_some(Ask::Settings {
            server,
            relay,
            allow_relay,
        }))
    }

    pub(crate) fn changed(&self, change: Change) -> anyhow::Result<Self> {
        let mut new = self.clone();
        if let Some(server) = change.server {
            let server = server.trim().trim_end_matches('/').to_string();
            let host = |scheme: &str| server.strip_prefix(scheme).filter(|it| !it.is_empty());
            // Without encryption only to this device, for tests.
            let local = host("ws://").is_some_and(|it| {
                let port = ["localhost", "127.0.0.1", "[::1]"];
                let port = port.iter().find_map(|name| it.strip_prefix(name));
                port.is_some_and(|it| {
                    it.is_empty()
                        || it
                            .strip_prefix(':')
                            .is_some_and(|it| it.parse::<u16>().is_ok())
                })
            });
            anyhow::ensure!(
                host("wss://").is_some() || local,
                "the address of a server starts with wss://"
            );
            new.server = server;
        }
        if let Some(relay) = change.relay {
            new.relay = relay.trim().to_string();
            for relay in new
                .relay
                .split(',')
                .filter(|_| !matches!(new.relay.as_str(), "" | "disabled"))
            {
                anyhow::ensure!(
                    relay.trim().starts_with("https://"),
                    "the address of a relay starts with https://"
                );
            }
        }
        new.direct_only = change.direct_only.unwrap_or(new.direct_only);
        new.chat_log = change.chat_log.unwrap_or(new.chat_log);
        new.keep_history = change.keep_history.unwrap_or(new.keep_history);
        new.warn_mobile_data = change.warn_mobile_data.unwrap_or(new.warn_mobile_data);
        new.haptics = change.haptics.unwrap_or(new.haptics);
        new.keep_running = change.keep_running.unwrap_or(new.keep_running);
        new.look_for_updates = change.look_for_updates.unwrap_or(new.look_for_updates);
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_can_be_felt_until_somebody_turns_it_off() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.haptics.is_on(HapticPart::Scrolling));
        let change = serde_json::from_str(r#"{"haptics":{"scrolling":false}}"#).unwrap();
        let new = old.changed(change).unwrap().haptics;
        assert!(!new.is_on(HapticPart::Scrolling));
        for part in [
            HapticPart::Animations,
            HapticPart::Touchpad,
            HapticPart::Remote,
        ] {
            assert!(new.is_on(part));
        }
    }

    #[test]
    fn addresses_are_checked() {
        let change = |server: &str, relay: &str| {
            Settings::default().changed(Change {
                server: Some(server.into()),
                relay: Some(relay.into()),
                ..Default::default()
            })
        };
        assert_eq!(
            change("wss://a.example/ ", "").unwrap().server,
            "wss://a.example"
        );
        assert!(change("ws://127.0.0.1:8080", "disabled").is_ok());
        assert!(change("wss://a.example", "https://b.example, https://c.example").is_ok());
        for (server, relay) in [
            ("ws://a.example", ""),
            ("https://a.example", ""),
            ("ws://localhost.evil.example", "http://b.example"),
            ("wss://a.example", "disabled,http://b"),
        ] {
            assert!(change(server, relay).is_err(), "{server} {relay}");
        }
    }
}
