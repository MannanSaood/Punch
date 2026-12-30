//! Ports that are opened often.

use crate::model::*;
use crate::settings::SavedPort;
use crate::{App, Code, Error, Result};
use punch_core::ForwardProtocol;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};

const MAX_SAVED: usize = 50;

impl App {
    /// Keep the port that a session uses, with a name. Only the port of a paired
    /// device: a code would be over the next time.
    pub async fn save_port(&self, id: &str, name: &str) -> Result<()> {
        let session = self.session(id)?;
        let (Kind::UsePort, Some(peer), Some(port)) = (session.kind, session.peer, session.port)
        else {
            return Err(Error::unknown());
        };
        // Only then the other device has said yes at least once.
        if port.local_port.is_none() {
            let message = "this port is not open yet";
            return Err(Error::new(Code::Other, message));
        }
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
}

fn is_free(protocol: ForwardProtocol, port: u16) -> bool {
    let here = (Ipv4Addr::LOCALHOST, port);
    (!protocol.tcp() || TcpListener::bind(here).is_ok())
        && (!protocol.udp() || UdpSocket::bind(here).is_ok())
}
