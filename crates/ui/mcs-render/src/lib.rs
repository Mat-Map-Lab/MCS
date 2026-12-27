//! Drawing on the graphics card, inside egui's pass: map tiles, lines, markers, and the 3D view's terrain,
//! cameras and vehicle models. What a map shows and why is the app's: this draws what it is given.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod cache;
pub mod camera;
pub mod globe;
pub mod gpu;
pub mod heights;
pub mod line;
pub mod markers;
pub mod stars;
pub mod terrain;
pub mod terrain_gpu;
pub mod tiles;
pub mod vehicle_models;
