//! Direct connections between two devices that have been paired by a code.
//!
//! Pairing gives each device the other's endpoint key. From then on the
//! connection itself is authenticated: the guest only reaches the host's key,
//! and the host turns away every connection that is not the guest's key.

use super::code::PairingCode;
use super::rendezvous::{self, Host};
use crate::{ConnectionKind, OperationContext, SessionEvent};
use anyhow::Context;
use futures_util::stream::{FuturesUnordered, StreamExt};
use iroh::endpoint::{Connection, ConnectionError, Endpoint, RelayMode};
use iroh::{EndpointAddr, EndpointId, RelayUrl, Watcher};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::convert::Infallible;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// `disabled`, or the URL of the relay to use instead of Iroh's public ones.
/// Relays carry encrypted traffic when no direct path exists.
pub const RELAY_VARIABLE: &str = "PUNCH_RELAY";

/// Long enough for a person to read the consent question first.
const ARRIVAL_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const RELAY_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PENDING_HANDSHAKES: usize = 16;

/// Application close codes.
pub(crate) const CLOSE_DONE: u32 = 0;
pub(crate) const CLOSE_NOT_PAIRED: u32 = 1;
pub(crate) const CLOSE_DECLINED: u32 = 2;
pub(crate) const CLOSE_FAILED: u32 = 3;

/// What a code was made for. Both sides must agree before anything is shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Chat,
    File,
    Forward,
    Pipe,
}

impl Purpose {
    fn alpn(self) -> &'static [u8] {
        match self {
            Self::Chat => b"punch/chat/2",
            Self::File => b"punch/file/2",
            Self::Forward => b"punch/forward/2",
            Self::Pipe => b"punch/pipe/2",
        }
    }

    fn mismatch_hint(self) -> &'static str {
        match self {
            Self::Chat => "that code is for a chat; use: punch connect <code>",
            Self::File => "that code is for a file; use: punch receive <code>",
            Self::Forward => "that code is for a forwarded port; use: punch forward connect <code>",
            Self::Pipe => "that code is for a pipe; use: punch pipe receive <code>",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Hello {
    purpose: Purpose,
    endpoint: EndpointId,
}

#[derive(Serialize, Deserialize)]
struct Invitation {
    purpose: Purpose,
    address: EndpointAddr,
    details: serde_json::Value,
}

fn relay_mode() -> anyhow::Result<RelayMode> {
    match std::env::var(RELAY_VARIABLE) {
        Err(_) => Ok(RelayMode::Default),
        Ok(value) if value.is_empty() => Ok(RelayMode::Default),
        Ok(value) if value.eq_ignore_ascii_case("disabled") => Ok(RelayMode::Disabled),
        Ok(value) => {
            let url: RelayUrl = value
                .parse()
                .with_context(|| format!("{RELAY_VARIABLE} must be a relay URL or 'disabled'"))?;
            Ok(RelayMode::Custom(url.into()))
        }
    }
}

/// The empty builder leaves out Iroh's address lookup, which would publish this
/// device's address. Paired devices send each other their address privately.
async fn bind(purpose: Purpose) -> anyhow::Result<Endpoint> {
    let mode = relay_mode()?;
    let relayed = !matches!(mode, RelayMode::Disabled);
    let endpoint = Endpoint::empty_builder(mode)
        .alpns(vec![purpose.alpn().to_vec()])
        .bind()
        .await
        .context("could not open a network endpoint")?;
    if relayed
        && tokio::time::timeout(RELAY_TIMEOUT, endpoint.online())
            .await
            .is_err()
    {
        // Devices on the same network can still reach each other.
        tracing::warn!("no relay is reachable; only direct connections will work");
    }
    Ok(endpoint)
}

/// The side that made the code.
pub(crate) struct Hosting {
    host: Host,
    endpoint: Endpoint,
    purpose: Purpose,
}

impl Hosting {
    pub async fn open(
        server: &str,
        purpose: Purpose,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        context
            .cancellable(async {
                let (endpoint, host) = tokio::try_join!(bind(purpose), Host::open(server))?;
                Ok(Self {
                    host,
                    endpoint,
                    purpose,
                })
            })
            .await
    }

    pub fn code(&self) -> &PairingCode {
        self.host.code()
    }

    /// This device's public key, for the local logs.
    pub fn id(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Wait for the next paired device, tell it `details` and let it connect.
    pub async fn next<T: Serialize>(
        &mut self,
        details: &T,
        context: &OperationContext,
    ) -> anyhow::Result<Connection> {
        let details = serde_json::to_value(details)?;
        loop {
            let guest = context.cancellable(self.invite(details.clone())).await?;
            let Some(guest) = guest else { continue };
            let endpoint = self.endpoint.clone();
            let arrival = tokio::time::timeout(ARRIVAL_TIMEOUT, accept_from(&endpoint, guest));
            match context
                .cancellable(async { Ok(self.while_hosting(arrival).await) })
                .await?
            {
                Ok(connection) => return connection,
                Err(_) => tracing::warn!("the paired device did not connect; still waiting"),
            }
        }
    }

    /// `None` means this guest did not work out and another may be tried.
    async fn invite(&mut self, details: serde_json::Value) -> anyhow::Result<Option<EndpointId>> {
        let invitation = Invitation {
            purpose: self.purpose,
            address: self.endpoint.watch_addr().get(),
            details,
        };
        let mut paired = self.host.accept().await?;
        let hello: Hello = match paired.recv().await {
            Ok(hello) => hello,
            Err(error) => {
                tracing::debug!(%error, "paired device left early");
                return Ok(None);
            }
        };
        if hello.purpose != self.purpose {
            // Say what the code is for, but share nothing else.
            let _ = paired
                .send(&Invitation {
                    details: serde_json::Value::Null,
                    address: EndpointAddr::new(self.endpoint.id()),
                    ..invitation
                })
                .await;
            return Ok(None);
        }
        Ok(paired
            .send(&invitation)
            .await
            .is_ok()
            .then_some(hello.endpoint))
    }

    /// Run `work` while keeping the code alive on the server.
    pub async fn while_hosting<F: Future>(&mut self, work: F) -> F::Output {
        tokio::pin!(work);
        tokio::select! {
            output = &mut work => return output,
            error = self.host.idle() => {
                tracing::debug!(%error, "lost the server; finishing the current connection");
            }
        }
        work.await
    }

    pub async fn close(self) {
        self.endpoint.close().await;
    }
}

/// Accept the connection made by `expected`. Others cannot hold it up.
async fn accept_from(endpoint: &Endpoint, expected: EndpointId) -> anyhow::Result<Connection> {
    let mut handshakes = FuturesUnordered::new();
    loop {
        tokio::select! {
            incoming = endpoint.accept(), if handshakes.len() < MAX_PENDING_HANDSHAKES => {
                let incoming = incoming.context("the network endpoint was closed")?;
                handshakes.push(async move { incoming.await });
            }
            Some(result) = handshakes.next() => match result {
                Ok(connection) if connection.remote_id() == expected => return Ok(connection),
                Ok(connection) => {
                    tracing::warn!("refused a device that was not paired");
                    connection.close(CLOSE_NOT_PAIRED.into(), b"not paired");
                }
                Err(error) => tracing::debug!(%error, "incoming connection failed"),
            }
        }
    }
}

/// The side that typed the code, after pairing and before connecting.
pub(crate) struct Joined<T> {
    endpoint: Endpoint,
    address: EndpointAddr,
    purpose: Purpose,
    pub details: T,
}

impl<T: DeserializeOwned> Joined<T> {
    pub async fn open(
        server: &str,
        code: &str,
        purpose: Purpose,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        let code = PairingCode::parse(code)?;
        context
            .cancellable(async {
                let endpoint = bind(purpose).await?;
                let mut paired = rendezvous::join(server, &code).await?;
                paired
                    .send(&Hello {
                        purpose,
                        endpoint: endpoint.id(),
                    })
                    .await?;
                let invitation: Invitation = paired.recv().await?;
                anyhow::ensure!(
                    invitation.purpose == purpose,
                    invitation.purpose.mismatch_hint()
                );
                Ok(Self {
                    endpoint,
                    address: invitation.address,
                    purpose,
                    details: serde_json::from_value(invitation.details)
                        .context("the other device sent an invalid invitation")?,
                })
            })
            .await
    }
}

impl<T> Joined<T> {
    pub fn peer_id(&self) -> String {
        self.address.id.to_string()
    }

    pub async fn connect(&self, context: &OperationContext) -> anyhow::Result<Connection> {
        context
            .cancellable(async {
                let connecting = self
                    .endpoint
                    .connect(self.address.clone(), self.purpose.alpn());
                tokio::time::timeout(CONNECT_TIMEOUT, connecting)
                    .await
                    .context("the other device could not be reached in time")?
                    .context("could not connect to the other device")
            })
            .await
    }

    /// Tell the host no, so that it does not keep waiting.
    pub async fn decline(self, context: &OperationContext) -> anyhow::Result<()> {
        let connection = self.connect(context).await?;
        connection.close(CLOSE_DECLINED.into(), b"declined");
        self.close().await;
        Ok(())
    }

    pub async fn close(self) {
        self.endpoint.close().await;
    }
}

/// Why a connection between paired devices is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ending {
    /// One of the two ended it on purpose.
    Finished,
    Declined,
    /// The other device gave up because of an error.
    Failed,
    /// The network or the other device went away without a word.
    Lost,
}

impl Ending {
    pub fn of(reason: &ConnectionError) -> Self {
        match reason {
            ConnectionError::LocallyClosed => Self::Finished,
            ConnectionError::ApplicationClosed(close) => {
                if close.error_code == CLOSE_DONE.into() {
                    Self::Finished
                } else if close.error_code == CLOSE_DECLINED.into() {
                    Self::Declined
                } else {
                    Self::Failed
                }
            }
            _ => Self::Lost,
        }
    }
}

/// Announce whether the connection is direct or relayed, now and whenever that
/// changes. A connection often starts on a relay and becomes direct.
pub(crate) async fn report_path(
    connection: &Connection,
    context: &OperationContext,
    relayed: &AtomicBool,
) -> Infallible {
    let mut paths = connection.paths();
    let mut last = None;
    loop {
        let current = paths
            .get()
            .iter()
            .find(|path| path.is_selected())
            .map(|path| {
                if path.is_relay() {
                    ConnectionKind::Relay
                } else {
                    ConnectionKind::Direct
                }
            });
        if let Some(kind) = current.filter(|_| current != last) {
            relayed.store(kind == ConnectionKind::Relay, Ordering::Relaxed);
            context.emit(SessionEvent::ConnectionEstablished { connection: kind });
            last = current;
        }
        if paths.updated().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

pub(crate) fn kind(relayed: &AtomicBool) -> ConnectionKind {
    if relayed.load(Ordering::Relaxed) {
        ConnectionKind::Relay
    } else {
        ConnectionKind::Direct
    }
}

pub(crate) fn check_uses(uses: u32) -> anyhow::Result<()> {
    anyhow::ensure!(uses > 0, "uses must be greater than zero");
    Ok(())
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub async fn endpoint(purpose: Purpose) -> Endpoint {
        Endpoint::empty_builder(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .alpns(vec![purpose.alpn().to_vec()])
            .bind()
            .await
            .unwrap()
    }

    /// Two connected endpoints: (host, its connection, guest, its connection).
    pub async fn connected(purpose: Purpose) -> (Endpoint, Connection, Endpoint, Connection) {
        let host = endpoint(purpose).await;
        let guest = endpoint(purpose).await;
        let (accepted, connected) = tokio::join!(
            accept_from(&host, guest.id()),
            guest.connect(host.watch_addr().get(), purpose.alpn())
        );
        (host, accepted.unwrap(), guest, connected.unwrap())
    }

    #[tokio::test]
    async fn a_device_that_was_not_paired_is_refused_even_if_it_is_first() {
        let host = endpoint(Purpose::File).await;
        let paired = endpoint(Purpose::File).await;
        let stranger = endpoint(Purpose::File).await;
        let address = host.watch_addr().get();
        let expected = paired.id();
        let accepting = tokio::spawn(async move {
            let connection = accept_from(&host, expected).await.unwrap();
            (host, connection)
        });

        let intruder = stranger
            .connect(address.clone(), Purpose::File.alpn())
            .await
            .unwrap();
        let reason = tokio::time::timeout(Duration::from_secs(5), intruder.closed())
            .await
            .expect("stranger was not turned away");
        assert!(format!("{reason:?}").contains("not paired"), "{reason:?}");
        assert!(!accepting.is_finished());

        let _connection = paired.connect(address, Purpose::File.alpn()).await.unwrap();
        let (_host, accepted) = tokio::time::timeout(Duration::from_secs(5), accepting)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(accepted.remote_id(), expected);
    }
}
