//! Drawing in a HUD element's own box.

use eframe::egui::emath::Rot2;
use eframe::egui::epaint::TextShape;
use eframe::egui::{Align, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, vec2};

use crate::theme;

pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Draws in a box of its own, turned about its origin.
pub struct Pen<'a> {
    pub p: &'a Painter,
    pub at: Pos2,
    pub turn: Rot2,
}

impl Pen<'_> {
    pub fn to(&self, x: f32, y: f32) -> Pos2 {
        self.at + self.turn * vec2(x, y)
    }

    pub fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points = points.iter().map(|(x, y)| self.to(*x, *y)).collect();
        self.p.add(Shape::line(points, Stroke::new(width, color)));
    }

    /// Boxes are never turned.
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        self.p.rect_filled(Rect::from_min_size(self.at + vec2(x, y), vec2(w, h)), 0.0, color);
    }

    pub fn frame(&self, x: f32, y: f32, w: f32, h: f32, width: f32, color: Color32) {
        let r = Rect::from_min_size(self.at + vec2(x, y), vec2(w, h));
        self.p.rect_stroke(r, 0.0, Stroke::new(width, color), StrokeKind::Middle);
    }

    pub fn shape(&self, points: &[(f32, f32)], fill: Color32, line: Stroke) {
        let points = points.iter().map(|(x, y)| self.to(*x, *y)).collect();
        self.p.add(Shape::convex_polygon(points, fill, line));
    }

    pub fn plain(&self, s: &str, x: f32, y: f32, align: Align, font: FontId, color: Color32) {
        self.write(s, x, y, align, font, color, false);
    }

    /// With a dark edge, so it reads on sky and ground.
    pub fn text(&self, s: &str, x: f32, y: f32, align: Align, font: FontId, color: Color32) {
        self.write(s, x, y, align, font, color, true);
    }

    #[expect(clippy::too_many_arguments, reason = "a text and how it looks")]
    fn write(&self, s: &str, x: f32, y: f32, align: Align, font: FontId, color: Color32, edge: bool) {
        let g = self.p.layout_no_wrap(s.to_owned(), font, Color32::PLACEHOLDER);
        let left = g.size().x * align.to_factor();
        let at = self.to(x, y) - self.turn * vec2(left, g.size().y / 2.0);
        let draw = |by: Vec2, color| {
            let mut t = TextShape::new(at + by, g.clone(), color);
            t.angle = self.turn.angle();
            self.p.add(t);
        };
        if edge {
            let dark = Color32::from_black_alpha(120);
            for (dx, dy) in [
                (1.2, 0.0),
                (-1.2, 0.0),
                (0.0, 1.2),
                (0.0, -1.2),
                (0.9, 0.9),
                (-0.9, 0.9),
                (0.9, -0.9),
                (-0.9, -0.9),
            ] {
                draw(vec2(dx, dy), dark);
            }
        }
        draw(Vec2::ZERO, color);
    }
}

/// `k`: how large the element is.
pub fn px(k: f32, px: f32) -> f32 {
    (px * k).round().max(7.0)
}

pub fn font(k: f32, size: f32) -> FontId {
    theme::semibold(px(k, size))
}

pub fn bold(k: f32, size: f32) -> FontId {
    theme::bold(px(k, size))
}
