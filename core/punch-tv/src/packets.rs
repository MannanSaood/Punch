//! What goes over UDP: RTP and RTCP, with the additions of Cast.

/// So that a packet fits into one of Ethernet, also with IPv6.
const LONGEST: usize = 1500 - 40 - 8;
const HEADER: usize = 12 + 7;
pub const PAYLOAD: usize = LONGEST - HEADER;
/// So that one also fits into a packet of QUIC, on any way.
pub const FAR_PAYLOAD: usize = 1100 - HEADER;
/// Of a frame, if all of them are missing.
pub const ALL: u16 = 0xffff;

pub struct Part<'a> {
    pub kind: u8,
    pub ssrc: u32,
    pub sequence: u16,
    pub time: u32,
    pub is_key: bool,
    pub frame: i64,
    /// What one has to have seen before this one.
    pub needs: i64,
    pub number: u16,
    pub last: u16,
    pub payload: &'a [u8],
}

impl Part<'_> {
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + self.payload.len());
        let is_last = self.number == self.last;
        out.push(0x80);
        out.push(self.kind | if is_last { 0x80 } else { 0 });
        out.extend(self.sequence.to_be_bytes());
        out.extend(self.time.to_be_bytes());
        out.extend(self.ssrc.to_be_bytes());
        out.push(0x40 | if self.is_key { 0x80 } else { 0 });
        out.push(self.frame as u8);
        out.extend(self.number.to_be_bytes());
        out.extend(self.last.to_be_bytes());
        out.push(self.needs as u8);
        out.extend(self.payload);
        out
    }
}

/// Tells the TV how the time of a stream belongs to that of a clock.
pub fn report(ssrc: u32, clock: u64, time: u32, packets: u32, bytes: u32) -> Vec<u8> {
    let mut out = vec![0x80, 200, 0, 6];
    out.extend(ssrc.to_be_bytes());
    out.extend(clock.to_be_bytes());
    for it in [time, packets, bytes] {
        out.extend(it.to_be_bytes());
    }
    out
}

/// What the TV says about one stream.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Heard {
    /// Everything up to this frame arrived.
    pub until: Option<i64>,
    /// So did these later ones.
    pub also: Vec<i64>,
    /// Frames and packets that did not.
    pub missing: Vec<(i64, u16)>,
    /// It cannot go on without a whole picture.
    pub is_lost: bool,
    /// The middle of the clock in the last report, and how long ago that came, in
    /// 1/65536 seconds.
    pub answers: Option<(u32, u32)>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (it, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*it)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|it| it[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_be_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_be_bytes)
    }
}

/// The latest number with these last 8 bits that is not after `most`.
fn not_after(most: i64, low: u8) -> i64 {
    most - i64::from((most as u8).wrapping_sub(low))
}

/// Nothing if it is no such packet at all. `latest` is the last frame that went out.
pub fn read(mut packet: &[u8], ssrc: u32, theirs: u32, latest: i64) -> Option<Heard> {
    let mut heard = Heard::default();
    while !packet.is_empty() {
        let (head, rest) = packet.split_first_chunk::<4>()?;
        if head[0] >> 5 != 0b100 {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([head[2], head[3]])) * 4;
        let (body, rest) = rest.split_at_checked(length)?;
        packet = rest;
        let (count, mut body) = (head[0] & 0x1f, Reader(body));
        match (head[1], count) {
            (201, _) => {
                let mine = body.u32()? == theirs;
                for _ in 0..count {
                    let about = body.u32()?;
                    body.take::<12>()?;
                    let answers = (body.u32()?, body.u32()?);
                    if mine && about == ssrc && answers.0 != 0 {
                        heard.answers = Some(answers);
                    }
                }
            }
            (206, 1) => {
                let (from, about) = (body.u32()?, body.u32()?);
                heard.is_lost |= (from, about) == (theirs, ssrc);
            }
            (206, 15) => {
                let (from, about) = (body.u32()?, body.u32()?);
                if (from, about) == (theirs, ssrc) {
                    feedback(&mut body, latest, &mut heard)?;
                }
            }
            _ => {}
        }
    }
    Some(heard)
}

fn feedback(body: &mut Reader<'_>, latest: i64, heard: &mut Heard) -> Option<()> {
    if body.take()? != *b"CAST" {
        return None;
    }
    let until = not_after(latest, body.u8()?);
    let losses = body.u8()?;
    let _delay = body.u16()?;
    heard.until = Some(until);
    for _ in 0..losses {
        let frame = until + 1 + i64::from(body.u8()?.wrapping_sub((until + 1) as u8));
        let (packet, more) = (body.u16()?, body.u8()?);
        heard.missing.push((frame, packet));
        if packet != ALL {
            let more = (0..8).filter(|bit| more >> bit & 1 == 1);
            let more = more.filter_map(|bit| packet.checked_add(bit + 1));
            heard.missing.extend(more.map(|packet| (frame, packet)));
        }
    }
    // Older ones do not say which later frames arrived.
    if body.take() != Some(*b"CST2") {
        return Some(());
    }
    let (_count, length) = (body.u8()?, body.u8()?);
    for byte in 0..i64::from(length) {
        let bits = body.u8()?;
        let set = (0..8).filter(|bit| bits >> bit & 1 == 1);
        heard.also.extend(set.map(|bit| until + 2 + byte * 8 + bit));
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_around() {
        assert_eq!(not_after(-1, 255), -1);
        assert_eq!(not_after(0, 255), -1);
        assert_eq!(not_after(300, 44), 300);
        assert_eq!(not_after(300, 45), 45);
    }

    #[test]
    fn what_the_tv_says() {
        let mut body = Vec::new();
        body.extend(7u32.to_be_bytes());
        body.extend(9u32.to_be_bytes());
        body.extend(b"CAST");
        // Until 254, and two losses
        body.extend([254, 2, 1, 144]);
        body.extend([255, 0, 3, 0b101]);
        body.extend([1, 255, 255, 0]);
        body.extend(b"CST2");
        body.extend([0, 2, 0b10, 0b1]);
        let mut packet = vec![0x8f, 206, 0, (body.len() / 4) as u8];
        packet.extend(&body);
        let heard = read(&packet, 9, 7, 260).unwrap();
        assert_eq!(heard.until, Some(254));
        assert_eq!(heard.missing, [(255, 3), (255, 4), (255, 6), (257, ALL)]);
        assert_eq!(heard.also, [257, 264]);
        // For another stream
        assert_eq!(read(&packet, 8, 7, 260).unwrap(), Heard::default());
        for end in 1..packet.len() {
            assert!(read(&packet[..end], 9, 7, 260).is_none(), "{end}");
        }
        for at in 0..packet.len() {
            let mut odd = packet.clone();
            odd[at] ^= 0xff;
            let _ = read(&odd, 9, 7, 260);
        }
    }
}
