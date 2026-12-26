//! Turning an onboard log into the telemetry its vehicle would have sent: what
//! [`crate::dataflash_playback`] (ArduPilot) and [`crate::ulog_playback`] (PX4) share. A [`Sender`]
//! writes messages in a telemetry log's format with the heartbeats the vehicle adds; the rest is
//! units and times. A log can be damaged: every number is clamped, every time saturates.

use std::collections::HashMap;
use std::path::Path;

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};

use crate::tlog::encode;

/// Shortest time between two messages of one stream (and instance): 10 Hz.
pub const STREAM_GAP_US: i64 = 100_000;
/// A heartbeat every second, and at each mode change and arming.
const HEARTBEAT_GAP_US: i64 = 1_000_000;

/// When a log with no GPS time started (Unix µs), taking it to end when its file was last written.
pub(crate) fn ended_when_written(path: &Path, duration: f64) -> u64 {
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(crate::tlog::now_us, |d| d.as_micros() as u64);
    modified.saturating_sub((duration * 1e6) as u64)
}

/// The Unix time (µs) of a log's time zero: from its GPS time, else `fallback`. A GPS time that
/// can't be (damaged: before 1970, or past what i64 µs holds) is not used.
pub(crate) fn start_unix_us(gps_utc_ms: Option<f64>, fallback: u64) -> i64 {
    gps_utc_ms
        .filter(|ms| ms.is_finite() && *ms >= 0.0 && *ms * 1000.0 < i64::MAX as f64)
        .map_or(i64::try_from(fallback).unwrap_or(i64::MAX), |ms| (ms * 1000.0) as i64)
}

/// `v` as the vehicle's system id, else 1; never the ground station's (MCS's own, or 255), which
/// playback would take for ground station traffic.
pub(crate) fn playable_sysid(v: u8) -> u8 {
    let gcs = crate::link::gcs_sysid();
    [v, 1, 2].into_iter().find(|&v| (1..=254).contains(&v) && v != gcs).unwrap_or(2)
}

pub(crate) fn e7(deg: f64) -> i32 {
    (deg * 1e7).round() as i32
}

/// m → mm, or cm, … (`scale`), clamped into the type.
pub(crate) fn int<T: num_traits::Bounded + num_traits::NumCast>(v: f64, scale: f64) -> T {
    let v = (v * scale).round();
    num_traits::cast(v).unwrap_or(if v > 0.0 { T::max_value() } else { T::min_value() })
}

/// Degrees → radians in -π..π.
pub(crate) fn rad(deg: f64) -> f32 {
    let r = deg.to_radians();
    (r.sin().atan2(r.cos())) as f32
}

/// A battery's total voltage (V) as BATTERY_STATUS gives it (voltages, voltages_ext): in cell 0;
/// above 65.534 V, split over the next cells (UINT16_MAX - 1 each).
pub(crate) fn cells(volt: Option<f64>) -> ([u16; 10], [u16; 4]) {
    let mut cells = [u16::MAX; 14];
    if let Some(v) = volt {
        let mut mv = (v * 1000.0).round().max(0.0) as u32;
        for cell in cells.iter_mut() {
            if mv > u32::from(u16::MAX - 1) {
                *cell = u16::MAX - 1;
                mv -= u32::from(u16::MAX - 1);
            } else {
                *cell = mv as u16;
                break;
            }
        }
    }
    let mut voltages = [u16::MAX; 10];
    voltages.copy_from_slice(&cells[..10]);
    let mut voltages_ext = [0u16; 4];
    voltages_ext.copy_from_slice(&cells[10..]);
    voltages_ext.iter_mut().for_each(|v| *v = if *v == u16::MAX { 0 } else { *v });
    (voltages, voltages_ext)
}

/// Writes the vehicle's messages, in a telemetry log's format.
pub(crate) struct Sender {
    pub(crate) out: Vec<u8>,
    header: MavHeader,
    autopilot: apm::MavAutopilot,
    mav_type: apm::MavType,
    /// Unix µs at the log's time 0 (boot).
    base_us: i64,
    /// The flight mode and arming its heartbeats give.
    pub(crate) mode: u32,
    pub(crate) armed: bool,
    /// Last time each stream (message id, instance) was sent.
    pub(crate) last: HashMap<(u32, i64), i64>,
    next_heartbeat: Option<i64>,
    text_id: u16,
    /// Messages sent that came from the log (not the heartbeats added).
    pub(crate) data: usize,
}

impl Sender {
    pub(crate) fn new(sysid: u8, autopilot: apm::MavAutopilot, mav_type: apm::MavType, base_us: i64) -> Self {
        Sender {
            out: Vec::new(),
            header: MavHeader {
                system_id: sysid.into(),
                component_id: 1,
                sequence: 0,
            },
            autopilot,
            mav_type,
            base_us,
            mode: 0,
            armed: false,
            last: HashMap::new(),
            next_heartbeat: None,
            text_id: 0,
            data: 0,
        }
    }

    pub(crate) fn put(&mut self, t: i64, msg: MavMessage) {
        // Saturating: a damaged time can be anything up to i64::MAX (never a panic).
        let unix = self.base_us.saturating_add(t).max(0) as u64;
        if !matches!(msg, MavMessage::HEARTBEAT(_)) {
            self.data += 1;
        }
        self.out.extend(encode(unix, &self.header, &msg));
        self.header.sequence = self.header.sequence.wrapping_add(1);
    }

    /// Sends a stream's message only when [`STREAM_GAP_US`] has passed since its last.
    pub(crate) fn due(&mut self, id: u32, instance: i64, t: i64) -> bool {
        match self.last.get(&(id, instance)) {
            Some(&last) if t >= last && t - last < STREAM_GAP_US => false,
            _ => {
                self.last.insert((id, instance), t);
                true
            }
        }
    }

    pub(crate) fn heartbeat(&mut self, t: i64) {
        let mut base_mode = apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
        if self.armed {
            base_mode |= apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
        }
        let msg = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: self.mode,
            mavtype: self.mav_type,
            autopilot: self.autopilot,
            base_mode,
            system_status: if self.armed {
                apm::MavState::MAV_STATE_ACTIVE
            } else {
                apm::MavState::MAV_STATE_STANDBY
            },
            mavlink_version: 3,
        });
        self.put(t, msg);
        self.next_heartbeat = Some(t.saturating_add(HEARTBEAT_GAP_US));
    }

    pub(crate) fn heartbeats_until(&mut self, t: i64) {
        match self.next_heartbeat {
            None => self.heartbeat(t),
            // A silence longer than playback plays through (or a damaged time far ahead): one
            // heartbeat after it, not one per second of it.
            Some(next) if t.saturating_sub(next) > crate::playback::MAX_GAP_US as i64 => self.heartbeat(t),
            Some(mut next) => {
                while next <= t {
                    self.heartbeat(next);
                    // At the end of time (a damaged i64::MAX): stop, don't wrap or spin.
                    let Some(after) = next.checked_add(HEARTBEAT_GAP_US) else { break };
                    next = after;
                }
            }
        }
    }

    /// A text, in 50-byte pieces (STATUSTEXT's id and chunk_seq) when longer.
    pub(crate) fn text(&mut self, t: i64, severity: apm::MavSeverity, text: &str) {
        let mut pieces: Vec<&str> = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let mut cut = rest.len().min(50);
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            let Some((piece, after)) = rest.split_at_checked(cut) else { break };
            pieces.push(piece);
            rest = after;
        }
        // A piece that fills its message isn't the last (no NUL ends it): after a text that fills
        // its last piece exactly, an empty piece ends it. (MSG records can be pieces of a longer
        // text, joined when read, so this happens.)
        if pieces.len() > 1 && pieces.last().is_some_and(|p| p.len() == 50) {
            pieces.push("");
        }
        let id = if pieces.len() > 1 {
            self.text_id = self.text_id.wrapping_add(1).max(1);
            self.text_id
        } else {
            0
        };
        for (i, piece) in pieces.into_iter().enumerate() {
            let msg = MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity,
                text: piece.into(),
                id,
                chunk_seq: i as u8,
            });
            self.put(t, msg);
        }
    }
}
