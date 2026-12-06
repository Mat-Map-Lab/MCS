//! MCS vehicle: everything that talks to vehicles (and the simulator that stands in for one),
//! with no UI dependency.
//!
//! Data flows one way: **link → hub (vehicle state) → UI snapshots/events**. Commands go the
//! other way through [`hub::Hub`] methods. Keeping this crate free of Tauri means it can be unit
//! tested, reused by other tools, and a UI crash can never corrupt link state.

pub mod adsb;
pub mod calibration;
pub mod hub;
pub mod kml;
pub mod link;
pub mod mission;
pub mod mission_commands;
pub mod firmware_version;
pub mod ftp;
pub mod inspector;
pub mod modes;
pub mod param_meta;
pub mod params;
pub mod readouts;
pub mod sitl;
pub mod vehicle;
pub mod wpfile;

/// Re-export so the app crate uses the same MAVLink version and dialect.
pub use mavlink;
