//! MCS vehicle: everything that talks to vehicles (and the simulator that stands in for one),
//! with no UI dependency.
//!
//! Data flows one way: **link → hub (vehicle state) → UI snapshots/events**. Commands go the
//! other way through [`hub::Hub`] methods. Keeping this crate free of the UI means it can be unit
//! tested, reused by other tools, and a UI crash can never corrupt link state.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod adsb;
pub mod calibration;
pub mod dataflash_playback;
#[cfg(any(test, target_arch = "wasm32"))]
pub mod demo;
pub mod dronecan;
pub mod firmware_version;
pub mod flightaxis_relay;
pub mod ftp;
pub mod ftp_fake;
pub mod graphs;
pub mod hub;
pub mod inspector;
pub mod link;
pub mod link_stats;
pub mod log_download;
pub mod log_fake;
pub mod log_meta;
mod log_sender;
pub mod mission;
pub mod modes;
pub mod open_log;
pub mod param_meta;
pub mod params;
pub mod passthrough_fake;
pub mod playback;
pub mod readouts;
pub mod reconnect;
pub mod relay;
pub mod rtcm_inject;
mod serial;
pub mod serial_passthrough;
pub mod sitl;
pub mod sources;
pub mod terrain;
mod texts;
pub mod tlog;
pub mod tlog_review;
pub mod ulog_playback;
pub mod usb_autopilot;
pub mod vehicle;

/// Re-export so the app crate uses the same MAVLink version and dialect.
pub use mavlink;
/// The mission data model, catalog and files live in mcs-mission (no I/O, also for a
/// browser build); re-exported here under their old paths.
pub use mcs_mission::{convert, kml, mission_commands, missionfile, qgcplan, wpfile};
