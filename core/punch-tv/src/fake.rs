//! A TV for the tests. It takes the connection, puts the encrypted packets back
//! together, and loses some of them on purpose.

use crate::message::{fields, Body, Fields, Message, Value as Field};
use aes::Aes128;
use ctr::cipher::{KeyIvInit, StreamCipher};
use data_encoding::HEXLOWER;
use rustls::pki_types::PrivateKeyDer;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWrite;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc;

/// What arrived whole, in order.
#[derive(Debug)]
pub struct Shown {
    pub is_sound: bool,
    pub frame: u8,
    pub time: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Good,
    Refuses,
    /// Ends the app there after this many pictures.
    Ends(usize),
}

pub struct Fake {
    pub address: SocketAddr,
    pub shown: mpsc::UnboundedReceiver<Shown>,
    /// Kinds of messages that came, and "too early" for each packet before the
    /// first report.
    pub said: mpsc::UnboundedReceiver<String>,
}

/// The time of a frame, its last packet, and those that came.
type Parts = (u32, u16, BTreeMap<u16, Vec<u8>>);

struct Line {
    ssrc: u32,
    theirs: u32,
    is_sound: bool,
    key: [u8; 16],
    mask: [u8; 16],
    parts: BTreeMap<u8, Parts>,
    until: u8,
    last: u8,
    /// Like a real one, it takes nothing before the first report.
    reported: bool,
    /// All of them, while `until` starts again after 255.
    count: u32,
}

impl Line {
    fn read(offer: &Value, theirs: u32) -> Self {
        let hex = |key: &str| {
            let all = HEXLOWER.decode(offer[key].as_str().unwrap().as_bytes());
            <[u8; 16]>::try_from(all.unwrap()).unwrap()
        };
        Self {
            ssrc: offer["ssrc"].as_u64().unwrap() as u32,
            theirs,
            is_sound: offer["type"] == "audio_source",
            key: hex("aesKey"),
            mask: hex("aesIvMask"),
            parts: BTreeMap::new(),
            until: 255,
            last: 255,
            reported: false,
            count: 0,
        }
    }

    fn take(&mut self, packet: &[u8]) {
        assert_eq!(packet[0], 0x80);
        assert!(packet.len() <= 1452);
        let u16_at = |at: usize| u16::from_be_bytes([packet[at], packet[at + 1]]);
        let (frame, number, last) = (packet[13], u16_at(14), u16_at(16));
        assert_eq!(packet[12] & 0x40, 0x40, "says what it needs");
        assert_eq!(packet[1] >> 7 == 1, number == last);
        let is_key = packet[12] & 0x80 != 0;
        let needs = if is_key { frame } else { frame.wrapping_sub(1) };
        assert_eq!(packet[18], needs);
        let ahead = frame.wrapping_sub(self.until.wrapping_add(1));
        if ahead >= 128 {
            return;
        }
        if frame.wrapping_sub(self.last) < 128 {
            self.last = frame;
        }
        let time = u32::from_be_bytes(packet[4..8].try_into().unwrap());
        let entry = (time, last, BTreeMap::new());
        let it = self.parts.entry(frame).or_insert(entry);
        it.2.insert(number, packet[19..].to_vec());
    }

    fn whole(&mut self) -> Option<Shown> {
        let frame = self.until.wrapping_add(1);
        let (_, last, parts) = self.parts.get(&frame)?;
        if parts.len() != usize::from(*last) + 1 {
            return None;
        }
        let (time, _, parts) = self.parts.remove(&frame).unwrap();
        self.until = frame;
        let mut data: Vec<u8> = parts.into_values().flatten().collect();
        let mut start = self.mask;
        for (at, byte) in start[8..12].iter_mut().zip(self.count.to_be_bytes()) {
            *at ^= byte;
        }
        self.count += 1;
        ctr::Ctr128BE::<Aes128>::new(&self.key.into(), &start.into()).apply_keystream(&mut data);
        Some(Shown {
            is_sound: self.is_sound,
            frame,
            time,
            data,
        })
    }

    fn feedback(&self) -> Vec<u8> {
        let mut missing = Vec::new();
        let mut frame = self.until.wrapping_add(1);
        while frame != self.last.wrapping_add(1) && missing.len() < 60 {
            match self.parts.get(&frame) {
                None => missing.push((frame, 0xffff)),
                Some((_, last, parts)) => {
                    let gone = (0..=*last).filter(|it| !parts.contains_key(it));
                    missing.extend(gone.map(|it| (frame, it)));
                }
            }
            frame = frame.wrapping_add(1);
        }
        missing.truncate(60);
        let mut out = vec![0x8f, 206, 0, (4 + missing.len()) as u8];
        out.extend(self.theirs.to_be_bytes());
        out.extend(self.ssrc.to_be_bytes());
        out.extend(b"CAST");
        out.extend([self.until, missing.len() as u8, 1, 144]);
        for (frame, packet) in missing {
            out.push(frame);
            out.extend(u16::to_be_bytes(packet));
            out.push(0);
        }
        out
    }
}

async fn stream(
    socket: UdpSocket,
    mut lines: Vec<Line>,
    loses: u32,
    shown: mpsc::UnboundedSender<Shown>,
    ends: Option<(usize, mpsc::Sender<()>)>,
    say: mpsc::UnboundedSender<String>,
) {
    let mut packet = vec![0; 4096];
    let mut ticks = tokio::time::interval(Duration::from_millis(20));
    let (mut peer, mut pictures) = (None, 0);
    loop {
        tokio::select! {
            got = socket.recv_from(&mut packet) => {
                let Ok((length, from)) = got else { continue };
                peer = Some(from);
                let packet = &packet[..length];
                // Reports of the clock
                if packet[1] == 200 {
                    assert_eq!(length, 28);
                    let ssrc = u32::from_be_bytes(packet[4..8].try_into().unwrap());
                    let line = lines.iter_mut().find(|it| it.ssrc == ssrc);
                    line.expect("offered").reported = true;
                    continue;
                }
                if rand::random_range(0..100) < loses {
                    continue;
                }
                let ssrc = u32::from_be_bytes(packet[8..12].try_into().unwrap());
                let line = lines.iter_mut().find(|it| it.ssrc == ssrc).expect("offered");
                if !line.reported {
                    let _ = say.send("too early".into());
                    continue;
                }
                line.take(packet);
                while let Some(it) = line.whole() {
                    pictures += usize::from(!it.is_sound);
                    let _ = shown.send(it);
                }
                if let Some((most, tell)) = &ends {
                    if pictures >= *most {
                        let _ = tell.try_send(());
                    }
                }
            }
            _ = ticks.tick() => if let Some(peer) = peer {
                for line in &lines {
                    if rand::random_range(0..100) >= loses {
                        let _ = socket.send_to(&line.feedback(), peer).await;
                    }
                }
            }
        }
    }
}

impl Fake {
    pub async fn start(mood: Mood, loses: u32) -> Self {
        Self::start_at("127.0.0.1:0", mood, loses).await
    }

    pub async fn start_at(address: &str, mood: Mood, loses: u32) -> Self {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::default()
            .self_signed(&key)
            .unwrap();
        let secret = PrivateKeyDer::Pkcs8(key.serialize_der().into());
        let config = rustls::ServerConfig::builder_with_provider(crate::channel::provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], secret)
            .unwrap();
        let listener = TcpListener::bind(address).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (show, shown) = mpsc::unbounded_channel();
        let (say, said) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
            let tls = acceptor.accept(tcp).await.unwrap();
            let (mut read, write) = tokio::io::split(tls);
            let (to, messages) = mpsc::channel(8);
            let reading = async move {
                while let Ok(message) = Message::receive(&mut read).await {
                    let _ = to.send(message).await;
                }
            };
            tokio::join!(reading, answer(write, messages, mood, loses, show, say));
        });
        Self {
            address,
            shown,
            said,
        }
    }
}

async fn answer(
    mut write: impl AsyncWrite + Unpin,
    mut messages: mpsc::Receiver<Message>,
    mood: Mood,
    loses: u32,
    show: mpsc::UnboundedSender<Shown>,
    say: mpsc::UnboundedSender<String>,
) {
    let (end, mut ended) = mpsc::channel(1);
    let mut streaming = tokio::task::JoinSet::new();
    let apps = HashMap::from([
        (
            true,
            json!([{ "appId": "0F5096E8", "sessionId": "s1", "transportId": "app-1" }]),
        ),
        (false, json!([])),
    ]);
    let status = |runs: bool, number: &Value| {
        json!({ "type": "RECEIVER_STATUS", "requestId": number,
            "status": { "applications": apps[&runs] } })
    };
    loop {
        let message = tokio::select! {
            it = messages.recv() => it,
            _ = ended.recv() => {
                send(&mut write, "receiver-0", RECEIVER, status(false, &json!(0))).await;
                continue;
            }
        };
        let Some(message) = message else { return };
        let said: Value = match &message.body {
            Body::Bytes(asked) => {
                let Field::Bytes(asked) = fields(asked).unwrap()[0].1 else {
                    panic!()
                };
                let Field::Bytes(nonce) = fields(asked).unwrap()[0].1 else {
                    panic!()
                };
                assert_eq!(nonce.len(), 16);
                // It cannot prove anything.
                let mut answer = Fields::default();
                answer.bytes(3, &[]);
                let it = Message {
                    from: "receiver-0".into(),
                    to: message.from,
                    space: message.space,
                    body: Body::Bytes(answer.0),
                };
                let _ = it.send(&mut write).await;
                // It wants an answer long before anything is shown.
                send(&mut write, "receiver-0", ALIVE, json!({ "type": "PING" })).await;
                continue;
            }
            Body::Text(it) => serde_json::from_str(it).unwrap(),
        };
        let _ = say.send(said["type"].as_str().unwrap().into());
        match said["type"].as_str().unwrap() {
            "LAUNCH" if mood == Mood::Refuses => {
                let it = json!({ "type": "LAUNCH_ERROR", "requestId": said["requestId"],
                    "reason": "NOT_ALLOWED" });
                send(&mut write, "receiver-0", RECEIVER, it).await;
            }
            "LAUNCH" => {
                send(&mut write, "receiver-0", ALIVE, json!({ "type": "PING" })).await;
                let it = status(true, &said["requestId"]);
                send(&mut write, "receiver-0", RECEIVER, it).await;
            }
            "OFFER" => {
                assert_eq!(message.to, "app-1");
                let all = said["offer"]["supportedStreams"].as_array().unwrap();
                let first = |kind: &str| all.iter().find(|it| it["type"] == kind);
                let chosen: Vec<_> = ["audio_source", "video_source"]
                    .into_iter()
                    .filter_map(first)
                    .collect();
                let own: Vec<_> = chosen
                    .iter()
                    .map(|it| it["ssrc"].as_u64().unwrap() as u32 + 1)
                    .collect();
                let lines = chosen
                    .iter()
                    .zip(&own)
                    .map(|(it, own)| Line::read(it, *own));
                let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                let port = socket.local_addr().unwrap().port();
                let ends = match mood {
                    Mood::Ends(after) => Some((after, end.clone())),
                    _ => None,
                };
                streaming.spawn(stream(
                    socket,
                    lines.collect(),
                    loses,
                    show.clone(),
                    ends,
                    say.clone(),
                ));
                let it = json!({ "type": "ANSWER", "seqNum": said["seqNum"], "result": "ok", "answer": {
                    "udpPort": port, "ssrcs": own,
                    "sendIndexes": chosen.iter().map(|it| it["index"].clone()).collect::<Vec<_>>(),
                    "constraints": { "video": {
                        "maxDimensions": { "width": 1280, "height": 720, "frameRate": "30000/1001" },
                        "maxBitRate": 6_000_000 } } } });
                send(&mut write, "app-1", SCREEN, it).await;
            }
            _ => {}
        }
    }
}

const ALIVE: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const SCREEN: &str = "urn:x-cast:com.google.cast.webrtc";

async fn send(write: &mut (impl AsyncWrite + Unpin), from: &str, space: &str, what: Value) {
    let it = Message {
        from: from.into(),
        to: "sender-0".into(),
        space: space.into(),
        body: Body::Text(what.to_string()),
    };
    let _ = it.send(write).await;
}
