//! One stream to the TV, either pictures or sound: encrypts its frames, cuts them
//! into packets, and sends again what did not arrive. It neither waits nor sends
//! by itself, so that it can be tested without a network.

use crate::packets::{self, Part, ALL, FAR_PAYLOAD, PAYLOAD};
use aes::Aes128;
use ctr::cipher::{KeyIvInit, StreamCipher};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// What is different if the TV is in another network.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    /// Until a picture is shown there. What is lost on the way has that long to be
    /// sent again.
    pub delay: Duration,
    /// Bytes of a picture in one packet.
    payload: usize,
    /// Bits a second to start with.
    bits: u32,
    /// There and back, as long as nobody knows.
    guess: Duration,
    /// What is sent again goes out twice, that long apart. Otherwise each loss of
    /// it costs another way there and back.
    twice: Option<Duration>,
    /// How much faster than usual a large picture may go out.
    haste: Option<u32>,
}

/// How many packets go out in a second. That is 46 Mbit/s, so that a large picture
/// does not fill the Wi-Fi all at once.
const PACKETS: f64 = 4000.0;

pub const NEAR: Way = Way {
    delay: Duration::from_millis(400),
    payload: PAYLOAD,
    bits: 5_000_000,
    guess: Duration::from_millis(30),
    twice: None,
    haste: None,
};
/// Through the internet, and often through two Wi-Fis.
pub const FAR: Way = Way {
    delay: Duration::from_millis(800),
    payload: FAR_PAYLOAD,
    bits: 2_000_000,
    guess: Duration::from_millis(200),
    twice: Some(Duration::from_millis(15)),
    // Somewhere on the way there is a line that takes much less than a Wi-Fi, and
    // throws away what comes all at once.
    haste: Some(3),
};

/// The TV only says the last 8 bits of a number.
const MOST: usize = 120;
const MAX_PACKETS: usize = 10_000;

pub struct Secret {
    pub key: [u8; 16],
    pub mask: [u8; 16],
}

struct Frame {
    number: i64,
    is_key: bool,
    time: u32,
    data: Vec<u8>,
    /// When each packet went out.
    sent: Vec<Option<Instant>>,
    /// Which ones are still to send.
    waits: Vec<bool>,
    since: Instant,
    /// Something of it went out twice, so nobody knows which one arrived.
    is_repeated: bool,
}

/// What a second shows about the way to the TV.
struct Look {
    began: Instant,
    /// Until the TV said that it has a picture of which nothing was missing.
    least: Option<Duration>,
    sent: u32,
    missing: u32,
    /// Many were missing in the second before.
    was_many: bool,
    /// The least of any second. It grows a little, because a way can change.
    fastest: Duration,
}

pub struct Stream {
    pub ssrc: u32,
    theirs: u32,
    kind: u8,
    /// Steps of the time in a second.
    pub rate: u32,
    secret: Secret,
    way: Way,
    sequence: u16,
    /// The last frame that was added.
    latest: i64,
    /// Everything up to this one arrived.
    until: i64,
    /// The last one of which the TV knows something.
    known: i64,
    pending: VecDeque<Frame>,
    /// Packets that go out once more: the frame, the number, and when.
    copies: VecDeque<(i64, usize, Instant)>,
    /// When the latest one was taken, in both times.
    mark: Option<(Instant, u32)>,
    packets: u32,
    bytes: u32,
    round_trip: Duration,
    look: Look,
    /// Nothing helps but a whole picture.
    needs_key: bool,
    /// Packets that were sent again.
    pub again: u64,
}

impl Stream {
    pub fn new(ssrc: u32, theirs: u32, kind: u8, rate: u32, secret: Secret, way: Way) -> Self {
        Self {
            ssrc,
            theirs,
            kind,
            rate,
            secret,
            way,
            sequence: rand::random(),
            latest: -1,
            until: -1,
            known: -1,
            pending: VecDeque::new(),
            copies: VecDeque::new(),
            mark: None,
            packets: 0,
            bytes: 0,
            round_trip: Duration::ZERO,
            look: Look {
                began: Instant::now(),
                least: None,
                sent: 0,
                missing: 0,
                was_many: false,
                fastest: Duration::MAX,
            },
            needs_key: true,
            again: 0,
        }
    }

    /// In a second, if the pictures have that many bits.
    pub fn most_packets(&self, bits: u32) -> f64 {
        let packet = self.way.payload as f64 * 8.0;
        let haste = self.way.haste.map(|it| f64::from(bits) * f64::from(it));
        haste.map_or(PACKETS, |it| (it / packet).min(PACKETS))
    }

    pub fn has_begun(&self) -> bool {
        self.mark.is_some()
    }

    /// The TV has at least one.
    pub fn has_arrived(&self) -> bool {
        self.until >= 0
    }

    pub fn needs_key(&self) -> bool {
        self.needs_key
    }

    /// For how long the oldest one is on its way.
    pub fn behind(&self, now: Instant) -> Duration {
        let first = self.pending.front();
        first.map_or(Duration::ZERO, |it| now.saturating_duration_since(it.since))
    }

    /// Whether there is so much on the way that more would only come late.
    pub fn is_stuck(&self, now: Instant) -> bool {
        self.cannot_leave(now) || self.behind(now) > self.way.delay * 2 / 3
    }

    /// A part of a picture waits for a long time to go out at all.
    fn cannot_leave(&self, now: Instant) -> bool {
        let first = self.pending.iter().find(|it| it.sent.contains(&None));
        // A whole picture takes a while if it must not go out in haste.
        let usual = self.way.delay / if self.way.haste.is_some() { 2 } else { 4 };
        first.is_some_and(|it| now.saturating_duration_since(it.since) > usual)
    }

    /// Whether the way takes less than what goes out. A single packet that is
    /// missing says nothing, because on Wi-Fi and far away some always are. But
    /// if many are, or all take longer than before, a line is full.
    pub fn is_full(&mut self, now: Instant) -> bool {
        let stuck = self.cannot_leave(now) || self.behind(now) > self.way.delay;
        let look = &mut self.look;
        if now.saturating_duration_since(look.began) < Duration::from_secs(1) {
            return stuck;
        }
        // They get lost in bursts, so one such second can be bad luck.
        let more_than = |part: u32| look.missing > 3 && look.missing * part > look.sent;
        let many = more_than(4) || more_than(10) && look.was_many;
        look.was_many = more_than(10);
        let slow = look.least.is_some_and(|least| {
            let waits = least.saturating_sub(look.fastest) > self.way.delay / 6;
            look.fastest = (look.fastest.saturating_add(Duration::from_millis(2))).min(least);
            self.round_trip = least;
            waits
        });
        (look.began, look.least, look.sent, look.missing) = (now, None, 0, 0);
        many || slow || stuck
    }

    /// The TV has these.
    fn arrived(&mut self, which: impl Fn(&Frame) -> bool, now: Instant) {
        let mut all = self.pending.iter().filter(|it| which(it)).peekable();
        // If one had to be repeated, the others only waited for it.
        let sent = all.peek().and_then(|it| *it.sent.last()?);
        let sent = all.try_fold(sent, |_, it| (!it.is_repeated).then(|| *it.sent.last()?));
        if let Some(sent) = sent.flatten() {
            self.took(now.saturating_duration_since(sent));
        }
        self.pending.retain(|it| !which(it));
    }

    /// Something went there and back in this time. Most of it waits for others
    /// on top of that, so the least counts.
    fn took(&mut self, took: Duration) {
        self.look.least = Some(self.look.least.map_or(took, |it| it.min(took)));
        if self.round_trip.is_zero() || took < self.round_trip {
            self.round_trip = took;
        }
    }

    /// Nothing happens if it would come too late, or needs something that is lost.
    pub fn add(
        &mut self,
        mut data: Vec<u8>,
        is_key: bool,
        time: u32,
        taken: Instant,
        now: Instant,
    ) {
        let count = data.len().div_ceil(self.way.payload).max(1);
        let late = self.behind(now) > self.way.delay * 2 && !is_key;
        if self.pending.len() >= MOST || count > MAX_PACKETS || late {
            self.needs_key = true;
            return;
        }
        if self.needs_key && !is_key {
            return;
        }
        // It may only go up.
        let time = match self.mark {
            Some((_, before)) if (time.wrapping_sub(before) as i32) <= 0 => before.wrapping_add(1),
            _ => time,
        };
        self.needs_key = false;
        self.latest += 1;
        self.encrypt(self.latest, &mut data);
        self.mark = Some((taken, time));
        self.pending.push_back(Frame {
            number: self.latest,
            is_key,
            time,
            data,
            sent: vec![None; count],
            waits: vec![true; count],
            since: now,
            is_repeated: false,
        });
    }

    fn encrypt(&self, frame: i64, data: &mut [u8]) {
        let mut start = self.secret.mask;
        for (at, byte) in start[8..12].iter_mut().zip((frame as u32).to_be_bytes()) {
            *at ^= byte;
        }
        ctr::Ctr128BE::<Aes128>::new(&self.secret.key.into(), &start.into()).apply_keystream(data);
    }

    /// The next packet to send, if there is any.
    pub fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        while self.copies.front().is_some_and(|it| it.2 <= now) {
            let Some((frame, number, _)) = self.copies.pop_front() else {
                break;
            };
            if let Some(at) = self.pending.iter().position(|it| it.number == frame) {
                return Some(self.packet(at, number));
            }
        }
        let waiting = self.pending.iter().position(|it| it.waits.contains(&true));
        let at = match waiting {
            Some(at) => at,
            None => self.silent(now)?,
        };
        let frame = &mut self.pending[at];
        // If all went out and the TV says nothing, the last packet tells it what
        // it is missing.
        let number = frame
            .waits
            .iter()
            .position(|it| *it)
            .unwrap_or(frame.sent.len() - 1);
        frame.waits[number] = false;
        if frame.sent[number].replace(now).is_some() {
            self.again += 1;
            frame.is_repeated = true;
            if let Some(after) = self.way.twice {
                self.copies.push_back((frame.number, number, now + after));
            }
        } else {
            self.look.sent += 1;
        }
        Some(self.packet(at, number))
    }

    fn packet(&mut self, at: usize, number: usize) -> Vec<u8> {
        let frame = &self.pending[at];
        let from = number * self.way.payload;
        let until = frame.data.len().min(from + self.way.payload);
        let packet = Part {
            kind: self.kind,
            ssrc: self.ssrc,
            sequence: self.sequence,
            time: frame.time,
            is_key: frame.is_key,
            frame: frame.number,
            needs: if frame.is_key {
                frame.number
            } else {
                frame.number - 1
            },
            number: number as u16,
            last: (frame.sent.len() - 1) as u16,
            payload: &frame.data[from..until],
        };
        let packet = packet.write();
        self.sequence = self.sequence.wrapping_add(1);
        self.packets = self.packets.wrapping_add(1);
        self.bytes = self.bytes.wrapping_add((packet.len() - 12) as u32);
        packet
    }

    fn silent(&self, now: Instant) -> Option<usize> {
        let last = self.pending.back()?;
        if self.known >= last.number {
            return None;
        }
        let pause = (self.way.delay / 20).max(self.round_trip * 2);
        let sent = (*last.sent.last()?)?;
        (now >= sent + pause).then(|| self.pending.len() - 1)
    }

    /// How the time of this stream belongs to the clock. Once something was added.
    pub fn report(&self, now: Instant, clock: u64) -> Option<Vec<u8>> {
        let (taken, time) = self.mark?;
        let since = now.saturating_duration_since(taken).as_micros() as u64;
        let since = (since * u64::from(self.rate) / 1_000_000) as u32;
        let time = time.wrapping_add(since);
        Some(packets::report(
            self.ssrc,
            clock,
            time,
            self.packets,
            self.bytes,
        ))
    }

    /// What came from the TV. `clock` is the time of arrival. Whether it was about
    /// this stream.
    pub fn hear(&mut self, packet: &[u8], now: Instant, clock: u64) -> bool {
        let Some(heard) = packets::read(packet, self.ssrc, self.theirs, self.latest) else {
            return false;
        };
        if let Some((report, held)) = heard.answers {
            let took = ((clock >> 16) as u32)
                .wrapping_sub(report)
                .wrapping_sub(held);
            // A clock that was set says nothing.
            let took = Duration::from_secs_f64(f64::from(took) / 65536.0);
            if took < Duration::from_secs(5) {
                self.took(took);
            }
        }
        let about = heard.until.is_some() || heard.is_lost || heard.answers.is_some();
        if let Some(until) = heard.until.filter(|it| *it > self.until) {
            self.until = until;
            self.arrived(|it| it.number <= until, now);
        }
        self.known = self.known.max(self.until);
        if heard.also.iter().all(|it| *it <= self.latest) {
            self.arrived(|it| heard.also.contains(&it.number), now);
            self.known = self.known.max(heard.also.last().copied().unwrap_or(-1));
        }
        // Until something arrived, nobody knows how long that takes.
        let usual = match self.round_trip {
            Duration::ZERO => self.way.guess,
            // Some take longer than the fastest, and overtake each other.
            took => (took + took / 4 + self.way.delay / 40).min(self.way.delay / 2),
        };
        for (number, packet) in heard.missing {
            let Some(frame) = self.pending.iter_mut().find(|it| it.number == number) else {
                continue;
            };
            self.known = self.known.max(number);
            let all = 0..frame.sent.len();
            let which = match packet {
                ALL => all,
                one => usize::from(one)..usize::from(one).saturating_add(1).min(all.end),
            };
            for at in which {
                // What just went out may still arrive.
                let recent = |it: Instant| now.saturating_duration_since(it) < usual;
                if frame.sent[at].is_some_and(|it| !recent(it)) && !frame.waits[at] {
                    frame.waits[at] = true;
                    self.look.missing += u32::from(!self.round_trip.is_zero());
                }
            }
        }
        let key_comes = self.pending.iter().any(|it| it.is_key);
        self.needs_key |= heard.is_lost && !key_comes;
        about
    }
}

/// How many bits a second the pictures may have. It goes down at once if they
/// arrive late, and slowly up again.
pub struct Pace {
    now: u32,
    most: u32,
    changed: Instant,
    /// It was too much once.
    knows: bool,
}

const LEAST: u32 = 500_000;

impl Pace {
    pub fn new(most: u32, way: Way, now: Instant) -> Self {
        let most = most.clamp(LEAST, 12_000_000);
        Self {
            now: most.min(way.bits),
            most,
            changed: now,
            knows: false,
        }
    }

    pub fn bits(&self) -> u32 {
        self.now
    }

    pub fn update(&mut self, is_full: bool, now: Instant) {
        let since = now.saturating_duration_since(self.changed);
        let pause = Duration::from_secs(if self.knows { 2 } else { 1 });
        if is_full && since >= Duration::from_millis(500) {
            self.now = (self.now / 4 * 3).max(LEAST);
            self.knows = true;
        } else if !is_full && since >= pause {
            self.now = (self.now / 20 * 21).min(self.most);
        } else {
            return;
        }
        self.changed = now;
    }
}
