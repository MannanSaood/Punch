//! An in-process stand-in for the signalling server.
#![allow(dead_code)] // Not every test uses all of this.

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{accept_async, tungstenite::Message, WebSocketStream};

type Socket = WebSocketStream<TcpStream>;
pub type Seen = Arc<Mutex<Vec<String>>>;
/// Alters a relayed payload. The flag is true for host-to-guest traffic. The
/// payloads returned are delivered in order; none means "drop it".
pub type Tamper = Box<dyn FnMut(bool, String) -> Vec<String> + Send>;

async fn read(socket: &mut Socket) -> Option<Value> {
    while let Some(Ok(message)) = socket.next().await {
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).ok();
        }
    }
    None
}

async fn write(socket: &mut Socket, value: Value) {
    let _ = socket.send(Message::Text(value.to_string().into())).await;
}

/// One room, one guest at a time, recording everything the server gets to see.
pub async fn server(tamper: Tamper) -> (String, Seen) {
    server_at("127.0.0.1:0", tamper).await
}

pub async fn server_at(address: &str, mut tamper: Tamper) -> (String, Seen) {
    let listener = TcpListener::bind(address).await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let log = seen.clone();
    tokio::spawn(async move {
        let mut host = accept_async(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        let hello = read(&mut host).await.unwrap().to_string();
        log.lock().unwrap().push(hello);
        write(&mut host, json!({"type": "hosting", "slot": "7421"})).await;
        for number in 1u64.. {
            let mut guest = accept_async(listener.accept().await.unwrap().0)
                .await
                .unwrap();
            let Some(hello) = read(&mut guest).await else {
                continue;
            };
            log.lock().unwrap().push(hello.to_string());
            write(&mut guest, json!({"type": "joined"})).await;
            write(&mut host, json!({"type": "guest", "guest": number})).await;
            loop {
                tokio::select! {
                    message = read(&mut host) => {
                        let Some(message) = message else { return };
                        log.lock().unwrap().push(message.to_string());
                        if message["type"] == "next" {
                            if message["guest"] == number { break }
                            continue;
                        }
                        for payload in tamper(true, message["payload"].as_str().unwrap().into()) {
                            write(&mut guest, json!({"type": "data", "payload": payload})).await;
                        }
                    }
                    message = read(&mut guest) => {
                        let Some(message) = message else {
                            write(&mut host, json!({"type": "peer_left", "guest": number})).await;
                            break;
                        };
                        log.lock().unwrap().push(message.to_string());
                        for payload in tamper(false, message["payload"].as_str().unwrap().into()) {
                            write(&mut host, json!({"type": "data", "payload": payload, "guest": number})).await;
                        }
                    }
                }
            }
        }
    });
    (url, seen)
}

/// No relays, and a temporary folder instead of the real `~/.punch`.
pub fn setup() -> &'static std::path::PathBuf {
    static HOME: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("punch-home-{}", uuid::Uuid::new_v4()));
        std::env::set_var("PUNCH_HOME", &home);
        // Never the real one of whoever runs the tests.
        std::env::set_var("PUNCH_KEY_STORE", "file");
        std::env::set_var(punch_core::peer::RELAY_VARIABLE, "disabled");
        home
    })
}

pub fn log(name: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(setup().join("logs").join(name)).unwrap();
    serde_json::from_str(&text).unwrap()
}

pub async fn honest() -> (String, Option<Seen>) {
    match std::env::var("PUNCH_TEST_SERVER") {
        Ok(url) => (url, None),
        Err(_) => {
            let (url, seen) = server(Box::new(|_, payload| vec![payload])).await;
            (url, Some(seen))
        }
    }
}

/// The real server if there is one, or a stand-in with any number of codes and
/// paired devices.
pub async fn switchboard() -> String {
    match std::env::var("PUNCH_TEST_SERVER") {
        Ok(url) => url,
        Err(_) => switchboard_at("127.0.0.1:0").await,
    }
}

pub async fn switchboard_at(address: &str) -> String {
    let listener = TcpListener::bind(address).await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let rooms = Rooms::default();
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, rooms.clone()));
        }
    });
    url
}

type Line = tokio::sync::mpsc::UnboundedSender<Value>;
type Rooms = Arc<Mutex<Switchboard>>;

#[derive(Default)]
struct Switchboard {
    /// The host behind every name.
    names: std::collections::HashMap<String, (u64, Line)>,
    /// The guest of every host.
    guests: std::collections::HashMap<u64, (u64, Line)>,
    /// Those who wait until the host has time for them.
    waiting: Vec<(u64, String, u64, Line)>,
    last: u64,
}

impl Switchboard {
    fn seat(&mut self, host: u64, slot: &str, guest: u64, line: Line) {
        let Some((_, to_host)) = self.names.get(slot) else {
            return;
        };
        let _ = line.send(json!({"type": "joined"}));
        let _ = to_host.send(json!({"type": "guest", "guest": guest, "slot": slot}));
        self.guests.insert(host, (guest, line));
    }

    fn seat_next(&mut self, host: u64) {
        if let Some(next) = self.waiting.iter().position(|it| it.0 == host) {
            let (_, slot, guest, line) = self.waiting.remove(next);
            self.seat(host, &slot, guest, line);
        }
    }
}

async fn serve(stream: TcpStream, rooms: Rooms) {
    let mut socket = accept_async(stream).await.unwrap();
    let Some(hello) = read(&mut socket).await else {
        return;
    };
    let (line, mut lines) = tokio::sync::mpsc::unbounded_channel();
    let own = {
        let mut rooms = rooms.lock().unwrap();
        rooms.last += 1;
        rooms.last
    };
    let boxes = |message: &Value| -> Vec<String> {
        serde_json::from_value(message["boxes"].clone()).unwrap_or_default()
    };
    // The host that this guest is talking to.
    let mut host: Option<(u64, Line)> = None;
    match hello["type"].as_str().unwrap() {
        "host" => {
            let slot = (1000 + own).to_string();
            let names = &mut rooms.lock().unwrap().names;
            names.insert(slot.clone(), (own, line.clone()));
            let _ = line.send(json!({"type": "hosting", "slot": slot}));
        }
        "listen" => {
            for name in boxes(&hello) {
                rooms
                    .lock()
                    .unwrap()
                    .names
                    .insert(name, (own, line.clone()));
            }
            let _ = line.send(json!({"type": "listening"}));
        }
        "join" => {
            let slot = hello["slot"].as_str().unwrap().to_string();
            let mut rooms = rooms.lock().unwrap();
            match rooms.names.get(&slot).cloned() {
                None => drop(line.send(json!({"type": "error", "reason": "no_host"}))),
                Some((id, _)) if rooms.guests.contains_key(&id) && slot.len() > 4 => {
                    drop(line.send(json!({"type": "error", "reason": "busy"})))
                }
                Some((id, to_host)) => {
                    if rooms.guests.contains_key(&id) {
                        rooms.waiting.push((id, slot, own, line.clone()));
                    } else {
                        rooms.seat(id, &slot, own, line.clone());
                    }
                    host = Some((id, to_host));
                }
            }
        }
        other => panic!("{other}"),
    }
    loop {
        tokio::select! {
            Some(message) = lines.recv() => {
                write(&mut socket, message.clone()).await;
                // As the real server does for a guest that has to go.
                if message["type"] == "error" || (host.is_some() && message["type"] == "peer_left") {
                    break;
                }
            }
            message = read(&mut socket) => {
                let Some(message) = message else { break };
                let mut rooms = rooms.lock().unwrap();
                match (message["type"].as_str().unwrap(), &host) {
                    ("data", Some((_, host))) => {
                        let data = json!({"type": "data", "payload": message["payload"], "guest": own});
                        let _ = host.send(data);
                    }
                    ("data", None) => if let Some((_, guest)) = rooms.guests.get(&own) {
                        let _ = guest.send(json!({"type": "data", "payload": message["payload"]}));
                    },
                    // It may be about somebody who has just left.
                    ("next", None) if rooms.guests.get(&own).is_none_or(|it| message["guest"] != it.0) => {}
                    ("next", None) => if let Some((_, guest)) = rooms.guests.remove(&own) {
                        let _ = guest.send(json!({"type": "peer_left"}));
                        rooms.seat_next(own);
                    },
                    ("listen", None) => {
                        rooms.names.retain(|_, (id, _)| *id != own);
                        for name in boxes(&message) {
                            rooms.names.insert(name, (own, line.clone()));
                        }
                        let _ = line.send(json!({"type": "listening"}));
                    }
                    ("check", None) => {
                        let found = boxes(&message).into_iter().filter(|it| rooms.names.contains_key(it));
                        let found: Vec<_> = found.collect();
                        let _ = line.send(json!({"type": "present", "boxes": found}));
                    }
                    (other, _) => panic!("{other}"),
                }
            }
        }
    }
    let mut rooms = rooms.lock().unwrap();
    rooms.names.retain(|_, (id, _)| *id != own);
    rooms.waiting.retain(|(host, _, guest, line)| {
        if *host == own {
            let _ = line.send(json!({"type": "error", "reason": "no_host"}));
        }
        *host != own && *guest != own
    });
    match host {
        None => {
            if let Some((_, guest)) = rooms.guests.remove(&own) {
                let _ = guest.send(json!({"type": "peer_left"}));
            }
        }
        Some((id, host)) => {
            if rooms
                .guests
                .get(&id)
                .is_some_and(|(guest, _)| *guest == own)
            {
                rooms.guests.remove(&id);
                let _ = host.send(json!({"type": "peer_left", "guest": own}));
                rooms.seat_next(id);
            }
        }
    }
}
