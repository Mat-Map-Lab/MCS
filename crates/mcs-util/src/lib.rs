//! MCS util: small helpers that know nothing about vehicles, maps or the UI.
//!
//! Only code with no MCS knowledge belongs here (a format reader, a log helper). Code that knows
//! what a vehicle, a tile or a panel is goes in that crate instead (`docs/architecture.md`).

pub mod app_dir;
pub mod job;
pub mod local_time;
pub mod log_throttle;
pub mod zip;
