//! What MCS does when a process behind the main window's page fails (WebView2's `ProcessFailed`
//! event). Without it a dead page renderer leaves the window frozen: Rust keeps running (the
//! vehicle link, the telemetry log) but nothing is drawn, and the system log never says why.
//!
//! Per kind, as WebView2's docs say
//! (<https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-related-events>):
//! - the page's renderer exited: its content is replaced by an error page, and the app "must
//!   recover" with Reload: MCS reloads it at once, then after 2 s, then after 5 s. A page that still
//!   dies is replaced by the recovery page (`recovery.html`, src/recovery/: flight data, RTL, Disarm and reload
//!   buttons, no maps or panels), which stays until the user reloads MCS ([`Recovery`]). The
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

/// The main window's page was reloaded, or replaced by the recovery page, after its renderer died:
/// for the page shown now to say so.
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

/// Waits before reloading MCS's page after the 1st, 2nd and 3rd crash in a row. Short, since a vehicle
/// may be flying; the next crash opens the recovery page at once.
pub const RELOAD_DELAYS: [Duration; 3] = [Duration::ZERO, Duration::from_secs(2), Duration::from_secs(5)];
/// A crash this long after the one before (or after the user left the recovery page) starts a new
/// streak.
pub const STREAK_RESET: Duration = Duration::from_secs(300);
/// The recovery page's file, beside index.html.
pub const RECOVERY_FILE: &str = "recovery.html";

/// The page the main window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// MCS itself (index.html).
    Main,
    /// [`RECOVERY_FILE`].
    Recovery,
}

impl Page {
    /// The page at a URL's path.
    pub fn at(path: &str) -> Self {
        if path.trim_start_matches('/') == RECOVERY_FILE {
            Self::Recovery
        } else {
            Self::Main
        }
    }
}

/// What to load after a crash, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reload {
    pub page: Page,
    pub delay: Duration,
}

/// What to load after each crash of the main window's page: MCS again ([`RELOAD_DELAYS`]), then the
/// recovery page. The recovery page is only left by the user; MCS dying again after that comes
/// straight back to it. If the recovery page itself dies it is loaded again with the same waits,
/// the last one repeating, so neither page can spin the CPU and flood the log.
pub struct Recovery {
    page: Page,
    /// Crashes of MCS's page in a row.
    in_a_row: u32,
    /// Crashes of the recovery page since it opened.
    recovery_crashes: u32,
    /// The last crash, or when the user went back to MCS's page from the recovery page.
    since: Option<Instant>,
}

impl Recovery {
    pub const fn new() -> Self {
        Self {
            page: Page::Main,
            in_a_row: 0,
            recovery_crashes: 0,
            since: None,
        }
    }

    /// The page shown died `now`: what to load, and how many times in a row MCS's page has died.
    pub fn crash(&mut self, now: Instant) -> (Reload, u32) {
        let wait = |n: u32| RELOAD_DELAYS.get(n as usize).copied();
        let delay = if self.page == Page::Recovery {
            let delay = wait(self.recovery_crashes).unwrap_or(RELOAD_DELAYS[RELOAD_DELAYS.len() - 1]);
            self.recovery_crashes += 1;
            delay
        } else {
            if self.since.is_none_or(|t| now.duration_since(t) >= STREAK_RESET) {
                self.in_a_row = 0;
            }
            let delay = wait(self.in_a_row);
            self.in_a_row += 1;
            if delay.is_none() {
                self.page = Page::Recovery;
                self.recovery_crashes = 0;
            }
            delay.unwrap_or(Duration::ZERO)
        };
        self.since = Some(now);
        (Reload { page: self.page, delay }, self.in_a_row)
    }

    /// The main window started loading `page`. Leaving the recovery page keeps the streak, counted
    /// from `now`: however long the recovery page was up, MCS's page hasn't run since its last crash.
    pub fn loading(&mut self, page: Page, now: Instant) {
        if self.page == Page::Recovery && page == Page::Main {
            self.since = Some(now);
        }
        self.page = page;
    }
}

/// The main window's.
pub static RECOVERY: Mutex<Recovery> = Mutex::new(Recovery::new());

/// What to do about one failure: a log line, and what to load (and after how long).
#[derive(Debug, PartialEq)]
pub struct Response {
    pub level: LogLevel,
    pub text: String,
    pub reload: Option<Reload>,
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

/// The response to a failure of `kind`. `next`: for a dead renderer, what to load and the crashes in
/// a row (from [`Recovery::crash`]).
pub fn respond(kind: i32, reason: Option<i32>, exit_code: Option<i32>, next: Option<(Reload, u32)>) -> Response {
    let d = details(reason, exit_code);
    let (level, text, reload) = match kind {
        kind::RENDER_PROCESS_EXITED => {
            let (reload, n) = next.unwrap_or((
                Reload {
                    page: Page::Main,
                    delay: Duration::ZERO,
                },
                1,
            ));
            let when = if reload.delay.is_zero() {
                String::new()
            } else {
                format!(" in {} s", reload.delay.as_secs())
            };
            let row = if n > 1 { format!(" ({n} times in a row)") } else { String::new() };
            let what = match reload.page {
                Page::Main => "reloading the page",
                Page::Recovery => "opening the recovery page",
            };
            (LogLevel::Error, format!("main window's page renderer died{d}{row}, {what}{when}"), Some(reload))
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

    const fn next(page: Page, secs: u64, n: u32) -> (Reload, u32) {
        let delay = Duration::from_secs(secs);
        (Reload { page, delay }, n)
    }
    const AT_ONCE: Option<(Reload, u32)> = Some(next(Page::Main, 0, 1));

    #[test]
    fn a_dead_renderer_is_logged_and_reloaded() {
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(5), Some(-1073741571), AT_ONCE);
        assert_eq!(r.level, LogLevel::Error);
        assert_eq!(r.reload, AT_ONCE.map(|(r, _)| r));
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
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(3), None, Some(next(Page::Main, 5, 3)));
        assert_eq!(r.reload.unwrap().delay, Duration::from_secs(5));
        assert_eq!(
            r.text,
            "main window's page renderer died (crashed) (3 times in a row), reloading the page in 5 s"
        );
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(3), None, Some(next(Page::Recovery, 0, 4)));
        assert_eq!(r.reload.unwrap().page, Page::Recovery);
        assert_eq!(
            r.text,
            "main window's page renderer died (crashed) (4 times in a row), opening the recovery page"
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
            assert_eq!(respond(k, None, None, None).reload, None, "kind {k}");
        }
        assert_eq!(respond(kind::RENDER_PROCESS_UNRESPONSIVE, Some(1), Some(259), None).level, LogLevel::Warn);
    }

    #[test]
    fn three_reloads_then_the_recovery_page() {
        let mut r = Recovery::new();
        let t0 = Instant::now();
        let s = Duration::from_secs;
        assert_eq!(r.crash(t0), next(Page::Main, 0, 1));
        assert_eq!(r.crash(t0 + s(5)), next(Page::Main, 2, 2));
        assert_eq!(r.crash(t0 + s(10)), next(Page::Main, 5, 3));
        assert_eq!(r.crash(t0 + s(20)), next(Page::Recovery, 0, 4));
    }

    #[test]
    fn five_minutes_without_a_crash_start_over() {
        let mut r = Recovery::new();
        let t0 = Instant::now();
        r.crash(t0);
        r.crash(t0);
        assert_eq!(r.crash(t0 + STREAK_RESET), next(Page::Main, 0, 1));
    }

    /// On the recovery page after four crashes at `t0`.
    fn on_recovery_page(t0: Instant) -> Recovery {
        let mut r = Recovery::new();
        for _ in 0..4 {
            r.crash(t0);
        }
        r.loading(Page::Recovery, t0);
        r
    }

    #[test]
    fn a_crash_after_leaving_the_recovery_page_goes_back_to_it() {
        let t0 = Instant::now();
        let mut r = on_recovery_page(t0);
        // However long the recovery page was up.
        let left = t0 + STREAK_RESET * 3;
        r.loading(Page::Main, left);
        assert_eq!(r.crash(left + Duration::from_secs(3)), next(Page::Recovery, 0, 5));
        // MCS ran for five minutes after it: a new streak.
        r.loading(Page::Main, left);
        assert_eq!(r.crash(left + STREAK_RESET + Duration::from_secs(3)), next(Page::Main, 0, 1));
    }

    #[test]
    fn a_dying_recovery_page_is_loaded_again_without_spinning() {
        let t0 = Instant::now();
        let mut r = on_recovery_page(t0);
        for secs in [0, 2, 5, 5, 5] {
            assert_eq!(r.crash(t0), next(Page::Recovery, secs, 4));
            r.loading(Page::Recovery, t0);
        }
    }

    #[test]
    fn the_page_is_known_by_its_path() {
        assert_eq!(Page::at("/recovery.html"), Page::Recovery);
        assert_eq!(Page::at("/"), Page::Main);
        assert_eq!(Page::at("/index.html"), Page::Main);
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
