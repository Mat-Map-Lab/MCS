//! Downloading the vehicle's onboard logs with MAVLink's log messages (LOG_REQUEST_LIST, LOG_ENTRY,
//! LOG_REQUEST_DATA, LOG_DATA, LOG_REQUEST_END: https://mavlink.io/en/messages/common.html), as
//! Mission Planner's "Download DataFlash Log Via Mavlink" does
//! (https://ardupilot.org/copter/docs/common-downloading-and-analyzing-data-logs-in-mission-planner.html).
//! One request, and the vehicle streams the whole log as fast as the link takes it.
//!
//! What ArduPilot does with them (its AP_Logger): nothing is sent while armed; while it is sending,
//! another request is dropped; a request for one packet is answered at once, so several can be on
//! their way together; a packet that isn't full is the end of the log (or a read that failed).
//! PX4: only a log it has listed can be asked for; nothing answers a request past the end.
//!
//! So: the whole log is asked for in one request, what was lost on the way is remembered, and asked
//! for again when the vehicle is done: packet by packet, as many at once as the link turns out to
//! take (fewer after a loss), or as a stretch streamed again, gaps close to each other together,
//! where that is quicker. Which it is depends on the vehicle: a request costs it a look at the card
//! (95 ms on a Cube with 171 logs), in which a USB link streams 24 KB but a radio next to nothing;
//! both are measured as the download goes ([`Pace`]).

use std::collections::{BTreeMap, VecDeque};
use std::io::{Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use serde::{Deserialize, Serialize};

use crate::hub::{Hub, Subscription};

/// Log bytes in one LOG_DATA.
pub const CHUNK: u32 = 90;
/// "To the end of the log".
const TO_END: u32 = u32::MAX;
/// How long a stream asked for may take to start (a big log on a slow card).
const FIRST_DATA: Duration = Duration::from_millis(1500);
/// A stream quiet this long has ended, its last packets lost.
const IDLE: Duration = Duration::from_millis(500);
/// Nothing new for this long: the download fails.
const STALL: Duration = Duration::from_secs(20);
/// A list quiet this long: what is missing is asked for again.
const LIST_IDLE: Duration = Duration::from_secs(2);
const LIST_TRIES: usize = 5;
/// Cancel, arming and a closed link are noticed this fast.
const SLICE: Duration = Duration::from_millis(100);
/// Packets asked for at once in the short gaps: at first, and at most.
const WINDOW_START: f32 = 4.0;
const WINDOW_MAX: f32 = 64.0;
/// Packets asked for one by one before looking again at which way is quicker.
const FILL_MAX: usize = 256;
/// An end before the listed size is asked about this many times before the download fails: a log
/// only grows, so it is a read that failed on the vehicle (ArduPilot answers one as it does the end).
const EARLY_END_TRIES: u32 = 3;
/// Times before this (2010-01-01) come from a clock that was never set.
const TIME_VALID: u32 = 1_262_304_000;

/// A log on the vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VehicleLog {
    /// Its number in the vehicle's list.
    pub id: u16,
    /// Bytes, as listed (a log still being written grows).
    pub size: u32,
    /// When it was written (s since 1970, UTC); None: the vehicle didn't know the time.
    pub time_utc: Option<u32>,
}

/// Reports `(bytes received, bytes expected)`.
pub type LogProgress<'a> = &'a dyn Fn(u64, u64);

/// One log transfer at a time: the vehicle has one, and drops what else is asked meanwhile.
static LOCK: Mutex<()> = Mutex::new(());

/// A log transfer with one vehicle's autopilot, on one link.
pub struct LogDownload<'a> {
    hub: &'a Hub,
    link: u64,
    sub: Subscription,
    sysid: u8,
    compid: u8,
    cancel: &'a AtomicBool,
    checked: Instant,
    _lock: MutexGuard<'static, ()>,
}

impl Drop for LogDownload<'_> {
    /// However it ends, the vehicle stops sending and goes on logging.
    fn drop(&mut self) {
        let _ = self.send_end();
    }
}

impl<'a> LogDownload<'a> {
    /// Talk to the autopilot of `sysid` on link `link` ([`Hub::link_id`]) until `cancel` is set.
    pub fn new(hub: &'a Hub, link: u64, sysid: u8, cancel: &'a AtomicBool) -> Result<Self, String> {
        let lock = match LOCK.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return Err("another log download is running".into()),
        };
        let (compid, _) = hub.vehicle_target(sysid)?;
        allowed(hub, link, sysid)?;
        let sub = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
            h.system_id == sysid as u32 && h.component_id == compid && matches!(m, MavMessage::LOG_ENTRY(_) | MavMessage::LOG_DATA(_))
        });
        let d = LogDownload {
            hub,
            link,
            sub,
            sysid,
            compid,
            cancel,
            checked: Instant::now(),
            _lock: lock,
        };
        // A transfer cut off earlier would make the vehicle drop our first request.
        d.send_end()?;
        Ok(d)
    }

    /// Whether Cancel was pressed.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Err when it must stop: cancelled, armed, link gone.
    fn check(&mut self) -> Result<(), String> {
        if self.cancelled() {
            return Err("cancelled".into());
        }
        if self.checked.elapsed() >= SLICE {
            self.checked = Instant::now();
            allowed(self.hub, self.link, self.sysid)?;
        }
        Ok(())
    }

    fn send_end(&self) -> Result<(), String> {
        self.hub.send_on(
            self.link,
            &MavMessage::LOG_REQUEST_END(apm::LOG_REQUEST_END_DATA {
                target_system: self.sysid,
                target_component: self.compid,
            }),
        )
    }

    fn request_data(&self, id: u16, ofs: u32, count: u32) -> Result<(), String> {
        self.hub.send_on(
            self.link,
            &MavMessage::LOG_REQUEST_DATA(apm::LOG_REQUEST_DATA_DATA {
                target_system: self.sysid,
                target_component: self.compid,
                id,
                ofs,
                count,
            }),
        )
    }

    /// The next message before `deadline` (None: there is none).
    fn recv(&mut self, deadline: Instant) -> Result<Option<MavMessage>, String> {
        loop {
            self.check()?;
            let left = deadline.saturating_duration_since(Instant::now());
            if let Some((_, m)) = self.sub.recv_timeout(left.min(SLICE)) {
                return Ok(Some(m));
            }
            if left <= SLICE {
                return Ok(None);
            }
        }
    }

    /// The logs on the vehicle, the latest first.
    pub fn list(&mut self) -> Result<Vec<VehicleLog>, String> {
        let mut found = BTreeMap::new();
        let mut tries = 0;
        while tries < LIST_TRIES {
            tries += 1;
            // Every other try from the first number missing. ArduPilot numbers them from 1, PX4
            // from 0: the tries between start there, in case it is 0 that is missing.
            let start = if tries % 2 == 0 {
                (1..=u16::MAX).find(|i| !found.contains_key(i)).unwrap_or(0)
            } else {
                0
            };
            self.hub.send_on(
                self.link,
                &MavMessage::LOG_REQUEST_LIST(apm::LOG_REQUEST_LIST_DATA {
                    target_system: self.sysid,
                    target_component: self.compid,
                    start,
                    end: u16::MAX,
                }),
            )?;
            let mut deadline = Instant::now() + LIST_IDLE;
            while let Some(m) = self.recv(deadline)? {
                let MavMessage::LOG_ENTRY(e) = m else { continue };
                if e.num_logs == 0 {
                    return Ok(Vec::new());
                }
                deadline = Instant::now() + LIST_IDLE;
                let new = found.insert(
                    e.id,
                    VehicleLog {
                        id: e.id,
                        size: e.size,
                        time_utc: Some(e.time_utc).filter(|t| *t >= TIME_VALID),
                    },
                );
                if new.is_none() {
                    tries = 1; // only tries that bring nothing count
                }
                if found.len() >= e.num_logs as usize {
                    return Ok(found.into_values().rev().collect());
                }
            }
        }
        Err(if found.is_empty() {
            "the vehicle doesn't answer (no SD card, or logging is off?)".into()
        } else {
            format!("the vehicle listed only {} of its logs", found.len())
        })
    }

    /// Copy `log` to `out`; its size. Fails when nothing new arrives for [`STALL`].
    pub fn download<W: Write + Seek>(&mut self, log: &VehicleLog, out: &mut W, progress: LogProgress) -> Result<u64, String> {
        let mut t = Transfer::new(*log, out, progress);
        while !t.done() {
            self.check()?;
            if t.last_new.elapsed() >= STALL {
                return Err(if t.cover.bytes == 0 {
                    "the vehicle doesn't send the log".into()
                } else {
                    format!("the vehicle stopped sending the log at {} of {} bytes", t.cover.bytes, t.expected())
                });
            }
            let gaps = t.cover.gaps();
            let high = t.cover.high;
            if t.eof.is_none() && high < log.size {
                self.stream(&mut t, high, TO_END)?;
            } else if let Some((s, e)) = t.pace.stretch(&gaps) {
                self.stream(&mut t, s, e)?;
            } else if !gaps.is_empty() {
                self.fill(&mut t, &gaps)?;
            } else {
                // Whether there is more than listed.
                let heard = self.stream(&mut t, high, TO_END)?;
                // PX4 says nothing when asked for what is past the end.
                if !heard && t.cover.high == high && high >= log.size {
                    t.eof = Some(high);
                }
            }
        }
        t.out.flush().map_err(|e| e.to_string())?;
        // A cancel, a lost link or arming while the last packet came.
        if self.cancelled() {
            return Err("cancelled".into());
        }
        allowed(self.hub, self.link, self.sysid)?;
        (t.progress)(t.cover.bytes, t.cover.bytes);
        Ok(t.cover.bytes)
    }

    /// Ask for `from..to` in one request and take what comes until the vehicle is done with it or
    /// goes quiet. Whether it sent anything.
    fn stream<W: Write + Seek>(&mut self, t: &mut Transfer<W>, from: u32, to: u32) -> Result<bool, String> {
        self.request_data(t.log.id, from, if to == TO_END { TO_END } else { (to - from).next_multiple_of(CHUNK) })?;
        let asked = Instant::now();
        let mut first: Option<Instant> = None;
        let mut bytes = 0;
        let mut deadline = asked + (t.pace.start * 4).clamp(IDLE, FIRST_DATA);
        while let Some(m) = self.recv(deadline)? {
            let MavMessage::LOG_DATA(d) = m else { continue };
            if d.id != t.log.id {
                continue;
            }
            let end = t.take(&d)?;
            if d.ofs < from {
                continue; // late, from an earlier request
            }
            let now = Instant::now();
            match first {
                None => first = Some(now),
                Some(at) => {
                    bytes += CHUNK;
                    t.pace.streamed(bytes, now - at);
                }
            }
            deadline = now + IDLE;
            // Packets that bring nothing new don't keep it going past STALL.
            if end || d.ofs.saturating_add(CHUNK) >= to || t.last_new.elapsed() >= STALL {
                break;
            }
        }
        if let Some(at) = first {
            t.pace.started(at - asked);
        }
        Ok(first.is_some())
    }

    /// Ask for the packets of `gaps` one by one, several on their way at once. The vehicle answers in
    /// order: an answer means that those asked for before it are lost, and they are asked for again.
    fn fill<W: Write + Seek>(&mut self, t: &mut Transfer<W>, gaps: &[(u32, u32)]) -> Result<(), String> {
        let mut queue: VecDeque<u32> = gaps.iter().flat_map(|&(s, e)| (s..e).step_by(CHUNK as usize)).take(FILL_MAX).collect();
        let mut asked: VecDeque<(u32, Instant)> = VecDeque::new();
        let mut window = WINDOW_START;
        let mut rtt: Option<Duration> = None;
        let mut answered: Option<Instant> = None;
        while !(queue.is_empty() && asked.is_empty()) {
            if t.last_new.elapsed() >= STALL {
                return Ok(()); // the caller fails
            }
            while asked.len() < window as usize {
                let Some(ofs) = queue.pop_front() else { break };
                if !t.cover.has(ofs) {
                    self.request_data(t.log.id, ofs, CHUNK)?;
                    asked.push_back((ofs, Instant::now()));
                }
            }
            let Some(&(_, oldest)) = asked.front() else { continue };
            let wait = rtt.map_or(Duration::from_secs(1), |r| (r * 4).clamp(Duration::from_millis(250), Duration::from_secs(2)));
            let Some(m) = self.recv(oldest + wait)? else {
                // Nothing came: all of them again, fewer at once.
                asked.drain(..).rev().for_each(|(ofs, _)| queue.push_front(ofs));
                window = (window / 2.0).max(1.0);
                answered = None;
                continue;
            };
            let MavMessage::LOG_DATA(d) = m else { continue };
            if d.id != t.log.id {
                continue;
            }
            t.take(&d)?;
            let Some((i, sent)) = asked.iter().enumerate().find_map(|(i, (ofs, at))| (*ofs == d.ofs).then_some((i, *at))) else {
                continue;
            };
            // How long the vehicle takes per request: from answer to answer, while more wait.
            if let Some(at) = answered {
                t.pace.answered(at.elapsed());
            }
            answered = (asked.len() > i + 1).then(Instant::now);
            let sample = sent.elapsed();
            rtt = Some(rtt.map_or(sample, |r| (r * 7 + sample) / 8));
            window = if i == 0 {
                (window + 1.0 / window).min(WINDOW_MAX)
            } else {
                (window * 0.75).max(1.0)
            };
            asked.remove(i);
            asked.drain(..i).rev().for_each(|(ofs, _)| queue.push_front(ofs));
        }
        Ok(())
    }
}

fn allowed(hub: &Hub, link: u64, sysid: u8) -> Result<(), String> {
    if hub.link_id() != link {
        return Err("the link changed".into());
    }
    if hub.is_armed(sysid) {
        return Err("the vehicle is armed: logs are only sent while it is disarmed".into());
    }
    Ok(())
}

/// How fast this vehicle and link are, as measured.
struct Pace {
    /// From a request to its first data.
    start: Duration,
    /// What each of several requests on their way together takes.
    request: Duration,
    /// Bytes a second while it streams.
    rate: f64,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            start: FIRST_DATA,
            request: FIRST_DATA,
            rate: 5_000.0,
        }
    }
}

impl Pace {
    fn started(&mut self, took: Duration) {
        // Until requests were timed together, one by one is all there is to go by.
        if self.request == self.start {
            self.request = took;
        }
        self.start = took;
    }

    fn answered(&mut self, took: Duration) {
        self.request = (self.request * 7 + took) / 8;
    }

    fn streamed(&mut self, bytes: u32, took: Duration) {
        if bytes >= 20 * CHUNK {
            self.rate = bytes as f64 / took.as_secs_f64().max(1e-3);
        }
    }

    /// A stretch over one or more of `gaps` that is quicker streamed again, what has arrived
    /// between them included, than its missing packets asked for one by one.
    fn stretch(&self, gaps: &[(u32, u32)]) -> Option<(u32, u32)> {
        let request = self.request.as_secs_f64();
        let mut gaps = gaps.iter().copied().peekable();
        while let Some((start, mut end)) = gaps.next() {
            let mut packets = (end - start).div_ceil(CHUNK);
            // On to the next gap while what is between takes less than a request does.
            while let Some((from, to)) = gaps.next_if(|gap| (gap.0 - end) as f64 / self.rate < request) {
                end = to;
                packets += (to - from).div_ceil(CHUNK);
            }
            if packets as f64 * request > self.start.as_secs_f64() + (end - start) as f64 / self.rate {
                return Some((start, end));
            }
        }
        None
    }
}

/// A log arriving.
struct Transfer<'a, W> {
    log: VehicleLog,
    out: &'a mut W,
    /// Where the next byte written to `out` goes.
    at: u32,
    cover: Cover,
    pace: Pace,
    /// Where the log ends, once known.
    eof: Option<u32>,
    /// An end before the listed size: where, and how many times the vehicle said so.
    early_end: (u32, u32),
    last_new: Instant,
    progress: LogProgress<'a>,
    reported: Option<Instant>,
}

impl<'a, W: Write + Seek> Transfer<'a, W> {
    fn new(log: VehicleLog, out: &'a mut W, progress: LogProgress<'a>) -> Self {
        Transfer {
            log,
            out,
            at: 0,
            cover: Cover::default(),
            pace: Pace::default(),
            eof: None,
            early_end: (0, 0),
            last_new: Instant::now(),
            progress,
            reported: None,
        }
    }

    fn done(&self) -> bool {
        self.eof.is_some() && self.cover.holes.is_empty()
    }

    fn expected(&self) -> u64 {
        self.eof.unwrap_or(self.log.size.max(self.cover.high)) as u64
    }

    /// Keep a packet. Whether it is the last the vehicle sends for a request (it isn't full).
    fn take(&mut self, d: &apm::LOG_DATA_DATA) -> Result<bool, String> {
        let n = (d.count as u32).min(CHUNK);
        let Some(end) = d.ofs.checked_add(n) else { return Ok(false) };
        if self.eof.is_some_and(|e| end > e) {
            return Ok(n < CHUNK); // written since
        }
        if self.cover.add(d.ofs, end) {
            if self.at != d.ofs {
                self.out.seek(SeekFrom::Start(d.ofs as u64)).map_err(|e| e.to_string())?;
            }
            let bytes = d.data.get(..n as usize).ok_or("a log packet with a wrong size")?;
            self.out.write_all(bytes).map_err(|e| e.to_string())?;
            self.at = end;
            self.last_new = Instant::now();
            if self.reported.is_none_or(|r| r.elapsed() >= SLICE) {
                self.reported = Some(Instant::now());
                (self.progress)(self.cover.bytes, self.expected());
            }
        }
        if n == CHUNK {
            return Ok(false);
        }
        if end >= self.cover.high && self.eof.is_none() {
            self.early_end = (end, if self.early_end.0 == end { self.early_end.1 + 1 } else { 1 });
            if end < self.log.size && self.early_end.1 >= EARLY_END_TRIES {
                return Err(format!(
                    "the vehicle couldn't read its log past {end} of {} bytes (a damaged file or SD card?)",
                    self.log.size
                ));
            }
            if end >= self.log.size {
                self.eof = Some(end);
                // Packets can be lost between the last one heard and an end that brought no data.
                self.cover.up_to(end);
            }
        }
        Ok(true)
    }
}

/// Which bytes have arrived.
#[derive(Default)]
struct Cover {
    /// Missing stretches below `high`: start → end.
    holes: BTreeMap<u32, u32>,
    /// The end of the furthest byte received.
    high: u32,
    bytes: u64,
}

impl Cover {
    /// `start..end` arrived: whether any of it is new.
    fn add(&mut self, start: u32, end: u32) -> bool {
        if start >= end {
            return false;
        }
        let before = self.bytes;
        let hit: Vec<(u32, u32)> = self.holes.range(..end).rev().take_while(|(_, e)| **e > start).map(|(s, e)| (*s, *e)).collect();
        for (s, e) in hit {
            self.holes.remove(&s);
            if s < start {
                self.holes.insert(s, start);
            }
            if e > end {
                self.holes.insert(end, e);
            }
            self.bytes += (e.min(end) - s.max(start)) as u64;
        }
        if end > self.high {
            let from = start.max(self.high);
            self.up_to(from);
            self.bytes += (end - from) as u64;
            self.high = end;
        }
        self.bytes > before
    }

    /// The log goes on to `end` at least: what isn't here before it is missing.
    fn up_to(&mut self, end: u32) {
        if end > self.high {
            self.holes.insert(self.high, end);
            self.high = end;
        }
    }

    /// Whether the byte at `ofs` is here.
    fn has(&self, ofs: u32) -> bool {
        ofs < self.high && self.holes.range(..=ofs).next_back().is_none_or(|(_, e)| *e <= ofs)
    }

    fn gaps(&self) -> Vec<(u32, u32)> {
        self.holes.iter().map(|(s, e)| (*s, *e)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_streamed_again_only_where_that_is_quicker() {
        let ms = Duration::from_millis;
        let gaps = [(900, 990), (9_000, 9_180), (1_000_000, 1_000_090)];
        // A Cube on USB: a request costs what 24 KB does.
        let usb = Pace {
            start: ms(95),
            request: ms(95),
            rate: 250_000.0,
        };
        assert_eq!(usb.stretch(&gaps), Some((900, 9_180)), "the near ones together, the far one not");
        assert_eq!(usb.stretch(&gaps[2..]), None, "a single packet");
        // A radio: the requests follow each other closely, every byte sent twice is slow.
        let radio = Pace {
            start: ms(300),
            request: ms(30),
            rate: 4_000.0,
        };
        assert_eq!(radio.stretch(&gaps), None);
        assert_eq!(radio.stretch(&[(0, 9_000)]), Some((0, 9_000)), "a long gap");
    }

    #[test]
    fn cover_knows_what_is_missing() {
        let mut c = Cover::default();
        assert!(c.add(0, 90));
        assert!(!c.add(0, 90), "nothing new");
        assert!(c.add(270, 360));
        assert!(c.add(540, 600));
        assert_eq!(c.gaps(), [(90, 270), (360, 540)]);
        assert!(c.add(180, 450), "over two gaps and what is between them");
        assert_eq!(c.gaps(), [(90, 180), (450, 540)]);
        assert!(c.has(0) && !c.has(90) && c.has(180) && !c.has(539) && c.has(540) && !c.has(600));
        assert!(c.add(90, 180));
        assert!(c.add(450, 540));
        assert!(c.gaps().is_empty());
        assert_eq!((c.bytes, c.high), (600, 600));
        c.up_to(700);
        assert_eq!(c.gaps(), [(600, 700)]);
        assert_eq!(c.bytes, 600);
    }
}
