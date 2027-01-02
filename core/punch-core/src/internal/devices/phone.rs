//! Seeing and using a phone from a paired computer.
//!
//! The phone sends its screen as H.264 and what it plays as Opus, and gets touches
//! and text back. It is full
//! control of the phone: a person there is asked each time, and Android asks as
//! well. While Punch asks the person there something, nothing of it is done.

use super::reach::{relayed, while_allowed, Asked, Called, Caller, Request, UNEXPECTED};
use super::terminal::End;
use super::{wire, DeviceInfo, Need, Permission};
use crate::internal::live::{set_live, ANSWERS, PICTURES};
use crate::{CancellationToken, OperationContext};
use anyhow::Context;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

/// For the caller to open the stream, which it does at once.
const OPENING: Duration = Duration::from_secs(10);
/// Without a touch or a key.
const IDLE: Duration = Duration::from_secs(30 * 60);
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);
const LONGEST_TEXT: usize = 1000;
/// Of one picture. They are much smaller.
const LARGEST: usize = 4 * 1024 * 1024;
const WIDEST: u16 = 4096;
/// Of one piece of sound. They have 20 ms.
const LARGEST_SOUND: usize = 4000;
/// More than that is no sound that somebody hears.
const MOST_SOUNDS: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Down,
    Move,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneKey {
    Back,
    Home,
    /// The list of apps that are open.
    Recents,
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
}

/// What the person at the computer does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    /// One finger. From 0 at the left and the top to 65535 at the other end, so
    /// it fits whatever size the picture has.
    Touch {
        phase: Phase,
        x: u16,
        y: u16,
    },
    Key {
        key: PhoneKey,
    },
    Type {
        text: String,
    },
}

impl Input {
    fn is_possible(&self) -> bool {
        match self {
            Self::Type { text } => {
                text.len() <= LONGEST_TEXT && !text.chars().any(|it| it.is_control())
            }
            _ => true,
        }
    }
}

/// One picture of the screen, as H.264 with start codes. A whole one begins with
/// what a decoder needs to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// It needs none before it.
    pub is_whole: bool,
    pub width: u16,
    pub height: u16,
    pub data: Vec<u8>,
}

/// What the screen of the phone should do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    /// Use this many bits in a second.
    Bits(u32),
    /// The next picture has to be a whole one.
    Whole,
    Input(Input),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case", deny_unknown_fields)]
enum FromCaller {
    /// The other side only learns about a stream once it carries something.
    Begin,
    /// So many pictures have arrived.
    Seen {
        count: u64,
    },
    /// It cannot go on without a whole picture.
    Whole,
    Act {
        input: Input,
    },
    Leave,
}

/// What the phone says meanwhile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    /// It ignores everything for now, because a person there has to answer
    /// something.
    pub paused: bool,
    /// The person there has allowed Punch in the settings of Android to touch the
    /// screen. Without that, it can only be seen.
    pub touches: bool,
    /// Old phones cannot be typed on from here.
    pub types: bool,
}

/// Where a phone puts what it shows. It is over when all of these are gone, or at
/// once with [`Screen::end`].
#[derive(Clone)]
pub struct Screen {
    pub pictures: mpsc::Sender<Picture>,
    /// 20 ms of Opus each time. It is fine if nothing ever comes.
    pub sounds: mpsc::Sender<Vec<u8>>,
    over: CancellationToken,
}

/// The other end of a [`Screen`].
pub struct Shown {
    pictures: mpsc::Receiver<Picture>,
    sounds: mpsc::Receiver<Vec<u8>>,
    over: CancellationToken,
}

impl Screen {
    pub fn new() -> (Self, Shown) {
        let over = CancellationToken::new();
        let (pictures, seen) = mpsc::channel(4);
        // What does not fit is late anyway.
        let (sounds, heard) = mpsc::channel(10);
        let here = Self {
            pictures,
            sounds,
            over: over.clone(),
        };
        let there = Shown {
            pictures: seen,
            sounds: heard,
            over,
        };
        (here, there)
    }

    /// The person or the system has ended it. From now on, nothing of the other
    /// device is done any more, whatever the network still waits for.
    pub fn end(&self) {
        self.over.cancel();
    }
}

// ─── THE PHONE ───────────────────────────────────────────────────────────────

/// A paired device wants to see and use this phone.
pub struct PhoneRequest {
    pub(super) asked: Asked,
}

impl PhoneRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        self.asked.gone().await;
    }

    pub async fn decline(self) {
        self.asked.decline().await;
    }

    /// This device cannot do that, or not now.
    pub async fn turn_away(self) {
        self.asked.turn_away().await;
    }

    /// A person said yes. Sends what is shown to the other device until one of
    /// them ends it, and tells through `wishes` what comes back. Nothing comes
    /// there any more after this has returned. Cancelling the context stops it.
    /// Never through a relay, whatever the other device says.
    pub async fn accept(
        mut self,
        context: &OperationContext,
        shown: Shown,
        wishes: mpsc::Sender<Wish>,
        status: watch::Receiver<Status>,
    ) -> anyhow::Result<End> {
        self.asked.session.only_direct();
        let session = self.asked.accept().await?;
        let pass = session.pass();
        let connection = session.connection.clone();
        set_live(&connection, PICTURES);
        let Shown {
            pictures,
            sounds,
            over,
        } = shown;
        let (stopped, all_stopped) = (
            context.cancellation_token(),
            session.context.cancellation_token(),
        );
        let interrupted = async {
            tokio::select! {
                biased;
                () = pass.ended() => {
                    let needs = [Need::Permission(Permission::Phone)];
                    match session.devices.admit(session.device.id(), &needs) {
                        Some(_) => End::Stopped,
                        None => End::Revoked,
                    }
                }
                () = stopped.cancelled() => End::Stopped,
                () = all_stopped.cancelled() => End::Stopped,
                () = over.cancelled() => End::Stopped,
                _ = connection.closed() => End::Left,
                () = relayed(&connection) => End::Failed,
            }
        };
        let result = tokio::select! {
            biased;
            end = interrupted => Ok(end),
            () = tokio::time::sleep(LONGEST) => Ok(End::TimeUp),
            end = show(&connection, pictures, sounds, &wishes, status) => end,
        };
        session.end(*result.as_ref().unwrap_or(&End::Failed)).await;
        result
    }
}

async fn show(
    connection: &Connection,
    mut pictures: mpsc::Receiver<Picture>,
    mut sounds: mpsc::Receiver<Vec<u8>>,
    wishes: &mpsc::Sender<Wish>,
    mut status: watch::Receiver<Status>,
) -> anyhow::Result<End> {
    // Not the stream of the questions, so that a yes cannot be saved up for later.
    let opened = timeout(OPENING, connection.accept_bi()).await;
    let (mut send, mut recv) = opened.context("the other device did not begin")??;
    let beginning = timeout(OPENING, wire::recv(&mut recv)).await;
    let beginning = beginning.context("the other device did not begin")??;
    anyhow::ensure!(matches!(beginning, FromCaller::Begin), UNEXPECTED);
    let mut out = connection.open_uni().await?;
    // One of its own, so that no large picture is in the way.
    let mut loud = connection.open_uni().await?;
    loud.set_priority(1)?;

    let telling = async move {
        loop {
            let now = *status.borrow_and_update();
            wire::send(&mut send, &now).await?;
            if status.changed().await.is_err() {
                return std::future::pending::<anyhow::Result<End>>().await;
            }
        }
    };
    let (seen, mut heard) = watch::channel(0);
    let (again, mut wanted) = mpsc::channel(1);
    let hearing = async {
        loop {
            let Ok(next) = hear(&mut recv, &seen, &again).await else {
                return Ok(End::Idle);
            };
            let input = match next? {
                Some(input) => input,
                None => return Ok(End::Left),
            };
            // Whoever does all this has stopped.
            if wishes.send(Wish::Input(input)).await.is_err() {
                return Ok(End::Failed);
            }
        }
    };
    let showing = async {
        let mut pace = Pace::new(Instant::now());
        loop {
            if let Some(bits) = pace.news() {
                let _ = wishes.send(Wish::Bits(bits)).await;
            }
            let wish = tokio::select! {
                biased;
                Ok(()) = heard.changed() => {
                    let count = *heard.borrow_and_update();
                    pace.seen(count, Instant::now())?
                }
                Some(()) = wanted.recv() => pace.lost(),
                next = pictures.recv() => {
                    // Android ended it, or the person there did.
                    let Some(picture) = next else { return Ok(End::Stopped) };
                    let bytes = picture.data.len();
                    match pace.may_send(picture.is_whole, bytes, Instant::now()) {
                        true => {
                            write(&mut out, &picture).await?;
                            None
                        }
                        false => pace.wish(),
                    }
                }
            };
            if let Some(wish) = wish {
                let _ = wishes.send(wish).await;
            }
        }
    };
    let playing = async {
        while let Some(piece) = sounds.recv().await {
            write_sound(&mut loud, &piece).await?;
        }
        // A phone without sound can still be seen.
        std::future::pending::<anyhow::Result<End>>().await
    };
    tokio::select! {
        end = hearing => end,
        end = telling => end,
        end = showing => end,
        end = playing => end,
    }
}

/// The next thing to do there, or nothing once it leaves. The error is that none
/// came for too long.
async fn hear(
    recv: &mut RecvStream,
    seen: &watch::Sender<u64>,
    again: &mpsc::Sender<()>,
) -> Result<anyhow::Result<Option<Input>>, tokio::time::error::Elapsed> {
    let next = async {
        loop {
            match wire::recv(recv).await? {
                FromCaller::Begin => anyhow::bail!(UNEXPECTED),
                FromCaller::Seen { count } => {
                    seen.send_replace(count);
                }
                FromCaller::Whole => {
                    let _ = again.try_send(());
                }
                FromCaller::Act { input } => {
                    anyhow::ensure!(input.is_possible(), UNEXPECTED);
                    return Ok(Some(input));
                }
                FromCaller::Leave => return Ok(None),
            }
        }
    };
    timeout(IDLE, next).await
}

/// How much to send, so that the pictures arrive soon after they were taken.
struct Pace {
    bits: u32,
    /// How many were sent at all.
    count: u64,
    /// Those on their way, and when they left.
    flying: VecDeque<Instant>,
    /// The fastest so far: the way there and back.
    fastest: Duration,
    /// Since when they arrive in time.
    fine: Instant,
    changed: Instant,
    /// Bytes since the last change.
    bytes: usize,
    /// Nothing can be shown before the next whole picture.
    broken: bool,
    /// Somebody heard already that one is needed.
    asked: bool,
    /// The last `bits` that the camera heard of.
    told: u32,
}

impl Pace {
    const LEAST: u32 = 300_000;
    const MOST: u32 = 8_000_000;
    /// More than that between a finger and the picture feels slow.
    const LATE: Duration = Duration::from_millis(150);
    /// Then the next ones are left out.
    const TOO_LATE: Duration = Duration::from_millis(700);

    fn new(now: Instant) -> Self {
        Self {
            bits: 3_000_000,
            count: 0,
            flying: VecDeque::new(),
            fastest: Duration::from_secs(1),
            fine: now,
            changed: now,
            bytes: 0,
            broken: true,
            asked: true,
            told: 0,
        }
    }

    fn may_send(&mut self, is_whole: bool, bytes: usize, now: Instant) -> bool {
        let oldest = self.flying.front().map(|it| now - *it).unwrap_or_default();
        if oldest > self.fastest + Self::TOO_LATE {
            self.broken = true;
            self.asked = false;
            self.slower(now);
            return false;
        }
        if self.broken && !is_whole {
            return false;
        }
        (self.broken, self.asked) = (false, false);
        self.count += 1;
        self.bytes += bytes;
        self.flying.push_back(now);
        true
    }

    /// How many bits to use from now on, if that is new.
    fn news(&mut self) -> Option<u32> {
        let before = std::mem::replace(&mut self.told, self.bits);
        (before != self.bits).then_some(self.bits)
    }

    /// A whole picture, once the way is free again.
    fn wish(&mut self) -> Option<Wish> {
        let ask = self.broken && !self.asked && self.flying.is_empty();
        self.asked |= ask;
        ask.then_some(Wish::Whole)
    }

    fn lost(&mut self) -> Option<Wish> {
        self.broken = true;
        self.asked = true;
        Some(Wish::Whole)
    }

    /// The other side has `count` of them.
    fn seen(&mut self, count: u64, now: Instant) -> anyhow::Result<Option<Wish>> {
        let before = self.count - self.flying.len() as u64;
        anyhow::ensure!((before..=self.count).contains(&count), UNEXPECTED);
        for _ in before..count {
            let Some(sent) = self.flying.pop_front() else {
                break;
            };
            let took = now - sent;
            self.fastest = self.fastest.min(took);
            if took > self.fastest + Self::LATE {
                self.slower(now);
                self.fine = now;
            }
        }
        self.faster(now);
        Ok(self.wish())
    }

    fn slower(&mut self, now: Instant) {
        // What is on its way was made before the last change.
        if now - self.changed < self.fastest + Duration::from_millis(400) {
            return;
        }
        self.bits = (self.bits / 10 * 7).max(Self::LEAST);
        (self.changed, self.bytes) = (now, 0);
    }

    fn faster(&mut self, now: Instant) {
        let time = now - self.changed;
        if now - self.fine < Duration::from_secs(2) || time < Duration::from_secs(2) {
            return;
        }
        // A screen where little moves says nothing about what the way can take.
        let used = self.bytes as f64 * 8.0 / time.as_secs_f64();
        if used > f64::from(self.bits) * 0.6 {
            self.bits = (self.bits / 10 * 12).min(Self::MOST);
        }
        (self.changed, self.bytes) = (now, 0);
    }
}

async fn write(out: &mut SendStream, picture: &Picture) -> anyhow::Result<()> {
    anyhow::ensure!(picture.data.len() <= LARGEST, "this picture is too large");
    out.write_u32(picture.data.len() as u32).await?;
    out.write_u8(picture.is_whole.into()).await?;
    out.write_u16(picture.width).await?;
    out.write_u16(picture.height).await?;
    out.write_all(&picture.data).await?;
    Ok(())
}

async fn read(from: &mut RecvStream) -> anyhow::Result<Picture> {
    let length = from.read_u32().await? as usize;
    let whole = from.read_u8().await?;
    let (width, height) = (from.read_u16().await?, from.read_u16().await?);
    let fits = |it: u16| (1..=WIDEST).contains(&it);
    let fine = length <= LARGEST && whole <= 1 && fits(width) && fits(height);
    anyhow::ensure!(fine, UNEXPECTED);
    let mut data = vec![];
    // Only as much room as really comes.
    from.take(length as u64).read_to_end(&mut data).await?;
    anyhow::ensure!(data.len() == length, "the pictures ended");
    Ok(Picture {
        is_whole: whole == 1,
        width,
        height,
        data,
    })
}

async fn write_sound(out: &mut SendStream, piece: &[u8]) -> anyhow::Result<()> {
    anyhow::ensure!(piece.len() <= LARGEST_SOUND, "this sound is too large");
    out.write_u16(piece.len() as u16).await?;
    out.write_all(piece).await?;
    Ok(())
}

async fn read_sound(from: &mut RecvStream) -> anyhow::Result<Vec<u8>> {
    let length = usize::from(from.read_u16().await?);
    anyhow::ensure!((1..=LARGEST_SOUND).contains(&length), UNEXPECTED);
    let mut piece = vec![0; length];
    from.read_exact(&mut piece).await?;
    Ok(piece)
}

/// Lets so many through in each second.
struct Ration {
    since: Instant,
    left: u32,
}

impl Ration {
    fn take(&mut self, now: Instant) -> bool {
        if now - self.since >= Duration::from_secs(1) {
            (self.since, self.left) = (now, MOST_SOUNDS);
        }
        let fits = self.left > 0;
        self.left = self.left.saturating_sub(1);
        fits
    }
}

// ─── THE COMPUTER ────────────────────────────────────────────────────────────

/// The screen of a phone that said yes.
pub struct FarPhone {
    called: Called,
    context: OperationContext,
}

/// What the person here does with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hand {
    Act(Input),
    /// The decoder lost its way.
    Whole,
}

impl Caller {
    /// Ask a paired phone to show its screen. A person there has to approve it.
    pub async fn phone(&self, name: &str) -> anyhow::Result<FarPhone> {
        let mut called = self.call(name, Request::Phone).await?;
        match called.agreed(&self.context, None).await {
            Ok(()) => Ok(FarPhone {
                called,
                context: self.context.clone(),
            }),
            Err(error) => {
                called.close().await;
                Err(error)
            }
        }
    }
}

impl FarPhone {
    /// Hands over each picture, and does there what comes from `hands`, until that
    /// ends or the other side does. Each picture **has to be shown before `show`
    /// returns**, because that is how the phone learns how much it may send. `play`
    /// gets each 20 ms of sound as Opus, with two channels at 48 kHz, and nothing
    /// while the phone is quiet.
    pub async fn run<F>(
        self,
        mut hands: mpsc::Receiver<Hand>,
        mut show: impl FnMut(Picture) -> F + Send,
        mut play: impl FnMut(Vec<u8>) + Send,
        status: impl Fn(Status) + Send,
    ) -> anyhow::Result<End>
    where
        F: std::future::Future<Output = ()> + Send,
    {
        let Self { called, context } = self;
        let connection = called.connection.clone();
        set_live(&connection, ANSWERS);
        let using = async {
            let (mut send, mut recv) = connection.open_bi().await?;
            wire::send(&mut send, &FromCaller::Begin).await?;
            let (seen, mut shown) = watch::channel(0);
            let doing = async {
                loop {
                    let next = tokio::select! {
                        hand = hands.recv() => match hand {
                            Some(Hand::Act(input)) => FromCaller::Act { input },
                            Some(Hand::Whole) => FromCaller::Whole,
                            None => break,
                        },
                        Ok(()) = shown.changed() => FromCaller::Seen {
                            count: *shown.borrow_and_update(),
                        },
                    };
                    wire::send(&mut send, &next).await?;
                }
                wire::send(&mut send, &FromCaller::Leave).await?;
                send.finish()?;
                let _ = timeout(super::reach::GOODBYE_TIMEOUT, send.stopped()).await;
                anyhow::Ok(End::Left)
            };
            let hearing = async {
                loop {
                    status(wire::recv(&mut recv).await?);
                }
            };
            let showing = async {
                // They arrive in the order in which they were opened.
                let mut pictures = connection.accept_uni().await?;
                let seeing = async {
                    for count in 1.. {
                        show(read(&mut pictures).await?).await;
                        seen.send_replace(count);
                    }
                    anyhow::Ok(End::Left)
                };
                let listening = async {
                    let mut sounds = connection.accept_uni().await?;
                    let mut ration = Ration {
                        since: Instant::now(),
                        left: MOST_SOUNDS,
                    };
                    loop {
                        let piece = read_sound(&mut sounds).await?;
                        if ration.take(Instant::now()) {
                            play(piece);
                        }
                    }
                };
                tokio::select! {
                    end = seeing => end,
                    end = listening => end,
                }
            };
            tokio::select! {
                end = doing => end,
                end = hearing => end,
                end = showing => end,
            }
        };
        let using = context.cancellable(using);
        let result = while_allowed(&called.pass, &connection, using).await;
        let result = result.or_else(|error| End::told_by(&connection).ok_or(error));
        connection.close(End::Left.code(), b"left");
        called.close().await;
        result
    }
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_phone(data: &[u8]) {
    let now = Instant::now();
    let mut pace = Pace::new(now);
    for sent in 0..3 {
        pace.may_send(sent == 0, 1000, now);
    }
    match wire::parse(data) {
        Ok(FromCaller::Act { input }) => drop(input.is_possible()),
        Ok(FromCaller::Seen { count }) => drop(pace.seen(count, now)),
        _ => {}
    }
    let _ = wire::parse::<Status>(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line that takes so many bits in each second, and 40 ms there and back.
    /// Returns what the camera uses in the end, and how late the pictures are then.
    fn on_a_line(line: impl Fn(f64) -> f64, seconds: u32) -> (u32, Duration) {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let (mut free, mut arrivals) = (0.0_f64, VecDeque::<f64>::new());
        let (mut wants_whole, mut count, mut worst) = (true, 0, 0.0_f64);
        let (mut bits, mut shown) = (0, 0);
        for frame in 0..seconds * 30 {
            let now = f64::from(frame) / 30.0;
            let at = start + Duration::from_secs_f64(now);
            while arrivals.front().is_some_and(|it| *it <= now) {
                let arrived = start + Duration::from_secs_f64(arrivals.pop_front().unwrap());
                count += 1;
                let wish = pace.seen(count, arrived).unwrap();
                wants_whole |= wish == Some(Wish::Whole);
            }
            bits = pace.news().unwrap_or(bits);
            let bytes = f64::from(bits) / 8.0 / 30.0 * if wants_whole { 4.0 } else { 1.0 };
            if !pace.may_send(wants_whole, bytes as usize, at) {
                wants_whole |= pace.wish().is_some();
                continue;
            }
            wants_whole = false;
            free = free.max(now) + bytes * 8.0 / line(now);
            arrivals.push_back(free + 0.04);
            if frame > seconds * 15 {
                shown += 1;
                worst = worst.max(free + 0.04 - now);
            }
        }
        assert!(shown > seconds * 13, "only {shown} pictures");
        (bits, Duration::from_secs_f64(worst))
    }

    #[test]
    fn the_pictures_get_as_large_as_the_line_allows() {
        let (bits, late) = on_a_line(|_| 50_000_000.0, 60);
        assert_eq!(bits, Pace::MOST);
        assert!(late < Duration::from_millis(100), "{late:?}");
        for limit in [1_000_000.0, 2_500_000.0, 5_000_000.0] {
            let (bits, late) = on_a_line(|_| limit, 60);
            let part = f64::from(bits) / limit;
            assert!((0.45..1.45).contains(&part), "{bits} of {limit}");
            assert!(late < Duration::from_millis(450), "{late:?} with {limit}");
        }
    }

    #[test]
    fn the_camera_hears_of_every_change() {
        // Two bad seconds, and then a slower line.
        let line = |now: f64| match now {
            0.0..20.0 => 20_000_000.0,
            20.0..22.0 => 400_000.0,
            _ => 1_000_000.0,
        };
        let (bits, late) = on_a_line(line, 180);
        assert!((300_000..1_500_000).contains(&bits), "{bits}");
        assert!(late < Duration::from_millis(700), "{late:?}");
    }

    #[test]
    fn after_a_stop_only_a_whole_picture_goes_on() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut pace = Pace::new(start);
        assert!(!pace.may_send(false, 10, at(0)));
        assert!(pace.may_send(true, 10, at(0)));
        pace.seen(1, at(40)).unwrap();
        assert!(pace.may_send(false, 10, at(50)));
        assert!(!pace.may_send(false, 10, at(900)));
        assert_eq!(pace.wish(), None, "the way is not free");
        assert_eq!(pace.seen(2, at(950)).unwrap(), Some(Wish::Whole));
        assert!(!pace.may_send(false, 10, at(960)));
        assert!(pace.may_send(true, 10, at(970)));
        // More than were sent, or fewer than before
        assert!(pace.seen(4, at(980)).is_err());
        assert!(pace.seen(1, at(980)).is_err());
    }

    #[test]
    fn nobody_can_flood_the_sound() {
        let start = Instant::now();
        let mut ration = Ration {
            since: start,
            left: MOST_SOUNDS,
        };
        let mut heard = |from: u64, count: u64| {
            let at = |it| start + Duration::from_micros(from * 1_000_000 + it * 1_000_000 / count);
            (0..count).filter(|it| ration.take(at(*it))).count()
        };
        assert_eq!(heard(0, 50), 50);
        assert_eq!(heard(1, 5000), MOST_SOUNDS as usize);
        assert_eq!(heard(2, 50), 50);
    }

    #[test]
    fn text_has_an_end_and_no_keys_in_it() {
        let typed = |text: &str| Input::Type { text: text.into() };
        assert!(typed("Grüße 👋").is_possible());
        assert!(!typed("a\nb").is_possible());
        assert!(!typed(&"a".repeat(LONGEST_TEXT + 1)).is_possible());
        for bad in [
            r#"{"say":"act","input":{"do":"touch","phase":"down","x":70000,"y":0}}"#,
            r#"{"say":"act","input":{"do":"key","key":"power"}}"#,
        ] {
            assert!(wire::parse::<FromCaller>(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
