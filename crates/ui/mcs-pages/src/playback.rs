//! What others do while a recorded flight plays: chosen on Log Playback, kept to by them.

use mcs_platform::settings::Key;

/// Logic functions pause while a log plays (Log Playback).
pub const PAUSE_IN_PLAYBACK: Key<bool> = Key::new("tlog.pauseLogic", || true);

/// The HUD's attitude is smoothed while a log plays (Log Playback).
pub const PLAYBACK_SMOOTHING: Key<bool> = Key::new("tlog.smoothPlayback", || true);
