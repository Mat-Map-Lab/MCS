//! Telemetry logs (`.tlog`): every MAVLink message in and out of a link, with the time it passed.
//!
//! The format is the one Mission Planner and other ground stations read and write (so logs move
//! between them both ways), written here from its description, not from their code: one record per
//! message, an 8-byte **big-endian** count of microseconds since 1970-01-01 UTC followed by the
//! message's MAVLink frame as sent on the wire (v1 `0xFE` or v2 `0xFD`). There is no file header.
//!
//! * [`Recorder`]: writes a log while a link is open. The link's threads only encode the frame and
//!   hand it over; the file is written on a thread of its own, so a slow disk never slows the link.
//! * [`frames`]: reads the records back from a log's bytes. Damaged bytes (a log cut short by a
//!   crash, a corrupt frame) are skipped up to the next good record.
//!
//! Playback (`crate::playback`) feeds a log's messages to the Hub as if they came from a link.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mavlink::dialects::ardupilotmega::MavMessage;
use mavlink::{MavHeader, MavlinkVersion, Message};

/// The file extension, without the dot.
pub const EXTENSION: &str = "tlog";

const MAGIC_V1: u8 = 0xFE;
const MAGIC_V2: u8 = 0xFD;
/// Frame size around the payload: v1 magic + 5 header bytes + 2 CRC; v2 magic + 9 + 2.
const V1_OVERHEAD: usize = 8;
const V2_OVERHEAD: usize = 12;
const V2_SIGNATURE: usize = 13;
const TIMESTAMP: usize = 8;

/// Microseconds since 1970-01-01 UTC, now.
pub fn now_us() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0)
}

/// One record: the timestamp and the MAVLink 2 frame of `msg` from `header`.
pub fn encode(time_us: u64, header: &MavHeader, msg: &MavMessage) -> Vec<u8> {
    let mut out = Vec::with_capacity(TIMESTAMP + 64);
    out.extend_from_slice(&time_us.to_be_bytes());
    // Writing into a Vec can't fail.
    let _ = mavlink::write_v2_msg(&mut out, *header, msg);
    out
}

/// One message read from a log.
#[derive(Debug, Clone)]
pub struct Frame {
    pub time_us: u64,
    /// Where the record (its timestamp) starts in the log's bytes.
    pub offset: usize,
    /// The whole record's length (timestamp + frame).
    pub len: usize,
    pub header: MavHeader,
    pub msg_id: u32,
    /// None: a message this MCS's dialect doesn't know (kept in the count, not decoded).
    pub msg: Option<MavMessage>,
}

/// MAVLink's CRC-16/MCRF4XX (X.25) accumulate step.
fn crc_accumulate(crc: u16, byte: u8) -> u16 {
    let mut tmp = byte ^ (crc as u8);
    tmp ^= tmp << 4;
    (crc >> 8) ^ ((tmp as u16) << 8) ^ ((tmp as u16) << 3) ^ ((tmp as u16) >> 4)
}

fn crc(bytes: &[u8], extra: u8) -> u16 {
    let c = bytes.iter().fold(0xFFFF, |c, &b| crc_accumulate(c, b));
    crc_accumulate(c, extra)
}

/// The record starting at `at` if one is there: its frame's length, header, id and message.
/// `Err(())`: these bytes aren't a record (or a damaged one).
fn record_at(data: &[u8], at: usize) -> Result<Frame, ()> {
    let ts = data.get(at..at + TIMESTAMP).ok_or(())?;
    let time_us = u64::from_be_bytes(ts.try_into().map_err(|_| ())?);
    let f = at + TIMESTAMP;
    let magic = *data.get(f).ok_or(())?;
    let payload_len = *data.get(f + 1).ok_or(())? as usize;
    let (version, header_len, frame_len) = match magic {
        MAGIC_V1 => (MavlinkVersion::V1, 6, payload_len + V1_OVERHEAD),
        MAGIC_V2 => {
            let incompat = *data.get(f + 2).ok_or(())?;
            if incompat & !1 != 0 {
                return Err(()); // a flag this version of MAVLink doesn't define: not a frame
            }
            let signed = if incompat & 1 != 0 { V2_SIGNATURE } else { 0 };
            (MavlinkVersion::V2, 10, payload_len + V2_OVERHEAD + signed)
        }
        _ => return Err(()),
    };
    let frame = data.get(f..f + frame_len).ok_or(())?;
    let (seq, sysid, compid, msg_id) = match (version, frame) {
        (MavlinkVersion::V1, &[_, _, seq, sysid, compid, id, ..]) => (seq, sysid, compid, id as u32),
        (MavlinkVersion::V2, &[_, _, _, _, seq, sysid, compid, a, b, c, ..]) => (seq, sysid, compid, u32::from_le_bytes([a, b, c, 0])),
        _ => return Err(()),
    };
    let crc_at = header_len + payload_len;
    let payload = frame.get(header_len..crc_at).ok_or(())?;
    let got = u16::from_le_bytes(*frame.get(crc_at..).and_then(|b| b.first_chunk()).ok_or(())?);
    let header = MavHeader {
        system_id: sysid as u32,
        component_id: compid,
        sequence: seq,
    };
    let msg = match MavMessage::parse(version, msg_id, payload) {
        Ok(m) => {
            // The checksum covers everything after the magic byte, plus the message's CRC_EXTRA.
            if crc(frame.get(1..crc_at).ok_or(())?, MavMessage::extra_crc(msg_id)) != got {
                return Err(());
            }
            Some(m)
        }
        // A known message whose payload doesn't decode: damaged.
        Err(e) if !matches!(e, mavlink::error::ParserError::UnknownMessage { .. }) => return Err(()),
        // Not in our dialect: its CRC_EXTRA is unknown, so the checksum can't be checked. Taken
        // only when the next record starts right after it (or the log ends), as a real one would.
        Err(_) => {
            let next = f + frame_len;
            let next_ok = next == data.len() || matches!(data.get(next + TIMESTAMP), Some(&MAGIC_V1) | Some(&MAGIC_V2));
            if !next_ok {
                return Err(());
            }
            None
        }
    };
    Ok(Frame {
        time_us,
        offset: at,
        len: TIMESTAMP + frame_len,
        header,
        msg_id,
        msg,
    })
}

/// Every record in a log's bytes, in order; bytes that aren't one are skipped.
pub fn frames(data: &[u8]) -> Frames<'_> {
    Frames { data, at: 0 }
}

pub struct Frames<'a> {
    data: &'a [u8],
    at: usize,
}

impl Iterator for Frames<'_> {
    type Item = Frame;
    fn next(&mut self) -> Option<Frame> {
        while self.at + TIMESTAMP < self.data.len() {
            match record_at(self.data, self.at) {
                Ok(f) => {
                    self.at += f.len;
                    return Some(f);
                }
                Err(()) => self.at += 1,
            }
        }
        None
    }
}

/// The record at `offset` (from a [`Frame`] read earlier).
pub fn frame_at(data: &[u8], offset: usize) -> Option<Frame> {
    record_at(data, offset).ok()
}

// ---------------------------------------------------------------------------------------------
// Recording
// ---------------------------------------------------------------------------------------------

/// How often the writer thread flushes what it has to the file.
const FLUSH_EVERY: Duration = Duration::from_secs(1);

/// Writes one telemetry log while a link is open. [`Recorder::record`] is quick and never blocks
/// on the disk; [`Recorder::finish`] closes the file and files it under the vehicle it recorded.
pub struct Recorder {
    path: Mutex<PathBuf>,
    tx: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    writer: Mutex<Option<JoinHandle<io::Result<()>>>>,
    /// Messages recorded (in and out).
    count: AtomicU64,
    failed: AtomicBool,
}

impl Recorder {
    /// Start a log `<dir>\<name>.tlog` (`dir` is created if needed; a name already taken gets
    /// " (2)", " (3)"…).
    pub fn create(dir: &Path, name: &str) -> io::Result<Recorder> {
        std::fs::create_dir_all(dir)?;
        let path = free_path(dir, name, EXTENSION);
        let file = File::create(&path)?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let writer = std::thread::Builder::new().name("tlog-writer".into()).spawn(move || write_loop(file, rx))?;
        Ok(Recorder {
            path: Mutex::new(path),
            tx: Mutex::new(Some(tx)),
            writer: Mutex::new(Some(writer)),
            count: AtomicU64::new(0),
            failed: AtomicBool::new(false),
        })
    }

    /// The file being written.
    pub fn path(&self) -> PathBuf {
        self.path.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Messages recorded so far.
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Add a message that passed now (either way).
    pub fn record(&self, header: &MavHeader, msg: &MavMessage) {
        let bytes = encode(now_us(), header, msg);
        if let Some(tx) = self.tx.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            if tx.send(bytes).is_ok() {
                self.count.fetch_add(1, Ordering::Relaxed);
            } else if !self.failed.swap(true, Ordering::Relaxed) {
                log::warn!("telemetry log stopped: its writer quit");
            }
        }
    }

    /// Close the file. `vehicle`: the vehicle type (`QUADROTOR`) and system id it recorded; the
    /// log is moved into `<type>\<sysid>\` beside it, as Mission Planner files its logs. None: no
    /// vehicle was heard, so there is nothing to replay and the file is deleted. Returns where the
    /// log is now.
    pub fn finish(&self, vehicle: Option<(&str, u8)>) -> Option<PathBuf> {
        drop(self.tx.lock().unwrap_or_else(PoisonError::into_inner).take());
        if let Some(w) = self.writer.lock().unwrap_or_else(PoisonError::into_inner).take() {
            match w.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("telemetry log could not be written completely: {e}"),
                Err(_) => log::error!("telemetry log writer panicked"),
            }
        }
        let path = self.path();
        let Some((kind, sysid)) = vehicle else {
            let _ = std::fs::remove_file(&path);
            return None;
        };
        let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else {
            return Some(path);
        };
        let dest_dir = dir.join(vehicle_folder(kind, sysid));
        let moved = std::fs::create_dir_all(&dest_dir).and_then(|_| {
            let dest = free_path(&dest_dir, stem, EXTENSION);
            std::fs::rename(&path, &dest).map(|_| dest)
        });
        match moved {
            Ok(dest) => {
                *self.path.lock().unwrap_or_else(PoisonError::into_inner) = dest.clone();
                Some(dest)
            }
            Err(e) => {
                log::warn!("telemetry log left in the logs folder (could not move it into its vehicle's folder: {e})");
                Some(path)
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // Not finished (MCS closing): flush and close the file where it is.
        drop(self.tx.lock().unwrap_or_else(PoisonError::into_inner).take());
        if let Some(w) = self.writer.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = w.join();
        }
    }
}

fn write_loop(file: File, rx: mpsc::Receiver<Vec<u8>>) -> io::Result<()> {
    let mut out = BufWriter::with_capacity(64 * 1024, file);
    let mut result = Ok(());
    let mut flushed = Instant::now();
    loop {
        // By the clock, not when the link is quiet: a live one never is, and what isn't in the file
        // is lost when MCS closes or crashes.
        match rx.recv_timeout(FLUSH_EVERY.saturating_sub(flushed.elapsed())) {
            Ok(bytes) => {
                if result.is_ok() {
                    result = out.write_all(&bytes);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if flushed.elapsed() >= FLUSH_EVERY {
            flushed = Instant::now();
            if result.is_ok() {
                result = out.flush();
            }
        }
    }
    result.and_then(|_| out.flush())
}

/// `<dir>\<name>.<extension>`, or `<name> (2).<extension>`… if that file exists.
pub fn free_path(dir: &Path, name: &str, extension: &str) -> PathBuf {
    let mut path = dir.join(format!("{name}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name} ({n}).{extension}"));
        n += 1;
    }
    path
}

/// A vehicle's folder inside the logs folder: `<vehicle type>\<system id>`.
pub fn vehicle_folder(kind: &str, sysid: u8) -> PathBuf {
    Path::new(&safe_folder_name(kind)).join(sysid.to_string())
}

/// A vehicle type as a folder name (letters, digits, `_` and `-` only).
fn safe_folder_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if s.is_empty() { "UNKNOWN".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mavlink::dialects::ardupilotmega as apm;

    fn hb() -> MavMessage {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: 5,
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED,
            system_status: apm::MavState::MAV_STATE_ACTIVE,
            mavlink_version: 3,
        })
    }

    fn header(sysid: u32, seq: u8) -> MavHeader {
        MavHeader {
            system_id: sysid,
            component_id: 1,
            sequence: seq,
        }
    }

    #[test]
    fn records_read_back_as_written() {
        let mut log = encode(1_700_000_000_000_000, &header(1, 7), &hb());
        // Big-endian microseconds first, then a MAVLink 2 frame.
        assert_eq!(&log[..8], &1_700_000_000_000_000u64.to_be_bytes());
        assert_eq!(log[8], MAGIC_V2);
        log.extend(encode(1_700_000_000_500_000, &header(2, 8), &hb()));
        let got: Vec<Frame> = frames(&log).collect();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].time_us, 1_700_000_000_000_000);
        assert_eq!((got[1].header.system_id, got[1].header.sequence), (2, 8));
        assert_eq!(got[1].msg_id, 0);
        assert!(matches!(got[1].msg, Some(MavMessage::HEARTBEAT(ref h)) if h.custom_mode == 5));
        assert_eq!(got[0].len + got[1].len, log.len());
        assert_eq!(frame_at(&log, got[1].offset).map(|f| f.time_us), Some(1_700_000_000_500_000));
    }

    #[test]
    fn mavlink_1_frames_are_read() {
        let mut log = 42u64.to_be_bytes().to_vec();
        mavlink::write_v1_msg(&mut log, header(3, 1), &hb()).unwrap();
        let got: Vec<Frame> = frames(&log).collect();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].time_us, got[0].header.system_id), (42, 3));
    }

    #[test]
    fn damaged_bytes_are_skipped() {
        let good = encode(1_000, &header(1, 1), &hb());
        let mut log = vec![0xFD, 1, 2, 3, 0xFE]; // junk at the start
        log.extend(&good);
        let mut corrupt = encode(2_000, &header(1, 2), &hb());
        let n = corrupt.len();
        corrupt[n - 4] ^= 0x55; // payload byte changed: the checksum no longer matches
        log.extend(&corrupt);
        log.extend(encode(3_000, &header(1, 3), &hb()));
        log.extend(&good[..10]); // cut short (MCS closed mid-write)
        let times: Vec<u64> = frames(&log).map(|f| f.time_us).collect();
        assert_eq!(times, vec![1_000, 3_000]);
    }

    /// What was recorded is in the file while the link goes on, however busy it is.
    #[test]
    fn a_busy_log_reaches_the_disk() {
        let dir = std::env::temp_dir().join(format!("mcs-tlog-busy-{}", std::process::id()));
        let rec = Recorder::create(&dir, "busy").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let on_disk = || std::fs::metadata(rec.path()).map_or(0, |m| m.len());
        while on_disk() == 0 && Instant::now() < deadline {
            rec.record(&header(1, 1), &hb());
            std::thread::sleep(Duration::from_millis(20));
        }
        // Far less than the buffer holds: it was written because of the time.
        assert!((1..60_000).contains(&on_disk()), "{} bytes", on_disk());
        rec.finish(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorder_writes_and_files_the_log_under_its_vehicle() {
        let dir = std::env::temp_dir().join(format!("mcs-tlog-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rec = Recorder::create(&dir, "2026-12-08 14-03-22").unwrap();
        assert_eq!(rec.path(), dir.join("2026-12-08 14-03-22.tlog"));
        rec.record(&header(1, 1), &hb());
        rec.record(&header(255, 1), &hb());
        assert_eq!(rec.count(), 2);
        let moved = rec.finish(Some(("FIXED_WING", 1))).unwrap();
        assert_eq!(moved, dir.join("FIXED_WING").join("1").join("2026-12-08 14-03-22.tlog"));
        let bytes = std::fs::read(&moved).unwrap();
        assert_eq!(frames(&bytes).count(), 2);

        // The same name again gets a number; a log with no vehicle is deleted.
        let again = Recorder::create(&dir, "2026-12-08 14-03-22").unwrap();
        assert_eq!(again.path(), dir.join("2026-12-08 14-03-22.tlog"));
        let third = Recorder::create(&dir, "2026-12-08 14-03-22").unwrap();
        assert_eq!(third.path(), dir.join("2026-12-08 14-03-22 (2).tlog"));
        assert!(third.finish(None).is_none());
        assert!(!dir.join("2026-12-08 14-03-22 (2).tlog").exists());
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
