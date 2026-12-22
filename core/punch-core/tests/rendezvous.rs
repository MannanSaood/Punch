//! Pairing through a server that may be honest or hostile.
//!
//! The in-process server below speaks the same protocol as `server/`. Set
//! PUNCH_TEST_SERVER=ws://127.0.0.1:PORT to run the honest-server tests against
//! the real one instead.

use futures_util::{SinkExt, StreamExt};
use punch_core::code::PairingCode;
use punch_core::pairing::{GuestPairing, HostPairing};
use punch_core::rendezvous::{join, Host, RendezvousError, MAX_WRONG_CODES};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message, WebSocketStream};

type Socket = WebSocketStream<TcpStream>;
type Seen = Arc<Mutex<Vec<String>>>;
/// Alters a relayed payload. The flag is true for host-to-guest traffic. The
/// payloads returned are delivered in order; none means "drop it".
type Tamper = Box<dyn FnMut(bool, String) -> Vec<String> + Send>;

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
async fn server(mut tamper: Tamper) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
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

async fn honest() -> (String, Option<Seen>) {
    match std::env::var("PUNCH_TEST_SERVER") {
        Ok(url) => (url, None),
        Err(_) => {
            let (url, seen) = server(Box::new(|_, payload| vec![payload])).await;
            (url, Some(seen))
        }
    }
}

fn kind(error: &anyhow::Error) -> &RendezvousError {
    error
        .downcast_ref()
        .unwrap_or_else(|| panic!("unexpected error: {error:#}"))
}

/// Same slot, different secret.
fn wrong(code: &PairingCode) -> PairingCode {
    let text = code.reveal();
    let replacement = if text.ends_with('A') { "B" } else { "A" };
    PairingCode::parse(&format!("{}{replacement}", &text[..text.len() - 1])).unwrap()
}

async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(15), future)
        .await
        .expect("timed out")
}

#[tokio::test]
async fn pairs_and_exchanges_messages_with_several_guests() {
    let (url, _) = honest().await;
    let mut host = Host::open(&url).await.unwrap();
    let code = host.code().clone();
    for round in 0..3u32 {
        let guest = async {
            let mut paired = join(&url, &code).await.unwrap();
            paired.send(&format!("from guest {round}")).await.unwrap();
            assert_eq!(paired.recv::<u32>().await.unwrap(), round);
        };
        let hosting = async {
            let mut paired = host.accept().await.unwrap();
            assert_eq!(
                paired.recv::<String>().await.unwrap(),
                format!("from guest {round}")
            );
            paired.send(&round).await.unwrap();
        };
        within(async { tokio::join!(guest, hosting) }).await;
    }
}

#[tokio::test]
async fn the_server_never_sees_the_secret_or_the_content() {
    let (url, seen) = server(Box::new(|_, payload| vec![payload])).await;
    let mut host = Host::open(&url).await.unwrap();
    let code = host.code().clone();
    within(async {
        tokio::join!(
            async {
                let mut paired = join(&url, &code).await.unwrap();
                paired.send(&"private-content").await.unwrap();
                paired.recv::<bool>().await.unwrap();
            },
            async {
                let mut paired = host.accept().await.unwrap();
                paired.recv::<String>().await.unwrap();
                paired.send(&true).await.unwrap();
            }
        )
    })
    .await;
    let seen = seen.lock().unwrap().join("\n");
    assert!(seen.contains("7421") && seen.contains("sealed"));
    let secret = code.reveal().replace('-', "")[4..].to_string();
    for leak in [secret.as_str(), &code.reveal()[5..], "private-content"] {
        assert!(!seen.contains(leak), "the server saw {leak}");
    }
}

#[tokio::test]
async fn one_typo_is_reported_and_does_not_spoil_the_code() {
    let (url, _) = honest().await;
    let mut host = Host::open(&url).await.unwrap();
    let code = host.code().clone();
    within(async {
        tokio::join!(
            async {
                let error = join(&url, &wrong(&code)).await.unwrap_err();
                assert_eq!(kind(&error), &RendezvousError::WrongCode);
                // The slot frees up as soon as the host dismisses the guest.
                let mut paired = loop {
                    match join(&url, &code).await {
                        Ok(paired) => break paired,
                        Err(error) => {
                            assert_eq!(kind(&error), &RendezvousError::Busy);
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                };
                paired.recv::<bool>().await.unwrap();
            },
            async { host.accept().await.unwrap().send(&true).await.unwrap() }
        )
    })
    .await;
}

#[tokio::test]
async fn repeated_guessing_destroys_the_code() {
    let (url, _) = honest().await;
    let mut host = Host::open(&url).await.unwrap();
    let code = host.code().clone();
    within(async {
        tokio::join!(
            async {
                let mut rejected = 0;
                while rejected < MAX_WRONG_CODES {
                    let error = join(&url, &wrong(&code)).await.unwrap_err();
                    match kind(&error) {
                        RendezvousError::WrongCode => rejected += 1,
                        other => {
                            assert_eq!(other, &RendezvousError::Busy);
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                }
            },
            async {
                let error = host.accept().await.unwrap_err();
                assert_eq!(kind(&error), &RendezvousError::TooManyWrongCodes);
            }
        )
    })
    .await;
    // Nothing revives it, not even the right code.
    let error = within(host.accept()).await.unwrap_err();
    assert_eq!(kind(&error), &RendezvousError::TooManyWrongCodes);
}

#[tokio::test]
async fn guests_that_leave_or_send_garbage_do_not_stop_the_host() {
    let (url, _) = honest().await;
    let mut host = Host::open(&url).await.unwrap();
    let code = host.code().clone();
    within(async {
        tokio::join!(
            async {
                for garbage in [
                    None,
                    Some("not json"),
                    Some(r#"{"t":"accept","confirm":"AAAA"}"#),
                ] {
                    let (mut socket, _) = connect_async(format!("{url}/v2/ws")).await.unwrap();
                    let hello = json!({"type": "join", "slot": code.slot()}).to_string();
                    socket.send(Message::Text(hello)).await.unwrap();
                    // Wait for the host's hello, so the guest really was seated.
                    while let Some(Ok(message)) = socket.next().await {
                        if message.to_text().unwrap_or("").contains("hello") {
                            break;
                        }
                    }
                    if let Some(garbage) = garbage {
                        let message = json!({"type": "data", "payload": garbage}).to_string();
                        socket.send(Message::Text(message)).await.unwrap();
                        while let Some(Ok(_)) = socket.next().await {}
                    }
                    drop(socket);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                let mut paired = join(&url, &code).await.unwrap();
                paired.recv::<bool>().await.unwrap();
            },
            async { host.accept().await.unwrap().send(&true).await.unwrap() }
        )
    })
    .await;
}

#[tokio::test]
async fn joining_an_unused_slot_fails_at_once() {
    // Only the real server knows which slots are in use.
    let Ok(url) = std::env::var("PUNCH_TEST_SERVER") else {
        return;
    };
    let host = Host::open(&url).await.unwrap();
    let unused = if host.code().slot() == "1000" {
        "1001"
    } else {
        "1000"
    };
    let code = PairingCode::parse(&format!("{unused}-K7M-Q2X")).unwrap();
    let error = within(join(&url, &code)).await.unwrap_err();
    assert_eq!(kind(&error), &RendezvousError::NoHost);
}

fn b64(bytes: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                CHARS[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

fn unb64(text: &str) -> Vec<u8> {
    const CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    for chunk in text.trim_end_matches('=').as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, byte) in chunk.iter().enumerate() {
            n |= (CHARS.find(*byte as char).unwrap() as u32) << (18 - 6 * i);
        }
        out.extend(&n.to_be_bytes()[1..chunk.len()]);
    }
    out
}

/// The attack that defeats the old relay: the server runs its own key exchange
/// with each side. Without the secret it has to guess, and both sides notice.
#[tokio::test]
async fn a_server_that_swaps_the_keys_is_detected_by_both_sides() {
    let guess = PairingCode::parse("7421-AAA-AAA").unwrap();
    let mut toward_host = None;
    let mut toward_guest = None;
    let (url, _) = server(Box::new(move |from_host, payload| {
        let message: Value = serde_json::from_str(&payload).unwrap();
        let field = |name: &str| unb64(message[name].as_str().unwrap());
        let replaced = match (from_host, message["t"].as_str().unwrap()) {
            (true, "hello") => {
                toward_host = Some(GuestPairing::respond(&guess, &field("share")).unwrap());
                let fake = HostPairing::start(&guess);
                let share = b64(fake.share());
                toward_guest = Some(fake);
                json!({"t": "hello", "share": share})
            }
            (false, "reply") => {
                // Learns only that its one guess was wrong.
                assert!(toward_guest
                    .take()
                    .unwrap()
                    .finish(&field("share"), &field("confirm"))
                    .is_err());
                let fake = toward_host.take().unwrap();
                json!({"t": "reply", "share": b64(fake.share()), "confirm": b64(&fake.confirmation())})
            }
            // Hide the host's rejection and claim success instead.
            (true, "reject") => json!({"t": "accept", "confirm": b64(&[0; 32])}),
            other => panic!("unexpected {other:?}"),
        };
        vec![replaced.to_string()]
    }))
    .await;

    let mut host = Host::open(&url).await.unwrap();
    let code = host.code().clone();
    within(async {
        tokio::join!(
            async {
                for _ in 0..MAX_WRONG_CODES {
                    let error = join(&url, &code).await.unwrap_err();
                    assert_eq!(kind(&error), &RendezvousError::WrongCode);
                }
            },
            async {
                let error = host.accept().await.unwrap_err();
                assert_eq!(kind(&error), &RendezvousError::TooManyWrongCodes);
            }
        )
    })
    .await;
}

/// After pairing, a server that alters, repeats or drops a message is caught.
#[tokio::test]
async fn a_server_that_meddles_after_pairing_is_detected() {
    for attack in ["alter", "repeat", "drop"] {
        let mut sealed = 0;
        let (url, _) = server(Box::new(move |_, payload| {
            if !payload.contains("sealed") {
                return vec![payload];
            }
            sealed += 1;
            match (attack, sealed) {
                ("alter", 1) => {
                    let mut message: Value = serde_json::from_str(&payload).unwrap();
                    let mut data = unb64(message["data"].as_str().unwrap());
                    data[0] ^= 1;
                    message["data"] = b64(&data).into();
                    vec![message.to_string()]
                }
                ("repeat", 1) => vec![payload.clone(), payload],
                ("drop", 1) => vec![],
                _ => vec![payload],
            }
        }))
        .await;
        let mut host = Host::open(&url).await.unwrap();
        let code = host.code().clone();
        within(async {
            tokio::join!(
                async {
                    let mut paired = join(&url, &code).await.unwrap();
                    paired.send(&1).await.unwrap();
                    paired.send(&2).await.unwrap();
                    let _ = paired.recv::<bool>().await;
                },
                async {
                    let mut paired = host.accept().await.unwrap();
                    let first = paired.recv::<u32>().await;
                    let caught = match first {
                        Ok(1) if attack == "repeat" => paired.recv::<u32>().await,
                        other => other,
                    };
                    let error = caught.expect_err(attack).to_string();
                    assert!(error.contains("altered"), "{attack}: {error}");
                    let _ = paired.send(&true).await;
                }
            )
        })
        .await;
    }
}
