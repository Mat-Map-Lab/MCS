//! Looping overlays: map layers that change over time (weather radar, a user's own time-stamped
//! tile server), shown as a loop of frames. Every frame is its own tile layer named by the time
//! it shows, `<source>@<unix seconds>` (`IemRadar@1796442000`, `NoaaRadar@1796442001`,
//! `Custom-wx@1796442000`): a frame's tiles never change, so the maps can loop the frames and a
//! frame can never be passed off as a newer one. These tiles are perishable: they are kept in
//! memory only ([`FrameCache`]), never in the data folder, and only tiles on screen are fetched.
//! A source's frames come from [`TileStore::loop_status`](crate::tiles::TileStore::loop_status);
//! frames that have left the loop are dropped from memory then.

use std::collections::{HashMap, VecDeque};

use crate::tiles::days_from_civil;

/// How far back the maps' radar loops go from the newest frame. Tiles of older frames are dropped
/// from memory as soon as a newer frame is known.
pub const LOOP_SPAN_MS: i64 = 60 * 60_000;
/// Tiles kept in memory, all frames of all sources together (a looped hour over a few maps is a
/// few hundred): the ceiling for heavy panning within the loop.
const CACHE_TILES: usize = 2000;

/// A looping overlay the maps ask about.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LoopSource {
    /// IEM's NEXRAD mosaic (continental US).
    Iem,
    /// NOAA / NWS MRMS radar (continental US, Alaska, Hawaii, Caribbean, Guam).
    Noaa,
    /// A user's tile server added as "Overlay (loop)" (SYSTEM > Settings).
    Custom { id: String },
}

/// A looping overlay's frames, for the maps.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LoopStatus {
    /// Time the newest frame shows (ms since 1970, UTC); None = not known yet (offline since
    /// start-up, or the server didn't answer). The last one known is kept while offline.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub latest_ms: Option<i64>,
    /// The loop's frames (ms since 1970, UTC, whole seconds), oldest first, the newest last. A
    /// frame's layer is `<source>@<ms / 1000>`.
    #[cfg_attr(feature = "ts", ts(type = "number[]"))]
    pub frames_ms: Vec<i64>,
    /// The source refused requests (too many): MCS doesn't ask it again until then (ms since
    /// 1970); None = asked as usual.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub refused_until_ms: Option<i64>,
}

/// How a user's loop server writes a frame's time in its address (`{time}`), always UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum TimeFormat {
    /// `202612050340` (YYYYMMDDHHmm), as IEM names its frames.
    Compact,
    /// `2026-12-05T03:40:00Z` (ISO 8601), as WMS servers take `TIME=`.
    Iso,
    /// `1796442000`
    UnixSeconds,
    /// `1796442000000`
    UnixMs,
}

/// A user's loop server's frames: one every `step_minutes` (on the hour's grid, UTC), the newest
/// `delay_minutes` before now (the server publishes a frame that long after its time), `frames`
/// of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LoopSpec {
    pub time_format: TimeFormat,
    pub step_minutes: u32,
    pub frames: u32,
    pub delay_minutes: u32,
}

impl LoopSpec {
    /// Why it can't be used, in words for the user; Ok if it can.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=1440).contains(&self.step_minutes) {
            return Err("a loop's frames are 1 to 1440 minutes apart".into());
        }
        if !(2..=48).contains(&self.frames) {
            return Err("a loop has 2 to 48 frames".into());
        }
        if self.delay_minutes > 1440 {
            return Err("a loop's delay can be at most 1440 minutes".into());
        }
        Ok(())
    }

    /// The frames at `now_ms`, oldest first (ms, on the step's grid).
    pub fn frames_at(&self, now_ms: i64) -> Vec<i64> {
        let step = self.step_minutes as i64 * 60_000;
        let newest = (now_ms - self.delay_minutes as i64 * 60_000).div_euclid(step) * step;
        (0..self.frames as i64).rev().map(|k| newest - k * step).collect()
    }

    /// Is `sec` one of this loop's frame times (on the grid)?
    pub fn on_grid(&self, sec: i64) -> bool {
        sec.rem_euclid(self.step_minutes as i64 * 60) == 0
    }
}

/// A frame time written for a server's address.
pub fn format_time(format: TimeFormat, sec: i64) -> String {
    match format {
        TimeFormat::UnixSeconds => sec.to_string(),
        TimeFormat::UnixMs => (sec * 1000).to_string(),
        TimeFormat::Compact | TimeFormat::Iso => {
            let (y, mo, d) = civil_from_days(sec.div_euclid(86_400));
            let s = sec.rem_euclid(86_400);
            let (h, mi, se) = (s / 3600, s % 3600 / 60, s % 60);
            if format == TimeFormat::Compact {
                format!("{y:04}{mo:02}{d:02}{h:02}{mi:02}")
            } else {
                format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{se:02}Z")
            }
        }
    }
}

/// Calendar date of a day since 1970-01-01 (Howard Hinnant's algorithm; the inverse of
/// [`days_from_civil`]).
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `YYYY-MM-DDTHH:MM:SS…` (UTC) → ms since 1970.
pub fn parse_iso_ms(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |a: usize, z: usize| t.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let ok = (1..=12).contains(&mo) && (1..=31).contains(&d) && h < 24 && mi < 60 && s < 61;
    ok.then(|| (((days_from_civil(y, mo, d) * 24 + h) * 60 + mi) * 60 + s) * 1000)
}

/// A frame layer's source and time: `IemRadar@1796442000` → ("IemRadar", 1796442000). Only
/// digits after the `@` (and a time after 2000), so a request can never put other text in a URL.
pub fn split_frame(layer: &str) -> Option<(&str, i64)> {
    let (base, t) = layer.split_once('@')?;
    if base.is_empty() || t.is_empty() || t.len() > 11 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sec: i64 = t.parse().ok()?;
    (sec >= 946_684_800).then_some((base, sec))
}

/// A frame's layer name.
pub fn frame_layer(base: &str, sec: i64) -> String {
    format!("{base}@{sec}")
}

type Key = (String, u32, u32, u32);

/// Loop frames' tiles in memory, the oldest added dropped first past the ceiling.
#[derive(Default)]
pub(crate) struct FrameCache {
    tiles: HashMap<Key, Vec<u8>>,
    order: VecDeque<Key>,
}

impl FrameCache {
    pub(crate) fn get(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        self.tiles.get(&(layer.to_string(), z, x, y)).cloned()
    }

    pub(crate) fn put(&mut self, layer: &str, z: u32, x: u32, y: u32, bytes: Vec<u8>) {
        let key = (layer.to_string(), z, x, y);
        if self.tiles.insert(key.clone(), bytes).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > CACHE_TILES {
            if let Some(old) = self.order.pop_front() {
                self.tiles.remove(&old);
            }
        }
    }

    /// Drop every tile of `base`'s frames older than `oldest_ms` (frames that have left its loop).
    pub(crate) fn drop_before(&mut self, base: &str, oldest_ms: i64) {
        let old = |k: &Key| split_frame(&k.0).is_some_and(|(b, sec)| b == base && sec * 1000 < oldest_ms);
        if !self.order.iter().any(old) {
            return;
        }
        self.order.retain(|k| !old(k));
        self.tiles.retain(|k, _| !old(k));
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.tiles.len()
    }

    #[cfg(test)]
    pub(crate) fn order_len(&self) -> usize {
        self.order.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT_0340: i64 = 1_796_442_000; // 5 Dec 2026 03:40:00 UTC

    #[test]
    fn frame_layer_names() {
        assert_eq!(days_from_civil(2026, 12, 5) * 86_400 + 3 * 3600 + 40 * 60, AT_0340);
        assert_eq!(split_frame("IemRadar@1796442000"), Some(("IemRadar", AT_0340)));
        assert_eq!(split_frame(&frame_layer("Custom-wx", AT_0340)), Some(("Custom-wx", AT_0340)));
        for bad in ["IemRadar", "IemRadar@", "@1796442000", "IemRadar@17964420a0", "IemRadar@-1796442000", "IemRadar@1796442000/../x", "IemRadar@123", "IemRadar@179644200000"] {
            assert_eq!(split_frame(bad), None, "{bad}");
        }
    }

    #[test]
    fn times_for_addresses() {
        assert_eq!(format_time(TimeFormat::Compact, AT_0340), "202612050340");
        assert_eq!(format_time(TimeFormat::Iso, AT_0340 + 7), "2026-12-05T03:40:07Z");
        assert_eq!(format_time(TimeFormat::UnixSeconds, AT_0340), "1796442000");
        assert_eq!(format_time(TimeFormat::UnixMs, AT_0340), "1796442000000");
        assert_eq!(format_time(TimeFormat::Compact, 951_782_400), "200002290000"); // a leap day
        assert_eq!(parse_iso_ms("2026-12-05T03:40:07Z"), Some((AT_0340 + 7) * 1000));
        assert_eq!(parse_iso_ms("2026-12-05T03:40:07.000Z"), Some((AT_0340 + 7) * 1000));
        assert_eq!(parse_iso_ms("2026-13-05T03:40:07Z"), None);
        assert_eq!(parse_iso_ms("soon"), None);
        for day in [0, 11_016, 20_792, 47_482] {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
    }

    #[test]
    fn a_user_loop_s_frames() {
        let spec = LoopSpec { time_format: TimeFormat::Compact, step_minutes: 10, frames: 6, delay_minutes: 15 };
        assert_eq!(spec.check(), Ok(()));
        // 03:58 now, 15 minutes' delay: the newest frame is 03:40, then back every 10 minutes.
        let f = spec.frames_at((AT_0340 + 18 * 60) * 1000);
        assert_eq!(f.len(), 6);
        assert_eq!(*f.last().unwrap(), AT_0340 * 1000);
        assert_eq!(f[0], (AT_0340 - 50 * 60) * 1000);
        assert!(spec.on_grid(AT_0340) && !spec.on_grid(AT_0340 + 300));
        for bad in [
            LoopSpec { step_minutes: 0, ..spec },
            LoopSpec { frames: 1, ..spec },
            LoopSpec { frames: 49, ..spec },
            LoopSpec { delay_minutes: 1441, ..spec },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn cache_drops_the_oldest_past_the_ceiling() {
        let mut c = FrameCache::default();
        let l = frame_layer("IemRadar", AT_0340);
        for i in 0..(CACHE_TILES as u32 + 10) {
            c.put(&l, 9, i, 0, vec![1]);
        }
        assert_eq!(c.len(), CACHE_TILES);
        assert!(c.get(&l, 9, 0, 0).is_none());
        assert!(c.get(&l, 9, CACHE_TILES as u32 + 9, 0).is_some());
        c.put(&l, 9, CACHE_TILES as u32 + 9, 0, vec![2]); // the same tile again counts once
        assert_eq!(c.get(&l, 9, CACHE_TILES as u32 + 9, 0), Some(vec![2]));
        assert_eq!(c.len(), CACHE_TILES);
    }

    #[test]
    fn frames_that_left_the_loop_are_dropped() {
        let mut c = FrameCache::default();
        for sec in [AT_0340 - 65 * 60, AT_0340 - 60 * 60, AT_0340] {
            c.put(&frame_layer("IemRadar", sec), 8, 54, 92, vec![1]);
            c.put(&frame_layer("IemRadar", sec), 8, 55, 92, vec![1]);
        }
        c.put(&frame_layer("NoaaRadar", AT_0340 - 65 * 60), 8, 54, 92, vec![1]);
        // Newest 03:40: the loop starts at 02:40, so 02:35 goes, 02:40 stays; other sources stay.
        c.drop_before("IemRadar", AT_0340 * 1000 - LOOP_SPAN_MS);
        assert_eq!(c.len(), 5);
        assert_eq!(c.order_len(), 5);
        assert!(c.get(&frame_layer("IemRadar", AT_0340 - 65 * 60), 8, 54, 92).is_none());
        assert!(c.get(&frame_layer("IemRadar", AT_0340 - 60 * 60), 8, 55, 92).is_some());
        assert!(c.get(&frame_layer("NoaaRadar", AT_0340 - 65 * 60), 8, 54, 92).is_some());
        c.drop_before("IemRadar", (AT_0340 + 1) * 1000);
        assert_eq!(c.len(), 1);
    }
}
