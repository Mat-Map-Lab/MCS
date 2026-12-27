//! A panel with a layout of its own size tells how much room it lacks, and a window it is alone in
//! is made to fit it (`popout.rs` of the app; src/shell/popoutFit.ts).

use egui::{Id, Ui, Vec2};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fit {
    /// How much wider and higher its place should be (less than 0: smaller).
    pub short: Vec2,
    /// Which of its layouts it shows: another one is fitted anew.
    pub layout: u8,
}

fn id(ui: &Ui) -> Id {
    Id::unique(("fit", ui.ctx().viewport_id()))
}

pub fn tell(ui: &Ui, short: Vec2, layout: u8) {
    let id = id(ui);
    ui.data_mut(|d| d.insert_temp(id, Fit { short, layout }));
}

/// What the panels of this window told since it was last asked.
pub fn take(ui: &Ui) -> Option<Fit> {
    let id = id(ui);
    ui.data_mut(|d| d.remove_temp(id))
}
