//! A screen that is shown now.

use crate::stream::{self, Pace, Secret, Stream};
use crate::way::Packets;
use crate::Connected;
use anyhow::{ensure, Context};
use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, watch};

/// How often packets go out. Windows is often later than that.
const STEP: Duration = Duration::from_millis(5);
const REPORTS: Duration = Duration::from_millis(500);
const AFTER_REPORT: Duration = Duration::from_millis(20);
/// A TV that is there says something several times a second.
const SILENCE: Duration = Duration::from_secs(15);
const SOUND: u32 = 48_000;
const PICTURES: u32 = 90_000;
/// Longer than any picture.
const LONGEST: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Vp8,
}

/// What this computer can send, the best first.
#[derive(Deserialize)]
pub struct Offer {
    pub codecs: Vec<Codec>,
    pub sound: bool,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
}

/// What the TV takes of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Chosen {
    pub codec: Codec,
    pub sound: bool,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// H.264 with its start codes, or VP8.
    Picture,
    /// Opus with 48 kHz.
    Sound,
}

pub struct Piece {
    pub kind: Kind,
    /// Nothing before it is needed.
    pub is_key: bool,
    /// When it was taken, in microseconds since any moment. The same for pictures
    /// and sound.
    pub time: i64,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Stopped,
    /// Somebody ended it at the TV, or shows something else there.
    There,
    Lost,
}

/// What the next pictures should be like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Now {
    /// Leave pictures out for now.
    pub wait: bool,
    /// The next one has to be a whole one.
    pub key: bool,
    /// Bits for pictures in a second.
    pub bits: u32,
    pub end: Option<End>,
}

/// Ends when dropped.
pub struct Show {
    pub chosen: Chosen,
    pieces: mpsc::Sender<Piece>,
    now: watch::Receiver<Now>,
}

impl Show {
    /// Somebody has to have agreed if the TV is not [real](Connected::is_real).
    pub async fn start(mut tv: Connected, offer: &Offer) -> anyhow::Result<Self> {
        match Self::begin(&mut tv, offer).await {
            Ok((chosen, running)) => {
                let (pieces, taken) = mpsc::channel(64);
                let (tell, now) = watch::channel(running.now());
                tokio::spawn(running.run(tv, taken, tell));
                Ok(Self {
                    chosen,
                    pieces,
                    now,
                })
            }
            Err(error) => {
                tv.stop().await;
                Err(error)
            }
        }
    }

    async fn begin(tv: &mut Connected, offer: &Offer) -> anyhow::Result<(Chosen, Running)> {
        let way = tv.way.take().context("something is shown there already")?;
        let about = way.about();
        let all = Offered::new(offer, about);
        let answer = tv.start(all.to_json(offer)).await?;
        let (chosen, [pictures, sound], port, most) = all.chosen(offer, &answer)?;
        let packets = way.open(port).await?;
        let now = Instant::now();
        let running = Running {
            packets,
            pictures: pictures.context("the TV takes no pictures")?,
            sound,
            pace: Pace::new(most, about, now),
            heard: now,
            zero: now,
            start: None,
        };
        Ok((chosen, running))
    }

    /// Show this next, and hear how to go on.
    pub async fn add(&self, piece: Piece) -> Now {
        if piece.data.len() <= LONGEST {
            let _ = self.pieces.send(piece).await;
        }
        *self.now.borrow()
    }

    pub fn now(&self) -> Now {
        *self.now.borrow()
    }

    pub async fn ended(&self) -> End {
        let mut now = self.now.clone();
        let end = now.wait_for(|it| it.end.is_some()).await;
        end.ok().and_then(|it| it.end).unwrap_or(End::Lost)
    }
}

/// One line of the offer.
struct Line {
    codec: Option<Codec>,
    ssrc: u32,
    key: [u8; 16],
    mask: [u8; 16],
}

struct Offered(Vec<Line>, stream::Way);

/// What comes, its pictures and sound, the port there, and the most bits.
type Answer = (Chosen, [Option<Stream>; 2], u16, u32);

impl Offered {
    fn new(offer: &Offer, way: stream::Way) -> Self {
        let sound = offer.sound.then_some(None);
        let all = sound
            .into_iter()
            .chain(offer.codecs.iter().copied().map(Some));
        let start: u32 = rand::random_range(1..1_000_000);
        let line = |(index, codec)| Line {
            codec,
            ssrc: start + index as u32 * 2,
            key: rand::random(),
            mask: rand::random(),
        };
        Self(all.enumerate().map(line).collect(), way)
    }

    fn to_json(&self, offer: &Offer) -> Value {
        let all = self.0.iter().enumerate().map(|(index, line)| {
            let mut it = json!({
                "index": index, "rtpProfile": "cast", "ssrc": line.ssrc,
                "targetDelay": self.1.delay.as_millis() as u64,
                "aesKey": HEXLOWER.encode(&line.key),
                "aesIvMask": HEXLOWER.encode(&line.mask),
                "receiverRtcpEventLog": false,
            });
            let more = match line.codec {
                None => json!({
                    "type": "audio_source", "codecName": "opus", "rtpPayloadType": 96,
                    "bitRate": 128_000, "channels": 2, "timeBase": format!("1/{SOUND}"),
                }),
                Some(codec) => json!({
                    "type": "video_source", "codecName": codec,
                    "rtpPayloadType": payload(line.codec), "channels": 1,
                    "timeBase": format!("1/{PICTURES}"),
                    "maxFrameRate": format!("{}/1", offer.frames), "maxBitRate": 8_000_000,
                    "errorRecoveryMode": "castv2",
                    "resolutions": [{ "width": offer.width, "height": offer.height }],
                }),
            };
            if let (Value::Object(it), Value::Object(more)) = (&mut it, more) {
                it.extend(more);
            }
            it
        });
        json!({ "castMode": "mirroring", "supportedStreams": all.collect::<Vec<_>>() })
    }

    fn chosen(self, offer: &Offer, answer: &Value) -> anyhow::Result<Answer> {
        let list = |key: &str| {
            let all = answer[key].as_array().context("the TV chose nothing")?;
            let all = all
                .iter()
                .map(|it| it.as_u64().and_then(|it| u32::try_from(it).ok()));
            all.collect::<Option<Vec<_>>>()
                .context("the TV chose something odd")
        };
        let (indexes, theirs) = (list("sendIndexes")?, list("ssrcs")?);
        ensure!(indexes.len() == theirs.len(), "the TV chose something odd");
        let port = answer["udpPort"]
            .as_u64()
            .and_then(|it| u16::try_from(it).ok());
        let port = port.filter(|it| *it > 0).context("the TV has no port")?;
        let (mut pictures, mut sound, mut codec) = (None, None, None);
        for (index, line) in self.0.into_iter().enumerate() {
            let Some(at) = indexes.iter().position(|it| *it as usize == index) else {
                continue;
            };
            let to = if line.codec.is_some() {
                &mut pictures
            } else {
                &mut sound
            };
            if to.is_some() {
                continue;
            }
            codec = codec.or(line.codec);
            let rate = if line.codec.is_some() {
                PICTURES
            } else {
                SOUND
            };
            let secret = Secret {
                key: line.key,
                mask: line.mask,
            };
            let kind = payload(line.codec);
            *to = Some(Stream::new(
                line.ssrc, theirs[at], kind, rate, secret, self.1,
            ));
        }
        let limits = &answer["constraints"]["video"];
        let most = |value: &Value, own: u32| {
            let it = value.as_u64().and_then(|it| u32::try_from(it).ok());
            it.filter(|it| *it > 0).map_or(own, |it| it.min(own))
        };
        let size = &limits["maxDimensions"];
        let (width, height) = (
            most(&size["width"], offer.width),
            most(&size["height"], offer.height),
        );
        let frames = frames(&size["frameRate"]).map_or(offer.frames, |it| it.min(offer.frames));
        let chosen = Chosen {
            codec: codec.context("the TV takes no pictures")?,
            sound: sound.is_some(),
            width,
            height,
            frames,
        };
        let bits = most(&limits["maxBitRate"], 8_000_000);
        Ok((chosen, [pictures, sound], port, bits))
    }
}

fn payload(codec: Option<Codec>) -> u8 {
    match codec {
        None => 96,
        Some(Codec::Vp8) => 100,
        Some(Codec::H264) => 101,
    }
}

/// Such as 30, "30" or "30000/1001".
fn frames(value: &Value) -> Option<u32> {
    let number = match value {
        Value::String(it) => match it.split_once('/') {
            Some((all, by)) => all.parse::<f64>().ok()? / by.parse::<f64>().ok()?,
            None => it.parse().ok()?,
        },
        other => other.as_f64()?,
    };
    (1.0..1000.0)
        .contains(&number)
        .then(|| number.round() as u32)
}

/// As in NTP: seconds since 1900 in the upper half.
fn clock() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = now.as_secs().wrapping_add(2_208_988_800) & 0xffff_ffff;
    let part = (u64::from(now.subsec_nanos()) << 32) / 1_000_000_000;
    seconds << 32 | part
}

struct Running {
    packets: Packets,
    pictures: Stream,
    sound: Option<Stream>,
    pace: Pace,
    /// When the TV last said something.
    heard: Instant,
    /// Where the times of the streams start.
    zero: Instant,
    /// When a piece came, and the time in it.
    start: Option<(Instant, i64)>,
}

impl Running {
    fn now(&self) -> Now {
        Now {
            wait: self.pictures.is_stuck(Instant::now()),
            key: self.pictures.needs_key(),
            bits: self.pace.bits(),
            end: None,
        }
    }

    async fn run(
        mut self,
        mut tv: Connected,
        mut pieces: mpsc::Receiver<Piece>,
        tell: watch::Sender<Now>,
    ) {
        let end = self.stream(&mut tv, &mut pieces, &tell).await;
        tracing::debug!("the screen is not shown any more: {end:?}");
        let end = Now {
            end: Some(end),
            ..self.now()
        };
        tell.send_replace(end);
        tv.stop().await;
    }

    async fn stream(
        &mut self,
        tv: &mut Connected,
        pieces: &mut mpsc::Receiver<Piece>,
        tell: &watch::Sender<Now>,
    ) -> End {
        let mut steps = tokio::time::interval(STEP);
        steps.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let (mut reported, mut begun) = (Instant::now(), 0);
        // Nothing of a stream may overtake its first report.
        let mut after = reported;
        let (mut stepped, mut allowed) = (Instant::now(), 0.0);
        let mut packet = Vec::new();
        loop {
            tokio::select! {
                over = tv.over() => return if over { End::There } else { End::Lost },
                piece = pieces.recv() => match piece {
                    Some(piece) => self.add(piece),
                    None => return End::Stopped,
                },
                got = self.packets.receive(&mut packet) => if got {
                    self.hear(&packet);
                },
                _ = steps.tick() => {
                    let now = Instant::now();
                    if now.duration_since(self.heard) > SILENCE {
                        return End::Lost;
                    }
                    let since = now.duration_since(stepped).as_secs_f64();
                    stepped = now;
                    let most = self.pictures.most_packets(self.pace.bits());
                    // Whatever was not used can not be used later, apart from some.
                    allowed = (allowed + since * most).min((most / 50.0).max(4.0));
                    // A TV drops what comes before the first report of a stream.
                    let has = self.streams().filter(|it| it.has_begun()).count();
                    // It may get lost, so there are more until the TV has something.
                    let knows = self.streams().all(|it| it.has_arrived());
                    let pause = if knows { REPORTS } else { REPORTS / 10 };
                    if has > begun || now.duration_since(reported) >= pause {
                        if has > begun {
                            after = now + AFTER_REPORT;
                        }
                        (reported, begun) = (now, has);
                        self.report(now).await;
                    }
                    while now >= after && allowed >= 1.0 && self.packets.has_room() && self.send(now).await {
                        allowed -= 1.0;
                    }
                }
            }
            let full = self.pictures.is_full(Instant::now());
            self.pace.update(full, Instant::now());
            let now = self.now();
            tell.send_if_modified(|it| std::mem::replace(it, now) != now);
        }
    }

    fn add(&mut self, piece: Piece) {
        let now = Instant::now();
        let (came, time) = *self.start.get_or_insert((now, piece.time));
        let taken = u64::try_from(piece.time.saturating_sub(time)).ok();
        let taken = taken.map(|it| came + Duration::from_micros(it.min(1 << 50)));
        // The time there and here can go apart, for example after this computer slept.
        let far = Duration::from_secs(1);
        let near = |it: &Instant| *it <= now + far && *it + far >= now;
        let taken = taken.filter(near).unwrap_or_else(|| {
            self.start = Some((now, piece.time));
            now
        });
        let stream = match piece.kind {
            Kind::Picture => &mut self.pictures,
            Kind::Sound => match &mut self.sound {
                Some(it) => it,
                None => return,
            },
        };
        let since = taken.saturating_duration_since(self.zero).as_micros();
        let time = (since * u128::from(stream.rate) / 1_000_000) as u32;
        let is_key = piece.is_key || piece.kind == Kind::Sound;
        stream.add(piece.data, is_key, time, taken, now);
    }

    fn hear(&mut self, packet: &[u8]) {
        let (now, clock) = (Instant::now(), clock());
        let mut known = self.pictures.hear(packet, now, clock);
        if let Some(sound) = &mut self.sound {
            known |= sound.hear(packet, now, clock);
        }
        if known {
            self.heard = now;
        }
    }

    /// Whether there was anything to send.
    async fn send(&mut self, now: Instant) -> bool {
        // Sound is small, and everybody hears when some is missing.
        let sound = self.sound.as_mut().and_then(|it| it.next(now));
        let Some(packet) = sound.or_else(|| self.pictures.next(now)) else {
            return false;
        };
        self.packets.send(packet).await;
        true
    }

    fn streams(&self) -> impl Iterator<Item = &Stream> {
        self.sound.iter().chain([&self.pictures])
    }

    async fn report(&self, now: Instant) {
        for stream in self.streams() {
            if let Some(packet) = stream.report(now, clock()) {
                self.packets.send(packet).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, Mood, Shown};
    use crate::Tv;
    use tokio::time::{sleep, timeout};

    async fn to(fake: &Fake) -> Connected {
        let tv = Tv {
            id: "1".into(),
            name: "TV".into(),
            model: String::new(),
            address: fake.address,
        };
        let connected = Connected::to(&tv).await.unwrap();
        assert!(!connected.is_real, "it cannot prove it");
        connected
    }

    fn offer() -> Offer {
        Offer {
            codecs: vec![Codec::H264, Codec::Vp8],
            sound: true,
            width: 1920,
            height: 1080,
            frames: 30,
        }
    }

    fn data(number: usize, is_key: bool) -> Vec<u8> {
        let length = if is_key { 150_000 } else { 9000 + number * 37 };
        (0..length).map(|it| (it * 7 + number) as u8).collect()
    }

    /// Shows pictures and sound for a while, and returns those pictures that went
    /// out, and all that arrived.
    async fn show(loses: u32) -> (Vec<Vec<u8>>, Vec<Shown>) {
        let fake = Fake::start(Mood::Good, loses).await;
        let tv = to(&fake).await;
        show_on(fake, tv).await
    }

    async fn show_on(mut fake: Fake, tv: Connected) -> (Vec<Vec<u8>>, Vec<Shown>) {
        let is_far = matches!(tv.way, Some(crate::way::Way::Far(_)));
        let show = Show::start(tv, &offer()).await.unwrap();
        let chosen = Chosen {
            codec: Codec::H264,
            sound: true,
            width: 1280,
            height: 720,
            frames: 30,
        };
        assert_eq!(show.chosen, chosen);
        let (mut sent, mut now) = (Vec::new(), show.now());
        assert!(now.key, "it starts with a whole picture");
        let bits = now.bits;
        for number in 0..90 {
            let time = number as i64 * 33_333;
            if !now.wait {
                let is_key = now.key;
                let data = data(number, is_key);
                sent.push(data.clone());
                let piece = Piece {
                    kind: Kind::Picture,
                    is_key,
                    time,
                    data,
                };
                show.add(piece).await;
            }
            let data = vec![number as u8; 200];
            let piece = Piece {
                kind: Kind::Sound,
                is_key: true,
                time,
                data,
            };
            now = show.add(piece).await;
            assert_eq!(now.end, None);
            // Single lost packets are no reason for worse pictures.
            assert!(!is_far || now.bits > bits / 2, "{} of {bits}", now.bits);
            sleep(Duration::from_millis(33)).await;
            now = Now {
                key: show.now().key,
                ..now
            };
        }
        sleep(Duration::from_millis(700)).await;
        drop(show);
        let mut got = Vec::new();
        let read = async {
            while let Some(it) = fake.shown.recv().await {
                got.push(it);
            }
        };
        let _ = timeout(Duration::from_millis(500), read).await;
        let (mut said, mut pongs) = (Vec::new(), 0);
        while let Ok(it) = fake.said.try_recv() {
            pongs += usize::from(it == "PONG");
            // Far away, packets change places.
            if it != "PONG" && (!is_far || it != "too early") {
                said.push(it);
            }
        }
        assert_eq!(pongs, 2);
        let all = "CONNECT LAUNCH CONNECT OFFER STOP CLOSE CLOSE";
        assert_eq!(said.join(" "), all);
        (sent, got)
    }

    fn check(sent: &[Vec<u8>], got: &[Shown]) {
        let pictures: Vec<_> = got.iter().filter(|it| !it.is_sound).collect();
        assert_eq!(pictures.len(), sent.len());
        for (sent, got) in sent.iter().zip(&pictures) {
            assert!(*sent == got.data, "picture {} is another one", got.frame);
        }
        let sound: Vec<_> = got.iter().filter(|it| it.is_sound).collect();
        assert_eq!(sound.len(), 90);
        for (number, it) in sound.iter().enumerate() {
            assert_eq!(it.data, [number as u8; 200]);
        }
        for (it, next) in pictures.iter().zip(&pictures[1..]) {
            assert!(next.time > it.time);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pictures_and_sound_arrive() {
        let (sent, got) = show(0).await;
        assert!(sent.len() > 70, "only {} pictures", sent.len());
        check(&sent, &got);
    }

    /// A device near the TV that passes everything on, 60 ms each way.
    async fn through(fake: &Fake) -> Connected {
        let (stream, mut there) = tokio::io::duplex(4096);
        let mut tcp = tokio::net::TcpStream::connect(fake.address).await.unwrap();
        tokio::spawn(async move { tokio::io::copy_bidirectional(&mut there, &mut tcp).await });
        let (port, told) = tokio::sync::oneshot::channel();
        let (send, mut sent) = mpsc::channel::<Vec<u8>>(64);
        let (answer, receive) = mpsc::channel(64);
        let ip = fake.address.ip();
        tokio::spawn(async move {
            let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
            socket.connect((ip, told.await.unwrap())).await.unwrap();
            let socket = std::sync::Arc::new(socket);
            let way = Duration::from_millis(60);
            let mut packet = vec![0; 2048];
            loop {
                tokio::select! {
                    it = sent.recv() => {
                        let Some(it) = it else { return };
                        assert!(it.len() <= 1100);
                        let socket = socket.clone();
                        tokio::spawn(async move {
                            sleep(way).await;
                            socket.send(&it).await
                        });
                    }
                    Ok(length) = socket.recv(&mut packet) => {
                        let (answer, it) = (answer.clone(), packet[..length].to_vec());
                        tokio::spawn(async move {
                            sleep(way).await;
                            answer.send(it).await
                        });
                    }
                }
            }
        });
        let stream = Box::new(stream);
        let packets = crate::FarPackets {
            port,
            send,
            receive,
        };
        let far = crate::Far { stream, packets };
        Connected::through(far).await.unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_tv_in_another_network() {
        let fake = Fake::start(Mood::Good, 3).await;
        let tv = through(&fake).await;
        let (sent, got) = show_on(fake, tv).await;
        assert!(sent.len() > 45, "only {} pictures", sent.len());
        check(&sent, &got);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_is_lost_comes_again() {
        let (sent, got) = show(10).await;
        assert!(sent.len() > 45, "only {} pictures", sent.len());
        check(&sent, &got);
    }

    /// Otherwise it hangs up while a person still decides.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_tv_hears_that_somebody_is_there_before_anything_is_shown() {
        let mut fake = Fake::start(Mood::Good, 0).await;
        let tv = to(&fake).await;
        let said = timeout(Duration::from_secs(5), fake.said.recv()).await;
        assert_eq!(said.unwrap().unwrap(), "PONG");
        drop(tv);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_tv_can_say_no() {
        let fake = Fake::start(Mood::Refuses, 0).await;
        let error = Show::start(to(&fake).await, &offer()).await.err().unwrap();
        assert!(error.to_string().contains("NOT_ALLOWED"), "{error:#}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn somebody_ends_it_at_the_tv() {
        let fake = Fake::start(Mood::Ends(1), 0).await;
        let show = Show::start(to(&fake).await, &offer()).await.unwrap();
        let data = data(0, true);
        let piece = Piece {
            kind: Kind::Picture,
            is_key: true,
            time: 0,
            data,
        };
        show.add(piece).await;
        let end = timeout(Duration::from_secs(5), show.ended()).await;
        assert_eq!(end.unwrap(), End::There);
    }

    /// For the app: writes what it gets into a file, until the app ends it.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "waits for an app"]
    async fn a_tv_to_try() {
        let set = |name: &str| std::env::var(name).unwrap();
        let address = set("PUNCH_TEST_TV");
        let loses = std::env::var("PUNCH_TEST_LOSES").map_or(0, |it| it.parse().unwrap());
        let mut fake = Fake::start_at(&address, Mood::Good, loses).await;
        let mut pictures = std::fs::File::create(set("PUNCH_TEST_FILE")).unwrap();
        let (mut all, mut sound, mut bytes) = (Vec::new(), 0, 0);
        while let Some(it) = fake.shown.recv().await {
            if it.is_sound {
                sound += 1;
                continue;
            }
            std::io::Write::write_all(&mut pictures, &it.data).unwrap();
            bytes += it.data.len();
            all.push(it.time);
        }
        let took = (all[all.len() - 1] - all[0]) / PICTURES;
        println!(
            "{} pictures, {sound} of sound, {bytes} bytes, {took} s",
            all.len()
        );
        while let Ok(it) = fake.said.try_recv() {
            print!("{it} ");
        }
    }

    /// Cuts a file where ffmpeg put a mark before each picture.
    fn pictures_of(file: &str) -> Vec<Vec<u8>> {
        let all = std::fs::read(file).unwrap();
        let mark = [0, 0, 0, 1, 9];
        let marks: Vec<_> = (0..all.len())
            .filter(|it| all[*it..].starts_with(&mark))
            .collect();
        let ends = marks[1..].iter().copied().chain([all.len()]);
        marks
            .iter()
            .zip(ends)
            .map(|(from, to)| all[*from..to].to_vec())
            .collect()
    }

    /// `cast_receiver` of the Open Screen project, at `PUNCH_TEST_TV`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs the receiver of Open Screen"]
    async fn the_receiver_of_open_screen() {
        let tv = Tv {
            id: "1".into(),
            name: "TV".into(),
            model: String::new(),
            address: std::env::var("PUNCH_TEST_TV").unwrap().parse().unwrap(),
        };
        let tv = Connected::to(&tv).await.unwrap();
        println!("real: {}", tv.is_real);
        assert_eq!(tv.is_real, std::env::var_os("PUNCH_TEST_ROOT").is_some());
        let codecs = vec![Codec::H264, Codec::Vp8];
        let show = Show::start(tv, &Offer { codecs, ..offer() }).await.unwrap();
        println!("{:?}", show.chosen);
        assert!(show.chosen.sound && show.chosen.codec == Codec::H264);
        let pictures = pictures_of(&std::env::var("PUNCH_TEST_FILE").unwrap());
        let (mut waits, mut keys, mut number) = (0, 0, 0);
        let start = tokio::time::Instant::now();
        for (at, data) in pictures.iter().enumerate() {
            let time = at as i64 * 33_333;
            tokio::time::sleep_until(start + Duration::from_micros(time as u64)).await;
            let now = show.now();
            assert_eq!(now.end, None, "after {at} pictures");
            waits += usize::from(now.wait);
            keys += usize::from(now.key && at > 30);
            let is_key = data
                .windows(5)
                .any(|it| it[..4] == [0, 0, 0, 1] && it[4] & 31 == 5)
                || data
                    .windows(4)
                    .any(|it| it[..3] == [0, 0, 1] && it[3] & 31 == 5);
            let piece = Piece {
                kind: Kind::Picture,
                is_key,
                time,
                data: data.clone(),
            };
            show.add(piece).await;
            // 20 ms of silence each
            while number * 20_000 <= time {
                let data = vec![0xfc, 0xff, 0xfe];
                let piece = Piece {
                    kind: Kind::Sound,
                    is_key: true,
                    time: number * 20_000,
                    data,
                };
                show.add(piece).await;
                number += 1;
            }
        }
        println!(
            "{} pictures, {waits} times too much, {keys} asked for a whole one",
            pictures.len()
        );
        sleep(Duration::from_secs(2)).await;
        // All of it arrived.
        assert!(!show.now().wait && show.now().end.is_none());
        assert!(waits < pictures.len() / 10 && keys < 3);
    }

    #[test]
    fn how_many_pictures() {
        for (said, is) in [("30", 30), ("30000/1001", 30), ("60/1", 60)] {
            assert_eq!(frames(&json!(said)), Some(is));
        }
        for odd in [
            json!("1/0"),
            json!("x"),
            json!(null),
            json!(-3),
            json!("0/0"),
        ] {
            assert_eq!(frames(&odd), None);
        }
    }
}
