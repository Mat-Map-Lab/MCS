//! LOG REVIEW screen: a flight log opened from disk, one at a time: an ArduPilot DataFlash log
//! (.bin, `mcs_dataflash`), a PX4 ULog (.ulg, `mcs_ulog`) or a telemetry log (.tlog,
//! `mcs_vehicle::tlog_review`), read once and shared with Log Playback when the same file plays (`mcs_vehicle::open_log`). Opening reads
//! and indexes the whole file off the UI thread and answers what the screen shows at once
//! (messages and fields, parameters, texts, flight modes, flight paths, the mission); a graph asks
//! for its fields' values for the stretch it shows, thinned to its width (`review_series`). A .bin
//! doesn't say how severe its texts (MSG) are, only its errors (ERR) and events (EV): a .tlog of
//! the same flight linked to it does (`review_find_tlogs` finds one by time).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mcs_dataflash::Log;
use mcs_dataflash::log::{ReviewField, ReviewMessage, ReviewMissionEvent, ReviewMissionItem, ReviewMode, ReviewParam, ReviewPath, ReviewText};
use mcs_dataflash::series::{self, ReviewFit, ReviewSeries};
use mcs_vehicle::firmware_version::FirmwareVersion;
use mcs_vehicle::mission::Mission;
use mcs_vehicle::mission_commands;
use mcs_vehicle::modes::{Firmware, mode_name};
use mcs_vehicle::open_log::{self, LogSource, OpenLog};
use mcs_vehicle::param_meta::{self, MetaSet};
use mcs_vehicle::tlog_review::{TlogReview, TlogText};
use mcs_vehicle::ulog_playback;
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

/// Points per flight path the map gets.
const PATH_POINTS: usize = 4000;

/// Which kind of log is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// ArduPilot's onboard log.
    Bin,
    /// PX4's onboard log.
    Ulg,
    /// A telemetry log (what a ground station received).
    Tlog,
}

struct Opened {
    /// Shared with the player when the same log plays.
    log: Arc<OpenLog>,
    firmware: Firmware,
    version: Option<FirmwareVersion>,
}

/// The log open on the LOG REVIEW screen.
#[derive(Default)]
pub(crate) struct OpenReview {
    /// The log open, and the latest open or close the screen asked for (its number, counting
    /// up: an open that finishes after a later open or close was asked for is dropped, it is no
    /// longer what the screen shows; asks can arrive out of order, so their numbers decide).
    log: Mutex<(u64, Option<Arc<Opened>>)>,
    /// The file MCS was started with has been handed to the UI.
    startup_taken: AtomicBool,
}

impl OpenReview {
    fn get(&self) -> Result<Arc<Opened>, String> {
        self.slot().1.clone().ok_or_else(|| "No log is open".to_string())
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, (u64, Option<Arc<Opened>>)> {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Open `n` begins: the asks before it are out of date. False: a later one came first.
    fn begin(&self, n: u64) -> bool {
        let mut slot = self.slot();
        if n < slot.0 {
            return false;
        }
        slot.0 = n;
        true
    }

    /// The log opened by open `n`, unless a later open or close was asked for since. Whether it
    /// was kept.
    fn commit(&self, n: u64, opened: Opened) -> bool {
        let mut slot = self.slot();
        if slot.0 != n {
            return false;
        }
        slot.1 = Some(Arc::new(opened));
        true
    }

    /// Close `n`, unless a later open was asked for (it came first).
    fn close(&self, n: u64) {
        let mut slot = self.slot();
        if n >= slot.0 {
            slot.0 = n;
            slot.1 = None;
        }
    }
}

/// What the LOG REVIEW screen shows of a log it opened.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ReviewSummary {
    pub path: String,
    pub format: LogFormat,
    /// File size.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Seconds from the first message to the last.
    pub duration: f64,
    /// When it started (UTC, ms since 1970): a .bin's or .ulg's from its GPS, a .tlog's from the PC's clock.
    pub start_utc_ms: Option<f64>,
    /// The firmware banner ("ArduPlane V4.5.7 (…)").
    pub banner: Option<String>,
    pub firmware: Firmware,
    /// Bytes skipped as damaged or cut off (.bin, .ulg).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub skipped_bytes: u64,
    pub messages: Vec<ReviewMessage>,
    pub params: Vec<ReviewParam>,
    pub texts: Vec<ReviewText>,
    pub modes: Vec<ReviewMode>,
    pub paths: Vec<ReviewPath>,
    /// The mission as the vehicle last stored it (.bin) or as last sent (.tlog);
    /// a .ulg doesn't hold it.
    pub mission: Vec<ReviewMissionItem>,
    /// Mission items started (.bin) or reached (.tlog, .ulg), in order.
    pub mission_events: Vec<ReviewMissionEvent>,
    /// The same mission as items with their frames and parameters (what the Log Map in 3D draws
    /// at altitude); None: no mission. A .bin whose CMD has no Frame (older firmware): relative
    /// to home.
    pub mission_plan: Option<Mission>,
}

/// A command's short name, as PLAN shows it ("WAYPOINT"; "CMD 31000" for one MCS doesn't know).
fn command_name(id: u16) -> String {
    mission_commands::command(id).map(|c| c.name.to_string()).unwrap_or_else(|| format!("CMD {id}"))
}

/// The vehicle type a banner names.
fn firmware_of(banner: Option<&str>) -> Firmware {
    Firmware::from_banner(banner.unwrap_or(""))
}

fn is_tlog(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tlog"))
}

/// A .bin's texts (MSG, no severity) with its errors (ERR) and events (EV), in time order.
fn bin_texts(log: &Log) -> Vec<ReviewText> {
    let mut texts = log.texts();
    texts.extend(log.events());
    texts.sort_by(|a, b| a.time.total_cmp(&b.time));
    texts
}

fn summarize(open: Arc<OpenLog>) -> (Opened, ReviewSummary) {
    match open.source() {
        LogSource::Bin(log) => {
            let (firmware, version, summary) = summarize_bin(open.path(), log);
            (Opened { log: open, firmware, version }, summary)
        }
        LogSource::Ulog(log) => {
            let (firmware, version, summary) = summarize_ulog(open.path(), log);
            (Opened { log: open, firmware, version }, summary)
        }
        LogSource::Tlog(log) => {
            let (firmware, version, summary) = summarize_tlog(open.path(), log);
            (Opened { log: open, firmware, version }, summary)
        }
    }
}

fn summarize_bin(path: &Path, log: &Log) -> (Firmware, Option<FirmwareVersion>, ReviewSummary) {
    let banner = log.banner();
    let firmware = firmware_of(banner.as_deref());
    let version = banner.as_deref().and_then(FirmwareVersion::from_banner);
    let summary = ReviewSummary {
        path: path.display().to_string(),
        format: LogFormat::Bin,
        bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        duration: log.duration(),
        start_utc_ms: log.start_utc_ms(),
        banner,
        firmware,
        skipped_bytes: log.skipped(),
        messages: log.messages(),
        params: log.params(),
        texts: bin_texts(log),
        modes: log.modes(|n| mode_name(firmware, n)),
        paths: log.paths(PATH_POINTS),
        mission: log
            .mission()
            .into_iter()
            .map(|i| ReviewMissionItem {
                name: command_name(i.command),
                ..i
            })
            .collect(),
        mission_events: named(log.mission_events()),
        mission_plan: Some(log.mission_items().0).filter(|m| m.home.is_some() || !m.items.is_empty()),
    };
    (firmware, version, summary)
}

/// Mission events with their commands' names.
fn named(events: Vec<ReviewMissionEvent>) -> Vec<ReviewMissionEvent> {
    events
        .into_iter()
        .map(|e| match e.command {
            Some(c) => ReviewMissionEvent { name: command_name(c), ..e },
            None => e,
        })
        .collect()
}

fn summarize_ulog(path: &Path, log: &mcs_ulog::Log) -> (Firmware, Option<FirmwareVersion>, ReviewSummary) {
    let firmware = ulog_playback::firmware(log);
    let version = ulog_playback::version(log);
    let summary = ReviewSummary {
        path: path.display().to_string(),
        format: LogFormat::Ulg,
        bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        duration: log.duration(),
        start_utc_ms: log.start_utc_ms(),
        banner: ulog_playback::banner(log),
        firmware,
        skipped_bytes: log.skipped(),
        messages: log.messages(),
        params: log.params(),
        texts: log.texts(),
        modes: ulog_playback::modes(log),
        paths: log.paths(PATH_POINTS),
        mission: Vec::new(),
        mission_events: named(log.mission_events()),
        mission_plan: None,
    };
    (firmware, version, summary)
}

fn review_text(t: TlogText) -> ReviewText {
    ReviewText {
        time: t.time,
        text: t.text,
        severity: Some(t.severity),
    }
}

fn summarize_tlog(path: &Path, log: &TlogReview) -> (Firmware, Option<FirmwareVersion>, ReviewSummary) {
    let firmware = log.firmware();
    let texts: Vec<ReviewText> = log.texts().into_iter().map(review_text).collect();
    // The first text that is a vehicle-and-version banner ("ArduPlane V4.5.7 (…)").
    let (banner, version) = texts
        .iter()
        .find_map(|t| Some((t.text.clone(), FirmwareVersion::from_banner(&t.text)?)))
        .unzip();
    let mission: Vec<ReviewMissionItem> = log
        .mission()
        .into_iter()
        .map(|i| ReviewMissionItem {
            seq: i.seq,
            home: i.home,
            command: i.command,
            name: command_name(i.command),
            lat: i.lat,
            lon: i.lon,
            alt: i.alt,
        })
        .collect();
    let mission_events = log
        .reached()
        .into_iter()
        .map(|r| ReviewMissionEvent {
            time: r.time,
            seq: r.seq,
            command: r.command,
            name: r.command.map(command_name).unwrap_or_default(),
            lat: r.lat,
            lon: r.lon,
            reached: true,
        })
        .collect();
    let summary = ReviewSummary {
        path: path.display().to_string(),
        format: LogFormat::Tlog,
        bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        duration: log.duration(),
        start_utc_ms: log.start_utc_ms(),
        banner,
        firmware,
        skipped_bytes: 0,
        messages: log
            .messages()
            .into_iter()
            .filter(|m| !m.fields.is_empty())
            .map(|m| ReviewMessage {
                name: m.name,
                kind: m.kind,
                instance: None,
                count: m.count,
                fields: m.fields.into_iter().map(|name| ReviewField { name, unit: None }).collect(),
            })
            .collect(),
        params: log
            .params()
            .into_iter()
            .map(|p| ReviewParam {
                name: p.name,
                value: p.value,
                default: p.default,
                first: p.first,
            })
            .collect(),
        texts,
        modes: log
            .modes()
            .into_iter()
            .map(|(time, n)| ReviewMode {
                time,
                number: n,
                name: mode_name(firmware, n),
            })
            .collect(),
        paths: log
            .paths(PATH_POINTS)
            .into_iter()
            .map(|p| ReviewPath {
                name: p.name,
                label: p.label,
                time: p.time,
                lat: p.lat,
                lon: p.lon,
                alt: p.alt,
            })
            .collect(),
        mission,
        mission_events,
        mission_plan: log.mission_plan(),
    };
    (firmware, version, summary)
}

/// Open a log (the one open before is closed): a DataFlash or PX4 log by its first bytes or its name,
/// anything else as a telemetry log; the one playing already if it is the same file.
/// `seq`: this ask's number (the screen counts its opens and closes up).
#[tauri::command]
pub(crate) async fn review_open(state: State<'_, OpenReview>, path: String, seq: f64) -> Result<ReviewSummary, String> {
    let n = seq as u64;
    if !state.begin(n) {
        return Err(SUPERSEDED.into());
    }
    let (opened, summary) = tauri::async_runtime::spawn_blocking(move || open_log::open(Path::new(&path)).map(summarize))
        .await
        .map_err(|e| e.to_string())??;
    if !state.commit(n, opened) {
        return Err(SUPERSEDED.into());
    }
    Ok(summary)
}

const SUPERSEDED: &str = "Another log was opened, or the log closed, while this one was read";

/// Close the open log (its memory is freed). `seq`: as `review_open`'s.
#[tauri::command]
pub(crate) async fn review_close(state: State<'_, OpenReview>, seq: f64) -> Result<(), String> {
    state.close(seq as u64);
    Ok(())
}

/// Fields' values over [from, to] (seconds from the start of the log), thinned for a graph
/// `columns` wide. A field the log doesn't have is left out.
#[tauri::command]
pub(crate) async fn review_series(state: State<'_, OpenReview>, ids: Vec<String>, from: f64, to: f64, columns: u32) -> Result<Vec<ReviewSeries>, String> {
    let open = state.get()?;
    tauri::async_runtime::spawn_blocking(move || {
        ids.iter()
            .filter_map(|id| Some(series::thin(id, &*open.log.values(id)?, from, to, columns as usize)))
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Each field's samples over [from, to] summed up, with the straight line that fits them.
#[tauri::command]
pub(crate) async fn review_fit(state: State<'_, OpenReview>, ids: Vec<String>, from: f64, to: f64) -> Result<Vec<ReviewFit>, String> {
    let open = state.get()?;
    tauri::async_runtime::spawn_blocking(move || ids.iter().filter_map(|id| Some(series::fit(id, &*open.log.values(id)?, from, to))).collect())
        .await
        .map_err(|e| e.to_string())
}

/// Parameter documentation for the open log's firmware and release (may download it, as the
/// VEHICLE pages do).
#[tauri::command]
pub(crate) async fn review_param_docs(state: State<'_, OpenReview>) -> Result<MetaSet, String> {
    let open = state.get()?;
    tauri::async_runtime::spawn_blocking(move || param_meta::load(open.firmware, open.version.as_ref(), &param_meta::default_cache_dir(), true))
        .await
        .map_err(|e| e.to_string())?
}

/// What the open .bin's messages and fields are (ArduPilot's log documentation for its vehicle),
/// only those in it. A .tlog's (MAVLink messages) and a .ulg's (PX4 topics) are not documented: none.
#[tauri::command]
pub(crate) async fn review_field_docs(state: State<'_, OpenReview>) -> Result<mcs_vehicle::log_meta::LogDocs, String> {
    let open = state.get()?;
    tauri::async_runtime::spawn_blocking(move || {
        let LogSource::Bin(bin) = open.log.source() else {
            return Ok(Default::default());
        };
        let mut docs = mcs_vehicle::log_meta::load(open.firmware, &param_meta::default_cache_dir(), true)?;
        let kinds: std::collections::HashSet<String> = bin.messages().into_iter().map(|m| m.kind).collect();
        docs.messages.retain(|k, _| kinds.contains(k));
        Ok(docs)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A .tlog linked to the open .bin: how severe each of the .bin's texts is.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ReviewLink {
    /// The .bin's texts, with the severity of those found in the .tlog.
    pub texts: Vec<ReviewText>,
    /// How many were found.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub matched: u64,
    /// Of how many (the texts without a severity of their own: not ERR or EV).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
}

/// How far ahead in the .tlog's texts a .bin's text is looked for (texts the radio lost, or the
/// vehicle logged but didn't send, are skipped over).
const LINK_LOOKAHEAD: usize = 200;

/// Give each .bin text the severity of the same text in the .tlog, in order (no clock needed:
/// the two logs' times differ, their order of texts mostly doesn't). A text left over (the .bin
/// logs its banner again when logging starts, out of the .tlog's order) takes the severity the
/// .tlog gives every copy of it, if they agree. A text with a severity already (an ERR or EV)
/// is left as it is. Returns how many matched.
fn link_severity(bin: &mut [ReviewText], tlog: &[TlogText]) -> usize {
    let (mut next, mut matched) = (0, 0);
    for t in bin.iter_mut().filter(|t| t.severity.is_none()) {
        let end = (next + LINK_LOOKAHEAD).min(tlog.len());
        if let Some(j) = (next..end).find(|&j| tlog[j].text == t.text) {
            t.severity = Some(tlog[j].severity);
            next = j + 1;
            matched += 1;
        }
    }
    // Text → its one severity (None: copies disagree).
    let mut one: HashMap<&str, Option<u8>> = HashMap::new();
    for t in tlog {
        one.entry(t.text.as_str())
            .and_modify(|s| {
                if *s != Some(t.severity) {
                    *s = None
                }
            })
            .or_insert(Some(t.severity));
    }
    for t in bin.iter_mut().filter(|t| t.severity.is_none()) {
        if let Some(&Some(s)) = one.get(t.text.as_str()) {
            t.severity = Some(s);
            matched += 1;
        }
    }
    matched
}

/// Link a .tlog of the same flight to the open .bin: its texts' severities.
#[tauri::command]
pub(crate) async fn review_link_tlog(state: State<'_, OpenReview>, path: String) -> Result<ReviewLink, String> {
    let open = state.get()?;
    tauri::async_runtime::spawn_blocking(move || {
        let LogSource::Bin(bin) = open.log.source() else {
            return Err("A .tlog can be linked to a .bin log only".to_string());
        };
        let linked = open_log::open(Path::new(&path))?;
        let LogSource::Tlog(tlog) = linked.source() else {
            return Err(format!("{} is not a telemetry log", file_name(Path::new(&path))));
        };
        let tlog = tlog.texts();
        let mut texts = bin_texts(bin);
        let total = texts.iter().filter(|t| t.severity.is_none()).count();
        let matched = link_severity(&mut texts, &tlog);
        if matched == 0 {
            return Err(format!(
                "None of the messages in {} are in this .bin: is it the same flight?",
                file_name(Path::new(&path))
            ));
        }
        Ok(ReviewLink {
            texts,
            matched: matched as u64,
            total: total as u64,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// A .tlog that may be of the same flight as the open .bin: recorded while it was.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TlogMatch {
    pub path: String,
    /// When its recording started (ms since 1970, UTC).
    pub start_utc_ms: f64,
    /// How long it was recording while the .bin was logging (s).
    pub overlap: f64,
}

/// Most .tlogs offered; most files looked at.
const MATCHES: usize = 5;
const MAX_FILES: usize = 20_000;

/// The .tlogs recorded while the open .bin was logging, the most time in common first: in the
/// telemetry log folder (and its vehicle folders) and the .bin's own folder. A .tlog's span is
/// from its first record's time to its last's. None for a .bin without GPS
/// time (its clock can't be compared).
#[tauri::command]
pub(crate) async fn review_find_tlogs<R: Runtime>(
    app: AppHandle<R>,
    app_state: State<'_, crate::AppState>,
    state: State<'_, OpenReview>,
) -> Result<Vec<TlogMatch>, String> {
    let open = state.get()?;
    let LogSource::Bin(bin) = open.log.source() else { return Ok(Vec::new()) };
    let Some(start) = bin.start_utc_ms() else { return Ok(Vec::new()) };
    let end = start + bin.duration() * 1000.0;
    let mut dirs = vec![
        app_state.hub.log_dir().unwrap_or_else(|| crate::tlog::default_dir(&app)),
        crate::tlog::default_dir(&app),
    ];
    dirs.extend(open.log.path().parent().map(Path::to_path_buf));
    dirs.dedup();
    tauri::async_runtime::spawn_blocking(move || Ok(find_tlogs(&dirs, start, end)))
        .await
        .map_err(|e| e.to_string())?
}

fn find_tlogs(dirs: &[PathBuf], start: f64, end: f64) -> Vec<TlogMatch> {
    let mut seen = std::collections::HashSet::new();
    let mut files = Vec::new();
    for d in dirs {
        tlogs_in(d, 3, &mut files);
    }
    let mut out: Vec<TlogMatch> = files
        .into_iter()
        .filter(|p| seen.insert(p.clone()))
        .filter_map(|p| {
            let (from, to) = tlog_span(&p)?;
            let overlap = (to.min(end) - from.max(start)) / 1000.0;
            (overlap > 0.0).then(|| TlogMatch {
                path: p.display().to_string(),
                start_utc_ms: from,
                overlap,
            })
        })
        .collect();
    out.sort_by(|a, b| b.overlap.total_cmp(&a.overlap));
    out.truncate(MATCHES);
    out
}

/// The .tlogs in `dir` and its folders, `depth` deep.
fn tlogs_in(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if out.len() >= MAX_FILES {
            return;
        }
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => tlogs_in(&p, depth - 1, out),
            Ok(t) if t.is_file() && is_tlog(&p) => out.push(p),
            _ => {}
        }
    }
}

/// A .tlog's first and last records' times (ms since 1970, UTC). Only its start and its end are
/// read.
fn tlog_span(p: &Path) -> Option<(f64, f64)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let mut head = [0u8; 8];
    f.read_exact(&mut head).ok()?;
    let from = u64::from_be_bytes(head);
    // A plausible time (2000 – 2100), not a damaged file.
    if !(946_684_800_000_000..4_102_444_800_000_000).contains(&from) {
        return None;
    }
    let len = f.metadata().ok()?.len();
    let tail = len.min(TLOG_TAIL);
    f.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut buf = Vec::with_capacity(tail as usize);
    f.take(tail).read_to_end(&mut buf).ok()?;
    let to = last_record_time(&buf, from).unwrap_or(from);
    Some((from as f64 / 1000.0, to as f64 / 1000.0))
}

/// How much of a .tlog's end is read for its last record.
const TLOG_TAIL: u64 = 64 << 10;

/// The latest record time in a stretch of a .tlog (each record: the PC's time, µs, big-endian,
/// then a MAVLink frame): a time within a day after `from` followed by a frame's first byte.
/// The stretch may start mid-record, so every place is tried.
fn last_record_time(buf: &[u8], from: u64) -> Option<u64> {
    const DAY_US: u64 = 86_400_000_000;
    (0..buf.len().saturating_sub(8))
        .filter(|&i| matches!(buf[i + 8], 0xFD | 0xFE))
        .map(|i| u64::from_be_bytes(buf[i..i + 8].try_into().unwrap()))
        .filter(|&t| t >= from && t - from <= DAY_US)
        .max()
}

/// A log file MCS was started with ("Open with", or a file dropped on mcs.exe), once.
#[tauri::command]
pub(crate) async fn review_startup_file(state: State<'_, OpenReview>) -> Result<Option<String>, String> {
    if state.startup_taken.swap(true, Ordering::SeqCst) {
        return Ok(None);
    }
    Ok(startup_file(std::env::args_os().skip(1).map(PathBuf::from)))
}

/// The first argument that is a .bin, .ulg or .tlog file.
fn startup_file(args: impl Iterator<Item = PathBuf>) -> Option<String> {
    args.into_iter()
        .find(|p| p.extension().is_some_and(|e| ["bin", "ulg", "tlog"].iter().any(|k| e.eq_ignore_ascii_case(k))) && p.is_file())
        .map(|p| p.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_from_banner() {
        assert_eq!(firmware_of(Some("ArduCopter V4.6.0 (abc)")), Firmware::ArduCopter);
        assert_eq!(firmware_of(Some("Blimp V1")), Firmware::Unknown);
        assert_eq!(firmware_of(None), Firmware::Unknown);
    }

    #[test]
    fn startup_file_is_an_existing_log() {
        let dir = std::env::temp_dir().join(format!("mcs-review-startup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("00000004.BIN");
        std::fs::write(&f, b"x").unwrap();
        let args = [PathBuf::from("--flag"), dir.join("missing.bin"), f.clone()];
        assert_eq!(startup_file(args.into_iter()), Some(f.display().to_string()));
        let u = dir.join("flight.ulg");
        std::fs::write(&u, b"x").unwrap();
        assert_eq!(startup_file([u.clone()].into_iter()), Some(u.display().to_string()));
        let t = dir.join("flight.tlog");
        std::fs::write(&t, b"x").unwrap();
        assert_eq!(startup_file([dir.join("a.txt"), t.clone()].into_iter()), Some(t.display().to_string()));
        assert_eq!(startup_file([dir.join("a.txt")].into_iter()), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn severity_linked_by_the_order_of_texts() {
        let bin = |s: &str| ReviewText {
            time: 0.0,
            text: s.into(),
            severity: None,
        };
        let tlog = |sev: u8, s: &str| TlogText {
            time: 100.0,
            severity: sev,
            text: s.into(),
        };
        let mut texts = [
            bin("ArduPlane V4.7.3"),
            bin("Logged only"),
            bin("PreArm: Bad compass"),
            bin("Mode change"),
            bin("PreArm: Bad compass"),
        ];
        let sent = [
            tlog(6, "ArduPlane V4.7.3"),
            tlog(4, "PreArm: Bad compass"),
            tlog(6, "Radio only"),
            tlog(6, "Mode change"),
            tlog(3, "PreArm: Bad compass"),
        ];
        assert_eq!(link_severity(&mut texts, &sent), 4);
        assert_eq!(
            texts.iter().map(|t| t.severity).collect::<Vec<_>>(),
            [Some(6), None, Some(4), Some(6), Some(3)],
            "each in its turn"
        );
        // Out of order: the banner again after the in-order match moved past it; its copies agree.
        let mut texts = [
            bin("Throttle armed"),
            bin("ArduPlane V4.7.3"),
            bin("PreArm: Bad compass"),
            bin("PreArm: Bad compass"),
        ];
        let sent = [
            tlog(6, "ArduPlane V4.7.3"),
            tlog(4, "PreArm: Bad compass"),
            tlog(6, "Throttle armed"),
            tlog(3, "PreArm: Bad compass"),
        ];
        assert_eq!(link_severity(&mut texts, &sent), 3);
        assert_eq!(
            texts.iter().map(|t| t.severity).collect::<Vec<_>>(),
            [Some(6), Some(6), Some(3), None],
            "copies that disagree: unknown"
        );
        // An ERR or EV keeps its own.
        let mut texts = [ReviewText {
            severity: Some(3),
            ..bin("Throttle armed")
        }];
        assert_eq!(link_severity(&mut texts, &sent), 0);
        assert_eq!(texts[0].severity, Some(3));
    }

    #[test]
    fn an_open_overtaken_by_another_or_a_close_is_dropped() {
        let opened = || Opened {
            log: Arc::new(OpenLog::from_bytes(Path::new("tiny.bin"), tiny_bytes()).unwrap()),
            firmware: Firmware::Unknown,
            version: None,
        };
        let s = OpenReview::default();
        assert!(s.begin(1) && s.begin(2));
        assert!(s.commit(2, opened()), "the latest");
        assert!(!s.commit(1, opened()), "the earlier one, finishing later");
        assert!(s.begin(3));
        s.close(4);
        assert!(!s.commit(3, opened()), "closed meanwhile");
        assert!(s.get().is_err());
        // Asks arriving out of order: open 6 before close 5, open 8 before open 7.
        assert!(s.begin(6));
        s.close(5);
        assert!(s.commit(6, opened()), "an earlier close arriving late doesn't close it");
        assert!(s.begin(8));
        assert!(!s.begin(7), "an earlier open arriving late doesn't start");
        assert!(s.commit(8, opened()));
        assert!(s.get().is_ok());
    }

    fn tiny_bytes() -> Vec<u8> {
        let mut w = mcs_dataflash::synth::Writer::new();
        let a = w.format("AAA", "Qf", "TimeUS,X", None);
        w.msg(a, &[mcs_dataflash::synth::Value::Q(1), mcs_dataflash::synth::Value::F(1.0)]);
        w.finish()
    }

    #[test]
    fn tlogs_of_the_same_flight_found_by_time() {
        let dir = std::env::temp_dir().join(format!("mcs-review-find-{}", std::process::id()));
        let sub = dir.join("FIXED_WING").join("1");
        std::fs::create_dir_all(&sub).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as f64;
        // Two records (a time, then a frame's first byte and a little of it): the first and last.
        let write = |p: PathBuf, from_ms: f64, to_ms: f64| {
            let mut b = Vec::new();
            for ms in [from_ms, to_ms] {
                b.extend(((ms * 1000.0) as u64).to_be_bytes());
                b.extend([0xFD, 1, 0, 0, 0, 1, 1, 0, 0, 0]);
            }
            std::fs::write(p, b).unwrap();
        };
        // Recording from 10 min ago and from 2 min ago, both until 1 min ago; an old one copied
        // here now (written now, recorded hours ago).
        write(sub.join("long.tlog"), now - 600_000.0, now - 60_000.0);
        write(dir.join("short.tlog"), now - 120_000.0, now - 60_000.0);
        write(dir.join("copied.tlog"), now - 10_800_000.0, now - 10_000_000.0);
        write(dir.join("other.bin"), now - 600_000.0, now - 60_000.0);
        std::fs::write(dir.join("damaged.tlog"), [0u8; 3]).unwrap();
        // The .bin: from 15 min ago to 1 min ago (in common: 9 min with one, 1 min with the other).
        let found = find_tlogs(&[dir.clone(), dir.clone()], now - 900_000.0, now - 60_000.0);
        let _ = std::fs::remove_dir_all(&dir);
        let names: Vec<_> = found.iter().map(|m| file_name(Path::new(&m.path))).collect();
        assert_eq!(names, ["long.tlog", "short.tlog"], "the most in common first, each once");
        assert!((found[0].overlap - 540.0).abs() < 0.01 && (found[1].overlap - 60.0).abs() < 0.01, "{found:?}");
    }
}
