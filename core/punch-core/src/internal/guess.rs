//! Port guessing: a direct path between a normal router and a hard one.
//!
//! A hard router uses another public port for every destination, so nobody can
//! say where the device behind it can be reached. The device behind it opens
//! many ports towards the other one ("doors"), and the other one knocks on
//! random ports until it finds an open door. With 256 doors, 2,048 knocks hit
//! one with a probability of 99.97% if the router picks ports at random.
//!
//! Iroh cannot use a socket found this way, so a [`Tunnel`] on each side passes
//! its packets on. They stay encrypted and authenticated by Iroh throughout.

use rand::seq::SliceRandom;
use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;
use tokio::time::{interval, timeout, MissedTickBehavior};

const DOORS: usize = 256;
/// Fewer are not worth the attempt. Some systems allow only 256 open files.
const FEWEST_DOORS: usize = 32;
const KNOCKS: usize = 2048;
const KNOCKS_AT_ONCE: usize = 4;
const KNOCK_INTERVAL: Duration = Duration::from_millis(10);
/// Some routers hand out ports in small blocks, so try the neighbours first.
const NEIGHBOURS: i32 = 128;
/// The last answers need a moment to arrive.
const LAST_ANSWERS: Duration = Duration::from_secs(1);
/// Longer than all knocks together.
const DOORS_STAY_OPEN: Duration = Duration::from_secs(12);
const REOPEN: Duration = Duration::from_secs(3);
const FIRST_PORT: u16 = 1024;

pub(crate) const TOKEN_LENGTH: usize = 16;
/// Known to the two devices only, so that nobody else can open a door.
pub(crate) type Token = [u8; TOKEN_LENGTH];

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Say {
    /// Hard side: only makes its router open a port.
    Opening = 1,
    /// Normal side: is this port one of yours?
    Knock,
    /// Hard side: it is.
    Open,
    /// Normal side: then we use this one.
    Chosen,
}

fn packet(token: &Token, say: Say) -> [u8; TOKEN_LENGTH + 1] {
    let mut packet = [say as u8; TOKEN_LENGTH + 1];
    packet[..TOKEN_LENGTH].copy_from_slice(token);
    packet
}

fn says(received: &[u8], token: &Token, say: Say) -> bool {
    received == packet(token, say)
}

/// A socket with a way through both routers.
pub(crate) struct Found {
    socket: UdpSocket,
    peer: SocketAddr,
}

/// The device behind the hard router. Its doors are open once this returns.
pub(crate) struct Doors {
    doors: JoinSet<Option<Found>>,
}

impl Doors {
    pub async fn open(token: Token, target: SocketAddrV4) -> anyhow::Result<Self> {
        let mut sockets = vec![];
        for _ in 0..DOORS {
            match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await {
                Ok(socket) => sockets.push(socket),
                Err(_) => break,
            }
        }
        anyhow::ensure!(sockets.len() >= FEWEST_DOORS, "too few sockets available");
        let target = SocketAddr::V4(target);
        for socket in &sockets {
            let _ = socket.send_to(&packet(&token, Say::Opening), target).await;
        }
        let mut doors = JoinSet::new();
        for socket in sockets {
            doors.spawn(door(socket, token, target));
        }
        Ok(Self { doors })
    }

    /// The door the other device has chosen.
    pub async fn chosen(mut self) -> Option<Found> {
        let first = async {
            while let Some(door) = self.doors.join_next().await {
                if let Ok(Some(found)) = door {
                    return Some(found);
                }
            }
            None
        };
        timeout(DOORS_STAY_OPEN, first).await.ok().flatten()
    }
}

async fn door(socket: UdpSocket, token: Token, target: SocketAddr) -> Option<Found> {
    let mut buffer = [0; 64];
    let mut reopen = interval(REOPEN);
    reopen.tick().await;
    loop {
        tokio::select! {
            _ = reopen.tick() => {
                let _ = socket.send_to(&packet(&token, Say::Opening), target).await;
            }
            received = receive(&socket, &mut buffer) => {
                let (length, from) = received;
                if says(&buffer[..length], &token, Say::Knock) {
                    let _ = socket.send_to(&packet(&token, Say::Open), from).await;
                } else if says(&buffer[..length], &token, Say::Chosen) {
                    return Some(Found { socket, peer: from });
                }
            }
        }
    }
}

/// Windows reports a refused packet as an error of the next one received.
async fn receive(socket: &UdpSocket, buffer: &mut [u8]) -> (usize, SocketAddr) {
    loop {
        match socket.recv_from(buffer).await {
            Ok(received) => return received,
            Err(_) => tokio::time::sleep(Duration::from_millis(1)).await,
        }
    }
}

/// The device behind the normal router. `socket` must be the one whose public
/// address the other device was told, and `near` a port its router has used.
pub(crate) async fn knock(
    socket: UdpSocket,
    token: Token,
    address: Ipv4Addr,
    near: u16,
) -> Option<Found> {
    let ports = ports_to_try(near);
    let knock = packet(&token, Say::Knock);
    let mut buffer = [0; 64];
    let answer = {
        let knocking = async {
            let mut pace = interval(KNOCK_INTERVAL);
            pace.set_missed_tick_behavior(MissedTickBehavior::Delay);
            for ports in ports.chunks(KNOCKS_AT_ONCE) {
                pace.tick().await;
                for port in ports {
                    let _ = socket.send_to(&knock, (address, *port)).await;
                }
            }
            tokio::time::sleep(LAST_ANSWERS).await;
        };
        let answering = async {
            loop {
                let (length, from) = receive(&socket, &mut buffer).await;
                if says(&buffer[..length], &token, Say::Open) {
                    return from;
                }
            }
        };
        tokio::select! {
            from = answering => Some(from),
            () = knocking => None,
        }
    };
    let peer = answer?;
    // Several times, because any of them can get lost.
    for _ in 0..5 {
        let _ = socket.send_to(&packet(&token, Say::Chosen), peer).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Some(Found { socket, peer })
}

fn ports_to_try(near: u16) -> Vec<u16> {
    let mut neighbours: Vec<u16> = (-NEIGHBOURS..=NEIGHBOURS)
        .filter_map(|offset| u16::try_from(i32::from(near) + offset).ok())
        .filter(|port| *port >= FIRST_PORT)
        .collect();
    neighbours.sort_by_key(|port| port.abs_diff(near));
    let mut others: Vec<u16> = (FIRST_PORT..=u16::MAX)
        .filter(|port| i32::from(port.abs_diff(near)) > NEIGHBOURS)
        .collect();
    let (random, _) = others.partial_shuffle(&mut rand::rng(), KNOCKS);
    neighbours.extend_from_slice(random);
    neighbours
}

/// Room for what arrives while this device is busy.
const SOCKET_BUFFER: usize = 2 * 1024 * 1024;

/// Passes packets between Iroh on this device and the socket that was found.
pub(crate) struct Tunnel {
    inside: Arc<UdpSocket>,
    outside: Arc<UdpSocket>,
    iroh: SocketAddr,
    pub port: u16,
}

impl Tunnel {
    /// `iroh` is the port of Iroh's own IPv4 socket.
    pub async fn new(found: Found, iroh: u16) -> io::Result<Self> {
        found.socket.connect(found.peer).await?;
        let inside = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        for socket in [&found.socket, &inside] {
            let socket = socket2::SockRef::from(socket);
            // Smaller buffers only make it slower.
            let _ = socket.set_recv_buffer_size(SOCKET_BUFFER);
            let _ = socket.set_send_buffer_size(SOCKET_BUFFER);
        }
        Ok(Self {
            port: inside.local_addr()?.port(),
            inside: Arc::new(inside),
            outside: Arc::new(found.socket),
            iroh: (Ipv4Addr::LOCALHOST, iroh).into(),
        })
    }

    pub async fn run(self) -> Infallible {
        let outwards = async {
            let mut buffer = vec![0; usize::from(u16::MAX)];
            loop {
                let (length, from) = receive(&self.inside, &mut buffer).await;
                if from == self.iroh {
                    let _ = self.outside.send(&buffer[..length]).await;
                }
            }
        };
        let inwards = async {
            let mut buffer = vec![0; usize::from(u16::MAX)];
            loop {
                let (length, _) = receive(&self.outside, &mut buffer).await;
                let _ = self.inside.send_to(&buffer[..length], self.iroh).await;
            }
        };
        tokio::select! {
            never = outwards => never,
            never = inwards => never,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: Token = [7; TOKEN_LENGTH];

    #[test]
    fn ports_are_tried_once_each_and_neighbours_first() {
        for near in [0, 1024, 40_000, u16::MAX] {
            let ports = ports_to_try(near);
            let distinct: std::collections::HashSet<_> = ports.iter().collect();
            assert_eq!(distinct.len(), ports.len());
            assert!(ports.len() >= KNOCKS);
            assert!(ports.iter().all(|port| *port >= FIRST_PORT));
        }
        assert_eq!(ports_to_try(40_000)[0], 40_000);
    }

    #[test]
    fn only_the_right_token_and_word_count() {
        let knock = packet(&TOKEN, Say::Knock);
        assert!(says(&knock, &TOKEN, Say::Knock));
        assert!(!says(&knock, &TOKEN, Say::Open));
        assert!(!says(&knock, &[8; TOKEN_LENGTH], Say::Knock));
        assert!(!says(&knock[1..], &TOKEN, Say::Knock));
        assert!(!says(b"", &TOKEN, Say::Knock));
    }

    /// Without routers in between, the target's own port is the open door.
    #[tokio::test]
    async fn a_door_is_found_and_carries_packets_both_ways() {
        let knocker = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let SocketAddr::V4(target) = knocker.local_addr().unwrap() else {
            unreachable!()
        };
        let doors = Doors::open(TOKEN, target).await.unwrap();
        // The first packet shows where one of the doors is.
        let mut buffer = [0; 64];
        let (_, door) = receive(&knocker, &mut buffer).await;
        let (found, chosen) = tokio::join!(
            knock(knocker, TOKEN, Ipv4Addr::LOCALHOST, door.port()),
            doors.chosen()
        );

        let ours = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let theirs = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = |socket: &UdpSocket| socket.local_addr().unwrap().port();
        let near = Tunnel::new(found.unwrap(), port(&ours)).await.unwrap();
        let far = Tunnel::new(chosen.unwrap(), port(&theirs)).await.unwrap();
        let (near_port, far_port) = (near.port, far.port);
        tokio::spawn(near.run());
        tokio::spawn(far.run());

        let there = (Ipv4Addr::LOCALHOST, near_port);
        ours.send_to(b"hello through the door", there)
            .await
            .unwrap();
        let hears = async |socket: &UdpSocket, wanted: &[u8]| {
            let mut buffer = [0; 64];
            loop {
                let (length, from) = receive(socket, &mut buffer).await;
                if &buffer[..length] == wanted {
                    return from.port();
                }
            }
        };
        let limit = Duration::from_secs(5);
        let from = timeout(limit, hears(&theirs, b"hello through the door")).await;
        assert_eq!(from.unwrap(), far_port);
        let back = (Ipv4Addr::LOCALHOST, far_port);
        theirs.send_to(b"and back", back).await.unwrap();
        let from = timeout(limit, hears(&ours, b"and back")).await;
        assert_eq!(from.unwrap(), near_port);
    }
}
