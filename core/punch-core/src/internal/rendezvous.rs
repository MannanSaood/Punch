//! Introduces two devices through the server and pairs them.
//!
//! The server sees a slot number and opaque messages. It is not trusted: the
//! worst it can do is refuse service.

use super::code::PairingCode;
use super::pairing::{GuestPairing, HostPairing, SecureChannel};
use crate::{Failure, FailureKind};
use data_encoding::BASE64;
use futures_util::{SinkExt, StreamExt};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_tls_with_config,
    tungstenite::{http::StatusCode, protocol::WebSocketConfig, Error as WebSocketError, Message},
    Connector, MaybeTlsStream, WebSocketStream,
};

/// Wrong codes a host tolerates before the code is destroyed. An attacker, the
/// server included, therefore has at most this many tries at 32^6 secrets.
pub const MAX_WRONG_CODES: u32 = 5;
const STEP_TIMEOUT: Duration = Duration::from_secs(20);
/// For devices that only have to answer, while others wait behind them.
const SHORT_STEP: Duration = Duration::from_secs(8);
/// Until it is this device's turn, if several use one code at the same time.
const TURN_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// The server says something every 25 seconds, and gives up after 70 itself.
const SILENCE: Duration = Duration::from_secs(75);
const MAX_MESSAGE_BYTES: usize = 32 * 1024;
/// Most messages are small, and a phone waits for others all day.
const READ_BUFFER_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RendezvousError {
    /// Nobody is hosting this code: mistyped, already used, or not started yet.
    NoHost,
    Busy,
    WrongCode,
    TooManyWrongCodes,
    /// The other device left or stopped answering.
    PeerLeft,
    Server(&'static str),
}

impl std::fmt::Display for RendezvousError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoHost => {
                f.write_str("nobody is waiting on that code; check it, or ask for a new one")
            }
            Self::Busy => {
                f.write_str("another device is using that code right now; try again shortly")
            }
            Self::WrongCode => {
                f.write_str("that code is not correct; check the letters and try again")
            }
            Self::TooManyWrongCodes => f.write_str(
                "too many wrong attempts, so this code was cancelled; generate a new one",
            ),
            Self::PeerLeft => f.write_str("the other device disconnected"),
            Self::Server(reason) => write!(f, "the server refused the request: {reason}"),
        }
    }
}

impl std::error::Error for RendezvousError {}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RoomMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    slot: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    payload: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    reason: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    guest: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    boxes: Vec<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// What the two devices say to each other. Fields are base64.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum PeerMessage {
    Hello { share: String },
    Reply { share: String, confirm: String },
    Accept { confirm: String },
    Reject,
    Sealed { data: String },
}

fn offline(message: impl Into<String>) -> anyhow::Error {
    Failure::new(FailureKind::Offline, message).into()
}

/// Which certificates of servers are trusted.
fn tls() -> anyhow::Result<Connector> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(Connector::Rustls(Arc::clone(config)));
    }
    // Deprecated for not being safe against future quantum computers. Nothing
    // that has to stay secret depends on this connection: whatever goes through
    // the server is encrypted between the two devices. The other choice needs a
    // large C library.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()?;
    #[cfg(not(target_os = "android"))]
    let config = {
        // Named dangerous because any verifier could be put here. This one asks
        // the system.
        let verifier = rustls_platform_verifier::Verifier::new(provider)?;
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth()
    };
    #[cfg(target_os = "android")]
    let config = builder
        .with_root_certificates(rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        })
        .with_no_client_auth();
    let config = CONFIG.get_or_init(|| Arc::new(config));
    Ok(Connector::Rustls(Arc::clone(config)))
}

struct Room {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// The current guest's number. Always zero on the guest's side.
    guest: u64,
    /// How long the other device may take for each answer.
    step: Duration,
}

impl Room {
    async fn open(server: &str) -> anyhow::Result<Self> {
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES))
            .read_buffer_size(READ_BUFFER_BYTES);
        let url = format!("{}/v2/ws", server.trim_end_matches('/'));
        let connecting = connect_async_tls_with_config(&url, Some(config), false, Some(tls()?));
        let (ws, _) = tokio::time::timeout(CONNECT_TIMEOUT, connecting)
            .await
            .map_err(|_| offline("the server did not answer in time"))?
            .map_err(|error| match error {
                // The server is there, so this device is not offline.
                WebSocketError::Http(answer)
                    if answer.status() == StatusCode::TOO_MANY_REQUESTS =>
                {
                    RendezvousError::Server(
                        "too many connections came from this network; wait a minute and try again",
                    )
                    .into()
                }
                error => offline(format!("could not reach the server: {error}")),
            })?;
        Ok(Self {
            ws,
            guest: 0,
            step: STEP_TIMEOUT,
        })
    }

    async fn send(&mut self, message: &RoomMessage) -> anyhow::Result<()> {
        let text = serde_json::to_string(message)?;
        self.ws.send(Message::Text(text.into())).await?;
        Ok(())
    }

    async fn recv(&mut self) -> anyhow::Result<RoomMessage> {
        loop {
            // A connection can die without a word, for example while a phone
            // sleeps. Then nobody would notice, and nobody could call.
            let next = tokio::time::timeout(SILENCE, self.ws.next()).await;
            match next.map_err(|_| offline("the server does not answer any more"))? {
                Some(Ok(Message::Text(text))) => {
                    // The error of the parser would repeat parts of it.
                    return serde_json::from_str(&text)
                        .map_err(|_| anyhow::anyhow!("unexpected server message"));
                }
                Some(Ok(Message::Close(_))) | None => {
                    return Err(offline("the server closed the connection"))
                }
                Some(Ok(_)) => continue, // pings are answered by the library
                Some(Err(error)) => {
                    return Err(offline(format!("lost the server connection: {error}")))
                }
            }
        }
    }

    async fn send_peer(&mut self, message: &PeerMessage) -> anyhow::Result<()> {
        let guest = self.guest;
        self.send(&RoomMessage {
            kind: "data".into(),
            payload: serde_json::to_string(message)?,
            guest,
            ..Default::default()
        })
        .await
    }

    async fn recv_peer(&mut self) -> anyhow::Result<PeerMessage> {
        tokio::time::timeout(self.step, async {
            loop {
                let message = self.recv().await?;
                match message.kind.as_str() {
                    // On the host, skip leftovers from an earlier guest.
                    "data" if self.guest == 0 || message.guest == self.guest => {
                        return Ok(serde_json::from_str(&message.payload)?)
                    }
                    "peer_left" if self.guest == 0 || message.guest == self.guest => {
                        return Err(RendezvousError::PeerLeft.into())
                    }
                    "error" => return Err(server_error(message.reason).into()),
                    _ => continue,
                }
            }
        })
        .await
        .map_err(|_| RendezvousError::PeerLeft)?
    }
}

impl Room {
    /// Wait until the host is not busy with somebody else.
    async fn turn(&mut self) -> anyhow::Result<()> {
        let turn = async {
            loop {
                let message = self.recv().await?;
                match message.kind.as_str() {
                    "joined" => return Ok(()),
                    "peer_left" => return Err(RendezvousError::PeerLeft.into()),
                    "error" => return Err(server_error(message.reason).into()),
                    _ => {}
                }
            }
        };
        let turn = tokio::time::timeout(TURN_TIMEOUT, turn).await;
        turn.map_err(|_| RendezvousError::Busy)?
    }
}

fn server_error(reason: String) -> RendezvousError {
    match reason.as_str() {
        "no_host" => RendezvousError::NoHost,
        "busy" => RendezvousError::Busy,
        "guest_timeout" => RendezvousError::PeerLeft,
        "server_full" => RendezvousError::Server("it is full; try again later"),
        "bad_request" => RendezvousError::Server("it did not understand this version of Punch"),
        "message_limit" => RendezvousError::Server("there were too many messages"),
        "host_timeout" => RendezvousError::Server("it took too long"),
        // Never its own words, which could say anything.
        _ => RendezvousError::Server("no known reason"),
    }
}

/// A device waiting for others to use its code.
pub struct Host {
    room: Room,
    code: PairingCode,
    wrong_codes: u32,
    /// A guest arrived during `idle` and has not been answered yet.
    guest_waiting: bool,
}

impl Host {
    pub async fn open(server: &str) -> anyhow::Result<Self> {
        let mut room = Room::open(server).await?;
        room.send(&RoomMessage {
            kind: "host".into(),
            ..Default::default()
        })
        .await?;
        let message = tokio::time::timeout(STEP_TIMEOUT, room.recv())
            .await
            .map_err(|_| anyhow::anyhow!("the server did not answer in time"))??;
        match message.kind.as_str() {
            "hosting" => Ok(Self {
                room,
                code: PairingCode::generate(&message.slot)?,
                wrong_codes: 0,
                guest_waiting: false,
            }),
            "error" => Err(server_error(message.reason).into()),
            other => anyhow::bail!("unexpected server message {other:?}"),
        }
    }

    pub fn code(&self) -> &PairingCode {
        &self.code
    }

    /// Nobody may keep the others waiting for long.
    pub(crate) fn hurry(&mut self) {
        self.room.step = SHORT_STEP;
    }

    /// Wait for a device that knows the code. Devices that do not are turned
    /// away; after [`MAX_WRONG_CODES`] of them the code stops working for good.
    ///
    /// Call this again to serve another device with the same code.
    pub async fn accept(&mut self) -> anyhow::Result<Paired<'_>> {
        loop {
            if self.wrong_codes >= MAX_WRONG_CODES {
                return Err(RendezvousError::TooManyWrongCodes.into());
            }
            if !std::mem::take(&mut self.guest_waiting) {
                self.dismiss().await?;
                self.next_guest().await?;
            }
            match self.pair().await {
                Ok(Some(channel)) => {
                    return Ok(Paired {
                        room: RoomRef::Host(&mut self.room),
                        channel,
                    })
                }
                Ok(None) => {
                    self.wrong_codes += 1;
                    tracing::warn!(attempts = self.wrong_codes, "a device used a wrong code");
                }
                // A guest that leaves or talks nonsense must not stop the host.
                // If the server itself is gone, dismissing it above fails.
                Err(error) => tracing::debug!(%error, "pairing attempt abandoned"),
            }
        }
    }

    /// Keep the code alive while the caller is busy with a paired device. Runs
    /// until the server is lost, and is safe to drop at any time.
    pub async fn idle(&mut self) -> anyhow::Error {
        loop {
            match self.room.recv().await {
                Ok(message) if message.kind == "error" => {
                    return server_error(message.reason).into()
                }
                Ok(message) if message.kind == "guest" => {
                    self.room.guest = message.guest;
                    self.guest_waiting = true;
                }
                Ok(message) if message.kind == "peer_left" && message.guest == self.room.guest => {
                    self.guest_waiting = false;
                }
                Ok(_) => {}
                Err(error) => return error,
            }
        }
    }

    /// Wait until the current guest has read everything and left. Safe to drop at
    /// any time.
    pub(crate) async fn until_left(&mut self) -> anyhow::Result<()> {
        loop {
            let message = self.room.recv().await?;
            match message.kind.as_str() {
                "error" => return Err(server_error(message.reason).into()),
                "peer_left" if message.guest == self.room.guest => return Ok(()),
                "guest" => {
                    self.room.guest = message.guest;
                    self.guest_waiting = true;
                    return Ok(());
                }
                _ => {}
            }
        }
    }

    async fn dismiss(&mut self) -> anyhow::Result<()> {
        if self.room.guest == 0 {
            return Ok(());
        }
        let guest = std::mem::take(&mut self.room.guest);
        self.room
            .send(&RoomMessage {
                kind: "next".into(),
                guest,
                ..Default::default()
            })
            .await
    }

    async fn next_guest(&mut self) -> anyhow::Result<()> {
        loop {
            let message = self.room.recv().await?;
            match message.kind.as_str() {
                "guest" if message.guest != 0 => {
                    self.room.guest = message.guest;
                    return Ok(());
                }
                "error" => return Err(server_error(message.reason).into()),
                _ => continue,
            }
        }
    }

    async fn pair(&mut self) -> anyhow::Result<Option<SecureChannel>> {
        self.room.pair(&self.code).await
    }
}

impl Room {
    /// `None` means the guest answered but does not know the code.
    async fn pair(&mut self, code: &PairingCode) -> anyhow::Result<Option<SecureChannel>> {
        let attempt = HostPairing::start(code);
        self.send_peer(&PeerMessage::Hello {
            share: BASE64.encode(attempt.share()),
        })
        .await?;
        let PeerMessage::Reply { share, confirm } = self.recv_peer().await? else {
            anyhow::bail!("unexpected pairing message");
        };
        match attempt.finish(
            &BASE64.decode(share.as_bytes())?,
            &BASE64.decode(confirm.as_bytes())?,
        ) {
            Ok((confirm, channel)) => {
                self.send_peer(&PeerMessage::Accept {
                    confirm: BASE64.encode(&confirm),
                })
                .await?;
                Ok(Some(channel))
            }
            Err(_) => {
                // The attempt counts even if the guest cannot be told.
                let _ = self.send_peer(&PeerMessage::Reject).await;
                Ok(None)
            }
        }
    }
}

/// What a device that waits for paired devices hears from the server.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// Somebody calls this box. Answer or dismiss them before listening again.
    Call(String),
    /// The boxes, of those asked about, where somebody is waiting.
    Present(Vec<String>),
}

/// A device waiting for the devices it is paired with.
pub(crate) struct Listener {
    room: Room,
}

impl Listener {
    pub async fn open(server: &str, boxes: Vec<String>) -> anyhow::Result<Self> {
        let mut room = Room::open(server).await?;
        room.send(&RoomMessage {
            kind: "listen".into(),
            boxes,
            ..Default::default()
        })
        .await?;
        let message = tokio::time::timeout(STEP_TIMEOUT, room.recv())
            .await
            .map_err(|_| anyhow::anyhow!("the server did not answer in time"))??;
        match message.kind.as_str() {
            "listening" => Ok(Self { room }),
            "error" => Err(server_error(message.reason).into()),
            other => anyhow::bail!("unexpected server message {other:?}"),
        }
    }

    /// Be reachable under these names, and no others, from now on.
    pub async fn rename(&mut self, boxes: Vec<String>) -> anyhow::Result<()> {
        self.ask("listen", boxes).await
    }

    /// Ask where somebody is waiting. [`Heard::Present`] is the answer.
    pub async fn check(&mut self, boxes: Vec<String>) -> anyhow::Result<()> {
        self.ask("check", boxes).await
    }

    async fn ask(&mut self, kind: &str, boxes: Vec<String>) -> anyhow::Result<()> {
        self.room
            .send(&RoomMessage {
                kind: kind.into(),
                boxes,
                ..Default::default()
            })
            .await
    }

    /// Safe to drop at any time.
    pub async fn hear(&mut self) -> anyhow::Result<Heard> {
        loop {
            let message = self.room.recv().await?;
            match message.kind.as_str() {
                "guest" if message.guest != 0 => {
                    self.room.guest = message.guest;
                    return Ok(Heard::Call(message.slot));
                }
                "present" => return Ok(Heard::Present(message.boxes)),
                "error" => return Err(server_error(message.reason).into()),
                _ => continue,
            }
        }
    }

    /// `None` means the caller does not know the secret of the box.
    pub async fn answer(&mut self, secret: &PairingCode) -> anyhow::Result<Option<Paired<'_>>> {
        let channel = self.room.pair(secret).await?;
        Ok(channel.map(|channel| Paired {
            room: RoomRef::Host(&mut self.room),
            channel,
        }))
    }

    /// Hang up on the current caller, so that the next one can get through.
    pub async fn dismiss(&mut self) -> anyhow::Result<()> {
        let guest = std::mem::take(&mut self.room.guest);
        self.room
            .send(&RoomMessage {
                kind: "next".into(),
                guest,
                ..Default::default()
            })
            .await
    }
}

/// Join the device that is hosting `code`.
pub async fn join(server: &str, code: &PairingCode) -> anyhow::Result<Paired<'static>> {
    let mut room = Room::open(server).await?;
    room.send(&RoomMessage {
        kind: "join".into(),
        slot: code.slot().into(), // only the slot: never the secret
        ..Default::default()
    })
    .await?;
    room.turn().await?;
    let PeerMessage::Hello { share } = room.recv_peer().await? else {
        anyhow::bail!("unexpected pairing message");
    };
    let attempt = GuestPairing::respond(code, &BASE64.decode(share.as_bytes())?)
        .map_err(|_| RendezvousError::WrongCode)?;
    room.send_peer(&PeerMessage::Reply {
        share: BASE64.encode(attempt.share()),
        confirm: BASE64.encode(&attempt.confirmation()),
    })
    .await?;
    match room.recv_peer().await? {
        PeerMessage::Accept { confirm } => Ok(Paired {
            channel: attempt
                .finish(&BASE64.decode(confirm.as_bytes())?)
                .map_err(|_| RendezvousError::WrongCode)?,
            room: RoomRef::Guest(Box::new(room)),
        }),
        PeerMessage::Reject => Err(RendezvousError::WrongCode.into()),
        _ => anyhow::bail!("unexpected pairing message"),
    }
}

enum RoomRef<'a> {
    Host(&'a mut Room),
    Guest(Box<Room>),
}

/// Both devices have proved that they know the code. Meant for the few messages
/// needed to set up a direct connection; the server limits how many it carries.
pub struct Paired<'a> {
    room: RoomRef<'a>,
    channel: SecureChannel,
}

impl std::fmt::Debug for Paired<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Paired")
    }
}

impl Paired<'_> {
    fn room(&mut self) -> &mut Room {
        match &mut self.room {
            RoomRef::Host(room) => room,
            RoomRef::Guest(room) => room,
        }
    }

    pub async fn send<T: Serialize>(&mut self, value: &T) -> anyhow::Result<()> {
        let sealed = self.channel.seal(&serde_json::to_vec(value)?)?;
        self.room()
            .send_peer(&PeerMessage::Sealed {
                data: BASE64.encode(&sealed),
            })
            .await
    }

    pub async fn recv<T: DeserializeOwned>(&mut self) -> anyhow::Result<T> {
        let PeerMessage::Sealed { data } = self.room().recv_peer().await? else {
            anyhow::bail!("unexpected message after pairing");
        };
        let plain = self.channel.open(&BASE64.decode(data.as_bytes())?)?;
        Ok(serde_json::from_slice(&plain)?)
    }
}
