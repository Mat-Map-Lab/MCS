//! What every part of the MCS window is made of: the theme, buttons that ask first, toasts, units and
//! positions as the user reads them, text drawn by hand, trying again what broke, and work whose result a panel takes later.
//!
//! No panel, page or map: those use this.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod bidi;
pub mod button_color;
pub mod confirm;
pub mod confirm_styles;
pub mod coords;
pub mod draw;
pub mod fit;
pub mod i18n;
pub mod icons;
pub mod job;
pub mod shown;
pub mod theme;
pub mod toast;
pub mod tries;
pub mod units;
