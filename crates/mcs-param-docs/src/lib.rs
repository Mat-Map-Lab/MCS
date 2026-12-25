//! ArduPilot's own documentation, downloaded and kept: what each parameter ([`param_meta`]) and each
//! logged message ([`log_meta`]) is, for the firmware the vehicle runs.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod log_meta;
pub mod param_meta;
