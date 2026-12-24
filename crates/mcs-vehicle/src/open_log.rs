//! A flight log opened from disk, read once and shared by everything that shows it: LOG REVIEW
//! (`src-tauri/src/review.rs`: fields, values, texts, modes, paths) and playback (a
//! [`crate::playback::Player`] on [`OpenLog::playback`]). [`open`] hands out the log already
//! open for a path (while anything still holds it, and the file hasn't changed since), so
//! opening a log on REVIEW and in Log Playback at once reads and indexes it once.
//!
//! An ArduPilot DataFlash log (`.bin`) is parsed once ([`mcs_dataflash::Log`]); the telemetry
//! playback plays ([`crate::dataflash_playback`]) is made from that parse the first time it is
//! asked for; a PX4 ULog (`.ulg`) the same way ([`mcs_ulog::Log`], [`crate::ulog_playback`]). A
//! telemetry log (`.tlog`) is indexed once ([`LogFile`]): REVIEW
//! ([`TlogReview`]) and the player share the index.
//!
//! One time axis: seconds from the file's own time zero (a .bin's first record, when a .ulg's
//! logging started, a .tlog's first message). REVIEW's graph, the player's position and bookmarks all count on it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::SystemTime;

use mcs_dataflash::Log;
use mcs_dataflash::log::Values;

use crate::dataflash_playback;
use crate::playback::LogFile;
use crate::tlog_review::TlogReview;
use crate::ulog_playback;

/// What the file is.
pub enum LogSource {
    /// An ArduPilot DataFlash log.
    Bin(Log),
    /// A PX4 ULog.
    Ulog(mcs_ulog::Log),
    /// A telemetry log (or a file named .bin with one inside).
    Tlog(TlogReview),
}

/// A log read from disk (see the module docs).
pub struct OpenLog {
    path: PathBuf,
    source: LogSource,
    /// A .tlog's fields asked for, as the graph's thinning takes them.
    values: Mutex<HashMap<String, Arc<Values>>>,
    /// The log as played: made when first asked for (an onboard log converted), then kept.
    playback: OnceLock<Result<Arc<LogFile>, String>>,
}

impl std::fmt::Debug for OpenLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.source {
            LogSource::Bin(_) => "bin",
            LogSource::Ulog(_) => "ulg",
            LogSource::Tlog(_) => "tlog",
        };
        f.debug_struct("OpenLog").field("path", &self.path).field("source", &kind).finish()
    }
}

/// DataFlash by its first bytes (each message starts 0xA3 0x95; the first is an FMT, 128).
fn dataflash_magic(data: &[u8]) -> bool {
    data.starts_with(&[0xA3, 0x95, 0x80])
}

/// DataFlash by its name: ArduPilot's .bin, or .log (older boards, and logs downloaded as text-less
/// binary under that name).
fn dataflash_name(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin") || e.eq_ignore_ascii_case("log"))
}

impl OpenLog {
    /// Read and index `path` (not shared: [`open`] is). A DataFlash log by its first bytes, or by
    /// its name when its start is damaged; a PX4 log by its first bytes; anything else as a
    /// telemetry log. A file named .bin
    /// that is a telemetry log inside opens as one.
    pub fn read(path: &Path) -> Result<OpenLog, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(path, data)
    }

    /// [`OpenLog::read`] for a file's bytes read already (`path`: its name, which tells a .bin
    /// with a damaged start; nothing is read from disk here).
    pub fn from_bytes(path: &Path, data: Vec<u8>) -> Result<OpenLog, String> {
        let at = |e: String| format!("{}: {e}", path.display());
        if dataflash_magic(&data) {
            return Ok(Self::new(path, LogSource::Bin(Log::parse(data).map_err(at)?)));
        }
        if mcs_ulog::is_ulog(&data) {
            return Ok(Self::new(path, LogSource::Ulog(mcs_ulog::Log::parse(data).map_err(at)?)));
        }
        if ulog_playback::is_ulog_name(path) {
            return Err(at("not a PX4 log (its first bytes aren't a ULog's)".into()));
        }
        if dataflash_name(path) {
            // Damaged at its start, or a telemetry log under that name: whichever reads. A
            // DataFlash read with nothing but formats (a FMT record inside a telemetry message)
            // is the telemetry log, if that reads.
            let bin = Log::parse(data.clone()).map_err(at);
            if bin.as_ref().is_ok_and(|log| !log.records(&[]).is_empty()) {
                return Ok(Self::new(path, LogSource::Bin(bin?)));
            }
            return Self::tlog(path, data).or_else(|_| bin.map(|log| Self::new(path, LogSource::Bin(log))));
        }
        Self::tlog(path, data).map_err(at)
    }

    fn tlog(path: &Path, data: Vec<u8>) -> Result<OpenLog, String> {
        let review = TlogReview::from_bytes(path, data)?;
        Ok(Self::new(path, LogSource::Tlog(review)))
    }

    fn new(path: &Path, source: LogSource) -> OpenLog {
        OpenLog {
            path: path.to_path_buf(),
            source,
            values: Mutex::default(),
            playback: OnceLock::new(),
        }
    }

    /// A log made from a telemetry log already indexed (tests, and logs not from a file).
    pub fn from_log_file(log: LogFile) -> OpenLog {
        let path = log.path().to_path_buf();
        let log = Arc::new(log);
        let open = Self::new(&path, LogSource::Tlog(TlogReview::from_log(log.clone())));
        let _ = open.playback.set(Ok(log));
        open
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn source(&self) -> &LogSource {
        &self.source
    }

    /// Seconds from the log's time zero to its last message.
    pub fn duration(&self) -> f64 {
        match &self.source {
            LogSource::Bin(log) => log.duration(),
            LogSource::Ulog(log) => log.duration(),
            LogSource::Tlog(log) => log.duration(),
        }
    }

    /// A field's values over the whole log, by its id ("GPS[1].Alt", "ATTITUDE.roll"); None: the
    /// log has no such field. Decoded when first asked for, then kept.
    pub fn values(&self, id: &str) -> Option<Arc<Values>> {
        match &self.source {
            LogSource::Bin(log) => log.values(id),
            LogSource::Ulog(log) => log.values(id),
            LogSource::Tlog(log) => {
                let mut cache = self.values.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(v) = cache.get(id) {
                    return Some(v.clone());
                }
                let t = log.values(id)?;
                let v = Arc::new(Values {
                    time: t.time.clone(),
                    value: t.value.clone(),
                });
                cache.insert(id.to_string(), v.clone());
                Some(v)
            }
        }
    }

    /// The log as played back: a .tlog's own index; a .bin's or .ulg's messages turned into the telemetry
    /// the vehicle would have sent (made on the first ask, slow for a big log: off the UI thread).
    /// An error when there is nothing to play (an onboard log with no flight data).
    pub fn playback(&self) -> Result<Arc<LogFile>, String> {
        self.playback
            .get_or_init(|| match &self.source {
                LogSource::Tlog(review) => Ok(review.log_file().clone()),
                LogSource::Bin(log) => {
                    let (bytes, origin) = dataflash_playback::log_as_tlog(&self.path, log)?;
                    Ok(Arc::new(LogFile::from_onboard_log(&self.path, bytes, origin)))
                }
                LogSource::Ulog(log) => {
                    let (bytes, origin) = ulog_playback::log_as_tlog(&self.path, log)?;
                    Ok(Arc::new(LogFile::from_onboard_log(&self.path, bytes, origin)))
                }
            })
            .clone()
    }
}

/// What a file was when it was read: another size or time, and it is read again (a .tlog still
/// being recorded, a log copied over).
#[derive(Debug, Clone, PartialEq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some(Stamp {
        len: m.len(),
        modified: m.modified().ok(),
    })
}

/// The logs open (held by REVIEW or a player), by path; a path's own lock while it is read, so
/// two asks for the same file at once read it once.
#[derive(Default)]
struct Registry {
    open: HashMap<PathBuf, (Stamp, Weak<OpenLog>)>,
    reading: HashMap<PathBuf, Arc<Mutex<()>>>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Mutex::default)
}

/// The key for a path: Windows paths match whatever their case; elsewhere case tells files
/// apart.
fn key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

/// The log at `path`: the one open already (REVIEW's, the player's) if the file is unchanged,
/// else read now. Blocking: call it off the UI thread.
pub fn open(path: &Path) -> Result<Arc<OpenLog>, String> {
    let k = key(path);
    let lock = {
        let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
        r.open.retain(|_, (_, w)| w.strong_count() > 0);
        r.reading.entry(k.clone()).or_default().clone()
    };
    let _reading = lock.lock().unwrap_or_else(|e| e.into_inner());
    let now = stamp(path);
    {
        let r = registry().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, w)) = r.open.get(&k)
            && Some(s) == now.as_ref()
            && let Some(log) = w.upgrade()
        {
            return Ok(log);
        }
    }
    let log = Arc::new(OpenLog::read(path)?);
    let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = now {
        r.open.insert(k.clone(), (s, Arc::downgrade(&log)));
    }
    // Nobody else waiting on this path's lock: it goes (the next ask makes a new one).
    if r.reading.get(&k).is_some_and(|l| Arc::strong_count(l) <= 2) {
        r.reading.remove(&k);
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tlog::encode;
    use mavlink::MavHeader;
    use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcs-open-log-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn heartbeat() -> MavMessage {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            ..Default::default()
        })
    }

    fn tlog_bytes(n: u64) -> Vec<u8> {
        let h = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        (0..n).flat_map(|i| encode(1_765_000_000_000_000 + i * 1_000_000, &h, &heartbeat())).collect()
    }

    fn bin_bytes() -> Vec<u8> {
        use mcs_dataflash::synth::{Value, Writer};
        let mut w = Writer::new();
        // A first record long before the first attitude: playback's first message comes later.
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        w.msg(msg, &[Value::Q(500_000), Value::Z("ArduPlane V4.6.0 (abcdef01)")]);
        let att = w.format("ATT", "Qccccff", "TimeUS,DesRoll,Roll,DesPitch,Pitch,DesYaw,Yaw", None);
        for i in 0..20u64 {
            let c = Value::C(i as i16 * 100);
            w.msg(
                att,
                &[
                    Value::Q(3_000_000 + i * 100_000),
                    Value::C(0),
                    c,
                    Value::C(0),
                    Value::C(0),
                    Value::F(0.0),
                    Value::F(0.0),
                ],
            );
        }
        w.finish()
    }

    #[test]
    fn the_same_file_is_read_once_while_held() {
        let path = temp("once.tlog");
        std::fs::write(&path, tlog_bytes(3)).unwrap();
        let a = open(&path).unwrap();
        let b = open(&path).unwrap();
        assert!(Arc::ptr_eq(&a, &b), "shared while held");
        // Another case of the same path, on Windows: the same file, the same log.
        #[cfg(windows)]
        assert!(Arc::ptr_eq(&a, &open(Path::new(&path.to_string_lossy().to_uppercase())).unwrap()));
        // The player and REVIEW share the .tlog's index too.
        let LogSource::Tlog(review) = a.source() else { panic!("a .tlog") };
        assert!(Arc::ptr_eq(review.log_file(), &a.playback().unwrap()));
        drop((a, b));
        // Nobody holds it: read again.
        let c = open(&path).unwrap();
        assert_eq!(c.playback().unwrap().len(), 3);
        // Changed on disk (still being recorded): read again, not the old one.
        std::fs::write(&path, tlog_bytes(5)).unwrap();
        let d = open(&path).unwrap();
        assert!(!Arc::ptr_eq(&c, &d));
        assert_eq!(d.playback().unwrap().len(), 5);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn asks_at_once_share_one_read() {
        let path = temp("together.tlog");
        std::fs::write(&path, tlog_bytes(50)).unwrap();
        let logs: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn({
                    let p = path.clone();
                    move || open(&p).unwrap()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        assert!(logs.iter().all(|l| Arc::ptr_eq(l, &logs[0])));
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_bin_plays_on_its_own_time_axis() {
        let path = temp("flight.bin");
        std::fs::write(&path, bin_bytes()).unwrap();
        let log = open(&path).unwrap();
        assert!(matches!(log.source(), LogSource::Bin(_)));
        let att = log.values("ATT.Roll").unwrap();
        let file = log.playback().unwrap();
        assert!(Arc::ptr_eq(&file, &log.playback().unwrap()), "converted once");
        // The first ATTITUDE played is at the same second as REVIEW times the first ATT.
        let first = file.entries.iter().find(|e| e.msg_id == 30).unwrap();
        let played = (first.time_us - file.start_us()) as f64 / 1e6;
        assert!((played - att.time[0]).abs() < 1e-6, "{played} vs {}", att.time[0]);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_bin_name_with_a_telemetry_log_inside_opens_as_one() {
        let path = temp("renamed.bin");
        std::fs::write(&path, tlog_bytes(2)).unwrap();
        assert!(matches!(open(&path).unwrap().source(), LogSource::Tlog(_)));
        std::fs::write(&path, b"neither").unwrap();
        assert!(open(&path).is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_format_record_inside_a_telemetry_message_is_not_a_bin() {
        // A complete DataFlash FMT record carried in an FTP message's payload.
        let mut w = mcs_dataflash::synth::Writer::new();
        w.format("XYZ", "Q", "TimeUS", None);
        let fmt = w.finish();
        let mut payload = [0u8; 251];
        payload[..fmt.len()].copy_from_slice(&fmt);
        let h = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let ftp = MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
            target_network: 0,
            target_system: 255,
            target_component: 0,
            payload,
        });
        let mut data = encode(1_765_000_000_000_000, &h, &heartbeat());
        data.extend(encode(1_765_000_001_000_000, &h, &ftp));
        data.extend(encode(1_765_000_002_000_000, &h, &heartbeat()));
        for name in ["inside.bin", "inside.tlog"] {
            let log = OpenLog::from_bytes(Path::new(name), data.clone()).unwrap();
            assert!(matches!(log.source(), LogSource::Tlog(_)), "{name}: a telemetry log");
            assert_eq!(log.playback().unwrap().len(), 3, "{name}: plays");
        }
    }
}
