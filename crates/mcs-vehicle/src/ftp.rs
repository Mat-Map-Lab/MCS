//! MAVLink FTP (https://mavlink.io/en/services/ftp.html): the vehicle's files (an ArduPilot SD
//! card and its virtual folders `@PARAM`, `@SYS`, `@ROMFS`; PX4's file system).
//!
//! Every request carries a sequence number; the reply echoes the opcode in `req_opcode` and uses
//! `seq + 1`. Requests are retried on timeout (lossy radio links), re-sending the same sequence
//! number so a late reply to an earlier attempt still matches. Reads use burst mode (the vehicle
//! streams the file), filling packets lost on the way with single reads; vehicles without burst
//! mode get single reads throughout.
//!
//! One conversation at a time: an autopilot has few FTP sessions (ArduPilot one), and transfers
//! start by resetting them, so [`Ftp`] holds a lock for as long as it lives. The parameter
//! download only tries the lock ([`read_file`]) and uses the list protocol while a file
//! transfer runs.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use serde::{Deserialize, Serialize};

use crate::hub::{Hub, Subscription};

const STEP_TIMEOUT: Duration = Duration::from_millis(1000);
const RETRIES: usize = 5;
/// A burst that goes quiet this long has ended (its last packets were lost).
const BURST_IDLE: Duration = Duration::from_millis(500);
/// The vehicle reads the whole file to compute a CRC: give it longer.
const CRC_TIMEOUT: Duration = Duration::from_secs(10);
/// What an upload's staging names add to its path: `.<tag>.part`.
const STAGING_EXTRA: usize = 10;
/// Largest data block in one FTP payload.
pub const MAX_DATA: usize = 239;

// Opcodes.
pub const TERMINATE_SESSION: u8 = 1;
pub const RESET_SESSIONS: u8 = 2;
pub const LIST_DIRECTORY: u8 = 3;
pub const OPEN_FILE_RO: u8 = 4;
pub const READ_FILE: u8 = 5;
pub const CREATE_FILE: u8 = 6;
pub const WRITE_FILE: u8 = 7;
pub const REMOVE_FILE: u8 = 8;
pub const CREATE_DIRECTORY: u8 = 9;
pub const REMOVE_DIRECTORY: u8 = 10;
pub const RENAME: u8 = 13;
pub const CALC_FILE_CRC32: u8 = 14;
pub const BURST_READ_FILE: u8 = 15;
pub const ACK: u8 = 128;
pub const NAK: u8 = 129;
// NAK error codes (first data byte).
pub const ERR_FAIL: u8 = 1;
pub const ERR_INVALID_SESSION: u8 = 4;
pub const ERR_EOF: u8 = 6;
pub const ERR_UNKNOWN_COMMAND: u8 = 7;
pub const ERR_FILE_EXISTS: u8 = 8;
pub const ERR_FILE_NOT_FOUND: u8 = 10;

/// One FTP payload (the 251-byte `payload` of FILE_TRANSFER_PROTOCOL).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Packet {
    pub seq: u16,
    pub session: u8,
    pub opcode: u8,
    pub req_opcode: u8,
    /// The last packet of a burst.
    pub burst_complete: bool,
    /// Data size; for read requests, the number of bytes wanted (no data is sent).
    pub size: u8,
    pub offset: u32,
    pub data: Vec<u8>,
}

impl Packet {
    pub fn encode(&self) -> [u8; 251] {
        let mut p = [0u8; 251];
        p[0..2].copy_from_slice(&self.seq.to_le_bytes());
        p[2] = self.session;
        p[3] = self.opcode;
        let n = self.data.len().min(MAX_DATA);
        p[4] = if n > 0 { n as u8 } else { self.size };
        p[5] = self.req_opcode;
        p[6] = self.burst_complete as u8;
        p[8..12].copy_from_slice(&self.offset.to_le_bytes());
        for (to, from) in p.iter_mut().skip(12).zip(self.data.iter().take(n)) {
            *to = *from;
        }
        p
    }

    pub fn decode(p: &[u8; 251]) -> Packet {
        let size = (p[4] as usize).min(MAX_DATA);
        Packet {
            seq: u16::from_le_bytes([p[0], p[1]]),
            session: p[2],
            opcode: p[3],
            req_opcode: p[5],
            burst_complete: p[6] != 0,
            size: size as u8,
            offset: u32::from_le_bytes([p[8], p[9], p[10], p[11]]),
            data: p.iter().skip(12).take(size).copied().collect(),
        }
    }

    fn nak_code(&self) -> Option<u8> {
        if self.opcode == NAK {
            Some(self.data.first().copied().unwrap_or(ERR_FAIL))
        } else {
            None
        }
    }
}

/// What a directory entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FtpEntryKind {
    File,
    Dir,
}

/// One entry of a vehicle folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpEntry {
    pub name: String,
    pub kind: FtpEntryKind,
    /// Bytes (0 for folders, and for virtual files whose size the vehicle doesn't know).
    pub size: u64,
}

/// MAVLink FTP's CRC32 (`CalcFileCRC32`): the common table (polynomial 0xEDB88320) started at 0
/// with no final inversion, as ArduPilot and PX4 compute it.
pub fn crc32(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    crc
}

fn nak_text(p: &Packet) -> String {
    match p.data.first() {
        Some(1) => "failed".into(),
        Some(2) => format!("failed (errno {})", p.data.get(1).copied().unwrap_or(0)),
        Some(3) => "invalid data size".into(),
        Some(4) => "invalid session".into(),
        Some(5) => "no sessions available (another transfer is running)".into(),
        Some(6) => "end of file".into(),
        Some(7) => "not supported by this vehicle".into(),
        Some(8) => "already exists".into(),
        Some(9) => "write protected".into(),
        Some(10) => "not found".into(),
        Some(c) => format!("error {c}"),
        None => "failed".into(),
    }
}

/// Every FTP conversation with any vehicle, one at a time.
static LOCK: Mutex<()> = Mutex::new(());
/// Sequence numbers run on across conversations: a vehicle answers a repeated number with its
/// last reply again, so a new conversation must not start where the last one began.
static SEQ: AtomicU16 = AtomicU16::new(0);

/// Reports `(bytes done, total bytes)`; total is 0 when the vehicle doesn't say.
pub type FtpProgress<'a> = &'a dyn Fn(u64, u64);

/// A conversation with one component's FTP server. Holds the FTP lock while it lives.
pub struct Ftp<'a> {
    hub: &'a Hub,
    /// The link the conversation started on ([`Hub::link_id`]): it never sends on another.
    link: u64,
    sub: Subscription,
    sysid: u8,
    compid: u8,
    cancel: Option<&'a AtomicBool>,
    _lock: MutexGuard<'static, ()>,
}

impl<'a> Ftp<'a> {
    /// Waits for any other conversation to finish first.
    pub fn new(hub: &'a Hub, sysid: u8, compid: u8) -> Ftp<'a> {
        Self::new_on(hub, hub.link_id(), sysid, compid)
    }

    /// As [`Ftp::new`], for a target resolved on link `link` ([`Hub::link_id`]): if that link
    /// closes or another replaces it while this waits (or later), every request fails.
    pub fn new_on(hub: &'a Hub, link: u64, sysid: u8, compid: u8) -> Ftp<'a> {
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        Self::with_lock(hub, link, sysid, compid, lock)
    }

    /// None while another conversation runs.
    pub fn try_new(hub: &'a Hub, sysid: u8, compid: u8) -> Option<Ftp<'a>> {
        let link = hub.link_id();
        let lock = match LOCK.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        Some(Self::with_lock(hub, link, sysid, compid, lock))
    }

    fn with_lock(hub: &'a Hub, link: u64, sysid: u8, compid: u8, lock: MutexGuard<'static, ()>) -> Ftp<'a> {
        let sub = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
            h.system_id == sysid as u32 && h.component_id == compid && matches!(m, MavMessage::FILE_TRANSFER_PROTOCOL(_))
        });
        Ftp {
            hub,
            link,
            sub,
            sysid,
            compid,
            cancel: None,
            _lock: lock,
        }
    }

    /// Stop a read, write or listing when `flag` becomes true (checked between packets).
    pub fn cancel_on(mut self, flag: &'a AtomicBool) -> Self {
        self.cancel = Some(flag);
        self
    }

    /// Err("cancelled") once the cancel flag is set.
    pub fn cancelled(&self) -> Result<(), String> {
        match self.cancel {
            Some(c) if c.load(Ordering::Relaxed) => Err("cancelled".into()),
            _ => Ok(()),
        }
    }

    /// Send a request with sequence number `seq`.
    fn send_seq(&self, seq: u16, opcode: u8, session: u8, offset: u32, size: u8, data: &[u8]) -> Result<(), String> {
        let req = Packet {
            seq,
            session,
            opcode,
            size,
            offset,
            data: data.to_vec(),
            ..Default::default()
        };
        self.hub.send_on(
            self.link,
            &MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                target_network: 0,
                target_system: self.sysid,
                target_component: self.compid,
                payload: req.encode(),
            }),
        )
    }

    fn next_seq(&mut self) -> u16 {
        // The reply carries seq + 1: step by 2 so it never equals the next request's.
        SEQ.fetch_add(2, Ordering::Relaxed).wrapping_add(2)
    }

    /// A burst numbered `seq` uses `seq + 1 ..= seq + replies` for its replies, and the vehicle
    /// keeps the last one to send again to a request numbered one less: move the next request
    /// past them all.
    fn skip_burst(&mut self, seq: u16, replies: u32) {
        let last = seq.wrapping_add(replies.min(u16::MAX as u32 / 2) as u16);
        // next_seq() gives last + 3, whose seq + 1 (last + 4) no burst reply has.
        SEQ.store(last.wrapping_add(1), Ordering::Relaxed);
    }

    /// Send a request and wait for its ACK / NAK (retrying). Returns the reply.
    fn request(&mut self, opcode: u8, session: u8, offset: u32, size: u8, data: &[u8]) -> Result<Packet, String> {
        self.request_with(opcode, session, offset, size, data, STEP_TIMEOUT)
    }

    fn request_with(&mut self, opcode: u8, session: u8, offset: u32, size: u8, data: &[u8], timeout: Duration) -> Result<Packet, String> {
        if data.len() > MAX_DATA {
            return Err(format!("path too long for MAVLink FTP ({} bytes, at most {MAX_DATA})", data.len()));
        }
        let mut seq = self.next_seq();
        for attempt in 0..RETRIES {
            if attempt > 0 {
                self.cancelled()?;
            }
            self.send_seq(seq, opcode, session, offset, size, data)?;
            let deadline = Instant::now() + timeout;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let Some((_, MavMessage::FILE_TRANSFER_PROTOCOL(f))) = self.sub.recv_timeout(left) else {
                    break;
                };
                let reply = Packet::decode(&f.payload);
                if reply.seq != seq.wrapping_add(1) || !(reply.opcode == ACK || reply.opcode == NAK) {
                    continue;
                }
                if reply.req_opcode == opcode {
                    return Ok(reply);
                }
                // The vehicle took ours for a retry of an earlier request and sent that one's
                // reply again (a burst's lost tail can run past `skip_burst`): renumber and resend.
                seq = self.next_seq();
                break;
            }
        }
        Err("the vehicle doesn't answer MAVLink FTP".into())
    }

    /// A request whose NAK is an error: `what` names it for the message.
    fn expect_ack(&mut self, what: &str, opcode: u8, session: u8, offset: u32, data: &[u8]) -> Result<Packet, String> {
        let r = self.request(opcode, session, offset, 0, data)?;
        if r.opcode == NAK {
            return Err(format!("{what}: {}", nak_text(&r)));
        }
        Ok(r)
    }

    /// Close every session the vehicle has open (a stale one from an aborted transfer would make
    /// the next open fail). No answer is fine.
    fn reset_sessions(&mut self) {
        self.uncancellable(|ftp| {
            let _ = ftp.request(RESET_SESSIONS, 0, 0, 0, &[]);
        });
    }

    fn terminate(&mut self, session: u8) {
        self.uncancellable(|ftp| {
            let _ = ftp.request(TERMINATE_SESSION, session, 0, 0, &[]);
        });
    }

    /// The entries of folder `path` ("/" is the root), folders first, then by name.
    pub fn list(&mut self, path: &str) -> Result<Vec<FtpEntry>, String> {
        let mut out = Vec::new();
        let mut index = 0u32;
        loop {
            self.cancelled()?;
            let r = self.request(LIST_DIRECTORY, 0, index, 0, path.as_bytes())?;
            match r.nak_code() {
                Some(ERR_EOF) => break,
                Some(_) => return Err(format!("list {path}: {}", nak_text(&r))),
                None => {}
            }
            let mut count = 0;
            for raw in r.data.split(|&b| b == 0).filter(|e| !e.is_empty()) {
                count += 1;
                let Some((kind, name)) = raw.split_first() else { continue };
                let text = String::from_utf8_lossy(name);
                match *kind {
                    b'F' => {
                        let (name, size) = text.split_once('\t').unwrap_or((&text, "0"));
                        out.push(FtpEntry {
                            name: name.into(),
                            kind: FtpEntryKind::File,
                            size: size.trim().parse().unwrap_or(0),
                        });
                    }
                    b'D' if text != "." && text != ".." => out.push(FtpEntry {
                        name: text.into(),
                        kind: FtpEntryKind::Dir,
                        size: 0,
                    }),
                    _ => {} // 'S' (skipped: neither file nor folder), "." and ".."
                }
            }
            if count == 0 {
                break;
            }
            index += count;
        }
        out.sort_by_key(|e| (e.kind != FtpEntryKind::Dir, e.name.to_lowercase()));
        Ok(out)
    }

    /// Read a whole file.
    pub fn read(&mut self, path: &str, progress: FtpProgress) -> Result<Vec<u8>, String> {
        Ok(self.read_at_most(path, u32::MAX, progress)?.unwrap_or_default())
    }

    /// Read a whole file of at most `max` bytes; None (having read a little more, or nothing
    /// when the vehicle gives the size) when it is bigger.
    pub fn read_at_most(&mut self, path: &str, max: u32, progress: FtpProgress) -> Result<Option<Vec<u8>>, String> {
        self.reset_sessions();
        let open = self.expect_ack(&format!("open {path}"), OPEN_FILE_RO, 0, 0, path.as_bytes())?;
        let session = open.session;
        let size = match open.data.first_chunk() {
            Some(b) => u32::from_le_bytes(*b),
            None => 0,
        };
        let result = if size > max {
            Ok(None)
        } else {
            self.read_session(path, session, size, max, progress)
        };
        self.terminate(session);
        result
    }

    fn read_session(&mut self, path: &str, session: u8, size: u32, max: u32, progress: FtpProgress) -> Result<Option<Vec<u8>>, String> {
        let mut file = Assembly::new(size);
        let mut burst = true;
        let mut quiet_bursts = 0;
        while !file.done() {
            self.cancelled()?;
            if file.bytes() > max as u64 {
                return Ok(None);
            }
            if !burst {
                let at = file.next();
                self.read_one(path, session, at, &mut file)?;
                progress(file.bytes(), size as u64);
                continue;
            }
            let before = file.bytes();
            match self.burst(session, &mut file, max, progress)? {
                BurstEnd::Ended => {}
                // No burst mode, or a burst that hit the end of the file: whatever is still
                // missing is read one packet at a time (a single read's end of file is exact).
                BurstEnd::Unsupported | BurstEnd::EndOfFile => burst = false,
                BurstEnd::Error(e) => return Err(format!("read {path}: {e}")),
            }
            while let Some(at) = file.hole() {
                self.cancelled()?;
                if file.bytes() > max as u64 {
                    return Ok(None);
                }
                self.read_one(path, session, at, &mut file)?;
                progress(file.bytes(), size as u64);
            }
            if file.bytes() == before && !file.done() {
                quiet_bursts += 1;
                if quiet_bursts >= RETRIES {
                    return Err(format!("read {path}: the vehicle stopped sending"));
                }
            } else {
                quiet_bursts = 0;
            }
        }
        Ok(Some(file.finish()))
    }

    fn read_one(&mut self, path: &str, session: u8, at: u32, file: &mut Assembly) -> Result<(), String> {
        let r = self.request(READ_FILE, session, at, MAX_DATA as u8, &[])?;
        match r.nak_code() {
            Some(ERR_EOF) => file.eof_at(at),
            Some(_) => return Err(format!("read {path}: {}", nak_text(&r))),
            None => file.put(r.offset, &r.data),
        }
        Ok(())
    }

    /// One burst from the first missing byte; ends at the vehicle's `burst_complete` or end of
    /// file, or when it goes quiet.
    fn burst(&mut self, session: u8, file: &mut Assembly, max: u32, progress: FtpProgress) -> Result<BurstEnd, String> {
        let start = file.next();
        let seq = self.next_seq();
        let mut heard = 0;
        let end = self.burst_from(seq, start, session, file, max, progress, &mut heard);
        // Every reply the vehicle may have sent: one per packet to the end of the file, and the
        // end; with no size, those heard and a margin for a lost tail.
        let replies = match file.size {
            0 => heard + 64,
            s => heard.max(s.saturating_sub(start).div_ceil(MAX_DATA as u32) + 1),
        };
        self.skip_burst(seq, replies);
        end
    }

    #[allow(clippy::too_many_arguments)]
    fn burst_from(
        &mut self,
        seq: u16,
        start: u32,
        session: u8,
        file: &mut Assembly,
        max: u32,
        progress: FtpProgress,
        replies: &mut u32,
    ) -> Result<BurstEnd, String> {
        let mut heard = false;
        let mut attempts = 0;
        let mut deadline = Instant::now();
        // Once heard, the burst ends BURST_IDLE after its last reply (other traffic doesn't count).
        let mut idle = Instant::now();
        loop {
            if !heard && Instant::now() >= deadline {
                if attempts == RETRIES {
                    return Err("the vehicle doesn't answer MAVLink FTP".into());
                }
                attempts += 1;
                self.send_seq(seq, BURST_READ_FILE, session, start, MAX_DATA as u8, &[])?;
                deadline = Instant::now() + STEP_TIMEOUT;
            }
            self.cancelled()?;
            let wait = if heard { idle } else { deadline }.saturating_duration_since(Instant::now());
            if heard && wait.is_zero() {
                return Ok(BurstEnd::Ended);
            }
            let Some((_, MavMessage::FILE_TRANSFER_PROTOCOL(f))) = self.sub.recv_timeout(wait) else {
                if heard {
                    return Ok(BurstEnd::Ended);
                }
                continue;
            };
            let r = Packet::decode(&f.payload);
            if r.req_opcode != BURST_READ_FILE || r.session != session || !(r.opcode == ACK || r.opcode == NAK) {
                continue;
            }
            // The tail of an earlier burst counts from an older sequence number: ignore it.
            if (r.seq.wrapping_sub(seq) as i16) <= 0 {
                continue;
            }
            heard = true;
            idle = Instant::now() + BURST_IDLE;
            *replies = (*replies).max(r.seq.wrapping_sub(seq) as u32);
            match r.nak_code() {
                Some(ERR_EOF) => return Ok(BurstEnd::EndOfFile),
                Some(ERR_UNKNOWN_COMMAND) => return Ok(BurstEnd::Unsupported),
                Some(_) => return Ok(BurstEnd::Error(nak_text(&r))),
                None => {}
            }
            file.put(r.offset, &r.data);
            progress(file.bytes(), file.size as u64);
            if r.burst_complete || file.done() || file.bytes() > max as u64 {
                return Ok(BurstEnd::Ended);
            }
        }
    }

    /// Write a whole file, replacing one that exists. The data goes to `<path>.part` first and
    /// is compared with the vehicle's CRC32 (when the vehicle computes one); only then does it
    /// take the place of `path`, so a failed, cancelled or corrupt upload leaves the old file.
    pub fn write(&mut self, path: &str, data: &[u8], progress: FtpProgress) -> Result<(), String> {
        // The renames at the end name two paths in one packet: refuse before touching anything.
        if 2 * path.len() + STAGING_EXTRA + 1 > MAX_DATA {
            return Err(format!(
                "{path}: path too long to replace over MAVLink FTP (at most {} bytes)",
                (MAX_DATA - STAGING_EXTRA - 1) / 2
            ));
        }
        self.reset_sessions();
        // Names of this upload's own, beside `path` (CreateFile can truncate a file that exists,
        // so a name in use is never created over: another is picked).
        let (part, old, session) = self.staging(path)?;
        let total = data.len() as u64;
        let mut written = Ok(());
        for (i, chunk) in data.chunks(MAX_DATA).enumerate() {
            let offset = (i * MAX_DATA) as u32;
            written = self
                .cancelled()
                .and_then(|_| self.expect_ack(&format!("write {path}"), WRITE_FILE, session, offset, chunk).map(|_| ()));
            if written.is_err() {
                break;
            }
            progress(offset as u64 + chunk.len() as u64, total);
        }
        self.terminate(session);
        let checked = written.and_then(|_| match self.crc(&part)? {
            Some(remote) if remote != crc32(0, data) => Err(format!("write {path}: the vehicle's copy doesn't match (CRC32 differs)")),
            _ => Ok(()),
        });
        // Cancel up to here (the CRC can take a while) still leaves the old file.
        let checked = checked.and_then(|_| self.cancelled());
        if let Err(e) = checked {
            self.discard(&part);
            return Err(e);
        }
        // Past here Cancel is ignored: a replace under way always finishes or undoes itself.
        self.uncancellable(|ftp| ftp.replace(path, &part, &old))
    }

    /// Put the checked upload `part` in the place of `path`. Some file systems rename over an
    /// existing file, others (FAT) refuse: there the old file steps aside to `old` first, and
    /// comes back if the new one can't take its place. The old file is never removed before the
    /// new one is in place, and an error says where both files are.
    fn replace(&mut self, path: &str, part: &str, old: &str) -> Result<(), String> {
        let lost = |e: &str, where_: String| format!("{path}: the vehicle stopped answering while replacing it ({e}): {where_}");
        let first = match self.rename_checked(part, path) {
            Moved::Yes => return Ok(()),
            Moved::No(e) => e,
            Moved::Unknown(e) => return Err(lost(&e, format!("the upload is in {part} or already in {path}"))),
        };
        match self.rename_checked(path, old) {
            Moved::Yes => {}
            Moved::No(e) => {
                self.discard(part);
                return Err(format!("{path} was left as it was: the vehicle can't replace it ({first}; {e})"));
            }
            Moved::Unknown(e) => return Err(lost(&e, format!("the old file is in {path} or {old}, the upload in {part}"))),
        }
        match self.rename_checked(part, path) {
            Moved::Yes => {
                self.discard(old);
                Ok(())
            }
            Moved::No(e) => match self.rename_checked(old, path) {
                Moved::Yes => {
                    self.discard(part);
                    Err(format!("{path} was left as it was: the vehicle can't replace it ({e})"))
                }
                Moved::No(back) => Err(format!("{e}; {back}: the old file is in {old}, the upload in {part}")),
                Moved::Unknown(back) => Err(lost(
                    &format!("{e}; {back}"),
                    format!("the old file is in {old} or {path}, the upload in {part}"),
                )),
            },
            Moved::Unknown(e) => Err(lost(&e, format!("the old file is in {old}, the upload in {part} or {path}"))),
        }
    }

    /// Rename, and when no ACK says it happened, look: a lost answer can hide a rename the
    /// vehicle made.
    fn rename_checked(&mut self, from: &str, to: &str) -> Moved {
        let Err(e) = self.rename(from, to) else { return Moved::Yes };
        match (self.exists(from), self.exists(to)) {
            (Ok(false), Ok(true)) => Moved::Yes,
            (Ok(true), _) => Moved::No(e),
            _ => Moved::Unknown(e),
        }
    }

    /// Run `f` with Cancel ignored (cleanup, and a replace under way, always finish).
    fn uncancellable<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let cancel = self.cancel.take();
        let out = f(self);
        self.cancel = cancel;
        out
    }

    /// Remove a staging file of our own; no answer is fine.
    fn discard(&mut self, path: &str) {
        self.uncancellable(|ftp| {
            let _ = ftp.request(REMOVE_FILE, 0, 0, 0, path.as_bytes());
        });
    }

    /// Whether something is at `path` (a file opens; anything but "not found" counts as there).
    fn exists(&mut self, path: &str) -> Result<bool, String> {
        let r = self.request(OPEN_FILE_RO, 0, 0, 0, path.as_bytes())?;
        match r.nak_code() {
            None => {
                self.terminate(r.session);
                Ok(true)
            }
            Some(ERR_FILE_NOT_FOUND) => Ok(false),
            Some(_) => Ok(true),
        }
    }

    /// Two free names beside `path` for an upload (`<path>.<tag>.part`, `<path>.<tag>.old`),
    /// the first created and open for writing: (part, old, session).
    fn staging(&mut self, path: &str) -> Result<(String, String, u8), String> {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        for i in 0..8u32 {
            let tag = format!("{:04x}", (seed >> 8).wrapping_add(i.wrapping_mul(0x9E37)) & 0xffff);
            let (part, old) = (format!("{path}.{tag}.part"), format!("{path}.{tag}.old"));
            if self.exists(&part)? || self.exists(&old)? {
                continue;
            }
            let create = self.request(CREATE_FILE, 0, 0, 0, part.as_bytes())?;
            match create.nak_code() {
                None => return Ok((part, old, create.session)),
                Some(ERR_FILE_EXISTS) => continue,
                Some(_) => return Err(format!("create {part}: {}", nak_text(&create))),
            }
        }
        Err(format!("{path}: no free name beside it to upload to"))
    }

    /// The vehicle's CRC32 of a file; None when the vehicle can't compute one.
    pub fn crc(&mut self, path: &str) -> Result<Option<u32>, String> {
        let r = self.request_with(CALC_FILE_CRC32, 0, 0, 0, path.as_bytes(), CRC_TIMEOUT)?;
        match r.nak_code() {
            Some(ERR_UNKNOWN_COMMAND) => Ok(None),
            Some(_) => Err(format!("CRC of {path}: {}", nak_text(&r))),
            None => match r.data.first_chunk() {
                Some(b) => Ok(Some(u32::from_le_bytes(*b))),
                None => Err(format!("CRC of {path}: no value in the reply")),
            },
        }
    }

    pub fn remove_file(&mut self, path: &str) -> Result<(), String> {
        self.expect_ack(&format!("delete {path}"), REMOVE_FILE, 0, 0, path.as_bytes()).map(|_| ())
    }

    pub fn create_dir(&mut self, path: &str) -> Result<(), String> {
        self.expect_ack(&format!("create folder {path}"), CREATE_DIRECTORY, 0, 0, path.as_bytes())
            .map(|_| ())
    }

    /// Remove an empty folder.
    pub fn remove_dir(&mut self, path: &str) -> Result<(), String> {
        self.expect_ack(&format!("delete folder {path}"), REMOVE_DIRECTORY, 0, 0, path.as_bytes())
            .map(|_| ())
    }

    /// Rename or move a file or folder.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let mut data = from.as_bytes().to_vec();
        data.push(0);
        data.extend_from_slice(to.as_bytes());
        self.expect_ack(&format!("rename {from}"), RENAME, 0, 0, &data).map(|_| ())
    }
}

/// Where a renamed file is.
enum Moved {
    Yes,
    /// Still where it was (the error says why).
    No(String),
    /// The vehicle can't say.
    Unknown(String),
}

enum BurstEnd {
    /// Complete or quiet: holes are filled next, then another burst.
    Ended,
    /// The vehicle reached the end of the file.
    EndOfFile,
    /// The vehicle has no burst reads.
    Unsupported,
    Error(String),
}

/// A file arriving in pieces, possibly out of order and with gaps.
struct Assembly {
    /// Size from the open (0: unknown, read until the end of the file).
    size: u32,
    /// Bytes 0.. received without a gap.
    head: Vec<u8>,
    /// Pieces past a gap, by offset.
    ahead: BTreeMap<u32, Vec<u8>>,
    /// Bytes in `ahead` (kept, not summed: a burst that lost its first packet piles up there).
    ahead_bytes: u64,
    /// Where the file ends: a single read's end of file (or an empty read).
    eof: Option<u32>,
}

impl Assembly {
    fn new(size: u32) -> Self {
        Assembly {
            size,
            head: Vec::with_capacity(size.min(64 << 20) as usize),
            ahead: BTreeMap::new(),
            ahead_bytes: 0,
            eof: None,
        }
    }

    fn end(&self) -> Option<u32> {
        match (self.size, self.eof) {
            (0, e) => e,
            (s, e) => Some(e.map_or(s, |e| e.min(s))),
        }
    }

    fn put(&mut self, offset: u32, data: &[u8]) {
        if data.is_empty() {
            self.eof_at(offset);
            return;
        }
        let have = self.head.len() as u32;
        if offset > have {
            self.ahead_bytes += data.len() as u64;
            if let Some(was) = self.ahead.insert(offset, data.to_vec()) {
                self.ahead_bytes -= was.len() as u64;
            }
        } else if offset + data.len() as u32 > have {
            self.head.extend_from_slice(data.get((have - offset) as usize..).unwrap_or_default());
        }
        // A short read isn't the end: ArduPilot's virtual files (param.pck) send whole entries.
        self.drain();
    }

    fn drain(&mut self) {
        while let Some(entry) = self.ahead.first_entry() {
            let have = self.head.len() as u32;
            let at = *entry.key();
            if at > have {
                break;
            }
            let piece = entry.remove();
            self.ahead_bytes -= piece.len() as u64;
            if at + piece.len() as u32 > have {
                self.head.extend_from_slice(piece.get((have - at) as usize..).unwrap_or_default());
            }
        }
    }

    fn eof_at(&mut self, at: u32) {
        self.eof = Some(self.eof.map_or(at, |e| e.min(at)));
    }

    fn next(&self) -> u32 {
        self.head.len() as u32
    }

    /// The first missing byte before data already received, if any.
    fn hole(&self) -> Option<u32> {
        if self.ahead.is_empty() || self.done() { None } else { Some(self.next()) }
    }

    fn bytes(&self) -> u64 {
        self.head.len() as u64 + self.ahead_bytes
    }

    fn done(&self) -> bool {
        self.end().is_some_and(|e| self.head.len() as u32 >= e)
    }

    fn finish(mut self) -> Vec<u8> {
        if let Some(e) = self.end() {
            self.head.truncate(e as usize);
        }
        self.head
    }
}

/// Read a whole file from the vehicle without waiting for the FTP lock: Err when another
/// transfer is running. `progress(bytes_so_far, total_bytes_if_known)`.
pub fn read_file(hub: &Hub, sysid: u8, compid: u8, path: &str, progress: &dyn Fn(usize, usize)) -> Result<Vec<u8>, String> {
    let Some(mut ftp) = Ftp::try_new(hub, sysid, compid) else {
        return Err("a file transfer is running".into());
    };
    ftp.read(path, &|done, total| progress(done as usize, total as usize))
}

/// Join a folder and a name with one `/`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_round_trips() {
        let p = Packet {
            seq: 513,
            session: 3,
            opcode: OPEN_FILE_RO,
            size: 16,
            offset: 70_000,
            data: b"@PARAM/param.pck".to_vec(),
            ..Default::default()
        };
        assert_eq!(
            Packet {
                size: 239,
                data: Vec::new(),
                ..p.clone()
            }
            .encode()[4],
            239,
            "read request asks for 239 bytes"
        );
        let enc = p.encode();
        assert_eq!(enc[4] as usize, 16, "size byte");
        assert_eq!(Packet::decode(&enc), p);
        let b = Packet {
            burst_complete: true,
            opcode: ACK,
            req_opcode: BURST_READ_FILE,
            ..p
        };
        assert_eq!(b.encode()[6], 1, "burst_complete byte");
        assert_eq!(Packet::decode(&b.encode()), b);
    }

    #[test]
    fn crc32_is_the_vehicles() {
        // Started at 0, no final inversion (standard CRC-32 of "123456789" is 0xCBF43926);
        // checked against ArduPilot SITL in mcs-sitl's tests/sitl_ftp_live.rs.
        assert_eq!(crc32(0, b"123456789"), 0x2DFD_2D88);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), crc32(0, b"123456789"), "continues across pieces");
    }

    #[test]
    fn assembly_fills_gaps_in_any_order() {
        let data: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();
        let pieces: Vec<(u32, &[u8])> = data.chunks(MAX_DATA).enumerate().map(|(i, c)| ((i * MAX_DATA) as u32, c)).collect();
        let mut a = Assembly::new(1000);
        a.put(pieces[0].0, pieces[0].1);
        a.put(pieces[2].0, pieces[2].1);
        a.put(pieces[4].0, pieces[4].1);
        a.put(pieces[4].0, pieces[4].1); // the same piece again
        assert_eq!(a.bytes(), (pieces[0].1.len() + pieces[2].1.len() + pieces[4].1.len()) as u64, "counted once");
        assert_eq!(a.hole(), Some(MAX_DATA as u32));
        a.put(pieces[1].0, pieces[1].1);
        a.put(pieces[0].0, pieces[0].1); // duplicate
        assert_eq!(a.hole(), Some(3 * MAX_DATA as u32));
        a.put(pieces[3].0, pieces[3].1);
        assert_eq!(a.bytes(), 1000);
        assert!(a.done());
        assert_eq!(a.finish(), data);
    }

    #[test]
    fn assembly_without_a_size_ends_only_at_eof() {
        let mut a = Assembly::new(0);
        a.put(0, &[1; MAX_DATA]);
        a.put(MAX_DATA as u32, &[2; 10]);
        assert!(!a.done(), "a short read is not the end");
        a.put(MAX_DATA as u32 + 10, &[3; 5]);
        a.eof_at(MAX_DATA as u32 + 15);
        assert!(a.done());
        assert_eq!(a.finish().len(), MAX_DATA + 15);

        let mut b = Assembly::new(0);
        b.put(0, &[1; MAX_DATA]);
        b.eof_at(MAX_DATA as u32);
        assert!(b.done());
        assert_eq!(b.finish().len(), MAX_DATA);
    }

    #[test]
    fn join_paths() {
        assert_eq!(join("/", "APM"), "/APM");
        assert_eq!(join("/APM", "LOGS"), "/APM/LOGS");
        assert_eq!(join("@SYS/", "uarts.txt"), "@SYS/uarts.txt");
    }
}
