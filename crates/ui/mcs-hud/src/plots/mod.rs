//! The panels with live graphs: Data Graph, IMU, Link Stats. What draws a graph is `mcs_pages::graph`.

pub mod imu;
pub mod picker;
pub mod tuning;

use mcs_pages::copies::Copies;
pub use mcs_pages::graph::*;
use mcs_pages::registry::Panel;
use mcs_pages::screen::Screen;

/// The graph panels: each copy has its own samples and pause.
#[derive(Default)]
pub struct Panels {
    pub data: Copies<tuning::Tuning>,
    pub imu: Copies<imu::Imu>,
    pub links: Copies<crate::link_stats::LinkStats>,
}

impl Panels {
    /// Closed, not only hidden: nothing is recorded for them any more.
    pub fn keep(&mut self, is_open: impl Fn(Panel, Screen, &str) -> bool) {
        self.data.keep(|s, copy| is_open(Panel::DataGraph, s, copy));
        self.links.keep(|s, copy| is_open(Panel::LinkStats, s, copy));
        self.imu.keep(|s, copy| is_open(Panel::Imu, s, copy));
    }
}
