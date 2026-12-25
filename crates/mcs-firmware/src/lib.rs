//! Flashing flight-controller firmware through the board's USB bootloader (the PX4 bootloader,
//! and ArduPilot's, which speaks the same protocol).
//!
//! - [`apj`]: firmware files (`.apj` from ArduPilot, `.px4` from PX4: the same JSON format).
//! - [`crc`]: the CRC-32 the bootloader reports for its flash.
//! - [`bootloader`]: the protocol, and [`bootloader::flash`], the whole update.
//! - [`find`]: waiting for the bootloader's serial port to appear.
//! - [`manifest`]: ArduPilot's published firmware (also used by DroneCAN node updates).
//! - [`dfu`]: installing a bootloader through the STM32 chip's own DFU mode ([`dfu_usb`] over
//!   USB, [`fake_dfu`] in tests).
//! - [`fake`]: a bootloader in memory, for tests.
//!
//! Used by the app (VEHICLE > Install Firmware) and the `mcs-flash` command-line tool.
//!
//! Most of the data-integrity protection lives in the bootloader itself. It checks that the
//! erase left the flash blank. It keeps the image's first words back until the final BOOT
//! command, so a board whose update was cut short stays in its bootloader and can be flashed
//! again. It reports a CRC of the whole flash, which is compared with ours before BOOT is sent.
//! This crate's job is to never start an update the file does not fit: right board, right size,
//! a bootloader whose protocol it knows. It also never sends BOOT unless the CRCs agree.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod apj;
pub mod bootloader;
pub mod crc;
pub mod dfu;
#[cfg_attr(target_arch = "wasm32", path = "dfu_no_usb.rs")]
pub mod dfu_usb;
pub mod fake;
pub mod fake_dfu;
pub mod find;
pub mod manifest;
