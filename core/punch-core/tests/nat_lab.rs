//! Punch between simulated networks: does it punch through, and how fast?
//!
//! Every simulated device is a process of its own that chats with the real
//! code. Linux only, without root, but with `nft` and `tc` in PATH:
//!
//! ```sh
//! cargo test -p punch-core --features nat-lab --test nat_lab
//! ```
//!
//! NAT_LAB_ROUNDS=5 repeats every pair to measure how reliable it is, and
//! `-- mobile` at the end runs only the pairs with that in their name. The
//! simulated routers follow the rules strictly. Real ones do not always, so
//! this does not replace a test between two real networks.
#![cfg(target_os = "linux")]

mod common;

use anyhow::{bail, ensure, Context, Result};
use futures_util::StreamExt;
use iroh::{RelayMap, RelayUrl};
use iroh_relay::server::{testing, AllowAll, CertConfig, QuicConfig, Server, TlsConfig};
use iroh_relay::server::{RelayConfig as RelayServerConfig, ServerConfig};
use patchbay::{Device, IfaceConfig, IpSupport, Ipv6Profile, Lab, LinkCondition, LinkDirection};
use patchbay::{Nat as Router, RouterPreset};
use punch_core::chat::{self, ChatHost};
use punch_core::doctor::{self, Diagnosis, Nat, PortMapping};
use punch_core::path::{self, IpVersion, PathRecord, Reach, RelayReason};
use punch_core::{ConnectionKind, OperationContext, SessionEvent};
use std::net::Ipv6Addr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::broadcast::error::RecvError;

const RELAYS: [&str; 2] = ["relay-1.test", "relay-2.test"];
const RELAY_QUIC_PORT: u16 = 7842;
/// One way, on the link of every simulated device.
const LATENCY_MS: u32 = 10;
/// How long a pair may take to become direct.
const PATIENCE: Duration = Duration::from_secs(12);
/// The other device needs a moment to notice a direct path as well.
const LINGER: Duration = Duration::from_secs(2);
/// More would measure how busy this computer is.
const AT_ONCE: usize = 2;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let device = arguments.first().is_some_and(|first| first == "device");
    if !device {
        // Must happen while there is only one thread.
        patchbay::init_userns().expect("this needs unprivileged user namespaces");
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let result = runtime.block_on(async {
        if device {
            run_device(&arguments[1..]).await
        } else {
            let only = arguments.iter().find(|name| !name.starts_with('-'));
            run_lab(only.map_or("", String::as_str)).await
        }
    });
    if let Err(error) = result {
        eprintln!("{} {error:#}", arguments.join(" "));
        std::process::exit(1);
    }
}

// The simulated devices.

async fn run_device(arguments: &[String]) -> Result<()> {
    let relays = RELAYS.map(|name| format!("https://{name}").parse::<RelayUrl>().unwrap());
    punch_core::peer::lab::use_relays(RelayMap::from_iter(relays));
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let answer = match arguments[..] {
        ["doctor"] => serde_json::to_string(&doctor::diagnose().await?)?,
        ["host", server] => {
            let context = OperationContext::default();
            let host = ChatHost::open(server, context).await?;
            println!("{}", *host.code().reveal());
            let (_keyboard, input) = tokio::io::duplex(64);
            host.run(1, false, BufReader::new(input), tokio::io::sink())
                .await?;
            last_record().await?
        }
        ["guest", server, code] => {
            let context = OperationContext::default();
            let mut events = context.subscribe();
            let stop = context.cancellation_token();
            tokio::spawn(async move {
                let mut reached = async |wanted: &[ConnectionKind]| loop {
                    match events.recv().await {
                        Ok(SessionEvent::ConnectionEstablished { connection })
                            if wanted.contains(&connection) =>
                        {
                            return connection;
                        }
                        Err(RecvError::Closed) => std::future::pending().await,
                        _ => {}
                    }
                };
                let any = [ConnectionKind::Direct, ConnectionKind::Relay];
                if reached(&any).await == ConnectionKind::Relay {
                    let direct = reached(&[ConnectionKind::Direct]);
                    let _ = tokio::time::timeout(PATIENCE, direct).await;
                }
                tokio::time::sleep(LINGER).await;
                stop.cancel();
            });
            let (_keyboard, input) = tokio::io::duplex(64);
            let input = BufReader::new(input);
            chat::join(server, code, false, input, tokio::io::sink(), context).await?;
            last_record().await?
        }
        _ => bail!("unknown arguments"),
    };
    println!("{answer}");
    Ok(())
}

async fn last_record() -> Result<String> {
    let records = path::history().await?;
    Ok(serde_json::to_string(
        records.last().context("nothing was recorded")?,
    )?)
}

/// This program again, as `device`.
struct Program {
    _process: Child,
    output: Lines<BufReader<ChildStdout>>,
}

impl Program {
    fn start(device: &Device, home: &Path, arguments: &[&str]) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("device")
            .args(arguments)
            .env("PUNCH_HOME", home)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut process = device.spawn_command(command)?;
        let output = process.stdout.take().context("no output")?;
        Ok(Self {
            _process: process,
            output: BufReader::new(output).lines(),
        })
    }

    async fn line(&mut self) -> Result<String> {
        tokio::time::timeout(Duration::from_secs(60), self.output.next_line())
            .await
            .context("a device took too long")??
            .context("a device stopped early")
    }
}

// The networks.

#[derive(Clone, Copy)]
enum Network {
    /// A router with this kind of NAT, and no IPv6 to fall back to.
    V4(Router),
    Preset(RouterPreset),
}

impl Network {
    async fn build(self, lab: &Lab, name: &str) -> Result<patchbay::Router> {
        let router = lab.add_router(name);
        match self {
            Self::V4(nat) => router.nat(nat).ip_support(IpSupport::V4Only),
            Self::Preset(preset) => router.preset(preset),
        }
        .build()
        .await
    }
}

async fn device(lab: &Lab, router: &patchbay::Router, name: &str) -> Result<Device> {
    let latency = LinkCondition::new().latency_ms(LATENCY_MS);
    let link = IfaceConfig::routed(router.id()).condition(latency, LinkDirection::Both);
    lab.add_device(name).uplink(link).build().await
}

#[derive(Clone, Copy)]
enum Expected {
    Direct,
    DirectOver(IpVersion),
    SameNetwork,
    /// Stays on the relay, and at least one side knows that this is why.
    Relay(RelayReason),
}

#[derive(Clone, Copy)]
struct Pair {
    name: &'static str,
    host: Network,
    /// `None` puts the guest into the same network as the host.
    guest: Option<Network>,
    expected: Expected,
}

fn pairs() -> Vec<Pair> {
    use Expected::*;
    let kinds = [
        ("none", Router::None),
        ("open", Router::Open),
        ("moderate", Router::Moderate),
        ("strict", Router::Strict),
    ];
    let mut pairs = vec![];
    for (host_name, host) in kinds {
        for (guest_name, guest) in kinds {
            let strict = [host, guest].contains(&Router::Strict);
            let closed = |nat| matches!(nat, Router::Moderate | Router::Strict);
            // Needs port guessing, which Iroh does not do. If one of these
            // becomes direct, that is good news: move it to the others.
            let gap = strict && closed(host) && closed(guest);
            pairs.push(Pair {
                name: format!("{host_name} + {guest_name}").leak(),
                host: Network::V4(host),
                guest: Some(Network::V4(guest)),
                expected: if gap {
                    Relay(RelayReason::HardNat)
                } else {
                    Direct
                },
            });
        }
    }
    let home = Network::Preset(RouterPreset::Home);
    let mobile = Network::Preset(RouterPreset::IspCgnatSymmetric);
    let office = Network::Preset(RouterPreset::Corporate);
    let pair = |name, host, guest, expected| Pair {
        name,
        host,
        guest,
        expected,
    };
    pairs.extend([
        pair("home + home, IPv4 and IPv6", home, Some(home), Direct),
        pair(
            "home + mobile, IPv4 and IPv6",
            home,
            Some(mobile),
            DirectOver(IpVersion::V6),
        ),
        pair(
            "mobile + mobile, IPv4 and IPv6",
            mobile,
            Some(mobile),
            DirectOver(IpVersion::V6),
        ),
        pair(
            "home + office without UDP",
            home,
            Some(office),
            Relay(RelayReason::UdpBlocked),
        ),
        pair(
            "two devices behind one strict router",
            Network::V4(Router::Strict),
            None,
            SameNetwork,
        ),
    ]);
    pairs
}

/// What the host and the guest recorded.
type Records = [PathRecord; 2];

/// The devices of one pair, and one for their signalling server.
struct Site {
    host: Device,
    guest: Device,
    signal: Device,
}

impl Site {
    async fn build(lab: &Lab, internet: &patchbay::Router, id: usize, pair: Pair) -> Result<Self> {
        let host_router = pair.host.build(lab, &format!("r{id}h")).await?;
        let host = device(lab, &host_router, &format!("d{id}h")).await?;
        let guest_router = match pair.guest {
            Some(network) => network.build(lab, &format!("r{id}g")).await?,
            None => host_router,
        };
        let guest = device(lab, &guest_router, &format!("d{id}g")).await?;
        let signal = lab.add_device(&format!("s{id}")).uplink(internet.id());
        let signal = signal.build().await?;
        Ok(Self {
            host,
            guest,
            signal,
        })
    }
}

async fn meet(site: &Site, homes: &Path, id: usize) -> Result<Records> {
    let honest: common::Tamper = Box::new(|_, payload| vec![payload]);
    let address = site
        .signal
        .ip()
        .context("the signalling server has no address")?;
    // Office networks often allow no other ports than those of websites.
    let server = site
        .signal
        .spawn(async move |_| common::server_at("0.0.0.0:80", honest).await)?;
    let server = server.await?.0.replace("0.0.0.0", &address.to_string());

    let home = |side: &str| homes.join(format!("{id}-{side}"));
    let mut host = Program::start(&site.host, &home("host"), &["host", &server])?;
    let code = host.line().await?;
    let mut guest = Program::start(&site.guest, &home("guest"), &["guest", &server, &code])?;
    let host = async { host.line().await.context("the host") };
    let guest = async { guest.line().await.context("the guest") };
    let (host, guest) = tokio::try_join!(host, guest)?;
    Ok([serde_json::from_str(&host)?, serde_json::from_str(&guest)?])
}

fn judge(expected: Expected, records: &Records) -> Result<()> {
    for record in records {
        let direct = record.last == Some(ConnectionKind::Direct);
        match expected {
            Expected::Relay(_) => ensure!(!direct, "direct, which was not possible before"),
            _ => ensure!(direct, "stayed on the relay: {:?}", record.relay_reason),
        }
        match expected {
            Expected::DirectOver(ip) => ensure!(record.ip == Some(ip), "over {:?}", record.ip),
            Expected::SameNetwork => ensure!(
                record.reach == Some(Reach::LocalNetwork),
                "went through {:?}",
                record.reach
            ),
            // The IPv6 addresses of the lab are private ones.
            Expected::Direct => ensure!(
                record.reach == Some(Reach::Internet) || record.ip == Some(IpVersion::V6),
                "counted as {:?}",
                record.reach
            ),
            Expected::Relay(_) => {}
        }
    }
    if let Expected::Relay(reason) = expected {
        ensure!(
            records
                .iter()
                .any(|record| record.relay_reason == Some(reason)),
            "recorded other reasons: {:?}",
            records.each_ref().map(|record| record.relay_reason)
        );
    }
    Ok(())
}

async fn relay(lab: &Lab, router: &patchbay::Router, name: &str) -> Result<()> {
    let device = lab
        .add_device(name.trim_end_matches(".test"))
        .uplink(router.id())
        .build()
        .await?;
    let dns = lab.dns_server()?;
    dns.set_host(name, device.ip().context("no IPv4")?.into())?;
    dns.set_host(name, device.ip6().context("no IPv6")?.into())?;
    let (ready, started) = tokio::sync::oneshot::channel();
    device.spawn(async move |_| {
        let any = Ipv6Addr::UNSPECIFIED;
        let (_, server_config) = testing::self_signed_tls_certs_and_config();
        let certificate = CertConfig::Manual { server_config };
        let mut relay = RelayServerConfig::new((any, 80));
        relay.tls = Some(TlsConfig::new((any, 443), certificate));
        relay.access = Arc::new(AllowAll);
        let mut config = ServerConfig::default();
        config.relay = Some(relay);
        config.quic = Some(QuicConfig::new((any, RELAY_QUIC_PORT)));
        let _server = Server::spawn(config).await.expect("the relay must start");
        let _ = ready.send(());
        std::future::pending::<()>().await;
    })?;
    started.await.context("a relay did not start")
}

/// The least, the middle and the most.
fn spread(mut values: Vec<u64>) -> String {
    values.sort_unstable();
    match (values.first(), values.get(values.len() / 2), values.last()) {
        (Some(least), Some(middle), Some(most)) => format!("{least} / {middle} / {most}"),
        _ => "-".into(),
    }
}

async fn run_lab(only: &str) -> Result<()> {
    let homes = std::env::temp_dir().join(format!("punch-nat-lab-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&homes)?;
    let result = measure(&homes, only).await;
    let _ = std::fs::remove_dir_all(&homes);
    result
}

async fn measure(homes: &Path, only: &str) -> Result<()> {
    let rounds: usize = match std::env::var("NAT_LAB_ROUNDS") {
        Ok(rounds) => rounds.parse()?,
        Err(_) => 1,
    };
    // Real devices have their IPv6 address long before Punch starts.
    let lab = Lab::builder().ipv6_profile(Ipv6Profile::Deterministic);
    let lab = lab.build().await?;
    let internet = lab.add_router("dc").preset(RouterPreset::Public);
    let internet = internet.build().await?;
    for name in RELAYS {
        relay(&lab, &internet, name).await?;
    }

    let mut failures = vec![];
    let networks = [
        ("none", Network::V4(Router::None)),
        ("open", Network::V4(Router::Open)),
        ("moderate", Network::V4(Router::Moderate)),
        ("strict", Network::V4(Router::Strict)),
        ("home", Network::Preset(RouterPreset::Home)),
        ("office", Network::Preset(RouterPreset::Corporate)),
    ];
    println!("\npunch doctor");
    // Changing the lab disturbs connections, so everything is built first.
    let mut devices = vec![];
    for (id, (name, network)) in networks.into_iter().enumerate() {
        let router = network.build(&lab, &format!("c{id}")).await?;
        devices.push((name, device(&lab, &router, &format!("p{id}")).await?));
    }
    let checks = devices.iter().map(|(name, device)| async move {
        let home = homes.join(format!("doctor-{name}"));
        let answer = Program::start(device, &home, &["doctor"])?.line().await?;
        anyhow::Ok((*name, serde_json::from_str::<Diagnosis>(&answer)?))
    });
    for check in futures_util::future::join_all(checks).await {
        let (name, found) = check?;
        let expected = Diagnosis {
            online: true,
            ipv4: name != "office",
            ipv6: name == "home",
            nat: match name {
                "none" => Nat::None,
                "strict" => Nat::Hard,
                "office" => Nat::Unknown,
                _ => Nat::Normal,
            },
            port_mapping: PortMapping::Unavailable,
            vpn: false,
        };
        println!("  {name:<10} {:?}, NAT {:?}", found.outlook(), found.nat);
        if found != expected {
            failures.push(format!("doctor in {name}: {found:?}"));
        }
    }

    let mut pairs = pairs();
    pairs.retain(|pair| pair.name.contains(only));
    let mut results = vec![];
    for round in 0..rounds {
        let mut sites = vec![];
        for (index, pair) in pairs.iter().enumerate() {
            let id = round * pairs.len() + index;
            sites.push((id, Site::build(&lab, &internet, id, *pair).await?));
        }
        let runs = sites.iter().map(|(id, site)| async move {
            let result = meet(site, homes, *id).await;
            (*id, result)
        });
        let mut runs = futures_util::stream::iter(runs).buffer_unordered(AT_ONCE);
        while let Some(result) = runs.next().await {
            results.push(result);
        }
    }
    results.sort_by_key(|(id, _)| *id);

    println!("\nhost + guest, {rounds} round(s): direct, and milliseconds until then,\nthen milliseconds until connected at all");
    for (index, pair) in pairs.iter().enumerate() {
        let mut direct = 0;
        let mut times = vec![];
        let mut connected = vec![];
        for (id, result) in results.iter().filter(|(id, _)| id % pairs.len() == index) {
            let judged = match result {
                Ok(records) => {
                    let guest = &records[1];
                    direct += usize::from(guest.last == Some(ConnectionKind::Direct));
                    times.extend(guest.direct_ms);
                    connected.extend(guest.connect_ms);
                    judge(pair.expected, records)
                }
                Err(error) => Err(anyhow::anyhow!("{error:#}")),
            };
            if let Err(error) = judged {
                failures.push(format!("{}, run {id}: {error:#}", pair.name));
            }
        }
        let (times, connected) = (spread(times), spread(connected));
        println!(
            "  {:<36} {direct}/{rounds}  {times:<20} {connected}",
            pair.name
        );
    }
    ensure!(
        failures.is_empty(),
        "\nNot as expected:\n  {}",
        failures.join("\n  ")
    );
    println!("\nEverything went as expected.");
    Ok(())
}
