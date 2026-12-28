//! The right-click menu of the Log Graph and the Log Map, for the moment there: play from it,
//! bookmark it (src/logReview/BookmarkMenu.tsx). Where a track passes the spot more than once (a
//! loiter circle) each pass is offered; pointing at one shows it everywhere.

use egui::{Button, Ui};
use mcs_ui::tr;

use super::state::{Bookmark, Review, fmt_time};

#[derive(Default, Clone)]
pub struct MenuAt {
    /// The moments there; none: not on a track.
    pub passes: Vec<f64>,
    /// A bookmark was right-clicked: its moment is the one in `passes`.
    pub bookmark: Option<Bookmark>,
}

impl MenuAt {
    pub fn ui(&self, ui: &mut Ui, r: &mut Review) {
        match (self.bookmark, self.passes.as_slice()) {
            (Some(b), _) => {
                ui.weak(tr!("Bookmark {bookmarkN}, {bookmarkTime}", bookmarkN = b.n, bookmarkTime = fmt_time(b.time, 1)));
            }
            (None, [t]) => {
                ui.weak(fmt_time(*t, 1));
            }
            _ => {}
        }
        let hint = tr!("Play the log from this moment: every panel shows the recorded flight. Not while a vehicle is connected.");
        if let Some(t) = self.item(ui, r, tr!("Play from here"), hint) {
            r.play_here(t);
        }
        if let Some(b) = self.bookmark {
            if ui.button(tr!("Remove bookmark {bookmarkN}", bookmarkN = b.n)).clicked()
                && let Some(path) = r.path().map(str::to_string)
            {
                r.remove_bookmark(&path, b.n);
            }
            return;
        }
        let hint = tr!("Bookmark this moment, to play from it later (kept while this log is open or playing)");
        if let Some(t) = self.item(ui, r, tr!("Add bookmark here"), hint) {
            r.bookmark_here(t);
        }
    }

    /// The moment it was clicked for.
    fn item(&self, ui: &mut Ui, r: &mut Review, label: &str, hint: &str) -> Option<f64> {
        match self.passes.as_slice() {
            [] => {
                let b = ui.add_enabled(false, Button::new(label));
                b.on_disabled_hover_text(tr!("Right-click a track or a message dot: its moment"));
                None
            }
            [t] => ui.button(label).on_hover_text(hint).clicked().then_some(*t),
            all => ui.menu_button(label, |ui| passes(ui, r, all)).inner.flatten(),
        }
    }
}

/// A button for each pass; the moment clicked.
pub fn passes(ui: &mut Ui, r: &mut Review, all: &[f64]) -> Option<f64> {
    let mut chosen = None;
    for t in all {
        let b = ui.button(fmt_time(*t, 1));
        if b.hovered() {
            r.point_at(*t);
        }
        if b.clicked() {
            chosen = Some(*t);
        }
    }
    chosen
}
