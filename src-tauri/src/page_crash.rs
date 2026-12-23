//! What MCS does when a process behind the main window's page fails (WebView2's `ProcessFailed`
//! event). Without it a dead page renderer leaves the window frozen: Rust keeps running (the
//! vehicle link, the telemetry log) but nothing is drawn, and the system log never says why.
//!
//! Per kind, as WebView2's docs say
//! (<https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-related-events>):
//! - the page's renderer exited: its content is replaced by an error page, and the app "must
//!   recover" with Reload: MCS reloads it, at most [`MAX_RELOADS`] times in [`RELOAD_WINDOW`] (a
//!   page that dies on every load is left alone, the log saying so);
//! - the renderer is unresponsive (raised again about every 15 s while it lasts): logged, not
//!   reloaded (a long script can still finish; reloading would lose what it was doing);
//! - the browser process exited: every WebView of it is closed, only restarting MCS helps;
//! - a frame's renderer exited: only subframes (MCS's pages have none of their own);
//! - the GPU, utility and other helper processes: WebView2 starts them again by itself.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::syslog::LogLevel;

/// `COREWEBVIEW2_PROCESS_FAILED_KIND` values (WebView2's `ICoreWebView2ProcessFailedEventArgs`).
pub mod kind {
    pub const BROWSER_PROCESS_EXITED: i32 = 0;
    pub const RENDER_PROCESS_EXITED: i32 = 1;
    pub const RENDER_PROCESS_UNRESPONSIVE: i32 = 2;
    pub const FRAME_RENDER_PROCESS_EXITED: i32 = 3;
    pub const UTILITY_PROCESS_EXITED: i32 = 4;
    pub const SANDBOX_HELPER_PROCESS_EXITED: i32 = 5;
    pub const GPU_PROCESS_EXITED: i32 = 6;
}

/// At most this many reloads after a renderer died within [`RELOAD_WINDOW`].
pub const MAX_RELOADS: usize = 3;
pub const RELOAD_WINDOW: Duration = Duration::from_secs(120);

/// What to do about one failure: a log line, and whether to reload the page.
#[derive(Debug, PartialEq)]
pub struct Response {
    pub level: LogLevel,
    pub text: String,
    pub reload: bool,
}

/// `COREWEBVIEW2_PROCESS_FAILED_REASON` (ICoreWebView2ProcessFailedEventArgs2) in words.
fn reason_text(reason: i32) -> &'static str {
    match reason {
        0 => "unexpected",
        1 => "unresponsive",
        2 => "terminated",
        3 => "crashed",
        4 => "failed to launch",
        5 => "out of memory",
        6 => "profile deleted",
        _ => "unknown reason",
    }
}

/// " (out of memory, exit code -1073741571)": what an older runtime doesn't say is left out.
fn details(reason: Option<i32>, exit_code: Option<i32>) -> String {
    let parts: Vec<String> = reason
        .map(|r| reason_text(r).to_string())
        .into_iter()
        .chain(exit_code.map(|c| format!("exit code {c}")))
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

/// The response to a failure of `kind`; `may_reload`: the reload limit allows one more.
pub fn respond(kind: i32, reason: Option<i32>, exit_code: Option<i32>, may_reload: bool) -> Response {
    let d = details(reason, exit_code);
    let (level, text, reload) = match kind {
        kind::RENDER_PROCESS_EXITED if may_reload => (LogLevel::Error, format!("main window's page renderer died{d}, reloading the page"), true),
        kind::RENDER_PROCESS_EXITED => (
            LogLevel::Error,
            format!(
                "main window's page renderer died{d} again, not reloaded ({MAX_RELOADS} reloads in {} s): restart MCS",
                RELOAD_WINDOW.as_secs()
            ),
            false,
        ),
        kind::RENDER_PROCESS_UNRESPONSIVE => (LogLevel::Warn, "main window's page is not responding".to_string(), false),
        kind::BROWSER_PROCESS_EXITED => (LogLevel::Error, format!("WebView2's browser process exited{d}: restart MCS"), false),
        kind::FRAME_RENDER_PROCESS_EXITED => (LogLevel::Warn, format!("a frame's renderer in the main window died{d}"), false),
        kind::GPU_PROCESS_EXITED => (LogLevel::Warn, format!("WebView2's GPU process exited{d}, WebView2 restarts it"), false),
        k => (
            LogLevel::Warn,
            format!("WebView2 helper process (kind {k}) exited{d}, WebView2 restarts it"),
            false,
        ),
    };
    Response { level, text, reload }
}

/// Reloads allowed: at most [`MAX_RELOADS`] in any [`RELOAD_WINDOW`].
#[derive(Default)]
pub struct ReloadLimit {
    at: VecDeque<Instant>,
}

impl ReloadLimit {
    /// Whether a reload may happen `now`; counted when it may.
    pub fn take(&mut self, now: Instant) -> bool {
        while self.at.front().is_some_and(|t| now.duration_since(*t) >= RELOAD_WINDOW) {
            self.at.pop_front();
        }
        if self.at.len() >= MAX_RELOADS {
            return false;
        }
        self.at.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_renderer_is_logged_and_reloaded() {
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(5), Some(-1073741571), true);
        assert_eq!(r.level, LogLevel::Error);
        assert!(r.reload);
        assert_eq!(
            r.text,
            "main window's page renderer died (out of memory, exit code -1073741571), reloading the page"
        );
        // An older runtime gives no reason or exit code.
        assert_eq!(
            respond(kind::RENDER_PROCESS_EXITED, None, None, true).text,
            "main window's page renderer died, reloading the page"
        );
    }

    #[test]
    fn past_the_limit_it_says_to_restart() {
        let r = respond(kind::RENDER_PROCESS_EXITED, Some(3), None, false);
        assert!(!r.reload);
        assert!(r.text.contains("restart MCS"), "{}", r.text);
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
            assert!(!respond(k, None, None, true).reload, "kind {k}");
        }
        assert_eq!(respond(kind::RENDER_PROCESS_UNRESPONSIVE, Some(1), Some(259), true).level, LogLevel::Warn);
    }

    #[test]
    fn at_most_three_reloads_in_two_minutes() {
        let mut limit = ReloadLimit::default();
        let t0 = Instant::now();
        assert!(limit.take(t0));
        assert!(limit.take(t0 + Duration::from_secs(10)));
        assert!(limit.take(t0 + Duration::from_secs(20)));
        assert!(!limit.take(t0 + Duration::from_secs(30)));
        // The first has left the window: one more.
        assert!(limit.take(t0 + Duration::from_secs(121)));
        assert!(!limit.take(t0 + Duration::from_secs(122)));
    }
}
