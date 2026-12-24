//! The system log: everything Rust logs with `log::error!` … `log::debug!` (and the UI's own
//! errors, sent with `system_log_write`), for the System Log panel and issue reports.
//!
//! Lines are kept in memory (the last [`KEEP`]) for the UI and appended to
//! `%LOCALAPPDATA%\MCS\mcs.log` by a writer thread, so logging never waits on the disk. The file
//! is opened on the first line (not at startup) and moved to `mcs.previous.log` when it passes
//! [`MAX_FILE_BYTES`].
//!
//! Level: `MCS_LOG=error|warn|info|debug|trace` (default info). Other crates (tauri, wry, …) only
//! reach the log at warn and above, unless `MCS_LOG=trace`.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Lines kept in memory for the UI.
pub const KEEP: usize = 2000;
/// The log file is moved aside (to `mcs.previous.log`) past this size.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// How serious a log line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl From<log::Level> for LogLevel {
    fn from(l: log::Level) -> Self {
        match l {
            log::Level::Error => Self::Error,
            log::Level::Warn => Self::Warn,
            log::Level::Info => Self::Info,
            log::Level::Debug => Self::Debug,
            log::Level::Trace => Self::Trace,
        }
    }
}

impl LogLevel {
    fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }
}

/// One line of the system log.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// Increases by one per line since MCS started: ask for the lines after the last one seen.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    /// When, in ms since 1970 (UTC).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub time_ms: u64,
    pub level: LogLevel,
    /// Where it came from: the Rust module (`mcs_map::tiles`), or `mcs::ui` for the UI.
    pub target: String,
    pub text: String,
}

/// The last [`KEEP`] lines.
struct Buffer {
    next_seq: u64,
    lines: VecDeque<LogLine>,
}

impl Buffer {
    const fn new() -> Self {
        Self {
            next_seq: 1,
            lines: VecDeque::new(),
        }
    }

    fn push(&mut self, time_ms: u64, level: LogLevel, target: &str, text: String) -> LogLine {
        let line = LogLine {
            seq: self.next_seq,
            time_ms,
            level,
            target: target.to_string(),
            text,
        };
        self.next_seq += 1;
        if self.lines.len() >= KEEP {
            self.lines.pop_front();
        }
        self.lines.push_back(line.clone());
        line
    }

    fn after(&self, seq: u64) -> Vec<LogLine> {
        // Lines are in seq order: skip the ones already seen.
        let start = self.lines.partition_point(|l| l.seq <= seq);
        self.lines.range(start..).cloned().collect()
    }
}

static BUFFER: Mutex<Buffer> = Mutex::new(Buffer::new());
static FILE: OnceLock<Sender<String>> = OnceLock::new();

/// Should a line from `target` at `level` be kept, with `max` the level asked for?
fn wanted(target: &str, level: LogLevel, max: LogLevel) -> bool {
    // The RTSP library writes cameras' addresses, which can carry a password (mcs-video says what
    // went wrong without them).
    if target == "retina" || target.starts_with("retina::") {
        return false;
    }
    let ours = target == "mcs" || target.starts_with("mcs_") || target.starts_with("mcs::");
    level <= if ours || max == LogLevel::Trace { max } else { max.min(LogLevel::Warn) }
}

fn level_from_env() -> LogLevel {
    match std::env::var("MCS_LOG").unwrap_or_default().to_ascii_lowercase().as_str() {
        "error" => LogLevel::Error,
        "warn" => LogLevel::Warn,
        "debug" => LogLevel::Debug,
        "trace" => LogLevel::Trace,
        _ => LogLevel::Info,
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `2026-12-03T14:05:09.123Z` (UTC) from ms since 1970. Days to a civil date: Howard Hinnant's
/// public-domain `civil_from_days`.
fn utc_text(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem / 60 % 60, rem % 60, ms % 1000)
}

/// `%LOCALAPPDATA%\MCS`, where Rust keeps its own files.
pub fn mcs_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("MCS"))
}

pub fn log_file() -> Option<PathBuf> {
    mcs_dir().map(|d| d.join("mcs.log"))
}

pub fn crash_log_file() -> Option<PathBuf> {
    mcs_dir().map(|d| d.join("crash.log"))
}

/// The writer thread: opens the file on the first line, moves it aside when it grows too big.
fn spawn_writer(path: PathBuf) -> Option<Sender<String>> {
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::Builder::new()
        .name("log-writer".into())
        .spawn(move || {
            let open = || -> Option<std::fs::File> {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if std::fs::metadata(&path).map(|m| m.len() > MAX_FILE_BYTES).unwrap_or(false) {
                    let _ = std::fs::rename(&path, path.with_file_name("mcs.previous.log"));
                }
                std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()
            };
            let mut file: Option<std::fs::File> = None;
            let mut written = 0u64;
            for text in rx {
                if file.is_none() {
                    file = open();
                    written = file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len()).unwrap_or(0);
                }
                if let Some(f) = file.as_mut() {
                    if writeln!(f, "{text}").is_ok() {
                        written += text.len() as u64 + 1;
                    }
                }
                if written > MAX_FILE_BYTES {
                    file = None; // reopened (and moved aside) on the next line
                }
            }
        })
        .ok()?;
    Some(tx)
}

/// Add a line (from the logger, the panic hook or the UI).
pub fn record(level: LogLevel, target: &str, text: String) {
    let time_ms = now_ms();
    let line = {
        let mut buf = BUFFER.lock().unwrap_or_else(|e| e.into_inner());
        buf.push(time_ms, level, target, text)
    };
    if let Some(tx) = FILE.get() {
        let _ = tx.send(format!("{} {:<5} {}: {}", utc_text(line.time_ms), level.label(), line.target, line.text));
    }
}

struct Logger {
    max: LogLevel,
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        wanted(m.target(), m.level().into(), self.max)
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            record(r.level().into(), r.target(), r.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// Install the logger (once, first thing in `run`). Cheap: no file is opened until a line is
/// written.
pub fn install() {
    let max = level_from_env();
    if let Some(path) = log_file() {
        if let Some(tx) = spawn_writer(path) {
            let _ = FILE.set(tx);
        }
    }
    static LOGGER: OnceLock<Logger> = OnceLock::new();
    if log::set_logger(LOGGER.get_or_init(|| Logger { max })).is_ok() {
        log::set_max_level(match max {
            LogLevel::Error => log::LevelFilter::Error,
            LogLevel::Warn => log::LevelFilter::Warn,
            LogLevel::Info => log::LevelFilter::Info,
            LogLevel::Debug => log::LevelFilter::Debug,
            LogLevel::Trace => log::LevelFilter::Trace,
        });
    }
    log::info!(
        "MCS {} starting ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

/// Facts about this install for an issue report (⚙ menu > Report an issue…).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DebugInfo {
    /// The system log file, if there is a %LOCALAPPDATA%.
    pub log_file: Option<String>,
    pub crash_log_file: Option<String>,
    /// The end of crash.log (panics, most recent last), if there is one.
    pub crash_log_tail: Option<String>,
    /// e.g. "windows x86_64".
    pub platform: String,
    /// Online mode and the requests per outside service since start (no addresses).
    pub network: String,
}

/// The last `max` bytes of a text file, starting on a whole line.
fn tail(path: &std::path::Path, max: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(max))).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let text = if len > max {
        text.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or(text)
    } else {
        text
    };
    Some(text).filter(|t| !t.trim().is_empty())
}

/// System log lines after `after` (all kept lines when it is left out), oldest first.
#[tauri::command]
pub async fn system_log(after: Option<u64>) -> Result<Vec<LogLine>, String> {
    let buf = BUFFER.lock().unwrap_or_else(|e| e.into_inner());
    Ok(buf.after(after.unwrap_or(0)))
}

/// Add a line from the UI (a panel that failed, an uncaught error) to the system log.
#[tauri::command]
pub async fn system_log_write(level: LogLevel, text: String) -> Result<(), String> {
    record(level, "mcs::ui", text);
    Ok(())
}

/// Paths and the crash log's end, for an issue report.
#[tauri::command]
pub async fn debug_info() -> Result<DebugInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let crash = crash_log_file();
        DebugInfo {
            log_file: log_file().map(|p| p.display().to_string()),
            crash_log_tail: crash.as_deref().and_then(|p| tail(p, 16 * 1024)),
            crash_log_file: crash.map(|p| p.display().to_string()),
            platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            network: mcs_net::report(),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_lines_and_returns_those_after_a_seq() {
        let mut b = Buffer::new();
        for i in 0..KEEP + 5 {
            b.push(0, LogLevel::Info, "mcs", format!("{i}"));
        }
        assert_eq!(b.lines.len(), KEEP);
        assert_eq!(b.lines.front().unwrap().seq, 6);
        let all = b.after(0);
        assert_eq!(all.len(), KEEP);
        let last = b.after(KEEP as u64 + 3);
        assert_eq!(last.iter().map(|l| l.seq).collect::<Vec<_>>(), vec![KEEP as u64 + 4, KEEP as u64 + 5]);
        assert!(b.after(KEEP as u64 + 5).is_empty());
    }

    #[test]
    fn other_crates_only_at_warn_unless_trace() {
        assert!(wanted("mcs_map::tiles", LogLevel::Info, LogLevel::Info));
        assert!(wanted("mcs_lib", LogLevel::Debug, LogLevel::Debug));
        assert!(wanted("mcs::ui", LogLevel::Error, LogLevel::Info));
        assert!(!wanted("mcs_vehicle", LogLevel::Debug, LogLevel::Info));
        assert!(!wanted("tao::platform", LogLevel::Info, LogLevel::Debug));
        assert!(wanted("tao::platform", LogLevel::Warn, LogLevel::Debug));
        assert!(wanted("tao::platform", LogLevel::Info, LogLevel::Trace));
        assert!(!wanted("mcsx", LogLevel::Info, LogLevel::Info));
        assert!(!wanted("retina::client::parse", LogLevel::Error, LogLevel::Trace));
    }

    #[test]
    fn utc_text_formats_dates() {
        assert_eq!(utc_text(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(utc_text(951_782_400_123), "2000-02-29T00:00:00.123Z");
        assert_eq!(utc_text(1_796_310_309_007), "2026-12-03T15:05:09.007Z");
    }

    #[test]
    fn tail_starts_on_a_whole_line() {
        let path = std::env::temp_dir().join(format!("mcs-syslog-tail-{}.txt", std::process::id()));
        std::fs::write(&path, "first line\nsecond line\nthird\n").unwrap();
        assert_eq!(tail(&path, 15).as_deref(), Some("third\n"));
        assert_eq!(tail(&path, 1000).as_deref(), Some("first line\nsecond line\nthird\n"));
        let _ = std::fs::remove_file(&path);
    }
}
