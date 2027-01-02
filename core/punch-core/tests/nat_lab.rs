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
//!
//! `-- speed` measures how fast a large file arrives over simulated Ethernet,
//! Wi-Fi and mobile data instead. It needs an optimised build (`--release`) to
//! mean anything, and a folder in memory (`TMPDIR=/dev/shm`) unless the disk is
//! what should be measured. NAT_LAB_ONLY="to 5G" runs only the lines with that in
//! their name, NAT_LAB_STEADY=1 lets no packet overtake another one, and
//! NAT_LAB_OLD=1 uses the settings of Iroh instead of those of Punch. What did not
//! arrive within three minutes counts as 0. Many more packets overtake each other
//! there than in most real networks, so this shows what helps, and not how much.
//! `-- films` plays films through a forwarded port over such lines, as a media
//! server sends them: in pieces of three seconds with pauses, and then in one go.
//! `-- tv` shows a screen for three minutes on a TV in another network.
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
use punch_core::devices::pair::{self, PairingHost};
use punch_core::devices::reach::{Caller, Incoming, Reachable, Shares};
use punch_core::devices::tv::{Near, Through};
use punch_core::devices::{Devices, Permission};
use punch_core::doctor::{self, Diagnosis, Nat, PortMapping};
use punch_core::forward::{ForwardGuest, ForwardHost, ForwardProtocol};
use punch_core::path::{self, IpVersion, PathRecord, Reach, RelayReason};
use punch_core::peer::PORT_VARIABLE;
use punch_core::transfer::{FileReceiver, FileSender};
use punch_core::{ConnectionKind, OperationContext, SessionEvent, DIRECT_ONLY_VARIABLE};
use punch_tv::fake::{Fake, Mood};
use punch_tv::Kind as PieceKind;
use punch_tv::{Codec, Connected, Far, FarPackets, Now, Offer, Piece, Show};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::broadcast::error::RecvError;

const RELAYS: [&str; 2] = ["relay-1.test", "relay-2.test"];
/// Tells devices their public address, but relays nothing.
const DISCOVERY: &str = "discovery.test";
/// Makes a simulated device use only that one.
const DISCOVERY_VARIABLE: &str = "NAT_LAB_DISCOVERY_ONLY";
/// Makes a simulated guest wait until Punch itself gives up.
const REFUSABLE_VARIABLE: &str = "NAT_LAB_REFUSABLE";
/// Makes a simulated device send a file of this many bytes, and the other one
/// answer with how long that took.
const FILE_SIZE_VARIABLE: &str = "NAT_LAB_FILE_SIZE";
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
    let relays: &[&str] = match std::env::var(DISCOVERY_VARIABLE) {
        Ok(_) => &[DISCOVERY],
        Err(_) => &RELAYS,
    };
    let relays = relays
        .iter()
        .map(|name| format!("https://{name}").parse::<RelayUrl>().unwrap());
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
                    let patience = match std::env::var(REFUSABLE_VARIABLE) {
                        Ok(_) => Duration::from_secs(40),
                        Err(_) => PATIENCE,
                    };
                    let _ = tokio::time::timeout(patience, direct).await;
                }
                tokio::time::sleep(LINGER).await;
                stop.cancel();
            });
            let (_keyboard, input) = tokio::io::duplex(64);
            let input = BufReader::new(input);
            match chat::join(server, code, false, input, tokio::io::sink(), context).await {
                Err(error) if error.to_string().contains("only direct connections") => {
                    REFUSED.into()
                }
                result => {
                    result?;
                    last_record().await?
                }
            }
        }
        ["send", server] => {
            let file = home()?.join("file.bin");
            // Not compressible, and different everywhere.
            let words = (0..file_size()? / 8).map(|n| n.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let content: Vec<u8> = words.flat_map(u64::to_le_bytes).collect();
            std::fs::create_dir_all(home()?)?;
            std::fs::write(&file, content)?;
            let sender = FileSender::open(server, &file, OperationContext::default()).await?;
            println!("{}", *sender.code().reveal());
            sender.send(1).await?;
            last_record().await?
        }
        ["receive", server, code] => {
            let context = OperationContext::default();
            let mut events = context.subscribe();
            let receiver = FileReceiver::open(server, code, context).await?;
            let folder = home()?.join("received");
            std::fs::create_dir_all(&folder)?;
            let began = tokio::spawn(async move {
                let (mut began, mut tenths) = (None, vec![]);
                loop {
                    match events.recv().await {
                        Ok(SessionEvent::TransferProgress(it)) if it.transferred > 0 => {
                            let began = *began.get_or_insert_with(Instant::now);
                            while tenths.len() < 11
                                && it.transferred * 10 >= it.total * tenths.len() as u64
                            {
                                tenths.push(began.elapsed().as_millis());
                            }
                            if it.transferred >= it.total {
                                eprintln!("    ms for each tenth: {tenths:?}");
                                return Some(began);
                            }
                        }
                        Ok(SessionEvent::ConnectionEstablished { connection }) => {
                            eprintln!(
                                "    {connection:?} after {:?}",
                                began.map(|it: Instant| it.elapsed())
                            );
                        }
                        Err(RecvError::Closed) => return began,
                        _ => {}
                    }
                }
            });
            receiver.accept(&folder).await?;
            match std::env::var(FILE_SIZE_VARIABLE) {
                // From the first byte until the file is checked and in its place.
                Ok(_) => {
                    let began = began.await?.context("no progress")?;
                    began.elapsed().as_millis().to_string()
                }
                Err(_) => last_record().await?,
            }
        }
        ["tv-helper", server] => {
            let devices = devices().await?;
            let context = OperationContext::default();
            let host = PairingHost::open(server, devices.clone(), None, context.clone()).await?;
            println!("{}", *host.code().reveal());
            let phone = host.wait().await?.approve().await?;
            devices.allow(&phone.id, Permission::Tv).await?;
            let shares = Shares::default();
            let (_reachable, mut questions) =
                Reachable::start(server, devices, shares, context.clone());
            let Some(Incoming::Tv(request)) = questions.recv().await else {
                bail!("not for a TV");
            };
            let fake = Fake::start(Mood::Good, 0).await;
            let near = Near {
                id: "1".into(),
                name: "TV".into(),
                model: String::new(),
                address: fake.address,
            };
            let helping = tokio::spawn(async move {
                let find = || std::future::ready(vec![near.clone()]);
                request.help(&context, find).await
            });
            let answer = look_at(fake).await?;
            helping.abort();
            answer
        }
        ["tv-caller", server, code] => {
            let devices = devices().await?;
            let context = OperationContext::default();
            let met = pair::join(server, code, devices.clone(), None, context.clone()).await?;
            let computer = met.approve().await?;
            let caller = Caller {
                server: server.to_string(),
                devices,
                context: context.with_direct_only(true),
            };
            let mut helper = loop {
                match caller.tv_helper(&computer.name).await {
                    Ok(helper) => break helper,
                    Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
                }
            };
            helper.find().await?;
            show(helper.connect("1").await?).await?
        }
        ["film-host", server] => {
            let port = serve_films().await?;
            let context = OperationContext::default();
            let tcp = ForwardProtocol::Tcp;
            let host = ForwardHost::open(server, port, tcp, 1, context).await?;
            println!("{}", *host.code().reveal());
            host.run().await?;
            String::new()
        }
        ["film-guest", server, code, mbit] => {
            let context = OperationContext::default();
            let stop = context.cancellation_token();
            let guest = ForwardGuest::open(server, code, context).await?;
            let bound = guest.bind(None).await?;
            let port = bound.local_port();
            tokio::spawn(bound.run());
            let answer = watch(port, mbit.parse()?).await?;
            stop.cancel();
            answer
        }
        ["paired-host", server] => {
            let devices = devices().await?;
            let context = OperationContext::default();
            let host = PairingHost::open(server, devices.clone(), None, context.clone()).await?;
            println!("{}", *host.code().reveal());
            let phone = host.wait().await?.approve().await?;
            devices.allow(&phone.id, Permission::Chat).await?;
            let shares = Shares::default();
            let (_reachable, mut questions) =
                Reachable::start(server, devices, shares, context.clone());
            let Some(Incoming::Chat(request)) = questions.recv().await else {
                bail!("not a chat");
            };
            let (_keyboard, input) = tokio::io::duplex(64);
            let input = BufReader::new(input);
            request
                .accept(false, input, tokio::io::sink(), &context)
                .await?;
            last_record().await?
        }
        ["paired-guest", server, code] => {
            let devices = devices().await?;
            let context = OperationContext::default();
            // Pairing itself does not have to be direct here.
            let pairing = context.clone().with_direct_only(false);
            let met = pair::join(server, code, devices.clone(), None, pairing).await?;
            let computer = met.approve().await?;
            let caller = Caller {
                server: server.to_string(),
                devices,
                context,
            };
            // The other side needs a moment until it can be called.
            while caller.look(&computer.name).await.is_err() {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            let (keyboard, input) = tokio::io::duplex(64);
            tokio::spawn(async move {
                // The chat only begins once the connection is direct.
                tokio::time::sleep(PATIENCE).await;
                drop(keyboard);
            });
            let input = BufReader::new(input);
            caller
                .chat(&computer.name, false, input, tokio::io::sink())
                .await?;
            last_record().await?
        }
        _ => bail!("unknown arguments"),
    };
    println!("{answer}");
    Ok(())
}

fn home() -> Result<PathBuf> {
    Ok(std::env::var_os("PUNCH_HOME").context("no home")?.into())
}

/// The keys and paired devices of this one.
async fn devices() -> Result<Devices> {
    std::fs::create_dir_all(home()?)?;
    Devices::open_in(home()?.join("devices")).await
}

async fn last_record() -> Result<String> {
    let records = path::history().await?;
    Ok(serde_json::to_string(
        records.last().context("nothing was recorded")?,
    )?)
}

fn file_size() -> Result<u64> {
    Ok(match std::env::var(FILE_SIZE_VARIABLE) {
        Ok(size) => size.parse()?,
        Err(_) => FILE_SIZE,
    })
}

/// What a guest says if there was no direct path and nothing else was allowed.
const REFUSED: &str = "refused";

/// This program again, as `device`.
struct Program {
    _process: Child,
    output: Lines<BufReader<ChildStdout>>,
}

impl Program {
    fn start(
        device: &Device,
        home: &Path,
        arguments: &[&str],
        variables: &[(&str, &str)],
    ) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("device")
            .args(arguments)
            .env("PUNCH_HOME", home)
            // Never the real one of whoever runs this.
            .env("PUNCH_KEY_STORE", "file")
            .envs(variables.iter().copied())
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
        self.line_in(180).await
    }

    async fn line_in(&mut self, seconds: u64) -> Result<String> {
        tokio::time::timeout(Duration::from_secs(seconds), self.output.next_line())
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
    device_on(
        lab,
        router,
        name,
        LinkCondition::new().latency_ms(LATENCY_MS),
    )
    .await
}

async fn device_on(
    lab: &Lab,
    router: &patchbay::Router,
    name: &str,
    condition: LinkCondition,
) -> Result<Device> {
    let link = IfaceConfig::routed(router.id()).condition(condition, LinkDirection::Both);
    lab.add_device(name).uplink(link).build().await
}

#[derive(Clone, Copy)]
enum Expected {
    Direct,
    DirectOver(IpVersion),
    SameNetwork,
    /// Only by guessing a port of the hard router.
    Guessed,
    /// Stays on the relay, and at least one side knows that this is why.
    Relay(RelayReason),
    /// No connection, because it would not be direct.
    Refused,
}

/// What is special about a pair, always on the host's side.
#[derive(Clone, Copy, PartialEq)]
enum Special {
    Nothing,
    /// The router opens a port when asked with NAT-PMP.
    PortMapping,
    /// Somebody has forwarded this port in the router, and told Punch.
    FixedPort,
    DirectOnly,
    /// The same, but the devices are paired and need no code.
    Paired,
    /// Neither side has a server that would relay anything.
    DiscoveryOnly,
    /// Sends a file instead of chatting.
    File,
    /// The router lets no packets between the devices through at first.
    Late,
}

/// Large enough for Punch to wait for a direct path first.
const FILE_SIZE: u64 = 16 * 1024 * 1024;
const FIXED_PORT: &str = "45678";
const LATE: Duration = Duration::from_secs(6);

#[derive(Clone, Copy)]
struct Pair {
    name: &'static str,
    host: Network,
    /// `None` puts the guest into the same network as the host.
    guest: Option<Network>,
    expected: Expected,
    special: Special,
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
            let guessing = strict && closed(host) && closed(guest);
            // Too many ports to guess on both sides at once.
            let gap = host == Router::Strict && guest == Router::Strict;
            pairs.push(Pair {
                name: format!("{host_name} + {guest_name}").leak(),
                host: Network::V4(host),
                guest: Some(Network::V4(guest)),
                expected: if gap {
                    Relay(RelayReason::HardNat)
                } else if guessing {
                    Guessed
                } else {
                    Direct
                },
                special: Special::Nothing,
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
        special: Special::Nothing,
    };
    let special = |name, host, guest, expected, special| Pair {
        name,
        host: Network::V4(host),
        guest: Some(Network::V4(guest)),
        expected,
        special,
    };
    let (moderate, strict) = (Router::Moderate, Router::Strict);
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
        special(
            "strict with port mapping + strict",
            strict,
            strict,
            Direct,
            Special::PortMapping,
        ),
        special(
            "strict with fixed port + strict",
            strict,
            strict,
            Direct,
            Special::FixedPort,
        ),
        special(
            "direct only, moderate + strict",
            moderate,
            strict,
            Guessed,
            Special::DirectOnly,
        ),
        special(
            "paired and direct only, moderate + strict",
            moderate,
            strict,
            Guessed,
            Special::Paired,
        ),
        special(
            "direct only, strict + strict",
            strict,
            strict,
            Refused,
            Special::DirectOnly,
        ),
        special(
            "without a relay, moderate + moderate",
            moderate,
            moderate,
            Direct,
            Special::DiscoveryOnly,
        ),
        special(
            "a file, moderate + moderate",
            moderate,
            moderate,
            Direct,
            Special::File,
        ),
        special(
            "a file, moderate + strict",
            moderate,
            strict,
            Guessed,
            Special::File,
        ),
        special(
            "blocked at first, moderate + moderate",
            moderate,
            moderate,
            Direct,
            Special::Late,
        ),
    ]);
    pairs
}

/// What the host and the guest recorded, or nothing if the guest was refused.
type Records = Option<[PathRecord; 2]>;

/// The devices of one pair, and one for their signalling server.
struct Site {
    host: Device,
    guest: Device,
    signal: Device,
    host_router: patchbay::Router,
    special: Special,
}

impl Site {
    async fn build(lab: &Lab, internet: &patchbay::Router, id: usize, pair: Pair) -> Result<Self> {
        let host_router = pair.host.build(lab, &format!("r{id}h")).await?;
        let host = device(lab, &host_router, &format!("d{id}h")).await?;
        let guest_router = match pair.guest {
            Some(network) => network.build(lab, &format!("r{id}g")).await?,
            None => host_router.clone(),
        };
        let guest = device(lab, &guest_router, &format!("d{id}g")).await?;
        let signal = lab.add_device(&format!("s{id}")).uplink(internet.id());
        let signal = signal.build().await?;
        let site = Self {
            host,
            guest,
            signal,
            host_router,
            special: pair.special,
        };
        match pair.special {
            Special::PortMapping => map_ports_on_request(&site.host_router)?,
            Special::FixedPort => {
                let host = site.host.ip().context("no IPv4")?;
                let port = FIXED_PORT.parse()?;
                forward_port(&site.host_router, port, SocketAddrV4::new(host, port))?;
            }
            _ => {}
        }
        Ok(site)
    }
}

/// Change the rules of a router.
fn nft(router: &patchbay::Router, rules: &str) -> Result<()> {
    let mut command = std::process::Command::new("nft");
    command.arg(rules);
    let status = router.spawn_command_sync(command)?.wait()?;
    ensure!(status.success(), "nft failed: {rules}");
    Ok(())
}

fn forward_port(router: &patchbay::Router, public: u16, device: SocketAddrV4) -> Result<()> {
    let address = router.uplink_ip().context("no public address")?;
    nft(
        router,
        &format!(
            "add table ip forwarded; \
             add chain ip forwarded in {{ type nat hook prerouting priority -110; }}; \
             add rule ip forwarded in ip daddr {address} udp dport {public} dnat to {device}; \
             insert rule ip filter forward ct status dnat accept"
        ),
    )
}

/// A NAT-PMP server (RFC 6886) that can only do what Punch needs.
fn map_ports_on_request(router: &patchbay::Router) -> Result<()> {
    router.spawn(async move |router| {
        let public = router.uplink_ip().expect("no public address");
        let socket = UdpSocket::bind("0.0.0.0:5351").await.unwrap();
        let mut request = [0; 64];
        loop {
            let (length, from) = socket.recv_from(&mut request).await.unwrap();
            let SocketAddr::V4(from) = from else { continue };
            let mut answer = vec![0, 128 + request[1], 0, 0, 0, 0, 0, 1];
            match (request[0], request[1], length) {
                (0, 0, 2) => answer.extend(public.octets()),
                (0, 1, 12) => {
                    let port = u16::from_be_bytes([request[4], request[5]]);
                    forward_port(&router, port, SocketAddrV4::new(*from.ip(), port)).unwrap();
                    answer.extend(port.to_be_bytes());
                    answer.extend(port.to_be_bytes());
                    answer.extend(7200u32.to_be_bytes());
                }
                _ => continue,
            }
            let _ = socket.send_to(&answer, from).await;
        }
    })?;
    Ok(())
}

async fn meet(site: &Site, homes: &Path, id: usize, attempt: u16) -> Result<Records> {
    let honest: common::Tamper = Box::new(|_, payload| vec![payload]);
    let address = site
        .signal
        .ip()
        .context("the signalling server has no address")?;
    let paired = site.special == Special::Paired;
    // Office networks often allow no other ports than those of websites. The
    // server of an earlier attempt still has its port.
    let here = format!("0.0.0.0:{}", 80 + attempt);
    let server = site.signal.spawn(async move |_| match paired {
        true => common::switchboard_at(&here).await,
        false => common::server_at(&here, honest).await.0,
    })?;
    let server = server.await?.replace("0.0.0.0", &address.to_string());

    let home = |side: &str| homes.join(format!("{id}-{side}"));
    let (for_host, for_guest): (&[_], &[_]) = match site.special {
        Special::FixedPort => (&[(PORT_VARIABLE, FIXED_PORT)], &[]),
        // The one who calls asks for it, because the other one would then also
        // want it for pairing.
        Special::Paired => (&[], &[(DIRECT_ONLY_VARIABLE, "1")]),
        Special::DirectOnly => (
            &[(DIRECT_ONLY_VARIABLE, "1")],
            // It is enough if one side asks for it.
            &[(REFUSABLE_VARIABLE, "1")],
        ),
        Special::DiscoveryOnly => (&[(DISCOVERY_VARIABLE, "1")], &[(DISCOVERY_VARIABLE, "1")]),
        _ => (&[], &[]),
    };
    let (hosting, joining) = match site.special {
        Special::File => ("send", "receive"),
        Special::Paired => ("paired-host", "paired-guest"),
        _ => ("host", "guest"),
    };
    let mut host = Program::start(&site.host, &home("host"), &[hosting, &server], for_host)?;
    let code = host.line().await.context("the host")?;
    if site.special == Special::Late {
        nft(
            &site.host_router,
            "add table ip late; \
             add chain ip late forward { type filter hook forward priority -10; }; \
             add rule ip late forward udp dport != 7842 udp sport != 7842 drop",
        )?;
        let router = site.host_router.clone();
        tokio::spawn(async move {
            tokio::time::sleep(LATE).await;
            nft(&router, "delete table ip late").unwrap();
        });
    }
    let arguments = [joining, &server, &code];
    let mut guest = Program::start(&site.guest, &home("guest"), &arguments, for_guest)?;
    let host = async { host.line().await.context("the host") };
    let guest = async { guest.line().await.context("the guest") };
    let guest = async {
        let said = guest.await?;
        // The host then goes on waiting for another guest.
        ensure!(said != REFUSED, REFUSED);
        Ok(said)
    };
    match tokio::try_join!(host, guest) {
        Ok((host, guest)) => Ok(Some([
            serde_json::from_str(&host)?,
            serde_json::from_str(&guest)?,
        ])),
        Err(error) if error.to_string() == REFUSED => Ok(None),
        Err(error) => Err(error),
    }
}

fn judge(expected: Expected, records: &Records) -> Result<()> {
    let Some(records) = records else {
        ensure!(matches!(expected, Expected::Refused), "refused");
        return Ok(());
    };
    ensure!(!matches!(expected, Expected::Refused), "was not refused");
    for record in records {
        let direct = record.last == Some(ConnectionKind::Direct);
        match expected {
            Expected::Relay(_) => ensure!(!direct, "direct, which was not possible before"),
            _ => ensure!(direct, "stayed on the relay: {:?}", record.relay_reason),
        }
        ensure!(
            record.guessed == matches!(expected, Expected::Guessed),
            "guessed: {}",
            record.guessed
        );
        match expected {
            Expected::DirectOver(ip) => ensure!(record.ip == Some(ip), "over {:?}", record.ip),
            Expected::SameNetwork => ensure!(
                record.reach == Some(Reach::LocalNetwork),
                "went through {:?}",
                record.reach
            ),
            // The IPv6 addresses of the lab are private ones.
            Expected::Direct | Expected::Guessed => ensure!(
                record.reach == Some(Reach::Internet) || record.ip == Some(IpVersion::V6),
                "counted as {:?}",
                record.reach
            ),
            Expected::Relay(_) | Expected::Refused => {}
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
    let relays = name != DISCOVERY;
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
        let mut quic = QuicConfig::new((any, RELAY_QUIC_PORT));
        quic.server_config = Some(server_config.clone());
        let certificate = CertConfig::Manual { server_config };
        let mut relay = RelayServerConfig::new((any, 80));
        relay.tls = Some(TlsConfig::new((any, 443), certificate));
        relay.access = Arc::new(AllowAll);
        let mut config = ServerConfig::default();
        config.relay = relays.then_some(relay);
        config.quic = Some(quic);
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
    let result = match only {
        "speed" => measure_speed(&homes).await,
        "tv" => measure_tv(&homes).await,
        "films" => measure_films(&homes).await,
        _ => measure(&homes, only).await,
    };
    let _ = std::fs::remove_dir_all(&homes);
    result
}

fn rounds() -> Result<usize> {
    Ok(match std::env::var("NAT_LAB_ROUNDS") {
        Ok(rounds) => rounds.parse()?,
        Err(_) => 1,
    })
}

async fn build_internet() -> Result<(Lab, patchbay::Router)> {
    // Real devices have their IPv6 address long before Punch starts.
    let lab = Lab::builder().ipv6_profile(Ipv6Profile::Deterministic);
    let lab = lab.build().await?;
    let internet = lab.add_router("dc").preset(RouterPreset::Public);
    let internet = internet.build().await?;
    for name in RELAYS.into_iter().chain([DISCOVERY]) {
        relay(&lab, &internet, name).await?;
    }
    Ok((lab, internet))
}

/// How long something is shown on a TV.
fn shown() -> Duration {
    let seconds = std::env::var("NAT_LAB_SECONDS").ok();
    Duration::from_secs(seconds.and_then(|it| it.parse().ok()).unwrap_or(180))
}

/// Shows pictures of the size that they should have, 30 in a second.
async fn show(through: Through) -> Result<String> {
    let packets = FarPackets {
        port: through.port,
        send: through.send,
        receive: through.receive,
    };
    let stream = Box::new(through.stream);
    let tv = Connected::through(Far { stream, packets }).await?;
    let offer = Offer {
        codecs: vec![Codec::H264],
        sound: true,
        width: 1920,
        height: 1080,
        frames: 30,
    };
    let show = Show::start(tv, &offer).await?;
    let began = Instant::now();
    let (mut left_out, mut bits) = (0, vec![]);
    let mut frames = tokio::time::interval(Duration::from_micros(33_333));
    while began.elapsed() < shown() {
        frames.tick().await;
        let time = began.elapsed().as_micros() as i64;
        let sound = Piece {
            kind: PieceKind::Sound,
            is_key: true,
            time,
            data: vec![1; 320],
        };
        let now = Now {
            key: show.now().key,
            ..show.add(sound).await
        };
        ensure!(
            now.end.is_none(),
            "it ended after {:?}: {now:?}",
            began.elapsed()
        );
        bits.push(u64::from(now.bits) / 1000);
        if now.wait {
            left_out += 1;
            continue;
        }
        // Some show a lot that is new, as when somebody scrolls.
        let usual = now.bits as usize / 8 / 30;
        let size = match (now.key, rand::random_range(0..30)) {
            // A whole screen with text is large, however few bits there should be.
            (true, _) => (usual * 8).max(150_000),
            (_, 0) => usual * 4,
            _ => usual * 8 / 10,
        };
        let picture = Piece {
            kind: PieceKind::Picture,
            is_key: now.key,
            time,
            data: vec![2; size],
        };
        show.add(picture).await;
    }
    drop(show);
    tokio::time::sleep(Duration::from_secs(2)).await;
    Ok(format!("{left_out} left out, kbit/s {}", spread(bits)))
}

/// What a person in front of the TV would see: the longest time with the same
/// picture, and how often that was longer than a quarter or half of a second.
async fn look_at(mut fake: Fake) -> Result<String> {
    let mut came = vec![];
    let mut sounds = 0;
    while let Ok(Some(it)) = tokio::time::timeout(Duration::from_secs(60), fake.shown.recv()).await
    {
        if it.is_sound {
            sounds += 1;
            continue;
        }
        came.push((Instant::now(), f64::from(it.time) / 90_000.0));
    }
    let first = came.first().context("nothing came")?.0;
    let at = |it: Instant| it.duration_since(first).as_secs_f64();
    let early = came.iter().map(|it| at(it.0) - it.1);
    // A TV shows each one that long after the fastest could come.
    let begin = early.fold(f64::MAX, f64::min) + 0.7;
    let shown: Vec<f64> = came.iter().map(|it| at(it.0).max(begin + it.1)).collect();
    let mut still: Vec<f64> = shown.windows(2).map(|it| it[1] - it[0]).collect();
    still.sort_unstable_by(f64::total_cmp);
    let more = |than: f64| still.iter().filter(|it| **it > than).count();
    Ok(format!(
        "{} pictures, {sounds} of sound, longest still {:.2} s, {} over 0.25 s, {} over 0.5 s",
        came.len(),
        still.last().unwrap_or(&0.0),
        more(0.25),
        more(0.5)
    ))
}

/// Whether a screen can be shown on a TV in another network.
async fn measure_tv(homes: &Path) -> Result<()> {
    let (wifi, mobile) = (LinkCondition::wifi(), LinkCondition::mobile_4g());
    let fiber = LinkCondition::new().latency_ms(5).buffer_ms(40);
    let abroad = fiber.latency_ms(40).rate_mbit(50);
    let cases = [
        ("fiber to fiber", fiber.rate_mbit(100), fiber.rate_mbit(100)),
        ("Wi-Fi to Wi-Fi", wifi, wifi),
        ("abroad, 3% lost", abroad.loss_pct(3.0), abroad),
        ("mobile data to Wi-Fi", mobile, wifi),
        (
            "bad Wi-Fi to fiber",
            LinkCondition::wifi_bad(),
            fiber.rate_mbit(100),
        ),
        ("slow upload to Wi-Fi", fiber.rate_mbit(3), wifi),
    ];
    let only = std::env::var("NAT_LAB_ONLY").unwrap_or_default();
    let cases = cases.into_iter().filter(|it| it.0.contains(&only));
    let cases: Vec<_> = cases.collect();
    let (lab, internet) = build_internet().await?;
    let network = Network::V4(Router::Moderate);
    let mut sites = vec![];
    for (id, (_, caller, helper)) in cases.iter().copied().enumerate() {
        let routers = [
            network.build(&lab, &format!("r{id}c")).await?,
            network.build(&lab, &format!("r{id}h")).await?,
        ];
        let caller = device_on(&lab, &routers[0], &format!("d{id}c"), caller).await?;
        let helper = device_on(&lab, &routers[1], &format!("d{id}h"), helper).await?;
        let signal = lab.add_device(&format!("s{id}")).uplink(internet.id());
        sites.push((caller, helper, signal.build().await?));
    }
    println!();
    let sites = cases.iter().zip(&sites).enumerate();
    let all = sites.map(|(id, ((name, ..), site))| async move {
        let server = site
            .2
            .spawn(async move |_| common::switchboard_at("0.0.0.0:80").await)?;
        let address = site.2.ip().context("the server has no address")?;
        let server = server.await?.replace("0.0.0.0", &address.to_string());
        let homes = homes.join(id.to_string());
        let (one, other) = (homes.join("helper"), homes.join("caller"));
        let mut helper = Program::start(&site.1, &one, &["tv-helper", &server], &[])?;
        let code = helper.line().await.context("the helper")?;
        let arguments = ["tv-caller", &server, &code];
        let mut caller = Program::start(&site.0, &other, &arguments, &[])?;
        let (sent, seen) = tokio::join!(caller.line_in(300), helper.line_in(300));
        anyhow::Ok(format!("  {name:<22} {}; {}", seen?, sent?))
    });
    for line in futures_util::future::join_all(all).await {
        println!("{}", line.unwrap_or_else(|error| format!("{error:#}")));
    }
    Ok(())
}

/// How long a piece of a film is.
const PIECE: Duration = Duration::from_secs(3);
const PIECES: u32 = 20;

/// A server for films, like those that people have at home. Each request says how
/// many bytes, and how many of them a second at most.
async fn serve_films() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((mut player, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (size, most) = (player.read_u64().await?, player.read_u64().await?);
                let (began, mut sent) = (Instant::now(), 0);
                let part = vec![7; 50_000];
                while sent < size {
                    let due = Duration::from_secs_f64(sent as f64 / most as f64);
                    tokio::time::sleep_until((began + due).into()).await;
                    player.write_all(&part).await?;
                    sent += part.len() as u64;
                }
                anyhow::Ok(())
            });
        }
    });
    Ok(port)
}

/// Plays a film through a forwarded port, first in pieces and then in one go. How
/// late something came, in milliseconds.
async fn watch(port: u16, mbit: u64) -> Result<String> {
    let bytes = mbit * 125_000;
    let ask = |size: u64, most: u64| async move {
        let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
        server.write_u64(size).await?;
        server.write_u64(most).await?;
        anyhow::Ok(server)
    };
    let mut buffer = vec![0; 50_000];
    let mut pieces = vec![];
    for _ in 0..PIECES {
        let began = Instant::now();
        let mut server = ask(bytes * PIECE.as_secs(), u64::MAX).await?;
        while server.read(&mut buffer).await? > 0 {}
        pieces.push(began.elapsed().as_millis() as u64);
        tokio::time::sleep(PIECE.saturating_sub(began.elapsed())).await;
    }
    let size = bytes * 30;
    let mut server = ask(size, bytes).await?;
    let (began, mut got) = (Instant::now(), 0);
    let mut late = vec![0; 30];
    while got < size {
        let count = server.read(&mut buffer).await? as u64;
        ensure!(count > 0, "the film ended early");
        got += count;
        let due = got as f64 / bytes as f64;
        let second = (due as usize).min(29);
        let now = ((began.elapsed().as_secs_f64() - due) * 1000.0).max(0.0) as u64;
        late[second] = now.max(late[second]);
    }
    eprintln!("    pieces {pieces:?}");
    eprintln!("    in one go, late {late:?}");
    Ok(format!("{} {}", spread(pieces), spread(late)))
}

/// Whether films play well through a forwarded port.
async fn measure_films(homes: &Path) -> Result<()> {
    let wifi = LinkCondition::wifi();
    let fiber = LinkCondition::new().latency_ms(5).buffer_ms(40);
    let late = LinkCondition::new().rate_mbit(300).latency_ms(15);
    let to_5g = late.jitter_ms(4).buffer_ms(300);
    let cases = [
        ("fiber to Wi-Fi", fiber.rate_mbit(100), wifi, 20),
        ("fiber to Wi-Fi", fiber.rate_mbit(300), wifi, 80),
        ("slow upload to Wi-Fi", fiber.rate_mbit(20), wifi, 8),
        (
            "fiber to mobile data",
            fiber.rate_mbit(100),
            LinkCondition::mobile_4g(),
            8,
        ),
        ("fiber to 5G", fiber.rate_mbit(300), to_5g, 40),
        (
            "fiber to fiber",
            fiber.rate_mbit(300),
            fiber.rate_mbit(300),
            80,
        ),
    ];
    let steady = std::env::var_os("NAT_LAB_STEADY").is_some();
    let only = std::env::var("NAT_LAB_ONLY").unwrap_or_default();
    let named = |name: &str, mbit: u64| format!("{name} {mbit}").contains(&only);
    let cases: Vec<_> = cases.into_iter().filter(|it| named(it.0, it.3)).collect();
    let (lab, internet) = build_internet().await?;
    let network = Network::V4(Router::Moderate);
    let mut sites = vec![];
    for (id, (_, host, guest, _)) in cases.iter().copied().enumerate() {
        let even = |it: LinkCondition| if steady { it.jitter_ms(0) } else { it };
        let routers = [
            network.build(&lab, &format!("r{id}h")).await?,
            network.build(&lab, &format!("r{id}g")).await?,
        ];
        let host = device_on(&lab, &routers[0], &format!("d{id}h"), even(host)).await?;
        let guest = device_on(&lab, &routers[1], &format!("d{id}g"), even(guest)).await?;
        let signal = lab.add_device(&format!("s{id}")).uplink(internet.id());
        sites.push((host, guest, signal.build().await?));
    }
    println!("\nms, least / middle / most: for 3 s of a film, and late if it flows");
    let sites = cases.iter().zip(&sites).enumerate();
    let all = sites.map(|(id, ((name, _, _, mbit), site))| async move {
        let honest: common::Tamper = Box::new(|_, payload| vec![payload]);
        let server = site
            .2
            .spawn(async move |_| common::server_at("0.0.0.0:80", honest).await.0)?;
        let address = site.2.ip().context("the server has no address")?;
        let server = server.await?.replace("0.0.0.0", &address.to_string());
        let homes = homes.join(id.to_string());
        let (one, other) = (homes.join("host"), homes.join("guest"));
        let mut host = Program::start(&site.0, &one, &["film-host", &server], &[])?;
        let code = host.line().await.context("the host")?;
        let arguments = ["film-guest", &server, &code, &mbit.to_string()];
        let mut guest = Program::start(&site.1, &other, &arguments, &[])?;
        let answer = guest.line().await;
        anyhow::Ok(format!("  {name:<22} {mbit:>3} Mbit/s: {}", answer?))
    });
    for line in futures_util::future::join_all(all).await {
        println!("{}", line.unwrap_or_else(|error| format!("{error:#}")));
    }
    Ok(())
}

/// How fast a file arrives, one transfer at a time.
async fn measure_speed(homes: &Path) -> Result<()> {
    const MB: u64 = 1024 * 1024;
    // 20 ms to the other side and back, as within a country.
    let ethernet = LinkCondition::new().latency_ms(5).rate_mbit(1_000);
    let ethernet = ethernet.buffer_ms(20);
    let (wifi, mobile) = (LinkCondition::wifi(), LinkCondition::mobile_4g());
    // 5G in a city: fast to the phone, much slower from it.
    let to_5g = LinkCondition::new().rate_mbit(300).latency_ms(15);
    let to_5g = to_5g
        .jitter_ms(8)
        .loss_pct(0.2)
        .loss_burst_pkts(6)
        .buffer_ms(80);
    let from_5g = to_5g.rate_mbit(50);
    // Mobile networks repeat what gets lost on the air themselves. So mostly,
    // packets come late instead, and wait in long queues.
    let late = to_5g.loss_pct(0.0).jitter_ms(4).buffer_ms(300);
    let fast_wifi = wifi.rate_mbit(1_000);
    let fast_5g = late.rate_mbit(1_000).buffer_ms(100);
    let faster = ethernet.rate_mbit(2_500);
    let cases = [
        ("fast Wi-Fi to fast Wi-Fi", fast_wifi, fast_wifi, 512 * MB),
        ("Ethernet to fast 5G", ethernet, fast_5g, 512 * MB),
        ("2.5 Gbit Ethernet", faster, faster, 1024 * MB),
        ("Ethernet, large file", ethernet, ethernet, 1024 * MB),
        ("Ethernet to Ethernet", ethernet, ethernet, 128 * MB),
        ("Wi-Fi to Wi-Fi", wifi, wifi, 64 * MB),
        ("Wi-Fi to mobile data", wifi, mobile, 24 * MB),
        ("mobile data to Wi-Fi", mobile, wifi, 24 * MB),
        ("Ethernet to 5G", ethernet, to_5g, 128 * MB),
        ("Wi-Fi to 5G", wifi, to_5g, 64 * MB),
        ("5G to Wi-Fi", from_5g, wifi, 24 * MB),
        ("Ethernet to 5G, no loss", ethernet, late, 128 * MB),
        (
            "bad Wi-Fi to Ethernet",
            LinkCondition::wifi_bad(),
            ethernet,
            12 * MB,
        ),
    ];
    // Only some of them, and without packets that overtake each other.
    let only = std::env::var("NAT_LAB_ONLY").unwrap_or_default();
    let steady = std::env::var_os("NAT_LAB_STEADY").is_some();
    let cases: Vec<_> = cases
        .into_iter()
        .filter(|it| it.0.contains(&only))
        .map(|(name, host, guest, size)| match steady {
            true => (name, host.jitter_ms(0), guest.jitter_ms(0), size),
            false => (name, host, guest, size),
        })
        .collect();
    let (lab, internet) = build_internet().await?;
    let network = Network::V4(Router::Moderate);
    let mut sites = vec![];
    for (id, (_, host, guest, _)) in cases.iter().enumerate() {
        let routers = [
            network.build(&lab, &format!("r{id}h")).await?,
            network.build(&lab, &format!("r{id}g")).await?,
        ];
        let host = device_on(&lab, &routers[0], &format!("d{id}h"), *host).await?;
        let guest = device_on(&lab, &routers[1], &format!("d{id}g"), *guest).await?;
        let signal = lab.add_device(&format!("s{id}")).uplink(internet.id());
        let signal = signal.build().await?;
        sites.push((host, guest, signal));
    }
    println!("\nMB/s, least / middle / most");
    for (id, ((name, host, guest, size), site)) in cases.iter().zip(&sites).enumerate() {
        let limit = [host, guest].iter().filter_map(|it| it.rate_kbit).min();
        let limit = limit.map_or(0, |it| u64::from(it) / 8_000);
        if std::env::var_os("NAT_LAB_IPERF").is_some() {
            // What the lab can do without Punch.
            let to = site.2.ip().context("no address")?.to_string();
            for with in [&["-R"][..], &[], &["-u", "-b", "0", "-l", "1400"]] {
                let mut server = Command::new("iperf3");
                server
                    .args(["-s", "-1"])
                    .stdout(std::process::Stdio::null())
                    .kill_on_drop(true);
                let _server = site.2.spawn_command(server)?;
                tokio::time::sleep(Duration::from_millis(500)).await;
                let mut client = Command::new("iperf3");
                client.args(["-c", &to, "-t", "5", "-f", "M"]).args(with);
                client
                    .stdout(std::process::Stdio::piped())
                    .kill_on_drop(true);
                let output = site.0.spawn_command(client)?.wait_with_output().await?;
                let said = String::from_utf8_lossy(&output.stdout).into_owned();
                for line in said
                    .lines()
                    .filter(|it| it.contains("sender") || it.contains("receiver"))
                {
                    println!("  iperf3 {with:?}: {line}");
                }
            }
        }
        let mut speeds = vec![];
        for round in 0..rounds()? {
            let honest: common::Tamper = Box::new(|_, payload| vec![payload]);
            let here = format!("0.0.0.0:{}", 80 + round);
            let server = site
                .2
                .spawn(async move |_| common::server_at(&here, honest).await.0)?;
            let address = site
                .2
                .ip()
                .context("the signalling server has no address")?;
            let server = server.await?.replace("0.0.0.0", &address.to_string());
            let size = size.to_string();
            let variables = [(FILE_SIZE_VARIABLE, size.as_str())];
            let homes = homes.join(format!("{id}-{round}"));
            let (sending, receiving) = (homes.join("host"), homes.join("guest"));
            let mut host = Program::start(&site.0, &sending, &["send", &server], &variables)?;
            let code = host.line().await.context("the host")?;
            let arguments = ["receive", &server, &code];
            let mut guest = Program::start(&site.1, &receiving, &arguments, &variables)?;
            // The slowest way still says something: it did not arrive in time.
            speeds.push(match guest.line().await {
                Ok(millis) => {
                    let millis: u64 = millis.parse()?;
                    size.parse::<u64>()? as f64 / 1_000.0 / millis.max(1) as f64
                }
                Err(_) => 0.0,
            });
            drop((host, guest));
            std::fs::remove_dir_all(&homes)?;
        }
        speeds.sort_unstable_by(f64::total_cmp);
        let (least, most) = (speeds[0], speeds[speeds.len() - 1]);
        let middle = speeds[speeds.len() / 2];
        println!("  {name:<24} {least:>6.1} / {middle:>6.1} / {most:>6.1}   of {limit} possible");
    }
    Ok(())
}

async fn measure(homes: &Path, only: &str) -> Result<()> {
    let rounds = rounds()?;
    let (lab, internet) = build_internet().await?;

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
        let answer = Program::start(device, &home, &["doctor"], &[])?
            .line()
            .await?;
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
        let runs = sites.iter().map(|(id, site)| {
            let expected = pairs[id % pairs.len()].expected;
            // The lab gives out private IPv6 addresses. Iroh only tells the
            // other side about those if a relay has seen them, and sometimes
            // stops asking before one has. Phones have public ones, which are
            // always told. Guessing a port works by chance: 244 of the first
            // 245 sessions in CI became direct.
            let attempts = match expected {
                Expected::DirectOver(IpVersion::V6) => 3,
                Expected::Guessed => 2,
                _ => 1,
            };
            async move {
                let mut result = meet(site, homes, *id, 0).await;
                for attempt in 1..attempts {
                    let judged = result.as_ref().map(|it| judge(expected, it));
                    if matches!(judged, Ok(Ok(()))) {
                        break;
                    }
                    println!("run {id} again after: {judged:?}");
                    result = meet(site, homes, *id, attempt).await;
                }
                (*id, result)
            }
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
        let mut speeds = vec![];
        for (id, result) in results.iter().filter(|(id, _)| id % pairs.len() == index) {
            let judged = match result {
                Ok(records) => {
                    if let Some([_, guest]) = records {
                        direct += usize::from(guest.last == Some(ConnectionKind::Direct));
                        times.extend(guest.direct_ms);
                        connected.extend(guest.connect_ms);
                        if let (Special::File, Some(direct)) = (pair.special, guest.direct_ms) {
                            let millis = guest.lasted_ms.saturating_sub(direct).max(1);
                            speeds.push(FILE_SIZE / 1000 / millis);
                        }
                    }
                    judge(pair.expected, records)
                }
                Err(error) => Err(anyhow::anyhow!("{error:#}")),
            };
            if let Err(error) = judged {
                failures.push(format!("{}, run {id}: {error:#}", pair.name));
            }
        }
        let (times, connected) = (spread(times), spread(connected));
        print!(
            "  {:<36} {direct}/{rounds}  {times:<20} {connected}",
            pair.name
        );
        match speeds.is_empty() {
            true => println!(),
            false => println!("  {} MB/s", spread(speeds)),
        }
    }
    ensure!(
        failures.is_empty(),
        "\nNot as expected:\n  {}",
        failures.join("\n  ")
    );
    println!("\nEverything went as expected.");
    Ok(())
}
