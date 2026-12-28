//! Playing back a telemetry log (`.tlog`, see [`crate::tlog`]): its messages go to the Hub as if
//! they came from a link, at the pace they were recorded (or faster / slower), so every panel
//! shows the flight as it looked live. Nothing is ever sent while a log plays. An ArduPilot
//! DataFlash log (`.bin`) plays the same way, turned into telemetry first
//! ([`crate::dataflash_playback`]).
//!
//! [`LogFile::read`] goes through the log once: an index of its messages, plus what the ground
//! station read from or wrote to the vehicle during the session (mission, fence and rally lists
//! moved with the mission protocol; parameters from PARAM_VALUE and from MAVFTP `param.pck`),
//! so the UI's usual reads on connect are answered from the log ([`Player::mission`],
//! [`Player::params`]) with what applied at the moment being shown.
//!
//! [`Player`] runs the log on a thread of its own: play / pause, speed, seek. A seek forgets the
//! vehicles' state, then gives the Hub the latest message of each kind before the new position
//! (attitude, position, home, mode…), so the panels are right straight away.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavMissionType};
use serde::Serialize;

use crate::dataflash_playback;
use crate::ftp;
use crate::link::{LinkEvent, Played};
use crate::mission::{self, Mission, MissionItem, MissionKind};
use crate::modes::Firmware;
use crate::open_log::OpenLog;
use crate::params::{self, Param, ParamSet, ParamSource};
use crate::sources::instance;
use crate::tlog;

/// What the user sees while a log plays.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackStatus {
    /// The log file.
    pub path: String,
    /// Unix time in ms of the log's first message.
    pub start_time: u64,
    /// Seconds from the log's time zero to the moment shown: LOG REVIEW's time axis (a .bin's
    /// first record, a .tlog's first message).
    pub position: f64,
    /// Seconds from the log's time zero to its last message.
    pub duration: f64,
    pub playing: bool,
    /// 1 = as recorded.
    pub speed: f64,
    /// Played to the end (Play starts it over).
    pub ended: bool,
    /// Goes up at every seek: what was drawn so far (the flight track) no longer follows on.
    pub epoch: u32,
    /// Goes up when the mission lists or parameters that apply change (a transfer in the log was
    /// passed, or a seek): read them again.
    pub generation: u32,
    /// Messages in the log.
    pub messages: u32,
}

/// The slowest and fastest playback.
pub const MIN_SPEED: f64 = 0.1;
pub const MAX_SPEED: f64 = 100.0;

/// Messages fed in one go before the thread checks for pause / seek again.
const MAX_BATCH: usize = 2000;
/// A silence longer than this (e.g. the GCS was paused, or two sessions in one file) is skipped.
pub(crate) const MAX_GAP_US: u64 = 10_000_000;
/// Longest sleep between checks (pause / seek / speed answer within this).
const MAX_WAIT: Duration = Duration::from_millis(50);

/// Messages that are events, not state: not replayed when catching up after a seek (they'd show
/// old texts and acks again, or look like a transfer).
const EVENT_IDS: &[u32] = &[
    22,  // PARAM_VALUE
    39,  // MISSION_ITEM
    40,  // MISSION_REQUEST
    44,  // MISSION_COUNT
    46,  // MISSION_ITEM_REACHED
    47,  // MISSION_ACK
    51,  // MISSION_REQUEST_INT
    73,  // MISSION_ITEM_INT
    77,  // COMMAND_ACK
    110, // FILE_TRANSFER_PROTOCOL
    133, // TERRAIN_REQUEST
    134, // TERRAIN_DATA
    191, // MAG_CAL_PROGRESS
    192, // MAG_CAL_REPORT
    253, // STATUSTEXT
];

/// Messages whose whole past counts after a seek, not only the last one: the flight time and
/// distance, values by name, the last text and photo (`Sources::history`).
const HISTORY_IDS: &[u32] = &[
    0,   // HEARTBEAT
    33,  // GLOBAL_POSITION_INT
    74,  // VFR_HUD
    180, // CAMERA_FEEDBACK
    245, // EXTENDED_SYS_STATE
    251, // NAMED_VALUE_FLOAT
    252, // NAMED_VALUE_INT
    253, // STATUSTEXT
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct Entry {
    pub(crate) time_us: u64,
    pub(crate) offset: usize,
    pub(crate) sysid: u8,
    pub(crate) compid: u8,
    pub(crate) msg_id: u32,
    /// Which battery, sensor… of those sharing the message.
    pub(crate) instance: u8,
    /// Sent by a ground station (this MCS or another), not a vehicle.
    pub(crate) from_gcs: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct LoggedList {
    pub(crate) time_us: u64,
    pub(crate) sysid: u8,
    pub(crate) kind: MissionKind,
    pub(crate) mission: Mission,
}

#[derive(Debug, Clone)]
pub(crate) struct ParamUpdate {
    pub(crate) time_us: u64,
    pub(crate) param: Param,
}

/// A telemetry log, read and indexed.
pub struct LogFile {
    pub(crate) path: PathBuf,
    pub(crate) data: Vec<u8>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) lists: Vec<LoggedList>,
    /// Per (system, component), in time order.
    pub(crate) params: BTreeMap<(u8, u8), Vec<ParamUpdate>>,
    /// When a list or a parameter list was complete, in order.
    pub(crate) changes: Vec<u64>,
    /// The log time (µs) of the file's own time zero, when it isn't the first message: a
    /// DataFlash log's first record (its playback begins at the first message made from it).
    pub(crate) origin_us: Option<u64>,
}

impl LogFile {
    /// Read a telemetry log, or an onboard log (ArduPilot's `.bin`, PX4's `.ulg`), played as the
    /// telemetry its vehicle would have sent ([`crate::dataflash_playback`],
    /// [`crate::ulog_playback`]).
    pub fn read(path: &Path) -> io::Result<LogFile> {
        let data = std::fs::read(path)?;
        if mcs_ulog::is_ulog(&data) {
            let read = mcs_ulog::Log::parse(data).and_then(|log| crate::ulog_playback::log_as_tlog(path, &log));
            let (tlog, origin) = read.map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            return Ok(LogFile::from_onboard_log(path, tlog, origin));
        }
        if dataflash_playback::is_dataflash(path, &data) {
            let bin_error = match dataflash_playback::read_as_tlog(path, &data) {
                Ok((tlog, origin)) => return Ok(LogFile::from_onboard_log(path, tlog, origin)),
                Err(e) => e,
            };
            // Named .bin but a telemetry log inside: played as one. Neither: the DataFlash error.
            let log = LogFile::from_bytes(path, data);
            if log.entries.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, bin_error));
            }
            return Ok(log);
        }
        let log = LogFile::from_bytes(path, data);
        if log.entries.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "no MAVLink messages in this file (is it a .tlog, a DataFlash .bin or a PX4 .ulg?)",
            ));
        }
        Ok(log)
    }

    pub fn from_bytes(path: &Path, data: Vec<u8>) -> LogFile {
        let mut scan = Scan::default();
        let mut entries = Vec::new();
        let mut last_time = 0;
        for f in tlog::frames(&data) {
            let Some(msg) = &f.msg else { continue };
            let (Ok(sysid), compid) = (u8::try_from(f.header.system_id), f.header.component_id) else {
                continue;
            };
            // Clocks can step back (time sync); the log's order is the truth.
            let time_us = f.time_us.max(last_time);
            last_time = time_us;
            let from_gcs = scan.note_sender(sysid, compid, msg);
            scan.take(time_us, sysid, compid, from_gcs, msg);
            entries.push(Entry {
                time_us,
                offset: f.offset,
                sysid,
                compid,
                msg_id: f.msg_id,
                instance: instance(msg),
                from_gcs,
            });
        }
        scan.changes.sort_unstable();
        scan.split_missions();
        LogFile {
            path: path.to_path_buf(),
            data,
            entries,
            lists: scan.lists,
            params: scan.params,
            changes: scan.changes,
            origin_us: None,
        }
    }

    /// An onboard log turned into telemetry ([`crate::dataflash_playback`],
    /// [`crate::ulog_playback`]): `origin_us`, the time its own time zero was given.
    pub fn from_onboard_log(path: &Path, tlog: Vec<u8>, origin_us: u64) -> LogFile {
        LogFile {
            origin_us: Some(origin_us),
            ..LogFile::from_bytes(path, tlog)
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The log's time zero (µs): a DataFlash log's first record (its first message played comes
    /// later), else the first message. Positions count from it, as LOG REVIEW's time axis does.
    pub(crate) fn start_us(&self) -> u64 {
        self.origin_us.unwrap_or_else(|| self.entries.first().map_or(0, |e| e.time_us))
    }

    fn end_us(&self) -> u64 {
        self.entries.last().map_or(0, |e| e.time_us)
    }

    /// First message at or after `t`.
    fn index_at(&self, t: u64) -> usize {
        self.entries.partition_point(|e| e.time_us < t)
    }

    pub(crate) fn message(&self, i: usize) -> Option<(MavHeader, MavMessage)> {
        let f = tlog::frame_at(&self.data, self.entries.get(i)?.offset)?;
        Some((f.header, f.msg?))
    }

    /// Before message `idx`: the latest message of each kind (and instance: each battery's) from
    /// each vehicle component, in log order (the state the vehicles were in), events left out.
    fn catch_up(&self, idx: usize) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut out: Vec<(usize, &Entry)> = self
            .entries
            .iter()
            .enumerate()
            .take(idx)
            .rev()
            .filter(|(_, e)| !e.from_gcs && !EVENT_IDS.contains(&e.msg_id) && seen.insert((e.sysid, e.compid, e.msg_id, e.instance)))
            .collect();
        out.reverse();
        // Heartbeats first: the Hub creates a vehicle from its heartbeat and drops its telemetry
        // until then, so a position logged before the last heartbeat would be lost.
        out.sort_by_key(|(_, e)| e.msg_id != 0);
        out.into_iter().map(|(i, _)| i).collect()
    }

    /// Vehicle `sysid`'s `kind` list as of `t`: the last one moved before it, else the first one
    /// moved after it (the vehicle had it already); None when the log has none.
    pub fn mission_at(&self, sysid: u8, kind: MissionKind, t: u64) -> Option<Mission> {
        let mut of = self.lists.iter().filter(|l| l.sysid == sysid && l.kind == kind);
        let first = of.clone().next()?;
        Some(of.rfind(|l| l.time_us <= t).unwrap_or(first).mission.clone())
    }

    /// The parameters of (sysid, compid) as of `t`: each one's last value before it, else its first
    /// one after (the vehicle had the parameter all along). None when the log has none.
    pub fn params_at(&self, sysid: u8, compid: u8, t: u64) -> Option<ParamSet> {
        let updates = self.params.get(&(sysid, compid))?;
        // Updates are in time order: those up to `t` overwrite, later ones only fill in.
        let mut by_name: BTreeMap<&str, &Param> = BTreeMap::new();
        for u in updates {
            if u.time_us <= t || !by_name.contains_key(u.param.name.as_str()) {
                by_name.insert(&u.param.name, &u.param);
            }
        }
        // Defaults come only with a param.pck; a later PARAM_VALUE doesn't change them.
        let defaults: HashMap<&str, f64> = updates.iter().filter_map(|u| Some((u.param.name.as_str(), u.param.default?))).collect();
        let params: Vec<Param> = by_name
            .into_values()
            .map(|p| Param {
                default: defaults.get(p.name.as_str()).copied(),
                ..p.clone()
            })
            .collect();
        let has_defaults = params.iter().any(|p| p.default.is_some());
        Some(ParamSet {
            params,
            has_defaults,
            via: ParamSource::Log,
        })
    }

    /// One parameter's value as of `t`, chosen as [`Self::params_at`] chooses (cheap enough for
    /// every heartbeat).
    pub fn param_at(&self, sysid: u8, compid: u8, name: &str, t: u64) -> Option<f64> {
        let mut of = self.params.get(&(sysid, compid))?.iter().filter(|u| u.param.name == name);
        let first = of.clone().next()?;
        Some(of.rfind(|u| u.time_us <= t).unwrap_or(first).param.value)
    }
}

/// What the scan keeps between messages.
#[derive(Default)]
struct Scan {
    /// Systems whose heartbeat says they are ground stations.
    gcs: HashSet<u8>,
    firmware: HashMap<u8, Firmware>,
    /// Mission transfers under way: (vehicle, mission_type) → sender, items.
    transfers: HashMap<(u8, u8), Transfer>,
    /// FTP opens asked for: (vehicle, reply seq) → path.
    ftp_opens: HashMap<(u8, u16), String>,
    /// FTP files being read: (vehicle, session).
    ftp_files: HashMap<(u8, u8), FtpFile>,
    lists: Vec<LoggedList>,
    params: BTreeMap<(u8, u8), Vec<ParamUpdate>>,
    changes: Vec<u64>,
}

struct Transfer {
    sender: u8,
    items: Vec<Option<MissionItem>>,
    /// Items in the list (MISSION_COUNT).
    count: usize,
    /// Items not received yet (so finishing is checked without rescanning `items`).
    missing: usize,
}

struct FtpFile {
    path: String,
    bytes: Vec<u8>,
    have: Vec<bool>,
    got: usize,
}

impl Scan {
    /// Each mission list as a download from the vehicle gives it, by the vehicle's firmware as
    /// the whole log tells it: ArduPilot's has home as item 0; PX4's has no home item and its
    /// DO_JUMP targets are renumbered to a plan's rows. A vehicle whose firmware the log never
    /// says is taken as ArduPilot (MCS's default for an unknown vehicle).
    fn split_missions(&mut self) {
        for l in self.lists.iter_mut().filter(|l| l.kind == MissionKind::Mission) {
            let items = &mut l.mission.items;
            if self.firmware.get(&l.sysid) == Some(&Firmware::Px4) {
                mcs_mission::jumps_from_px4(items);
            } else if !items.is_empty() {
                l.mission.home = Some(items.remove(0));
            }
        }
    }

    /// Remember what a sender is; true for a ground station.
    fn note_sender(&mut self, sysid: u8, compid: u8, msg: &MavMessage) -> bool {
        if let MavMessage::HEARTBEAT(hb) = msg {
            if hb.mavtype == apm::MavType::MAV_TYPE_GCS {
                self.gcs.insert(sysid);
            } else if crate::vehicle::is_vehicle_heartbeat(hb) {
                self.firmware.insert(sysid, crate::vehicle::firmware_of(hb.autopilot, hb.mavtype));
            }
        }
        // 255 / 190: Mission Planner's (and MCS's default) identity; MCS's own if it was changed.
        sysid == 255 || sysid == crate::link::gcs_sysid() || compid == crate::link::GCS_COMPID || self.gcs.contains(&sysid)
    }

    fn firmware(&self, sysid: u8) -> Firmware {
        self.firmware.get(&sysid).copied().unwrap_or(Firmware::Unknown)
    }

    fn take(&mut self, t: u64, sysid: u8, compid: u8, from_gcs: bool, msg: &MavMessage) {
        // The vehicle a protocol message is about: its target when a GCS sent it.
        let vehicle = |target: u8| if from_gcs { target } else { sysid };
        match msg {
            MavMessage::MISSION_COUNT(c) => {
                let v = vehicle(c.target_system);
                let count = usize::from(c.count);
                // Slots grow as items come (not sized by the count): a count with no items costs nothing.
                let mut tr = Transfer {
                    sender: sysid,
                    items: Vec::new(),
                    count,
                    missing: count,
                };
                if c.count == 0 {
                    self.finish_list(t, v, c.mission_type, &mut tr);
                } else {
                    self.transfers.insert((v, c.mission_type as u8), tr);
                }
            }
            #[allow(deprecated)]
            MavMessage::MISSION_ITEM(i) => self.take_item(t, sysid, vehicle(i.target_system), i.mission_type, i.seq, mission::item_from_float(i)),
            MavMessage::MISSION_ITEM_INT(i) => self.take_item(t, sysid, vehicle(i.target_system), i.mission_type, i.seq, mission::item_from_int(i)),
            MavMessage::PARAM_VALUE(p) if !from_gcs => {
                let ptype = p.param_type;
                let param = Param {
                    name: p.param_id.to_str().unwrap_or("").trim_end_matches('\0').to_string(),
                    value: params::decode_value(self.firmware(sysid), p.param_value, ptype),
                    ptype: ptype as u8,
                    default: None,
                };
                if param.name.is_empty() {
                    return;
                }
                self.params.entry((sysid, compid)).or_default().push(ParamUpdate { time_us: t, param });
                // The last of a full list, or one changed (sent unsolicited, index 65535).
                if p.param_index == u16::MAX || (p.param_count > 0 && p.param_index == p.param_count - 1) {
                    self.changes.push(t);
                }
            }
            MavMessage::FILE_TRANSFER_PROTOCOL(f) => self.take_ftp(t, sysid, compid, from_gcs, f),
            _ => {}
        }
    }

    fn take_item(&mut self, t: u64, sender: u8, vehicle: u8, mt: MavMissionType, seq: u16, item: MissionItem) {
        let key = (vehicle, mt as u8);
        let Some(tr) = self.transfers.get_mut(&key) else { return };
        if tr.sender != sender {
            return;
        }
        let seq = usize::from(seq);
        if seq < tr.count {
            if tr.items.len() <= seq {
                tr.items.resize(seq + 1, None);
            }
            if let Some(slot) = tr.items.get_mut(seq) {
                if slot.is_none() {
                    tr.missing -= 1;
                }
                *slot = Some(item);
            }
        }
        if tr.missing == 0
            && let Some(mut tr) = self.transfers.remove(&key)
        {
            self.finish_list(t, vehicle, mt, &mut tr);
        }
    }

    fn finish_list(&mut self, t: u64, vehicle: u8, mt: MavMissionType, tr: &mut Transfer) {
        let kind = match mt {
            MavMissionType::MAV_MISSION_TYPE_MISSION => MissionKind::Mission,
            MavMissionType::MAV_MISSION_TYPE_FENCE => MissionKind::Fence,
            MavMissionType::MAV_MISSION_TYPE_RALLY => MissionKind::Rally,
            _ => return,
        };
        // As the vehicle holds it: home and the jump numbering are sorted out once the whole log
        // is read (split_missions), as the vehicle's HEARTBEAT can come after the transfer.
        let items: Vec<MissionItem> = tr.items.drain(..).flatten().collect();
        let home = None;
        self.lists.push(LoggedList {
            time_us: t,
            sysid: vehicle,
            kind,
            mission: Mission { home, items },
        });
        self.changes.push(t);
    }

    /// MAVFTP: the parameter file (`@PARAM/param.pck`) a ground station read, put together from
    /// the vehicle's replies.
    fn take_ftp(&mut self, t: u64, sysid: u8, compid: u8, from_gcs: bool, f: &apm::FILE_TRANSFER_PROTOCOL_DATA) {
        let p = ftp::Packet::decode(&f.payload);
        if from_gcs {
            if p.opcode == ftp::OPEN_FILE_RO {
                let path = String::from_utf8_lossy(&p.data).trim_end_matches('\0').to_string();
                self.ftp_opens.insert((f.target_system, p.seq.wrapping_add(1)), path);
            }
            return;
        }
        if p.opcode != ftp::ACK {
            return;
        }
        if p.req_opcode == ftp::OPEN_FILE_RO {
            let Some(path) = self.ftp_opens.remove(&(sysid, p.seq)) else { return };
            let size = match p.data.first_chunk() {
                Some(b) => u32::from_le_bytes(*b) as usize,
                None => return,
            };
            if path.starts_with("@PARAM/param.pck") && size > 0 && size < 16 * 1024 * 1024 {
                self.ftp_files.insert(
                    (sysid, p.session),
                    FtpFile {
                        path,
                        bytes: vec![0; size],
                        have: vec![false; size],
                        got: 0,
                    },
                );
            }
        } else if p.req_opcode == ftp::READ_FILE || p.req_opcode == ftp::BURST_READ_FILE {
            let key = (sysid, p.session);
            let Some(file) = self.ftp_files.get_mut(&key) else { return };
            let at = p.offset as usize;
            for (i, &b) in p.data.iter().enumerate() {
                let (Some(have), Some(byte)) = (file.have.get_mut(at + i), file.bytes.get_mut(at + i)) else {
                    break;
                };
                if !*have {
                    *have = true;
                    file.got += 1;
                }
                *byte = b;
            }
            if file.got == file.bytes.len()
                && let Some(file) = self.ftp_files.remove(&key)
            {
                match params::unpack_pck(&file.bytes) {
                    Ok(set) => {
                        let list = self.params.entry((sysid, compid)).or_default();
                        list.extend(set.params.into_iter().map(|param| ParamUpdate { time_us: t, param }));
                        self.changes.push(t);
                    }
                    Err(e) => log::debug!("telemetry log: {} unreadable: {e}", file.path),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The player
// ---------------------------------------------------------------------------------------------

struct Ctl {
    playing: bool,
    /// Played, not only loaded to be looked at on REVIEW.
    started: bool,
    speed: f64,
    /// Next message to feed.
    next: usize,
    /// The log time shown (µs).
    now_us: u64,
    /// Wall clock ↔ log time while playing.
    anchor: Option<(Instant, u64)>,
    seek: Option<u64>,
    ended: bool,
    epoch: u32,
    generation: u32,
    /// Next entry of `LogFile::changes` not passed yet.
    next_change: usize,
}

/// Plays one log (the link's stand-in while it is open). Dropping the [`crate::link::Link`] stops it.
pub struct Player {
    log: Arc<LogFile>,
    /// The log opened from disk this plays, held while it plays so LOG REVIEW opening the same
    /// file shares it ([`crate::open_log::open`]).
    source: Option<Arc<OpenLog>>,
    ctl: Mutex<Ctl>,
    wake: Condvar,
    stop: AtomicBool,
    /// Log time of each system's last heartbeat fed (how old it is in log time, for the snapshot).
    heartbeats: Mutex<BTreeMap<u8, u64>>,
    /// Log time of each system's last NAV_CONTROLLER_OUTPUT (the HUD's targets, in log time).
    nav_outputs: Mutex<BTreeMap<u8, u64>>,
    /// Log time of each system's last GLOBAL_POSITION_INT (the HUD's flight path, in log time).
    positions: Mutex<BTreeMap<u8, u64>>,
    /// Log time of each component's last TERRAIN_REPORT, by (sysid, compid) (whether its terrain
    /// report is stale, in log time; the Hub takes only the autopilot's).
    terrain_reports: Mutex<BTreeMap<(u8, u8), u64>>,
    /// Log time of the message being fed.
    feeding_us: AtomicU64,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Which moment of a played log an age is measured at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogClock {
    /// The moment shown (what the UI's snapshots are of).
    Shown,
    /// When the message being fed was recorded (what a graph sample is stamped with). Asked by
    /// its handler, on the player's thread: a seek's catch-up feeds messages from before the
    /// moment shown, and a batch is fed before the clock moves on.
    Message,
}

impl Player {
    /// Start playing `log` from its beginning, at the recorded pace; `on_event` gets its messages
    /// (and [`LinkEvent::Restart`] at each seek) on the player's thread.
    pub fn start<F>(log: impl Into<Arc<LogFile>>, on_event: F) -> io::Result<Arc<Player>>
    where
        F: FnMut(LinkEvent) + Send + 'static,
    {
        Self::begin(log.into(), None, on_event)
    }

    /// Play a log opened from disk ([`OpenLog::playback`]: a .bin is converted here if it
    /// wasn't yet), holding it while it plays.
    pub fn play<F>(open: Arc<OpenLog>, on_event: F) -> io::Result<Arc<Player>>
    where
        F: FnMut(LinkEvent) + Send + 'static,
    {
        let log = open.playback().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Self::begin(log, Some(open), on_event)
    }

    fn begin<F>(log: Arc<LogFile>, source: Option<Arc<OpenLog>>, on_event: F) -> io::Result<Arc<Player>>
    where
        F: FnMut(LinkEvent) + Send + 'static,
    {
        let start = log.start_us();
        let player = Arc::new(Player {
            log,
            source,
            ctl: Mutex::new(Ctl {
                playing: true,
                started: true,
                speed: 1.0,
                next: 0,
                now_us: start,
                anchor: None,
                seek: None,
                ended: false,
                epoch: 0,
                generation: 0,
                next_change: 0,
            }),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            heartbeats: Mutex::new(BTreeMap::new()),
            nav_outputs: Mutex::new(BTreeMap::new()),
            positions: Mutex::new(BTreeMap::new()),
            terrain_reports: Mutex::new(BTreeMap::new()),
            feeding_us: AtomicU64::new(start),
            thread: Mutex::new(None),
        });
        let runner = player.clone();
        let handle = std::thread::Builder::new().name("tlog-player".into()).spawn(move || runner.run(on_event))?;
        *player.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
        Ok(player)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.wake.notify_all();
        let handle = self.thread.lock().unwrap_or_else(PoisonError::into_inner).take();
        // Never join from the player's own thread (a handler that closed the link).
        if let Some(h) = handle
            && h.thread().id() != std::thread::current().id()
        {
            let _ = h.join();
        }
    }

    pub fn path(&self) -> &Path {
        self.log.path()
    }

    /// The log opened from disk this plays (None: one given as an index, in tests).
    pub fn source(&self) -> Option<&Arc<OpenLog>> {
        self.source.as_ref()
    }

    pub fn status(&self) -> PlaybackStatus {
        let c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
        let start = self.log.start_us();
        PlaybackStatus {
            path: self.log.path.display().to_string(),
            start_time: start / 1000,
            position: c.now_us.saturating_sub(start) as f64 / 1e6,
            duration: self.log.end_us().saturating_sub(start) as f64 / 1e6,
            playing: c.playing,
            speed: c.speed,
            ended: c.ended,
            epoch: c.epoch,
            generation: c.generation,
            messages: self.log.len().min(u32::MAX as usize) as u32,
        }
    }

    /// Loaded, but not played until the user asks: a log opened to be reviewed.
    pub fn hold(&self) {
        self.set_playing(false);
        self.ctl.lock().unwrap_or_else(PoisonError::into_inner).started = false;
    }

    /// Whether the log was played since it was loaded (also when it is paused now).
    pub fn started(&self) -> bool {
        self.ctl.lock().unwrap_or_else(PoisonError::into_inner).started
    }

    pub fn set_playing(&self, playing: bool) {
        let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
        if playing && c.ended {
            c.seek = Some(self.log.start_us());
            c.ended = false;
        }
        c.playing = playing;
        c.started |= playing;
        c.anchor = None; // re-anchored from the time shown
        drop(c);
        self.wake.notify_all();
    }

    pub fn set_speed(&self, speed: f64) {
        let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
        c.speed = if speed.is_finite() { speed.clamp(MIN_SPEED, MAX_SPEED) } else { 1.0 };
        c.anchor = None;
        drop(c);
        self.wake.notify_all();
    }

    /// Show the log from `position` seconds after its start.
    pub fn seek(&self, position: f64) {
        let start = self.log.start_us();
        let offset = if position.is_finite() { (position.max(0.0) * 1e6) as u64 } else { 0 };
        let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
        c.seek = Some((start + offset).min(self.log.end_us()));
        c.ended = false;
        drop(c);
        self.wake.notify_all();
    }

    /// How long ago, in log time as of `at`, system `sysid`'s last heartbeat was.
    pub fn heartbeat_age_ms(&self, sysid: u8, at: LogClock) -> Option<u64> {
        Some(self.age_us(&self.heartbeats, &sysid, at)? / 1000)
    }

    /// How long ago, in log time as of `at`, system `sysid`'s last NAV_CONTROLLER_OUTPUT was.
    pub fn nav_output_age(&self, sysid: u8, at: LogClock) -> Option<Duration> {
        self.age_us(&self.nav_outputs, &sysid, at).map(Duration::from_micros)
    }

    /// How old, in log time as of `at`, the last GLOBAL_POSITION_INT of `sysid` fed is.
    pub fn position_age(&self, sysid: u8, at: LogClock) -> Option<Duration> {
        self.age_us(&self.positions, &sysid, at).map(Duration::from_micros)
    }

    /// How old, in log time as of `at`, the last TERRAIN_REPORT of (`sysid`, `compid`) fed is.
    pub fn terrain_report_age(&self, sysid: u8, compid: u8, at: LogClock) -> Option<Duration> {
        self.age_us(&self.terrain_reports, &(sysid, compid), at).map(Duration::from_micros)
    }

    /// How old, in log time (µs) as of `at`, the message `times` holds for `key` is. The clock's
    /// lock is taken first and held: a seek clears the times and moves the clock under it, so a
    /// time and the clock are always of the same moment (never a later message against an earlier
    /// clock).
    fn age_us<K: Ord>(&self, times: &Mutex<BTreeMap<K, u64>>, key: &K, at: LogClock) -> Option<u64> {
        let c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
        let now = match at {
            LogClock::Shown => c.now_us,
            LogClock::Message => self.feeding_us.load(Ordering::Relaxed),
        };
        let t = *times.lock().unwrap_or_else(PoisonError::into_inner).get(key)?;
        Some(now.saturating_sub(t))
    }

    /// The log time shown, ms after its start.
    pub fn now_ms(&self) -> f64 {
        self.since_start_ms(self.now_us())
    }

    /// When the message being handled now was recorded, ms after the log's start (asked by its
    /// handler, on the player's thread).
    pub fn message_ms(&self) -> f64 {
        self.since_start_ms(self.feeding_us.load(Ordering::Relaxed))
    }

    fn since_start_ms(&self, us: u64) -> f64 {
        us.saturating_sub(self.log.start_us()) as f64 / 1000.0
    }

    fn now_us(&self) -> u64 {
        self.ctl.lock().unwrap_or_else(PoisonError::into_inner).now_us
    }

    /// Vehicle `sysid`'s `kind` list as of the moment shown (empty when the log has none).
    pub fn mission(&self, sysid: u8, kind: MissionKind) -> Mission {
        self.log
            .mission_at(sysid, kind, self.now_us())
            .unwrap_or(Mission { home: None, items: Vec::new() })
    }

    /// The parameters of (sysid, compid) as of the moment shown (none when the log has none).
    pub fn params(&self, sysid: u8, compid: u8) -> ParamSet {
        self.log.params_at(sysid, compid, self.now_us()).unwrap_or(ParamSet {
            params: Vec::new(),
            has_defaults: false,
            via: ParamSource::Log,
        })
    }

    /// One parameter of (sysid, compid) as [`Player::params`] has it, as of the message being fed
    /// (the clock moves on only after a batch, so a value fed earlier in it counts), or the moment
    /// shown when that is later (catching up after a seek feeds older messages).
    pub fn param(&self, sysid: u8, compid: u8, name: &str) -> Option<f64> {
        let t = self.feeding_us.load(Ordering::Relaxed).max(self.now_us());
        self.log.param_at(sysid, compid, name, t)
    }

    /// Feed message `i`; `catch_up`: rebuilding the state after a seek.
    fn feed<F: FnMut(LinkEvent)>(&self, i: usize, catch_up: bool, on_event: &mut F) {
        let Some((h, m)) = self.log.message(i) else { return };
        let Some(&Entry { sysid, time_us, from_gcs, .. }) = self.log.entries.get(i) else {
            return;
        };
        self.feeding_us.store(time_us, Ordering::Relaxed);
        match m {
            MavMessage::HEARTBEAT(_) => _ = self.heartbeats.lock().unwrap_or_else(PoisonError::into_inner).insert(sysid, time_us),
            MavMessage::NAV_CONTROLLER_OUTPUT(_) => _ = self.nav_outputs.lock().unwrap_or_else(PoisonError::into_inner).insert(sysid, time_us),
            MavMessage::GLOBAL_POSITION_INT(_) => _ = self.positions.lock().unwrap_or_else(PoisonError::into_inner).insert(sysid, time_us),
            MavMessage::TERRAIN_REPORT(_) => {
                _ = self
                    .terrain_reports
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert((sysid, h.component_id), time_us)
            }
            _ => {}
        }
        // Like the link's reader: a panic in a handler skips the message, not the log.
        let played = Played {
            at_ms: self.since_start_ms(time_us),
            from_gcs,
            catch_up,
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_event(LinkEvent::Played(h, m, played))));
    }

    fn run<F: FnMut(LinkEvent)>(&self, mut on_event: F) {
        let entries = &self.log.entries;
        let changes = &self.log.changes;
        while !self.stop.load(Ordering::Relaxed) {
            let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(t) = c.seek.take() {
                // With the clock's lock held, before the new moment shows: a message from after it
                // isn't 0 s old at it (see age_us).
                self.heartbeats.lock().unwrap_or_else(PoisonError::into_inner).clear();
                self.nav_outputs.lock().unwrap_or_else(PoisonError::into_inner).clear();
                self.positions.lock().unwrap_or_else(PoisonError::into_inner).clear();
                self.terrain_reports.lock().unwrap_or_else(PoisonError::into_inner).clear();
                // Before the restart: what is read from the log after it is of the new moment.
                c.now_us = t;
                drop(c);
                let idx = self.log.index_at(t);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_event(LinkEvent::Restart)));
                // After the restart cleared what was shown, before the catch-up shows the new
                // moment: a look at the epoch, then the state, then the epoch again that sees no
                // change saw the state of one moment only (the telemetry pump; see `epoch`).
                {
                    let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
                    c.epoch = c.epoch.wrapping_add(1);
                }
                let history = |e: &Entry| !e.from_gcs && HISTORY_IDS.contains(&e.msg_id);
                for (i, _) in entries.iter().enumerate().take(idx).filter(|(_, e)| history(e)) {
                    let Some((h, m)) = self.log.message(i) else { continue };
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_event(LinkEvent::History(h, m))));
                }
                for i in self.log.catch_up(idx) {
                    self.feed(i, true, &mut on_event);
                }
                let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
                c.next = idx;
                c.now_us = t;
                c.anchor = None;
                c.generation = c.generation.wrapping_add(1);
                c.next_change = changes.partition_point(|&x| x <= t);
                continue;
            }
            if !c.playing {
                let _ = self.wake.wait_timeout(c, Duration::from_millis(250)).unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            let shown = c.now_us;
            let (wall, log_t) = *c.anchor.get_or_insert((Instant::now(), shown));
            let target = log_t + (wall.elapsed().as_secs_f64() * c.speed * 1e6) as u64;
            let start = c.next;
            let mut end = start;
            while end - start < MAX_BATCH && entries.get(end).is_some_and(|e| e.time_us <= target) {
                end += 1;
            }
            drop(c);
            for i in start..end {
                self.feed(i, false, &mut on_event);
            }
            let mut c = self.ctl.lock().unwrap_or_else(PoisonError::into_inner);
            if c.seek.is_some() || !c.playing || c.anchor.is_none() {
                // Seek, pause or speed change meanwhile: what was fed stays, re-plan from it.
                c.next = end;
                if end > start
                    && let Some(last) = entries.get(end - 1)
                {
                    c.now_us = c.now_us.max(last.time_us);
                }
                continue;
            }
            c.next = end;
            c.now_us = if end == entries.len() {
                self.log.end_us()
            } else if end - start == MAX_BATCH {
                entries.get(end - 1).map_or(target, |e| e.time_us)
            } else {
                target.min(self.log.end_us())
            };
            let passed = changes.get(c.next_change..).map_or(0, |rest| rest.partition_point(|&x| x <= c.now_us));
            if passed > 0 {
                c.next_change += passed;
                c.generation = c.generation.wrapping_add(1);
            }
            let Some(next_t) = entries.get(end).map(|e| e.time_us) else {
                c.playing = false;
                c.ended = true;
                c.anchor = None;
                continue;
            };
            if end - start == MAX_BATCH {
                continue; // more is due already
            }
            if next_t > c.now_us + MAX_GAP_US {
                // A long silence: go straight to the next message.
                c.anchor = Some((Instant::now(), next_t));
                c.now_us = next_t;
                continue;
            }
            let wait_us = (next_t.saturating_sub(target) as f64 / c.speed) as u64;
            let wait = Duration::from_micros(wait_us).clamp(Duration::from_millis(1), MAX_WAIT);
            let _ = self.wake.wait_timeout(c, wait).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tlog::encode;

    const T0: u64 = 1_765_000_000_000_000;
    const VEHICLE: MavHeader = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    const GCS: MavHeader = MavHeader {
        system_id: 255,
        component_id: 190,
        sequence: 0,
    };

    fn hb(mode: u32) -> MavMessage {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: mode,
            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: apm::MavModeFlag::empty(),
            system_status: apm::MavState::MAV_STATE_STANDBY,
            mavlink_version: 3,
        })
    }

    fn item(seq: u16, target: u8, lat: f64) -> MavMessage {
        MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
            seq,
            target_system: target,
            target_component: if target == 255 { 190 } else { 1 },
            command: apm::MavCmd::MAV_CMD_NAV_WAYPOINT,
            frame: apm::MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
            x: (lat * 1e7) as i32,
            y: (-87.6 * 1e7) as i32,
            z: 100.0,
            autocontinue: 1,
            ..Default::default()
        })
    }

    fn count(n: u16, target: u8) -> MavMessage {
        MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: n,
            target_system: target,
            ..Default::default()
        })
    }

    fn param(name: &str, value: f32, index: u16, total: u16) -> MavMessage {
        MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_id: name.into(),
            param_value: value,
            param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
            param_count: total,
            param_index: index,
        })
    }

    fn log(records: &[(u64, MavHeader, MavMessage)]) -> LogFile {
        let bytes: Vec<u8> = records.iter().flat_map(|(t, h, m)| encode(T0 + t * 1000, h, m)).collect();
        LogFile::from_bytes(Path::new("test.tlog"), bytes)
    }

    #[test]
    fn a_mission_item_sent_twice_does_not_finish_the_list_early() {
        let l = log(&[
            (0, VEHICLE, hb(0)),
            (100, VEHICLE, count(3, 255)),
            (110, VEHICLE, item(0, 255, 41.0)),
            (120, VEHICLE, item(1, 255, 41.5)),
            (130, VEHICLE, item(1, 255, 41.5)), // resent
        ]);
        assert!(l.mission_at(1, MissionKind::Mission, T0 + 1_000_000).is_none(), "item 2 never came");
    }

    #[test]
    fn missions_downloaded_and_uploaded_in_the_log_are_found() {
        let l = log(&[
            (0, VEHICLE, hb(0)),
            // A download: the vehicle sends the count and the items (home first).
            (100, VEHICLE, count(2, 255)),
            (110, VEHICLE, item(0, 255, 41.0)),
            (120, VEHICLE, item(1, 255, 41.5)),
            // Later the GCS uploads a new one: it sends the count and the items.
            (5000, GCS, count(3, 1)),
            (5010, GCS, item(0, 1, 41.0)),
            (5020, GCS, item(2, 1, 42.2)),
            (5030, GCS, item(1, 1, 42.1)),
        ]);
        let at = |ms: u64| l.mission_at(1, MissionKind::Mission, T0 + ms * 1000).unwrap();
        // Before the download: the vehicle already had that mission.
        let first = at(50);
        assert_eq!(first.home.as_ref().map(|h| h.x), Some(41.0));
        assert_eq!(first.items.len(), 1);
        assert_eq!(at(1000).items[0].x, 41.5);
        let second = at(6000);
        assert_eq!(second.items.iter().map(|i| i.x).collect::<Vec<_>>(), vec![42.1, 42.2]);
        assert!(l.mission_at(1, MissionKind::Fence, T0).is_none());
        assert_eq!(l.changes.len(), 2);
    }

    #[test]
    fn a_px4_mission_downloaded_before_its_heartbeat_has_no_home_and_plan_jumps() {
        // PX4: no home item; a jump to its item 0, the waypoint.
        let jump = MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
            seq: 1,
            target_system: 255,
            target_component: 190,
            command: apm::MavCmd::MAV_CMD_DO_JUMP,
            param1: 0.0,
            param2: 1.0,
            ..Default::default()
        });
        let px4 = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_PX4,
            ..Default::default()
        });
        let l = log(&[
            (100, VEHICLE, count(2, 255)),
            (110, VEHICLE, item(0, 255, 41.0)),
            (120, VEHICLE, jump),
            (500, VEHICLE, px4),
        ]);
        let m = l.mission_at(1, MissionKind::Mission, T0 + 1_000_000).unwrap();
        assert_eq!(m.home, None);
        assert_eq!(m.items.len(), 2);
        assert_eq!(m.items[1].param1, 1.0, "the jump names the plan's first row");
    }

    #[test]
    fn parameters_follow_the_moment_shown() {
        let l = log(&[
            (0, VEHICLE, hb(0)),
            (10, VEHICLE, param("RTL_ALT", 1500.0, 0, 2)),
            (20, VEHICLE, param("WPNAV_SPEED", 500.0, 1, 2)),
            // Changed in flight (an unsolicited PARAM_VALUE).
            (9000, VEHICLE, param("RTL_ALT", 3000.0, u16::MAX, 2)),
        ]);
        let value = |ms: u64, name: &str| {
            let set = l.params_at(1, 1, T0 + ms * 1000).unwrap();
            assert_eq!(set.via, ParamSource::Log);
            let found = set.params.iter().find(|p| p.name == name).map(|p| p.value);
            // The one-parameter lookup (each heartbeat during playback) chooses the same value.
            assert_eq!(l.param_at(1, 1, name, T0 + ms * 1000), found, "{name} at {ms} ms");
            found
        };
        // Not read yet at 5 ms: the values it had are the first ones in the log.
        assert_eq!(value(5, "WPNAV_SPEED"), Some(500.0));
        assert_eq!(value(5000, "RTL_ALT"), Some(1500.0));
        assert_eq!(value(9500, "RTL_ALT"), Some(3000.0));
        assert!(l.params_at(2, 1, T0).is_none());
    }

    #[test]
    fn param_pck_read_over_ftp_is_found() {
        // param.pck: magic 0x671b, 1 parameter, 1 total; float RTL_ALT = 1500.
        let mut pck = vec![0x1b, 0x67, 1, 0, 1, 0];
        pck.push(4); // type float, no flags
        pck.push((("RTL_ALT".len() - 1) as u8) << 4); // no common prefix
        pck.extend(b"RTL_ALT");
        pck.extend(1500f32.to_le_bytes());
        let ftp_msg = |target: u8, p: ftp::Packet| {
            MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                target_network: 0,
                target_system: target,
                target_component: 0,
                payload: p.encode(),
            })
        };
        let packet = |seq, opcode, req_opcode, offset, data: Vec<u8>| ftp::Packet {
            seq,
            session: 2,
            opcode,
            req_opcode,
            size: 0,
            offset,
            data,
            ..Default::default()
        };
        let l = log(&[
            (0, VEHICLE, hb(0)),
            (
                10,
                GCS,
                ftp_msg(1, packet(7, ftp::OPEN_FILE_RO, 0, 0, b"@PARAM/param.pck?withdefaults=1".to_vec())),
            ),
            (
                20,
                VEHICLE,
                ftp_msg(255, packet(8, ftp::ACK, ftp::OPEN_FILE_RO, 0, (pck.len() as u32).to_le_bytes().to_vec())),
            ),
            (30, VEHICLE, ftp_msg(255, packet(10, ftp::ACK, ftp::READ_FILE, 10, pck[10..].to_vec()))),
            (40, VEHICLE, ftp_msg(255, packet(9, ftp::ACK, ftp::READ_FILE, 0, pck[..10].to_vec()))),
        ]);
        let set = l.params_at(1, 1, T0).unwrap();
        assert_eq!(set.params.len(), 1);
        assert_eq!((set.params[0].name.as_str(), set.params[0].value), ("RTL_ALT", 1500.0));
    }

    #[test]
    fn catching_up_after_a_seek_keeps_the_latest_state_and_no_events() {
        let text = MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
            text: "old".into(),
            ..Default::default()
        });
        let l = log(&[
            (0, VEHICLE, hb(1)),
            (10, VEHICLE, text),
            (20, VEHICLE, hb(2)),
            (30, GCS, hb(0)),
            (40, VEHICLE, hb(3)),
        ]);
        // Before message 4: heartbeat mode 2 only (the text is an event, the GCS isn't a vehicle).
        let got: Vec<u32> = l
            .catch_up(4)
            .into_iter()
            .map(|i| match l.message(i) {
                Some((_, MavMessage::HEARTBEAT(h))) => h.custom_mode,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(got, vec![2]);
    }

    #[test]
    fn catching_up_sends_the_heartbeat_before_the_telemetry_logged_before_it() {
        let pos = MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
            lat: 418_594_300,
            ..Default::default()
        });
        let l = log(&[(0, VEHICLE, hb(1)), (10, VEHICLE, pos), (20, VEHICLE, hb(2)), (30, VEHICLE, hb(3))]);
        let ids: Vec<u32> = l.catch_up(3).into_iter().map(|i| l.entries[i].msg_id).collect();
        assert_eq!(ids, vec![0, 33]);
    }

    #[test]
    fn catching_up_sends_each_battery() {
        let battery = |id: u8| MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA { id, ..Default::default() });
        let l = log(&[
            (0, VEHICLE, hb(1)),
            (10, VEHICLE, battery(0)),
            (20, VEHICLE, battery(1)),
            (30, VEHICLE, battery(1)),
        ]);
        assert_eq!(l.catch_up(4), vec![0, 1, 3]);
    }

    #[test]
    fn the_player_feeds_the_log_and_seeks() {
        let l = log(&[(0, VEHICLE, hb(1)), (1, VEHICLE, hb(2)), (2, VEHICLE, hb(3))]);
        let (tx, rx) = std::sync::mpsc::channel();
        let player = Player::start(l, move |e| {
            let _ = tx.send(match e {
                LinkEvent::Played(_, MavMessage::HEARTBEAT(h), _) => h.custom_mode as i32,
                LinkEvent::Restart => -1,
                _ => -2,
            });
        })
        .unwrap();
        player.set_speed(MAX_SPEED);
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((next(), next(), next()), (1, 2, 3));
        // Played to the end: stopped there.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !player.status().ended {
            assert!(Instant::now() < deadline, "never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!player.status().playing);
        assert_eq!(player.status().duration, 0.002);
        // Seek to the last message: a restart, then the state before it, then it (playing again).
        player.seek(0.002);
        player.set_playing(true);
        // (-2: its history, the two heartbeats before.)
        assert_eq!((next(), next(), next(), next(), next()), (-1, -2, -2, 2, 3));
        player.stop();
    }

    #[test]
    fn a_seek_moves_the_epoch_before_its_catch_up_shows_the_new_moment() {
        let l = log(&[(0, VEHICLE, hb(1)), (1000, VEHICLE, hb(2)), (2000, VEHICLE, hb(3))]);
        let me: Arc<std::sync::OnceLock<std::sync::Weak<Player>>> = Arc::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let player = {
            let me = me.clone();
            Player::start(l, move |e| {
                let p = || me.get().and_then(|w| w.upgrade());
                match e {
                    LinkEvent::Restart => _ = tx.send(("restart", p().map(|p| p.status().epoch))),
                    LinkEvent::Played(_, _, played) if played.catch_up => _ = tx.send(("catch-up", p().map(|p| p.status().epoch))),
                    _ => {}
                }
            })
            .unwrap()
        };
        me.set(Arc::downgrade(&player)).unwrap();
        player.set_playing(false);
        player.seek(1.5);
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // The restart (clearing what was shown) still in the old run, the new moment in the new.
        assert_eq!(next(), ("restart", Some(0)));
        assert_eq!(next(), ("catch-up", Some(1)));
        player.stop();
    }

    #[test]
    fn a_heartbeat_sees_a_parameter_fed_before_it_in_the_same_batch() {
        let l = log(&[
            (0, VEHICLE, param("TECS_SYNAIRSPEED", 0.0, 0, 1)),
            (10, VEHICLE, hb(1)),
            (20, VEHICLE, param("TECS_SYNAIRSPEED", 1.0, u16::MAX, 1)),
            (30, VEHICLE, hb(2)),
        ]);
        let me: Arc<std::sync::OnceLock<std::sync::Weak<Player>>> = Arc::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let player = {
            let me = me.clone();
            Player::start(l, move |e| {
                if let LinkEvent::Played(_, MavMessage::HEARTBEAT(_), _) = e {
                    // Hold the feed until the test has the player (and has set the speed).
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while me.get().is_none() && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    let p = me.get().and_then(|w| w.upgrade());
                    let _ = tx.send(p.and_then(|p| p.param(1, 1, "TECS_SYNAIRSPEED")));
                }
            })
            .unwrap()
        };
        // At full speed the rest is one batch, fed before the player's clock moves on.
        player.set_speed(MAX_SPEED);
        me.set(Arc::downgrade(&player)).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), Some(0.0));
        assert_eq!(next(), Some(1.0), "the later value, fed before this heartbeat");
        player.stop();
    }

    #[test]
    fn nav_output_age_is_in_log_time() {
        let nav = MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
            alt_error: 20.0,
            ..Default::default()
        });
        let l = log(&[(0, VEHICLE, hb(1)), (1000, VEHICLE, nav), (5000, VEHICLE, hb(1))]);
        let player = Player::start(l, |_| {}).unwrap();
        player.set_speed(MAX_SPEED);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !player.status().ended {
            assert!(Instant::now() < deadline, "never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Stopped at the end (5 s): the NAV message is 4 s old in the log, however long we wait.
        assert_eq!(player.nav_output_age(1, LogClock::Shown), Some(Duration::from_secs(4)));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(player.nav_output_age(1, LogClock::Shown), Some(Duration::from_secs(4)));
        assert_eq!(player.nav_output_age(2, LogClock::Shown), None);
        player.stop();
    }

    #[test]
    fn terrain_report_age_is_per_component() {
        let report = || {
            MavMessage::TERRAIN_REPORT(apm::TERRAIN_REPORT_DATA {
                spacing: 100,
                ..Default::default()
            })
        };
        let other = MavHeader {
            system_id: 1,
            component_id: 191,
            sequence: 0,
        };
        let l = log(&[(0, VEHICLE, report()), (4000, other, report()), (5000, VEHICLE, hb(1))]);
        let player = Player::start(l, |_| {}).unwrap();
        player.set_speed(MAX_SPEED);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !player.status().ended {
            assert!(Instant::now() < deadline, "never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Another component's report doesn't make the autopilot's 5 s old one fresh.
        assert_eq!(player.terrain_report_age(1, 1, LogClock::Shown), Some(Duration::from_secs(5)));
        assert_eq!(player.terrain_report_age(1, 191, LogClock::Shown), Some(Duration::from_secs(1)));
        player.stop();
    }

    #[test]
    fn a_message_age_is_at_the_message_also_in_a_seek_catch_up() {
        let report = MavMessage::TERRAIN_REPORT(apm::TERRAIN_REPORT_DATA {
            spacing: 100,
            ..Default::default()
        });
        let nav = MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA::default());
        let l = log(&[(0, VEHICLE, hb(1)), (10_000, VEHICLE, report), (11_000, VEHICLE, nav), (20_000, VEHICLE, hb(1))]);
        let me: Arc<std::sync::OnceLock<std::sync::Weak<Player>>> = Arc::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let player = {
            let me = me.clone();
            Player::start(l, move |e| {
                if let LinkEvent::Played(_, MavMessage::NAV_CONTROLLER_OUTPUT(_), _) = e {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while me.get().is_none() && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    let p = me.get().and_then(|w| w.upgrade()).unwrap();
                    let _ = tx.send((p.terrain_report_age(1, 1, LogClock::Message), p.terrain_report_age(1, 1, LogClock::Shown)));
                }
            })
            .unwrap()
        };
        player.set_speed(MAX_SPEED);
        me.set(Arc::downgrade(&player)).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let second = Some(Duration::from_secs(1));
        assert_eq!(next().0, second, "played: the report was 1 s old when the NAV message was recorded");
        // Back to 15 s: the catch-up feeds the report and the NAV message with the clock at 15 s;
        // at the message the report is still 1 s old, at the moment shown 5 s.
        player.seek(15.0);
        assert_eq!(next(), (second, Some(Duration::from_secs(5))));
        player.stop();
    }
}
