//! Measure distance (src/panels/map/measure.ts): a line of points, each leg's length and bearing,
//! and the total. A click adds a point; double-click or Enter ends it, Esc removes it.

use eframe::egui::{self, Color32, Painter, Pos2, Shape, Stroke, Ui, vec2};
use mcs_ui::tr;
use mcs_vehicle::readouts::Quantity;

use super::geo;
use crate::map_edit::toward;
use crate::units::{self, Units};

#[derive(Default)]
pub struct Measure {
    points: Vec<(f64, f64)>,
    cursor: Option<(f64, f64)>,
    pub measuring: bool,
}

/// In the chosen unit; meters become km from 1 km: two figures, but whole km are never rounded.
pub fn distance_text(m: f64, u: &Units) -> String {
    if u.label(Quantity::Dist) != "m" || m.abs() < 999.5 {
        return u.format(Quantity::Dist, m, 0);
    }
    let km = m / 1000.0;
    if km >= 9.95 {
        format!("{km:.0} km")
    } else {
        format!("{} km", units::trimmed(km, 1))
    }
}

impl Measure {
    pub fn start(&mut self, lat: f64, lon: f64) {
        *self = Self {
            points: vec![(lat, lon)],
            cursor: None,
            measuring: true,
        };
    }

    /// Stop; the line stays on the map.
    pub fn finish(&mut self) {
        self.cursor = None;
        self.measuring = false;
        if self.points.len() < 2 {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The mouse and the keys while measuring. True: the click was for this.
    pub fn input(&mut self, ui: &Ui, r: &egui::Response, at: impl Fn(Pos2) -> Option<(f64, f64)>) -> bool {
        if !self.measuring {
            return false;
        }
        if let Some(p) = r.hover_pos() {
            self.cursor = at(p);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let typing = ui.ctx().egui_wants_keyboard_input();
        if !typing && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.clear();
        } else if r.double_clicked() || (!typing && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            self.finish();
        } else if r.clicked()
            && let Some(p) = r.interact_pointer_pos().and_then(&at)
        {
            self.points.push(p);
        }
        true
    }

    /// Its entries in the map's right-click menu.
    pub fn menu(&mut self, ui: &mut Ui, (lat, lon): (f64, f64)) {
        let mut item = |text: &str, hint: &str| {
            let r = ui.button(text);
            let r = if hint.is_empty() { r } else { r.on_hover_text(hint) };
            r.clicked()
        };
        if self.measuring {
            if item(
                tr!("Finish measuring"),
                tr!("Stop measuring and keep the line on the map (or double-click / Enter)"),
            ) {
                self.finish();
            }
            if item(tr!("Cancel measuring"), tr!("Remove the measurement (Esc)")) {
                self.clear();
            }
            return;
        }
        if item(
            tr!("Measure distance from here"),
            tr!("Click to add points; double-click or Enter to finish, Esc to cancel"),
        ) {
            self.start(lat, lon);
        } else if !self.points.is_empty() && item(tr!("Clear measurement"), "") {
            self.clear();
        }
    }

    /// `turn`: how wide the world is on a flat map, where it repeats.
    pub fn paint(&self, p: &Painter, turn: Option<f32>, at: impl Fn(f64, f64) -> Option<Pos2>) {
        if self.points.is_empty() {
            return;
        }
        let u = units::of(p.ctx());
        let points: Vec<_> = self.points.iter().copied().chain(self.cursor).collect();
        let place = |q: (f64, f64)| at(q.0, q.1);
        let seen = p.clip_rect().expand(10.0);
        let mut line: Vec<Vec<Pos2>> = vec![points.first().and_then(|q| place(*q)).into_iter().collect()];
        for &[a, b] in points.array_windows() {
            for q in geo::great_circle(a, b) {
                let last = line.last().and_then(|l| l.last().copied());
                match place(q) {
                    // Over the edge of this copy of the world, and on from the other one.
                    Some(q) if last.is_some_and(|l| toward(turn, q, l) != q) => {
                        let l = last.unwrap_or(q);
                        if let Some(line) = line.last_mut() {
                            line.push(toward(turn, q, l));
                        }
                        line.push(vec![toward(turn, l, q), q]);
                        None
                    }
                    // The other end of a world map: not joined across it.
                    Some(q) if last.is_none_or(|l| l.distance(q) < 20_000.0) => line.last_mut().map(|l| l.push(q)),
                    Some(q) => {
                        line.push(vec![q]);
                        None
                    }
                    None => {
                        line.push(Vec::new());
                        None
                    }
                };
            }
        }
        for &[a, b] in line.iter().flat_map(|l| l.array_windows()) {
            if let Some((a, b)) = clip(a, b, seen) {
                p.line_segment([a, b], Stroke::new(4.0, Color32::from_black_alpha(128)));
                p.extend(Shape::dashed_line(&[a, b], Stroke::new(2.0, Color32::WHITE), 4.0, 3.0));
            }
        }
        for q in points.iter().filter_map(|q| place(*q)).filter(|q| seen.contains(*q)) {
            p.circle(q, 4.0, Color32::WHITE, Stroke::new(1.5, Color32::BLACK));
        }
        let mut total = 0.0;
        let leg = |a, b| {
            format!(
                "{} · {:03.0}°",
                distance_text(geo::distance_m(a, b), &u),
                geo::bearing_deg(a, b).round() % 360.0
            )
        };
        for &[a, b] in points.array_windows() {
            total += geo::distance_m(a, b);
            if points.len() > 2
                && let Some(m) = place(geo::between(a, b, 0.5))
            {
                label(p, m, &leg(a, b), false);
            }
        }
        if let [.., a, b] = points[..]
            && let Some(end) = place(b)
        {
            let text = if points.len() > 2 {
                tr!("measured distance: the whole line" => "Total {distance}", distance = distance_text(total, &u))
            } else {
                leg(a, b)
            };
            label(p, end, &text, true);
        }
    }
}

/// The part of a segment inside a rectangle (dashes are only made where they are seen).
fn clip(a: Pos2, b: Pos2, r: egui::Rect) -> Option<(Pos2, Pos2)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (from, by, lo, hi) in [(a.x, d.x, r.min.x, r.max.x), (a.y, d.y, r.min.y, r.max.y)] {
        if by.abs() < 1e-6 {
            if from < lo || from > hi {
                return None;
            }
            continue;
        }
        let (p, q) = ((lo - from) / by, (hi - from) / by);
        t0 = t0.max(p.min(q));
        t1 = t1.min(p.max(q));
    }
    (t0 < t1).then(|| (a + d * t0, a + d * t1))
}

fn label(p: &Painter, at: Pos2, text: &str, total: bool) {
    let g = p.layout_no_wrap(text.into(), crate::theme::semibold(if total { 12.0 } else { 11.0 }), Color32::WHITE);
    let size = g.size() + vec2(12.0, 2.0);
    let r = egui::Rect::from_min_size(at - vec2(size.x / 2.0, size.y + 6.0), size);
    let (fill, edge) = if total {
        (Color32::from_rgba_unmultiplied(20, 20, 20, 230), Color32::WHITE)
    } else {
        (Color32::from_black_alpha(191), Color32::from_white_alpha(153))
    };
    p.rect(r, 3.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    p.galley(r.min + vec2(6.0, 1.0), g, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_read_as_in_the_app() {
        let u = units::METRIC;
        let t = |m| distance_text(m, &u);
        assert_eq!(
            [t(523.4), t(999.6), t(1234.0), t(9960.0), t(287_400.0)],
            ["523 m", "1 km", "1.2 km", "10 km", "287 km"]
        );
        let u = u.with(Quantity::Dist, "nm");
        assert_eq!(distance_text(1852.0, &u), "1.00 nm");
    }

    #[test]
    fn only_the_part_in_view() {
        let r = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(10.0, 10.0));
        assert_eq!(
            clip(Pos2::new(-5.0, 5.0), Pos2::new(15.0, 5.0), r),
            Some((Pos2::new(0.0, 5.0), Pos2::new(10.0, 5.0)))
        );
        assert_eq!(clip(Pos2::new(-5.0, -5.0), Pos2::new(15.0, -5.0), r), None);
    }
}
