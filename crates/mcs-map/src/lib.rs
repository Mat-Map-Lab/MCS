//! MCS maps: tile cache and tile servers, weather radar loops and other overlays, terrain (SRTM, the AWS Terrain Tiles).
//!
//! Nothing here talks to a vehicle: this crate holds what the map draws and what the data folder
//! keeps, so it builds and tests without the vehicle side: it uses only `mcs-util`, and
//! `mcs-vehicle` never depends on it (SITL gets terrain elevation through a function, see
//! `mcs_vehicle::sitl::Sitl::start`).

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod antenna_los;
pub mod frame_loop;
pub mod radar;
pub mod srtm;
pub mod terrain_contours;
pub mod terrain_heatmap;
pub mod terrain_source;
pub mod terrain_tiles;
pub mod tiles;
