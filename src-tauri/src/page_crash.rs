//! What MCS does when a process behind the main window's page fails (WebView2's `ProcessFailed`
//! event). Without it a dead page renderer leaves the window frozen: Rust keeps running (the
//! vehicle link, the telemetry log) but nothing is drawn, and the system log never says why.
//!
//! Per kind, as WebView2's docs say
//! (<https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-related-events>):
//! - the page's renderer exited: its content is replaced by an error page, and the app "must
//!   recover" with Reload: MCS reloads it, at once the first time; a page that keeps dying waits
//!   longer before each reload ([`ReloadBackoff`]), so a crash on every load can't spin. The
//!   reloaded page says it was reloaded (a toast, from [`take_page_crash`]);
//! - the renderer is unresponsive (raised again about every 15 s while it lasts): logged, not
//!   reloaded (a long script can still finish; reloading would lose what it was doing);
//! - the browser process exited: every WebView of it is closed, only restarting MCS helps;
//! - a frame's renderer exited: only subframes (MCS's pages have none of their own);
//! - the GPU, utility and other helper processes: WebView2 starts them again by itself.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::syslog::LogLevel;

/// `COREWEBVIEW2_PROCESS_FAILED_KIND` values (WebView2's `ICoreWebView2ProcessFailedEventArgs`).
/// All named, for the tests and for reading; only some are matched on.
#[allow(dead_code)]
pub mod kind {
    pub const BROWSER_PROCESS_EXITED: i32 = 0;
    pub const RENDER_PROCESS_EXITED: i32 = 1;
    pub const RENDER_PROCESS_UNRESPONSIVE: i32 = 2;
    pub const FRAME_RENDER_PROCESS_EXITED: i32 = 3;
    pub const UTILITY_PROCESS_EXITED: i32 = 4;
    pub const SANDBOX_HELPER_PROCESS_EXITED: i32 = 5;
    pub const GPU_PROCESS_EXITED: i32 = 6;
}

/// Why a WebView2 process failed: `COREWEBVIEW2_PROCESS_FAILED_REASON`
/// (ICoreWebView2ProcessFailedEventArgs2, WebView2 1.0.1108+).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum PageCrashReason {
    Unexpected,
    Unresponsive,
    Terminated,
    Crashed,
    LaunchFailed,
    OutOfMemory,
    ProfileDeleted,
}

impl PageCrashReason {
    pub fn from_webview2(reason: i32) -> Option<Self> {
        Some(match reason {
            0 => Self::Unexpected,
            1 => Self::Unresponsive,
            2 => Self::Terminated,
            3 => Self::Crashed,
            4 => Self::LaunchFailed,
            5 => Self::OutOfMemory,
            6 => Self::ProfileDeleted,
            _ => return None,
        })
    }

    fn text(self) -> &'static str {
        match self {
            Self::Unexpected => "unexpected",
            Self::Unresponsive => "unresponsive",
            Self::Terminated => "terminated",
            Self::Crashed => "crashed",
            Self::LaunchFailed => "failed to launch",
            Self::OutOfMemory => "out of memory",
            Self::ProfileDeleted => "profile deleted",
        }
    }
}

/// The main window's page was reloaded after its renderer died: for the reloaded page to say so.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PageCrash {
    /// Why it died, when WebView2 says (an older runtime doesn't).
    pub reason: Option<PageCrashReason>,
    /// How many times it died in a row (each within [`STREAK_RESET`] of the one before).
    pub in_a_row: u32,
}

/// The crash the next page load reports, if any.
static LAST: Mutex<Option<PageCrash>> = Mutex::new(None);

/// The crash the page was reloaded after, once (the next call gives `None`).
#[tauri::command]
pub async fn take_page_crash() -> Result<Option<PageCrash>, String> {
    Ok(LAST.lock().unwrap_or_else(|e| e.into_inner()).take())
}

/// Remember `crash` for the reloaded page.
pub fn record(crash: PageCrash) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(crash);
}

/// Waits before reloading after the 1st, 2nd, 3rd… crash in a row; the last one repeats.
pub const RELOAD_DELAYS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
];
/// A crash this long after the one before starts a new streak (reloaded at once again).
pub const STREAK_RESET: Duration = Duration::from_secs(300);

/// When to reload after a crash: at once the first time, then longer and longer while the page
/// keeps dying ([`RELOAD_DELAYS`]), so a page that crashes on every load can't spin the CPU and
/// flood the log. It never gives up: each try comes at most a minute after the last.
#[derive(Default)]
pub struct ReloadBackoff {
    in_a_row: u32,
    last: Option<Instant>,
}

impl ReloadBackoff {
    /// A crash `now`: how long to wait before reloading, and how many crashes in a row it makes.
    pub fn crash(&mut self, now: Instant) -> (Duration, u32) {
        if self.last.is_none_or(|t| now.duration_since(t) >= STREAK_RESET) {
            self.in_a_row = 0;
        }
        let delay = RELOAD_DELAYS[(self.in_a_row as usize).min(RELOAD_DELAYS.len() - 1)];
        self.in_a_row += 1;
        self.last = Some(now);
        (delay, self.in_a_row)
    }
}

/// What to do about one failure: a log line, and whether to reload the page (after how long).
#[derive(Debug, PartialEq)]
pub struct Response {
    pub level: LogLevel,
    pub text: String,
    pub reload: Option<Duration>,
}

/// " (out of memory, exit code -1073741571)": what an older runtime doesn't say is left out.
fn details(reason: Option<i32>, exit_code: Option<i32>) -> String {
    let parts: Vec<String> = reason
        .map(|r| PageCrashReason::from_webview2(r).map_or("unknown reason", PageCrashReason::text).to_string())
        .into_iter()
        .chain(exit_code.map(|c| format!("exit code {c}")))
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

/// The response to a failure of `kind`. `backoff`: for a dead renderer, the wait before reloading
/// and the crashes in a row (from [`ReloadBackoff::crash`]).
pub fn respond(kind: i32, reason: Option<i32>, exit_code: Option<i32>, backoff: (Duration, u32)) -> Response {
    let d = details(reason, exit_code);
    let (level, text, reload) = match kind {
        kind::RENDER_PROCESS_EXITED => {
            let (delay, n) = backoff;
            let when = if delay.is_zero() {
                String::new()
            } else {
                format!(" in {} s", delay.as_secs())
            };
            let row = if n > 1 { format!(" ({n} times in a row)") } else { String::new() };
            (
                LogLevel::Error,
                format!("main window's page renderer died{d}{row}, reloading the page{when}"),
                Some(delay),
            )
        }
        kind::RENDER_PROCESS_UNRESPONSIVE => (LogLevel::Warn, "main window's page is not responding".to_string(), None),
        kind::BROWSER_PROCESS_EXITED => (LogLevel::Error, format!("WebView2's browser process exited{d}: restart MCS"), None),
        kind::FRAME_RENDER_PROCESS_EXITED => (LogLevel::Warn, format!("a frame's renderer in the main window died{d}"), None),
        kind::GPU_PROCESS_EXITED => (LogLevel::Warn, format!("WebView2's GPU process exited{d}, WebView2 restarts it"), None),
        k => (
            LogLevel::Warn,
            format!("WebView2 helper process (kind {k}) exited{d}, WebView2 restarts it"),
            None,
        ),
    };
    Response { level, text, reload }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT_ONCE: (Duration, u32) = (Duration::ZERO, 1);

    #[test]
    fn a_dead_renderer_is_logged_and_reloaded() {
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(5), Some(-1073741571), AT_ONCE);
        assert_eq!(r.level, LogLevel::Error);
        assert_eq!(r.reload, Some(Duration::ZERO));
        assert_eq!(
            r.text,
            "main window's page renderer died (out of memory, exit code -1073741571), reloading the page"
        );
        // An older runtime gives no reason or exit code.
        assert_eq!(
            respond(kind::RENDER_PROCESS_EXITED, None, None, AT_ONCE).text,
            "main window's page renderer died, reloading the page"
        );
    }

    #[test]
    fn a_crash_in_a_row_says_when_it_reloads() {
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(3), None, (Duration::from_secs(10), 3));
        assert_eq!(r.reload, Some(Duration::from_secs(10)));
        assert_eq!(
            r.text,
            "main window's page renderer died (crashed) (3 times in a row), reloading the page in 10 s"
        );
    }

    #[test]
    fn nothing_else_reloads() {
        for k in [
            kind::BROWSER_PROCESS_EXITED,
            kind::RENDER_PROCESS_UNRESPONSIVE,
            kind::FRAME_RENDER_PROCESS_EXITED,
            kind::UTILITY_PROCESS_EXITED,
            kind::SANDBOX_HELPER_PROCESS_EXITED,
            kind::GPU_PROCESS_EXITED,
            42,
        ] {
            assert_eq!(respond(k, None, None, AT_ONCE).reload, None, "kind {k}");
        }
        assert_eq!(respond(kind::RENDER_PROCESS_UNRESPONSIVE, Some(1), Some(259), AT_ONCE).level, LogLevel::Warn);
    }

    #[test]
    fn reloads_wait_longer_while_it_keeps_crashing() {
        let mut b = ReloadBackoff::default();
        let t0 = Instant::now();
        let s = Duration::from_secs;
        assert_eq!(b.crash(t0), (s(0), 1));
        assert_eq!(b.crash(t0 + s(5)), (s(2), 2));
        assert_eq!(b.crash(t0 + s(10)), (s(10), 3));
        assert_eq!(b.crash(t0 + s(30)), (s(30), 4));
        assert_eq!(b.crash(t0 + s(70)), (s(60), 5));
        // Never past a minute, never giving up.
        assert_eq!(b.crash(t0 + s(140)), (s(60), 6));
        // Five minutes without a crash: at once again.
        assert_eq!(b.crash(t0 + s(140) + STREAK_RESET), (s(0), 1));
    }

    #[test]
    fn the_reloaded_page_hears_of_the_crash_once() {
        record(PageCrash {
            reason: PageCrashReason::from_webview2(5),
            in_a_row: 1,
        });
        let rt = tauri::async_runtime::block_on(take_page_crash()).unwrap();
        assert_eq!(
            rt,
            Some(PageCrash {
                reason: Some(PageCrashReason::OutOfMemory),
                in_a_row: 1
            })
        );
        assert_eq!(tauri::async_runtime::block_on(take_page_crash()).unwrap(), None);
        assert_eq!(PageCrashReason::from_webview2(99), None);
    }
}
