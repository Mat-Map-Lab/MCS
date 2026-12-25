//! The system log: what the `log` macros write, for the System Log panel, as src-tauri/src/syslog.rs
//! does it for the app. The last [`KEEP`] lines stay in memory; a thread appends them to
//! `%LOCALAPPDATA%\MCS\mcs-native.log` (not the app's own file, which the app may be writing), so
//! logging never waits for the disk. `MCS_LOG` sets the level, `MCS_NATIVE_LOG` another file.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mcs_util::log_throttle::{LogThrottle, skipped_note};
use serde::{Deserialize, Serialize};

pub const KEEP: usize = 2000;
/// The file is moved aside (to `mcs-native.previous.log`) past this size.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Lines waiting for the disk; past this they are only kept in memory.
const WAITING: usize = 4096;

/// Most serious first: `a <= b` is "at least as serious as".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl Level {
    pub const ALL: [Self; 5] = [Self::Error, Self::Warn, Self::Info, Self::Debug, Self::Trace];

    /// As `MCS_LOG` has it; anything else is info.
    fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|l| l.tag().eq_ignore_ascii_case(s)).unwrap_or_default()
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }
}

impl From<log::Level> for Level {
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

#[derive(Debug, Clone)]
pub struct Line {
    /// One more per line since MCS started.
    pub seq: u64,
    /// Unix time, ms.
    pub time: u64,
    pub level: Level,
    /// The Rust module it came from.
    pub target: String,
    pub text: String,
}

struct Buffer {
    last_seq: u64,
    lines: VecDeque<Arc<Line>>,
}

impl Buffer {
    const fn new() -> Self {
        Self {
            last_seq: 0,
            lines: VecDeque::new(),
        }
    }

    fn push(&mut self, time: u64, level: Level, target: &str, text: String) -> Arc<Line> {
        self.last_seq += 1;
        let line = Arc::new(Line {
            seq: self.last_seq,
            time,
            level,
            target: target.into(),
            text,
        });
        if self.lines.len() >= KEEP {
            self.lines.pop_front();
        }
        self.lines.push_back(line.clone());
        line
    }

    fn after(&self, seq: u64) -> Vec<Arc<Line>> {
        let start = self.lines.partition_point(|l| l.seq <= seq);
        self.lines.range(start..).cloned().collect()
    }
}

static BUFFER: Mutex<Buffer> = Mutex::new(Buffer::new());
static WRITER: OnceLock<(PathBuf, SyncSender<ToWriter>)> = OnceLock::new();

/// The lines after this one (0: all that are kept), oldest first.
pub fn after(seq: u64) -> Vec<Arc<Line>> {
    BUFFER.lock().unwrap_or_else(PoisonError::into_inner).after(seq)
}

/// The log file, if one is written.
pub fn file() -> Option<&'static Path> {
    WRITER.get().map(|w| w.0.as_path())
}

fn record(level: Level, target: &str, text: String) {
    #[cfg(target_arch = "wasm32")]
    crate::web::console(level, target, &text);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let line = BUFFER.lock().unwrap_or_else(PoisonError::into_inner).push(time, level, target, text);
    if let Some((_, tx)) = WRITER.get() {
        // Full: the disk is stuck. The line is still in memory.
        let _ = tx.try_send(ToWriter::Line(line));
    }
}

/// Is a line kept, with `max` the level asked for? Other crates only warn, unless all is asked for.
fn wanted(target: &str, level: Level, max: Level) -> bool {
    // It writes cameras' addresses, which can hold a password.
    if target == "retina" || target.starts_with("retina::") {
        return false;
    }
    let ours = target == "mcs" || target.starts_with("mcs_") || target.starts_with("mcs::");
    level <= if ours || max == Level::Trace { max } else { max.min(Level::Warn) }
}

enum ToWriter {
    Line(Arc<Line>),
    /// Answer once everything before this is written.
    Flush(SyncSender<()>),
}

/// The writer thread. The file is opened for the first line.
fn write_lines(path: &Path, lines: Receiver<ToWriter>, max: u64) {
    let mut file: Option<File> = None;
    let mut size = 0;
    for m in lines {
        let l = match m {
            ToWriter::Line(l) => l,
            ToWriter::Flush(done) => {
                let _ = done.try_send(());
                continue;
            }
        };
        if file.is_none() || size > max {
            // Closed first: an open file can't always be moved.
            drop(file.take());
            file = open(path, max);
            size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        }
        let Some(f) = &mut file else { continue };
        let text = format!("{} {:<5} {}: {}\n", utc_text(l.time), l.level.tag(), l.target, l.text);
        if f.write_all(text.as_bytes()).is_ok() {
            size += text.len() as u64;
        }
    }
}

fn open(path: &Path, max: u64) -> Option<File> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > max) {
        let _ = std::fs::rename(path, path.with_extension("previous.log"));
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// `2026-12-03T14:05:09.123Z`
fn utc_text(ms: u64) -> String {
    let t = mcs_util::local_time::from_unix_utc(ms / 1000);
    let (date, time) = ((t.year, t.month, t.day), (t.hour, t.minute, t.second));
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.0,
        date.1,
        date.2,
        time.0,
        time.1,
        time.2,
        ms % 1000
    )
}

struct Logger(Level);

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        wanted(m.target(), m.level().into(), self.0)
    }

    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            let mut text = String::new();
            // Not `to_string`, which panics when a value can't be written.
            let _ = write!(text, "{}", r.args());
            record(r.level().into(), r.target(), text);
        }
    }

    /// Wait a moment for the file (before the program ends).
    fn flush(&self) {
        let Some((_, tx)) = WRITER.get() else { return };
        let (done, written) = sync_channel(1);
        if tx.try_send(ToWriter::Flush(done)).is_ok() {
            let _ = written.recv_timeout(Duration::from_millis(200));
        }
    }
}

fn default_file() -> Option<PathBuf> {
    let own = std::env::var_os("MCS_NATIVE_LOG").map(PathBuf::from);
    own.or_else(|| Some(mcs_util::app_dir::app_dir()?.join("mcs-native.log")))
}

/// Start logging: once, first thing in `main`. No file is touched here.
pub fn install() {
    if let Some(path) = default_file() {
        let (tx, rx) = sync_channel(WAITING);
        let to = path.clone();
        let started = std::thread::Builder::new()
            .name("log-writer".into())
            .spawn(move || write_lines(&to, rx, MAX_FILE_BYTES));
        if started.is_ok() {
            let _ = WRITER.set((path, tx));
        }
    }
    let max = Level::parse(&std::env::var("MCS_LOG").unwrap_or_default());
    if log::set_boxed_logger(Box::new(Logger(max))).is_ok() {
        log::set_max_level(match max {
            Level::Error => log::LevelFilter::Error,
            Level::Warn => log::LevelFilter::Warn,
            Level::Info => log::LevelFilter::Info,
            Level::Debug => log::LevelFilter::Debug,
            Level::Trace => log::LevelFilter::Trace,
        });
    }
    log_panics();
    log::info!(
        "MCS {} starting ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

/// Panics of every thread, each place at most every 10 s: one that repeats must not push out the
/// rest of the log.
fn log_panics() {
    static SEEN: Mutex<Option<HashMap<String, LogThrottle>>> = Mutex::new(None);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let allowed = {
            let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
            let seen = seen.get_or_insert_default();
            if seen.len() > 256 {
                seen.clear();
            }
            seen.entry(place).or_insert_with(|| LogThrottle::new(Duration::from_secs(10))).allow()
        };
        let Some(skipped) = allowed else { return };
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("?");
        record(Level::Error, "mcs::panic", format!("thread '{thread}': {info}{}", skipped_note(skipped)));
        // It may be the last thing this process does.
        log::logger().flush();
        before(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_lines_and_returns_those_after_a_seq() {
        let mut b = Buffer::new();
        for i in 0..KEEP + 5 {
            b.push(0, Level::Info, "mcs", i.to_string());
        }
        assert_eq!((b.lines.len(), b.lines[0].seq, b.after(0).len()), (KEEP, 6, KEEP));
        let last: Vec<u64> = b.after(KEEP as u64 + 3).iter().map(|l| l.seq).collect();
        assert_eq!(last, [KEEP as u64 + 4, KEEP as u64 + 5]);
        assert!(b.after(KEEP as u64 + 5).is_empty());
    }

    #[test]
    fn other_crates_only_at_warn_unless_trace() {
        assert!(wanted("mcs_map::tiles", Level::Info, Level::Info));
        assert!(wanted("mcs", Level::Debug, Level::Debug));
        assert!(!wanted("mcs_vehicle", Level::Debug, Level::Info));
        assert!(!wanted("wgpu_core", Level::Info, Level::Debug));
        assert!(wanted("wgpu_core", Level::Warn, Level::Debug));
        assert!(wanted("wgpu_core", Level::Info, Level::Trace));
        assert!(!wanted("mcsx", Level::Info, Level::Info));
        assert!(!wanted("retina::client::parse", Level::Error, Level::Trace));
    }

    #[test]
    fn reads_the_level() {
        assert_eq!(
            ["error", "WARN", "", "nonsense", "trace"].map(Level::parse),
            [Level::Error, Level::Warn, Level::Info, Level::Info, Level::Trace]
        );
    }

    #[test]
    fn the_file_is_appended_to_and_moved_aside_when_big() {
        let dir = std::env::temp_dir().join(format!("mcs-native-log-{}", std::process::id()));
        let path = dir.join("test.log");
        let run = |texts: &[&str], max: u64| {
            let (tx, rx) = sync_channel(10);
            for (i, t) in texts.iter().enumerate() {
                let line = Line {
                    seq: i as u64,
                    time: 951_782_400_123,
                    level: Level::Warn,
                    target: "mcs".into(),
                    text: (*t).into(),
                };
                tx.send(ToWriter::Line(Arc::new(line))).unwrap();
            }
            drop(tx);
            write_lines(&path, rx, max);
        };
        run(&["one"], 1000);
        run(&["two"], 1000);
        let first = "2000-02-29T00:00:00.123Z WARN  mcs: one\n2000-02-29T00:00:00.123Z WARN  mcs: two\n";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
        // Too big from before, then again from what is written now.
        run(&["three", "four"], 20);
        assert!(std::fs::read_to_string(&path).unwrap().ends_with("mcs: four\n"));
        assert!(std::fs::read_to_string(dir.join("test.previous.log")).unwrap().ends_with("mcs: three\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
