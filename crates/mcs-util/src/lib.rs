//! MCS util: small helpers that know nothing about vehicles, maps or the UI.
//!
//! Only code with no MCS knowledge belongs here (a format reader, a log helper). Code that knows
//! what a vehicle, a tile or a panel is goes in that crate instead (`docs/architecture.md`).

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod app_dir;
pub mod file;
pub mod job;
pub mod local_time;
pub mod log_throttle;
pub mod sync;
pub mod zip;
