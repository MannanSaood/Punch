//! TVs in this network. They answer a question that goes to all devices in it
//! (multicast DNS). Nobody else learns that somebody looks.

use simple_dns::rdata::RData;
use simple_dns::{Name, Packet, Question, CLASS, QCLASS, QTYPE, TYPE};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;
use tokio::time::{timeout_at, Instant};

const SERVICE: &str = "_googlecast._tcp.local";
const ALL: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);
/// Where a TV with Google Cast listens.
const PORT: u16 = 8009;
const MOST: usize = 30;
/// A bit of what a device can do: it has a screen.
const SCREEN: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tv {
    /// Stays the same when the address changes.
    pub id: String,
    /// What its owner called it. **Anybody in the network can answer, so it can
    /// be anything.**
    pub name: String,
    pub model: String,
    pub address: SocketAddr,
}

/// All that answer in this time, ordered by name.
pub async fn find(time: Duration) -> Vec<Tv> {
    let until = Instant::now() + time;
    let own = tokio::task::spawn_blocking(own_addresses).await;
    let mut asking = JoinSet::new();
    for own in own.unwrap_or_default() {
        asking.spawn(ask(own, until));
    }
    let mut all = BTreeMap::new();
    while let Some(found) = asking.join_next().await {
        for tv in found.ok().and_then(Result::ok).unwrap_or_default() {
            if all.len() < MOST {
                all.entry((tv.name.to_lowercase(), tv.id.clone()))
                    .or_insert(tv);
            }
        }
    }
    all.into_values().collect()
}

/// The TV that this runs on. No other one, whoever answers.
pub async fn find_own(time: Duration, name: &str) -> Vec<Tv> {
    let own = tokio::task::spawn_blocking(own_addresses).await;
    let own = own.unwrap_or_default();
    let is_own = |it: &Tv| own.iter().any(|own| it.address.ip() == *own);
    let mut all = find(time).await;
    all.retain(is_own);
    if all.is_empty() {
        // Some do not answer a question that comes from themselves.
        all.extend(listening(&own, PORT, name).await);
    }
    all
}

async fn listening(own: &[Ipv4Addr], port: u16, name: &str) -> Option<Tv> {
    for own in own {
        let address = SocketAddr::from((*own, port));
        let connecting = tokio::net::TcpStream::connect(address);
        if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(1), connecting).await {
            return Some(Tv {
                id: "own".into(),
                name: name.into(),
                model: String::new(),
                address,
            });
        }
    }
    None
}

fn own_addresses() -> Vec<Ipv4Addr> {
    let all = netdev::get_interfaces().into_iter();
    all.filter(|it| it.is_up() && !it.is_loopback() && !it.is_point_to_point())
        .flat_map(|it| it.ipv4_addrs())
        .filter(|it| is_near(IpAddr::V4(*it)))
        .collect()
}

/// A TV is in the same network. Nothing that answers can send the screen out of it.
fn is_near(it: IpAddr) -> bool {
    matches!(it, IpAddr::V4(it) if it.is_private() || it.is_link_local())
}

async fn ask(own: Ipv4Addr, until: Instant) -> anyhow::Result<Vec<Tv>> {
    // Not at port 5353, which the system may use. So each answers only to us.
    let socket = UdpSocket::bind((own, 0)).await?;
    socket2::SockRef::from(&socket).set_multicast_if_v4(&own)?;
    let question = question()?;
    let mut all = BTreeMap::new();
    let mut packet = vec![0; 9000];
    // One of them can be lost.
    for pause in [300, 700, 60_000] {
        socket.send_to(&question, ALL).await?;
        let pause = until.min(Instant::now() + Duration::from_millis(pause));
        while let Ok(got) = timeout_at(pause, socket.recv_from(&mut packet)).await {
            // Windows says here that an earlier packet did not arrive.
            let Ok((length, from)) = got else { continue };
            if all.len() < MOST && is_near(from.ip()) {
                if let Some(tv) = read(&packet[..length], from.ip()) {
                    all.insert(tv.id.clone(), tv);
                }
            }
        }
        if Instant::now() >= until {
            break;
        }
    }
    Ok(all.into_values().collect())
}

fn question() -> anyhow::Result<Vec<u8>> {
    let mut packet = Packet::new_query(0);
    let (kind, class) = (QTYPE::TYPE(TYPE::PTR), QCLASS::CLASS(CLASS::IN));
    let question = Question::new(Name::new(SERVICE)?, kind, class, true);
    packet.questions.push(question);
    Ok(packet.build_bytes_vec()?)
}

fn read(packet: &[u8], from: IpAddr) -> Option<Tv> {
    let packet = Packet::parse(packet).ok()?;
    let service = Name::new(SERVICE).ok()?;
    let all = || packet.answers.iter().chain(&packet.additional_records);
    let own = all().find_map(|it| match &it.rdata {
        RData::PTR(name) if it.name == service => Some(&name.0),
        _ => None,
    })?;
    let about = || all().filter(|it| it.name == *own);
    let port = about().find_map(|it| match &it.rdata {
        RData::SRV(srv) => Some(srv.port),
        _ => None,
    })?;
    let mut said = about().find_map(|it| match &it.rdata {
        RData::TXT(txt) => Some(txt.attributes()),
        _ => None,
    })?;
    let mut get = |key: &str| said.remove(key).flatten().filter(|it| !it.is_empty());
    // A loudspeaker shows nothing.
    let can: u32 = get("ca").and_then(|it| it.parse().ok()).unwrap_or(SCREEN);
    if can & SCREEN == 0 || port == 0 {
        return None;
    }
    let model = get("md").unwrap_or_default();
    Some(Tv {
        id: get("id").unwrap_or_else(|| own.to_string()),
        name: get("fn").unwrap_or_else(|| model.clone()),
        model,
        // From where it really came, not where it says.
        address: SocketAddr::new(from, port),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use simple_dns::rdata::{PTR, SRV, TXT};
    use simple_dns::ResourceRecord;

    #[tokio::test]
    async fn a_tv_that_does_not_answer_itself_is_found() {
        let here = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = here.local_addr().unwrap();
        let own = [Ipv4Addr::LOCALHOST];
        let tv = listening(&own, address.port(), "Living room")
            .await
            .unwrap();
        assert_eq!((tv.name.as_str(), tv.address), ("Living room", address));
        drop(here);
        assert!(listening(&own, address.port(), "x").await.is_none());
    }

    fn answer(can: &str) -> Vec<u8> {
        let name = || Name::new("Chromecast-1234._googlecast._tcp.local").unwrap();
        let mut packet = Packet::new_reply(0);
        let record = |name, data| ResourceRecord::new(name, CLASS::IN, 120, data);
        let service = Name::new(SERVICE).unwrap();
        packet
            .answers
            .push(record(service, RData::PTR(PTR(name()))));
        let txt = TXT::new()
            .with_attribute("id", Some(b"1234"))
            .and_then(|it| it.with_attribute("md", Some(b"Chromecast Ultra")))
            .and_then(|it| it.with_attribute("fn", Some("Wohnzimmer \u{1f4fa}".as_bytes())))
            .and_then(|it| it.with_attribute("ca", Some(can.as_bytes())))
            .unwrap();
        let srv = SRV {
            priority: 0,
            weight: 0,
            port: 8009,
            target: Name::new("1234.local").unwrap(),
        };
        let more = [RData::TXT(txt), RData::SRV(srv)];
        let more = more.into_iter().map(|it| record(name(), it));
        packet.additional_records.extend(more);
        packet.build_bytes_vec_compressed().unwrap()
    }

    #[test]
    fn a_tv_says_its_name() {
        let from = IpAddr::from([192, 168, 1, 20]);
        let tv = read(&answer("201221"), from).unwrap();
        assert_eq!(
            (tv.id.as_str(), tv.name.as_str()),
            ("1234", "Wohnzimmer \u{1f4fa}")
        );
        assert_eq!(
            (tv.model.as_str(), tv.address.port()),
            ("Chromecast Ultra", 8009)
        );
        // Only sound
        assert!(read(&answer("2052"), from).is_none());
        assert!(read(&question().unwrap(), from).is_none());
        let all = answer("5");
        for end in 0..all.len() {
            let _ = read(&all[..end], from);
        }
        assert!(!is_near([8, 8, 8, 8].into()) && is_near(from));
    }

    /// Prints the TVs in this network.
    #[tokio::test]
    #[ignore = "asks in the real network"]
    async fn who_is_here() {
        println!("{:#?}", find(Duration::from_secs(3)).await);
    }
}
