//! MCS logic functions (SETTINGS > Logic Functions): user rules, "when all / any of these are true →
//! do these", evaluated in Rust beside the link, so they keep working whatever happens to the UI
//! (a reload, a crashed or busy WebView). Built only on mcs-vehicle's public API (the Hub, vehicle
//! state, readouts, missions, parameters); nothing in mcs-vehicle depends on it.
//!
//! - [`model`]: what a function is (stored, edited, exported).
//! - [`catalog`]: the inputs and actions (labels for the editor, values for the engine).
//! - [`engine`]: pure evaluation: which functions are active, which actions to run.
//! - [`runner`]: the thread that feeds the engine telemetry and carries out its actions.
//! - [`store`]: the functions' file.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod catalog;
pub mod engine;
pub mod model;
pub mod runner;
pub mod store;
