//! The browser build has no video yet: no panel and no page offers it.

use eframe::egui::Ui;
use eframe::egui_wgpu::RenderState;

pub struct Videos;

impl Videos {
    pub fn new(_gpu: Option<RenderState>, _local: bool) -> Self {
        Self
    }

    /// For a layout that came from the desktop.
    pub fn ui(&mut self, ui: &mut Ui, _copy: &str) {
        ui.centered_and_justified(|ui| ui.label(mcs_ui::tr!("Video needs the MCS desktop app.")));
    }

    pub fn keep(&mut self, _open: impl Fn(&str) -> bool) {}
}

#[derive(Default)]
pub struct Page;

impl Page {
    pub fn ui(&mut self, _ui: &mut Ui) {}
}
