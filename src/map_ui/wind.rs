//! The autopilot's wind estimate as a small compass (src/panels/map/WindIndicator.tsx): the arrow
//! points where the air goes. Hidden until the vehicle reports wind.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Ui, vec2};
use mcs_ui::tr;
use mcs_vehicle::readouts::Quantity;
use mcs_vehicle::vehicle::VehicleState;

use super::geo::wrap180;
use crate::{theme, units};

const R: f32 = 38.0;
const SIZE: f32 = 84.0;
/// The arrow reaches the rim at this wind, m/s.
const FULL: f32 = 15.0;
const CALM: f32 = 0.3;
const BLUE: Color32 = Color32::from_rgb(0x5e, 0xc8, 0xff);

/// The arrow's angle, kept going the short way round.
#[derive(Default)]
pub struct Dial(Option<f32>);

impl Dial {
    /// `right_top`: its corner; `bearing`: what is up on the map, degrees.
    pub fn ui(&mut self, ui: &mut Ui, right_top: Pos2, v: Option<&VehicleState>, bearing: f32) {
        let Some((v, w)) = v.and_then(|v| Some((v, v.wind?))) else {
            self.0 = None;
            return;
        };
        let u = units::of(ui.ctx());
        let dark = |a| Color32::from_rgba_unmultiplied(18, 20, 23, a);
        let to = w.direction + 180.0;
        let angle = self.0.map_or(to, |was| was + wrap180(f64::from(to - was)) as f32);
        self.0 = Some(angle);
        let angle = ui.ctx().animate_value_with_time(ui.scope_id().with("wind"), angle, 0.6);

        let rect = Rect::from_min_size(right_top - vec2(SIZE, 0.0), vec2(SIZE, SIZE + 28.0));
        let c = rect.min + vec2(SIZE, SIZE) / 2.0;
        let p = ui.painter();
        p.circle(c, R, dark(199), Stroke::new(1.0, Color32::from_white_alpha(56)));
        let at = |deg: f32, r: f32| {
            let (s, co) = (deg - bearing).to_radians().sin_cos();
            c + vec2(s, -co) * r
        };
        for i in 0..24 {
            let card = i % 6 == 0;
            let long = if card {
                7.0
            } else if i % 2 == 0 {
                4.5
            } else {
                2.5
            };
            let deg = i as f32 * 15.0;
            let stroke = if card { (1.5, 153) } else { (1.0, 71) };
            p.line_segment(
                [at(deg, R - long), at(deg, R - 0.5)],
                Stroke::new(stroke.0, Color32::from_white_alpha(stroke.1)),
            );
        }
        p.text(at(0.0, R - 13.0), Align2::CENTER_CENTER, "N", theme::bold(9.0), Color32::from_white_alpha(191));
        let calm = w.speed < CALM;
        if calm {
            p.circle_filled(c, 3.0, BLUE.gamma_multiply(0.7));
        } else {
            // By the root, so light winds still show a clear arrow.
            let half = 6.0 + 22.0 * (w.speed / FULL).sqrt().min(1.0);
            let (ahead, side) = (at(angle, 1.0) - c, at(angle + 90.0, 1.0) - c);
            let place = |along: f32, across: f32| c + ahead * along + side * across;
            p.line_segment([place(-half, 0.0), place(half - 7.0, 0.0)], Stroke::new(2.5, BLUE));
            p.circle_filled(place(-half, 0.0), 2.2, BLUE);
            for s in [-1.0, 1.0] {
                let half_head = vec![place(half + 1.0, 0.0), place(half - 9.0, 5.5 * s), place(half - 6.5, 0.0)];
                p.add(Shape::convex_polygon(half_head, BLUE, Stroke::NONE));
            }
        }

        let from = w.direction.round().rem_euclid(360.0);
        let speed = |ms: f32| u.format(Quantity::Speed, ms.abs(), 1);
        let line = |text: String, font: FontId, color| p.layout_no_wrap(text, font, color);
        let first = line(
            if calm {
                tr!("wind indicator: no wind" => "Calm").into()
            } else {
                speed(w.speed)
            },
            theme::bold(13.0),
            Color32::WHITE,
        );
        let second = (!calm).then(|| {
            line(
                tr!("wind direction" => "from {direction}°", direction = format!("{:03.0}", from)),
                FontId::proportional(10.0),
                Color32::from_white_alpha(204),
            )
        });
        let wide = first.size().x.max(second.as_ref().map_or(0.0, |g| g.size().x));
        let high = first.size().y + second.as_ref().map_or(0.0, |g| g.size().y);
        let below = Rect::from_center_size(egui::pos2(c.x, c.y + SIZE / 2.0 - 6.0 + high / 2.0 + 2.0), vec2(wide + 16.0, high + 4.0));
        p.rect(below, 9.0, dark(217), Stroke::new(1.0, Color32::from_white_alpha(46)), egui::StrokeKind::Inside);
        let mut y = below.top() + 2.0;
        for g in [Some(first), second].into_iter().flatten() {
            let size = g.size();
            p.galley(egui::pos2(c.x - size.x / 2.0, y), g, Color32::WHITE);
            y += size.y;
        }

        let hint = || {
            let rel = (w.direction - v.heading).to_radians();
            let (head, cross) = (w.speed * rel.cos(), w.speed * rel.sin());
            let wind = tr!(
                "Wind from {direction}° at {windSpeed} (autopilot estimate)",
                direction = format!("{from:03.0}"),
                windSpeed = speed(w.speed)
            );
            let (along, across) = (speed(head), speed(cross));
            let parts = match (head >= 0.0, cross >= 0.0) {
                (true, true) => tr!("Headwind {along}, crosswind {across} from the right", along, across),
                (true, false) => tr!("Headwind {along}, crosswind {across} from the left", along, across),
                (false, true) => tr!("Tailwind {along}, crosswind {across} from the right", along, across),
                (false, false) => tr!("Tailwind {along}, crosswind {across} from the left", along, across),
            };
            let mut s = format!("{wind}\n{parts}");
            if w.speed_z.abs() >= 0.1 {
                let vertical = speed(w.speed_z);
                let vertical = if w.speed_z > 0.0 {
                    tr!("Vertical up {vertical}", vertical)
                } else {
                    tr!("Vertical down {vertical}", vertical)
                };
                s = format!("{s}\n{vertical}");
            }
            s
        };
        let r = ui.interact(rect.union(below), ui.scope_id().with("wind dial"), egui::Sense::hover());
        if r.hovered() {
            r.on_hover_text(hint());
        }
    }
}
