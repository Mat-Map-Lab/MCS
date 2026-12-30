//! What the MISSION screen is made of, besides its panel (`crate::mission_ui`). The plan itself and most
//! of what is calculated from it are in `mcs_planner`, here under their old paths.

use std::sync::Arc;

use eframe::egui;
use mcs_planner::Wake;
use mcs_planner::analysis::{Lengths, VehicleParams};

use crate::params::View;
use crate::units::{self, Quantity};

pub use mcs_planner::{
    analysis, constraints, declination, expected_path, fallbacks, flown_path, geo, graphs, ground_check, home_ground, jumps, kept, leg_lines, leg_path, los,
    profile, radii, route, runway, spline, survey, survey_rows, tangent, terrain_legs, worker,
};

pub mod draw;
pub mod elements_ui;
pub mod files;
pub mod gcs_ui;
pub mod graph_ui;
pub mod holds;
pub mod layers;
pub mod map_menu;
pub mod overlay_ui;
pub mod runway_ui;
pub mod selection;
pub mod simplify_ui;
pub mod survey_ui;
pub mod table;
pub mod tools;

/// For what the planner works out on threads of its own.
pub fn waker(ctx: &egui::Context) -> Wake {
    let ctx = ctx.clone();
    Wake::new(move |t| ctx.request_repaint_after(t))
}

/// For the planner's texts, in the chosen units.
pub fn lengths(ctx: &egui::Context) -> Lengths {
    let units = units::of(ctx);
    Lengths {
        distance: Arc::new(move |m| units.format(Quantity::Dist, m, 0)),
        altitude: Arc::new(move |m| units.format(Quantity::Alt, m, 0)),
    }
}

/// The vehicle's parameters as the planner asks for them.
pub struct Known<'a>(pub &'a View);

impl VehicleParams for Known<'_> {
    fn connected(&self) -> bool {
        self.0.connected()
    }
    fn loaded(&self) -> bool {
        self.0.editable() && !self.0.list.params.is_empty()
    }
    fn listed(&self, name: &str) -> Option<f64> {
        self.0.list.param(name).map(|p| p.value)
    }
    fn get(&self, name: &str) -> Option<f64> {
        self.0.get(name)
    }
}
