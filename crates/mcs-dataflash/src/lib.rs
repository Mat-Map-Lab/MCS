//! MCS DataFlash: ArduPilot DataFlash logs (`.bin`, the onboard log), read for the LOGS screen.
//!
//! [`log`] reads a whole file once into an index (where each message is, and its time);
//! a field's values are decoded from the file's bytes when first asked for and kept.
//! [`series`] thins a field to what fits on a graph and fits a line to a stretch of it.
//! No vehicle, map or UI knowledge: the app names flight modes and draws the result.
//!
//! The format is ArduPilot's (`libraries/AP_Logger/LogStructure.h`): each message is
//! `0xA3 0x95 <type>` and its fields, the layout of each type given by an FMT message in the log
//! itself; FMTU / UNIT / MULT give the units.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod codes;
pub mod log;
pub mod series;
#[doc(hidden)]
pub mod synth;

pub use log::Log;
