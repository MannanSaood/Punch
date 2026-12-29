//! Keeps looking for a direct path while a connection is on a relay.
//!
//! Iroh punches holes by itself, but gives up after about four seconds and then
//! waits a whole minute. Here it is asked to try again much sooner, and if a
//! hard router is in the way, the two devices try to guess a port.

use super::doctor::{self, Mapping};
use super::guess::{self, Doors, Found, Token, Tunnel, TOKEN_LENGTH};
use anyhow::Context;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::Endpoint;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

/// Iroh's first attempt nearly always succeeds within this, if it can at all.
const FIRST_ATTEMPT: Duration = Duration::from_millis(1500);
/// How long until Iroh is asked again. The last one repeats.
const RETRIES: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
/// Iroh needs a moment to use a path that was guessed.
const SETTLING: Duration = Duration::from_secs(3);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_MESSAGE: usize = 1024;
/// Nothing ever answers there. Adding or removing any address makes Iroh try
/// all of them again.
const NOWHERE: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 9);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Search {
    pub direct: bool,
    /// Everything was tried once. It goes on, but there is little hope.
    pub exhausted: bool,
}

/// What is known about the path of one connection.
#[derive(Debug, Default)]
pub(crate) struct Link {
    search: watch::Sender<Search>,
    /// Where Iroh sees the other device if the path was guessed, or zero.
    guessed: AtomicU16,
    /// The guest's end of the tunnel, while the host announces it.
    announced: OnceLock<SocketAddr>,
    /// Whether to guess ports, once that is decided.
    guessing: watch::Sender<Option<bool>>,
}

impl Link {
    /// Guessing sends thousands of packets to an address that the other device
    /// names, so a paired device first has to be allowed to do something.
    pub fn decide_guessing(&self, allowed: bool) {
        self.guessing.send_if_modified(|guessing| {
            let news = guessing.is_none();
            guessing.get_or_insert(allowed);
            news
        });
    }

    async fn may_guess(&self) -> bool {
        let mut guessing = self.guessing.subscribe();
        let decided = guessing.wait_for(Option::is_some).await;
        matches!(decided.as_deref(), Ok(Some(true)))
    }

    pub fn set_direct(&self, direct: bool) {
        self.search.send_if_modified(|search| {
            let news = search.direct != direct;
            search.direct = direct;
            news
        });
    }

    pub fn is_guessed(&self, remote: &SocketAddr) -> bool {
        let port = self.guessed.load(Ordering::Relaxed);
        port != 0 && remote.ip().to_canonical().is_loopback() && remote.port() == port
    }

    /// Wait for a direct path, but not longer than there is hope.
    pub async fn direct(&self, limit: Duration) -> bool {
        let mut search = self.search.subscribe();
        let decided = search.wait_for(|search| search.direct || search.exhausted);
        let found = matches!(timeout(limit, decided).await, Ok(Ok(search)) if search.direct);
        found
    }

    /// Wait for a direct path, however little hope there is.
    pub async fn direct_despite_all(&self, limit: Duration) -> bool {
        timeout(limit, self.until(true)).await.is_ok()
    }

    async fn until(&self, direct: bool) {
        let mut search = self.search.subscribe();
        if search.wait_for(|now| now.direct == direct).await.is_err() {
            std::future::pending::<()>().await;
        }
    }

    fn exhausted(&self) {
        self.search.send_modify(|search| search.exhausted = true);
    }
}

/// A stream for the two devices to work together. The guest opens it before
/// anything else, so the host never mistakes it for one of the session.
pub(crate) struct Control {
    send: SendStream,
    recv: RecvStream,
}

impl Control {
    pub async fn open(connection: &Connection) -> anyhow::Result<Self> {
        let (mut send, recv) = connection.open_bi().await?;
        // The host only learns about a stream once something is sent on it.
        send.write_u16(0).await?;
        Ok(Self { send, recv })
    }

    pub async fn accept(connection: &Connection) -> anyhow::Result<Self> {
        let (send, mut recv) = connection.accept_bi().await?;
        anyhow::ensure!(recv.read_u16().await? == 0, "unexpected first message");
        Ok(Self { send, recv })
    }

    async fn send(&mut self, message: &Message) -> anyhow::Result<()> {
        let message = serde_json::to_vec(message)?;
        self.send.write_u16(message.len().try_into()?).await?;
        self.send.write_all(&message).await?;
        Ok(())
    }

    async fn recv(&mut self) -> anyhow::Result<Message> {
        let receiving = async {
            let length = usize::from(self.recv.read_u16().await?);
            anyhow::ensure!(length <= MAX_MESSAGE, "the message is too long");
            let mut message = vec![0; length];
            self.recv.read_exact(&mut message).await?;
            Ok(serde_json::from_slice(&message)?)
        };
        timeout(ANSWER_TIMEOUT, receiving)
            .await
            .context("the other device did not answer")?
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Message {
    /// What the sender knows about its router.
    Network {
        hard: Option<bool>,
        public: Option<SocketAddrV4>,
    },
    /// The hard side is ready for knocks.
    DoorsOpen,
    /// The guest's end of the tunnel, which Iroh has to be told by the host.
    Tunnel {
        port: u16,
    },
    GaveUp,
}

/// Look for a direct path as long as the connection lives.
pub(crate) async fn seek(
    connection: Connection,
    control: Option<Control>,
    endpoint: Endpoint,
    link: Arc<Link>,
    hosting: bool,
) {
    let token = token(&connection);
    let closed = connection.weak_handle().closed();
    // Holding on to the connection would keep it open.
    drop(connection);
    let guessing = async {
        let ready = async {
            sleep(FIRST_ATTEMPT).await;
            link.may_guess().await
        };
        tokio::select! {
            () = link.until(true) => {}
            allowed = ready => {
                if let (true, Some(control), Ok(token)) = (allowed, control, token) {
                    let guessed = guess(control, token, &endpoint, &link, hosting).await;
                    if let Err(error) = guessed {
                        tracing::debug!(%error, "no direct path was guessed");
                    }
                }
                link.exhausted();
            }
        }
        std::future::pending::<()>().await;
    };
    let retrying = async {
        // The guest is the one whose Iroh begins an attempt.
        if hosting {
            std::future::pending::<()>().await;
        }
        loop {
            link.until(false).await;
            let mut retries = RETRIES.iter();
            let mut pause = RETRIES[RETRIES.len() - 1];
            loop {
                pause = retries.next().copied().unwrap_or(pause);
                tokio::select! {
                    () = link.until(true) => break,
                    () = sleep(pause) => try_again(&endpoint).await,
                }
            }
        }
    };
    tokio::select! {
        _ = closed => {}
        () = guessing => {}
        () = retrying => {}
    }
    if let Some(guest) = link.announced.get() {
        endpoint.remove_external_addr(guest).await;
    }
}

async fn try_again(endpoint: &Endpoint) {
    tracing::debug!("trying again to connect directly");
    if !endpoint.remove_external_addr(&NOWHERE).await {
        endpoint.add_external_addr(NOWHERE).await;
    }
}

fn token(connection: &Connection) -> anyhow::Result<Token> {
    let mut token = [0; TOKEN_LENGTH];
    connection
        .export_keying_material(&mut token, b"punch port guessing", b"")
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    Ok(token)
}

/// Only returns if no path was guessed. A tunnel has to go on.
async fn guess(
    mut control: Control,
    token: Token,
    endpoint: &Endpoint,
    link: &Link,
    hosting: bool,
) -> anyhow::Result<()> {
    let found = tokio::select! {
        () = link.until(true) => return Ok(()),
        found = find(&mut control, token) => found,
    };
    match found {
        Ok(found) => use_path(found, control, endpoint, link, hosting).await,
        Err(error) => {
            let _ = control.send(&Message::GaveUp).await;
            Err(error)
        }
    }
}

async fn find(control: &mut Control, token: Token) -> anyhow::Result<Found> {
    let mapping = doctor::mapping().await;
    control
        .send(&Message::Network {
            hard: mapping.as_ref().and_then(|mapping| mapping.hard),
            public: mapping.as_ref().and_then(|mapping| mapping.public),
        })
        .await?;
    let Message::Network { hard, public } = control.recv().await? else {
        anyhow::bail!("unexpected message");
    };
    let ours = mapping.context("this network is unknown")?;
    let theirs = public.context("the other network is unknown")?;
    anyhow::ensure!(ours.public.is_some(), "no public address is known");
    // Never send so many packets into the network of this device.
    anyhow::ensure!(is_public(*theirs.ip()), "that is not a public address");
    let found = match (ours.hard, hard) {
        (Some(true), Some(false)) => {
            tracing::debug!("this router is hard: opening many ports");
            let doors = Doors::open(token, theirs).await?;
            control.send(&Message::DoorsOpen).await?;
            doors.chosen().await
        }
        (Some(false), Some(true)) => {
            tracing::debug!("the other router is hard: guessing one of its ports");
            let socket = same_port(&ours).await?;
            let Message::DoorsOpen = control.recv().await? else {
                anyhow::bail!("the other device gave up");
            };
            guess::knock(socket, token, *theirs.ip(), theirs.port()).await
        }
        _ => anyhow::bail!("guessing needs one normal and one hard router"),
    };
    found.context("no open port was found")
}

fn is_public(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    let shared = first == 100 && (64..128).contains(&second);
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_unspecified()
        || first >= 224 // Multicast and reserved
        || first == 0
        || shared)
}

/// The router keeps the public address of a port for a while, so a new socket
/// with the same port has the address that was just found out.
async fn same_port(mapping: &Mapping) -> anyhow::Result<tokio::net::UdpSocket> {
    let mut attempts = 0;
    let socket = loop {
        match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, mapping.port)) {
            Ok(socket) => break socket,
            Err(error) if attempts == 20 => return Err(error.into()),
            Err(_) => attempts += 1,
        }
        // Iroh may still be closing the one before.
        sleep(Duration::from_millis(50)).await;
    };
    socket.set_nonblocking(true)?;
    Ok(tokio::net::UdpSocket::from_std(socket)?)
}

async fn use_path(
    found: Found,
    mut control: Control,
    endpoint: &Endpoint,
    link: &Link,
    hosting: bool,
) -> anyhow::Result<()> {
    let iroh = endpoint
        .bound_sockets()
        .into_iter()
        .find(SocketAddr::is_ipv4)
        .context("Iroh has no IPv4 socket")?;
    let tunnel = Tunnel::new(found, iroh.port()).await?;
    link.guessed.store(tunnel.port, Ordering::Relaxed);
    control.send(&Message::Tunnel { port: tunnel.port }).await?;
    let finding = async {
        let Message::Tunnel { port } = control.recv().await? else {
            anyhow::bail!("the other device found no open port");
        };
        if hosting {
            // Iroh sends this address to the guest, whose Iroh then finds the
            // guest's own end of the tunnel there.
            let guest = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            let _ = link.announced.set(guest);
            endpoint.add_external_addr(guest).await;
        }
        tracing::debug!("guessed a port");
        if timeout(SETTLING, link.until(true)).await.is_err() {
            link.exhausted();
        }
        std::future::pending::<anyhow::Result<()>>().await
    };
    tokio::select! {
        never = tunnel.run() => match never {},
        failed = finding => failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_knocked_on() {
        for (address, public) in [
            ("8.8.8.8", true),
            ("100.63.0.1", true),
            ("100.64.0.1", false),
            ("192.168.1.1", false),
            ("10.0.0.1", false),
            ("127.0.0.1", false),
            ("169.254.1.1", false),
            ("0.0.0.0", false),
            ("224.0.0.1", false),
            ("255.255.255.255", false),
        ] {
            assert_eq!(is_public(address.parse().unwrap()), public, "{address}");
        }
    }

    #[tokio::test]
    async fn waiting_ends_when_a_path_is_found_or_hope_is_lost() {
        let long = Duration::from_secs(60);
        let link = Link::default();
        assert!(!link.direct(Duration::ZERO).await);
        link.exhausted();
        assert!(!link.direct(long).await);
        // Only allowed to be direct: then it is worth waiting on.
        assert!(!link.direct_despite_all(Duration::from_millis(10)).await);
        link.set_direct(true);
        assert!(link.direct(long).await);
        assert!(link.direct_despite_all(long).await);
    }

    #[test]
    fn only_the_tunnel_counts_as_guessed() {
        let link = Link::default();
        let tunnel = "127.0.0.1:4000".parse().unwrap();
        assert!(!link.is_guessed(&tunnel));
        link.guessed.store(4000, Ordering::Relaxed);
        assert!(link.is_guessed(&tunnel));
        assert!(!link.is_guessed(&"127.0.0.1:4001".parse().unwrap()));
        assert!(!link.is_guessed(&"192.0.2.1:4000".parse().unwrap()));
    }
}
