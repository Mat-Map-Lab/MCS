//! Joystick / gamepad control: a game controller on this PC drives the vehicle as a radio would.
//!
//! * [`pad`]: game controllers as MCS sees them (a device with numbered axes and buttons): XInput
//!   gamepads, and every other joystick, throttle or gamepad through raw HID ([`hid`]); both are
//!   read whether or not an MCS window has focus, so the sticks never freeze at their last place
//!   while the user works in another program. A fake for tests.
//! * [`mapping`]: what the user set up (which axis drives which RC channel or Sub axis, reverse,
//!   expo, deadzone, buttons) and the pure arithmetic from axis to value sent.
//! * [`runner`]: the thread that reads the device and sends, and the safety rules: off until the
//!   user turns it on with the sticks at rest; off by itself when the device, the link or the
//!   vehicle goes; when it stops, it hands the channels back (RC) or sends neutral (Sub), so the
//!   vehicle never keeps the last stick position until its own timeout.
//!
//! This crate knows nothing of MAVLink or the link: the app turns an [`mapping::Output`] into
//! RC_CHANNELS_OVERRIDE / MANUAL_CONTROL and sends it (the app does: src/services/joystick).

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod hid;
pub mod mapping;
pub mod pad;
pub mod runner;
