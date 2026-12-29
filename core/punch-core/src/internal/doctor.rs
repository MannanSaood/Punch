//! Looks at this network and says how likely a direct connection is.

use super::path::{Network, Reach};
use super::peer::{endpoint_builder, relay_mode, Purpose};
use iroh::endpoint::RelayMode;
use iroh::unstable_net_report::NetReport;
use iroh::{Endpoint, Watcher};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::num::NonZeroU16;
use std::time::Duration;

/// Long enough for relays on other continents to answer.
const REPORT_TIMEOUT: Duration = Duration::from_secs(12);
const MAPPING_TIMEOUT: Duration = Duration::from_secs(8);

/// How the router treats connections from this device over IPv4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Nat {
    /// This device has a public address of its own.
    None,
    /// One public port for all destinations, so hole punching works.
    Normal,
    /// Another public port for every destination.
    Hard,
    Unknown,
}

/// Whether the router opens a port when asked (UPnP, NAT-PMP or PCP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortMapping {
    Works,
    /// It did, but there is another router between it and the internet.
    BehindAnotherRouter,
    /// It understands the question but did not open a port.
    Refused,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnosis {
    /// At least one relay answered, over any protocol.
    pub online: bool,
    pub ipv4: bool,
    pub ipv6: bool,
    pub nat: Nat,
    pub port_mapping: PortMapping,
    /// This device also has an address of Tailscale's kind.
    pub vpn: bool,
}

/// What to expect of direct connections from this network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outlook {
    /// With any other network that lets UDP through.
    Good,
    /// Depends on the other device's network.
    Mixed,
    /// Only with devices that can be reached from the internet, or over IPv6.
    Poor,
    /// Only on the same network.
    Blocked,
    Unknown,
}

impl Diagnosis {
    pub fn outlook(&self) -> Outlook {
        if !self.online {
            return Outlook::Unknown;
        }
        if !self.ipv4 && !self.ipv6 {
            return Outlook::Blocked;
        }
        if self.port_mapping == PortMapping::Works {
            return Outlook::Good;
        }
        match self.nat {
            // A firewall may still keep others out, which no test from here shows.
            Nat::None | Nat::Normal => Outlook::Mixed,
            Nat::Hard => Outlook::Poor,
            Nat::Unknown => Outlook::Unknown,
        }
    }

    /// What to change, most useful first. Empty if nothing needs to change.
    pub fn advice(&self) -> Vec<&'static str> {
        if !self.online {
            return vec![
                "No relay answered. Check that this device is online and that no firewall or VPN blocks Punch.",
            ];
        }
        if !self.ipv4 && !self.ipv6 {
            return vec![
                "This network blocks UDP, which direct connections need. Allow Punch in the firewall, turn off any VPN, or use another network, such as a phone hotspot.",
            ];
        }
        let mut advice = vec![];
        let closed = self.port_mapping != PortMapping::Works;
        if self.nat == Nat::Hard && closed {
            match self.port_mapping {
                PortMapping::BehindAnotherRouter => advice.push(
                    "There are two routers in a row. Put the first one into bridge mode, or turn on UPnP in both.",
                ),
                _ => advice.push(
                    "Turn on UPnP, NAT-PMP or PCP in your router, so that Punch can ask it to open a port. Other programs on your network can then do the same.",
                ),
            }
        }
        if !self.ipv6 && self.nat != Nat::None && closed {
            advice.push(
                "Turn on IPv6 in your router, if your provider offers it. Two devices with IPv6 do not depend on the kind of IPv4 router.",
            );
        }
        if self.vpn {
            advice.push(
                "Tailscale or something like it is on. Punch may connect through it and call that direct, so turn it off on both devices when you test hole punching.",
            );
        }
        advice
    }
}

/// Ask the relays and the router. This takes up to a quarter of a minute.
pub async fn diagnose() -> anyhow::Result<Diagnosis> {
    let mode = relay_mode()?;
    anyhow::ensure!(
        !matches!(mode, RelayMode::Disabled),
        "this check asks relays how they see this device, but relays are turned off"
    );
    let endpoint = endpoint_builder(Purpose::File, mode.clone());
    let endpoint = Box::pin(endpoint.bind()).await?;
    let check = async {
        let mut report = report(&endpoint).await?;
        // With IPv6, Iroh often stops before it knows this about IPv4.
        if report.udp_v4 && report.mapping_varies_by_dest_ipv4.is_none() {
            let ipv4 = ipv4_report(mode).await;
            report.mapping_varies_by_dest_ipv4 =
                ipv4.and_then(|report| report.mapping_varies_by_dest_ipv4);
        }
        Some(report)
    };
    let (report, port_mapping) = tokio::join!(check, port_mapping());
    let vpn = endpoint
        .addr()
        .ip_addrs()
        .any(|address| Reach::of(address.ip()) == Reach::SharedAddresses);
    endpoint.close().await;

    let network = report.as_ref().map(Network::from);
    Ok(Diagnosis {
        online: report
            .as_ref()
            .is_some_and(|report| report.preferred_relay.is_some()),
        ipv4: network.is_some_and(|network| network.ipv4),
        ipv6: network.is_some_and(|network| network.ipv6),
        nat: nat(report.as_ref(), own_address()),
        port_mapping,
        vpn,
    })
}

async fn report(endpoint: &Endpoint) -> Option<NetReport> {
    let mut watcher = endpoint.net_report();
    let first = tokio::time::timeout(REPORT_TIMEOUT, watcher.initialized()).await;
    first.ok()
}

async fn ipv4_report(mode: RelayMode) -> Option<NetReport> {
    let builder = endpoint_builder(Purpose::File, mode).clear_ip_transports();
    let builder = builder.bind_addr((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    let endpoint = Box::pin(builder.bind()).await.ok()?;
    let report = report(&endpoint).await;
    endpoint.close().await;
    report
}

fn nat(report: Option<&NetReport>, own: Option<Ipv4Addr>) -> Nat {
    let Some(report) = report else {
        return Nat::Unknown;
    };
    match (report.global_v4, report.mapping_varies_by_dest_ipv4) {
        (Some(public), _) if Some(*public.ip()) == own => Nat::None,
        (_, Some(true)) => Nat::Hard,
        (_, Some(false)) => Nat::Normal,
        (_, None) => Nat::Unknown,
    }
}

/// The address this device uses towards the internet. Connecting a UDP socket
/// only picks a route and sends nothing.
fn own_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(1, 1, 1, 1), 53)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

/// Really open a port for a moment: routers often announce UPnP and then
/// refuse to do it.
async fn port_mapping() -> PortMapping {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return PortMapping::Unavailable;
    };
    let port = socket.local_addr().ok().map(|address| address.port());
    let Some(port) = port.and_then(NonZeroU16::new) else {
        return PortMapping::Unavailable;
    };
    let client = portmapper::Client::default();
    let answer = client.probe();
    client.update_local_port(port);
    client.procure_mapping();
    let mut external = client.watch_external_address();
    let mapped = tokio::time::timeout(MAPPING_TIMEOUT, external.wait_for(Option::is_some)).await;
    let mapped = match mapped {
        Ok(Ok(address)) => *address,
        _ => None,
    };
    if let Some(address) = mapped {
        client.deactivate();
        // Give the router the chance to hear that the port can be closed.
        tokio::time::sleep(Duration::from_millis(300)).await;
        return match Reach::of(IpAddr::V4(*address.ip())) {
            Reach::Internet => PortMapping::Works,
            _ => PortMapping::BehindAnotherRouter,
        };
    }
    let answered = match tokio::time::timeout(Duration::from_secs(1), answer).await {
        Ok(Ok(Ok(protocols))) => protocols.upnp || protocols.pcp || protocols.nat_pmp,
        _ => false,
    };
    if answered {
        PortMapping::Refused
    } else {
        PortMapping::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Diagnosis = Diagnosis {
        online: true,
        ipv4: true,
        ipv6: true,
        nat: Nat::Normal,
        port_mapping: PortMapping::Unavailable,
        vpn: false,
    };

    #[test]
    fn the_outlook_follows_from_the_network() {
        for (diagnosis, expected) in [
            (HOME, Outlook::Mixed),
            (
                Diagnosis {
                    port_mapping: PortMapping::Works,
                    nat: Nat::Hard,
                    ..HOME
                },
                Outlook::Good,
            ),
            (
                Diagnosis {
                    nat: Nat::Hard,
                    ..HOME
                },
                Outlook::Poor,
            ),
            (
                Diagnosis {
                    ipv4: false,
                    ipv6: false,
                    nat: Nat::Unknown,
                    ..HOME
                },
                Outlook::Blocked,
            ),
            (
                Diagnosis {
                    online: false,
                    ..HOME
                },
                Outlook::Unknown,
            ),
        ] {
            assert_eq!(diagnosis.outlook(), expected, "{diagnosis:?}");
        }
    }

    #[test]
    fn advice_is_given_only_when_something_can_be_changed() {
        assert!(HOME.advice().is_empty());
        let hard = Diagnosis {
            nat: Nat::Hard,
            ipv6: false,
            vpn: true,
            ..HOME
        };
        assert_eq!(hard.advice().len(), 3);
        let opened = Diagnosis {
            port_mapping: PortMapping::Works,
            vpn: false,
            ..hard
        };
        assert!(opened.advice().is_empty());
    }

    #[test]
    fn a_public_address_of_its_own_means_no_nat() {
        let mut report = NetReport::default();
        assert_eq!(nat(None, None), Nat::Unknown);
        assert_eq!(nat(Some(&report), None), Nat::Unknown);
        report.global_v4 = Some("203.0.113.5:4000".parse().unwrap());
        report.mapping_varies_by_dest_ipv4 = Some(true);
        assert_eq!(
            nat(Some(&report), Some(Ipv4Addr::new(192, 168, 1, 4))),
            Nat::Hard
        );
        assert_eq!(
            nat(Some(&report), Some(Ipv4Addr::new(203, 0, 113, 5))),
            Nat::None
        );
        report.mapping_varies_by_dest_ipv4 = Some(false);
        assert_eq!(nat(Some(&report), None), Nat::Normal);
    }
}
