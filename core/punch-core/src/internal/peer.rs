//! Direct connections between two devices that have been paired by a code.
//!
//! Pairing gives each device the other's endpoint key. From then on the
//! connection itself is authenticated: the guest only reaches the host's key,
//! and the host turns away every connection that is not the guest's key.

use super::code::PairingCode;
use super::direct::{Control, Link};
use super::doctor;
use super::path::{Start, Watches};
use super::rendezvous::{self, Host, Paired};
use crate::{ConnectionKind, Failure, FailureKind, OperationContext, SessionEvent};
use anyhow::Context;
use data_encoding::BASE64;
use futures_util::stream::{FuturesUnordered, StreamExt};
use iroh::endpoint::{
    presets, Builder, Connection, ConnectionError, Endpoint, PortmapperConfig, QuicTransportConfig,
    RelayMode,
};
use iroh::{EndpointAddr, EndpointId, RelayMap, RelayUrl, TransportAddr, Watcher};
use noq_proto::congestion::Bbr3Config;
#[cfg(feature = "nat-lab")]
use noq_proto::congestion::{Controller, ControllerFactory, ControllerMetrics};
#[cfg(feature = "nat-lab")]
use noq_proto::RttEstimator;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::convert::Infallible;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};
use std::num::NonZeroU16;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;

/// `disabled`, or the URLs of the relays to use instead of Iroh's public ones,
/// separated by commas. Relays tell a device its public address, and carry
/// encrypted traffic when no direct path exists.
pub const RELAY_VARIABLE: &str = "PUNCH_RELAY";

/// A fixed UDP port, for people who forward one in their router.
pub const PORT_VARIABLE: &str = "PUNCH_UDP_PORT";

/// Long enough for a person to read the consent question first.
const ARRIVAL_TIMEOUT: Duration = Duration::from_secs(120);
/// A paired device connects without asking anybody.
const CALLER_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const RELAY_TIMEOUT: Duration = Duration::from_secs(10);
/// The extra time a relay gets once this device knows its public address. A
/// server that only tells addresses never counts as a relay.
const RELAY_GRACE: Duration = Duration::from_secs(3);
/// For the guest to learn its public address, which happens while it pairs.
const ADDRESS_TIMEOUT: Duration = Duration::from_secs(2);
const ASK_ROUTER_AGAIN: Duration = Duration::from_secs(60);
/// How long data that would load a relay waits for a direct path.
const PREFER_DIRECT: Duration = Duration::from_secs(12);
const ONLY_DIRECT: Duration = Duration::from_secs(25);
/// For the guest's first message on a new connection.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(10);
/// A device has a handful of addresses. More would make this device send
/// packets to whomever the other one likes.
const MAX_ADDRESSES: usize = 16;
const MAX_PENDING_HANDSHAKES: usize = 16;

/// Application close codes.
pub(crate) const CLOSE_DONE: u32 = 0;
pub(crate) const CLOSE_NOT_PAIRED: u32 = 1;
pub(crate) const CLOSE_DECLINED: u32 = 2;
pub(crate) const CLOSE_FAILED: u32 = 3;
pub(crate) const CLOSE_NOT_DIRECT: u32 = 4;

/// What a code was made for. Both sides must agree before anything is shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Chat,
    File,
    Forward,
    Pipe,
    /// Getting to know a device, with a code.
    Pair,
    /// Any session with a device that is known already.
    Paired,
}

impl Purpose {
    fn alpn(self) -> &'static [u8] {
        match self {
            Self::Chat => b"punch/chat/3",
            Self::File => b"punch/file/6",
            Self::Forward => b"punch/forward/3",
            Self::Pipe => b"punch/pipe/3",
            Self::Pair => b"punch/pair/1",
            Self::Paired => b"punch/paired/3",
        }
    }

    fn mismatch_hint(self) -> &'static str {
        match self {
            Self::Chat => "that code is for a chat; use: punch connect <code>",
            Self::File => "that code is for a file; use: punch receive <code>",
            Self::Forward => "that code is for a forwarded port; use: punch forward connect <code>",
            Self::Pipe => "that code is for a pipe; use: punch pipe receive <code>",
            Self::Pair => "that code is for pairing two devices; use: punch pair <code>",
            Self::Paired => "that is not a code for this",
        }
    }
}

/// Only opens this device's router for the other one, which never answers.
const KNOCK_ALPN: &[u8] = b"punch/knock";

/// Goes up with every change of what two devices say to each other. Nothing
/// older is understood, because each fallback would be one more thing to attack.
const VERSION: u32 = 4;

/// The version of a message, which every version of Punch can read. Before this
/// existed, there was none.
#[derive(Deserialize)]
struct Versioned {
    #[serde(default)]
    version: u32,
}

/// Read a message only if the other device speaks the same version.
fn same_version<T: DeserializeOwned>(message: serde_json::Value) -> anyhow::Result<T> {
    let strange = "the other device sent something this version of Punch does not know";
    let theirs = Versioned::deserialize(&message)
        .map_err(|_| anyhow::anyhow!(strange))?
        .version;
    let (kind, advice) = match theirs.cmp(&VERSION) {
        // The error of the parser would repeat parts of the message.
        std::cmp::Ordering::Equal => {
            return serde_json::from_value(message).map_err(|_| anyhow::anyhow!(strange))
        }
        std::cmp::Ordering::Less => (
            FailureKind::OtherIsOlder,
            "the other device has an older version of Punch; update it",
        ),
        std::cmp::Ordering::Greater => (
            FailureKind::OtherIsNewer,
            "the other device has a newer version of Punch; update this one",
        ),
    };
    anyhow::bail!(Failure::new(kind, advice))
}

#[derive(Serialize, Deserialize)]
struct Hello {
    version: u32,
    /// Nothing if the person only typed a code and will see what it is.
    purpose: Option<Purpose>,
    address: EndpointAddr,
    direct_only: bool,
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_introductions(data: &[u8]) {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = PairingCode::parse(text);
        let _ = PairingCode::from_qr(text);
    }
    if let Ok(message) = serde_json::from_slice::<serde_json::Value>(data) {
        let _ = same_version::<Hello>(message.clone());
        let _ = same_version::<Invitation>(message);
    }
    if let Ok(files) = serde_json::from_slice(data) {
        let _ = super::transfer::check_offer(files);
    }
    let _ = serde_json::from_slice::<crate::ForwardOffer>(data);
}

#[derive(Serialize, Deserialize)]
struct Invitation {
    version: u32,
    purpose: Purpose,
    address: EndpointAddr,
    direct_only: bool,
    /// How many messages with a part of the details follow.
    parts: usize,
}

/// The server carries only small messages, and a list of files can be longer.
const PART: usize = 6 * 1024;
const MAX_PARTS: usize = 12;

/// Whether data waits for a direct path. Sessions that people type in do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Patience {
    None,
    /// There is much to send, so a relay is worth avoiding.
    Some,
}

pub(crate) fn relay_mode() -> anyhow::Result<RelayMode> {
    match std::env::var(RELAY_VARIABLE) {
        Err(_) => Ok(RelayMode::Default),
        Ok(value) if value.is_empty() => Ok(RelayMode::Default),
        Ok(value) if value.eq_ignore_ascii_case("disabled") => Ok(RelayMode::Disabled),
        Ok(value) => {
            let urls: Result<Vec<RelayUrl>, _> = value
                .split(',')
                .map(|url| url.trim().parse::<RelayUrl>())
                .collect();
            let urls =
                urls.with_context(|| format!("{RELAY_VARIABLE} must be relay URLs or 'disabled'"))?;
            Ok(RelayMode::Custom(RelayMap::from_iter(urls)))
        }
    }
}

fn fixed_port() -> anyhow::Result<Option<u16>> {
    match std::env::var(PORT_VARIABLE) {
        Ok(value) if !value.is_empty() => match value.parse() {
            Ok(port) if port > 0 => Ok(Some(port)),
            _ => anyhow::bail!("{PORT_VARIABLE} must be a port between 1 and 65535"),
        },
        _ => Ok(None),
    }
}

/// Says that a fixed port reaches this device from outside. Only the person who
/// set it up knows whether it does; if not, this is one more futile attempt.
async fn announce_fixed_port(endpoint: &Endpoint, port: u16) {
    let public = endpoint.net_report().get().and_then(|net| net.global_v4);
    if let Some(public) = public {
        let address = SocketAddrV4::new(*public.ip(), port);
        endpoint.add_external_addr(SocketAddr::V4(address)).await;
    }
}

async fn bind(purpose: Purpose) -> anyhow::Result<Endpoint> {
    // On the heap: this needs more room than everything around it, and some
    // threads have a small stack.
    Box::pin(open_endpoint(purpose, relay_mode()?, fixed_port()?)).await
}

/// Wait until this device's address includes a public one. False if Iroh found
/// out that there is none to wait for.
async fn public_address(endpoint: &Endpoint) -> bool {
    let mut report = endpoint.net_report();
    let mut address = endpoint.watch_addr();
    loop {
        if let Some(net) = report.get() {
            let public = [
                net.global_v4.map(|address| IpAddr::V4(*address.ip())),
                net.global_v6.map(|address| IpAddr::V6(*address.ip())),
            ];
            if public == [None, None] {
                return false;
            }
            let known = |address: &SocketAddr| public.contains(&Some(address.ip()));
            if address.get().ip_addrs().any(known) {
                return true;
            }
        }
        let gone = tokio::select! {
            updated = report.updated() => updated.is_err(),
            updated = address.updated() => updated.is_err(),
        };
        if gone {
            return false;
        }
    }
}

/// This device's addresses, with the public ones if they are known in time.
async fn own_address(endpoint: &Endpoint) -> anyhow::Result<EndpointAddr> {
    if !matches!(relay_mode()?, RelayMode::Disabled) {
        let _ = tokio::time::timeout(ADDRESS_TIMEOUT, public_address(endpoint)).await;
        if let Some(port) = fixed_port()? {
            announce_fixed_port(endpoint, port).await;
        }
    }
    Ok(endpoint.addr())
}

/// The host sends its address to the guest, which has to include a relay if the
/// guest cannot reach it directly.
async fn bind_reachable(purpose: Purpose) -> anyhow::Result<Endpoint> {
    let endpoint = bind(purpose).await?;
    if matches!(relay_mode()?, RelayMode::Disabled) {
        return Ok(endpoint);
    }
    let known = async {
        if !public_address(&endpoint).await {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(RELAY_GRACE).await;
    };
    tokio::select! {
        () = endpoint.online() => {}
        // Devices with a direct path can still reach each other.
        () = known => tracing::debug!("no relay is reachable; only direct connections will work"),
        () = tokio::time::sleep(RELAY_TIMEOUT) => {
            tracing::warn!("no relay is reachable; only direct connections will work");
        }
    }
    if let Some(port) = fixed_port()? {
        announce_fixed_port(&endpoint, port).await;
    }
    Ok(endpoint)
}

/// Ask the router to open a port, until the result is dropped. Iroh can do this
/// too, but only tries UPnP, because it never asks what the router offers.
fn map_port(endpoint: &Endpoint) -> JoinSet<()> {
    let mut mapping = JoinSet::new();
    let port = endpoint.bound_sockets().into_iter().find(|a| a.is_ipv4());
    if let Some(port) = port.and_then(|address| NonZeroU16::new(address.port())) {
        let endpoint = endpoint.clone();
        mapping.spawn(async move {
            let (router, mut external) = doctor::request_port(port).await;
            let mut announced = None;
            loop {
                let address = external.borrow_and_update().map(SocketAddr::V4);
                if announced != address {
                    if let Some(old) = announced {
                        endpoint.remove_external_addr(&old).await;
                    }
                    if let Some(new) = address {
                        tracing::debug!("the router opened a port");
                        endpoint.add_external_addr(new).await;
                    }
                    announced = address;
                }
                tokio::select! {
                    changed = external.changed() => if changed.is_err() {
                        return;
                    },
                    // This may be another network by then, with another router.
                    () = tokio::time::sleep(ASK_ROUTER_AGAIN), if announced.is_none() => {
                        let _ = router.probe().await;
                        router.procure_mapping();
                    }
                }
            }
        });
    }
    mapping
}

/// The minimal preset leaves out Iroh's address lookup, which would publish this
/// device's address. Paired devices send each other their address privately.
pub(crate) fn endpoint_builder(purpose: Purpose, mode: RelayMode) -> Builder {
    let builder = Endpoint::builder(presets::Minimal)
        .relay_mode(mode)
        .portmapper_config(PortmapperConfig::Disabled) // See map_port.
        .transport_config(transport())
        .alpns(vec![purpose.alpn().to_vec()]);
    #[cfg(feature = "nat-lab")]
    let builder = lab::adjust(builder);
    builder
}

/// Mobile networks and some Wi-Fi let packets overtake each other. QUIC takes a
/// packet for lost once three later ones have arrived, sends it again and slows
/// down. In the NAT lab, that left a tenth of the speed. So only time counts here,
/// as in the TCP of Linux: twice the time to the other side and back.
const LOST_AFTER: f32 = 2.0;

/// How much one stream can have on the way, and so how much of it this device
/// keeps if nobody reads it.
const STREAM_WINDOW: u32 = 2_500_000;
/// The same for all streams of a connection. A file comes in up to eight. That
/// fills a line of 1 Gbit/s for a sixth of a second.
const WINDOW: u32 = 8 * STREAM_WINDOW;

/// Each of so many streams can be stuck without the others having to wait.
pub(crate) fn make_room(connection: &Connection, streams: usize) {
    let streams = u32::try_from(streams).unwrap_or(u32::MAX);
    connection.set_receive_window(STREAM_WINDOW.saturating_mul(streams).into());
}

/// The usual way, CUBIC, takes each lost packet as a sign of a full line and slows
/// down a lot. Wi-Fi and mobile data lose some all the time. BBR goes by how fast
/// packets arrive instead.
fn transport() -> QuicTransportConfig {
    #[cfg(feature = "nat-lab")]
    if std::env::var_os("NAT_LAB_OLD").is_some() {
        return QuicTransportConfig::default();
    }
    let config = QuicTransportConfig::builder()
        .stream_receive_window(STREAM_WINDOW.into())
        .receive_window(WINDOW.into())
        .send_window(WINDOW.into())
        .packet_threshold(u32::MAX)
        .time_threshold(LOST_AFTER)
        .congestion_controller_factory(Arc::new(Bbr3Config::default()));
    #[cfg(feature = "nat-lab")]
    let config = lab_config(config);
    config.build()
}

/// To try other settings in the lab.
#[cfg(feature = "nat-lab")]
fn lab_config(
    mut config: iroh::endpoint::QuicTransportConfigBuilder,
) -> iroh::endpoint::QuicTransportConfigBuilder {
    let read = |name: &str| std::env::var(name).ok();
    if let Some(window) = read("NAT_LAB_WINDOW").and_then(|it| it.parse::<u32>().ok()) {
        config = config
            .stream_receive_window(window.into())
            .receive_window((8 * window).into())
            .send_window(8 * u64::from(window));
    }
    if let Some(packets) = read("NAT_LAB_PACKETS").and_then(|it| it.parse().ok()) {
        config = config.packet_threshold(packets);
    }
    if let Some(time) = read("NAT_LAB_TIME").and_then(|it| it.parse().ok()) {
        config = config.time_threshold(time);
    }
    // Packets, milliseconds and packets out of order, as in "32,5,0"
    if let Some(ack) = read("NAT_LAB_ACK") {
        let all: Vec<u32> = ack.split(',').filter_map(|it| it.parse().ok()).collect();
        let mut ack = iroh::endpoint::AckFrequencyConfig::default();
        ack.ack_eliciting_threshold(all[0].into())
            .max_ack_delay(Some(Duration::from_millis(all[1].into())))
            .reordering_threshold(all[2].into());
        config = config.ack_frequency_config(Some(ack));
    }
    if read("NAT_LAB_UNPACED").is_some() {
        config = config
            .congestion_controller_factory(Arc::new(Unpaced(Arc::new(Bbr3Config::default()))));
    }
    if read("NAT_LAB_CUBIC").is_some() {
        let cubic = noq_proto::congestion::CubicConfig::default();
        config = config.congestion_controller_factory(Arc::new(cubic));
    }
    config
}

/// Bbr3 that only limits what is under way, and not how fast it goes out.
#[cfg(feature = "nat-lab")]
struct Unpaced(Arc<Bbr3Config>);
#[cfg(feature = "nat-lab")]
#[derive(Debug)]
struct UnpacedNow(Box<dyn Controller>);

#[cfg(feature = "nat-lab")]
impl ControllerFactory for Unpaced {
    fn build(self: Arc<Self>, now: Instant, current_mtu: u16) -> Box<dyn Controller> {
        Box::new(UnpacedNow(self.0.clone().build(now, current_mtu)))
    }
}

#[cfg(feature = "nat-lab")]
impl Controller for UnpacedNow {
    fn on_sent(&mut self, now: Instant, bytes: u64, pn: u64) {
        self.0.on_sent(now, bytes, pn);
    }
    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) {
        self.0.on_packet_sent(now, bytes, pn);
    }
    fn on_cwnd_limited(&mut self) {
        self.0.on_cwnd_limited();
    }
    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        pn: u64,
        app: bool,
        rtt: &RttEstimator,
    ) {
        self.0.on_ack(now, sent, bytes, pn, app, rtt);
    }
    fn on_end_acks(&mut self, now: Instant, in_flight: u64, app: bool, pn: Option<u64>) {
        self.0.on_end_acks(now, in_flight, app, pn);
    }
    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        persistent: bool,
        ecn: bool,
        lost: u64,
        pn: u64,
    ) {
        self.0
            .on_congestion_event(now, sent, persistent, ecn, lost, pn);
    }
    fn on_packet_lost(&mut self, lost: u16, pn: u64, now: Instant) {
        self.0.on_packet_lost(lost, pn, now);
    }
    fn on_spurious_congestion_event(&mut self) {
        self.0.on_spurious_congestion_event();
    }
    fn on_mtu_update(&mut self, mtu: u16) {
        self.0.on_mtu_update(mtu);
    }
    fn on_ack_frequency_update(&mut self, packets: u64, delay: Duration) {
        self.0.on_ack_frequency_update(packets, delay);
    }
    fn window(&self) -> u64 {
        self.0.window()
    }
    fn metrics(&self) -> ControllerMetrics {
        let mut all = self.0.metrics();
        all.pacing_rate = None;
        all
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self(self.0.clone_box()))
    }
    fn initial_window(&self) -> u64 {
        self.0.initial_window()
    }
    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any> {
        self.0.into_any()
    }
}

/// Where the time of a transfer went.
#[cfg(feature = "nat-lab")]
pub(crate) fn lab_report(side: &str, conn: &Connection) {
    let all = conn.stats();
    let used = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let used: Vec<u64> = used.split(' ').filter_map(|it| it.parse().ok()).collect();
    eprintln!(
        "    {side}: processor {:?} (1/100 s, from place 10), sent {}, got {}, {} lost",
        used.get(9..13),
        all.udp_tx.datagrams,
        all.udp_rx.datagrams,
        all.lost_packets,
    );
    for path in &conn.paths() {
        let it = path.stats();
        eprintln!(
            "      {:?}: rtt {:?}, window {}, estimate {:?} Mbit/s, {} sent, {} lost, {} jams ({} wrong), MTU {}",
            path.remote_addr(), it.rtt, it.cwnd, it.bandwidth_estimate.map(|it| it / 1_000_000),
            it.sent_packets, it.lost_packets, it.congestion_events, it.spurious_congestion_events, it.current_mtu
        );
    }
}

async fn open_endpoint(
    purpose: Purpose,
    mode: RelayMode,
    port: Option<u16>,
) -> anyhow::Result<Endpoint> {
    let mut builder = endpoint_builder(purpose, mode);
    if let Some(port) = port {
        builder = builder
            .bind_addr((Ipv4Addr::UNSPECIFIED, port))?
            .bind_addr((Ipv6Addr::UNSPECIFIED, port))?;
    }
    // Iroh's future is large, and a program's main thread has a stack of only
    // 1 MiB on Windows. Keeping it on the heap leaves room for the caller.
    Box::pin(builder.bind()).await.with_context(|| match port {
        Some(port) => format!(
            "could not use UDP port {port} ({PORT_VARIABLE}); only one session at a time can"
        ),
        None => "could not open a network endpoint".into(),
    })
}

/// Send packets to the guest's addresses until it gets through. They open this
/// device's router for the guest, which knocks at the same moment.
async fn knock(endpoint: Endpoint, guest: EndpointAddr) {
    let addresses: Vec<_> = guest.ip_addrs().copied().take(MAX_ADDRESSES).collect();
    if addresses.is_empty() {
        return;
    }
    let guest =
        EndpointAddr::new(guest.id).with_addrs(addresses.into_iter().map(TransportAddr::Ip));
    let give_up = Instant::now() + ARRIVAL_TIMEOUT;
    while Instant::now() < give_up {
        let _ = endpoint.connect(guest.clone(), KNOCK_ALPN).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Hold the connection back if it should not start on a relay.
async fn wait_for_direct(
    connection: &Connection,
    link: &Link,
    direct_only: bool,
    patience: Patience,
    context: &OperationContext,
) -> anyhow::Result<()> {
    if (!direct_only && patience == Patience::None) || link.direct(Duration::ZERO).await {
        return Ok(());
    }
    context.emit(SessionEvent::SeekingDirectPath);
    if direct_only {
        if !link.direct_despite_all(ONLY_DIRECT).await {
            connection.close(CLOSE_NOT_DIRECT.into(), b"not direct");
            anyhow::bail!(Failure::new(
                FailureKind::NoDirectPath,
                "no direct path was found, and only direct connections are allowed; \
                 `punch doctor` on both devices shows what would help"
            ));
        }
    } else {
        link.direct(PREFER_DIRECT).await;
    }
    Ok(())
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

/// An endpoint that says goodbye when it is dropped. Otherwise the other device
/// would only notice after half a minute of silence.
struct Polite(Endpoint);

impl std::ops::Deref for Polite {
    type Target = Endpoint;

    fn deref(&self) -> &Endpoint {
        &self.0
    }
}

impl Drop for Polite {
    fn drop(&mut self) {
        let runtime = tokio::runtime::Handle::try_current();
        if let (false, Ok(runtime)) = (self.0.is_closed(), runtime) {
            let endpoint = self.0.clone();
            runtime.spawn(async move { endpoint.close().await });
        }
    }
}

/// The side that made the code, or that a paired device calls.
pub(crate) struct Hosting {
    /// Gone once the two devices have been introduced and need no code.
    host: Option<Host>,
    introduced: Option<Hello>,
    endpoint: Polite,
    purpose: Purpose,
    watches: Watches,
    /// The path of the latest connection.
    link: Option<Arc<Link>>,
    /// One of the two devices accepts only direct connections.
    direct_only: bool,
    /// The name of the paired device that is calling, for the logs.
    device: String,
    _port: JoinSet<()>,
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
                    tokio::try_join!(bind_reachable(purpose), Box::pin(Host::open(server)))?;
                Ok(Self {
                    _port: map_port(&endpoint),
                    host: Some(host),
                    introduced: None,
                    endpoint: Polite(endpoint),
                    purpose,
                    watches: Watches::default(),
                    link: None,
                    direct_only: false,
                    device: String::new(),
                })
            })
            .await
    }

    /// Everything a call needs, ready before anybody calls.
    pub async fn prepare(purpose: Purpose) -> anyhow::Result<Self> {
        let endpoint = bind_reachable(purpose).await?;
        Ok(Self {
            _port: map_port(&endpoint),
            host: None,
            introduced: None,
            endpoint: Polite(endpoint),
            purpose,
            watches: Watches::default(),
            link: None,
            direct_only: false,
            device: String::new(),
        })
    }

    /// Whether to guess ports for the current connection of a paired device.
    pub fn decide_guessing(&self, allowed: bool) {
        if let Some(link) = &self.link {
            link.decide_guessing(allowed);
        }
    }

    /// Paired devices agree on what they want first, possibly over a relay,
    /// because guessing ports has to wait for that. Call this before anything
    /// else is sent.
    pub async fn require_direct(
        &self,
        connection: &Connection,
        context: &OperationContext,
    ) -> anyhow::Result<()> {
        let Some(link) = &self.link else {
            return Ok(());
        };
        wait_for_direct(connection, link, self.direct_only, Patience::None, context).await
    }

    /// Exchange addresses with a caller. [`Hosting::next`] then waits for it.
    pub async fn introduce(
        &mut self,
        device: &str,
        paired: &mut Paired<'_>,
        direct_only: bool,
    ) -> anyhow::Result<()> {
        self.device = device.to_string();
        let nothing = serde_json::Value::Null;
        self.introduced =
            exchange(paired, &self.endpoint, self.purpose, nothing, direct_only).await?;
        anyhow::ensure!(self.introduced.is_some(), "the caller left early");
        Ok(())
    }

    /// Only for a session that was opened with a code.
    pub fn code(&self) -> &PairingCode {
        self.host
            .as_ref()
            .expect("this session was opened with a code")
            .code()
    }

    /// Let nobody else use the code, and forget it on the server.
    pub fn retire_code(&mut self) {
        self.host = None;
    }

    /// This device's public key, for the local logs.
    pub fn id(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Wait for the next paired device, tell it `details` and let it connect.
    pub async fn next<T: Serialize>(
        &mut self,
        details: &T,
        patience: Patience,
        context: &OperationContext,
    ) -> anyhow::Result<Connection> {
        let details = serde_json::to_value(details)?;
        loop {
            let guest = match self.introduced.take() {
                Some(guest) => guest,
                None => {
                    let inviting = self.invite(details.clone(), context.is_direct_only());
                    match context.cancellable(inviting).await? {
                        Some(guest) => guest,
                        None => continue,
                    }
                }
            };
            let direct_only = context.is_direct_only() || guest.direct_only;
            let endpoint = self.endpoint.clone();
            let limit = match self.purpose {
                Purpose::Paired => CALLER_TIMEOUT,
                _ => ARRIVAL_TIMEOUT,
            };
            let arrival = async {
                let arrival = accept_from(&endpoint, guest.address.id);
                let arrival = tokio::time::timeout(limit, arrival);
                tokio::select! {
                    arrived = arrival => arrived,
                    never = async {
                        knock(endpoint.clone(), guest.address.clone()).await;
                        std::future::pending::<Infallible>().await
                    } => match never {},
                }
            };
            match context
                .cancellable(async { Ok(self.while_hosting(arrival).await) })
                .await?
            {
                Ok(connection) => {
                    let connection = connection?;
                    // A guest that declines closes the connection instead.
                    let control = Control::accept(&connection);
                    let control = tokio::time::timeout(CONTROL_TIMEOUT, control);
                    let control = context
                        .cancellable(async { Ok(self.while_hosting(control).await) })
                        .await?;
                    let start = Start {
                        purpose: self.purpose,
                        hosting: true,
                        connect_time: None,
                        control: control.ok().and_then(Result::ok),
                        direct_only,
                        device: self.device.clone(),
                    };
                    let present = start.control.is_some();
                    let link = self
                        .watches
                        .add(&connection, &self.endpoint, context, start);
                    self.link = Some(Arc::clone(&link));
                    self.direct_only = direct_only;
                    // See `require_direct` for paired devices.
                    if present && self.purpose != Purpose::Paired {
                        let waiting =
                            wait_for_direct(&connection, &link, direct_only, patience, context);
                        let waited = context
                            .cancellable(async { Ok(self.while_hosting(waiting).await) })
                            .await?;
                        if let Err(error) = waited {
                            context.emit(SessionEvent::Warning {
                                message: format!(
                                    "A device could not connect: {}. The code still works.",
                                    crate::safety::explain(&error)
                                ),
                            });
                            continue;
                        }
                    }
                    return Ok(connection);
                }
                Err(_) => tracing::warn!("the paired device did not connect; still waiting"),
            }
        }
    }

    /// `None` means this guest did not work out and another may be tried.
    async fn invite(
        &mut self,
        details: serde_json::Value,
        direct_only: bool,
    ) -> anyhow::Result<Option<Hello>> {
        let Some(host) = &mut self.host else {
            anyhow::bail!("the other device did not connect");
        };
        let mut paired = host.accept().await?;
        exchange(
            &mut paired,
            &self.endpoint,
            self.purpose,
            details,
            direct_only,
        )
        .await
    }

    /// Run `work` while keeping the code alive on the server.
    pub async fn while_hosting<F: Future>(&mut self, work: F) -> F::Output {
        tokio::pin!(work);
        tokio::select! {
            output = &mut work => return output,
            error = async {
                match &mut self.host {
                    Some(host) => host.idle().await,
                    None => std::future::pending().await,
                }
            } => {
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

/// Learn where the guest is, and tell it where this device is.
async fn exchange(
    paired: &mut Paired<'_>,
    endpoint: &Endpoint,
    purpose: Purpose,
    details: serde_json::Value,
    direct_only: bool,
) -> anyhow::Result<Option<Hello>> {
    // Not earlier: addresses change while waiting.
    let details = serde_json::to_vec(&details)?;
    let parts: Vec<_> = details.chunks(PART).map(|it| BASE64.encode(it)).collect();
    anyhow::ensure!(parts.len() <= MAX_PARTS, "there is too much to announce");
    let invitation = Invitation {
        version: VERSION,
        purpose,
        address: endpoint.addr(),
        direct_only,
        parts: parts.len(),
    };
    let hello = match paired.recv().await {
        Ok(hello) => same_version::<Hello>(hello),
        Err(error) => {
            tracing::debug!(%error, "paired device left early");
            return Ok(None);
        }
    };
    let hello = match hello {
        Ok(hello) => hello,
        Err(error) => {
            tracing::warn!("{}", crate::safety::explain(&error));
            // The other side then says the same, the other way round.
            let _ = paired.send(&serde_json::json!({"version": VERSION})).await;
            return Ok(None);
        }
    };
    if hello.purpose.is_some_and(|theirs| theirs != purpose) {
        // Say what the code is for, but share nothing else.
        let _ = paired
            .send(&Invitation {
                parts: 0,
                address: EndpointAddr::new(endpoint.id()),
                ..invitation
            })
            .await;
        return Ok(None);
    }
    if paired.send(&invitation).await.is_err() {
        return Ok(None);
    }
    for part in parts {
        if paired.send(&part).await.is_err() {
            return Ok(None);
        }
    }
    Ok(Some(hello))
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
    endpoint: Polite,
    address: EndpointAddr,
    purpose: Purpose,
    direct_only: bool,
    watches: Mutex<Watches>,
    link: OnceLock<Arc<Link>>,
    /// The name of the paired device that is called, for the logs.
    pub device: String,
    _port: JoinSet<()>,
    pub details: T,
}

impl<T: DeserializeOwned> Joined<T> {
    pub async fn open(
        server: &str,
        code: &str,
        purpose: impl Into<Option<Purpose>>,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        Self::join(server, &PairingCode::parse(code)?, purpose.into(), context).await
    }

    pub async fn join(
        server: &str,
        code: &PairingCode,
        purpose: Option<Purpose>,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        context
            .cancellable(async {
                let endpoint = Polite(bind(purpose.unwrap_or(Purpose::File)).await?);
                let port = map_port(&endpoint);
                let (address, paired) = tokio::join!(
                    own_address(&endpoint),
                    Box::pin(rendezvous::join(server, code))
                );
                let mut paired = paired?;
                paired
                    .send(&Hello {
                        version: VERSION,
                        purpose,
                        address: address?,
                        direct_only: context.is_direct_only(),
                    })
                    .await?;
                let invitation: Invitation = same_version(paired.recv().await?)?;
                anyhow::ensure!(
                    purpose.is_none_or(|expected| expected == invitation.purpose),
                    invitation.purpose.mismatch_hint()
                );
                anyhow::ensure!(
                    invitation.parts <= MAX_PARTS,
                    "the other device sent an invalid invitation"
                );
                let mut details = Vec::new();
                for _ in 0..invitation.parts {
                    let part: String = paired.recv().await?;
                    details.extend(BASE64.decode(part.as_bytes())?);
                }
                Ok(Self {
                    endpoint,
                    address: invitation.address,
                    purpose: invitation.purpose,
                    direct_only: context.is_direct_only() || invitation.direct_only,
                    watches: Mutex::default(),
                    link: OnceLock::new(),
                    device: String::new(),
                    _port: port,
                    details: serde_json::from_slice(&details)
                        .context("the other device sent an invalid invitation")?,
                })
            })
            .await
    }
}

impl Joined<serde_json::Value> {
    /// The same session, once it is clear what the code is for.
    pub fn typed<T: DeserializeOwned>(self) -> anyhow::Result<Joined<T>> {
        Ok(Joined {
            endpoint: self.endpoint,
            address: self.address,
            purpose: self.purpose,
            direct_only: self.direct_only,
            watches: self.watches,
            link: self.link,
            device: self.device,
            _port: self._port,
            details: serde_json::from_value(self.details)
                .context("the other device sent an invalid invitation")?,
        })
    }
}

impl<T> Joined<T> {
    pub fn purpose(&self) -> Purpose {
        self.purpose
    }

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
            control: Some(Control::open(&connection).await?),
            direct_only: self.direct_only,
            device: self.device.clone(),
        };
        let link = self
            .watches
            .lock()
            .map_err(|_| anyhow::anyhow!("connection watches poisoned"))?
            .add(&connection, &self.endpoint, context, start);
        // Paired devices do this once they agree, see `Joined::prefer_direct`.
        if self.purpose != Purpose::Paired {
            let waiting = wait_for_direct(
                &connection,
                &link,
                self.direct_only,
                Patience::None,
                context,
            );
            context.cancellable(waiting).await?;
        }
        let _ = self.link.set(link);
        Ok(connection)
    }

    /// Guess ports from now on, because the called device has agreed.
    pub fn allow_guessing(&self) {
        if let Some(link) = self.link.get() {
            link.decide_guessing(true);
        }
    }

    /// Wait a moment for a direct path if there is much to send.
    pub async fn prefer_direct(
        &self,
        connection: &Connection,
        patience: Patience,
        context: &OperationContext,
    ) -> anyhow::Result<()> {
        let Some(link) = self.link.get() else {
            return Ok(());
        };
        let waiting = wait_for_direct(connection, link, self.direct_only, patience, context);
        context.cancellable(waiting).await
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

    #[test]
    fn another_version_is_told_which_side_to_update() {
        let read =
            |message| same_version::<serde_json::Value>(message).map_err(|it| it.to_string());
        assert!(read(serde_json::json!({"version": VERSION})).is_ok());
        // Before 0.10 was finished, messages had no version.
        for (message, advice) in [
            (serde_json::json!({"purpose": "chat"}), "older"),
            (serde_json::json!({"version": VERSION - 1}), "older"),
            (
                serde_json::json!({"version": VERSION + 1, "new": [1]}),
                "newer",
            ),
            (serde_json::json!("nonsense"), "does not know"),
            (serde_json::json!({"version": -1}), "does not know"),
        ] {
            let error = read(message).unwrap_err();
            assert!(error.contains(advice), "{error}");
        }
    }

    /// The main thread of a Windows program has a 1 MiB stack. Half of it must
    /// do, because the program itself needs some too.
    #[test]
    fn opening_an_endpoint_fits_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| {
                tokio::runtime::Runtime::new().unwrap().block_on(async {
                    let endpoint = open_endpoint(Purpose::File, RelayMode::Disabled, None).await;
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
