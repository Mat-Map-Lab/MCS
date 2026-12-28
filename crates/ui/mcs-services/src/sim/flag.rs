//! The simulator's start position on the map (src/panels/sim/simStart.tsx): a flag, and "Set
//! simulator start here" on the right-click menu.

use egui::{self, Color32, Pos2, Shape, Stroke, pos2, vec2};
use mcs_ui::tr;

use super::options::SimOptions;
use mcs_pages::screen::Screen;

#[derive(Default)]
pub struct StartFlag {
    pub at: (f64, f64),
    pub shown: bool,
    /// Moved in the panel: the map may go there.
    moved: bool,
    /// Set on this map just now.
    set: Option<(f64, f64)>,
}

/// The app's `--mcs-accent`.
const DARK: Color32 = Color32::from_rgb(0x5f, 0xb0, 0xf0);
const LIGHT: Color32 = Color32::from_rgb(0x00, 0x52, 0x9b);

impl StartFlag {
    /// Before the map is drawn on `screen`.
    pub fn take(&mut self, o: &SimOptions, screen: Screen) {
        let at = (o.home_lat, o.home_lon);
        self.shown = o.flag_on.contains(&screen);
        // The first time it is only told where the flag is.
        self.moved |= self.shown && self.at != at && self.at != (0.0, 0.0);
        self.at = at;
    }

    /// After: what was changed on it.
    pub fn keep(&mut self, o: &mut SimOptions, screen: Screen) {
        if let Some((lat, lon)) = self.set.take() {
            o.set_start(lat, lon);
            self.at = (o.home_lat, o.home_lon);
            self.shown = true;
        }
        if self.shown {
            o.flag_on.insert(screen);
        } else {
            o.flag_on.remove(&screen);
        }
    }

    pub fn take_moved(&mut self) -> bool {
        std::mem::take(&mut self.moved)
    }

    /// Its item in the Flight Map's right-click menu.
    pub fn menu_item(&mut self, ui: &mut egui::Ui, lat: f64, lon: f64) {
        if mcs_platform::edition() == mcs_platform::Edition::Remote {
            return; // SIMULATE is on the PC
        }
        let hint = tr!("Start the simulated vehicle here (SIMULATE; a running simulator uses it the next time it starts)");
        if ui.button(tr!("Set simulator start here")).on_hover_text(hint).clicked() {
            self.set = Some((lat, lon));
            ui.close();
        }
    }

    /// A flag on a pole, its foot on a ring at `p`.
    pub fn paint(&self, painter: &egui::Painter, p: Pos2) {
        if !self.shown || !painter.clip_rect().expand(30.0).contains(p) {
            return;
        }
        let light = mcs_ui::theme::of(painter.ctx()).light;
        let color = if light { LIGHT } else { DARK };
        // From the app's 24 x 30 picture, its bottom middle on the point.
        let at = |x: f32, y: f32| pos2(p.x + x - 12.0, p.y + y - 30.0);
        let shadow = Color32::from_black_alpha(170);
        for (c, more) in [(shadow, 2.0), (color, 0.0)] {
            painter.add(egui::epaint::EllipseShape::stroke(at(12.0, 27.0), vec2(5.0, 2.0), Stroke::new(1.5 + more, c)));
            painter.line_segment([at(12.0, 27.0), at(12.0, 3.0)], Stroke::new(2.0 + more, c));
            // Swallowtailed, so in two convex halves.
            for half in [
                [at(12.0, 3.0), at(21.0, 3.0), at(18.0, 7.0), at(12.0, 7.0)],
                [at(12.0, 7.0), at(18.0, 7.0), at(21.0, 11.0), at(12.0, 11.0)],
            ] {
                painter.add(Shape::convex_polygon(half.to_vec(), c, Stroke::new(more, c)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_shows_where_the_start_was_set() {
        let mut o = SimOptions::default();
        let mut f = StartFlag::default();
        f.take(&o, Screen::Flight);
        assert!(!f.shown, "off on FLIGHT until used");
        f.set = Some((10.0, 20.0));
        f.keep(&mut o, Screen::Flight);
        assert_eq!((o.home_lat, o.home_lon, o.home_alt), (10.0, 20.0, None));
        f.take(&o, Screen::Flight);
        assert!(f.shown && !f.take_moved(), "set on this map: it stays where it is");
        o.set_start(11.0, 20.0);
        f.take(&o, Screen::Flight);
        assert!(f.take_moved() && !f.take_moved());
    }
}
