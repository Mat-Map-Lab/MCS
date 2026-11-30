//! MCS core: everything that talks to vehicles, with no UI dependency.
//!
//! Data flows one way: **link → hub (vehicle state) → UI snapshots/events**. Commands go the
//! other way through [`hub::Hub`] methods. Keeping this crate free of Tauri means it can be unit
//! tested, reused by other tools, and a UI crash can never corrupt link state.

pub mod hub;
pub mod link;
pub mod modes;
pub mod tiles;
pub mod vehicle;

/// Re-export so the app crate uses the same MAVLink version and dialect.
pub use mavlink;
