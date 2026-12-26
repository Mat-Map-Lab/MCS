//! Video sent straight to a UDP port of this PC (RTP, H.264 or H.265), as companion computers and
//! some digital links do: no connection, no login, nothing to ask. MCS only listens, so the network
//! gate has no part in it.
//!
//! The codec is found out from the packets (their payload type is up to the sender). Frames go to
//! the app in Annex B form, the parameter sets in front of each key frame, so that no avcC or
//! hvcC has to be built ([`VideoConfig::description`] stays empty).
//!
//! RTP: RFC 3550. H.264 in it: RFC 6184. H.265 in it: RFC 7798. The codec names: RFC 6381 and
//! ISO/IEC 14496-15, annex E.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::Instant;

use crate::session::Session;
use crate::{VideoConfig, VideoEnd};

/// Nothing at all arrives.
const START: Duration = Duration::from_secs(10);
/// Video arrives, but nothing it can start with (key frames can be many seconds apart).
const KEY_FRAME: Duration = Duration::from_secs(30);
/// No video for this long: the stream is lost.
const SILENCE: Duration = Duration::from_secs(8);
/// Another sender takes over when the one shown has been silent this long.
const TAKE_OVER: Duration = Duration::from_secs(1);
/// A packet that is missing is waited for until this many came after it, or this long.
const MAX_HELD: usize = 16;
const MAX_WAIT: Duration = Duration::from_millis(50);
/// A key frame arrives as a burst: Windows' own buffer (64 kB) can be too small for it.
const RECEIVE_BUFFER: usize = 4 << 20;
/// Larger than any picture: what arrives isn't video.
const MAX_FRAME: usize = 16 << 20;
/// All parameter sets together, which go in front of a frame. Real ones are a few hundred bytes.
const MAX_SETS: usize = 64 << 10;
/// Packets that aren't RTP, before anything that is, until the user is told.
const NOT_RTP: u32 = 20;

/// `local`: only what this PC sends.
pub(crate) fn run(session: &Session, port: u16, local: bool) -> Result<(), VideoEnd> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| VideoEnd::lost(e.to_string()))?;
    runtime.block_on(async {
        tokio::select! {
            r = async { receive(session, listen(port, local).await?).await } => r,
            () = session.stopped() => Ok(()),
        }
    })
}

/// The port, on every network of this PC (or, `local`, on none). Tried again for a second: a panel that just closed the
/// same stream may still hold it.
async fn listen(port: u16, local: bool) -> Result<UdpSocket, VideoEnd> {
    let at = if local { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
    let mut tries = 0;
    loop {
        match bind(SocketAddr::new(IpAddr::V4(at), port)) {
            Ok(s) => return Ok(s),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && tries >= 10 => {
                return Err(VideoEnd::lost(format!("Another program on this PC uses UDP port {port}.")));
            }
            Err(e) if tries >= 10 => return Err(VideoEnd::lost(format!("UDP port {port} can't be opened: {e}"))),
            Err(_) => tries += 1,
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn bind(at: SocketAddr) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = s.set_recv_buffer_size(RECEIVE_BUFFER); // smaller: only more frames lost
    s.set_nonblocking(true)?;
    s.bind(&at.into())?;
    UdpSocket::from_std(s.into())
}

async fn receive(session: &Session, socket: UdpSocket) -> Result<(), VideoEnd> {
    let opened = Instant::now();
    let port = socket.local_addr().map(|a| a.port()).unwrap_or_default();
    let mut buf = vec![0; 1 << 16];
    let mut other = 0; // packets that aren't RTP
    let mut any_rtp = false;
    let mut shown: Option<Sender> = None;
    let mut last_frame: Option<Instant> = None;
    loop {
        let until = match last_frame {
            Some(at) => at + SILENCE,
            None if any_rtp => opened + KEY_FRAME,
            None => opened + START,
        };
        // Packets held for a missing one don't wait for the next to arrive.
        let due = shown.as_ref().and_then(|s| held_until(s.order.deadline()?, until));
        let got = tokio::time::timeout_at(due.unwrap_or(until), socket.recv_from(&mut buf)).await;
        if let (Err(_), Some(_), Some(sender)) = (&got, due, &mut shown) {
            let now = Instant::now();
            let packets = sender.order.due(now);
            if !sender.show(packets, session, &mut last_frame, now) {
                return Ok(());
            }
            continue;
        }
        let Ok(got) = got else {
            return Err(VideoEnd::lost(if last_frame.is_some() {
                "The video stopped arriving.".to_string()
            } else if any_rtp {
                "Packets arrive, but no H.264 or H.265 key frame. Set the sender to repeat them (GStreamer: config-interval=1).".to_string()
            } else {
                format!("Nothing arrives on UDP port {port}. Check the sender's address for this PC, and the firewall.")
            }));
        };
        // One packet that can't be read (too large, or a stray ICMP answer) is one lost.
        let Ok((len, from)) = got else { continue };
        let now = Instant::now();
        let datagram = buf.get(..len).unwrap_or_default();
        let Some(packet) = Packet::parse(datagram) else {
            other += 1;
            if !any_rtp && other >= NOT_RTP {
                return Err(VideoEnd::unsupported(if datagram.first() == Some(&0x47) {
                    "The sender sends MPEG-TS. Set it to send RTP."
                } else {
                    "What arrives on this port isn't RTP video."
                }));
            }
            continue;
        };
        any_rtp = true;
        let id = (from, packet.ssrc);
        let current = shown.as_ref().is_some_and(|s| s.id == id);
        if !current {
            if shown.as_ref().is_some_and(|s| now - s.heard < TAKE_OVER) {
                continue;
            }
            // Only what is surely video: sound can come to the same port.
            let Some(codec) = Codec::of(packet.payload) else { continue };
            shown = Some(Sender {
                id,
                heard: now,
                order: Order::default(),
                video: Unpacker::new(codec),
            });
        }
        let Some(sender) = &mut shown else { continue };
        sender.heard = now;
        let packets = sender.order.push(packet.owned(), now);
        if !sender.show(packets, session, &mut last_frame, now) {
            return Ok(());
        }
    }
}

/// When the held packets are due, unless the stream is given up first (`until`). One that came just
/// before that still gets its time: it can complete a frame. Later ones don't put it off further.
fn held_until(due: Instant, until: Instant) -> Option<Instant> {
    (due <= until + MAX_WAIT).then_some(due)
}

struct Sender {
    id: (SocketAddr, u32),
    heard: Instant,
    order: Order,
    video: Unpacker,
}

impl Sender {
    /// Pass on what these packets complete. False: nobody wants more.
    fn show(&mut self, packets: Vec<Due>, session: &Session, last_frame: &mut Option<Instant>, now: Instant) -> bool {
        for (lost, p) in packets {
            self.video.push(&p, lost);
        }
        for out in self.video.done.drain(..) {
            match out {
                Out::Config(c) => session.config(&c),
                // Nothing can be shown before the first key frame.
                Out::Frame { key, .. } if last_frame.is_none() && !key => {}
                Out::Frame { key, time_us, data } => {
                    *last_frame = Some(now);
                    if !session.frame(key, false, time_us, data) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

struct Packet<P> {
    marker: bool,
    seq: u16,
    time: u32,
    ssrc: u32,
    payload: P,
}

impl<'a> Packet<&'a [u8]> {
    /// None: not RTP (RTCP can come to the same port).
    fn parse(b: &'a [u8]) -> Option<Self> {
        let head = b.first_chunk::<12>()?;
        if head[0] >> 6 != 2 || (192..=223).contains(&head[1]) {
            return None;
        }
        let mut at = 12 + 4 * usize::from(head[0] & 0x0f);
        if head[0] & 0x10 != 0 {
            let words = u16::from_be_bytes(b.get(at + 2..at + 4)?.try_into().ok()?);
            at += 4 + 4 * usize::from(words);
        }
        let padding = if head[0] & 0x20 != 0 { usize::from(*b.last()?) } else { 0 };
        Some(Packet {
            marker: head[1] & 0x80 != 0,
            seq: u16::from_be_bytes([head[2], head[3]]),
            time: u32::from_be_bytes([head[4], head[5], head[6], head[7]]),
            ssrc: u32::from_be_bytes([head[8], head[9], head[10], head[11]]),
            payload: b.get(at..b.len().checked_sub(padding)?)?,
        })
    }

    fn owned(&self) -> Packet<Vec<u8>> {
        Packet {
            marker: self.marker,
            seq: self.seq,
            time: self.time,
            ssrc: self.ssrc,
            payload: self.payload.to_vec(),
        }
    }
}

/// A packet whose turn it is, and whether some before it were lost.
type Due = (bool, Packet<Vec<u8>>);

/// Puts packets back in order.
#[derive(Default)]
struct Order {
    next: Option<u16>,
    /// Came before one that is missing.
    held: Vec<(Packet<Vec<u8>>, Instant)>,
}

impl Order {
    fn push(&mut self, p: Packet<Vec<u8>>, now: Instant) -> Vec<Due> {
        let next = *self.next.get_or_insert(p.seq);
        let ahead = p.seq.wrapping_sub(next) as i16;
        if ahead < -1000 {
            // Not late: the sender began again.
            self.held.clear();
            self.next = Some(p.seq);
        } else if ahead < 0 || self.held.iter().any(|(h, _)| h.seq == p.seq) {
            return Vec::new(); // late, or twice
        }
        self.held.push((p, now));
        self.due(now)
    }

    /// When the packets held now are waited for no longer.
    fn deadline(&self) -> Option<Instant> {
        self.held.iter().map(|(_, at)| *at + MAX_WAIT).min()
    }

    fn due(&mut self, now: Instant) -> Vec<Due> {
        let mut due = Vec::new();
        while let Some(next) = self.next {
            let seqs = self.held.iter().map(|(p, _)| p.seq).enumerate();
            let Some((i, seq)) = seqs.min_by_key(|(_, seq)| seq.wrapping_sub(next)) else {
                break;
            };
            let lost = seq != next;
            if lost && self.held.len() < MAX_HELD && self.deadline().is_some_and(|d| now < d) {
                break;
            }
            let (p, _) = self.held.swap_remove(i);
            self.next = Some(p.seq.wrapping_add(1));
            due.push((lost, p));
        }
        due
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Codec {
    H264,
    H265,
}

/// What a unit (NAL unit) is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    /// The first of the parameter sets: a new group of them begins.
    FirstSet,
    Set,
    KeySlice,
    Slice,
    Delimiter,
    Other,
}

impl Codec {
    /// The codec of a packet that carries parameter sets; they can't be taken for the other's.
    fn of(payload: &[u8]) -> Option<Codec> {
        [Codec::H264, Codec::H265].into_iter().find(|c| {
            let set = |unit: &[u8]| match c {
                Codec::H264 => matches!(unit, [head, _, _, _, _, ..] if head & 0x9f == 7),
                Codec::H265 => matches!(unit, [0x40 | 0x42, 1, _, _, _, ..]),
            };
            match c.kind(payload) {
                Some(kind) if kind == c.group() => c.grouped(payload).any(set),
                Some(_) => set(payload),
                None => false,
            }
        })
    }

    fn header(self) -> usize {
        match self {
            Codec::H264 => 1,
            Codec::H265 => 2,
        }
    }

    fn kind(self, unit: &[u8]) -> Option<u8> {
        match (self, unit) {
            (Codec::H264, [head, _, ..]) => Some(head & 0x1f),
            (Codec::H265, [head, _, _, ..]) => Some((head >> 1) & 0x3f),
            _ => None,
        }
    }

    /// The packet types that carry several units, and a part of one.
    fn group(self) -> u8 {
        match self {
            Codec::H264 => 24,
            Codec::H265 => 48,
        }
    }
    fn part(self) -> u8 {
        match self {
            Codec::H264 => 28,
            Codec::H265 => 49,
        }
    }

    /// The units of a group packet; ends at one that is cut off.
    fn grouped(self, payload: &[u8]) -> impl Iterator<Item = &[u8]> {
        let mut rest = payload.get(self.header()..).unwrap_or_default();
        std::iter::from_fn(move || {
            let (len, after) = rest.split_first_chunk::<2>()?;
            let (unit, after) = after.split_at_checked(usize::from(u16::from_be_bytes(*len)))?;
            rest = after;
            Some(unit)
        })
    }

    fn unit(self, kind: u8) -> Unit {
        match (self, kind) {
            (Codec::H264, 7) | (Codec::H265, 32) => Unit::FirstSet,
            (Codec::H264, 8 | 13 | 15) | (Codec::H265, 33 | 34) => Unit::Set,
            (Codec::H264, 5) | (Codec::H265, 16..=21) => Unit::KeySlice,
            (Codec::H264, 1..=4) | (Codec::H265, 0..=9) => Unit::Slice,
            (Codec::H264, 9) | (Codec::H265, 35) => Unit::Delimiter,
            _ => Unit::Other,
        }
    }

    /// WebCodecs' name for what this sequence parameter set describes; None: it isn't one.
    fn name(self, unit: &[u8]) -> Option<String> {
        match (self, self.kind(unit)?) {
            (Codec::H264, 7) => {
                let [_, profile, limits, level, ..] = *unit else { return None };
                Some(format!("avc1.{profile:02x}{limits:02x}{level:02x}"))
            }
            (Codec::H265, 33) => {
                let raw = unescaped(unit.get(3..)?, 12);
                let (general, rest) = raw.split_first()?;
                let (compatible, rest) = rest.split_first_chunk::<4>()?;
                let (limits, rest) = rest.split_first_chunk::<6>()?;
                let level = rest.first()?;
                let space = match general >> 6 {
                    0 => "",
                    1 => "A",
                    2 => "B",
                    _ => "C",
                };
                let tier = if general & 0x20 != 0 { 'H' } else { 'L' };
                let profile = general & 0x1f;
                let compatible = u32::from_be_bytes(*compatible).reverse_bits();
                let mut name = format!("hev1.{space}{profile}.{compatible:X}.{tier}{level}");
                let used = limits.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
                for b in limits.iter().take(used) {
                    name.push_str(&format!(".{b:X}"));
                }
                Some(name)
            }
            _ => None,
        }
    }
}

/// The first `n` bytes without the 3 put after two zeros (so that no start code appears by chance).
fn unescaped(b: &[u8], n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n);
    let mut zeros = 0;
    for &x in b {
        if out.len() == n {
            break;
        }
        if zeros >= 2 && x == 3 {
            zeros = 0;
            continue;
        }
        zeros = if x == 0 { zeros + 1 } else { 0 };
        out.push(x);
    }
    out
}

const START_CODE: [u8; 4] = [0, 0, 0, 1];

#[derive(Debug, PartialEq)]
enum Out {
    Config(VideoConfig),
    Frame { key: bool, time_us: f64, data: Vec<u8> },
}

/// Puts the frames together. One with a part missing is dropped; the ones after it are not, as
/// waiting for the next key frame can take many seconds.
struct Unpacker {
    codec: Codec,
    name: String,
    /// The parameter sets (at most [`MAX_SETS`], with their start codes), in front of the next key
    /// frame, or of any frame when `new_sets`.
    sets: Vec<Vec<u8>>,
    new_sets: bool,
    /// The frame being put together.
    frame: Vec<u8>,
    time: Option<u32>,
    has_slice: bool,
    key: bool,
    broken: bool,
    /// A unit sent in parts: its bytes so far.
    part: Option<Vec<u8>>,
    /// Packets were lost, and the next frame's beginning may have been among them.
    beginning_lost: bool,
    /// The time so far, and where the sender's clock stood then.
    clock: Option<(i64, u32)>,
    done: Vec<Out>,
}

impl Unpacker {
    fn new(codec: Codec) -> Self {
        Unpacker {
            codec,
            name: String::new(),
            sets: Vec::new(),
            new_sets: false,
            frame: Vec::new(),
            time: None,
            has_slice: false,
            key: false,
            broken: false,
            part: None,
            beginning_lost: false,
            clock: None,
            done: Vec::new(),
        }
    }

    fn push(&mut self, p: &Packet<Vec<u8>>, lost: bool) {
        if lost {
            self.broken = true;
            self.part = None;
        }
        if self.time.is_some_and(|t| t != p.time) {
            self.finish();
        }
        if lost && self.time.is_none() {
            self.broken = false;
            self.beginning_lost = true;
        }
        self.time = Some(p.time);
        let payload = &p.payload[..];
        let codec = self.codec;
        match codec.kind(payload) {
            Some(kind) if kind == codec.group() => {
                for unit in codec.grouped(payload) {
                    self.unit(unit);
                }
            }
            Some(kind) if kind == codec.part() => self.part(payload),
            Some(_) => self.unit(payload),
            None => {}
        }
        if p.marker {
            self.finish();
        }
    }

    fn part(&mut self, payload: &[u8]) {
        let at = self.codec.header();
        let Some((&head, data)) = payload.get(at..).and_then(<[u8]>::split_first) else {
            return;
        };
        if head & 0x80 != 0 {
            self.part = match (self.codec, payload) {
                (Codec::H264, [first, ..]) => Some(vec![first & 0xe0 | head & 0x1f]),
                (Codec::H265, [first, second, ..]) => Some(vec![first & 0x81 | (head & 0x3f) << 1, *second]),
                _ => None,
            };
        }
        let Some(unit) = &mut self.part else {
            self.broken = true; // its beginning is missing
            return;
        };
        unit.extend_from_slice(data);
        if unit.len() > MAX_FRAME {
            self.part = None;
            self.broken = true;
        } else if head & 0x40 != 0 {
            let unit = std::mem::take(unit);
            self.part = None;
            self.unit(&unit);
        }
    }

    fn unit(&mut self, unit: &[u8]) {
        let Some(kind) = self.codec.kind(unit) else { return };
        let what = self.codec.unit(kind);
        match what {
            Unit::FirstSet | Unit::Set => {
                self.beginning_lost = false;
                let size = START_CODE.len() + unit.len();
                if size > MAX_SETS {
                    self.broken = true;
                    return;
                }
                if let Some(name) = self.codec.name(unit)
                    && name != self.name
                {
                    self.name = name.clone();
                    self.done.push(Out::Config(VideoConfig {
                        codec: name,
                        description: Vec::new(),
                    }));
                }
                if self.sets.iter().any(|s| s == unit) {
                    return;
                }
                // A changed first set replaces them all: the others follow it.
                let held: usize = self.sets.iter().map(|s| START_CODE.len() + s.len()).sum();
                if what == Unit::FirstSet || self.sets.len() >= 16 || held + size > MAX_SETS {
                    self.sets.clear();
                }
                self.sets.push(unit.to_vec());
                self.new_sets = true;
            }
            // It would have to come before the parameter sets; no decoder needs it.
            Unit::Delimiter => self.beginning_lost = false,
            Unit::KeySlice | Unit::Slice => {
                // The first bit of a slice says whether it is a picture's first (H.264: its first
                // macroblock is number 0, written as a single 1).
                if self.beginning_lost && !self.has_slice && unit.get(self.codec.header()).is_some_and(|b| b & 0x80 == 0) {
                    self.broken = true;
                }
                self.beginning_lost = false;
                self.has_slice = true;
                self.key |= what == Unit::KeySlice;
                self.append(unit);
            }
            Unit::Other => self.append(unit),
        }
    }

    fn append(&mut self, unit: &[u8]) {
        // With the parameter sets that `finish` puts in front.
        if self.frame.len() + START_CODE.len() + unit.len() > MAX_FRAME - MAX_SETS {
            self.broken = true;
            return;
        }
        self.frame.extend_from_slice(&START_CODE);
        self.frame.extend_from_slice(unit);
    }

    fn finish(&mut self) {
        let units = std::mem::take(&mut self.frame);
        let key = std::mem::take(&mut self.key);
        let whole = std::mem::take(&mut self.has_slice) & !std::mem::take(&mut self.broken) & self.part.take().is_none();
        let Some(time) = self.time.take() else { return };
        if !whole || self.name.is_empty() {
            return;
        }
        let ticks = match self.clock {
            None => 0,
            // The sender's clock wraps around after 13 hours.
            Some((ticks, last)) => ticks + i64::from(time.wrapping_sub(last) as i32),
        };
        self.clock = Some((ticks, time));
        let mut data = Vec::with_capacity(units.len() + 256);
        if key || self.new_sets {
            for s in &self.sets {
                data.extend_from_slice(&START_CODE);
                data.extend_from_slice(s);
            }
            self.new_sets = false;
        }
        data.extend_from_slice(&units);
        self.done.push(Out::Frame {
            key,
            // Both codecs' clock runs at 90 kHz.
            time_us: ticks as f64 / 0.09,
            data,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS: &[u8] = &[0x67, 0x64, 0x00, 0x1f, 0xac];
    const PPS: &[u8] = &[0x68, 0xee, 0x3c, 0x80];
    /// Slices whose first bit says "the picture's first".
    const IDR: &[u8] = &[0x65, 0x88, 1, 2, 3, 4];
    const P: &[u8] = &[0x41, 0x9a, 5];

    fn rtp(seq: u16, time: u32, marker: bool, payload: &[u8]) -> Vec<u8> {
        let mut b = vec![0x80, 96 | u8::from(marker) << 7];
        b.extend(seq.to_be_bytes());
        b.extend(time.to_be_bytes());
        b.extend(7u32.to_be_bytes());
        b.extend(payload);
        b
    }

    fn group(head: &[u8], units: &[&[u8]]) -> Vec<u8> {
        let mut b = head.to_vec();
        for u in units {
            b.extend((u.len() as u16).to_be_bytes());
            b.extend(*u);
        }
        b
    }

    fn annex_b(units: &[&[u8]]) -> Vec<u8> {
        units.iter().flat_map(|u| [&START_CODE[..], u].concat()).collect()
    }

    /// Everything that comes of these packets, in the order they arrive.
    fn unpack(codec: Codec, packets: &[Vec<u8>]) -> Vec<Out> {
        let now = Instant::now();
        let (mut order, mut video) = (Order::default(), Unpacker::new(codec));
        for b in packets {
            for (lost, p) in order.push(Packet::parse(b).unwrap().owned(), now) {
                video.push(&p, lost);
            }
        }
        video.done
    }

    fn frames(out: &[Out]) -> Vec<(bool, f64, &[u8])> {
        out.iter()
            .filter_map(|o| match o {
                Out::Frame { key, time_us, data } => Some((*key, time_us.round(), &data[..])),
                Out::Config(_) => None,
            })
            .collect()
    }

    #[test]
    fn h264_whole_grouped_and_in_parts() {
        let sets = group(&[0x78], &[SPS, PPS]);
        assert_eq!(Codec::of(&sets), Some(Codec::H264));
        assert_eq!(Codec::of(SPS), Some(Codec::H264));
        assert_eq!(Codec::of(IDR), None);
        let out = unpack(
            Codec::H264,
            &[
                rtp(65534, u32::MAX - 2999, false, &sets),
                rtp(65535, u32::MAX - 2999, false, &[0x7c, 0x85, 0x88, 1]),
                rtp(0, u32::MAX - 2999, true, &[0x7c, 0x45, 2, 3, 4]),
                rtp(1, 0, true, P),
                // The parameter sets again, the same: no new setup.
                rtp(2, 3000, false, SPS),
                rtp(3, 3000, false, PPS),
                rtp(4, 3000, true, IDR),
            ],
        );
        assert_eq!(
            out[0],
            Out::Config(VideoConfig {
                codec: "avc1.64001f".into(),
                description: vec![]
            })
        );
        let key = annex_b(&[SPS, PPS, IDR]);
        assert_eq!(out.len(), 4);
        assert_eq!(
            frames(&out),
            [(true, 0.0, &key[..]), (false, 33333.0, &annex_b(&[P])[..]), (true, 66667.0, &key[..])]
        );
    }

    #[test]
    fn h265_and_its_name() {
        // Main profile, level 3.1, with the 3s that keep start codes out.
        let vps: &[u8] = &[0x40, 0x01, 0x0c, 0x01, 0xff];
        let sps: &[u8] = &[0x42, 0x01, 0x01, 0x01, 0x60, 0, 0, 0x03, 0, 0x90, 0, 0, 0x03, 0, 0, 0x03, 0, 0x5d, 0xa0];
        let pps: &[u8] = &[0x44, 0x01, 0xc1, 0x73];
        let idr: &[u8] = &[0x26, 0x01, 0xaf, 9, 8, 7];
        let sets = group(&[0x60, 0x01], &[vps, sps, pps]);
        assert_eq!(Codec::of(&sets), Some(Codec::H265));
        assert_eq!(Codec::of(vps), Some(Codec::H265));
        let out = unpack(
            Codec::H265,
            &[
                rtp(1, 0, false, &sets),
                rtp(2, 0, false, &[0x62, 0x01, 0x80 | 19, 0xaf, 9]),
                rtp(3, 0, true, &[0x62, 0x01, 0x40 | 19, 8, 7]),
            ],
        );
        assert_eq!(
            out[0],
            Out::Config(VideoConfig {
                codec: "hev1.1.6.L93.90".into(),
                description: vec![]
            })
        );
        assert_eq!(frames(&out), [(true, 0.0, &annex_b(&[vps, sps, pps, idr])[..])]);
    }

    #[test]
    fn packets_out_of_order_and_twice() {
        let p = [
            rtp(1, 0, false, &group(&[0x78], &[SPS, PPS])),
            rtp(2, 0, false, &[0x7c, 0x85, 0x88, 1]),
            rtp(3, 0, true, &[0x7c, 0x45, 2, 3, 4]),
            rtp(4, 3000, true, P),
        ];
        let sorted = unpack(Codec::H264, &p);
        assert_eq!(unpack(Codec::H264, &[0, 2, 2, 3, 1, 1, 0].map(|i| p[i].clone())), sorted);
        assert_eq!(frames(&sorted).len(), 2);
    }

    #[test]
    fn a_frame_with_a_part_missing_is_dropped_and_the_next_shown() {
        let mut packets = vec![
            rtp(1, 0, false, &group(&[0x78], &[SPS, PPS])),
            rtp(2, 0, true, IDR),
            rtp(3, 3000, false, &[0x5c, 0x81, 0x9a, 1]),
            // 4, its middle, is lost.
            rtp(5, 3000, true, &[0x5c, 0x41, 3]),
            // 6 is lost: this picture's first slice.
        ];
        packets.push(rtp(7, 6000, true, &[0x41, 0x1a, 5]));
        packets.extend((8..40u16).map(|n| rtp(n, u32::from(n) * 3000, true, P)));
        let out = unpack(Codec::H264, &packets);
        let times: Vec<_> = frames(&out).iter().map(|f| (f.1 * 0.09 / 3000.0).round() as u32).collect();
        assert_eq!(times, [0].into_iter().chain(8..40).collect::<Vec<_>>());
    }

    #[test]
    fn broken_packets_are_no_harm() {
        let whole = [
            rtp(1, 0, false, &group(&[0x78], &[SPS, PPS])),
            rtp(2, 0, false, &[0x7c, 0x85, 0x88, 1]),
            rtp(3, 0, true, &[0x62, 0x01, 0xd3, 8, 7]),
        ];
        for codec in [Codec::H264, Codec::H265] {
            let mut video = Unpacker::new(codec);
            for b in &whole {
                for first in 0..=255 {
                    for len in 0..b.len() {
                        let mut b = b[..len].to_vec();
                        if let Some(x) = b.get_mut(len % 14) {
                            *x = first;
                        }
                        if let Some(p) = Packet::parse(&b) {
                            Codec::of(p.payload);
                            video.push(&p.owned(), len % 5 == 0);
                        }
                    }
                }
            }
        }
        // An extension and padding are left out; one longer than the packet makes it no packet.
        let mut b = rtp(1, 0, true, &[0xbe, 0xde, 0, 1, 0, 0, 0, 0, 0x41, 0x9a, 5, 0, 2]);
        b[0] |= 0x30;
        assert_eq!(Packet::parse(&b).unwrap().payload, P);
        *b.last_mut().unwrap() = 200;
        assert!(Packet::parse(&b).is_none());
    }

    #[test]
    fn parameter_sets_and_frames_have_a_size_limit() {
        let mut video = Unpacker::new(Codec::H264);
        video.unit(SPS);
        // Sent in parts, a set can be far larger than a packet.
        video.unit(&[&[0x68][..], &vec![1; MAX_FRAME / 2]].concat());
        assert_eq!(video.sets, [SPS]);
        for n in 0..15 {
            video.unit(&[&[0x68, n][..], &vec![1; MAX_SETS / 4]].concat());
            assert!(video.sets.iter().map(|s| 4 + s.len()).sum::<usize>() <= MAX_SETS);
        }
        // The largest frame that is let through, with the sets in front.
        (video.broken, video.time) = (false, Some(0));
        video.unit(&[&[0x65][..], &vec![0x88; MAX_FRAME - MAX_SETS - 5]].concat());
        video.unit(P);
        assert!(video.broken);
        (video.broken, video.time) = (false, Some(0));
        video.finish();
        let sizes: Vec<_> = frames(&video.done).iter().map(|f| f.2.len()).collect();
        assert!(sizes.len() == 1 && sizes[0] > MAX_FRAME - MAX_SETS && sizes[0] <= MAX_FRAME, "{sizes:?}");
    }

    #[tokio::test]
    async fn a_frame_after_a_lost_packet_doesnt_wait_for_the_next() {
        let (here, sender) = listening().await;
        let session = Session::default();
        let viewer = session.join().unwrap();
        sender.send(&rtp(1, 0, false, &group(&[0x78], &[SPS, PPS]))).await.unwrap();
        // 2 is lost, and nothing comes after 3.
        sender.send(&rtp(3, 3000, true, IDR)).await.unwrap();
        let mut got = Vec::new();
        tokio::select! {
            r = receive(&session, here) => panic!("{r:?}"),
            () = async { while !got.ends_with(IDR) { got.extend(viewer.take().await) } } => {}
            () = tokio::time::sleep(Duration::from_secs(5)) => panic!("still held"),
        }
    }

    #[test]
    fn a_packet_held_when_the_stream_would_be_given_up_is_still_used() {
        let until = Instant::now() + SILENCE;
        let held_at = |at: Instant| {
            let mut order = Order {
                next: Some(1),
                ..Order::default()
            };
            assert!(order.push(Packet::parse(&rtp(2, 0, true, P)).unwrap().owned(), at).is_empty());
            let due = held_until(order.deadline().unwrap(), until);
            due.map(|d| order.due(d).len())
        };
        assert_eq!(held_at(until - SILENCE), Some(1));
        assert_eq!(held_at(until - Duration::from_millis(1)), Some(1));
        assert_eq!(held_at(until + Duration::from_millis(1)), None);
    }

    async fn listening() -> (UdpSocket, UdpSocket) {
        let here = bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        sender.connect(here.local_addr().unwrap()).await.unwrap();
        (here, sender)
    }

    #[tokio::test]
    async fn what_a_sender_sends_reaches_the_panel() {
        let (here, sender) = listening().await;
        let stranger = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let session = Session::default();
        let viewer = session.join().unwrap();
        let send = async {
            // From the middle of the stream: nothing can be shown yet.
            sender.send(&rtp(1, 0, true, P)).await.unwrap();
            sender.send(&rtp(2, 3000, false, &group(&[0x78], &[SPS, PPS]))).await.unwrap();
            // Another sender doesn't get in between.
            stranger.send_to(&rtp(9, 0, false, SPS), here.local_addr().unwrap()).await.unwrap();
            stranger
                .send_to(&rtp(10, 0, true, &[0x65, 0x80, 0xee]), here.local_addr().unwrap())
                .await
                .unwrap();
            sender.send(&rtp(3, 3000, true, IDR)).await.unwrap();
        };
        send.await;
        let mut got = Vec::new();
        tokio::select! {
            r = receive(&session, here) => panic!("{r:?}"),
            () = async { while !got.ends_with(IDR) { got.extend(viewer.take().await) } } => {}
        }
        assert_eq!((got[0], got.iter().filter(|b| **b == 0xee).count()), (crate::session::CONFIG, 1)); // the PPS's own
    }

    #[tokio::test]
    async fn what_isnt_rtp_is_named() {
        let (here, sender) = listening().await;
        for _ in 0..NOT_RTP {
            sender.send(&[0x47; 188]).await.unwrap();
        }
        let session = Session::default();
        let end = receive(&session, here).await.unwrap_err();
        assert_eq!((end.reason, end.message.contains("MPEG-TS")), (crate::VideoEndReason::Unsupported, true));
    }
}
