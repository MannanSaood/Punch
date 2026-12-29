//! Direct connections between two devices that have been paired by a code.
//!
//! Pairing gives each device the other's endpoint key. From then on the
//! connection itself is authenticated: the guest only reaches the host's key,
//! and the host turns away every connection that is not the guest's key.

use super::code::PairingCode;
use super::path::{Start, Watches};
use super::rendezvous::{self, Host};
use crate::{ConnectionKind, OperationContext};
use anyhow::Context;
use futures_util::stream::{FuturesUnordered, StreamExt};
use iroh::endpoint::{presets, Builder, Connection, ConnectionError, Endpoint, RelayMode};
use iroh::{EndpointAddr, EndpointId, RelayUrl};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::convert::Infallible;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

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

pub(crate) fn relay_mode() -> anyhow::Result<RelayMode> {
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

async fn bind(purpose: Purpose) -> anyhow::Result<Endpoint> {
    open_endpoint(purpose, relay_mode()?).await
}

/// The host sends its address to the guest, which has to include a relay if the
/// guest cannot reach it directly. The guest itself has no need to wait.
async fn bind_reachable(purpose: Purpose) -> anyhow::Result<Endpoint> {
    let mode = relay_mode()?;
    let relayed = !matches!(mode, RelayMode::Disabled);
    let endpoint = open_endpoint(purpose, mode).await?;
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

/// The minimal preset leaves out Iroh's address lookup, which would publish this
/// device's address. Paired devices send each other their address privately.
pub(crate) fn endpoint_builder(purpose: Purpose, mode: RelayMode) -> Builder {
    let builder = Endpoint::builder(presets::Minimal)
        .relay_mode(mode)
        .alpns(vec![purpose.alpn().to_vec()]);
    #[cfg(feature = "nat-lab")]
    let builder = lab::adjust(builder);
    builder
}

async fn open_endpoint(purpose: Purpose, mode: RelayMode) -> anyhow::Result<Endpoint> {
    let binding = endpoint_builder(purpose, mode).bind();
    // Iroh's future is large, and a program's main thread has a stack of only
    // 1 MiB on Windows. Keeping it on the heap leaves room for the caller.
    Box::pin(binding)
        .await
        .context("could not open a network endpoint")
}

/// Relays for the simulated networks of `tests/nat_lab.rs`. Released builds do
/// not contain this.
#[cfg(feature = "nat-lab")]
pub mod lab {
    use iroh::{endpoint::Builder, endpoint::RelayMode, tls::CaTlsConfig, RelayMap};
    use std::sync::OnceLock;

    static RELAYS: OnceLock<RelayMap> = OnceLock::new();

    /// Use these relays in this process, whatever their certificate is.
    pub fn use_relays(relays: RelayMap) {
        let _ = RELAYS.set(relays);
    }

    pub(super) fn adjust(builder: Builder) -> Builder {
        match RELAYS.get() {
            Some(relays) => builder
                .relay_mode(RelayMode::Custom(relays.clone()))
                .ca_tls_config(CaTlsConfig::insecure_skip_verify()),
            None => builder,
        }
    }
}

/// The side that made the code.
pub(crate) struct Hosting {
    host: Host,
    endpoint: Endpoint,
    purpose: Purpose,
    watches: Watches,
}

impl Hosting {
    pub async fn open(
        server: &str,
        purpose: Purpose,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        context
            .cancellable(async {
                let (endpoint, host) =
                    tokio::try_join!(bind_reachable(purpose), Host::open(server))?;
                Ok(Self {
                    host,
                    endpoint,
                    purpose,
                    watches: Watches::default(),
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
                Ok(connection) => {
                    let connection = connection?;
                    let start = Start {
                        purpose: self.purpose,
                        hosting: true,
                        connect_time: None,
                    };
                    self.watches
                        .add(&connection, &self.endpoint, context, start);
                    return Ok(connection);
                }
                Err(_) => tracing::warn!("the paired device did not connect; still waiting"),
            }
        }
    }

    /// `None` means this guest did not work out and another may be tried.
    async fn invite(&mut self, details: serde_json::Value) -> anyhow::Result<Option<EndpointId>> {
        let invitation = Invitation {
            purpose: self.purpose,
            address: self.endpoint.addr(),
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
        self.watches.settle().await;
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
    watches: Mutex<Watches>,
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
                    watches: Mutex::default(),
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
        let began = Instant::now();
        let connection = self.dial(context).await?;
        let start = Start {
            purpose: self.purpose,
            hosting: false,
            connect_time: Some(began.elapsed()),
        };
        self.watches
            .lock()
            .map_err(|_| anyhow::anyhow!("connection watches poisoned"))?
            .add(&connection, &self.endpoint, context, start);
        Ok(connection)
    }

    async fn dial(&self, context: &OperationContext) -> anyhow::Result<Connection> {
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
        let connection = self.dial(context).await?;
        connection.close(CLOSE_DECLINED.into(), b"declined");
        self.close().await;
        Ok(())
    }

    pub async fn close(self) {
        self.endpoint.close().await;
        if let Ok(watches) = self.watches.into_inner() {
            watches.settle().await;
        }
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

/// Keep `relayed` up to date. Once a connection is closed it has no path left
/// to ask about.
pub(crate) async fn follow_path(connection: &Connection, relayed: &AtomicBool) -> Infallible {
    let mut snapshots = connection.paths_stream();
    while let Some(paths) = snapshots.next().await {
        if let Some(path) = paths.iter().find(|path| path.is_selected()) {
            relayed.store(path.is_relay(), Ordering::Relaxed);
        }
    }
    std::future::pending().await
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
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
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
            guest.connect(host.addr(), purpose.alpn())
        );
        (host, accepted.unwrap(), guest, connected.unwrap())
    }

    /// The main thread of a Windows program has a 1 MiB stack. Half of it must
    /// do, because the program itself needs some too.
    #[test]
    fn opening_an_endpoint_fits_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| {
                tokio::runtime::Runtime::new().unwrap().block_on(async {
                    let endpoint = open_endpoint(Purpose::File, RelayMode::Disabled).await;
                    endpoint.unwrap().close().await;
                });
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// Iroh's public relays stop serving old versions of Iroh. Run this after
    /// updating it: cargo test -p punch-core --lib public_relays -- --ignored
    #[tokio::test]
    #[ignore = "uses Iroh's public relays"]
    async fn devices_without_a_direct_path_meet_on_the_public_relays() {
        let relay_only = || {
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Default)
                .clear_ip_transports()
                .alpns(vec![Purpose::File.alpn().to_vec()])
                .bind()
        };
        let host = relay_only().await.unwrap();
        let guest = relay_only().await.unwrap();
        tokio::time::timeout(RELAY_TIMEOUT, host.online())
            .await
            .expect("no public relay accepted this version of Iroh");
        let (accepted, connected) = tokio::join!(
            tokio::time::timeout(CONNECT_TIMEOUT, accept_from(&host, guest.id())),
            tokio::time::timeout(
                CONNECT_TIMEOUT,
                guest.connect(host.addr(), Purpose::File.alpn())
            )
        );
        let (_accepted, connected) = (accepted.unwrap().unwrap(), connected.unwrap().unwrap());
        assert!(connected.paths().iter().all(|path| path.is_relay()));
    }

    #[tokio::test]
    async fn a_device_that_was_not_paired_is_refused_even_if_it_is_first() {
        let host = endpoint(Purpose::File).await;
        let paired = endpoint(Purpose::File).await;
        let stranger = endpoint(Purpose::File).await;
        let address = host.addr();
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
