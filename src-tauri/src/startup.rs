//! Startup timeline: when each step of launching MCS happened, to measure and keep down the time
//! to first render (`scripts/startup-bench`). A mark costs a lock and a clock read.
//!
//! The UI adds its own marks (src/core/startup.ts) once its first frame is on screen and sends
//! them with `startup_report`. With `MCS_STARTUP_REPORT=<file>` the whole timeline is written
//! there as JSON; with `MCS_STARTUP_EXIT=1` MCS then quits (for the benchmark's repeated runs).

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct StartupMark {
    pub name: String,
    /// Wall-clock time in ms since 1970 (fractional), the same clock as the UI's
    /// `performance.timeOrigin + startTime`.
    pub at_ms: f64,
}

static MARKS: Mutex<Vec<StartupMark>> = Mutex::new(Vec::new());

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// Record that startup step `name` happened now (first time only).
pub fn mark(name: &str) {
    if let Ok(mut marks) = MARKS.lock() {
        if !marks.iter().any(|m| m.name == name) {
            marks.push(StartupMark { name: name.into(), at_ms: now_ms() });
        }
    }
}

fn has(name: &str) -> bool {
    MARKS.lock().map(|m| m.iter().any(|x| x.name == name)).unwrap_or(false)
}

/// The UI's marks, sent once its first frame is drawn. Writes the timeline when
/// MCS_STARTUP_REPORT is set; otherwise does nothing.
#[tauri::command]
pub async fn startup_report(app: AppHandle, ui: Vec<StartupMark>) -> Result<(), String> {
    let Some(path) = std::env::var_os("MCS_STARTUP_REPORT") else { return Ok(()) };
    tauri::async_runtime::spawn_blocking(move || {
        // The window may be shown just after the UI's first frame: wait for it (at most 6 s).
        let until = Instant::now() + Duration::from_secs(6);
        while !has("rust:window-shown") && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut all = MARKS.lock().map(|m| m.clone()).unwrap_or_default();
        all.extend(ui);
        all.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        let json = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("{}: {e}", std::path::Path::new(&path).display()))?;
        if std::env::var_os("MCS_STARTUP_EXIT").is_some() {
            app.exit(0);
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
