//! How each session reached the other device: directly or through a relay, how
//! long a direct path took, and why there was none.
//!
//! The records stay on this device and hold no addresses, codes or keys.

use super::direct::{self, Control, Link};
use super::logger;
use super::peer::{Purpose, CLOSE_NOT_DIRECT};
use crate::{ConnectionKind, OperationContext, SessionEvent};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use iroh::endpoint::{Connection, PathEvent};
use iroh::unstable_net_report::NetReport;
use iroh::{Endpoint, EndpointAddr, TransportAddr, Watcher};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::JoinSet;

const LOG: &str = "connections.json";

/// Hole punching gets this long before its absence means anything.
const PATIENCE: Duration = Duration::from_secs(10);

/// Writing the record must not hold up the end of a session for longer.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IpVersion {
    V4,
    V6,
}

/// Where the other end of a direct path is. Only `Internet` can be the result
/// of hole punching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    ThisDevice,
    /// The same network, or a VPN that uses private addresses.
    LocalNetwork,
    /// Tailscale's addresses, which some providers use for their customers too.
    SharedAddresses,
    Internet,
}

impl Reach {
    pub fn of(address: IpAddr) -> Self {
        let address = address.to_canonical();
        if address.is_loopback() {
            return Self::ThisDevice;
        }
        match address {
            IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => Self::LocalNetwork,
            IpAddr::V4(v4) if v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64 => {
                Self::SharedAddresses
            }
            IpAddr::V6(v6) if v6.segments()[..3] == TAILSCALE_V6 => Self::SharedAddresses,
            IpAddr::V6(v6) if is_local(v6) => Self::LocalNetwork,
            _ => Self::Internet,
        }
    }

    /// Devices in one network often use their public IPv6 addresses among
    /// themselves, which says nothing about hole punching either.
    fn between(remote: IpAddr, own: &[IpAddr]) -> Self {
        let remote = remote.to_canonical();
        for own in own.iter().map(IpAddr::to_canonical) {
            match (remote, own) {
                (IpAddr::V6(theirs), IpAddr::V6(ours)) => {
                    if theirs == ours {
                        return Self::ThisDevice;
                    }
                    if theirs.segments()[..4] == ours.segments()[..4]
                        && Self::of(remote) == Self::Internet
                    {
                        return Self::LocalNetwork;
                    }
                }
                // A public one can also be that of the router both are behind.
                (IpAddr::V4(theirs), IpAddr::V4(ours)) if theirs == ours => {
                    return match Self::of(remote) {
                        Self::Internet => Self::LocalNetwork,
                        _ => Self::ThisDevice,
                    };
                }
                _ => {}
            }
        }
        Self::of(remote)
    }
}

const TAILSCALE_V6: [u16; 3] = [0xfd7a, 0x115c, 0xa1e0];

fn is_local(address: Ipv6Addr) -> bool {
    address.is_unique_local() || address.is_unicast_link_local()
}

/// What this device could tell about its own network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    /// UDP gets through to the internet over IPv4.
    pub ipv4: bool,
    /// UDP gets through to the internet over IPv6.
    pub ipv6: bool,
    /// The router uses another public port for every destination, so the other
    /// device cannot be told where to send. `None` if that is not known.
    pub hard_nat: Option<bool>,
}

impl From<&NetReport> for Network {
    fn from(report: &NetReport) -> Self {
        Self {
            ipv4: report.udp_v4,
            ipv6: report.udp_v6,
            hard_nat: report.mapping_varies_by_dest_ipv4,
        }
    }
}

/// The best explanation this device has for a session that stayed on a relay.
/// The other device's network can be the cause as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayReason {
    UdpBlocked,
    HardNat,
    /// It was over before hole punching had a fair chance.
    TooShort,
    Unknown,
}

fn relay_reason(lasted: Duration, network: Option<&Network>) -> RelayReason {
    match network {
        Some(network) if !network.ipv4 && !network.ipv6 => RelayReason::UdpBlocked,
        Some(network) if network.hard_nat == Some(true) => RelayReason::HardNat,
        _ if lasted < PATIENCE => RelayReason::TooShort,
        _ => RelayReason::Unknown,
    }
}

/// One session, as this device saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathRecord {
    pub ended_at: DateTime<Utc>,
    pub purpose: Purpose,
    /// This device made the code.
    pub hosting: bool,
    /// How long the guest took to connect at all, on any path.
    pub connect_ms: Option<u64>,
    pub first: Option<ConnectionKind>,
    pub last: Option<ConnectionKind>,
    /// From the connection to the first direct path. Zero if it began direct.
    pub direct_ms: Option<u64>,
    pub ip: Option<IpVersion>,
    pub reach: Option<Reach>,
    /// Got through a hard router by guessing one of its ports.
    #[serde(default)]
    pub guessed: bool,
    pub lasted_ms: u64,
    pub relay_reason: Option<RelayReason>,
    pub network: Option<Network>,
    /// The name of the paired device. Empty if a code was used.
    #[serde(default)]
    pub device: String,
}

/// Follows which path a connection uses.
#[derive(Debug, Default)]
struct Track {
    first: Option<ConnectionKind>,
    last: Option<ConnectionKind>,
    direct_after: Option<Duration>,
    ip: Option<IpVersion>,
    reach: Option<Reach>,
    guessed: bool,
}

impl Track {
    /// Returns the kind of connection if it is news.
    fn select(
        &mut self,
        remote: &TransportAddr,
        own: &EndpointAddr,
        link: &Link,
        after: Duration,
    ) -> Option<ConnectionKind> {
        let kind = match remote {
            TransportAddr::Ip(address) => {
                self.direct_after.get_or_insert(after);
                let ip = address.ip().to_canonical();
                let own: Vec<_> = own.ip_addrs().map(|address| address.ip()).collect();
                self.guessed = link.is_guessed(address);
                self.reach = Some(if self.guessed {
                    // The address is that of the tunnel on this device.
                    Reach::Internet
                } else {
                    Reach::between(ip, &own)
                });
                self.ip = Some(if ip.is_ipv4() {
                    IpVersion::V4
                } else {
                    IpVersion::V6
                });
                ConnectionKind::Direct
            }
            _ => ConnectionKind::Relay,
        };
        link.set_direct(kind == ConnectionKind::Direct);
        self.first.get_or_insert(kind);
        let news = self.last != Some(kind);
        self.last = Some(kind);
        news.then_some(kind)
    }
}

fn millis(duration: Duration) -> u64 {
    duration.as_millis().try_into().unwrap_or(u64::MAX)
}

/// What is known about a session before its first path.
pub(crate) struct Start {
    pub purpose: Purpose,
    pub hosting: bool,
    pub connect_time: Option<Duration>,
    pub control: Option<Control>,
    /// Once direct, end the connection rather than use a relay again.
    pub direct_only: bool,
    pub device: String,
}

/// The sessions of one endpoint. Dropping this stops watching them.
#[derive(Default)]
pub(crate) struct Watches(JoinSet<()>);

impl Watches {
    /// Announce the path of `connection` now and whenever it changes between
    /// direct and relayed, and record it once the connection is over. This does
    /// not keep the connection open. Until then, keep looking for a direct path.
    pub fn add(
        &mut self,
        connection: &Connection,
        endpoint: &Endpoint,
        context: &OperationContext,
        start: Start,
    ) -> Arc<Link> {
        let began = Instant::now();
        let closed = connection.weak_handle().closed();
        let mut events = connection.path_events();
        let weak = connection.weak_handle();
        let mut report = endpoint.net_report();
        let mut own = endpoint.watch_addr();
        let context = context.clone();
        let mut track = Track::default();
        let link = Arc::new(Link::default());
        match start.purpose {
            // Both decide once somebody said yes.
            Purpose::Paired => {}
            Purpose::Group if start.hosting || !start.direct_only => {}
            // A person has just exchanged a code for this.
            _ => link.decide_guessing(true),
        }
        let watching = Arc::clone(&link);
        let close = connection.weak_handle();
        let announce = move |kind: Option<ConnectionKind>, first_direct: Option<Duration>| {
            let Some(connection) = kind else { return };
            context.emit(SessionEvent::ConnectionEstablished { connection });
            if start.direct_only && connection == ConnectionKind::Relay && first_direct.is_some() {
                context.emit(SessionEvent::Warning {
                    message: "The direct path was lost, so the session was ended: only direct \
                              connections are allowed."
                        .into(),
                });
                if let Some(connection) = close.upgrade() {
                    connection.close(CLOSE_NOT_DIRECT.into(), b"not direct");
                }
            }
        };
        // Whatever was selected before the events began.
        if let Some(path) = connection.paths().iter().find(|path| path.is_selected()) {
            let news = track.select(path.remote_addr(), &own.get(), &link, Duration::ZERO);
            announce(news, track.direct_after);
        }
        self.0.spawn(direct::seek(
            connection.clone(),
            start.control,
            endpoint.clone(),
            Arc::clone(&link),
            start.hosting,
        ));
        self.0.spawn(async move {
            tokio::pin!(closed);
            loop {
                tokio::select! {
                    biased;
                    event = events.next() => match event {
                        Some(PathEvent::Selected { remote_addr, .. }) => {
                            let now = began.elapsed();
                            let news = track.select(&remote_addr, &own.get(), &watching, now);
                            announce(news, track.direct_after);
                        }
                        Some(PathEvent::Lagged { .. }) => {
                            let Some(connection) = weak.upgrade() else { continue };
                            let paths = connection.paths();
                            if let Some(path) = paths.iter().find(|path| path.is_selected()) {
                                let now = began.elapsed();
                                let remote = path.remote_addr();
                                let news = track.select(remote, &own.get(), &watching, now);
                                announce(news, track.direct_after);
                            };
                        }
                        Some(_) => {}
                        None => {
                            (&mut closed).await;
                            break;
                        }
                    },
                    _ = &mut closed => break,
                }
            }
            let lasted = began.elapsed();
            let network = report.get().as_ref().map(Network::from);
            let relayed = track.last == Some(ConnectionKind::Relay);
            let record = PathRecord {
                ended_at: Utc::now(),
                purpose: start.purpose,
                hosting: start.hosting,
                connect_ms: start.connect_time.map(millis),
                first: track.first,
                last: track.last,
                direct_ms: track.direct_after.map(millis),
                ip: track.ip,
                reach: track.reach,
                guessed: track.guessed,
                lasted_ms: millis(lasted),
                relay_reason: relayed.then(|| relay_reason(lasted, network.as_ref())),
                network,
                device: start.device,
            };
            if let Err(error) = logger::append_log(LOG, record).await {
                tracing::debug!(%error, "could not record how the session connected");
            }
        });
        link
    }

    /// Wait for the records of connections that are already closed.
    pub async fn settle(mut self) {
        let settled = async { while self.0.join_next().await.is_some() {} };
        let _ = tokio::time::timeout(SETTLE_TIMEOUT, settled).await;
    }
}

/// Past sessions of this device, oldest first.
pub async fn history() -> anyhow::Result<Vec<PathRecord>> {
    logger::read_log(LOG).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(address: &str) -> TransportAddr {
        TransportAddr::Ip(address.parse().unwrap())
    }

    fn relay() -> TransportAddr {
        TransportAddr::Relay("https://relay.test".parse().unwrap())
    }

    #[test]
    fn a_session_that_becomes_direct_is_announced_once_and_timed() {
        let mut track = Track::default();
        let after = Duration::from_millis;
        let own = EndpointAddr::new(iroh::SecretKey::generate().public());
        let link = Link::default();
        assert_eq!(
            track.select(&relay(), &own, &link, after(0)),
            Some(ConnectionKind::Relay)
        );
        assert_eq!(
            track.select(&ip("203.0.113.5:4000"), &own, &link, after(800)),
            Some(ConnectionKind::Direct)
        );
        // A better direct path is not news, and does not reset the time.
        assert_eq!(
            track.select(&ip("[2001:db8::1]:4000"), &own, &link, after(900)),
            None
        );
        assert_eq!(track.first, Some(ConnectionKind::Relay));
        assert_eq!(track.last, Some(ConnectionKind::Direct));
        assert_eq!(track.direct_after, Some(after(800)));
        assert_eq!(track.ip, Some(IpVersion::V6));
        assert_eq!(track.reach, Some(Reach::Internet));
        assert_eq!(
            track.select(&relay(), &own, &link, after(1000)),
            Some(ConnectionKind::Relay)
        );
    }

    #[test]
    fn only_public_addresses_count_as_the_internet() {
        for (address, expected) in [
            ("127.0.0.1", Reach::ThisDevice),
            ("::1", Reach::ThisDevice),
            ("192.168.1.4", Reach::LocalNetwork),
            ("::ffff:10.0.0.4", Reach::LocalNetwork),
            ("fe80::1", Reach::LocalNetwork),
            ("fd00::1", Reach::LocalNetwork),
            ("100.64.0.1", Reach::SharedAddresses),
            ("100.127.255.1", Reach::SharedAddresses),
            ("fd7a:115c:a1e0::1", Reach::SharedAddresses),
            ("100.128.0.1", Reach::Internet),
            ("203.0.113.5", Reach::Internet),
            ("2001:db8::1", Reach::Internet),
        ] {
            assert_eq!(Reach::of(address.parse().unwrap()), expected, "{address}");
        }
    }

    #[test]
    fn a_public_address_within_one_network_is_not_the_internet() {
        let own = ["192.168.1.4", "198.51.100.7", "2001:db8:1:1::4"];
        let own = own.map(|address| address.parse().unwrap());
        for (address, expected) in [
            ("192.168.1.4", Reach::ThisDevice),
            ("192.168.1.5", Reach::LocalNetwork),
            ("198.51.100.7", Reach::LocalNetwork),
            ("198.51.100.8", Reach::Internet),
            ("2001:db8:1:1::4", Reach::ThisDevice),
            ("2001:db8:1:1::5", Reach::LocalNetwork),
            ("2001:db8:1:2::5", Reach::Internet),
        ] {
            let found = Reach::between(address.parse().unwrap(), &own);
            assert_eq!(found, expected, "{address}");
        }
    }

    #[test]
    fn a_relayed_session_gets_the_likeliest_reason() {
        let network = |ipv4, ipv6, hard_nat| Network {
            ipv4,
            ipv6,
            hard_nat,
        };
        let (short, long) = (Duration::from_secs(1), Duration::from_secs(60));
        for (lasted, network, expected) in [
            (
                long,
                Some(network(false, false, None)),
                RelayReason::UdpBlocked,
            ),
            (
                short,
                Some(network(true, true, Some(true))),
                RelayReason::HardNat,
            ),
            (
                short,
                Some(network(true, false, Some(false))),
                RelayReason::TooShort,
            ),
            (
                long,
                Some(network(true, false, Some(false))),
                RelayReason::Unknown,
            ),
            (long, None, RelayReason::Unknown),
        ] {
            assert_eq!(relay_reason(lasted, network.as_ref()), expected);
        }
    }
}
