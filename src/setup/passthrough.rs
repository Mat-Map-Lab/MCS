//! VEHICLE > Serial.

use eframe::egui::Ui;

use crate::setup_screen::Cx;

#[derive(Default)]
pub struct Passthrough {}

impl Passthrough {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, _ctx: &eframe::egui::Context, _cx: &Cx<'_>) {}

    pub fn ui(&mut self, _ui: &mut Ui, _cx: &Cx<'_>) {}
}
