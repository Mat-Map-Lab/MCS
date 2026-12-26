//! Reading a ULog file: one pass finds every logged message and its time; what REVIEW shows
//! (topics and fields, parameters, texts, flight modes, flight paths) is read from that index, and
//! a field's values are decoded when first asked for.
//!
//! Values are what the log holds, never converted: the log is the vehicle's record. ULog has no
//! units, so none are given.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use mcs_dataflash::log::{ReviewField, ReviewMessage, ReviewMissionEvent, ReviewParam, ReviewPath, ReviewText, Values};

const MAGIC: [u8; 7] = [0x55, 0x4c, 0x6f, 0x67, 0x01, 0x12, 0x35];
/// Magic, version (1) and the time logging started (8).
const HEADER: usize = 16;
/// A synchronization message, header and all.
const SYNC_MESSAGE: [u8; 11] = [8, 0, b'S', 0x2F, 0x73, 0x13, 0x20, 0x25, 0x0C, 0xBB, 0x12];
/// Every message type the format defines.
const TYPES: &[u8] = b"BFIMPQARDLCSO";
/// Good message headers in a row that say a place in a damaged file is the start of a message.
const CHAIN: usize = 3;
/// Limits a damaged (or hostile) format definition can't get past.
const MAX_DEPTH: usize = 8;
const MAX_LEAVES: usize = 4096;
/// A message is at most this long (its size is 16 bits).
const MAX_SIZE: usize = u16::MAX as usize;
/// Arrays longer than this are raw data (a serial stream, a covariance matrix), not values to graph: not listed.
const MAX_ARRAY: usize = 64;
/// A time further than this after the start is damage.
const MAX_LENGTH_US: i64 = 7 * 86_400_000_000;

/// A ULog file, by its first bytes.
pub fn is_ulog(data: &[u8]) -> bool {
    data.starts_with(&MAGIC)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Bool,
    Char,
}

impl Kind {
    fn named(s: &str) -> Option<Kind> {
        Some(match s {
            "int8_t" => Kind::I8,
            "uint8_t" => Kind::U8,
            "int16_t" => Kind::I16,
            "uint16_t" => Kind::U16,
            "int32_t" => Kind::I32,
            "uint32_t" => Kind::U32,
            "int64_t" => Kind::I64,
            "uint64_t" => Kind::U64,
            "float" => Kind::F32,
            "double" => Kind::F64,
            "bool" => Kind::Bool,
            "char" => Kind::Char,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Kind::I8 | Kind::U8 | Kind::Bool | Kind::Char => 1,
            Kind::I16 | Kind::U16 => 2,
            Kind::I32 | Kind::U32 | Kind::F32 => 4,
            Kind::I64 | Kind::U64 | Kind::F64 => 8,
        }
    }

    /// The number at the start of `b`; None: cut short, or not a number.
    fn read(self, b: &[u8]) -> Option<f64> {
        Some(match self {
            Kind::I8 => i8::from_le_bytes(first(b)?) as f64,
            Kind::U8 => u8::from_le_bytes(first(b)?) as f64,
            Kind::I16 => i16::from_le_bytes(first(b)?) as f64,
            Kind::U16 => u16::from_le_bytes(first(b)?) as f64,
            Kind::I32 => i32::from_le_bytes(first(b)?) as f64,
            Kind::U32 => u32::from_le_bytes(first(b)?) as f64,
            Kind::I64 => i64::from_le_bytes(first(b)?) as f64,
            Kind::U64 => u64::from_le_bytes(first(b)?) as f64,
            Kind::F32 => f32::from_le_bytes(first(b)?) as f64,
            Kind::F64 => f64::from_le_bytes(first(b)?),
            Kind::Bool => (*b.first()? != 0) as u8 as f64,
            Kind::Char => return None,
        })
    }
}

/// The first N bytes of `b`.
fn first<const N: usize>(b: &[u8]) -> Option<[u8; N]> {
    b.get(..N)?.try_into().ok()
}

/// One number of a message: nested messages and arrays laid out flat ("esc[0].esc_rpm", "q[3]").
#[derive(Debug, Clone)]
struct Leaf {
    name: String,
    kind: Kind,
    offset: usize,
}

#[derive(Debug, Default)]
struct Format {
    leaves: Vec<Leaf>,
    by_name: HashMap<String, usize>,
    /// Where `timestamp` is.
    time_at: usize,
}

impl Format {
    fn leaf(&self, name: &str) -> Option<&Leaf> {
        self.leaves.get(*self.by_name.get(name)?)
    }
}

/// "float[4] q" as (type, array length, name); None: not a field.
fn parse_field(s: &str) -> Option<(&str, Option<usize>, &str)> {
    let (ty, name) = s.trim().split_once(' ')?;
    match ty.split_once('[') {
        Some((base, n)) => Some((base, Some(n.strip_suffix(']')?.parse().ok()?), name.trim())),
        None => Some((ty, None, name.trim())),
    }
}

/// Lays `message`'s fields out from `offset`; returns where it ends. None: it uses a type that
/// isn't defined, or goes past a limit.
fn lay_out(defs: &HashMap<String, String>, message: &str, prefix: &str, mut offset: usize, depth: usize, out: &mut Vec<Leaf>) -> Option<usize> {
    if depth > MAX_DEPTH {
        return None;
    }
    for field in defs.get(message)?.split(';').filter(|f| !f.trim().is_empty()) {
        let (ty, len, name) = parse_field(field)?;
        let count = len.unwrap_or(1);
        let listed = !name.starts_with("_padding") && count <= MAX_ARRAY;
        match Kind::named(ty) {
            Some(kind) => {
                if listed && kind != Kind::Char {
                    for i in 0..count {
                        let name = if len.is_some() {
                            format!("{prefix}{name}[{i}]")
                        } else {
                            format!("{prefix}{name}")
                        };
                        out.push(Leaf {
                            name,
                            kind,
                            offset: offset + i * kind.size(),
                        });
                    }
                }
                offset = offset.checked_add(kind.size().checked_mul(count)?)?;
            }
            None => {
                for i in 0..count {
                    let prefix = if len.is_some() {
                        format!("{prefix}{name}[{i}].")
                    } else {
                        format!("{prefix}{name}.")
                    };
                    let end = lay_out(defs, ty, &prefix, offset, depth + 1, out)?;
                    // An empty nested message never reaches a limit, however many there are.
                    if end == offset {
                        return None;
                    }
                    offset = end;
                }
            }
        }
        if offset > MAX_SIZE || out.len() > MAX_LEAVES {
            return None;
        }
    }
    Some(offset)
}

fn format_of(defs: &HashMap<String, String>, message: &str) -> Option<Format> {
    let mut leaves = Vec::new();
    lay_out(defs, message, "", 0, 0, &mut leaves)?;
    let time_at = leaves.iter().find(|l| l.name == "timestamp" && l.kind == Kind::U64)?.offset;
    let by_name = leaves.iter().enumerate().map(|(i, l)| (l.name.clone(), i)).collect();
    Some(Format { leaves, by_name, time_at })
}

/// The messages of one topic, or of one instance of it (sensor_gps[1]: the second GPS).
#[derive(Debug)]
struct Group {
    /// "vehicle_status", or "sensor_gps[1]" for a topic logged in more than one instance.
    name: String,
    topic: String,
    /// Its instance (0: the first).
    multi: u8,
    format: Arc<Format>,
    /// Where each message's data starts in the file.
    offsets: Vec<usize>,
    /// Each message's time (µs, never before the log's start).
    times: Vec<i64>,
}

/// A parameter as logged: at the start, or when it changed.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamRecord {
    pub name: String,
    pub value: f64,
    /// An int32_t (else a float).
    pub integer: bool,
    /// µs on the log's clock.
    pub time_us: i64,
}

/// A text the vehicle logged.
#[derive(Debug, Clone)]
struct Text {
    time_us: i64,
    severity: Option<u8>,
    text: String,
}

/// One message of the log: its topic, time and fields.
#[derive(Clone, Copy)]
pub struct Record<'a> {
    log: &'a Log,
    group: &'a Group,
    offset: usize,
    time_us: i64,
}

/// A position a GPS message gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpsPosition {
    /// Degrees.
    pub lat: f64,
    pub lon: f64,
    /// Meters above sea level.
    pub alt: f64,
    /// 3: a 3D fix; more: better (as MAVLink's GPS_FIX_TYPE).
    pub fix: u8,
}

impl<'a> Record<'a> {
    /// The topic ("vehicle_status").
    pub fn kind(&self) -> &'a str {
        &self.group.topic
    }

    /// Which GPS, battery… (0: the first).
    pub fn instance(&self) -> u8 {
        self.group.multi
    }

    /// µs on the log's clock.
    pub fn time_us(&self) -> i64 {
        self.time_us
    }

    /// A field's number ("vx", "q[0]"); None when the topic has no such field in this log (PX4
    /// adds and renames them between versions) or the value isn't a finite number.
    pub fn number(&self, field: &str) -> Option<f64> {
        let leaf = self.group.format.leaf(field)?;
        self.log.read(self.offset, leaf).filter(|v| v.is_finite())
    }

    /// A true / false field.
    pub fn flag(&self, field: &str) -> Option<bool> {
        self.number(field).map(|v| v != 0.0)
    }

    /// The mission item a `mission_result` says was reached last; None: none yet. (-1 then; older
    /// logs hold 0 and a `reached` flag.)
    pub fn item_reached(&self) -> Option<u32> {
        let seq = self.number("seq_reached").filter(|s| *s >= 0.0)?;
        self.flag("reached").unwrap_or(true).then_some(seq as u32)
    }

    /// The position in a `sensor_gps` or `vehicle_gps_position` message. Up to PX4 v1.14 `lat` /
    /// `lon` are in 1e-7 degrees and `alt` in mm; from v1.15 they are `latitude_deg`,
    /// `longitude_deg` and `altitude_msl_m` (PX4's SensorGps.msg).
    pub fn gps(&self) -> Option<GpsPosition> {
        let n = |f: &str| self.number(f);
        let (lat, lon, alt) = match (n("latitude_deg"), n("longitude_deg")) {
            (Some(lat), Some(lon)) => (lat, lon, n("altitude_msl_m")),
            _ => (n("lat")? * 1e-7, n("lon")? * 1e-7, n("alt").map(|a| a / 1000.0)),
        };
        Some(GpsPosition {
            lat,
            lon,
            alt: alt.unwrap_or(0.0),
            fix: n("fix_type").unwrap_or(0.0) as u8,
        })
    }
}

/// A PX4 flight mode change (vehicle_status `nav_state`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavState {
    /// Seconds from the start of the log.
    pub time: f64,
    pub state: u8,
}

/// A ULog file read into memory and indexed.
pub struct Log {
    bytes: Vec<u8>,
    groups: Vec<Group>,
    by_name: HashMap<String, usize>,
    /// Information messages: "ver_sw" → (type, value).
    info: HashMap<String, (String, Vec<u8>)>,
    params: Vec<ParamRecord>,
    /// The default of the vehicle's setup (its airframe), where it isn't the parameter's value.
    defaults: HashMap<String, f64>,
    /// The log says what is not at its default.
    has_defaults: bool,
    texts: Vec<Text>,
    start_us: i64,
    end_us: i64,
    skipped: u64,
    dropped_ms: u64,
    cache: Mutex<HashMap<String, Arc<Values>>>,
}

impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Log")
            .field("bytes", &self.bytes.len())
            .field("groups", &self.groups.len())
            .finish()
    }
}

/// "int32_t NAME" and its value, as information and parameter messages hold them; `b` starts at
/// the key's length.
fn key_value(b: &[u8]) -> Option<(&str, &str, &[u8])> {
    let n = *b.first()? as usize;
    let key = std::str::from_utf8(b.get(1..1 + n)?).ok()?;
    let (ty, name) = key.split_once(' ')?;
    Some((ty, name, b.get(1 + n..)?))
}

fn param_value(ty: &str, b: &[u8]) -> Option<(f64, bool)> {
    let integer = match ty {
        "int32_t" => true,
        "float" => false,
        _ => return None,
    };
    let v = if integer { Kind::I32 } else { Kind::F32 }.read(b)?;
    v.is_finite().then_some((v, integer))
}

/// A log level: a digit character (the format), or the number itself.
fn severity(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'7' => Some(b - b'0'),
        0..=7 => Some(b),
        _ => None,
    }
}

/// A text without the terminal colors PX4 puts in some ("\x1b[32mReady for takeoff!\x1b[0m").
fn plain(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next_if_eq(&'[').is_some() {
                while chars.next().is_some_and(|c| !c.is_ascii_alphabetic()) {}
            }
        } else if c != '\0' {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// A topic's place while reading: (topic, instance).
struct Subscription {
    topic: String,
    multi: u8,
    format: Option<Arc<Format>>,
    offsets: Vec<usize>,
    times: Vec<i64>,
}

/// One pass over the file.
struct Scan<'a> {
    bytes: &'a [u8],
    header_us: i64,
    defs: HashMap<String, String>,
    subs: Vec<Subscription>,
    /// The subscription a message id stands for.
    ids: HashMap<u16, usize>,
    info: HashMap<String, (String, Vec<u8>)>,
    params: Vec<ParamRecord>,
    defaults: HashMap<String, f64>,
    texts: Vec<Text>,
    last_us: i64,
    skipped: u64,
    dropped_ms: u64,
    /// Where the next synchronization message is, once looked for (usize::MAX: there is none).
    next_sync: Option<usize>,
}

impl Scan<'_> {
    /// The message at `pos`: its type, body and where the next starts; None: none fits there.
    fn message(&self, pos: usize, end: usize) -> Option<(u8, std::ops::Range<usize>)> {
        let size = u16::from_le_bytes(first(self.bytes.get(pos..end)?)?) as usize;
        let ty = *self.bytes.get(pos + 2).filter(|_| pos + 3 <= end)?;
        let body = pos + 3..pos + 3 + size;
        (body.end <= end).then_some((ty, body))
    }

    /// `n` messages (of any version's types) follow one another from `pos` (or fewer, to the very end).
    fn chain(&self, mut pos: usize, end: usize, n: usize) -> bool {
        for _ in 0..n {
            if pos == end {
                return true;
            }
            match self.message(pos, end) {
                Some((ty, body)) if ty.is_ascii_alphabetic() && !body.is_empty() => pos = body.end,
                _ => return false,
            }
        }
        true
    }

    /// Where reading can go on after damage at `pos`: the next synchronization message, or the
    /// next place where messages follow one another; else `end`.
    fn resync(&mut self, pos: usize, end: usize) -> usize {
        let from = pos + 1;
        // Looked for once, then kept until passed.
        if self.next_sync.is_none_or(|at| at < from) {
            let left = self.bytes.get(from.min(end)..end).unwrap_or_default();
            let found = left.windows(SYNC_MESSAGE.len()).position(|w| w == SYNC_MESSAGE);
            self.next_sync = Some(found.map_or(usize::MAX, |i| from + i));
        }
        if let Some(at) = self.next_sync.filter(|&at| at < end) {
            return at;
        }
        // All of CHAIN here: near the end, one stray header reaching it exactly proves nothing.
        (from..end).find(|&p| self.full_chain(p, end)).unwrap_or(end)
    }

    fn full_chain(&self, mut pos: usize, end: usize) -> bool {
        for _ in 0..CHAIN {
            match self.message(pos, end) {
                Some((ty, body)) if TYPES.contains(&ty) && !body.is_empty() => pos = body.end,
                _ => return false,
            }
        }
        true
    }

    /// Reads the messages in `pos..end`: the file, or a part appended to it.
    fn section(&mut self, mut pos: usize, end: usize) {
        while pos + 3 <= end {
            let next = match self.message(pos, end) {
                Some((ty, body)) if TYPES.contains(&ty) => Some((ty, body)),
                // A type of a later version: skipped, if messages go on after it.
                Some((ty, body)) if ty.is_ascii_alphabetic() && self.chain(body.end, end, CHAIN) => Some((ty, body)),
                _ => None,
            };
            let taken = next.and_then(|(ty, body)| self.take(ty, body.clone()).then_some(body.end));
            match taken {
                Some(at) => pos = at,
                None => {
                    let at = self.resync(pos, end);
                    self.skipped += (at - pos) as u64;
                    pos = at;
                }
            }
        }
        self.skipped += end.saturating_sub(pos) as u64;
    }

    /// Takes one message; false: it can't be what its header says.
    fn take(&mut self, ty: u8, body: std::ops::Range<usize>) -> bool {
        let bytes = self.bytes;
        let Some(b) = bytes.get(body.clone()) else { return false };
        match ty {
            b'F' => {
                let Some((name, fields)) = std::str::from_utf8(b).ok().and_then(|s| s.split_once(':')) else {
                    return false;
                };
                self.defs.entry(name.to_string()).or_insert_with(|| fields.to_string());
            }
            b'I' => {
                let Some((ty, name, value)) = key_value(b) else { return false };
                self.info.entry(name.to_string()).or_insert_with(|| (ty.to_string(), value.to_vec()));
            }
            b'P' => {
                let Some((ty, name, value)) = key_value(b) else { return false };
                let Some((value, integer)) = param_value(ty, value) else { return false };
                self.params.push(ParamRecord {
                    name: name.to_string(),
                    value,
                    integer,
                    time_us: self.last_us,
                });
            }
            b'Q' => {
                let Some((ty, name, value)) = b.get(1..).and_then(key_value) else {
                    return false;
                };
                let Some((value, _)) = param_value(ty, value) else { return false };
                // Bit 1: the default of this configuration (the airframe), which a reset gives
                // back; bit 0 alone, the system-wide default, may differ from it on purpose.
                if b.first().is_some_and(|bits| bits & 2 != 0) {
                    self.defaults.insert(name.to_string(), value);
                }
            }
            b'A' => {
                let (Some(&multi), Some(id)) = (b.first(), b.get(1..).and_then(first)) else {
                    return false;
                };
                let Some(topic) = b.get(3..).and_then(|t| std::str::from_utf8(t).ok()) else {
                    return false;
                };
                let i = self.subs.iter().position(|s| s.topic == topic && s.multi == multi).unwrap_or_else(|| {
                    let format = format_of(&self.defs, topic).map(Arc::new);
                    self.subs.push(Subscription {
                        topic: topic.to_string(),
                        multi,
                        format,
                        offsets: vec![],
                        times: vec![],
                    });
                    self.subs.len() - 1
                });
                self.ids.insert(u16::from_le_bytes(id), i);
            }
            b'D' => {
                let Some(id) = first(b) else { return false };
                let Some(&i) = self.ids.get(&u16::from_le_bytes(id)) else { return false };
                let Some(sub) = self.subs.get_mut(i) else { return false };
                let Some(format) = &sub.format else { return true };
                let Some(t) = b.get(2 + format.time_at..).and_then(first).map(u64::from_le_bytes) else {
                    return false;
                };
                let Some(t) = time_of(self.header_us, t) else { return false };
                sub.offsets.push(body.start + 2);
                sub.times.push(t);
                self.last_us = self.last_us.max(t);
            }
            b'L' | b'C' => {
                // 'C' has a tag (the source) between the level and the time.
                let at = if ty == b'C' { 3 } else { 1 };
                let (Some(&level), Some(t)) = (b.first(), b.get(at..).and_then(first).map(u64::from_le_bytes)) else {
                    return false;
                };
                let Some(time_us) = time_of(self.header_us, t) else { return false };
                let Some(text) = b.get(at + 8..).map(plain) else { return false };
                if !text.is_empty() {
                    self.texts.push(Text {
                        time_us,
                        severity: severity(level),
                        text,
                    });
                }
            }
            b'O' => {
                let Some(ms) = first(b).map(u16::from_le_bytes) else { return false };
                self.dropped_ms += u64::from(ms);
            }
            b'S' => return b == &SYNC_MESSAGE[3..],
            // 'M' (long information), 'R' (not used by PX4) and types of later versions.
            _ => {}
        }
        true
    }
}

/// A time on the log's axis: a message older than the log's start (PX4 logs each topic's last
/// message when logging starts) counts as at the start; None: damage.
fn time_of(header_us: i64, t: u64) -> Option<i64> {
    let t = i64::try_from(t).ok()?;
    (t <= header_us.saturating_add(MAX_LENGTH_US)).then_some(t.max(header_us))
}

impl Log {
    /// Read a log from its bytes. Damaged stretches are skipped (counted in [`Log::skipped`]); a
    /// file that isn't a ULog, holds no data, or needs a reader that knows more, is an error.
    pub fn parse(bytes: Vec<u8>) -> Result<Log, String> {
        if !is_ulog(&bytes) {
            return Err("not a PX4 log (.ulg)".into());
        }
        let Some(started) = bytes.get(8..).and_then(first).map(u64::from_le_bytes) else {
            return Err("this PX4 log (.ulg) is cut off in its header".into());
        };
        let mut parts = vec![bytes.len()];
        let mut has_defaults = false;
        // The flag bits, always the first message when there are any.
        if let Some([size0, size1, b'B']) = bytes.get(HEADER..).and_then(first)
            && let Some(b) = bytes.get(HEADER + 3..HEADER + 3 + u16::from_le_bytes([size0, size1]) as usize)
            && let Some(b) = b.first_chunk::<40>()
        {
            has_defaults = b[0] & 1 != 0;
            // Bit 0: data was appended. Any other: the format says a reader that doesn't know it
            // must refuse the log.
            if b[8] & !1 != 0 || b[9..16].iter().any(|&x| x != 0) {
                return Err("this PX4 log (.ulg) uses a newer format than MCS can read".into());
            }
            if b[8] & 1 != 0 {
                let offsets = [16, 24, 32].into_iter().filter_map(|i| b.get(i..).and_then(first)).map(u64::from_le_bytes);
                parts.extend(offsets.filter_map(|o| usize::try_from(o).ok()).filter(|&o| o > HEADER && o < bytes.len()));
                parts.sort_unstable();
                parts.dedup();
            }
        }
        let header_us = i64::try_from(started).unwrap_or(0);
        let mut scan = Scan {
            bytes: &bytes,
            header_us,
            defs: HashMap::new(),
            subs: Vec::new(),
            ids: HashMap::new(),
            info: HashMap::new(),
            params: Vec::new(),
            defaults: HashMap::new(),
            texts: Vec::new(),
            last_us: header_us,
            skipped: 0,
            dropped_ms: 0,
            next_sync: None,
        };
        // Appended data starts a message of its own: one cut off before it ends there.
        let mut from = HEADER;
        for end in parts {
            scan.section(from, end);
            scan.next_sync = None;
            from = end;
        }
        let Scan {
            subs,
            info,
            params,
            defaults,
            mut texts,
            skipped,
            dropped_ms,
            ..
        } = scan;
        if subs.iter().all(|s| s.offsets.is_empty()) && texts.is_empty() {
            return Err("this PX4 log (.ulg) holds no data".into());
        }
        let mut instances: HashMap<String, usize> = HashMap::new();
        for s in subs.iter().filter(|s| !s.offsets.is_empty()) {
            *instances.entry(s.topic.clone()).or_default() += 1;
        }
        let mut groups: Vec<Group> = subs
            .into_iter()
            .filter(|s| !s.offsets.is_empty())
            .filter_map(|s| {
                let alone = instances.get(&s.topic) == Some(&1) && s.multi == 0;
                Some(Group {
                    name: if alone { s.topic.clone() } else { format!("{}[{}]", s.topic, s.multi) },
                    topic: s.topic,
                    multi: s.multi,
                    format: s.format?,
                    offsets: s.offsets,
                    times: s.times,
                })
            })
            .collect();
        groups.sort_by(|a, b| (&a.topic, a.multi).cmp(&(&b.topic, b.multi)));
        texts.sort_by_key(|t| t.time_us);
        let end_us = groups
            .iter()
            .flat_map(|g| g.times.iter().copied())
            .chain(texts.iter().map(|t| t.time_us))
            .max()
            .unwrap_or(header_us);
        let by_name = groups.iter().enumerate().map(|(i, g)| (g.name.clone(), i)).collect();
        Ok(Log {
            groups,
            by_name,
            info,
            params,
            defaults,
            has_defaults,
            texts,
            start_us: header_us,
            end_us,
            skipped,
            dropped_ms,
            cache: Mutex::default(),
            bytes,
        })
    }

    /// Read a log file from disk.
    pub fn open(path: &std::path::Path) -> Result<Log, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Log::parse(bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// A number of the message whose data starts at `offset`; None: the message is shorter (PX4
    /// leaves the padding at the end out).
    fn read(&self, offset: usize, leaf: &Leaf) -> Option<f64> {
        // The message's own length, from its header (3 bytes, then the 2 of its id).
        let size = u16::from_le_bytes(first(self.bytes.get(offset.checked_sub(5)?..)?)?);
        let end = offset + usize::from(size).checked_sub(2)?;
        leaf.kind.read(self.bytes.get(offset..end)?.get(leaf.offset..)?)
    }

    /// Bytes of damaged or cut-off data skipped.
    pub fn skipped(&self) -> u64 {
        self.skipped
    }

    /// How long the autopilot couldn't keep up with logging, in all (ms).
    pub fn dropped_ms(&self) -> u64 {
        self.dropped_ms
    }

    /// Seconds from the start to the last message.
    pub fn duration(&self) -> f64 {
        self.seconds(self.end_us)
    }

    fn seconds(&self, us: i64) -> f64 {
        (us - self.start_us) as f64 / 1e6
    }

    /// When logging started, µs on the autopilot's clock (the log's time 0).
    pub fn start_us(&self) -> i64 {
        self.start_us
    }

    /// An information message's text ("sys_name": "PX4").
    pub fn info_text(&self, key: &str) -> Option<String> {
        let (ty, value) = self.info.get(key)?;
        ty.starts_with("char").then(|| plain(value)).filter(|s| !s.is_empty())
    }

    /// An information message's number.
    pub fn info_number(&self, key: &str) -> Option<f64> {
        let (ty, value) = self.info.get(key)?;
        Kind::named(ty)?.read(value)
    }

    /// PX4 wrote it (other programs use the format too).
    pub fn is_px4(&self) -> bool {
        self.info_text("sys_name").is_some_and(|s| s == "PX4")
    }

    /// The PX4 version: 0xAABBCCTT, major, minor, patch and type (255: a release).
    pub fn version(&self) -> Option<u32> {
        self.info_number("ver_sw_release").map(|v| v as u32).filter(|&v| v != 0)
    }

    /// The messages of the topics named (all of them when `topics` is empty), in time order, equal
    /// times in file order: what playing the log back goes through.
    pub fn records(&self, topics: &[&str]) -> Vec<Record<'_>> {
        let mut out: Vec<Record<'_>> = self
            .groups
            .iter()
            .filter(|g| topics.is_empty() || topics.contains(&g.topic.as_str()))
            .flat_map(|g| self.group_records(g))
            .collect();
        out.sort_by_key(|r| (r.time_us, r.offset));
        out
    }

    fn group_records<'a>(&'a self, group: &'a Group) -> impl Iterator<Item = Record<'a>> {
        group.offsets.iter().zip(&group.times).map(move |(&offset, &time_us)| Record {
            log: self,
            group,
            offset,
            time_us,
        })
    }

    /// Every topic (instances apart) with its number fields, by name.
    pub fn messages(&self) -> Vec<ReviewMessage> {
        let split = |g: &Group| g.name != g.topic;
        self.groups
            .iter()
            .map(|g| ReviewMessage {
                name: g.name.clone(),
                kind: g.topic.clone(),
                instance: split(g).then_some(g.multi.into()),
                count: g.offsets.len() as u64,
                fields: g
                    .format
                    .leaves
                    .iter()
                    .filter(|l| l.name != "timestamp")
                    .map(|l| ReviewField {
                        name: l.name.clone(),
                        unit: None,
                    })
                    .collect(),
            })
            .collect()
    }

    /// A field's values by its id ("sensor_gps[1].eph", "vehicle_attitude.q[0]",
    /// "esc_status.esc[0].esc_rpm"); decoded once, then kept.
    pub fn values(&self, id: &str) -> Option<Arc<Values>> {
        // A topic's name has no dot, a nested field's has.
        let (group, field) = id.split_once('.')?;
        let g = self.groups.get(*self.by_name.get(group)?)?;
        let leaf = g.format.leaf(field)?;
        if let Some(v) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            return Some(v.clone());
        }
        let mut pairs: Vec<(f64, f64)> = g
            .offsets
            .iter()
            .zip(&g.times)
            .filter_map(|(&o, &t)| Some((self.seconds(t), self.read(o, leaf).filter(|v| v.is_finite())?)))
            .collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (time, value) = pairs.into_iter().unzip();
        let v = Arc::new(Values { time, value });
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), v.clone());
        Some(v)
    }

    /// Every parameter record: the values at the start, then each change, in file order.
    pub fn param_records(&self) -> &[ParamRecord] {
        &self.params
    }

    /// Parameters by name: the last value logged, the first if it changed, and the default. The
    /// log holds only the defaults that differ from the value; it says when it holds any.
    pub fn params(&self) -> Vec<ReviewParam> {
        let mut out: BTreeMap<&str, ReviewParam> = BTreeMap::new();
        for p in &self.params {
            match out.get_mut(p.name.as_str()) {
                Some(have) => {
                    if have.value != p.value && have.first.is_none() {
                        have.first = Some(have.value);
                    }
                    have.value = p.value;
                }
                None => {
                    let default = self.defaults.get(&p.name).copied().or(self.has_defaults.then_some(p.value));
                    out.insert(
                        &p.name,
                        ReviewParam {
                            name: p.name.clone(),
                            value: p.value,
                            default,
                            first: None,
                        },
                    );
                }
            }
        }
        out.into_values().collect()
    }

    /// Texts, each with its severity, in time order.
    pub fn texts(&self) -> Vec<ReviewText> {
        self.texts
            .iter()
            .map(|t| ReviewText {
                time: self.seconds(t.time_us),
                text: t.text.clone(),
                severity: t.severity,
            })
            .collect()
    }

    /// Flight mode changes: PX4's `nav_state` numbers (what they mean depends on the version).
    pub fn nav_states(&self) -> Vec<NavState> {
        let mut out: Vec<NavState> = Vec::new();
        for r in self.records(&["vehicle_status"]).iter().filter(|r| r.instance() == 0) {
            let Some(state) = r.number("nav_state").map(|n| n as u8) else { continue };
            if out.last().is_none_or(|l| l.state != state) {
                out.push(NavState {
                    time: self.seconds(r.time_us()),
                    state,
                });
            }
        }
        out
    }

    /// Position tracks: each GPS (with a 3D fix), then the EKF's estimate, each thinned to at most
    /// `max_points`. The receivers are `sensor_gps`; logs without it (up to PX4 v1.11) have the
    /// one PX4 used, `vehicle_gps_position`.
    pub fn paths(&self, max_points: usize) -> Vec<ReviewPath> {
        let of = |topic: &str| self.groups.iter().filter(|g| g.topic == topic).collect::<Vec<_>>();
        let mut gps = of("sensor_gps");
        if gps.is_empty() {
            gps = of("vehicle_gps_position");
        }
        let mut out = Vec::new();
        for g in &gps {
            let label = if gps.len() > 1 {
                format!("GPS {}", u16::from(g.multi) + 1)
            } else {
                "GPS".to_string()
            };
            out.extend(self.path_of(g, label, max_points, |r| r.gps().filter(|p| p.fix >= 3).map(|p| (p.lat, p.lon, p.alt))));
        }
        for g in of("vehicle_global_position").into_iter().take(1) {
            out.extend(self.path_of(g, "EKF position".into(), max_points, ekf_position));
        }
        out
    }

    fn path_of(&self, g: &Group, label: String, max_points: usize, at: impl Fn(&Record) -> Option<(f64, f64, f64)>) -> Option<ReviewPath> {
        // The valid positions first (an invalid one doesn't use up a point), in time order.
        let mut valid: Vec<(f64, (f64, f64, f64))> = self
            .group_records(g)
            .filter_map(|r| Some((self.seconds(r.time_us()), at(&r).filter(|&(lat, lon, _)| is_place(lat, lon))?)))
            .collect();
        valid.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stride = valid.len().div_ceil(max_points.max(1)).max(1);
        let mut p = ReviewPath {
            name: g.name.clone(),
            label,
            time: vec![],
            lat: vec![],
            lon: vec![],
            alt: vec![],
        };
        for (i, &(t, (lat, lon, alt))) in valid.iter().enumerate() {
            if i % stride == 0 || i + 1 == valid.len() {
                p.time.push(t);
                p.lat.push(lat);
                p.lon.push(lon);
                p.alt.push(alt);
            }
        }
        (!p.time.is_empty()).then_some(p)
    }

    /// Mission items as they were reached (`mission_result`), each with its command
    /// (`navigator_mission_item`, in logs that have it) and where the vehicle was. PX4 numbers
    /// items from 0, with no home item.
    pub fn mission_events(&self) -> Vec<ReviewMissionEvent> {
        let mut out = Vec::new();
        let (mut last, mut at) = (None, None);
        let mut commands: HashMap<u32, u16> = HashMap::new();
        for r in self.records(&["mission_result", "navigator_mission_item", "vehicle_global_position"]) {
            match r.kind() {
                "vehicle_global_position" => at = ekf_position(&r).filter(|&(lat, lon, _)| is_place(lat, lon)).or(at),
                "navigator_mission_item" => {
                    if let (Some(seq), Some(cmd)) = (r.number("sequence_current"), r.number("nav_cmd")) {
                        commands.insert(seq as u32, cmd as u16);
                    }
                }
                _ => {
                    let seq = r.item_reached();
                    if let Some(seq) = seq.filter(|_| seq != last) {
                        out.push(ReviewMissionEvent {
                            time: self.seconds(r.time_us()),
                            seq,
                            command: commands.get(&seq).copied(),
                            name: String::new(),
                            lat: at.map(|p: (f64, f64, f64)| p.0),
                            lon: at.map(|p| p.1),
                            reached: true,
                        });
                    }
                    last = seq;
                }
            }
        }
        out
    }

    /// When the log started (UTC, ms since 1970), from the first GPS time in it.
    pub fn start_utc_ms(&self) -> Option<f64> {
        const YEAR_2000_US: f64 = 946_684_800e6;
        self.records(&["sensor_gps", "vehicle_gps_position"]).iter().find_map(|r| {
            // A message from before the log's start is timed at the start: its GPS time is older.
            let utc = r.number("time_utc_usec").filter(|&t| t > YEAR_2000_US && r.time_us() > self.start_us)?;
            Some((utc - (r.time_us() - self.start_us) as f64) / 1000.0)
        })
    }
}

/// `vehicle_global_position`, while PX4 says it is valid (it says so from v1.15).
pub fn ekf_position(r: &Record) -> Option<(f64, f64, f64)> {
    if r.flag("lat_lon_valid") == Some(false) {
        return None;
    }
    Some((r.number("lat")?, r.number("lon")?, r.number("alt").unwrap_or(0.0)))
}

/// A place on Earth; 0, 0 is what a position reads before there is one.
pub fn is_place(lat: f64, lon: f64) -> bool {
    lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat.abs() >= 1e-6 || lon.abs() >= 1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Value as V, Writer};

    const START: u64 = 5_000_000;

    fn small(w: &mut Writer) -> u16 {
        w.format("thing:uint64_t timestamp;float x;");
        w.subscribe("thing", 0)
    }

    #[test]
    fn nested_messages_arrays_and_padding_are_laid_out() {
        let mut w = Writer::new(START, 0, 0);
        // The nested type is defined after the one that uses it, as the format allows.
        w.format("esc_status:uint64_t timestamp;esc_report[2] esc;uint8_t count;uint8_t[7] _padding0;");
        w.format("esc_report:float rpm;uint8_t id;uint8_t[3] _padding0;");
        let id = w.subscribe("esc_status", 0);
        // The padding at the end is not logged.
        let pad = [V::U8(0), V::U8(0), V::U8(0)];
        let mut v = vec![V::U64(START + 1_000_000), V::F(100.0), V::U8(1)];
        v.extend(pad);
        v.extend([V::F(200.0), V::U8(2)]);
        v.extend(pad);
        v.push(V::U8(9));
        w.data(id, &v);
        let log = Log::parse(w.finish()).unwrap();
        let names: Vec<String> = log.messages()[0].fields.iter().map(|f| f.name.clone()).collect();
        assert_eq!(names, ["esc[0].rpm", "esc[0].id", "esc[1].rpm", "esc[1].id", "count"]);
        let values = log.values("esc_status.esc[1].rpm").unwrap();
        assert_eq!((values.time[0], values.value[0]), (1.0, 200.0));
        assert_eq!(log.values("esc_status.count").unwrap().value, [9.0]);
        assert!(log.values("esc_status.nope").is_none() && log.values("nope.x").is_none() && log.values("nodot").is_none());
    }

    #[test]
    fn a_format_that_contains_itself_or_is_huge_is_left_out() {
        let mut w = Writer::new(START, 0, 0);
        w.format("loop:uint64_t timestamp;loop next;");
        w.format("wide:uint64_t timestamp;float[4000000000] x;");
        w.format("many:uint64_t timestamp;part[60000] x;");
        w.format("hollow:uint64_t timestamp;empty[4000000000] x;");
        w.format("empty:");
        w.format("part:uint8_t[64] y;");
        for topic in ["loop", "wide", "many", "hollow"] {
            let id = w.subscribe(topic, 0);
            w.data(id, &[V::U64(START)]);
        }
        let id = small(&mut w);
        w.data(id, &[V::U64(START), V::F(1.0)]);
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.messages().len(), 1);
        assert_eq!(log.skipped(), 0);
    }

    #[test]
    fn instances_are_told_apart() {
        let mut w = Writer::new(START, 0, 0);
        w.format("sensor_gps:uint64_t timestamp;int32_t lat;int32_t lon;int32_t alt;uint8_t fix_type;");
        for multi in 0..2u8 {
            let id = w.subscribe("sensor_gps", multi);
            for fix in [2, 3] {
                w.data(id, &[V::U64(START + 1), V::I32(400_000_000), V::I32(100_000_000), V::I32(50_000), V::U8(fix)]);
            }
        }
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(
            log.messages().iter().map(|m| (m.name.clone(), m.instance)).collect::<Vec<_>>(),
            [("sensor_gps[0]".into(), Some(0)), ("sensor_gps[1]".into(), Some(1))]
        );
        let paths = log.paths(100);
        assert_eq!(paths.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["GPS 1", "GPS 2"]);
        assert_eq!(paths[0].lat.len(), 1, "without a 3D fix: not on the path");
        assert!((paths[0].lat[0] - 40.0).abs() < 1e-9 && paths[0].alt[0] == 50.0);
    }

    #[test]
    fn positions_of_newer_logs_are_in_degrees_and_give_the_utc_start() {
        let mut w = Writer::new(START, 0, 0);
        w.format("sensor_gps:uint64_t timestamp;uint64_t time_utc_usec;double latitude_deg;double longitude_deg;double altitude_msl_m;uint8_t fix_type;");
        let id = w.subscribe("sensor_gps", 0);
        let utc = 1_765_000_000_000_000;
        // Logged before the log started: its time doesn't tell when that was.
        w.data(id, &[V::U64(START - 900_000), V::U64(utc), V::D(1.0), V::D(2.0), V::D(3.0), V::U8(3)]);
        w.data(
            id,
            &[V::U64(START + 2_000_000), V::U64(utc + 2_000_000), V::D(1.0), V::D(2.0), V::D(3.0), V::U8(3)],
        );
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.paths(10)[0].alt, [3.0, 3.0]);
        assert_eq!(log.start_utc_ms(), Some(utc as f64 / 1000.0));
        assert_eq!(log.duration(), 2.0);
    }

    #[test]
    fn params_with_defaults_and_changes() {
        let mut w = Writer::new(START, 1, 0);
        w.param("A_INT", V::I32(7));
        w.param("B_FLOAT", V::F(1.5));
        w.param_default(1, "A_INT", V::I32(1));
        w.param_default(3, "B_FLOAT", V::F(1.0));
        let id = small(&mut w);
        w.data(id, &[V::U64(START + 1_000_000), V::F(0.0)]);
        w.param("A_INT", V::I32(8));
        let log = Log::parse(w.finish()).unwrap();
        let p = log.params();
        assert_eq!((p[0].name.as_str(), p[0].value, p[0].first), ("A_INT", 8.0, Some(7.0)));
        assert_eq!((p[1].name.as_str(), p[1].value, p[1].default), ("B_FLOAT", 1.5, Some(1.0)));
        assert_eq!(log.param_records()[2].time_us, START as i64 + 1_000_000, "when it changed");
    }

    #[test]
    fn texts_have_their_severity_and_no_terminal_colors() {
        let mut w = Writer::new(START, 0, 0);
        w.text(6, START + 2, "\u{1b}[32mReady for takeoff!\u{1b}[0m");
        w.text(3, START + 1, "Bad");
        // Tagged: a source number before the time.
        w.message(b'C', &[&[b'4', 1, 0], &(START + 3).to_le_bytes()[..], b"tagged"].concat());
        let texts = Log::parse(w.finish()).unwrap().texts();
        assert_eq!(
            texts.iter().map(|t| (t.severity, t.text.as_str())).collect::<Vec<_>>(),
            [(Some(3), "Bad"), (Some(6), "Ready for takeoff!"), (Some(4), "tagged")]
        );
    }

    #[test]
    fn mission_items_reached_in_both_layouts() {
        for old in [false, true] {
            let mut w = Writer::new(START, 0, 0);
            w.format(if old {
                "mission_result:uint64_t timestamp;uint32_t seq_reached;bool reached;"
            } else {
                "mission_result:uint64_t timestamp;int32_t seq_reached;"
            });
            w.format("navigator_mission_item:uint64_t timestamp;uint16_t sequence_current;uint16_t nav_cmd;");
            let (m, item) = (w.subscribe("mission_result", 0), w.subscribe("navigator_mission_item", 0));
            w.data(item, &[V::U64(START), V::U16(0), V::U16(22)]);
            let mut result = |t: u64, seq: Option<u32>| {
                let t = V::U64(START + t);
                match (old, seq) {
                    (true, s) => w.data(m, &[t, V::U32(s.unwrap_or(0)), V::U8(s.is_some().into())]),
                    (false, s) => w.data(m, &[t, V::I32(s.map_or(-1, |s| s as i32))]),
                }
            };
            result(1, None);
            result(2, Some(0));
            result(3, Some(0));
            result(4, Some(1));
            let events = Log::parse(w.finish()).unwrap().mission_events();
            assert_eq!(
                events.iter().map(|e| (e.seq, e.command, e.reached)).collect::<Vec<_>>(),
                [(0, Some(22), true), (1, None, true)],
                "old: {old}"
            );
        }
    }

    #[test]
    fn data_appended_after_a_cut_message_is_read() {
        let mut w = Writer::new(START, 0, 1);
        let id = small(&mut w);
        w.data(id, &[V::U64(START), V::F(1.0)]);
        w.raw(&[200, 0, b'D', 1, 2]); // cut off
        w.append_here();
        w.data(id, &[V::U64(START + 1), V::F(2.0)]);
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.values("thing.x").unwrap().value, [1.0, 2.0]);
        assert_eq!(log.skipped(), 5);
    }

    #[test]
    fn a_format_newer_than_this_reader_is_refused() {
        let mut w = Writer::new(START, 0, 2);
        let id = small(&mut w);
        w.data(id, &[V::U64(START), V::F(1.0)]);
        assert!(Log::parse(w.finish()).unwrap_err().contains("newer"));
        assert!(Log::parse(b"not a log".to_vec()).is_err());
        assert!(Log::parse(MAGIC.to_vec()).is_err());
        assert!(Log::parse(Writer::new(START, 0, 0).finish()).unwrap_err().contains("no data"));
    }

    #[test]
    fn damage_is_skipped_with_and_without_a_sync_message() {
        for sync in [true, false] {
            let mut w = Writer::new(START, 0, 0);
            let id = small(&mut w);
            w.data(id, &[V::U64(START), V::F(1.0)]);
            w.raw(&[0xFF; 50]);
            if sync {
                w.sync();
            }
            for i in 1..5 {
                w.data(id, &[V::U64(START + i), V::F(2.0)]);
            }
            let log = Log::parse(w.finish()).unwrap();
            assert_eq!(log.values("thing.x").unwrap().value.len(), 5, "sync: {sync}");
            assert_eq!(log.skipped(), 50, "sync: {sync}");
        }
    }

    #[test]
    fn messages_of_later_versions_are_passed_over() {
        let mut w = Writer::new(START, 0, 0);
        let id = small(&mut w);
        w.data(id, &[V::U64(START), V::F(1.0)]);
        w.message(b'X', b"new");
        w.message(b'X', b"newer");
        w.data(id, &[V::U64(START + 1), V::F(2.0)]);
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.values("thing.x").unwrap().value, [1.0, 2.0]);
        assert_eq!(log.skipped(), 0);
    }

    #[test]
    fn no_damage_makes_it_panic() {
        let mut w = Writer::new(START, 1, 0);
        w.info_text("sys_name", "PX4");
        w.param("A", V::I32(7));
        let id = small(&mut w);
        w.format("vehicle_status:uint64_t timestamp;uint8_t nav_state;");
        let status = w.subscribe("vehicle_status", 0);
        for i in 0..6 {
            w.data(id, &[V::U64(START + i), V::F(1.0)]);
            w.data(status, &[V::U64(START + i), V::U8(3)]);
            w.text(6, START + i, "text");
        }
        w.sync();
        let good = w.finish();
        let look = |bytes: Vec<u8>| {
            if let Ok(log) = Log::parse(bytes) {
                for m in log.messages() {
                    for f in &m.fields {
                        log.values(&format!("{}.{}", m.name, f.name));
                    }
                }
                let _ = (
                    log.params(),
                    log.texts(),
                    log.nav_states(),
                    log.paths(10),
                    log.mission_events(),
                    log.start_utc_ms(),
                    log.duration(),
                );
            }
        };
        for cut in 0..good.len() {
            look(good[..cut].to_vec());
        }
        for at in 0..good.len() {
            for value in [0, 1, 0x7F, 0xFF, b'D'] {
                let mut bytes = good.clone();
                bytes[at] = value;
                look(bytes);
            }
        }
    }
}
