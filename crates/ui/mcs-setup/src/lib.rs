//! The VEHICLE screen: everything set on the aircraft itself. [`vehicle`] has the screen and the
//! pages that change parameters, [`setup`] those that act on hardware, [`health`] what keeps the
//! vehicle from arming, for the flight panels too.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod gcs_id;
pub mod health;
pub mod setup;
pub mod vehicle;
