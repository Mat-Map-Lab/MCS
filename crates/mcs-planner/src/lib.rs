//! The planner: the plan being edited (`plan`) and what follows from it: legs and circles as they are
//! flown, surveys, runways, heights that hold together, the check against the ground.
//!
//! No UI: texts and colors for the screen are made where they are shown. The mission as data, and its
//! files, are in `mcs_mission`.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod analysis;
pub mod ardupilot;
pub mod constraints;
pub mod declination;
pub mod expected_path;
pub mod fallbacks;
pub mod flown_path;
pub mod geo;
pub mod graphs;
pub mod ground_check;
pub mod home_ground;
pub mod jumps;
pub mod kept;
pub mod leg_lines;
pub mod leg_path;
pub mod los;
pub mod plan;
pub mod profile;
pub mod radii;
pub mod route;
pub mod runway;
pub mod spline;
pub mod survey;
pub mod survey_rows;
pub mod tangent;
pub mod terrain_legs;
mod wake;
pub mod worker;

pub use wake::Wake;
