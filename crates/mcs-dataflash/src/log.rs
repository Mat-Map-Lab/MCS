//! Reading a DataFlash log: one pass over the file finds every message and its time; what the
//! LOGS screen shows (messages and fields, parameters, texts, flight modes, flight paths) is read
//! from that index, and a field's values are decoded when first asked for.
//!
//! Values are what the log holds, scaled only as its format letter says (`c` hundredths, `L`
//! degrees × 10⁷…), as Mission Planner and pymavlink show them: the log is the vehicle's record,
//! so it is never converted. A field's unit (FMTU) is given only where that is the value's unit.

use crate::codes;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use serde::Serialize;

const HEAD1: u8 = 0xA3;
const HEAD2: u8 = 0x95;
/// FMT: the layout of a message type (its own layout is fixed).
pub const FMT_ID: u8 = 128;
const FMT_LEN: usize = 89;

/// A field of a message, as its FMT gives it.
#[derive(Debug, Clone)]
struct Column {
    name: String,
    /// The format letter (`f`, `Q`, `L`…).
    kind: u8,
    /// Where it starts in the message, after the 3-byte header.
    offset: usize,
}

#[derive(Debug, Clone)]
struct Format {
    name: String,
    /// Bytes of the whole message, header included.
    len: usize,
    columns: Vec<Column>,
}

impl Format {
    fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == name)
    }

    /// The same message layout (length, names, columns).
    fn same_layout(&self, other: &Format) -> bool {
        self.len == other.len
            && self.name == other.name
            && self.columns.len() == other.columns.len()
            && self
                .columns
                .iter()
                .zip(&other.columns)
                .all(|(a, b)| a.name == b.name && a.kind == b.kind && a.offset == b.offset)
    }

    /// A column's bytes in the message at `o` (never past the message's end).
    fn bytes_of<'a>(&self, bytes: &'a [u8], o: usize, c: &Column) -> &'a [u8] {
        let start = (o + 3 + c.offset).min(o + self.len);
        let end = (start + size_of(c.kind).unwrap_or(0)).min(o + self.len).min(bytes.len());
        bytes.get(start.min(end)..end).unwrap_or_default()
    }
}

/// Bytes a format letter takes; None: a letter we don't know (the rest of the message is skipped).
fn size_of(kind: u8) -> Option<usize> {
    Some(match kind {
        b'b' | b'B' | b'M' => 1,
        b'h' | b'H' | b'c' | b'C' => 2,
        b'i' | b'I' | b'f' | b'e' | b'E' | b'L' | b'n' => 4,
        b'd' | b'q' | b'Q' => 8,
        b'N' => 16,
        b'Z' | b'a' => 64,
        _ => return None,
    })
}

/// A field that is one number (not text or an array).
fn is_number(kind: u8) -> bool {
    !matches!(kind, b'n' | b'N' | b'Z' | b'a')
}

/// The scale the format letter itself carries.
fn implied_scale(kind: u8) -> f64 {
    match kind {
        b'c' | b'C' | b'e' | b'E' => 0.01,
        b'L' => 1e-7,
        _ => 1.0,
    }
}

/// NaN: no number, or the record ends before it.
fn read_number(b: &[u8], kind: u8) -> f64 {
    let raw = match kind {
        b'b' => b.first().map(|v| *v as i8 as f64),
        b'B' | b'M' => b.first().map(|v| *v as f64),
        b'h' | b'c' => b.first_chunk().map(|v| i16::from_le_bytes(*v) as f64),
        b'H' | b'C' => b.first_chunk().map(|v| u16::from_le_bytes(*v) as f64),
        b'i' | b'e' | b'L' => b.first_chunk().map(|v| i32::from_le_bytes(*v) as f64),
        b'I' | b'E' => b.first_chunk().map(|v| u32::from_le_bytes(*v) as f64),
        b'f' => b.first_chunk().map(|v| f32::from_le_bytes(*v) as f64),
        b'd' => b.first_chunk().map(|v| f64::from_le_bytes(*v)),
        b'q' => b.first_chunk().map(|v| i64::from_le_bytes(*v) as f64),
        b'Q' => b.first_chunk().map(|v| u64::from_le_bytes(*v) as f64),
        _ => None,
    };
    raw.map_or(f64::NAN, |v| v * implied_scale(kind))
}

/// Text up to its first NUL.
fn read_text(b: &[u8]) -> String {
    let text = b.split(|&c| c == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).trim().to_string()
}

/// The messages of one type, or of one instance of it (GPS[1]: the second GPS).
#[derive(Debug)]
struct Group {
    /// "GPS", or "GPS[1]" for a type whose messages carry an instance.
    name: String,
    msg: u8,
    instance: Option<i64>,
    /// Where each message starts in the file.
    offsets: Vec<usize>,
    /// Each message's time (µs since boot; a message without one: the time last seen).
    times: Vec<i64>,
}

/// A field of a message type as the LOGS screen lists it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewField {
    pub name: String,
    /// Its unit (FMTU), when the value is in it as shown (no other multiplier).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// A message type, or one instance of it, and its fields that are numbers (time left out).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMessage {
    /// "GPS", or "GPS[1]" for its second instance: the start of its fields' series ids
    /// ("GPS[1].Alt").
    pub name: String,
    /// The message type ("GPS").
    pub kind: String,
    pub instance: Option<i64>,
    /// How many there are.
    pub count: u64,
    pub fields: Vec<ReviewField>,
}

/// A parameter as the log recorded it (PARM): its last value.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewParam {
    pub name: String,
    pub value: f64,
    /// The firmware's default, in logs that record it.
    pub default: Option<f64>,
    /// Its value when the log started, if it changed during the log.
    pub first: Option<f64>,
}

/// A text the vehicle sent or logged (MSG; a .tlog's STATUSTEXT).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewText {
    /// Seconds from the start of the log.
    pub time: f64,
    pub text: String,
    /// 0 emergency … 7 debug (MAV_SEVERITY), when the log says (a .tlog's STATUSTEXT; a .bin
    /// linked to one).
    pub severity: Option<u8>,
}

/// A flight mode change (MODE).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMode {
    /// Seconds from the start of the log.
    pub time: f64,
    /// The firmware's mode number.
    pub number: u32,
    /// Its name, for the firmware that wrote the log ("Mode 7" when not known).
    pub name: String,
}

/// A position track: a GPS, or the EKF's estimate (POS), thinned to at most the points asked
/// for. Same length arrays.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPath {
    /// The message it comes from ("GPS", "GPS[1]", "POS").
    pub name: String,
    /// What it is ("GPS 1", "EKF position").
    pub label: String,
    /// Seconds from the start of the log.
    pub time: Vec<f64>,
    /// Degrees.
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    /// Meters above sea level, as logged.
    pub alt: Vec<f64>,
}

/// A mission item as the vehicle stored it (CMD).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMissionItem {
    /// Its number (ArduPilot: 0 is home).
    pub seq: u32,
    /// It is the home position, not an item flown to.
    pub home: bool,
    /// The MAVLink command (16: waypoint).
    pub command: u16,
    /// The command's short name, as PLAN shows it ("WAYPOINT"; filled in by the app).
    pub name: String,
    /// Degrees; None for a command with no position (or 0, 0).
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// Meters, in the item's frame.
    pub alt: f64,
}

/// A mission item starting (MISE; older logs: the "Mission: 3 WP" text): for a waypoint, the
/// moment the one before it was reached.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMissionEvent {
    /// Seconds from the start of the log.
    pub time: f64,
    pub seq: u32,
    /// The MAVLink command, when the log says.
    pub command: Option<u16>,
    /// Its short name ("WAYPOINT"; from the text in older logs).
    pub name: String,
    /// Where the vehicle was then (the EKF's position, else the GPS's).
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// The vehicle said it reached the item (a .tlog's MISSION_ITEM_REACHED); false: the item
    /// started (MISE).
    pub reached: bool,
}

/// One field's values: times (seconds from the start of the log) and values, same length.
#[derive(Debug, Clone)]
pub struct Values {
    pub time: Vec<f64>,
    pub value: Vec<f64>,
}

/// One message of the log, as [`Log::records`] gives them: its type, time and fields (values as
/// [`Log::values`] gives them, scaled only as the format letter says).
#[derive(Clone, Copy)]
pub struct Record<'a> {
    log: &'a Log,
    offset: usize,
    format: &'a Format,
    instance: Option<i64>,
    time_us: i64,
}

impl<'a> Record<'a> {
    /// The message type ("GPS").
    pub fn kind(&self) -> &'a str {
        &self.format.name
    }

    /// Which GPS, battery… (FMTU's instance column), for types that have one.
    pub fn instance(&self) -> Option<i64> {
        self.instance
    }

    /// µs since boot (a message without a time: the time last seen before it).
    pub fn time_us(&self) -> i64 {
        self.time_us
    }

    /// A number field; None when the type has no such field or the value isn't a number.
    pub fn number(&self, field: &str) -> Option<f64> {
        self.log.number_of(self.offset, self.format, field).filter(|v| v.is_finite())
    }

    /// A text field, up to its first NUL.
    pub fn text(&self, field: &str) -> Option<String> {
        self.log.text_of(self.offset, self.format, field)
    }
}

/// A DataFlash log read into memory and indexed.
pub struct Log {
    bytes: Vec<u8>,
    formats: HashMap<u8, Format>,
    groups: Vec<Group>,
    by_name: HashMap<String, usize>,
    /// Units per (message type, column) from FMTU / UNIT / MULT.
    units: HashMap<(u8, usize), String>,
    /// Per message type: the column holding its instance (FMTU's `#`).
    instance_cols: HashMap<u8, usize>,
    start_us: i64,
    end_us: i64,
    skipped: u64,
    cache: Mutex<HashMap<(usize, usize), Arc<Values>>>,
}

impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Log")
            .field("bytes", &self.bytes.len())
            .field("groups", &self.groups.len())
            .finish()
    }
}

fn fmt_of_fmt() -> Format {
    // Type B, Length B, Name n, Format N, Columns Z.
    let columns = [("Type", b'B'), ("Length", b'B'), ("Name", b'n'), ("Format", b'N'), ("Columns", b'Z')];
    let mut offset = 0;
    let columns = columns
        .iter()
        .map(|&(name, kind)| {
            let c = Column {
                name: name.into(),
                kind,
                offset,
            };
            offset += size_of(kind).unwrap_or_default();
            c
        })
        .collect();
    Format {
        name: "FMT".into(),
        len: FMT_LEN,
        columns,
    }
}

/// A format from an FMT message's body; None if it makes no sense.
fn parse_fmt(body: &[u8]) -> Option<(u8, Format)> {
    let body = body.first_chunk::<86>()?;
    let (id, len) = (body[0], body[1] as usize);
    let name = read_text(&body[2..6]);
    let letters = read_text(&body[6..22]);
    let names = read_text(&body[22..86]);
    if len < 3 || name.is_empty() || id == FMT_ID {
        return None;
    }
    let mut columns = Vec::new();
    let mut offset = 0;
    for (kind, name) in letters.bytes().zip(names.split(',')) {
        let Some(size) = size_of(kind) else { break };
        if 3 + offset + size > len {
            break;
        }
        columns.push(Column {
            name: name.trim().to_string(),
            kind,
            offset,
        });
        offset += size;
    }
    Some((id, Format { name, len, columns }))
}

impl Log {
    /// Read a log from its bytes. Damaged stretches are skipped (counted in [`Log::skipped`]);
    /// a file with no messages at all is an error.
    pub fn parse(bytes: Vec<u8>) -> Result<Log, String> {
        let mut formats: HashMap<u8, Format> = HashMap::from([(FMT_ID, fmt_of_fmt())]);
        // Per message type: offsets and times, in file order.
        let mut found: BTreeMap<u8, (Vec<usize>, Vec<i64>)> = BTreeMap::new();
        let mut time_col: HashMap<u8, Option<(usize, u8, f64)>> = HashMap::new();
        let (mut pos, mut skipped, mut last_time, mut messages) = (0usize, 0u64, 0i64, 0u64);
        let n = bytes.len();
        while let Some(&[head1, head2, id]) = bytes.get(pos..).and_then(|b| b.first_chunk()) {
            if head1 != HEAD1 || head2 != HEAD2 {
                pos += 1;
                skipped += 1;
                continue;
            }
            let Some(len) = formats.get(&id).map(|f| f.len) else {
                pos += 1;
                skipped += 1;
                continue;
            };
            let Some(body) = bytes.get(pos + 3..pos + len) else {
                skipped += (n - pos) as u64; // cut off at the end (the board lost power)
                break;
            };
            if id == FMT_ID {
                // A type's records are read with the layout they were found under: a different
                // layout for a type already seen is damage (logs repeat identical FMTs).
                match parse_fmt(body) {
                    Some((t, f)) if !found.contains_key(&t) || formats.get(&t).is_some_and(|old| old.same_layout(&f)) => {
                        time_col.remove(&t);
                        formats.insert(t, f);
                        messages += 1;
                    }
                    _ => skipped += len as u64,
                }
            } else {
                let tc = *time_col.entry(id).or_insert_with(|| {
                    let f = formats.get(&id)?;
                    let us = f.column("TimeUS").map(|i| (i, 1.0));
                    let (i, scale) = us.or_else(|| f.column("TimeMS").map(|i| (i, 1000.0)))?;
                    let c = f.columns.get(i)?;
                    Some((c.offset, c.kind, scale))
                });
                if let Some((offset, kind, scale)) = tc {
                    let t = read_number(body.get(offset..).unwrap_or_default(), kind) * scale;
                    if t.is_finite() && t > 0.0 {
                        last_time = t as i64;
                    }
                }
                let e = found.entry(id).or_default();
                e.0.push(pos);
                e.1.push(last_time);
                messages += 1;
            }
            pos += len;
        }
        if messages == 0 {
            return Err("not an ArduPilot DataFlash log (.bin): no log messages found".into());
        }
        let mut log = Log {
            bytes,
            formats,
            groups: Vec::new(),
            by_name: HashMap::new(),
            units: HashMap::new(),
            instance_cols: HashMap::new(),
            start_us: 0,
            end_us: 0,
            skipped,
            cache: Mutex::default(),
        };
        // Units and instances (FMTU may come after a type's first messages, so they are applied
        // now that the whole file is known).
        log.instance_cols = log.read_units(&found);
        let instance_col = log.instance_cols.clone();
        for (id, (offsets, times)) in found {
            let Some(f) = log.formats.get(&id) else { continue };
            let name = f.name.clone();
            match instance_col.get(&id).and_then(|&i| f.columns.get(i)).cloned() {
                Some(col) if is_number(col.kind) => {
                    let mut split: BTreeMap<i64, (Vec<usize>, Vec<i64>)> = BTreeMap::new();
                    for (o, t) in offsets.into_iter().zip(times) {
                        let v = read_number(log.bytes.get(o + 3 + col.offset..).unwrap_or_default(), col.kind) as i64;
                        let e = split.entry(v).or_default();
                        e.0.push(o);
                        e.1.push(t);
                    }
                    for (inst, (offsets, times)) in split {
                        log.groups.push(Group {
                            name: format!("{name}[{inst}]"),
                            msg: id,
                            instance: Some(inst),
                            offsets,
                            times,
                        });
                    }
                }
                _ => log.groups.push(Group {
                    name,
                    msg: id,
                    instance: None,
                    offsets,
                    times,
                }),
            }
        }
        log.groups.sort_by(|a, b| a.name.cmp(&b.name));
        log.by_name = log.groups.iter().enumerate().map(|(i, g)| (g.name.clone(), i)).collect();
        let times = log.groups.iter().flat_map(|g| g.times.iter().copied()).filter(|&t| t > 0);
        let (lo, hi) = times.fold((i64::MAX, i64::MIN), |(lo, hi), t| (lo.min(t), hi.max(t)));
        if lo <= hi {
            (log.start_us, log.end_us) = (lo, hi);
        }
        Ok(log)
    }

    /// Read a log file from disk.
    pub fn open(path: &std::path::Path) -> Result<Log, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Log::parse(bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Fills `units` from FMTU / UNIT / MULT; returns each type's instance column.
    fn read_units(&mut self, found: &BTreeMap<u8, (Vec<usize>, Vec<i64>)>) -> HashMap<u8, usize> {
        let mut unit_names: HashMap<u8, String> = HashMap::new();
        let mut mults: HashMap<u8, f64> = HashMap::new();
        let mut fmtu: HashMap<u8, (String, String)> = HashMap::new();
        for (id, (offsets, _)) in found {
            let Some(f) = self.formats.get(id) else { continue };
            let col = |name: &str| f.columns.get(f.column(name)?);
            let field = |o: usize, c: &Column| f.bytes_of(&self.bytes, o, c);
            // A number column wide enough for its kind; a text column of at least `n` bytes.
            let num = |c: &Column| size_of(c.kind).is_some_and(|w| is_number(c.kind) && w > 0);
            let text = |c: &Column, n: usize| !is_number(c.kind) && size_of(c.kind).is_some_and(|w| w >= n);
            match f.name.as_str() {
                "UNIT" => {
                    if let (Some(i), Some(l)) = (col("Id"), col("Label"))
                        && num(i)
                        && text(l, 1)
                    {
                        for &o in offsets {
                            if let Some(&id) = field(o, i).first() {
                                unit_names.insert(id, read_text(field(o, l)));
                            }
                        }
                    }
                }
                "MULT" => {
                    if let (Some(i), Some(m)) = (col("Id"), col("Mult"))
                        && num(i)
                        && num(m)
                    {
                        for &o in offsets {
                            if let Some(&id) = field(o, i).first() {
                                mults.insert(id, read_number(field(o, m), m.kind));
                            }
                        }
                    }
                }
                "FMTU" => {
                    if let (Some(t), Some(u), Some(m)) = (col("FmtType"), col("UnitIds"), col("MultIds")) {
                        if !(num(t) && text(u, 1) && text(m, 1)) {
                            continue;
                        }
                        for &o in offsets {
                            let ty = read_number(field(o, t), t.kind) as u8;
                            fmtu.insert(ty, (read_text(field(o, u)), read_text(field(o, m))));
                        }
                    }
                }
                _ => {}
            }
        }
        let mut instance = HashMap::new();
        for (ty, (units, mult_ids)) in fmtu {
            let Some(f) = self.formats.get(&ty) else { continue };
            for (i, c) in f.columns.iter().enumerate() {
                let (u, m) = (units.as_bytes().get(i).copied(), mult_ids.as_bytes().get(i).copied());
                if u == Some(b'#') {
                    instance.insert(ty, i);
                    continue;
                }
                let Some(label) = u.and_then(|u| unit_names.get(&u)).filter(|l| !l.is_empty()) else {
                    continue;
                };
                // The unit is the shown value's only when no other multiplier applies: none ('-',
                // 0), 1 or unknown, or the one the format letter already applied.
                let mult = m.and_then(|m| mults.get(&m)).copied().unwrap_or(0.0);
                let scale = implied_scale(c.kind);
                let neutral = mult == 0.0 || (mult - 1.0).abs() < 1e-12 || (scale != 1.0 && ((mult - scale) / scale).abs() < 1e-6);
                if neutral {
                    self.units.insert((ty, i), label.clone());
                }
            }
        }
        instance
    }

    /// Bytes of damaged or cut-off data skipped.
    pub fn skipped(&self) -> u64 {
        self.skipped
    }

    /// Seconds from the first to the last timed message.
    pub fn duration(&self) -> f64 {
        (self.end_us - self.start_us) as f64 / 1e6
    }

    fn seconds(&self, us: i64) -> f64 {
        (us - self.start_us) as f64 / 1e6
    }

    /// µs since boot of the first timed message (the log's time 0 in seconds-from-start values).
    pub fn start_us(&self) -> i64 {
        self.start_us
    }

    /// The messages of the types named (all of them when `kinds` is empty; FMT never), in time
    /// order, equal times in file order: what playing the log back goes through.
    pub fn records(&self, kinds: &[&str]) -> Vec<Record<'_>> {
        let mut out: Vec<Record<'_>> = self
            .grouped()
            .filter(|(_, f)| kinds.is_empty() || kinds.contains(&f.name.as_str()))
            .flat_map(|(g, format)| {
                g.offsets.iter().zip(&g.times).map(move |(&offset, &time_us)| Record {
                    log: self,
                    offset,
                    format,
                    instance: g.instance,
                    time_us,
                })
            })
            .collect();
        out.sort_by_key(|r| (r.time_us, r.offset));
        out
    }

    /// Every message type (instances apart) with its number fields, by name.
    pub fn messages(&self) -> Vec<ReviewMessage> {
        self.grouped()
            .map(|(g, f)| {
                let fields = f
                    .columns
                    .iter()
                    .enumerate()
                    .filter(|(i, c)| is_number(c.kind) && c.name != "TimeUS" && c.name != "TimeMS" && self.instance_cols.get(&g.msg) != Some(i))
                    .map(|(i, c)| ReviewField {
                        name: c.name.clone(),
                        unit: self.units.get(&(g.msg, i)).cloned(),
                    })
                    .collect();
                ReviewMessage {
                    name: g.name.clone(),
                    kind: f.name.clone(),
                    instance: g.instance,
                    count: g.offsets.len() as u64,
                    fields,
                }
            })
            .collect()
    }

    /// A field's values by its id ("GPS[1].Alt", "ATT.Roll"); decoded once, then kept.
    pub fn values(&self, id: &str) -> Option<Arc<Values>> {
        let (group, field) = id.rsplit_once('.')?;
        let gi = *self.by_name.get(group)?;
        let g = self.groups.get(gi)?;
        let f = self.formats.get(&g.msg)?;
        let ci = f.column(field)?;
        let c = f.columns.get(ci)?;
        if !is_number(c.kind) {
            return None;
        }
        if let Some(v) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(&(gi, ci)) {
            return Some(v.clone());
        }
        let mut pairs: Vec<(f64, f64)> = Vec::with_capacity(g.offsets.len());
        for (&o, &t) in g.offsets.iter().zip(&g.times) {
            let v = read_number(f.bytes_of(&self.bytes, o, c), c.kind);
            if v.is_finite() {
                pairs.push((self.seconds(t), v));
            }
        }
        // In time order (a clock reset or a damaged record can step back); equal times keep
        // their file order (stable sort).
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (time, value) = pairs.into_iter().unzip();
        let v = Arc::new(Values { time, value });
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert((gi, ci), v.clone());
        Some(v)
    }

    /// The groups, each with its messages' format.
    fn grouped(&self) -> impl Iterator<Item = (&Group, &Format)> {
        self.groups.iter().filter_map(|g| Some((g, self.formats.get(&g.msg)?)))
    }

    /// Every message of a type (all instances), in file order: its offset and time.
    fn each(&self, kind: &str) -> Vec<(usize, i64, &Format)> {
        let mut out: Vec<_> = self
            .grouped()
            .filter(|(_, f)| f.name == kind)
            .flat_map(|(g, f)| g.offsets.iter().zip(&g.times).map(move |(&o, &t)| (o, t, f)))
            .collect();
        out.sort_by_key(|e| e.0);
        out
    }

    fn text_of(&self, o: usize, f: &Format, name: &str) -> Option<String> {
        let c = f.columns.get(f.column(name)?)?;
        Some(read_text(f.bytes_of(&self.bytes, o, c)))
    }

    /// A text column as logged (not trimmed: a long text's pieces join with their spaces).
    fn raw_text_of(&self, o: usize, f: &Format, name: &str) -> Option<String> {
        let c = f.columns.get(f.column(name)?)?;
        let b = f.bytes_of(&self.bytes, o, c);
        let text = b.split(|&x| x == 0).next().unwrap_or_default();
        Some(String::from_utf8_lossy(text).into_owned())
    }

    fn number_of(&self, o: usize, f: &Format, name: &str) -> Option<f64> {
        let c = f.columns.get(f.column(name)?)?;
        is_number(c.kind).then(|| read_number(f.bytes_of(&self.bytes, o, c), c.kind))
    }

    /// Parameters (PARM), by name: the last value logged, and the first if it changed.
    pub fn params(&self) -> Vec<ReviewParam> {
        let mut out: BTreeMap<String, ReviewParam> = BTreeMap::new();
        for (o, _, f) in self.each("PARM") {
            let (Some(name), Some(value)) = (self.text_of(o, f, "Name"), self.number_of(o, f, "Value")) else {
                continue;
            };
            if name.is_empty() || !value.is_finite() {
                continue;
            }
            let default = self.number_of(o, f, "Default").filter(|d| d.is_finite());
            match out.get_mut(&name) {
                Some(p) => {
                    if p.value != value && p.first.is_none() {
                        p.first = Some(p.value);
                    }
                    p.value = value;
                    p.default = default.or(p.default);
                }
                None => {
                    out.insert(
                        name.clone(),
                        ReviewParam {
                            name,
                            value,
                            default,
                            first: None,
                        },
                    );
                }
            }
        }
        // Changed and back again still changed: `first` stays (it is the value at the start).
        out.into_values().collect()
    }

    /// Texts (MSG) in order. A text longer than one message comes in pieces with the same ID
    /// (not 0) and Seq counting up: joined, at the first piece's time.
    pub fn texts(&self) -> Vec<ReviewText> {
        let mut out: Vec<ReviewText> = Vec::new();
        // ID → (index in out, last Seq) of a text still taking pieces.
        let mut open: HashMap<i64, (usize, i64)> = HashMap::new();
        for (o, t, f) in self.each("MSG") {
            let Some(text) = self.raw_text_of(o, f, "Message") else { continue };
            let id = self.number_of(o, f, "ID").filter(|v| v.is_finite()).map_or(0, |v| v as i64);
            let seq = self.number_of(o, f, "Seq").filter(|v| v.is_finite()).map_or(0, |v| v as i64);
            if id != 0
                && seq > 0
                && let Some(&(i, _)) = open.get(&id).filter(|&&(_, last)| last.checked_add(1) == Some(seq))
                && let Some(started) = out.get_mut(i)
            {
                started.text.push_str(&text);
                open.insert(id, (i, seq));
                continue;
            }
            if id != 0 {
                open.insert(id, (out.len(), seq));
            }
            out.push(ReviewText {
                time: self.seconds(t),
                text,
                severity: None,
            });
        }
        for t in &mut out {
            t.text = t.text.trim().to_string();
        }
        out
    }

    /// Errors (ERR) and events (EV) as texts with a severity, named as ArduPilot names them
    /// ("ERR FAILSAFE_BATT: FAILSAFE_OCCURRED (1)", "EV ARMED"); a number it doesn't name is shown
    /// as the number. In time order.
    pub fn events(&self) -> Vec<ReviewText> {
        let byte = |v: Option<f64>| v.filter(|v| v.is_finite() && (0.0..=255.0).contains(v)).map(|v| v as u8);
        let mut out: Vec<ReviewText> = Vec::new();
        for (o, t, f) in self.each("ERR") {
            let (Some(sub), Some(code)) = (byte(self.number_of(o, f, "Subsys")), byte(self.number_of(o, f, "ECode"))) else {
                continue;
            };
            let name = codes::subsystem(sub).map_or_else(|| format!("subsystem {sub}"), str::to_string);
            let code_name = codes::error_code(sub, code).map_or_else(|| code.to_string(), |c| format!("{c} ({code})"));
            out.push(ReviewText {
                time: self.seconds(t),
                text: format!("ERR {name}: {code_name}"),
                severity: Some(codes::error_severity(code)),
            });
        }
        for (o, t, f) in self.each("EV") {
            let Some(id) = byte(self.number_of(o, f, "Id")) else { continue };
            let name = codes::event(id).map_or_else(|| id.to_string(), str::to_string);
            out.push(ReviewText {
                time: self.seconds(t),
                text: format!("EV {name}"),
                severity: Some(codes::event_severity(id)),
            });
        }
        out.sort_by(|a, b| a.time.total_cmp(&b.time));
        out
    }

    /// The firmware banner ("ArduPlane V4.5.7 (…)"): the first text naming an ArduPilot vehicle.
    pub fn banner(&self) -> Option<String> {
        const NAMES: [&str; 7] = ["ArduPlane", "ArduCopter", "ArduRover", "Rover V", "ArduSub", "Blimp", "AntennaTracker"];
        self.texts().into_iter().map(|t| t.text).find(|t| NAMES.iter().any(|n| t.starts_with(n)))
    }

    /// Flight mode changes (MODE), named by `name` (the firmware's mode number → its name).
    /// In time order (equal times: file order).
    pub fn modes(&self, name: impl Fn(u32) -> String) -> Vec<ReviewMode> {
        let mut out: Vec<ReviewMode> = self
            .each("MODE")
            .into_iter()
            .filter_map(|(o, t, f)| {
                let n = self.number_of(o, f, "ModeNum").or_else(|| self.number_of(o, f, "Mode"))?;
                (n.is_finite() && n >= 0.0).then(|| ReviewMode {
                    time: self.seconds(t),
                    number: n as u32,
                    name: name(n as u32),
                })
            })
            .collect();
        out.sort_by(|a, b| a.time.total_cmp(&b.time));
        out
    }

    /// Position tracks: each GPS (with a 3D fix), then the EKF's estimate (POS), each thinned to
    /// at most `max_points`.
    pub fn paths(&self, max_points: usize) -> Vec<ReviewPath> {
        let mut out = Vec::new();
        let gps: Vec<&Group> = self.grouped().filter(|(_, f)| f.name == "GPS").map(|(g, _)| g).collect();
        for g in &gps {
            let label = match (g.instance.and_then(|i| i.checked_add(1)), gps.len()) {
                (Some(i), n) if n > 1 => format!("GPS {i}"),
                _ => "GPS".to_string(),
            };
            out.extend(self.path_of(g, label, max_points, |o, f| self.number_of(o, f, "Status").is_none_or(|s| s >= 3.0)));
        }
        for (g, _) in self.grouped().filter(|(_, f)| f.name == "POS") {
            out.extend(self.path_of(g, "EKF position".into(), max_points, |_, _| true));
        }
        out
    }

    fn path_of(&self, g: &Group, label: String, max_points: usize, keep: impl Fn(usize, &Format) -> bool) -> Option<ReviewPath> {
        let f = self.formats.get(&g.msg)?;
        f.column("Lat")?;
        let lon_name = if f.column("Lng").is_some() { "Lng" } else { "Lon" };
        let mut p = ReviewPath {
            name: g.name.clone(),
            label,
            time: vec![],
            lat: vec![],
            lon: vec![],
            alt: vec![],
        };
        // The valid positions first (an invalid one doesn't use up a point), in time order.
        let mut valid: Vec<(f64, f64, f64, usize)> = g
            .offsets
            .iter()
            .zip(&g.times)
            .filter(|&(&o, _)| keep(o, f))
            .filter_map(|(&o, &t)| {
                let (lat, lon) = (self.number_of(o, f, "Lat")?, self.number_of(o, f, lon_name)?);
                // 0,0 is what a position reads before there is one.
                let ok = lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat.abs() >= 1e-6 || lon.abs() >= 1e-6);
                ok.then(|| (self.seconds(t), lat, lon, o))
            })
            .collect();
        valid.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stride = valid.len().div_ceil(max_points.max(1)).max(1);
        for (i, &(t, lat, lon, o)) in valid.iter().enumerate() {
            if i % stride != 0 && i + 1 != valid.len() {
                continue;
            }
            p.time.push(t);
            p.lat.push(lat);
            p.lon.push(lon);
            p.alt.push(self.number_of(o, f, "Alt").filter(|a| a.is_finite()).unwrap_or(0.0));
        }
        (!p.time.is_empty()).then_some(p)
    }

    /// The mission as the vehicle last stored it: the last complete list of CMD messages (the
    /// vehicle logs the whole mission when logging starts and when one is uploaded); none
    /// complete: none.
    pub fn mission(&self) -> Vec<ReviewMissionItem> {
        let mut runs: Vec<(Vec<ReviewMissionItem>, f64)> = Vec::new();
        for (o, _, f) in self.each("CMD") {
            let num = |name: &str| self.number_of(o, f, name).filter(|v| v.is_finite());
            let (Some(seq), Some(command)) = (num("CNum"), num("CId")) else { continue };
            let (lat, lon) = (num("Lat").unwrap_or(0.0), num("Lng").unwrap_or(0.0));
            let at = lat.abs() > 1e-6 || lon.abs() > 1e-6;
            let item = ReviewMissionItem {
                seq: seq as u32,
                home: seq == 0.0,
                command: command as u16,
                name: String::new(),
                lat: at.then_some(lat),
                lon: at.then_some(lon),
                alt: num("Alt").unwrap_or(0.0),
            };
            match runs.last_mut() {
                Some((run, _)) if run.last().is_some_and(|l| item.seq > l.seq) => run.push(item),
                _ => runs.push((vec![item], num("CTot").unwrap_or(0.0))),
            }
        }
        // A list cut short (the log ended, or began, in the middle of one) is not the mission.
        let complete = runs.iter().rposition(|(run, total)| run.len() as f64 >= *total);
        complete.map(|i| runs.swap_remove(i).0).unwrap_or_default()
    }

    /// The mission as the vehicle last stored it, as items PLAN can edit: the last complete list
    /// of CMD messages, item 0 (ArduPilot's home) as home. Logs whose CMD has no Frame / Prm1-4
    /// (older firmware): frame "relative to home" and parameters 0, said in the warnings.
    pub fn mission_items(&self) -> (mcs_mission::Mission, Vec<String>) {
        let mut runs: Vec<(Vec<(u32, mcs_mission::MissionItem)>, f64)> = Vec::new();
        let mut guessed = false;
        for (o, _, f) in self.each("CMD") {
            let num = |name: &str| self.number_of(o, f, name);
            let fin = |name: &str| num(name).filter(|v| v.is_finite());
            let (Some(seq), Some(command)) = (fin("CNum"), fin("CId")) else { continue };
            let frame = fin("Frame");
            guessed |= frame.is_none();
            let item = mcs_mission::MissionItem {
                command: command as u16,
                frame: frame.map(|v| v as u8).unwrap_or(if seq == 0.0 { 0 } else { 3 }),
                param1: num("Prm1").unwrap_or(0.0),
                param2: num("Prm2").unwrap_or(0.0),
                param3: num("Prm3").unwrap_or(0.0),
                param4: num("Prm4").unwrap_or(0.0),
                x: fin("Lat").unwrap_or(0.0),
                y: fin("Lng").unwrap_or(0.0),
                z: fin("Alt").unwrap_or(0.0),
                autocontinue: true,
            };
            let seq = seq as u32;
            let total = fin("CTot").unwrap_or(0.0);
            // A list goes on only with the next item of the same list: a later list whose start
            // was lost never completes an earlier one.
            match runs.last_mut() {
                Some((run, t)) if *t == total && run.last().is_some_and(|(l, _)| seq == l + 1) => run.push((seq, item)),
                _ => runs.push((vec![(seq, item)], total)),
            }
        }
        let complete = runs
            .iter()
            .rposition(|(run, total)| run.first().is_some_and(|(s, _)| *s == 0) && run.len() as f64 >= *total);
        let mut m = mcs_mission::Mission::default();
        let Some(i) = complete else {
            return (m, vec!["The log holds no complete mission (CMD messages).".into()]);
        };
        for (seq, item) in runs.swap_remove(i).0 {
            if seq == 0 {
                m.home = Some(item);
            } else {
                m.items.push(item);
            }
        }
        let mut warn = Vec::new();
        if guessed {
            warn.push("This log's CMD messages have no frame or parameters (older firmware): altitudes taken as relative to home, parameters as 0.".into());
        }
        (m, warn)
    }

    /// Mission items as they started (MISE), each with where the vehicle was; logs without MISE:
    /// from the "Mission: 3 WP" texts.
    pub fn mission_events(&self) -> Vec<ReviewMissionEvent> {
        let mut out: Vec<ReviewMissionEvent> = self
            .each("MISE")
            .into_iter()
            .filter_map(|(o, t, f)| {
                let seq = self.number_of(o, f, "CNum").filter(|v| v.is_finite())?;
                let command = self.number_of(o, f, "CId").filter(|v| v.is_finite()).map(|c| c as u16);
                Some(ReviewMissionEvent {
                    time: self.seconds(t),
                    seq: seq as u32,
                    command,
                    name: String::new(),
                    lat: None,
                    lon: None,
                    reached: false,
                })
            })
            .collect();
        if out.is_empty() {
            out = self
                .texts()
                .into_iter()
                .filter_map(|t| {
                    let rest = t.text.strip_prefix("Mission: ")?;
                    let (n, name) = rest.split_once(' ').unwrap_or((rest, ""));
                    Some(ReviewMissionEvent {
                        time: t.time,
                        seq: n.parse().ok()?,
                        command: None,
                        name: name.trim().to_string(),
                        lat: None,
                        lon: None,
                        reached: false,
                    })
                })
                .collect();
        }
        // Where the vehicle was: the last full-rate position (each record's own latitude and
        // longitude) at or before the moment, the EKF's, else the GPS's; none before it: unknown.
        let tracks = [self.positions("POS"), self.positions("GPS")];
        for e in &mut out {
            let at = tracks.iter().find_map(|track| {
                let i = track.partition_point(|p| p.0 <= e.time);
                track.get(i.checked_sub(1)?).map(|p| (p.1, p.2))
            });
            if let Some((la, lo)) = at {
                (e.lat, e.lon) = (Some(la), Some(lo));
            }
        }
        out
    }

    /// A message type's positions (time, lat, lon), both from the same record and valid, in time
    /// order (GPS: the first receiver's).
    fn positions(&self, kind: &str) -> Vec<(f64, f64, f64)> {
        let mut out: Vec<(f64, f64, f64)> = self
            .each(kind)
            .into_iter()
            .filter(|&(o, _, f)| self.number_of(o, f, "I").is_none_or(|i| i == 0.0))
            .filter_map(|(o, t, f)| {
                let (la, lo) = (self.number_of(o, f, "Lat")?, self.number_of(o, f, "Lng")?);
                let valid = la.is_finite() && lo.is_finite() && la.abs() <= 90.0 && lo.abs() <= 180.0 && (la.abs() > 1e-6 || lo.abs() > 1e-6);
                valid.then(|| (self.seconds(t), la, lo))
            })
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// When the log started (UTC, ms since 1970), from the first GPS time in it.
    pub fn start_utc_ms(&self) -> Option<f64> {
        const GPS_EPOCH_MS: f64 = 315_964_800_000.0; // 1980-01-06
        const LEAP_MS: f64 = 18_000.0; // GPS - UTC since 2017
        for (o, t, f) in self.each("GPS") {
            let (Some(week), Some(ms)) = (self.number_of(o, f, "GWk"), self.number_of(o, f, "GMS")) else {
                return None;
            };
            if week > 0.0 {
                return Some(GPS_EPOCH_MS + week * 604_800_000.0 + ms - LEAP_MS - (t - self.start_us) as f64 / 1000.0);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::Writer;

    fn sample() -> Log {
        let mut w = Writer::new();
        w.units();
        let gps = w.format("GPS", "QBBIHLLf", "TimeUS,I,Status,GMS,GWk,Lat,Lng,Alt", Some(("s#-s-DUm", "F--C-GG0")));
        let att = w.format("ATT", "Qcf", "TimeUS,Roll,Pitch", Some(("sdd", "FB0")));
        let parm = w.format("PARM", "QNff", "TimeUS,Name,Value,Default", None);
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        let mode = w.format("MODE", "QMBB", "TimeUS,Mode,ModeNum,Rsn", None);
        w.msg(msg, &[W::Q(1_000_000), W::Z("ArduPlane V4.5.7 (abcdef)")]);
        w.msg(parm, &[W::Q(1_000_000), W::N("RLL_RATE_P"), W::F(0.1), W::F(0.08)]);
        w.msg(mode, &[W::Q(1_500_000), W::B(5), W::B(5), W::B(1)]);
        for i in 0..10u64 {
            let t = 2_000_000 + i * 100_000;
            for inst in 0..2u8 {
                w.msg(
                    gps,
                    &[
                        W::Q(t),
                        W::B(inst),
                        W::B(3),
                        W::I(100_000 + i as u32 * 100),
                        W::H(2300),
                        W::L(415_000_000 + i as i32),
                        W::L(-876_000_000),
                        W::F(200.0 + inst as f32),
                    ],
                );
            }
            w.msg(att, &[W::Q(t), W::C(i as i16 * 150), W::F(1.5)]);
        }
        w.msg(parm, &[W::Q(3_500_000), W::N("RLL_RATE_P"), W::F(0.12), W::F(0.08)]);
        Log::parse(w.finish()).unwrap()
    }
    use crate::synth::Value as W;

    #[test]
    fn reads_messages_instances_and_units() {
        let log = sample();
        let names: Vec<_> = log.messages().into_iter().map(|m| m.name).collect();
        assert!(names.contains(&"GPS[0]".to_string()) && names.contains(&"GPS[1]".to_string()), "{names:?}");
        let gps = log.messages().into_iter().find(|m| m.name == "GPS[1]").unwrap();
        assert_eq!(gps.count, 10);
        let fields: Vec<_> = gps.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(fields, ["Status", "GMS", "GWk", "Lat", "Lng", "Alt"], "instance and time columns left out");
        let unit = |n: &str| gps.fields.iter().find(|f| f.name == n).unwrap().unit.clone();
        assert_eq!(unit("Alt").as_deref(), Some("m"));
        assert_eq!(unit("Lat").as_deref(), Some("deglatitude"), "L's own scale is the multiplier");
        assert_eq!(unit("GMS"), None, "a multiplier the value doesn't have: no unit");
        assert_eq!(log.duration(), 2.5);
    }

    #[test]
    fn values_are_scaled_by_their_format_letter_only() {
        let log = sample();
        let roll = log.values("ATT.Roll").unwrap();
        assert_eq!(roll.time.len(), 10);
        assert!((roll.value[2] - 3.0).abs() < 1e-9, "c is hundredths: {}", roll.value[2]);
        assert!((roll.time[0] - 1.0).abs() < 1e-9, "seconds from the first message");
        let lat = log.values("GPS[0].Lat").unwrap();
        assert!((lat.value[0] - 41.5).abs() < 1e-9);
        assert_eq!(log.values("GPS[1].Alt").unwrap().value[0], 201.0);
        assert!(log.values("GPS.Alt").is_none() && log.values("ATT.Nope").is_none() && log.values("MSG.Message").is_none());
    }

    #[test]
    fn params_texts_modes_paths() {
        let log = sample();
        let p = log.params();
        assert_eq!(p.len(), 1);
        assert!((p[0].value - 0.12).abs() < 1e-6 && (p[0].first.unwrap() - 0.1).abs() < 1e-6 && (p[0].default.unwrap() - 0.08).abs() < 1e-6);
        assert!(log.banner().unwrap().starts_with("ArduPlane V4.5.7"));
        let modes = log.modes(|n| format!("M{n}"));
        assert_eq!((modes[0].number, modes[0].name.as_str(), modes[0].time), (5, "M5", 0.5));
        let paths = log.paths(4);
        assert_eq!(paths.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["GPS 1", "GPS 2"]);
        assert!(paths[0].time.len() <= 5 && *paths[0].time.last().unwrap() == 1.9, "thinned, last point kept");
        assert!(log.start_utc_ms().unwrap() > 1.6e12);
    }

    #[test]
    fn rejected_and_conflicting_formats() {
        // Only an FMT that makes no sense (2 bytes long): not a log.
        let mut w = Writer::new();
        w.msg(FMT_ID, &[W::B(200), W::B(2), W::Sn("BAD"), W::N("Q"), W::Z("TimeUS")]);
        assert!(Log::parse(w.finish()).is_err());
        // A type given another layout after its records: kept as first found (damage skipped).
        let mut w = Writer::new();
        let a = w.format("AAA", "Qf", "TimeUS,X", None);
        w.msg(a, &[W::Q(1_000_000), W::F(1.5)]);
        w.msg(FMT_ID, &[W::B(a), W::B(3 + 8 + 2), W::Sn("AAA"), W::N("QH"), W::Z("TimeUS,Y")]);
        w.msg(a, &[W::Q(2_000_000), W::F(2.5)]);
        // The same layout again: fine.
        w.msg(FMT_ID, &[W::B(a), W::B(3 + 8 + 4), W::Sn("AAA"), W::N("Qf"), W::Z("TimeUS,X")]);
        w.msg(a, &[W::Q(3_000_000), W::F(3.5)]);
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.values("AAA.X").unwrap().value, [1.5, 2.5, 3.5]);
        assert_eq!(log.skipped(), 89);
    }

    #[test]
    fn units_with_a_short_label_column_read_within_their_message() {
        let mut w = Writer::new();
        let unit = w.format("UNIT", "QBn", "TimeUS,Id,Label", None);
        w.msg(unit, &[W::Q(1), W::B(b'm'), W::Sn("m")]); // the file's last bytes
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.messages().len(), 1);
    }

    #[test]
    fn values_in_time_order_texts_joined_changes_kept() {
        let mut w = Writer::new();
        let v = w.format("VAL", "Qf", "TimeUS,X", None);
        for (t, x) in [(1u64, 0.0f32), (3, 3.0), (2, 2.0), (4, 4.0)] {
            w.msg(v, &[W::Q(t * 1_000_000), W::F(x)]);
        }
        let msg = w.format("MSG", "QBBZ", "TimeUS,ID,Seq,Message", None);
        w.msg(msg, &[W::Q(5_000_000), W::B(0), W::B(0), W::Z("Single")]);
        w.msg(msg, &[W::Q(6_000_000), W::B(7), W::B(0), W::Z("A long text ")]);
        w.msg(msg, &[W::Q(6_000_000), W::B(7), W::B(1), W::Z("in two pieces")]);
        w.msg(msg, &[W::Q(7_000_000), W::B(7), W::B(0), W::Z("Again")]);
        w.msg(msg, &[W::Q(7_000_000), W::B(7), W::B(2), W::Z("lost piece")]);
        let parm = w.format("PARM", "QNff", "TimeUS,Name,Value,Default", None);
        for (t, x) in [(1u64, 1.0f32), (2, 2.0), (3, 1.0)] {
            w.msg(parm, &[W::Q(t * 1_000_000), W::N("P"), W::F(x), W::F(f32::NAN)]);
        }
        let log = Log::parse(w.finish()).unwrap();
        let x = log.values("VAL.X").unwrap();
        assert_eq!(x.value, [0.0, 2.0, 3.0, 4.0], "in time order");
        assert!(x.time.windows(2).all(|w| w[0] <= w[1]));
        let texts: Vec<_> = log.texts().into_iter().map(|t| (t.time, t.text)).collect();
        assert_eq!(
            texts,
            [
                (4.0, "Single".into()),
                (5.0, "A long text in two pieces".into()),
                (6.0, "Again".into()),
                (6.0, "lost piece".to_string())
            ]
        );
        let p = log.params();
        assert_eq!((p[0].value, p[0].first), (1.0, Some(1.0)), "1 → 2 → 1: changed");
    }

    #[test]
    fn an_event_before_any_position_has_none() {
        let mut w = Writer::new();
        let mise = w.format("MISE", "QHHH", "TimeUS,CTot,CNum,CId", None);
        let pos = w.format("POS", "QLLf", "TimeUS,Lat,Lng,Alt", None);
        w.msg(mise, &[W::Q(1_000_000), W::H(3), W::H(1), W::H(16)]);
        w.msg(pos, &[W::Q(2_000_000), W::L(385_000_000), W::L(-770_000_000), W::F(1.0)]);
        w.msg(mise, &[W::Q(3_000_000), W::H(3), W::H(2), W::H(16)]);
        let e = Log::parse(w.finish()).unwrap().mission_events();
        assert_eq!((e[0].lat, e[1].lat, e[1].lon), (None, Some(38.5), Some(-77.0)));
    }

    #[test]
    fn an_event_takes_the_gps_position_when_the_ekf_has_none_yet() {
        let mut w = Writer::new();
        let gps = w.format("GPS", "QLLf", "TimeUS,Lat,Lng,Alt", None);
        let mise = w.format("MISE", "QHHH", "TimeUS,CTot,CNum,CId", None);
        let pos = w.format("POS", "QLLf", "TimeUS,Lat,Lng,Alt", None);
        w.msg(gps, &[W::Q(1_000_000), W::L(385_000_000), W::L(-770_000_000), W::F(1.0)]);
        w.msg(mise, &[W::Q(2_000_000), W::H(2), W::H(1), W::H(16)]);
        w.msg(pos, &[W::Q(3_000_000), W::L(386_000_000), W::L(-771_000_000), W::F(1.0)]);
        w.msg(mise, &[W::Q(4_000_000), W::H(2), W::H(2), W::H(16)]);
        let e = Log::parse(w.finish()).unwrap().mission_events();
        assert_eq!(
            (e[0].lat, e[1].lat),
            (Some(38.5), Some(38.6)),
            "the GPS's before the EKF's start, the EKF's after"
        );
    }

    #[test]
    fn modes_and_tracks_in_time_order_a_cut_mission_is_none() {
        let mut w = Writer::new();
        let mode = w.format("MODE", "QMB", "TimeUS,Mode,ModeNum", None);
        let pos = w.format("POS", "QLLf", "TimeUS,Lat,Lng,Alt", None);
        let cmd = w.format("CMD", "QHHHLLf", "TimeUS,CTot,CNum,CId,Lat,Lng,Alt", None);
        let msg = w.format("MSG", "QBBZ", "TimeUS,ID,Seq,Message", None);
        for t in [1, 3, 2] {
            w.msg(mode, &[W::Q(t * 1_000_000), W::B(t as u8), W::B(t as u8)]);
        }
        // Six positions, every other one invalid (0, 0): thinned to 3, all valid, in time order.
        for (t, lat) in [(6, 0), (5, 385), (4, 0), (3, 384), (2, 0), (1, 383)] {
            w.msg(
                pos,
                &[
                    W::Q(t * 1_000_000),
                    W::L(lat * 1_000_000),
                    W::L(if lat == 0 { 0 } else { -770_000_000 }),
                    W::F(1.0),
                ],
            );
        }
        // Two items of three: the log began in the middle of the list.
        w.msg(cmd, &[W::Q(1_000_000), W::H(3), W::H(1), W::H(16), W::L(0), W::L(0), W::F(0.0)]);
        w.msg(cmd, &[W::Q(1_000_000), W::H(3), W::H(2), W::H(16), W::L(0), W::L(0), W::F(0.0)]);
        // A damaged piece number (255) and the next: no overflow, not joined.
        w.msg(msg, &[W::Q(1_000_000), W::B(7), W::B(255), W::Z("one")]);
        w.msg(msg, &[W::Q(1_000_000), W::B(7), W::B(0), W::Z("two")]);
        let log = Log::parse(w.finish()).unwrap();
        assert_eq!(log.modes(|n| n.to_string()).iter().map(|m| m.number).collect::<Vec<_>>(), [1, 2, 3]);
        let p = &log.paths(3)[0];
        assert!(p.lat.iter().zip([38.3, 38.4, 38.5]).all(|(a, b)| (a - b).abs() < 1e-9), "{:?}", p.lat);
        assert!(p.time.windows(2).all(|t| t[0] < t[1]));
        assert!(log.mission().is_empty(), "a list cut short isn't the mission");
        assert_eq!(log.texts().len(), 2);
    }

    #[test]
    fn errors_and_events_named_with_a_severity() {
        let mut w = Writer::new();
        let err = w.format("ERR", "QBB", "TimeUS,Subsys,ECode", None);
        let ev = w.format("EV", "QB", "TimeUS,Id", None);
        w.msg(ev, &[W::Q(1_000_000), W::B(10)]);
        w.msg(err, &[W::Q(3_000_000), W::B(6), W::B(0)]);
        w.msg(err, &[W::Q(2_000_000), W::B(6), W::B(1)]);
        w.msg(err, &[W::Q(4_000_000), W::B(99), W::B(7)]);
        w.msg(ev, &[W::Q(5_000_000), W::B(19)]);
        let log = Log::parse(w.finish()).unwrap();
        let e: Vec<_> = log.events().into_iter().map(|t| (t.time, t.text, t.severity)).collect();
        assert_eq!(
            e,
            [
                (0.0, "EV ARMED".to_string(), Some(6)),
                (1.0, "ERR FAILSAFE_BATT: FAILSAFE_OCCURRED (1)".into(), Some(3)),
                (2.0, "ERR FAILSAFE_BATT: FAILSAFE_RESOLVED (0)".into(), Some(5)),
                (3.0, "ERR subsystem 99: 7".into(), Some(3)),
                (4.0, "EV LOST_GPS".into(), Some(4)),
            ]
        );
        assert!(log.texts().is_empty(), "texts are MSG only");
    }

    #[test]
    fn mission_as_stored_and_as_flown() {
        let mut w = Writer::new();
        let cmd = w.format("CMD", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
        let mise = w.format("MISE", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
        let pos = w.format("POS", "QLLf", "TimeUS,Lat,Lng,Alt", None);
        let item = |t: u64, tot: u16, n: u16, id: u16, lat: i32| {
            [
                W::Q(t),
                W::H(tot),
                W::H(n),
                W::H(id),
                W::F(0.0),
                W::F(0.0),
                W::F(0.0),
                W::F(0.0),
                W::L(lat),
                W::L(if lat == 0 { 0 } else { -770_000_000 }),
                W::F(100.0),
                W::B(3),
            ]
        };
        // The mission at the start, then a new one uploaded (its last item lost: not complete).
        for (n, id, lat) in [(0, 16, 385_000_000), (1, 22, 0), (2, 16, 385_100_000)] {
            w.msg(cmd, &item(1_000_000, 3, n, id, lat));
        }
        for (n, id, lat) in [(0, 16, 385_000_000), (1, 16, 386_000_000)] {
            w.msg(cmd, &item(2_000_000, 3, n, id, lat));
        }
        for i in 0..20u64 {
            w.msg(
                pos,
                &[
                    W::Q(1_000_000 + i * 100_000),
                    W::L(385_000_000 + i as i32 * 1000),
                    W::L(-770_000_000),
                    W::F(100.0),
                ],
            );
        }
        w.msg(mise, &item(1_500_000, 3, 1, 22, 0));
        w.msg(mise, &item(2_500_000, 3, 2, 16, 385_100_000));
        let log = Log::parse(w.finish()).unwrap();
        let m = log.mission();
        assert_eq!(
            m.iter().map(|i| (i.seq, i.command)).collect::<Vec<_>>(),
            [(0, 16), (1, 22), (2, 16)],
            "the last complete list"
        );
        assert_eq!((m[1].lat, m[2].lat), (None, Some(38.51)));
        let e = log.mission_events();
        assert_eq!(
            e.iter().map(|e| (e.time, e.seq, e.command)).collect::<Vec<_>>(),
            [(0.5, 1, Some(22)), (1.5, 2, Some(16))]
        );
        assert!((e[1].lat.unwrap() - 38.5015).abs() < 1e-9, "where the vehicle was then: {:?}", e[1].lat);
    }

    #[test]
    fn mission_items_for_plan() {
        let mut w = Writer::new();
        let cmd = w.format("CMD", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
        for (n, id, p1, lat, frame) in [(0u16, 16u16, 0.0, 385_000_000, 0u8), (1, 22, 15.0, 0, 3), (2, 16, 0.0, 385_100_000, 10)] {
            w.msg(
                cmd,
                &[
                    W::Q(1_000_000),
                    W::H(3),
                    W::H(n),
                    W::H(id),
                    W::F(p1),
                    W::F(0.0),
                    W::F(0.0),
                    W::F(0.0),
                    W::L(lat),
                    W::L(if lat == 0 { 0 } else { -770_000_000 }),
                    W::F(100.0),
                    W::B(frame),
                ],
            );
        }
        let (m, warn) = Log::parse(w.finish()).unwrap().mission_items();
        assert!(warn.is_empty(), "{warn:?}");
        assert_eq!(m.home.as_ref().map(|h| (h.x, h.frame)), Some((38.5, 0)));
        assert_eq!(
            m.items.iter().map(|i| (i.command, i.param1, i.frame)).collect::<Vec<_>>(),
            [(22, 15.0, 3), (16, 0.0, 10)]
        );
        assert!((m.items[1].x - 38.51).abs() < 1e-9 && (m.items[1].y + 77.0).abs() < 1e-9);

        // Older firmware: no Frame, no Prm: said so.
        let mut w = Writer::new();
        let cmd = w.format("CMD", "QHHHLLf", "TimeUS,CTot,CNum,CId,Lat,Lng,Alt", None);
        for n in 0..2u16 {
            w.msg(
                cmd,
                &[W::Q(1_000_000), W::H(2), W::H(n), W::H(16), W::L(385_000_000), W::L(-770_000_000), W::F(50.0)],
            );
        }
        let (m, warn) = Log::parse(w.finish()).unwrap().mission_items();
        assert_eq!((m.home.unwrap().frame, m.items[0].frame), (0, 3));
        assert_eq!(warn.len(), 1);
        // A complete list (A0, A1 of 2), then a later one whose first items were lost (B3 of 4):
        // the later one is not added to it.
        let mut w = Writer::new();
        let cmd = w.format("CMD", "QHHHLLf", "TimeUS,CTot,CNum,CId,Lat,Lng,Alt", None);
        for (tot, n, lat) in [(2u16, 0u16, 1), (2, 1, 2), (4, 3, 3)] {
            w.msg(
                cmd,
                &[W::Q(1_000_000), W::H(tot), W::H(n), W::H(16), W::L(lat * 10_000_000), W::L(0), W::F(50.0)],
            );
        }
        let (m, _) = Log::parse(w.finish()).unwrap().mission_items();
        assert_eq!(m.items.iter().map(|i| i.x).collect::<Vec<_>>(), [2.0]);
        // No complete list: none, said so.
        let mut w = Writer::new();
        let mode = w.format("MODE", "QMB", "TimeUS,Mode,ModeNum", None);
        w.msg(mode, &[W::Q(1), W::B(1), W::B(1)]);
        let (m, warn) = Log::parse(w.finish()).unwrap().mission_items();
        assert!(m.items.is_empty() && warn.len() == 1);
    }

    #[test]
    fn mission_events_from_texts_in_older_logs() {
        let mut w = Writer::new();
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        w.msg(msg, &[W::Q(1_000_000), W::Z("Mission: 1 Takeoff")]);
        w.msg(msg, &[W::Q(3_000_000), W::Z("Mission: 2 WP")]);
        w.msg(msg, &[W::Q(4_000_000), W::Z("Mission planner says hi")]);
        let e = Log::parse(w.finish()).unwrap().mission_events();
        assert_eq!(
            e.iter().map(|e| (e.time, e.seq, e.name.as_str())).collect::<Vec<_>>(),
            [(0.0, 1, "Takeoff"), (2.0, 2, "WP")]
        );
    }

    #[test]
    fn damaged_and_cut_off_data_is_skipped() {
        let mut w = Writer::new();
        let att = w.format("ATT", "Qf", "TimeUS,Roll", None);
        w.msg(att, &[W::Q(1_000_000), W::F(1.0)]);
        w.raw(&[1, 2, 3, HEAD1, 7]); // junk, a false start
        w.msg(att, &[W::Q(2_000_000), W::F(2.0)]);
        let mut bytes = w.finish();
        bytes.extend_from_slice(&[HEAD1, HEAD2, att, 1, 2]); // cut off
        let log = Log::parse(bytes).unwrap();
        assert_eq!(log.values("ATT.Roll").unwrap().value, [1.0, 2.0]);
        assert_eq!(log.skipped(), 5 + 5);
        assert!(Log::parse(b"not a log at all".to_vec()).is_err());
    }
}
