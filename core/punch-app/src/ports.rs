//! Ports that are opened often, and starting something again over a relay.

use crate::model::*;
use crate::settings::SavedPort;
use crate::work::Run;
use crate::{App, Code, Error, Result};
use punch_core::{ForwardProtocol, OperationContext};
use std::future::Future;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};

const MAX_SAVED: usize = 50;

/// What a person started here, and what it takes to do that again.
#[derive(Debug, Clone)]
pub(crate) enum Again {
    /// The files are in the entry.
    Send,
    Port(SharedPort, Option<u16>),
    Chat,
    /// Somebody else's code.
    Code(String),
}

impl App {
    /// Keep the port that a session uses, with a name. Only the port of a paired
    /// device: a code would be over the next time.
    pub async fn save_port(&self, id: &str, name: &str) -> Result<()> {
        let session = self.session(id)?;
        let (Kind::UsePort, Some(peer), Some(port)) = (session.kind, session.peer, session.port)
        else {
            return Err(Error::unknown());
        };
        let name = punch_core::devices::checked_name(name).map_err(|_| {
            let message = "a name needs 1 to 64 characters that people can see";
            Error::new(Code::Other, message)
        })?;
        self.device(&peer.id).await?;
        let _one = self.0.changing.lock().await;
        let mut settings = self.settings();
        let id = format!("{}-{}", port.port, peer.id);
        settings.saved_ports.retain(|it| it.id != id);
        if settings.saved_ports.len() >= MAX_SAVED {
            let message = format!("{MAX_SAVED} are saved already; delete one first");
            return Err(Error::new(Code::Other, message));
        }
        settings.saved_ports.push(SavedPort {
            id,
            device: peer.id,
            port: port.port,
            protocol: port.protocol,
            name,
            local_port: port.local_port,
        });
        settings
            .saved_ports
            .sort_by_key(|it| (it.name.to_lowercase(), it.id.clone()));
        self.save(settings).await
    }

    pub async fn forget_port(&self, id: &str) -> Result<()> {
        let _one = self.0.changing.lock().await;
        let mut settings = self.settings();
        settings.saved_ports.retain(|it| it.id != id);
        self.save(settings).await
    }

    /// Open a saved port. The other device decides again whether this one may.
    /// If it is open already, that session comes back.
    pub async fn open_saved(&self, id: &str) -> Result<String> {
        let saved = self.settings().saved_ports;
        let saved = saved.into_iter().find(|it| it.id == id);
        let saved = saved.ok_or_else(Error::unknown)?;
        let same = |it: &crate::Entry| {
            let it = &it.session;
            it.kind == Kind::UsePort
                && !it.state.is_over()
                && it.peer.as_ref().is_some_and(|it| it.id == saved.device)
                && it.port.as_ref().is_some_and(|it| it.port == saved.port)
        };
        let open = self
            .list()
            .sessions
            .values()
            .find(|it| same(it))
            .map(|it| it.session.id.clone());
        if let Some(open) = open {
            return Ok(open);
        }
        let port = SharedPort {
            port: saved.port,
            protocol: saved.protocol,
            name: saved.name,
        };
        let local = saved.local_port.filter(|it| is_free(saved.protocol, *it));
        self.use_port(&saved.device, port, local).await
    }

    /// Settings that are about a device which is not paired any more.
    pub(crate) async fn forget_device(&self, device: &str) -> Result<()> {
        let _one = self.0.changing.lock().await;
        let before = self.settings();
        let mut settings = before.clone();
        settings.saved_ports.retain(|it| it.device != device);
        settings.clipboard_to.take_if(|it| it == device);
        if settings == before {
            return Ok(());
        }
        self.save(settings).await
    }

    /// Begin something that could be tried once more over a relay. Only if a
    /// setting here is what forbids that.
    pub(crate) fn begin_again<F, R>(
        &self,
        context: OperationContext,
        kind: Kind,
        peer: Option<Peer>,
        again: Again,
        work: F,
    ) -> String
    where
        F: FnOnce(Run) -> R + Send + 'static,
        R: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let again = context.is_direct_only().then_some(again);
        let id = self.begin_with(context, kind, peer, work);
        self.with_entry(&id, |it| it.again = again);
        id
    }

    /// Start something again that found no direct way, and let only that use a
    /// relay. Asks first. `None` if the person did not want that.
    pub async fn relay_once(&self, id: &str) -> Result<Option<String>> {
        let found = |it: &mut crate::Entry| {
            let again = it.again.clone().filter(|_| it.session.can_relay);
            again.map(|again| (again, it.session.peer.clone()))
        };
        let found = self.with_entry(id, found).flatten();
        let (again, peer) = found.ok_or_else(Error::unknown)?;
        let device = match &peer {
            Some(peer) => Some(self.device(&peer.id).await?),
            None => None,
        };
        let yes = self.ask_here(device.as_ref(), Ask::RelayOnce).await?;
        if yes.is_none() {
            return Ok(None);
        }
        // Once means once.
        let files = self.with_entry(id, |it| {
            let first = std::mem::take(&mut it.session.can_relay);
            it.again = None;
            first.then(|| (std::mem::take(&mut it.sources), it.session.clone()))
        });
        let (files, session) = files.flatten().ok_or_else(Error::unknown)?;
        self.tell(Event::Session { session });
        let context = OperationContext::default().with_direct_only(false);
        let started = match (again, peer) {
            (Again::Send, Some(peer)) => self.send_these(context, files, Some(peer), 1)?,
            (Again::Port(port, local), Some(peer)) => {
                self.use_port_in(context, &peer.id, port, local).await?
            }
            (Again::Chat, Some(peer)) => self.chat_in(context, Some(peer)),
            (Again::Code(code), _) => self.open_code_in(context, &code)?,
            _ => return Err(Error::unknown()),
        };
        Ok(Some(started))
    }
}

fn is_free(protocol: ForwardProtocol, port: u16) -> bool {
    let here = (Ipv4Addr::LOCALHOST, port);
    (!protocol.tcp() || TcpListener::bind(here).is_ok())
        && (!protocol.udp() || UdpSocket::bind(here).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Change, Options};
    use std::time::Duration;

    async fn answer(app: &App, yes: bool) -> Ask {
        let question = loop {
            if let Some(question) = app.overview().questions.pop() {
                break question;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        tokio::time::sleep(Duration::from_millis(600)).await;
        let reply = Answer {
            yes,
            ..Answer::default()
        };
        app.answer(&question.id, reply).unwrap();
        question.ask
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_relay_is_used_once_and_only_after_a_yes() {
        let folder = std::env::temp_dir().join(format!("punch-once-{}", uuid::Uuid::new_v4()));
        punch_core::private_fs::ensure_directory(&folder).unwrap();
        let app = App::new(Options {
            home: Some(folder.clone()),
            downloads: folder.join("downloads"),
            ..Options::default()
        })
        .unwrap();
        // Nothing answers there.
        let settings = Change {
            direct_only: Some(true),
            ..Change::default()
        };
        app.change_settings(settings).await.unwrap();
        let fail = |context: OperationContext| {
            let again = Again::Code("7421-K7M-Q2X".into());
            let id = app.begin_again(context, Kind::Open, None, again, |_| async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                Err(Error::new(Code::NoDirectPath, "no direct way").into())
            });
            let app = app.clone();
            async move {
                while !app.session(&id).unwrap().state.is_over() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                id
            }
        };
        // Here the other side is the reason, so asking would not help.
        let theirs = fail(OperationContext::default().with_direct_only(false)).await;
        assert!(!app.session(&theirs).unwrap().can_relay);
        assert!(app.relay_once(&theirs).await.is_err());

        let id = fail(app.context()).await;
        assert!(app.session(&id).unwrap().can_relay);
        for yes in [false, true] {
            let (asking, wanted) = (app.clone(), id.clone());
            let asking = tokio::spawn(async move { asking.relay_once(&wanted).await });
            assert_eq!(answer(&app, yes).await, Ask::RelayOnce);
            let started = asking.await.unwrap().unwrap();
            assert_eq!(started.is_some(), yes);
            assert_eq!(app.session(&id).unwrap().can_relay, !yes);
            if let Some(started) = started {
                let entry = app.with_entry(&started, |it| it.again.is_none());
                assert_eq!(entry, Some(true), "it may use a relay already");
                app.stop(&started).await.unwrap();
            }
        }
        assert!(app.relay_once(&id).await.is_err());
        assert!(app.settings().direct_only);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
