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
    let _ = socket.send(Message::Text(value.to_string())).await;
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
