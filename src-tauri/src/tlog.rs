//! Telemetry logs (`mcs_vehicle::tlog`, `mcs_vehicle::playback`): where they're recorded (SYSTEM >
//! Settings), the playback controls (DATA > Log Playback), and the `tlog` event the telemetry pump
//! sends when the recording or the playback changes. A log is played with `connect` and a
//! `tlog` link (`LinkConfig::Tlog`) and stopped with `disconnect`, like any link.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::playback::PlaybackStatus;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::AppState;

/// The logs folder and whether logs are recorded.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TlogFolderInfo {
    /// The folder in use (recorded logs go into `<vehicle type>\<system id>\` inside it).
    pub dir: String,
    /// The folder used when none is chosen: Documents\MCS\logs.
    pub default_dir: String,
    pub recording: bool,
}

/// What the Log Playback tab shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TlogState {
    /// The log being recorded now (moved into its vehicle's folder when the link closes).
    pub recording: Option<String>,
    /// The log being played, when the link is one.
    pub playback: Option<PlaybackStatus>,
}

/// Documents\MCS\logs (the user's Documents folder, wherever Windows keeps it), or `MCS_TLOG_DIR`
/// (a test or script run, so the user's own logs are never touched).
pub(crate) fn default_dir<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    if let Some(dir) = std::env::var_os("MCS_TLOG_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let base = app
        .path()
        .document_dir()
        .ok()
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Documents")));
    base.unwrap_or_else(std::env::temp_dir).join("MCS").join("logs")
}

pub(crate) fn state(hub: &Hub) -> TlogState {
    TlogState {
        recording: hub.recording().map(|p| p.display().to_string()),
        playback: hub.playback().map(|p| p.status()),
    }
}

/// Whether `a` and `b` show the same run of the same log (or both no log): no seek and no other
/// log started between them. A snapshot taken between two looks that differ may hold the vehicle
/// from before the seek or after it, so the UI would join the two (the flight track).
pub(crate) fn same_run(a: &TlogState, b: &TlogState) -> bool {
    let run = |s: &TlogState| s.playback.as_ref().map(|p| (p.path.clone(), p.epoch));
    run(a) == run(b)
}

/// Record telemetry logs (or not) into `dir` (None or empty: the default folder). Applies from
/// the next connection; a log being recorded goes on until its link closes.
#[tauri::command]
pub(crate) async fn set_tlog_recording<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    enabled: bool,
    dir: Option<String>,
) -> Result<TlogFolderInfo, String> {
    let default_dir = default_dir(&app);
    let dir = match dir.as_deref().map(str::trim) {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => default_dir.clone(),
    };
    state.hub.set_log_dir(enabled.then(|| dir.clone()));
    Ok(TlogFolderInfo {
        dir: dir.display().to_string(),
        default_dir: default_dir.display().to_string(),
        recording: enabled,
    })
}

#[tauri::command]
pub(crate) async fn tlog_state(state: State<'_, AppState>) -> Result<TlogState, String> {
    Ok(self::state(&state.hub))
}

fn player(state: &AppState) -> Result<std::sync::Arc<mcs_vehicle::playback::Player>, String> {
    state.hub.playback().ok_or_else(|| "no telemetry log is playing".to_string())
}

/// Play or pause the log (Play after its end starts it over).
#[tauri::command]
pub(crate) async fn tlog_set_playing(state: State<'_, AppState>, playing: bool) -> Result<(), String> {
    player(&state)?.set_playing(playing);
    Ok(())
}

/// Play the log at `path` from `position` seconds on its axis (`playing` false: paused there),
/// replacing a log playing, never a vehicle link (refused while one is connected).
#[tauri::command]
pub(crate) async fn tlog_play(state: State<'_, AppState>, path: String, position: f64, playing: bool) -> Result<(), String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.play_log(std::path::Path::new(&path), position, playing))
        .await
        .map_err(|e| e.to_string())?
}

/// Show the log from `position` seconds after its start.
#[tauri::command]
pub(crate) async fn tlog_seek(state: State<'_, AppState>, position: f64) -> Result<(), String> {
    player(&state)?.seek(position);
    Ok(())
}

/// Playback speed (1 = as recorded; 0.1 to 100).
#[tauri::command]
pub(crate) async fn tlog_set_speed(state: State<'_, AppState>, speed: f64) -> Result<(), String> {
    player(&state)?.set_speed(speed);
    Ok(())
}

/// How often the moving position is sent while a log plays.
const POSITION_PERIOD: Duration = Duration::from_millis(200);

/// For the telemetry pump: the `tlog` event to send now, if any. Any change but the position goes
/// at once; the position at most every [`POSITION_PERIOD`].
#[derive(Default)]
pub(crate) struct TlogEvents {
    last: Option<TlogState>,
    sent_at: Option<Instant>,
}

impl TlogEvents {
    pub(crate) fn next(&mut self, now: TlogState) -> Option<TlogState> {
        if self.last.as_ref() == Some(&now) {
            return None;
        }
        let only_position = match (&self.last, &now) {
            (
                Some(TlogState {
                    recording: r0,
                    playback: Some(p0),
                }),
                TlogState {
                    recording: r1,
                    playback: Some(p1),
                },
            ) => {
                r0 == r1
                    && PlaybackStatus {
                        position: p1.position,
                        ..p0.clone()
                    } == *p1
            }
            _ => false,
        };
        if only_position && self.sent_at.is_some_and(|t| t.elapsed() < POSITION_PERIOD) {
            return None;
        }
        self.last = Some(now.clone());
        self.sent_at = Some(Instant::now());
        Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(position: f64, playing: bool) -> TlogState {
        TlogState {
            recording: None,
            playback: Some(PlaybackStatus {
                path: "a.tlog".into(),
                start_time: 0,
                position,
                duration: 60.0,
                playing,
                speed: 1.0,
                ended: false,
                epoch: 0,
                generation: 0,
                messages: 10,
            }),
        }
    }

    #[test]
    fn position_is_throttled_other_changes_are_not() {
        let mut ev = TlogEvents::default();
        assert!(ev.next(playing(0.0, true)).is_some());
        assert!(ev.next(playing(0.0, true)).is_none(), "nothing changed");
        assert!(ev.next(playing(0.05, true)).is_none(), "position only, too soon");
        assert!(ev.next(playing(0.05, false)).is_some(), "paused: sent at once");
        assert!(
            ev.next(TlogState {
                recording: None,
                playback: None
            })
            .is_some()
        );
    }

    #[test]
    fn a_seek_or_another_log_is_another_run() {
        let a = playing(1.0, true);
        assert!(same_run(&a, &playing(2.0, false)), "position and pause are the same run");
        let mut sought = a.clone();
        sought.playback.as_mut().unwrap().epoch = 1;
        assert!(!same_run(&a, &sought));
        let mut other = a.clone();
        other.playback.as_mut().unwrap().path = "b.tlog".into();
        assert!(!same_run(&a, &other));
        let none = TlogState {
            recording: None,
            playback: None,
        };
        assert!(!same_run(&a, &none) && same_run(&none, &none));
    }
}
