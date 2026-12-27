//! REVIEW: a flight log from disk, in the log panels (src/logReview): its graph and fields, its
//! parameters and messages, and the log played back as if live. One log and one moment for all of them,
//! the rest is each panel's own; its map is
//! the app's (`src/log_map.rs`), with the other maps.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

mod fields;
mod graph;
pub mod menu;
pub mod messages;
mod params;
mod playback;
mod search;
mod series;
mod start;
pub mod state;
pub mod summary;
pub mod synth;

use std::path::PathBuf;
use std::sync::Arc;

use egui::{self, Color32, Pos2, Ui, Vec2};
use mcs_vehicle::hub::Hub;

use mcs_pages::copies::Copies;
use mcs_pages::messages::Inbox;
use mcs_pages::registry::Panel;
use mcs_pages::screen::{Place, Screen};
use mcs_ui::theme::{self, Theme};
pub use state::Review;

pub struct LogPanels {
    pub review: Review,
    graphs: Copies<(graph::GraphPanel, fields::Fields)>,
    params: Copies<params::ParamsPanel>,
    messages: Copies<messages::MessagesPanel>,
    playback: Copies<playback::PlaybackPanel>,
}

impl LogPanels {
    pub fn new(hub: Arc<Hub>, inbox: Inbox, ctx: &egui::Context) -> Self {
        Self {
            review: Review::new(hub, inbox, ctx),
            graphs: Copies::default(),
            params: Copies::default(),
            messages: Copies::default(),
            playback: Copies::default(),
        }
    }

    /// What the panels closed kept goes.
    pub fn keep(&mut self, is_open: impl Fn(Panel, Screen, &str) -> bool) {
        self.graphs.keep(|s, copy| is_open(Panel::LogGraph, s, copy));
        self.review.keep_graphs(|s, copy| is_open(Panel::LogGraph, s, copy));
        self.params.keep(|s, copy| is_open(Panel::LogParams, s, copy));
        self.messages.keep(|s, copy| is_open(Panel::LogMessages, s, copy));
        self.playback.keep(|s, copy| is_open(Panel::LogPlayback, s, copy));
    }

    pub fn ui(&mut self, ui: &mut Ui, at: &Place) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::of(ui.ctx()).bg_panel);
        ui.spacing_mut().item_spacing.y = 0.0;
        match at.panel {
            Panel::LogPlayback => self.playback.of(at).ui(ui, &mut self.review),
            Panel::LogGraph if self.review.doc.is_none() => start::page(ui, &mut self.review, false),
            _ if self.review.doc.is_none() => start::no_log(ui, &mut self.review),
            Panel::LogGraph => {
                let (panel, fields) = self.graphs.of(at);
                self.review.with_graph(&at.id(), |r, g| panel.ui(ui, r, g, fields));
            }
            Panel::LogParams => self.params.of(at).ui(ui, &mut self.review),
            Panel::LogMessages => {
                let levels = state::LEVELS.at(&at.copy);
                self.messages.of(at).ui(ui, &mut self.review, &levels);
            }
            _ => {}
        }
    }

    /// The log open, in the top bar: its menu opens another or closes it.
    pub fn chip(&mut self, ui: &mut Ui) {
        start::chip(ui, &mut self.review);
    }
}

/// Line colors, told apart with any color vision in this order (src/panels/tuning/LivePlot.tsx).
pub fn line_color(t: &Theme, i: usize) -> Color32 {
    const DARK: [u32; 8] = [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263];
    const LIGHT: [u32; 8] = [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647];
    let all = if t.light { LIGHT } else { DARK };
    let [_, r, g, b] = all.get(i % all.len()).unwrap_or(&all[0]).to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// How far `p` is from the line a-b, and how far along it (0-1) the nearest point is.
pub fn nearest_on(a: Pos2, b: Pos2, p: Pos2) -> (f32, f32) {
    let d = b - a;
    let f = if d == Vec2::ZERO {
        0.0
    } else {
        ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0)
    };
    ((a + d * f).distance(p), f)
}

/// A log named on the command line ("Open with").
pub fn startup_file() -> Option<PathBuf> {
    summary::startup_file(std::env::args_os().skip(1).map(PathBuf::from)).map(PathBuf::from)
}

#[cfg(test)]
mod testing {
    use std::time::{Duration, Instant};

    use super::*;

    /// A made-up .bin, open. `name`: a file of its own for each test.
    pub fn open_log(name: &str, ctx: &egui::Context) -> Review {
        let file = std::env::temp_dir().join(format!("mcs-native-{name}-{}.bin", std::process::id()));
        std::fs::write(&file, synth::log(20.0, 50)).unwrap();
        let mut r = Review::new(Arc::new(Hub::new(|_| {})), Inbox::default(), ctx);
        r.open(&file);
        let end = Instant::now() + Duration::from_secs(20);
        while r.doc.is_none() {
            assert!(Instant::now() < end, "not opened: {:?}", r.error);
            r.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        std::fs::remove_file(file).unwrap();
        r
    }
}
