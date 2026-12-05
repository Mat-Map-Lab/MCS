//! MCS logic functions (CONFIG > Logic Functions): user rules, "when all / any of these are true →
//! do these", evaluated in Rust beside the link, so they keep working whatever happens to the UI
//! (a reload, a crashed or busy WebView). Built only on mcs-vehicle's public API (the Hub, vehicle
//! state, readouts, missions, parameters); nothing in mcs-vehicle depends on it.
//!
//! - [`model`]: what a function is (stored, edited, exported).
//! - [`catalogue`]: the inputs and actions (labels for the editor, values for the engine).
//! - [`engine`]: pure evaluation: which functions are active, which actions to run.
//! - [`runner`]: the thread that feeds the engine telemetry and carries out its actions.
//! - [`store`]: the functions' file.

pub mod catalogue;
pub mod engine;
pub mod model;
pub mod runner;
pub mod store;
