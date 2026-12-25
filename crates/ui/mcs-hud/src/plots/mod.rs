//! The panels with live graphs: Data Graph, IMU, Link Stats. What draws a graph is `mcs_pages::graph`.

pub mod imu;
pub mod picker;
pub mod tuning;

use std::collections::BTreeMap;

pub use mcs_pages::graph::*;
use mcs_pages::registry::Panel;

/// The graph panels: each copy has its own samples and pause.
#[derive(Default)]
pub struct Panels {
    data: BTreeMap<String, tuning::Tuning>,
    pub imu: imu::Imu,
    links: BTreeMap<String, crate::link_stats::LinkStats>,
}

impl Panels {
    pub fn data(&mut self, copy: &str) -> &mut tuning::Tuning {
        self.data.entry(copy.into()).or_default()
    }

    pub fn link(&mut self, copy: &str) -> &mut crate::link_stats::LinkStats {
        self.links.entry(copy.into()).or_default()
    }

    /// Closed, not only hidden: nothing is recorded for them any more.
    pub fn keep(&mut self, is_open: impl Fn(Panel, &str) -> bool) {
        self.data.retain(|copy, _| is_open(Panel::DataGraph, copy));
        self.links.retain(|copy, _| is_open(Panel::LinkStats, copy));
        if !is_open(Panel::Imu, "") {
            self.imu.close();
        }
    }
}
