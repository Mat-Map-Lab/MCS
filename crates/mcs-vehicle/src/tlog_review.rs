//! A telemetry log (.tlog) for the LOG REVIEW screen: what it shows of a log, read from the
//! playback index (`playback::LogFile`: every message, its time and sender, the mission lists
//! and parameters sent). Messages are listed per type and sender; a field's values over the
//! whole log are decoded when first asked for and kept. Values are as sent (MAVLink units:
//! degE7, mm, cdeg…), never converted, as the onboard log's are.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use mavlink::Message;
use mavlink::dialects::ardupilotmega::{GpsFixType, MavMessage};

use crate::mission::MissionKind;
use crate::modes::Firmware;
use crate::playback::LogFile;

/// A message type from one sender and its number fields.
#[derive(Debug, Clone)]
pub struct TlogMessage {
    /// "ATTITUDE" from the vehicle's autopilot, "ATTITUDE[1:191]" from another sender: the start
    /// of its fields' ids ("ATTITUDE.roll").
    pub name: String,
    /// The message type ("ATTITUDE").
    pub kind: String,
    pub count: u64,
    pub fields: Vec<String>,
}

/// A field's values: seconds from the start of the log, and values; same length.
#[derive(Debug, Clone, Default)]
pub struct TlogValues {
    pub time: Vec<f64>,
    pub value: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TlogText {
    pub time: f64,
    /// 0 emergency … 7 debug (MAV_SEVERITY).
    pub severity: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TlogParam {
    pub name: String,
    pub value: f64,
    pub default: Option<f64>,
    /// Its first value, when it changed during the log.
    pub first: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct TlogPath {
    pub name: String,
    pub label: String,
    pub time: Vec<f64>,
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    /// Meters above sea level.
    pub alt: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TlogMissionItem {
    pub seq: u32,
    /// The home position (ArduPilot's item 0), not an item flown to (PX4 sends no home: its
    /// item 0 is a waypoint).
    pub home: bool,
    pub command: u16,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub alt: f64,
}

/// A mission item reached (MISSION_ITEM_REACHED), and where the vehicle was.
#[derive(Debug, Clone, PartialEq)]
pub struct TlogReached {
    pub time: f64,
    pub seq: u32,
    /// Its command, in the mission the log last showed the vehicle having by then (None: no
    /// mission in the log yet; one sent later may not be what it was flying).
    pub command: Option<u16>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

/// Latitude, longitude (degrees), altitude (m).
type Point = (f64, f64, f64);

struct Group {
    name: String,
    kind: String,
    /// Indexes into the log's entries.
    entries: Vec<usize>,
    fields: Vec<String>,
}

pub struct TlogReview {
    /// Shared with the player when the same log plays ([`crate::open_log`]).
    log: Arc<LogFile>,
    /// The vehicle the log is of: its system id and autopilot's component (the first vehicle
    /// heartbeat).
    vehicle: Option<(u8, u8)>,
    firmware: Firmware,
    groups: Vec<Group>,
    by_name: HashMap<String, usize>,
    cache: Mutex<HashMap<String, Arc<TlogValues>>>,
}

impl std::fmt::Debug for TlogReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlogReview")
            .field("messages", &self.log.entries.len())
            .field("vehicle", &self.vehicle)
            .finish()
    }
}

/// A message's number fields, by name (enums and text left out).
fn numbers(msg: &MavMessage) -> BTreeMap<String, f64> {
    let Ok(serde_json::Value::Object(map)) = serde_json::to_value(msg) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter(|(k, _)| k != "type")
        .filter_map(|(k, v)| Some((k, v.as_f64()?)))
        .collect()
}

/// A position that is one (0, 0 is what is sent before there is one).
fn place(lat_e7: i32, lon_e7: i32) -> Option<(f64, f64)> {
    let (lat, lon) = (lat_e7 as f64 * 1e-7, lon_e7 as f64 * 1e-7);
    (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat.abs() > 1e-6 || lon.abs() > 1e-6)).then_some((lat, lon))
}

impl TlogReview {
    pub fn open(path: &Path) -> Result<TlogReview, String> {
        let log = LogFile::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self::from_log(Arc::new(log)))
    }

    pub fn from_bytes(path: &Path, data: Vec<u8>) -> Result<TlogReview, String> {
        let log = LogFile::from_bytes(path, data);
        if log.is_empty() {
            return Err("no MAVLink messages in this file (is it a .tlog?)".into());
        }
        Ok(Self::from_log(Arc::new(log)))
    }

    /// The log's index, as playback has it.
    pub fn log_file(&self) -> &Arc<LogFile> {
        &self.log
    }

    pub fn from_log(log: Arc<LogFile>) -> TlogReview {
        let mut vehicle = None;
        let mut firmware = Firmware::Unknown;
        let mut sources: BTreeMap<(u32, u8, u8), Vec<usize>> = BTreeMap::new();
        for (i, e) in log.entries.iter().enumerate() {
            if e.from_gcs {
                continue;
            }
            if vehicle.is_none()
                && e.msg_id == 0
                && let Some((_, MavMessage::HEARTBEAT(hb))) = log.message(i)
                && crate::vehicle::is_vehicle_heartbeat(&hb)
            {
                vehicle = Some((e.sysid, e.compid));
                firmware = crate::vehicle::firmware_of(hb.autopilot, hb.mavtype);
            }
            sources.entry((e.msg_id, e.sysid, e.compid)).or_default().push(i);
        }
        let mut groups = Vec::new();
        for ((msg_id, sysid, compid), entries) in sources {
            let Some((_, msg)) = entries.first().and_then(|&i| log.message(i)) else {
                continue;
            };
            let kind = msg.message_name().to_string();
            let name = if vehicle == Some((sysid, compid)) {
                kind.clone()
            } else {
                format!("{kind}[{sysid}:{compid}]")
            };
            // The message's number fields from its definition (every field 0), not its first
            // sample (a NaN there would hide a field the later ones have).
            let fields = MavMessage::default_message_from_id(msg_id)
                .map_or_else(|| numbers(&msg), |d| numbers(&d))
                .into_keys()
                .collect();
            groups.push(Group { name, kind, entries, fields });
        }
        groups.sort_by(|a, b| a.name.cmp(&b.name));
        let by_name = groups.iter().enumerate().map(|(i, g)| (g.name.clone(), i)).collect();
        TlogReview {
            log,
            vehicle,
            firmware,
            groups,
            by_name,
            cache: Mutex::default(),
        }
    }

    /// The vehicle's firmware, from its heartbeat.
    pub fn firmware(&self) -> Firmware {
        self.firmware
    }

    fn start_us(&self) -> u64 {
        self.log.entries.first().map_or(0, |e| e.time_us)
    }

    fn seconds(&self, us: u64) -> f64 {
        us.saturating_sub(self.start_us()) as f64 / 1e6
    }

    pub fn duration(&self) -> f64 {
        self.log.entries.last().map_or(0.0, |e| self.seconds(e.time_us))
    }

    /// When the log started (UTC, ms since 1970): a .tlog's times are the PC's clock.
    pub fn start_utc_ms(&self) -> Option<f64> {
        let us = self.start_us();
        (us > 946_684_800_000_000).then_some(us as f64 / 1000.0) // after 2000: a real date
    }

    pub fn messages(&self) -> Vec<TlogMessage> {
        self.groups
            .iter()
            .map(|g| TlogMessage {
                name: g.name.clone(),
                kind: g.kind.clone(),
                count: g.entries.len() as u64,
                fields: g.fields.clone(),
            })
            .collect()
    }

    /// A field's values by its id ("ATTITUDE.roll"); decoded once, then kept.
    pub fn values(&self, id: &str) -> Option<Arc<TlogValues>> {
        if let Some(v) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            return Some(v.clone());
        }
        let (group, field) = id.rsplit_once('.')?;
        let g = self.groups.get(*self.by_name.get(group)?)?;
        if !g.fields.iter().any(|f| f == field) {
            return None;
        }
        let mut v = TlogValues::default();
        for &i in &g.entries {
            let (Some((_, msg)), Some(entry)) = (self.log.message(i), self.log.entries.get(i)) else {
                continue;
            };
            let Some(x) = numbers(&msg).remove(field).filter(|x| x.is_finite()) else {
                continue;
            };
            v.time.push(self.seconds(entry.time_us));
            v.value.push(x);
        }
        let v = Arc::new(v);
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), v.clone());
        Some(v)
    }

    /// The vehicle's messages of one id, decoded, with their times.
    fn of_vehicle(&self, msg_id: u32, autopilot_only: bool) -> impl Iterator<Item = (f64, MavMessage)> + '_ {
        self.of_vehicle_from(msg_id, autopilot_only).map(|(t, _, m)| (t, m))
    }

    /// The vehicle's messages of these ids (any of its components), decoded, in file order, with
    /// their index and time.
    fn of_vehicle_indexed<'a>(&'a self, ids: &'a [u32]) -> impl Iterator<Item = (usize, (f64, MavMessage))> + 'a {
        let vehicle = self.vehicle;
        self.log.entries.iter().enumerate().filter_map(move |(i, e)| {
            let (sysid, _) = vehicle?;
            if !ids.contains(&e.msg_id) || e.from_gcs || e.sysid != sysid {
                return None;
            }
            Some((i, (self.seconds(e.time_us), self.log.message(i)?.1)))
        })
    }

    /// The same, with the component that sent each.
    fn of_vehicle_from(&self, msg_id: u32, autopilot_only: bool) -> impl Iterator<Item = (f64, u8, MavMessage)> + '_ {
        let vehicle = self.vehicle;
        self.log.entries.iter().enumerate().filter_map(move |(i, e)| {
            let (sysid, compid) = vehicle?;
            if e.msg_id != msg_id || e.from_gcs || e.sysid != sysid || (autopilot_only && e.compid != compid) {
                return None;
            }
            Some((self.seconds(e.time_us), e.compid, self.log.message(i)?.1))
        })
    }

    /// The vehicle's texts (STATUSTEXT, any of its components), a long one's pieces joined.
    pub fn texts(&self) -> Vec<TlogText> {
        let mut out: Vec<TlogText> = Vec::new();
        // A text longer than one message comes in pieces sharing an id (0: a whole one), each
        // sender's apart, chunk_seq counting up; the piece that doesn't fill its message is the
        // last. (component, id) → (index in out, last chunk_seq) of a text still taking pieces.
        let mut open: HashMap<(u8, u16), (usize, u8)> = HashMap::new();
        for (time, compid, msg) in self.of_vehicle_from(253, false) {
            let MavMessage::STATUSTEXT(st) = msg else { continue };
            let text = String::from_utf8_lossy(&st.text[..]).trim_end_matches('\0').to_string();
            let last_piece = st.text[..].contains(&0);
            let key = (compid, st.id);
            if st.id != 0
                && st.chunk_seq > 0
                && let Some(&(j, _)) = open.get(&key).filter(|&&(_, seq)| seq.checked_add(1) == Some(st.chunk_seq))
                && let Some(started) = out.get_mut(j)
            {
                started.text.push_str(&text);
                if last_piece {
                    open.remove(&key);
                } else {
                    open.insert(key, (j, st.chunk_seq));
                }
                continue;
            }
            if st.id != 0 && !last_piece {
                open.insert(key, (out.len(), st.chunk_seq));
            } else {
                open.remove(&key);
            }
            out.push(TlogText {
                time,
                severity: st.severity as u8,
                text,
            });
        }
        for t in &mut out {
            t.text = t.text.trim().to_string();
        }
        out
    }

    /// Flight mode changes: the autopilot's heartbeat custom_mode, when it changes.
    pub fn modes(&self) -> Vec<(f64, u32)> {
        let mut out: Vec<(f64, u32)> = Vec::new();
        for (time, msg) in self.of_vehicle(0, true) {
            let MavMessage::HEARTBEAT(hb) = msg else { continue };
            if out.last().is_none_or(|&(_, m)| m != hb.custom_mode) {
                out.push((time, hb.custom_mode));
            }
        }
        out
    }

    /// The autopilot's parameters as sent: the last value of each, and its first if it changed.
    pub fn params(&self) -> Vec<TlogParam> {
        let Some(updates) = self.vehicle.and_then(|v| self.log.params.get(&v)) else {
            return Vec::new();
        };
        let mut out: BTreeMap<&str, TlogParam> = BTreeMap::new();
        for u in updates {
            let p = &u.param;
            if !p.value.is_finite() {
                continue; // damaged: not a value the vehicle had
            }
            match out.get_mut(p.name.as_str()) {
                Some(have) => {
                    if have.value != p.value && have.first.is_none() {
                        have.first = Some(have.value);
                    }
                    have.value = p.value;
                    have.default = p.default.or(have.default);
                }
                None => {
                    out.insert(
                        &p.name,
                        TlogParam {
                            name: p.name.clone(),
                            value: p.value,
                            default: p.default,
                            first: None,
                        },
                    );
                }
            }
        }
        // Changed and back again still changed: `first` stays (it is the value at the start).
        out.into_values().collect()
    }

    /// When the EKF's positions start to mean something: until it has its origin (the first GPS
    /// lock) ArduPilot sends GLOBAL_POSITION_INT about 0°, 0°. The first GPS_GLOBAL_ORIGIN, else
    /// the first 3D GPS fix, else the start.
    fn ekf_from(&self) -> f64 {
        let fix = |m: &MavMessage| matches!(m, MavMessage::GPS_RAW_INT(g) if g.fix_type as u8 >= GpsFixType::GPS_FIX_TYPE_3D_FIX as u8);
        self.of_vehicle(49, false)
            .next()
            .or_else(|| self.of_vehicle(24, false).find(|(_, m)| fix(m)))
            .map_or(f64::NEG_INFINITY, |(t, _)| t)
    }

    /// Position tracks: the GPS (with a 3D fix), a second GPS, and the EKF's estimate
    /// (GLOBAL_POSITION_INT, from when it has its origin), each thinned to at most `max_points`.
    pub fn paths(&self, max_points: usize) -> Vec<TlogPath> {
        let ekf_from = self.ekf_from();
        let mut out = Vec::new();
        let mut track = |msg_id: u32, name: &str, label: &str, from: f64, point: &dyn Fn(&MavMessage) -> Option<Point>| {
            let mut pts: Vec<(f64, Point)> = self
                .of_vehicle(msg_id, true)
                .filter(|&(t, _)| t >= from)
                .filter_map(|(t, m)| Some((t, point(&m)?)))
                .collect();
            // In time order (the PC's clock can step back); equal times keep their file order.
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            if pts.is_empty() {
                return;
            }
            let stride = pts.len().div_ceil(max_points.max(1)).max(1);
            let mut p = TlogPath {
                name: name.into(),
                label: label.into(),
                time: vec![],
                lat: vec![],
                lon: vec![],
                alt: vec![],
            };
            for (i, &(t, (lat, lon, alt))) in pts.iter().enumerate() {
                if i % stride == 0 || i + 1 == pts.len() {
                    p.time.push(t);
                    p.lat.push(lat);
                    p.lon.push(lon);
                    p.alt.push(alt);
                }
            }
            out.push(p);
        };
        let fixed = |f: GpsFixType| f as u8 >= GpsFixType::GPS_FIX_TYPE_3D_FIX as u8;
        track(24, "GPS_RAW_INT", "GPS", f64::NEG_INFINITY, &|m| match m {
            MavMessage::GPS_RAW_INT(g) if fixed(g.fix_type) => place(g.lat, g.lon).map(|(a, b)| (a, b, g.alt as f64 / 1000.0)),
            _ => None,
        });
        track(124, "GPS2_RAW", "GPS 2", f64::NEG_INFINITY, &|m| match m {
            MavMessage::GPS2_RAW(g) if fixed(g.fix_type) => place(g.lat, g.lon).map(|(a, b)| (a, b, g.alt as f64 / 1000.0)),
            _ => None,
        });
        track(33, "GLOBAL_POSITION_INT", "EKF position", ekf_from, &|m| match m {
            MavMessage::GLOBAL_POSITION_INT(g) => place(g.lat, g.lon).map(|(a, b)| (a, b, g.alt as f64 / 1000.0)),
            _ => None,
        });
        out
    }

    /// The vehicle's mission as last sent in the log (downloaded or uploaded); ArduPilot's item 0
    /// is home.
    pub fn mission(&self) -> Vec<TlogMissionItem> {
        self.mission_at(u64::MAX).unwrap_or_default()
    }

    /// The mission as last sent in the log, as sent (frames and parameters: what the Log Map in 3D
    /// draws at altitude); None: none sent.
    pub fn mission_plan(&self) -> Option<crate::mission::Mission> {
        let (sysid, _) = self.vehicle?;
        let list = self.log.lists.iter().rfind(|l| l.sysid == sysid && l.kind == MissionKind::Mission)?;
        Some(list.mission.clone())
    }

    /// The mission as last sent in the log by `time_us` (the PC's clock); None: none yet.
    fn mission_at(&self, time_us: u64) -> Option<Vec<TlogMissionItem>> {
        let (sysid, _) = self.vehicle?;
        let list = self
            .log
            .lists
            .iter()
            .rfind(|l| l.sysid == sysid && l.kind == MissionKind::Mission && l.time_us <= time_us)?;
        let m = &list.mission;
        let has_home = m.home.is_some();
        let items = m.home.iter().chain(&m.items).enumerate().map(|(seq, it)| {
            let home = has_home && seq == 0;
            let at = crate::mission_commands::command(it.command).is_some_and(|c| c.has_location) || home;
            let at = at && (it.x.abs() > 1e-6 || it.y.abs() > 1e-6);
            TlogMissionItem {
                seq: seq as u32,
                home,
                command: it.command,
                lat: at.then_some(it.x),
                lon: at.then_some(it.y),
                alt: it.z,
            }
        });
        Some(items.collect())
    }

    /// Mission items reached (MISSION_ITEM_REACHED), with where the vehicle was then.
    pub fn reached(&self) -> Vec<TlogReached> {
        let from = self.ekf_from();
        // The last position received before it (in the file: the clock can step back, or two
        // messages share a time).
        let (mut at, mut out) = (None, Vec::new());
        for (i, (time, msg)) in self.of_vehicle_indexed(&[33, 46]) {
            match msg {
                MavMessage::GLOBAL_POSITION_INT(g) if time >= from && self.log.entries.get(i).is_some_and(|e| e.compid == self.vehicle.map_or(0, |v| v.1)) => {
                    if let Some(p) = place(g.lat, g.lon) {
                        at = Some(p);
                    }
                }
                MavMessage::MISSION_ITEM_REACHED(r) => {
                    let command = self
                        .log
                        .entries
                        .get(i)
                        .and_then(|e| self.mission_at(e.time_us))
                        .and_then(|m| m.into_iter().find(|it| it.seq == r.seq as u32))
                        .map(|it| it.command);
                    out.push(TlogReached {
                        time,
                        seq: r.seq as u32,
                        command,
                        lat: at.map(|p| p.0),
                        lon: at.map(|p| p.1),
                    });
                }
                _ => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tlog::encode;
    use mavlink::MavHeader;
    use mavlink::dialects::ardupilotmega as apm;

    fn hdr(sysid: u32, compid: u8) -> MavHeader {
        MavHeader {
            system_id: sysid,
            component_id: compid,
            sequence: 0,
        }
    }

    /// A short flight of a quadcopter as a .tlog: heartbeats (Stabilize, then Auto), attitude,
    /// position, texts (one in two pieces), a parameter changed, a waypoint reached, and a ground
    /// station's own heartbeat.
    fn sample() -> TlogReview {
        let t0 = 1_765_000_000_000_000u64; // Dec 2025, µs
        // Written in time order, as a recorder does.
        let mut records: Vec<(u64, MavHeader, MavMessage)> = Vec::new();
        let mut put = |dt_ms: u64, h: MavHeader, m: MavMessage| records.push((dt_ms, h, m));
        let hb = |mode: u32| {
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                custom_mode: mode,
                mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                ..Default::default()
            })
        };
        put(
            0,
            hdr(255, 190),
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: apm::MavType::MAV_TYPE_GCS,
                ..Default::default()
            }),
        );
        put(0, hdr(1, 1), hb(0));
        // Before the EKF's origin: about 0°, 0°.
        put(
            0,
            hdr(1, 1),
            MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                lat: 14,
                lon: 2,
                ..Default::default()
            }),
        );
        put(
            50,
            hdr(1, 1),
            MavMessage::GPS_GLOBAL_ORIGIN(apm::GPS_GLOBAL_ORIGIN_DATA {
                latitude: 385_000_000,
                longitude: -770_000_000,
                ..Default::default()
            }),
        );
        put(500, hdr(1, 1), hb(0));
        put(1000, hdr(1, 1), hb(3));
        for i in 0..10u64 {
            put(
                i * 100,
                hdr(1, 1),
                MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                    roll: i as f32 * 0.1,
                    ..Default::default()
                }),
            );
            put(
                i * 100,
                hdr(1, 1),
                MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                    lat: 385_000_000 + i as i32 * 100,
                    lon: -770_000_000,
                    alt: 100_000,
                    ..Default::default()
                }),
            );
        }
        put(
            200,
            hdr(1, 1),
            MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
                text: ("PreArm: Compass not calibrated").into(),
                ..Default::default()
            }),
        );
        put(
            300,
            hdr(1, 1),
            MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_INFO,
                text: ("A long text that fills a whole STATUSTEXT message,").into(),
                id: 7,
                chunk_seq: 0,
            }),
        );
        put(
            301,
            hdr(1, 1),
            MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_INFO,
                text: ("in two pieces").into(),
                id: 7,
                chunk_seq: 1,
            }),
        );
        let param = |v: f32| {
            MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                param_id: "ATC_RAT_RLL_P".into(),
                param_value: v,
                param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
                param_count: 1,
                param_index: 0,
            })
        };
        put(100, hdr(1, 1), param(0.135));
        put(800, hdr(1, 1), param(0.15));
        put(900, hdr(1, 1), param(f32::NAN)); // damaged: not a value it had
        put(650, hdr(1, 1), MavMessage::MISSION_ITEM_REACHED(apm::MISSION_ITEM_REACHED_DATA { seq: 2 }));
        records.sort_by_key(|r| r.0);
        let out: Vec<u8> = records.iter().flat_map(|(dt, h, m)| encode(t0 + dt * 1000, h, m)).collect();
        TlogReview::from_bytes(Path::new("t.tlog"), out).unwrap()
    }

    #[test]
    fn lists_the_vehicles_messages_by_type_not_the_ground_stations() {
        let r = sample();
        assert_eq!(r.firmware(), Firmware::ArduCopter);
        let names: Vec<_> = r.messages().into_iter().map(|m| m.name).collect();
        assert!(names.contains(&"ATTITUDE".to_string()) && !names.iter().any(|n| n.contains("255")), "{names:?}");
        let att = r.messages().into_iter().find(|m| m.name == "ATTITUDE").unwrap();
        assert!(att.fields.contains(&"roll".to_string()) && att.count == 10);
        let roll = r.values("ATTITUDE.roll").unwrap();
        assert_eq!(roll.time.len(), 10);
        assert!((roll.value[3] - 0.3).abs() < 1e-6 && (roll.time[3] - 0.3).abs() < 1e-9);
        assert!(
            r.values("ATTITUDE.nope").is_none() && r.values("HEARTBEAT.mavtype").is_none(),
            "an enum is not a number"
        );
        assert!((r.duration() - 1.0).abs() < 1e-9);
        assert_eq!(r.start_utc_ms(), Some(1_765_000_000_000.0));
    }

    #[test]
    fn long_texts_joined_per_sender() {
        let full = |c: char| c.to_string().repeat(50);
        let st = |text: &str, id: u16, seq: u8| {
            MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_INFO,
                text: text.into(),
                id,
                chunk_seq: seq,
            })
        };
        let hb = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            ..Default::default()
        });
        let records = [
            (0, hdr(1, 1), hb),
            // Two components, the same id, their pieces interleaved.
            (1, hdr(1, 1), st(&full('a'), 3, 0)),
            (2, hdr(1, 2), st(&full('x'), 3, 0)),
            (3, hdr(1, 1), st("end a", 3, 1)),
            (4, hdr(1, 2), st("end x", 3, 1)),
            // A piece after its text ended: a text of its own.
            (5, hdr(1, 1), st("late", 3, 2)),
        ];
        let t0 = 1_765_000_000_000_000u64;
        let out: Vec<u8> = records.iter().flat_map(|(dt, h, m)| encode(t0 + dt * 1000, h, m)).collect();
        let r = TlogReview::from_bytes(Path::new("t.tlog"), out).unwrap();
        let texts: Vec<_> = r.texts().into_iter().map(|t| t.text).collect();
        assert_eq!(texts, [format!("{}end a", full('a')), format!("{}end x", full('x')), "late".to_string()]);
    }

    #[test]
    fn texts_with_severity_modes_params_paths_reached() {
        let r = sample();
        let t = r.texts();
        assert_eq!(
            t.iter().map(|t| (t.severity, t.text.as_str())).collect::<Vec<_>>(),
            [
                (4, "PreArm: Compass not calibrated"),
                (6, "A long text that fills a whole STATUSTEXT message,in two pieces")
            ]
        );
        assert_eq!(r.modes(), [(0.0, 0), (1.0, 3)]);
        let p = r.params();
        assert_eq!(p.len(), 1);
        assert!((p[0].value - 0.15).abs() < 1e-6 && (p[0].first.unwrap() - 0.135).abs() < 1e-6);
        let paths = r.paths(100);
        assert_eq!(paths.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["EKF position"]);
        assert!((paths[0].alt[0] - 100.0).abs() < 1e-9);
        assert_eq!(paths[0].time.len(), 9, "none before the EKF's origin");
        assert!((paths[0].lat[0] - 38.50001).abs() < 1e-9);
        let reached = r.reached();
        assert_eq!(reached.len(), 1);
        assert_eq!((reached[0].seq, reached[0].time), (2, 0.65));
        assert!((reached[0].lat.unwrap() - 38.50006).abs() < 1e-9, "the position before it");
        assert_eq!(reached[0].command, None, "no mission in the log by then: its command unknown");
        assert!(r.mission().is_empty());
        assert!(r.mission_plan().is_none(), "no mission sent in the log");
    }
}
