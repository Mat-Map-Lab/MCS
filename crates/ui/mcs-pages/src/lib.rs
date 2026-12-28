//! What the pages and panels of MCS share, below all of them: the vehicle's parameters, sending
//! commands, the messages, live graphs, where telemetry logs go, and the frame of the setup screens. A page itself goes in its own crate.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

mod commands;
pub mod copies;
pub mod graph;
pub mod links;
pub mod messages;
pub mod motion;
pub mod params;
pub mod playback;
pub mod registry;
pub mod screen;
pub mod setup_screen;
pub mod tlog;
pub mod transfer;

pub use commands::{Commands, WATCHES};
