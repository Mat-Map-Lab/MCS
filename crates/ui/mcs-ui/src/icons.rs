//! The app's own icons (src/panels/map/MapControls.tsx, vehicleIcon.ts) drawn from their SVG paths:
//! for every panel, not only the map. Symbols the app writes as text (✕ ⚙ 🔒 ▸) are text here too:
//! the fonts in theme.rs have them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

use crate::theme;

/// One piece of an icon, in the units of its picture (18 wide for the map's buttons).
pub enum Part {
    /// An SVG path, drawn as a line this wide.
    Line(&'static str, f32),
    /// Dashes and gaps this long.
    Dashed(&'static str, f32, f32),
    /// Filled.
    Fill(&'static str),
    Circle(f32, f32, f32),
    Dot(f32, f32, f32),
    /// Heavy letters: center, height.
    Text(&'static str, f32, f32, f32),
}
use Part::{Circle, Dashed, Dot, Fill, Line, Text};

pub type Icon = &'static [Part];
const W: f32 = 1.6;

/// Vehicles seen from above, in 32 × 32.
pub const PLANE: &str = "M16 2 L18 12 L30 18 L30 20 L18 17 L17.5 25 L21 28 L21 30 L16 28.5 L11 30 L11 28 L14.5 25 L14 17 L2 20 L2 18 L14 12 Z";
pub const ARROW: &str = "M16 2 L27 29 L16 23 L5 29 Z";

pub const PLUS: Icon = &[Line("M4 9h10M9 4v10", 1.8)];
pub const MINUS: Icon = &[Line("M4 9h10", 1.8)];
pub const CROP: Icon = &[Line("M4.5 1.5v10.5a1.5 1.5 0 0 0 1.5 1.5h10.5M1.5 4.5h10.5a1.5 1.5 0 0 1 1.5 1.5v10.5", 1.5)];
pub const LAYERS: Icon = &[
    Line("M9 2.5 16 6.5 9 10.5 2 6.5Z", W),
    Line("M2 9.5 9 13.5 16 9.5", W),
    Line("M2 12.5 9 16.5 16 12.5", W),
];
pub const FOLLOW: Icon = &[Line("M15.5 2.5 2.5 8l6 1.5 1.5 6Z", W)];
pub const CENTER: Icon = &[Circle(9.0, 9.0, 5.0), Dot(9.0, 9.0, 1.2), Line("M9 1.5v2.5M9 14v2.5M1.5 9H4M14 9h2.5", W)];
pub const FIT: Icon = &[Line("M2.5 6.5v-4h4M11.5 2.5h4v4M15.5 11.5v4h-4M6.5 15.5h-4v-4", W)];
pub const ORBIT: Icon = &[Dot(9.0, 9.0, 1.6), Line("M15.2 7.5A6.5 6.5 0 1 0 14 13", W), Line("m15.6 4.3-.4 3.2-3.1-.6", W)];
pub const CHASE: Icon = &[Line("M1.5 10 9 7.5l7.5 2.5M9 4.5v8M6.5 13.5h5", W)];
pub const COCKPIT: Icon = &[Line("M1.5 9s2.8-5 7.5-5 7.5 5 7.5 5-2.8 5-7.5 5-7.5-5-7.5-5Z", W), Circle(9.0, 9.0, 2.2)];
pub const THREE_D: Icon = &[
    Line("M.8 4h13.4v13.2H.8ZM.8 4 3.6 1.2h13.6v13.2l-3 2.8M14.2 4l3-2.8", 1.1),
    Text("3D", 7.5, 10.6, 9.4),
];
/// Bookmark a moment of the flight log.
/// The waypoint table's padlocks (WaypointTablePanel.tsx, from 10 × 12 to this grid).
pub const LOCKED: Icon = &[Line("M6 8V6a3 3 0 0 1 6 0V8", 1.7), Fill("M4.2 8h9.6v7.8h-9.6Z")];
pub const UNLOCKED: Icon = &[Line("M6 8V6a3 3 0 0 1 6 0", 1.7), Fill("M4.2 8h9.6v7.8h-9.6Z")];
pub const HOME: Icon = &[Line("M2.5 8.5 9 3l6.5 5.5M4.5 7v8h9V7", W), Line("M7.5 15v-4h3v4", W)];
pub const WAYPOINT: Icon = &[Line("M9 16.5s5-4.6 5-8.5a5 5 0 0 0-10 0c0 3.9 5 8.5 5 8.5Z", W), Line("M9 5.5v5M6.5 8h5", W)];
pub const BOOKMARK: Icon = &[Line("M4.5 2.5h9v13.5L9 12.5l-4.5 3.5Z", W), Line("M9 5v5M6.5 7.5h5", W)];
pub const RALLY: Icon = &[Line("M4 16.5v-14M4 3h9l-2 3 2 3H4", W)];
pub const ANTENNA: Icon = &[
    Line("M9 8.5v8M6 16.5h6M9 8.5 6.5 16.5M9 8.5l2.5 8", W),
    Line("M6.5 6a3.5 3.5 0 0 1 5 0M4.5 4a6.4 6.4 0 0 1 9 0", W),
];
pub const RUNWAY: Icon = &[Line("M7 2.5h4l1.5 9h-7Z", W), Line("M9 4.5v1.5M9 8v1.5M9 13v1M9 15.5v1", 1.2)];
pub const SURVEY: Icon = &[Line("M3 5.5 10 2.5l5.5 5-2 8h-9Z", W), Line("M5 5v10M8 4v11.5M11 4.5v11M14 8v5", 1.0)];
pub const SURVEY_CIRCLE: Icon = &[Circle(9.0, 9.0, 6.5), Line("M5.5 3.8v10.4M9 2.5v13M12.5 3.8v10.4", 1.0)];
pub const SURVEY_LINE: Icon = &[
    Line("M2.5 13.5 7 8l4 2 4.5-6", W),
    Line("M2 9.8 6 4.8l4.2 2L13 2.8M4.8 15.5l3-4L12 13.6l4-5.6", 1.0),
];
pub const POLYGON: Icon = &[Line("M3 6 9 2.5 15.5 6l-1.5 8.5h-9Z", W)];
pub const POLYGON_OUT: Icon = &[Line("M3 6 9 2.5 15.5 6l-1.5 8.5h-9Z", W), Line("m5 13 9-8.5", W)];
pub const CIRCLE: Icon = &[Circle(9.0, 9.0, 6.5)];
pub const CIRCLE_OUT: Icon = &[Circle(9.0, 9.0, 6.5), Line("m4.4 13.6 9.2-9.2", W)];
pub const RETURN: Icon = &[
    Line("M9 16.5s5-4.6 5-8.5a5 5 0 0 0-10 0c0 3.9 5 8.5 5 8.5Z", W),
    Line("M7.5 11V5h2a1.6 1.6 0 0 1 0 3.2h-2M9.5 8.2l1.5 2.8", 1.3),
];
pub const OVERLAY: Icon = &[Line("m2.5 13 4-7 4 5.5 5-8", W)];
/// Drawn into an overlay: with their corners.
pub const DRAW_POLYGON: Icon = &[
    Line("M3.5 6 9.5 3 15 7l-2 7.5H5Z", W),
    Dot(3.5, 6.0, 2.0),
    Dot(9.5, 3.0, 2.0),
    Dot(15.0, 7.0, 2.0),
    Dot(13.0, 14.5, 2.0),
    Dot(5.0, 14.5, 2.0),
];
pub const DRAW_LINE: Icon = &[
    Line("M3 14 7 6l4 5.5L15 4", W),
    Dot(3.0, 14.0, 2.0),
    Dot(7.0, 6.0, 2.0),
    Dot(11.0, 11.5, 2.0),
    Dot(15.0, 4.0, 2.0),
];
pub const DRAW_POINT: Icon = &[Circle(9.0, 9.0, 5.5), Dot(9.0, 9.0, 2.2)];
pub const BOX: Icon = &[Dashed("M2.5 3.5h13v11h-13Z", 2.5, 2.0)];
pub const LASSO: Icon = &[
    Dashed("M3 7a6.5 4.5 0 1 0 13 0a6.5 4.5 0 1 0-13 0", 2.5, 2.0),
    Line("M5 10.5c-1 1.5-.5 3 1 3.5s1.5 2 .5 2.5", W),
];
pub const CLEAR: Icon = &[Line("m7 15.5-4-4 8-8 5 5-6.5 7Z", W), Line("M7.5 7.5 12 12M7 15.5h8.5", W)];
pub const HUD: Icon = &[
    Line(
        "M3 3h12a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-12a1.5 1.5 0 0 1-1.5-1.5v-9a1.5 1.5 0 0 1 1.5-1.5Z",
        W,
    ),
    Line("M1.5 10.5 16.5 7.5M6 9h2l1 1 1-1h2", W),
];

/// MapLibre's compass needle: the north half, and the fainter south one (29 wide).
const NORTH: &str = "M14.5 6.5 18 14.5h-7Z";
const SOUTH: &str = "M11 14.5h7l-3.5 8Z";

/// Draw a picture `size` units wide in `rect`.
pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let k = rect.width() / 18.0;
    let at = |q: Pos2| rect.min + q.to_vec2() * k;
    for part in icon {
        match part {
            Line(d, w) => {
                for l in path(d).iter() {
                    line(p, l.points.iter().map(|q| at(*q)).collect(), l.closed, Stroke::new(w * k, color));
                }
            }
            Dashed(d, dash, gap) => {
                for l in path(d).iter() {
                    let mut points: Vec<Pos2> = l.points.iter().map(|q| at(*q)).collect();
                    if l.closed {
                        points.extend(points.first().copied());
                    }
                    p.extend(Shape::dashed_line(&points, Stroke::new(W * k, color), dash * k, gap * k));
                }
            }
            Fill(d) => {
                for l in path(d).iter() {
                    p.add(filled(l, at, color));
                }
            }
            Circle(x, y, r) => {
                p.circle_stroke(at(pos2(*x, *y)), r * k, Stroke::new(W * k, color));
            }
            Dot(x, y, r) => {
                p.circle_filled(at(pos2(*x, *y)), r * k, color);
            }
            Text(s, x, y, h) => {
                p.text(at(pos2(*x, *y)), egui::Align2::CENTER_CENTER, s, theme::bold(h * k), color);
            }
        }
    }
}

/// The compass, turned so its north end points north on a map seen along `bearing` (degrees).
pub fn compass(p: &Painter, rect: Rect, bearing: f32, color: Color32) {
    let k = rect.width() / 29.0;
    let turn = egui::emath::Rot2::from_angle(-bearing.to_radians());
    let at = |q: Pos2| rect.center() + turn * ((q - pos2(14.5, 14.5)) * k);
    for (d, c) in [(NORTH, color), (SOUTH, color.gamma_multiply(0.45))] {
        for l in path(d).iter() {
            p.add(filled(l, at, c));
        }
    }
}

fn line(p: &Painter, points: Vec<Pos2>, closed: bool, stroke: Stroke) {
    // Round ends, as the icons have them.
    if !closed && let (Some(a), Some(b)) = (points.first(), points.last()) {
        p.circle_filled(*a, stroke.width / 2.0, stroke.color);
        p.circle_filled(*b, stroke.width / 2.0, stroke.color);
    }
    p.add(if closed {
        Shape::closed_line(points, stroke)
    } else {
        Shape::line(points, stroke)
    });
}

/// A path flattened to points, with the triangles that fill it.
pub struct Outline {
    pub points: Vec<Pos2>,
    pub closed: bool,
    triangles: Vec<[u32; 3]>,
}

/// The inside of an outline, whatever its shape.
pub fn filled(o: &Outline, at: impl Fn(Pos2) -> Pos2, color: Color32) -> Shape {
    let mut m = egui::Mesh::default();
    for q in &o.points {
        m.colored_vertex(at(*q), color);
    }
    for [a, b, c] in &o.triangles {
        m.add_triangle(*a, *b, *c);
    }
    // The mesh has hard edges: a thin line of its color softens them.
    Shape::Vec(vec![
        m.into(),
        Shape::closed_line(o.points.iter().map(|q| at(*q)).collect(), Stroke::new(0.7, color)),
    ])
}

thread_local! {
    static PATHS: RefCell<HashMap<usize, Rc<Vec<Outline>>>> = RefCell::default();
}

/// An SVG path's lines, worked out once.
pub fn path(d: &'static str) -> Rc<Vec<Outline>> {
    PATHS.with(|c| c.borrow_mut().entry(d.as_ptr() as usize).or_insert_with(|| Rc::new(parse(d))).clone())
}

/// Numbers may run into each other: "-.4", "1.5.5".
fn number(s: &mut &str) -> Option<f32> {
    *s = s.trim_start_matches([' ', ',']);
    let (mut end, mut dot) = (0, false);
    for (i, c) in s.char_indices() {
        match c {
            '-' if i == 0 => {}
            '.' if !dot => dot = true,
            '0'..='9' => {}
            _ => break,
        }
        end = i + 1;
    }
    let (n, tail) = s.split_at_checked(end)?;
    let n = n.parse().ok()?;
    *s = tail;
    Some(n)
}

fn parse(d: &str) -> Vec<Outline> {
    let mut out = Vec::new();
    let mut now: Vec<Pos2> = Vec::new();
    let mut rest = d;
    let (mut at, mut start) = (Pos2::ZERO, Pos2::ZERO);
    let mut last_control = None;
    let mut command = 'M';
    let finish = |now: &mut Vec<Pos2>, closed: bool, out: &mut Vec<Outline>| {
        if now.len() > 1 {
            let points = std::mem::take(now);
            let triangles = if closed { triangulate(&points) } else { Vec::new() };
            out.push(Outline { points, closed, triangles });
        }
        now.clear();
    };
    loop {
        rest = rest.trim_start_matches([' ', ',']);
        let mut chars = rest.chars();
        let Some(c) = chars.next() else { break };
        if c.is_ascii_alphabetic() {
            command = c;
            rest = chars.as_str();
        }
        if command.eq_ignore_ascii_case(&'z') {
            finish(&mut now, true, &mut out);
            at = start;
            now.push(at);
            continue;
        }
        let base = if command.is_ascii_lowercase() { at.to_vec2() } else { Vec2::ZERO };
        let mut n = || number(&mut rest);
        let mut control = None;
        let ok = (|| {
            match command.to_ascii_lowercase() {
                'm' => {
                    let to = base.to_pos2() + vec2(n()?, n()?);
                    finish(&mut now, false, &mut out);
                    (at, start) = (to, to);
                    now.push(at);
                    // More pairs are lines.
                    command = if command == 'm' { 'l' } else { 'L' };
                }
                'l' => {
                    at = base.to_pos2() + vec2(n()?, n()?);
                    now.push(at);
                }
                'h' => {
                    at.x = base.x + n()?;
                    now.push(at);
                }
                'v' => {
                    at.y = base.y + n()?;
                    now.push(at);
                }
                k @ ('c' | 's') => {
                    let mut p = || Some(base.to_pos2() + vec2(n()?, n()?));
                    let c1 = if k == 'c' { p()? } else { last_control.map_or(at, |l: Pos2| at + (at - l)) };
                    let (c2, to) = (p()?, p()?);
                    for i in 1..=10 {
                        let t = i as f32 / 10.0;
                        let u = 1.0 - t;
                        let v = at.to_vec2() * u * u * u + c1.to_vec2() * 3.0 * u * u * t + c2.to_vec2() * 3.0 * u * t * t + to.to_vec2() * t * t * t;
                        now.push(v.to_pos2());
                    }
                    control = Some(c2);
                    at = to;
                }
                'a' => {
                    let r = vec2(n()?, n()?);
                    let (_, large, sweep) = (n()?, n()?, n()?);
                    let to = base.to_pos2() + vec2(n()?, n()?);
                    arc(&mut now, at, to, r, large != 0.0, sweep != 0.0);
                    at = to;
                }
                _ => return None,
            }
            Some(())
        })();
        if ok.is_none() {
            break;
        }
        last_control = control;
    }
    finish(&mut now, false, &mut out);
    out
}

/// An SVG arc between two points of an upright ellipse (the spec's F.6.5).
fn arc(out: &mut Vec<Pos2>, a: Pos2, b: Pos2, mut r: Vec2, large: bool, sweep: bool) {
    let h = (a - b) / 2.0;
    let fit = (h.x / r.x).powi(2) + (h.y / r.y).powi(2);
    if fit > 1.0 {
        r *= fit.sqrt();
    }
    let k = (1.0 / ((h.x / r.x).powi(2) + (h.y / r.y).powi(2)).max(1e-9) - 1.0).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let c = vec2(k * r.x * h.y / r.y, -k * r.y * h.x / r.x);
    let center = a + (b - a) / 2.0 + c;
    let angle = |p: Pos2| ((p.y - center.y) / r.y).atan2((p.x - center.x) / r.x);
    let (from, mut by) = (angle(a), angle(b) - angle(a));
    let turn = std::f32::consts::TAU;
    if sweep && by <= 0.0 {
        by += turn;
    } else if !sweep && by >= 0.0 {
        by -= turn;
    }
    let steps = (by.abs() / 0.3).ceil().max(2.0) as usize;
    out.extend((1..=steps).map(|i| {
        let t = from + by * i as f32 / steps as f32;
        center + vec2(r.x * t.cos(), r.y * t.sin())
    }));
}

/// Cut a simple polygon into triangles, an ear at a time.
fn triangulate(points: &[Pos2]) -> Vec<[u32; 3]> {
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let next = points.iter().cycle().skip(1);
    let area: f32 = points.iter().zip(next).map(|(p, q)| p.x * q.y - q.x * p.y).sum();
    let side = area.signum();
    let mut left: Vec<(u32, Pos2)> = (0..).zip(points.iter().copied()).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let (before, after) = (left.iter().cycle().skip(left.len() - 1), left.iter().cycle().skip(1));
        let mut corners = before.zip(&left).zip(after).map(|((a, b), c)| [*a, *b, *c]).enumerate();
        let ear = corners.find(|(_, [(a, pa), (b, pb), (c, pc)])| {
            let (pa, pb, pc) = (*pa, *pb, *pc);
            cross(pa, pb, pc) * side > 0.0
                && left.iter().filter(|(i, _)| ![a, b, c].contains(&i)).all(|&(_, p)| {
                    let inside = cross(pa, pb, p) * side >= 0.0 && cross(pb, pc, p) * side >= 0.0 && cross(pc, pa, p) * side >= 0.0;
                    !inside || p == pa || p == pb || p == pc
                })
        });
        // None on a broken outline: any corner, so it ends.
        let i = ear.map_or(0, |(i, _)| i);
        out.extend(ear.map(|(_, corner)| corner.map(|(at, _)| at)));
        left.remove(i);
    }
    if let [(a, _), (b, _), (c, _)] = left[..] {
        out.push([a, b, c]);
    }
    out
}

/// A button in one of the columns: it looks like the panel it is on until pointed at or on.
pub fn plate(ui: &mut Ui, size: egui::Vec2, on: bool, hint: &str) -> (Rect, Response, Color32) {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let t = theme::of(ui.ctx());
    let back = if on {
        t.accent_dim
    } else if r.hovered() {
        t.button_hover()
    } else {
        t.bg_panel.gamma_multiply(0.92)
    };
    let edge = if on { t.accent } else { t.border };
    // Not faded when it is off: what is on the map there (a tag, the HUD) would show through.
    let mut p = ui.painter().clone();
    p.set_opacity(1.0);
    p.rect(rect, CornerRadius::same(4), back, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let color = if !ui.is_enabled() { t.text_muted.gamma_multiply(0.5) } else { t.text };
    (rect, r.on_hover_text(hint).on_disabled_hover_text(hint), color)
}

/// How large the view's buttons are here.
pub fn side(ui: &Ui) -> f32 {
    ui.spacing().interact_size.y
}

/// A picture alone, as wide as high.
pub fn view(ui: &mut Ui, icon: Icon, name: &str, on: bool, hint: &str) -> bool {
    let (r, response, color) = plate(ui, Vec2::splat(side(ui)), on, hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    paint(ui.painter(), r.shrink(r.width() * 0.19), icon, color);
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_svg_paths() {
        let p = parse("m15.6 4.3-.4 3.2-3.1-.6");
        assert_eq!(p.len(), 1);
        assert!((p[0].points[2] - pos2(12.1, 6.9)).length() < 1e-4, "{:?}", p[0].points);
        // A closed path, then on from its start.
        let p = parse("M1 1h2v2ZM5 5v1");
        assert!(p.len() == 2 && p[0].closed && p[0].triangles.len() == 1 && !p[1].closed);
        // A whole circle of two arcs.
        let p = parse("M3 7a6.5 4.5 0 1 0 13 0a6.5 4.5 0 1 0-13 0");
        let x = p[0].points.iter().map(|q| q.x);
        assert!((x.clone().fold(f32::MAX, f32::min) - 3.0).abs() < 0.05 && (x.fold(f32::MIN, f32::max) - 16.0).abs() < 0.05);
    }

    /// The triangles cover the plane's outline exactly: their areas add up to its area.
    #[test]
    fn fills_a_shape_with_corners_pointing_in() {
        for d in [PLANE, ARROW] {
            let o = &parse(d)[0];
            let p = &o.points;
            let whole: f32 = (0..p.len())
                .map(|i| p[i].to_vec2().rot90().dot(p[(i + 1) % p.len()].to_vec2()))
                .sum::<f32>()
                .abs();
            let parts: f32 = o
                .triangles
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| p[i as usize]);
                    (b - a).rot90().dot(c - a).abs()
                })
                .sum();
            assert!((whole - parts).abs() < 0.01, "{d}: {whole} {parts}");
        }
    }
}
