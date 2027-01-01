//! punch forward — use a port of one device from another device.
//!
//! Every TCP connection is one QUIC stream, and every UDP packet is one QUIC
//! datagram. The host decides the port when it makes the code. The guest never
//! names a port, so it cannot ask for a different one.

use super::peer::{self, check_uses, Ending, Hosting, Joined, Patience, Purpose, CLOSE_DONE};
use crate::code::PairingCode;
use crate::{Failure, FailureKind, OperationContext, SessionEvent};
use anyhow::Context;
use bytes::Bytes;
use data_encoding::HEXLOWER;
use iroh::endpoint::{Connection, ReadError, RecvStream, SendDatagramError, SendStream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::convert::Infallible;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{watch, Semaphore};
use tokio::task::JoinSet;

/// TCP connections open at the same time in one session.
pub const MAX_STREAMS: usize = 50;
const COPY_BUFFER: usize = 64 * 1024;
const UDP_BUFFER: usize = 65535;
/// A new stream is invisible to the host until it carries something, and some
/// services wait for the server to speak first. So the guest says hello.
const OPENING: u8 = 1;
const OPENING_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_millis(50);
const STREAM_BROKEN: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ForwardProtocol {
    Tcp,
    Udp,
    Both,
}

impl ForwardProtocol {
    pub fn tcp(self) -> bool {
        self != Self::Udp
    }

    pub fn udp(self) -> bool {
        self != Self::Tcp
    }
}

impl std::fmt::Display for ForwardProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::Tcp => "TCP",
            Self::Udp => "UDP",
            Self::Both => "TCP+UDP",
        })
    }
}

/// What the host offers. The guest sees it before deciding to connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardOffer {
    pub port: u16,
    pub protocol: ForwardProtocol,
    /// Whether the code works for more than one session.
    pub reusable: bool,
}

impl ForwardOffer {
    fn code_type(&self) -> &'static str {
        crate::code_type(self.reusable)
    }
}

// ─── HOST ────────────────────────────────────────────────────────────────────

/// The side whose port is used, once its code is ready to share.
pub struct ForwardHost {
    hosting: Hosting,
    offer: ForwardOffer,
    uses: u32,
    context: OperationContext,
}

impl ForwardHost {
    pub async fn open(
        server: &str,
        port: u16,
        protocol: ForwardProtocol,
        uses: u32,
        context: OperationContext,
    ) -> anyhow::Result<Self> {
        check_uses(uses)?;
        anyhow::ensure!(port != 0, "port must be between 1 and 65535");
        Ok(Self {
            hosting: Hosting::open(server, Purpose::Forward, &context).await?,
            offer: ForwardOffer {
                port,
                protocol,
                reusable: uses > 1,
            },
            uses,
            context,
        })
    }

    pub fn code(&self) -> &PairingCode {
        self.hosting.code()
    }

    /// Serve every session the code allows, one after another. A session that
    /// breaks off does not count, so its guest can come back with the same
    /// code. Cancelling during a session is the normal way to stop.
    pub async fn run(mut self) -> anyhow::Result<()> {
        let result = self.serve().await;
        self.hosting.close().await;
        result
    }

    async fn serve(&mut self) -> anyhow::Result<()> {
        let mut remaining = self.uses;
        while remaining > 0 {
            let connection = self
                .hosting
                .next(&self.offer, Patience::None, &self.context)
                .await?;
            let host = self.hosting.id();
            let session = host_session(&connection, &self.offer, &host, &self.context);
            let ending = self.hosting.while_hosting(session).await?;
            if self.context.cancellation_token().is_cancelled() {
                return Ok(());
            }
            match ending {
                Ending::Finished | Ending::Failed => {
                    remaining -= 1;
                    self.context.emit(SessionEvent::State {
                        state: "peer_left".into(),
                    });
                }
                Ending::Declined if self.uses == 1 => {
                    anyhow::bail!(Failure::new(
                        FailureKind::Declined,
                        "the other device declined the connection"
                    ))
                }
                Ending::Declined => self.warn("A device declined the connection."),
                Ending::Lost => {
                    self.context.emit(SessionEvent::State {
                        state: "connection_lost".into(),
                    });
                    self.warn(
                        "The connection was lost. The code still works: the other device can \
                         run the same command again.",
                    );
                }
            }
        }
        Ok(())
    }

    fn warn(&self, message: &str) {
        self.context.emit(SessionEvent::Warning {
            message: message.into(),
        });
    }
}

/// One guest's session with its records in the local logs.
async fn host_session(
    connection: &Connection,
    offer: &ForwardOffer,
    host: &str,
    context: &OperationContext,
) -> anyhow::Result<Ending> {
    // A guest that declines connects only to say so.
    if let Some(Ending::Declined) = connection.close_reason().as_ref().map(Ending::of) {
        return Ok(Ending::Declined);
    }
    let started_at = chrono::Utc::now();
    let traffic = Arc::new(Traffic::default());
    let sharing = share_visibly(connection, offer, host, &|| true, &traffic, context);
    let ending = measured(sharing, &traffic, context).await;
    if ending != Ending::Declined {
        write_forward_log(entry("exposer", offer, host, started_at, &traffic)).await?;
    }
    Ok(ending)
}

/// Let a paired device use a port for as long as it is `allowed` to.
pub(crate) async fn share_with_device(
    connection: &Connection,
    offer: &ForwardOffer,
    device: &str,
    allowed: &(dyn Fn() -> bool + Sync),
    passed: &(dyn Fn(u64) + Sync),
    context: &OperationContext,
) -> anyhow::Result<()> {
    let started_at = chrono::Utc::now();
    let traffic = Arc::new(Traffic::default());
    // The other device could be removed at any moment, which drops this.
    let begun = entry("exposer", offer, device, started_at, &traffic).with(device);
    write_forward_log(begun).await?;
    tokio::select! {
        _ = share_visibly(connection, offer, device, allowed, &traffic, context) => {}
        never = measure(&traffic, |_, bytes| passed(bytes)) => match never {},
    }
    passed(traffic.news().1);
    let ended = entry("exposer", offer, device, started_at, &traffic).with(device);
    write_forward_log(ended).await
}

/// Use a port of a paired device.
pub(crate) async fn use_device_port(
    connection: &Connection,
    ports: &LocalPorts,
    offer: &ForwardOffer,
    device: &str,
    context: &OperationContext,
) -> anyhow::Result<()> {
    let started_at = chrono::Utc::now();
    let traffic = Arc::new(Traffic::default());
    let ending = measured(
        use_port(connection, ports, &traffic, context),
        &traffic,
        context,
    )
    .await;
    write_forward_log(entry("connector", offer, device, started_at, &traffic).with(device)).await?;
    match ending {
        Ending::Finished => Ok(()),
        Ending::Lost => {
            anyhow::bail!(Failure::new(FailureKind::Lost, "the connection was lost"))
        }
        Ending::Failed | Ending::Declined => {
            anyhow::bail!("the other device stopped sharing the port")
        }
    }
}

async fn share_visibly(
    connection: &Connection,
    offer: &ForwardOffer,
    host: &str,
    allowed: &(dyn Fn() -> bool + Sync),
    traffic: &Arc<Traffic>,
    context: &OperationContext,
) -> Ending {
    let id = uuid::Uuid::new_v4().to_string();
    let _listed = Listed(id.clone());
    crate::active_state::register_forward(crate::active_state::ActiveForward {
        id: id.clone(),
        port: offer.port,
        protocol: offer.protocol.to_string(),
        token_type: offer.code_type().to_string(),
        fingerprint: fingerprint(host),
        started_at: chrono::Utc::now().to_rfc3339(),
        stream_count: 0,
    })
    .await;
    tokio::select! {
        ending = share(connection, offer, allowed, traffic, context) => ending,
        never = report_streams(&id, traffic) => match never {},
    }
}

/// An entry among the active forwards, gone when this is, however that happens.
struct Listed(String);

impl Drop for Listed {
    fn drop(&mut self) {
        let id = std::mem::take(&mut self.0);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { crate::active_state::deregister_forward(&id).await });
        }
    }
}

async fn report_streams(id: &str, traffic: &Traffic) -> Infallible {
    let mut active = traffic.active.subscribe();
    while active.changed().await.is_ok() {
        let count = *active.borrow_and_update();
        crate::active_state::update_forward_streams(id, count).await;
    }
    std::future::pending().await
}

/// Give the connected device access to the offered port and nothing else.
async fn share(
    connection: &Connection,
    offer: &ForwardOffer,
    allowed: &(dyn Fn() -> bool + Sync),
    traffic: &Arc<Traffic>,
    context: &OperationContext,
) -> Ending {
    peer::make_room(connection, MAX_STREAMS + 1);
    let mut tunnels = JoinSet::new();
    let streams = async {
        let slots = Arc::new(Semaphore::new(MAX_STREAMS));
        loop {
            while tunnels.try_join_next().is_some() {}
            let Ok((send, recv)) = connection.accept_bi().await else {
                return std::future::pending::<Infallible>().await;
            };
            let slot = Arc::clone(&slots).try_acquire_owned();
            let (true, Ok(slot)) = (offer.protocol.tcp() && allowed(), slot) else {
                tracing::warn!("refused a connection to port {}", offer.port);
                break_streams(send, recv);
                continue;
            };
            let (port, traffic, context) = (offer.port, Arc::clone(traffic), context.clone());
            tunnels.spawn(async move {
                let _slot = slot;
                accept_tunnel(port, send, recv, &traffic, &context).await;
            });
        }
    };
    let packets = async {
        if offer.protocol.udp() {
            match UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await {
                Ok(socket) => host_packets(connection, &socket, offer.port, traffic).await,
                Err(error) => tracing::warn!(%error, "UDP forwarding is not available"),
            }
        }
        std::future::pending::<Infallible>().await
    };
    let ending = until_over(connection, streams, packets, context).await;
    drain(tunnels).await;
    ending
}

/// How often somebody hears how much went through.
const MEASURING: Duration = Duration::from_secs(1);

/// Tells what is new, as long as there is something new.
async fn measure(traffic: &Traffic, tell: impl Fn(u32, u64)) -> Infallible {
    let mut shown = 0;
    loop {
        tokio::time::sleep(MEASURING).await;
        let (streams, bytes) = traffic.news();
        if bytes > 0 || streams != shown {
            tell(streams, bytes);
            shown = streams;
        }
    }
}

/// `work`, while the events of this session tell how much goes through.
async fn measured(
    work: impl std::future::Future<Output = Ending>,
    traffic: &Traffic,
    context: &OperationContext,
) -> Ending {
    let tell = |streams, bytes| context.emit(SessionEvent::ForwardTraffic { streams, bytes });
    let ending = tokio::select! {
        ending = work => ending,
        never = measure(traffic, tell) => match never {},
    };
    tell(0, traffic.news().1);
    ending
}

/// The connection is over, so every tunnel is about to notice. Let them reset
/// their TCP connection: just dropping it would look like a normal end.
async fn drain(mut tunnels: JoinSet<()>) {
    let finished = async { while tunnels.join_next().await.is_some() {} };
    let _ = tokio::time::timeout(Duration::from_secs(1), finished).await;
}

async fn until_over(
    connection: &Connection,
    streams: impl std::future::Future<Output = Infallible>,
    packets: impl std::future::Future<Output = Infallible>,
    context: &OperationContext,
) -> Ending {
    let cancellation = context.cancellation_token();
    tokio::select! {
        reason = connection.closed() => Ending::of(&reason),
        _ = cancellation.cancelled() => {
            connection.close(CLOSE_DONE.into(), b"forward stopped");
            Ending::Finished
        }
        never = streams => match never {},
        never = packets => match never {},
    }
}

async fn accept_tunnel(
    port: u16,
    send: SendStream,
    mut recv: RecvStream,
    traffic: &Traffic,
    context: &OperationContext,
) {
    let opening = tokio::time::timeout(OPENING_TIMEOUT, recv.read_u8()).await;
    if !matches!(opening, Ok(Ok(OPENING))) {
        return break_streams(send, recv);
    }
    match connect_loopback(port).await {
        Ok(tcp) => tunnel(tcp, send, recv, traffic, context).await,
        Err(error) => {
            tracing::warn!("{}", crate::safety::explain(&error));
            break_streams(send, recv);
        }
    }
}

/// Tries IPv4 and then IPv6: tools like Vite often listen on `[::1]` only.
async fn connect_loopback(port: u16) -> anyhow::Result<TcpStream> {
    let addresses = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ];
    TcpStream::connect(&addresses[..])
        .await
        .with_context(|| format!("nothing is listening on port {port} of this device"))
}

async fn host_packets(connection: &Connection, socket: &UdpSocket, port: u16, traffic: &Traffic) {
    let service = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let outgoing = async {
        let mut buffer = vec![0u8; UDP_BUFFER];
        loop {
            let (count, from) = receive_packet(socket, &mut buffer).await;
            if from == service && !send_packet(connection, &buffer[..count], traffic) {
                return;
            }
        }
    };
    let incoming = async {
        while let Ok(packet) = connection.read_datagram().await {
            traffic.add(packet.len());
            // A service that is not running yet must not end the forwarding.
            if let Err(error) = socket.send_to(&packet, service).await {
                tracing::debug!(%error, "a UDP packet could not be delivered");
            }
        }
    };
    tokio::join!(outgoing, incoming);
}

// ─── GUEST ───────────────────────────────────────────────────────────────────

/// The side that typed the code: paired and told about the port, but not
/// connected yet.
pub struct ForwardGuest {
    joined: Joined<ForwardOffer>,
    context: OperationContext,
}

impl ForwardGuest {
    pub async fn open(server: &str, code: &str, context: OperationContext) -> anyhow::Result<Self> {
        let joined = Joined::open(server, code, Purpose::Forward, &context).await?;
        Ok(Self::new(joined, context))
    }

    pub(crate) fn new(joined: Joined<ForwardOffer>, context: OperationContext) -> Self {
        Self { joined, context }
    }

    pub fn offer(&self) -> &ForwardOffer {
        &self.joined.details
    }

    pub async fn decline(self) -> anyhow::Result<()> {
        let now = chrono::Utc::now();
        let host = self.joined.peer_id();
        let record = entry(
            "connector_rejected",
            self.offer(),
            &host,
            now,
            &Traffic::default(),
        );
        write_forward_log(record).await?;
        self.joined.decline(&self.context).await
    }

    /// Reserve the local port before connecting, so that a port that is taken
    /// does not cost the host anything. Without a port, a free one is chosen.
    pub async fn bind(self, port: Option<u16>) -> anyhow::Result<BoundForward> {
        let ports = LocalPorts::bind(self.offer().protocol, port).await?;
        Ok(BoundForward { guest: self, ports })
    }
}

pub struct BoundForward {
    guest: ForwardGuest,
    ports: LocalPorts,
}

impl BoundForward {
    pub fn local_port(&self) -> u16 {
        self.ports.port
    }

    /// Forward until either side stops or the connection is lost.
    pub async fn run(self) -> anyhow::Result<()> {
        let Self { guest, ports } = self;
        let context = &guest.context;
        let offer = *guest.offer();
        let started_at = chrono::Utc::now();
        let traffic = Arc::new(Traffic::default());
        let connection = guest.joined.connect(context).await?;
        context.emit(SessionEvent::ForwardReady {
            local_port: ports.port,
            remote_port: offer.port,
            protocol: offer.protocol,
        });
        let using = use_port(&connection, &ports, &traffic, context);
        let ending = measured(using, &traffic, context).await;
        let host = guest.joined.peer_id();
        write_forward_log(entry("connector", &offer, &host, started_at, &traffic)).await?;
        guest.joined.close().await;
        match ending {
            Ending::Finished => Ok(()),
            Ending::Lost => {
                anyhow::bail!(Failure::new(
                    FailureKind::Lost,
                    "the connection was lost; run the same command again to reconnect"
                ))
            }
            Ending::Failed | Ending::Declined => {
                anyhow::bail!("the other device ended the connection")
            }
        }
    }
}

/// Local ports of the guest, open to programs on this device only.
pub(crate) struct LocalPorts {
    tcp: Option<TcpListener>,
    udp: Option<UdpSocket>,
    pub port: u16,
}

impl LocalPorts {
    pub async fn bind(protocol: ForwardProtocol, wanted: Option<u16>) -> anyhow::Result<Self> {
        let mut attempts = 0;
        let mut port = wanted.unwrap_or(0);
        loop {
            attempts += 1;
            match Self::try_bind(protocol, port).await {
                Ok(ports) => return Ok(ports),
                // A port that is free for TCP can be taken for UDP. Windows
                // hands out TCP ports in order and reserves long runs of them
                // for one of the two, so asking it again can fail for hundreds
                // of ports. Try random ones instead.
                Err(_) if wanted.is_none() && attempts < 250 => {
                    port = rand::random_range(49152..=u16::MAX);
                }
                Err(error) => {
                    return Err(error).with_context(|| match wanted {
                        Some(port) => format!("could not use local port {port}"),
                        None => "could not find a free local port".into(),
                    })
                }
            }
        }
    }

    async fn try_bind(protocol: ForwardProtocol, mut port: u16) -> std::io::Result<Self> {
        let mut tcp = None;
        let mut udp = None;
        if protocol.tcp() {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
            port = listener.local_addr()?.port();
            tcp = Some(listener);
        }
        if protocol.udp() {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).await?;
            port = socket.local_addr()?.port();
            udp = Some(socket);
        }
        Ok(Self { tcp, udp, port })
    }
}

async fn use_port(
    connection: &Connection,
    ports: &LocalPorts,
    traffic: &Arc<Traffic>,
    context: &OperationContext,
) -> Ending {
    peer::make_room(connection, MAX_STREAMS + 1);
    let mut tunnels = JoinSet::new();
    let streams = async {
        let Some(listener) = &ports.tcp else {
            return std::future::pending::<Infallible>().await;
        };
        let slots = Arc::new(Semaphore::new(MAX_STREAMS));
        loop {
            while tunnels.try_join_next().is_some() {}
            let tcp = match listener.accept().await {
                Ok((tcp, _)) => tcp,
                Err(error) => {
                    tracing::warn!(%error, "a local connection could not be accepted");
                    tokio::time::sleep(RETRY_DELAY).await;
                    continue;
                }
            };
            let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
                tracing::warn!("refused a local connection: {MAX_STREAMS} are already open");
                continue;
            };
            let (connection, traffic, context) =
                (connection.clone(), Arc::clone(traffic), context.clone());
            tunnels.spawn(async move {
                let _slot = slot;
                let opening = async {
                    let (mut send, recv) = connection.open_bi().await?;
                    send.write_u8(OPENING).await?;
                    anyhow::Ok((send, recv))
                };
                match opening.await {
                    Ok((send, recv)) => tunnel(tcp, send, recv, &traffic, &context).await,
                    Err(error) => tracing::debug!(%error, "could not open a stream"),
                }
            });
        }
    };
    let packets = async {
        if let Some(socket) = &ports.udp {
            guest_packets(connection, socket, traffic).await;
        }
        std::future::pending::<Infallible>().await
    };
    let ending = until_over(connection, streams, packets, context).await;
    drain(tunnels).await;
    ending
}

/// Replies go to the first local program that sent something. A packet does not
/// say whom it is for, so other programs are ignored instead of being mixed up.
async fn guest_packets(connection: &Connection, socket: &UdpSocket, traffic: &Traffic) {
    let program = Mutex::new(None::<SocketAddr>);
    let outgoing = async {
        let mut buffer = vec![0u8; UDP_BUFFER];
        loop {
            let (count, from) = receive_packet(socket, &mut buffer).await;
            let known = *program.lock().unwrap().get_or_insert(from);
            if known == from && !send_packet(connection, &buffer[..count], traffic) {
                return;
            }
        }
    };
    let incoming = async {
        while let Ok(packet) = connection.read_datagram().await {
            let known = *program.lock().unwrap();
            if let Some(program) = known {
                traffic.add(packet.len());
                if let Err(error) = socket.send_to(&packet, program).await {
                    tracing::debug!(%error, "a UDP packet could not be delivered");
                }
            }
        }
    };
    tokio::join!(outgoing, incoming);
}

// ─── BOTH SIDES ──────────────────────────────────────────────────────────────

#[derive(Default)]
struct Traffic {
    opened: AtomicU32,
    active: watch::Sender<u32>,
    bytes: AtomicU64,
    /// How many of them somebody has heard about.
    told: AtomicU64,
}

impl Traffic {
    fn add(&self, count: usize) {
        self.bytes.fetch_add(count as u64, Ordering::Relaxed);
    }

    /// Open connections, and the bytes since the last time.
    fn news(&self) -> (u32, u64) {
        let bytes = self.bytes.load(Ordering::Relaxed);
        let told = self.told.swap(bytes, Ordering::Relaxed);
        (*self.active.borrow(), bytes - told)
    }

    fn open(&self, context: &OperationContext) -> OpenTunnel<'_> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        self.active.send_modify(|count| *count += 1);
        context.emit(SessionEvent::ForwardStream {
            count: *self.active.borrow(),
        });
        OpenTunnel(self)
    }
}

struct OpenTunnel<'a>(&'a Traffic);

impl Drop for OpenTunnel<'_> {
    fn drop(&mut self) {
        self.0.active.send_modify(|count| *count -= 1);
    }
}

/// Copy both ways until both ends are done. If anything breaks, both ends learn
/// that it broke: a cut-off download must not look like a complete one.
async fn tunnel(
    mut tcp: TcpStream,
    mut send: SendStream,
    mut recv: RecvStream,
    traffic: &Traffic,
    context: &OperationContext,
) {
    let _open = traffic.open(context);
    // Small messages matter more here than a few saved packets.
    let _ = tcp.set_nodelay(true);
    let copying = {
        let (mut read, mut write) = tcp.split();
        let outgoing = async {
            let mut buffer = vec![0u8; COPY_BUFFER];
            loop {
                let count = read.read(&mut buffer).await?;
                if count == 0 {
                    send.finish()?;
                    return anyhow::Ok(());
                }
                send.write_all(&buffer[..count]).await?;
                traffic.add(count);
            }
        };
        let incoming = async {
            let mut buffer = vec![0u8; COPY_BUFFER];
            while let Some(count) = recv.read(&mut buffer).await? {
                write.write_all(&buffer[..count]).await?;
                traffic.add(count);
            }
            write.shutdown().await?;
            anyhow::Ok(())
        };
        tokio::try_join!(outgoing, incoming)
    };
    if let Err(error) = copying {
        if !matches!(error.downcast_ref(), Some(ReadError::ConnectionLost(_))) {
            tracing::debug!(%error, "a forwarded connection ended early");
        }
        reset(tcp);
        break_streams(send, recv);
    }
}

/// Close with an error instead of a normal end.
#[allow(deprecated)] // the warning is about waiting, and zero does not wait
fn reset(tcp: TcpStream) {
    let _ = tcp.set_linger(Some(Duration::ZERO));
}

fn break_streams(mut send: SendStream, mut recv: RecvStream) {
    let _ = send.reset(STREAM_BROKEN.into());
    let _ = recv.stop(STREAM_BROKEN.into());
}

async fn receive_packet(socket: &UdpSocket, buffer: &mut [u8]) -> (usize, SocketAddr) {
    loop {
        match socket.recv_from(buffer).await {
            Ok(received) => return received,
            // Windows reports an earlier packet that nobody wanted here.
            Err(error) => {
                tracing::debug!(%error, "UDP receive failed");
                tokio::time::sleep(RETRY_DELAY).await;
            }
        }
    }
}

/// False when the connection is over. Packets that do not fit are dropped, as
/// any network may do.
fn send_packet(connection: &Connection, packet: &[u8], traffic: &Traffic) -> bool {
    match connection.send_datagram(Bytes::copy_from_slice(packet)) {
        Ok(()) => {
            traffic.add(packet.len());
            true
        }
        Err(SendDatagramError::TooLarge) => {
            tracing::warn!(
                "dropped a UDP packet of {} bytes; this connection carries up to {}",
                packet.len(),
                connection.max_datagram_size().unwrap_or(0)
            );
            true
        }
        Err(_) => false,
    }
}

// ─── AUDIT LOG ───────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
struct ForwardAuditEntry {
    timestamp: chrono::DateTime<chrono::Utc>,
    role: String,
    port: u16,
    protocol: String,
    token_type: String,
    fingerprint: String,
    streams_opened: u32,
    bytes_forwarded: u64,
    ended_at: chrono::DateTime<chrono::Utc>,
    /// The name of the paired device. Empty if a code was used.
    #[serde(default)]
    device: String,
}

impl ForwardAuditEntry {
    fn with(mut self, device: &str) -> Self {
        self.device = device.to_string();
        self
    }
}

/// A short, readable form of the host's public key.
fn fingerprint(host: &str) -> String {
    let hash = HEXLOWER.encode(&Sha256::digest(host.as_bytes()));
    format!("{}-{}-{}", &hash[0..4], &hash[4..8], &hash[8..12])
}

fn entry(
    role: &str,
    offer: &ForwardOffer,
    host: &str,
    started_at: chrono::DateTime<chrono::Utc>,
    traffic: &Traffic,
) -> ForwardAuditEntry {
    ForwardAuditEntry {
        timestamp: started_at,
        role: role.to_string(),
        port: offer.port,
        protocol: offer.protocol.to_string(),
        token_type: offer.code_type().to_string(),
        fingerprint: fingerprint(host),
        streams_opened: traffic.opened.load(Ordering::Relaxed),
        bytes_forwarded: traffic.bytes.load(Ordering::Relaxed),
        ended_at: chrono::Utc::now(),
        device: String::new(),
    }
}

async fn write_forward_log(entry: ForwardAuditEntry) -> anyhow::Result<()> {
    crate::logger::append_log("forward.json", entry).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peer::testing::connected;
    use crate::peer::CLOSE_DECLINED;
    use iroh::endpoint::Endpoint;
    use tokio::task::JoinHandle;

    async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(20), future)
            .await
            .expect("timed out")
    }

    struct Forwarding {
        port: u16,
        guest: Connection,
        hosted: Arc<Traffic>,
        host: JoinHandle<Ending>,
        used: JoinHandle<Ending>,
        stop_host: OperationContext,
        _endpoints: (Endpoint, Endpoint),
    }

    /// Both halves of a session, without the logs in the home folder.
    async fn forward(service: u16, protocol: ForwardProtocol) -> Forwarding {
        let (host_endpoint, host, guest_endpoint, guest) = connected(Purpose::Forward).await;
        let offer = ForwardOffer {
            port: service,
            protocol,
            reusable: false,
        };
        let ports = LocalPorts::bind(protocol, None).await.unwrap();
        let port = ports.port;
        let hosted = Arc::new(Traffic::default());
        let stop_host = OperationContext::default();
        let (traffic, context) = (Arc::clone(&hosted), stop_host.clone());
        let host =
            tokio::spawn(async move { share(&host, &offer, &|| true, &traffic, &context).await });
        let connection = guest.clone();
        let used = tokio::spawn(async move {
            use_port(
                &connection,
                &ports,
                &Arc::default(),
                &OperationContext::default(),
            )
            .await
        });
        Forwarding {
            port,
            guest,
            hosted,
            host,
            used,
            stop_host,
            _endpoints: (host_endpoint, guest_endpoint),
        }
    }

    async fn service() -> (TcpListener, u16) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    async fn connect(port: u16) -> TcpStream {
        TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap()
    }

    /// For a connection that Punch may reset at once. The reset can be there
    /// before connecting has returned. Linux and macOS then report it here.
    async fn connect_or_reset(port: u16) -> std::io::Result<TcpStream> {
        let result = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await;
        if let Err(error) = &result {
            assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
        }
        result
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn requests_and_replies_arrive_whole_on_many_connections() {
        let (listener, port) = service().await;
        // Reads the whole request, then answers: this needs half-close to work.
        tokio::spawn(async move {
            loop {
                let (mut tcp, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    tcp.read_to_end(&mut request).await.unwrap();
                    request.reverse();
                    tcp.write_all(&request).await.unwrap();
                });
            }
        });
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let mut clients = JoinSet::new();
        for index in 0..20usize {
            let port = forwarding.port;
            clients.spawn(async move {
                let request: Vec<u8> = (0..100_000 + index).map(|i| (i * index) as u8).collect();
                let mut tcp = connect(port).await;
                let (mut read, mut write) = tcp.split();
                let mut reply = Vec::new();
                tokio::try_join!(
                    async {
                        write.write_all(&request).await?;
                        write.shutdown().await
                    },
                    read.read_to_end(&mut reply)
                )
                .unwrap();
                reply.reverse();
                assert!(reply == request);
            });
        }
        within(async { while clients.join_next().await.transpose().unwrap().is_some() {} }).await;
        assert_eq!(forwarding.hosted.opened.load(Ordering::Relaxed), 20);
        let expected = 2 * (0..20u64).map(|index| 100_000 + index).sum::<u64>();
        assert_eq!(forwarding.hosted.bytes.load(Ordering::Relaxed), expected);
        let mut active = forwarding.hosted.active.subscribe();
        within(active.wait_for(|count| *count == 0)).await.unwrap();

        // The host stops, and the guest learns that this was on purpose.
        forwarding.stop_host.cancellation_token().cancel();
        assert_eq!(within(forwarding.host).await.unwrap(), Ending::Finished);
        assert_eq!(within(forwarding.used).await.unwrap(), Ending::Finished);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_service_may_speak_first() {
        let (listener, port) = service().await;
        tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            tcp.write_all(b"welcome").await.unwrap();
            std::future::pending::<()>().await;
        });
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let mut client = connect(forwarding.port).await;
        let mut greeting = [0; 7];
        within(client.read_exact(&mut greeting)).await.unwrap();
        assert_eq!(&greeting, b"welcome");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_broken_connection_does_not_look_like_a_finished_one() {
        let (listener, port) = service().await;
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let mut client = connect(forwarding.port).await;
        let (mut tcp, _) = within(listener.accept()).await.unwrap();
        tcp.write_all(b"half").await.unwrap();
        let mut start = [0; 4];
        within(client.read_exact(&mut start)).await.unwrap();
        reset(tcp);
        let mut rest = Vec::new();
        assert!(within(client.read_to_end(&mut rest)).await.is_err());

        // Nothing is listening any more. Again an error, not an empty answer.
        drop(listener);
        let answer = async {
            let mut client = connect_or_reset(forwarding.port).await?;
            client.read_to_end(&mut rest).await
        };
        assert!(within(answer).await.is_err());
        assert!(rest.is_empty());
        assert!(!forwarding.host.is_finished());

        // The host stops in the middle of a download.
        let (listener, port) = service().await;
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let mut client = connect(forwarding.port).await;
        let (mut tcp, _) = within(listener.accept()).await.unwrap();
        tcp.write_all(b"half").await.unwrap();
        within(client.read_exact(&mut start)).await.unwrap();
        forwarding.stop_host.cancellation_token().cancel();
        assert!(within(client.read_to_end(&mut rest)).await.is_err());
        assert!(within(tcp.read_to_end(&mut rest)).await.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guest_gets_only_what_was_offered() {
        let (listener, port) = service().await;
        // Only UDP was offered, so a stream to the same port is refused.
        let forwarding = forward(port, ForwardProtocol::Udp).await;
        let (mut send, mut recv) = forwarding.guest.open_bi().await.unwrap();
        send.write_u8(OPENING).await.unwrap();
        assert!(within(recv.read_u8()).await.is_err());
        let nobody = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(nobody.is_err(), "the service was reached");

        // Streams that never say hello do not reach the service either.
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let (mut send, mut recv) = forwarding.guest.open_bi().await.unwrap();
        send.write_u8(OPENING + 1).await.unwrap();
        assert!(within(recv.read_u8()).await.is_err());
        let nobody = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(nobody.is_err(), "the service was reached");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_number_of_open_connections_is_limited() {
        let (listener, port) = service().await;
        tokio::spawn(async move {
            loop {
                let (mut tcp, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    tcp.write_all(b"!").await.unwrap();
                    let _ = tcp.read_u8().await;
                });
            }
        });
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let mut clients = Vec::new();
        for _ in 0..MAX_STREAMS {
            let mut client = connect(forwarding.port).await;
            within(client.read_u8()).await.unwrap();
            clients.push(client);
        }
        let mut extra = connect(forwarding.port).await;
        assert!(within(extra.read_u8()).await.is_err());
        // The host has its own limit, for guests that ignore theirs.
        let (mut send, mut recv) = forwarding.guest.open_bi().await.unwrap();
        send.write_u8(OPENING).await.unwrap();
        assert!(within(recv.read_u8()).await.is_err());

        // A connection that ends makes room for another, once the host knows.
        clients.pop();
        let greeting = || async { connect_or_reset(forwarding.port).await?.read_u8().await };
        within(async {
            while greeting().await.is_err() {
                tokio::time::sleep(RETRY_DELAY).await;
            }
        })
        .await;
    }

    /// Downloads that are paused must not hold up everything else.
    #[tokio::test(flavor = "multi_thread")]
    async fn connections_that_nobody_reads_leave_room_for_others() {
        let (listener, port) = service().await;
        tokio::spawn(async move {
            loop {
                let (mut tcp, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let piece = vec![7; 256 * 1024];
                    while tcp.write_all(&piece).await.is_ok() {}
                });
            }
        });
        let forwarding = forward(port, ForwardProtocol::Tcp).await;
        let mut stuck = Vec::new();
        for _ in 0..12 {
            stuck.push(connect(forwarding.port).await);
        }
        // Until as much as possible waits for them.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let mut other = connect(forwarding.port).await;
        let mut enough = vec![0; 4 * 1024 * 1024];
        within(other.read_exact(&mut enough)).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn udp_survives_large_packets_and_a_service_that_starts_late() {
        let reserved = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = reserved.local_addr().unwrap().port();
        drop(reserved);
        let forwarding = forward(port, ForwardProtocol::Both).await;
        let to = (Ipv4Addr::LOCALHOST, forwarding.port);
        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        for _ in 0..3 {
            client.send_to(b"nobody is there yet", to).await.unwrap();
        }
        // Too large for Punch to forward. macOS itself refuses more than 9,216 bytes.
        client.send_to(&[7; 9_000], to).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;

        let echo = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        tokio::spawn(async move {
            let mut buffer = [0; 2048];
            loop {
                if let Ok((count, from)) = echo.recv_from(&mut buffer).await {
                    echo.send_to(&buffer[..count], from).await.unwrap();
                }
            }
        });
        // The tests of `guess.rs` knock on many ports of this computer.
        async fn answer(socket: &UdpSocket, port: u16) -> Vec<u8> {
            let mut buffer = [0; 2048];
            loop {
                if let Ok((count, from)) = socket.recv_from(&mut buffer).await {
                    if from == (Ipv4Addr::LOCALHOST, port).into() {
                        return buffer[..count].to_vec();
                    }
                }
            }
        }
        for size in [1, 1000] {
            client.send_to(&vec![8; size], to).await.unwrap();
            let answer = within(answer(&client, forwarding.port)).await;
            assert_eq!(answer, vec![8; size]);
        }

        // Another local program neither gets the replies nor takes over.
        let other = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        other.send_to(b"other", to).await.unwrap();
        let reply = answer(&other, forwarding.port);
        let nothing = tokio::time::timeout(Duration::from_millis(200), reply).await;
        assert!(nothing.is_err());
        client.send_to(b"still mine", to).await.unwrap();
        let answer = within(answer(&client, forwarding.port)).await;
        assert_eq!(answer, b"still mine");
    }

    #[tokio::test]
    async fn local_services_are_found_on_ipv6_too() {
        let Ok(listener) = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).await else {
            return;
        };
        let port = listener.local_addr().unwrap().port();
        let (connected, accepted) = tokio::join!(connect_loopback(port), listener.accept());
        connected.unwrap();
        accepted.unwrap();
    }

    #[tokio::test]
    async fn a_local_port_that_is_taken_is_reported() {
        let (_listener, port) = service().await;
        let error = LocalPorts::bind(ForwardProtocol::Both, Some(port))
            .await
            .err()
            .unwrap();
        assert!(error.to_string().contains(&port.to_string()));
        let ports = LocalPorts::bind(ForwardProtocol::Both, None).await.unwrap();
        let udp = ports.udp.unwrap().local_addr().unwrap();
        assert_eq!(udp, ports.tcp.unwrap().local_addr().unwrap());
        assert_eq!(udp.port(), ports.port);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guest_that_declines_is_recognised() {
        let (_a, host, _b, guest) = connected(Purpose::Forward).await;
        guest.close(CLOSE_DECLINED.into(), b"declined");
        let offer = ForwardOffer {
            port: 1,
            protocol: ForwardProtocol::Tcp,
            reusable: false,
        };
        let context = OperationContext::default();
        let ending = within(share(&host, &offer, &|| true, &Arc::default(), &context)).await;
        assert_eq!(ending, Ending::Declined);
    }
}
