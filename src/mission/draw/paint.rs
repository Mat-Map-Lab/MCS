//! What of the plan egui paints over (or under) the map's lines, in every frame: areas, chevrons,
//! labels, marks and tags. Only what is on the screen; the sizes and colors are the app's
//! (styles.css).

use mcs_ui::tr;
use std::collections::HashSet;

use eframe::egui::{self, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::lists::Emphasis;
use super::shapes::{At, on_globe};
use super::{EXCLUSION, INCLUSION, JUMP, PlanLayer, rgb};
use crate::map_ui::icons;
use crate::plan::Uid;
use crate::theme;
use crate::units::{self, Quantity};

/// Where a world point at an altitude (m MSL) is on the screen; None: behind the 3D camera, or the globe.
pub type Project<'a> = &'a dyn Fn([f64; 2], f64) -> Option<Pos2>;

pub(super) const DARK: Color32 = rgb(0x1d1f22);
/// Antenna LOS's color for no line of sight.
const BLOCKED: Color32 = rgb(0xd42a2a);
const RALLY: Color32 = rgb(0xc084fc);

pub struct Fill {
    pub corners: Vec<At>,
    /// By their corners.
    pub triangles: Vec<[u32; 3]>,
    pub color: Color32,
}

/// A point of a map overlay.
pub struct Dot {
    pub at: At,
    pub color: Color32,
    pub title: String,
}

pub struct Label {
    pub at: At,
    /// The line's middle, its arrowhead and a point just past it; None: a line without length.
    pub arrow: Option<[At; 3]>,
    pub text: String,
    pub title: String,
}

/// A circle flown round.
pub struct Loiter {
    pub at: At,
    /// World units.
    pub radius: f64,
    /// Where on it it is flown from (radians from north), and how far round (+ clockwise).
    pub from: f64,
    pub sweep: f64,
}

pub struct Mark {
    pub at: At,
    pub danger: bool,
    /// At a waypoint: on its corner.
    pub badge: bool,
    pub uid: Uid,
    pub title: String,
}

/// A loiter tighter than the aircraft turns; or how far a leg gets from the mission's line.
pub struct Tight {
    pub at: At,
    pub text: String,
    pub title: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PinKind {
    /// Of an inclusion (true) or exclusion.
    Corner(bool),
    Center(bool),
    Radius(bool),
    Return,
    Rally,
    /// Its color; whether it is checked.
    Station(Color32, bool),
    SurveyCorner,
    SurveyCenter,
    SurveyRadius,
    RunwayEnd,
    /// The threshold of a runway being drawn.
    RunwayStart,
}

pub struct Pin {
    pub at: At,
    pub kind: PinKind,
    pub selected: bool,
    pub text: String,
    pub title: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Label(usize),
    Mark(usize),
    Tight(usize),
    Gap(usize),
    Fence(usize),
    Survey(usize),
    Runway(usize),
    Pin(usize),
    Dot(usize),
}

/// Kept from frame to frame for its room.
#[derive(Default)]
pub struct Scratch {
    cells: HashSet<(i32, i32)>,
    marks: Vec<(Pos2, usize)>,
}

fn place(project: Project, p: &At) -> Option<Pos2> {
    project(p.0, f64::from(p.1)).filter(|p| p.is_finite())
}

/// Each above its place: a loiter's own marker is there.
fn boxes(painter: &Painter, project: Project, all: &[Tight], edge: Color32, hit: fn(usize) -> Hit, hits: &mut Vec<(Rect, Hit)>) {
    let clip = painter.clip_rect().expand(100.0);
    for (i, l) in all.iter().enumerate() {
        let Some(p) = place(project, &l.at).filter(|p| clip.contains(*p)) else {
            continue;
        };
        let text = painter.layout_no_wrap(l.text.clone(), theme::bold(11.0), Color32::WHITE);
        let size = text.size() + vec2(12.0, 6.0);
        let r = Rect::from_min_size(pos2(p.x - size.x / 2.0, p.y - 15.0 - size.y), size);
        painter.rect(r, 4.0, DARK, Stroke::new(2.0, edge), StrokeKind::Inside);
        painter.galley(r.center() - text.size() / 2.0, text, Color32::WHITE);
        hits.push((r, hit(i)));
    }
}

impl PlanLayer {
    /// The areas: under the lines.
    pub fn under(&self, painter: &Painter, project: Project, flat: bool) {
        let now = (painter.ctx().pixels_per_point(), theme::of(painter.ctx()), units::of(painter.ctx()));
        if self.seen.replace(now) != now {
            painter.ctx().request_repaint(); // the lines are made for these
        }
        for f in self.fence_fills.iter().chain(&self.survey_fills) {
            self.fill(painter, project, f, flat);
        }
        let clip = painter.clip_rect().expand(6.0);
        for d in &self.dots {
            if let Some(p) = place(project, &d.at).filter(|p| clip.contains(*p)) {
                painter.circle(p, 4.5, d.color, Stroke::new(1.0, Color32::BLACK));
            }
        }
    }

    fn fill(&self, painter: &Painter, project: Project, f: &Fill, flat: bool) {
        let Some(first) = f.corners.first() else { return };
        if !flat && !self.three_d {
            let at = |i: u32| f.corners.get(i as usize).map(|p| p.0);
            let area = f.triangles.iter().filter_map(|t| Some([at(t[0])?, at(t[1])?, at(t[2])?]));
            let mesh = on_globe(area, f.color, painter.clip_rect(), |w| project(w, 0.0).filter(|p| p.is_finite()));
            if !mesh.is_empty() {
                painter.add(Shape::mesh(mesh));
            }
            return;
        }
        // On a flat map from one corner: each on its own would go the short way round the world, and an
        // area on its far side would be torn.
        let flat = flat.then(|| {
            let (a, b) = (project(first.0, 0.0)?, project([first.0[0], first.0[1] + 0.01], 0.0)?);
            Some((a, f64::from(b.y - a.y) / 0.01))
        });
        let screen = |p: &At| match flat {
            Some(Some((a, scale))) => {
                let d = [p.0[0] - first.0[0], p.0[1] - first.0[1]].map(|d| (d * scale) as f32);
                Some(a + Vec2::from(d))
            }
            Some(None) => None,
            None => place(project, p),
        };
        let mut mesh = Mesh::default();
        mesh.reserve_vertices(f.corners.len());
        mesh.reserve_triangles(f.triangles.len());
        let mut hidden = false;
        for p in &f.corners {
            let p = screen(p);
            hidden |= p.is_none();
            mesh.colored_vertex(p.unwrap_or(Pos2::new(f32::NAN, f32::NAN)), f.color);
        }
        for t in &f.triangles {
            if !hidden || t.iter().all(|i| mesh.vertices.get(*i as usize).is_some_and(|v| v.pos.is_finite())) {
                mesh.add_triangle(t[0], t[1], t[2]);
            }
        }
        if hidden {
            // Not used by a triangle, but in the mesh's bounds.
            let v = &mut mesh.vertices;
            let some = v.iter().map(|v| v.pos).find(|p| p.is_finite()).unwrap_or_default();
            v.iter_mut().filter(|v| !v.pos.is_finite()).for_each(|v| v.pos = some);
        }
        if !mesh.is_empty() && mesh.calc_bounds().intersects(painter.clip_rect()) {
            painter.add(Shape::mesh(mesh));
        }
    }

    /// Chevrons, tags, labels and marks: over the lines.
    pub fn over(&self, painter: &Painter, project: Project) {
        let mut hits = self.hits.borrow_mut();
        hits.clear();
        let clip = painter.clip_rect();
        for (i, d) in self.dots.iter().enumerate().filter(|(_, d)| !d.title.is_empty()) {
            if let Some(p) = place(project, &d.at).filter(|p| clip.contains(*p)) {
                hits.push((Rect::from_center_size(p, Vec2::splat(10.0)), Hit::Dot(i)));
            }
        }
        self.chevrons(painter, project);
        self.tags(painter, project, &self.fence_pins, Hit::Fence, &mut hits);
        self.tags(painter, project, &self.pins, Hit::Pin, &mut hits);
        self.tags(painter, project, &self.survey_pins, Hit::Survey, &mut hits);
        self.distances(painter, project);
        self.tags(painter, project, &self.runway_pins, Hit::Runway, &mut hits);
        self.labels(painter, project, &mut hits);
        self.ground_marks(painter, project, &mut hits);
        boxes(painter, project, &self.gaps, super::LINE_RHUMB, Hit::Gap, &mut hits);
        boxes(painter, project, &self.tight, BLOCKED, Hit::Tight, &mut hits);
    }

    /// The held waypoints' distances to their runway.
    fn distances(&self, painter: &Painter, project: Project) {
        let units = units::of(painter.ctx());
        let clip = painter.clip_rect().expand(80.0);
        for (at, n, m) in &self.distances {
            let Some(at) = place(project, at).filter(|p| clip.contains(*p)) else {
                continue;
            };
            let text = tr!("WP {n} [{distance}]", n, distance = units.format(Quantity::Dist, *m, 0));
            let text = painter.layout_no_wrap(text, theme::semibold(11.0), Color32::WHITE);
            let r = Rect::from_center_size(at, text.size() + vec2(14.0, 4.0));
            let edge = Stroke::new(1.0, Color32::from_white_alpha(153));
            painter.rect(r, 3.0, Color32::from_black_alpha(191), edge, StrokeKind::Inside);
            painter.galley(r.center() - text.size() / 2.0, text, Color32::WHITE);
        }
    }

    fn tags(&self, painter: &Painter, project: Project, pins: &[Pin], hit: fn(usize) -> Hit, hits: &mut Vec<(Rect, Hit)>) {
        let clip = painter.clip_rect().expand(80.0);
        for (i, p) in pins.iter().enumerate() {
            if let Some(at) = place(project, &p.at).filter(|p| clip.contains(*p)) {
                hits.push((self.pin(painter, at, p), hit(i)));
            }
        }
    }

    /// Which way loiter circles are flown.
    fn chevrons(&self, painter: &Painter, project: Project) {
        /// Points between two on a circle.
        const SPACING: f32 = 90.0;
        /// Wide enough to stand out from the line they are on.
        const SIZE: f32 = 26.0;
        /// In one frame; a view with more of them is too crowded to read.
        const MOST: usize = 600;
        let clip = painter.clip_rect().expand(14.0);
        let color = self.color();
        let mut left = MOST;
        for l in &self.loiters {
            let on = |angle: f64| {
                let (s, c) = angle.sin_cos();
                let w = [l.at.0[0] + l.radius * s, l.at.0[1] - l.radius * c];
                place(project, &(w, l.at.1))
            };
            let Some(center) = place(project, &l.at) else { continue };
            // Seen from the side a circle is an ellipse.
            let quarter = std::f64::consts::FRAC_PI_2;
            let r = [on(0.0), on(quarter)].into_iter().flatten().map(|p| p.distance(center)).fold(0.0, f32::max);
            // Under the waypoint's marker, or wholly elsewhere (a near one in 3D bulges).
            if r < 13.0 || !clip.expand(r * if self.three_d { 2.0 } else { 1.0 }).contains(center) {
                continue;
            }
            let n = (l.sweep.abs() as f32 * r / SPACING).round().clamp(1.0, 2000.0) as usize;
            let way = l.sweep.signum();
            let size = SIZE.min(r * 0.8);
            for k in 0..n {
                let angle = l.from + l.sweep * (k as f64 + 0.5) / n as f64;
                let Some(p) = on(angle).filter(|p| clip.contains(*p)) else { continue };
                let Some(ahead) = on(angle + way * f64::from((4.0 / r).min(0.2))) else {
                    continue;
                };
                let d = (ahead - p).normalized();
                if d == Vec2::ZERO {
                    continue;
                }
                let at = |x: f32, y: f32| p + d * (x * size) + d.rot90() * (y * size);
                let v = [at(-0.16, -0.3), at(0.18, 0.0), at(-0.16, 0.3)];
                for (width, c) in [(5.5, Color32::BLACK.gamma_multiply(0.85)), (3.0, color)] {
                    painter.add(Shape::line(v.to_vec(), Stroke::new(width, c)));
                }
                left -= 1;
                if left == 0 {
                    return;
                }
            }
        }
    }

    /// The jumps' and the return's labels and arrowheads.
    fn labels(&self, painter: &Painter, project: Project, hits: &mut Vec<(Rect, Hit)>) {
        /// A line shorter than this on the screen has neither.
        const LEAST: f32 = 30.0;
        let clip = painter.clip_rect();
        let from = hits.len();
        for (i, l) in self.labels.iter().enumerate() {
            let Some(mut at) = place(project, &l.at) else { continue };
            if let Some([middle, tip, past]) = &l.arrow {
                let Some(tip) = place(project, tip) else { continue };
                let Some(middle) = place(project, middle) else { continue };
                if middle.distance(tip) / 0.3 < LEAST {
                    continue;
                }
                let d = place(project, past).map_or(Vec2::ZERO, |p| (p - tip).normalized());
                if d != Vec2::ZERO && clip.expand(10.0).contains(tip) {
                    let side = d.rot90() * 5.0;
                    let head = vec![tip + d * 5.0, tip - d * 4.0 + side, tip - d * 4.0 - side];
                    painter.add(Shape::convex_polygon(head, JUMP, Stroke::new(1.5, Color32::BLACK)));
                }
            } else {
                at.y -= 22.0; // back to where it is: above that waypoint
            }
            if !clip.expand2(vec2(80.0, 12.0)).contains(at) {
                continue;
            }
            let text = painter.layout_no_wrap(l.text.clone(), theme::semibold(11.0), rgb(0xffb870));
            let r = Rect::from_center_size(at, text.size() + vec2(14.0, 4.0));
            if hits.iter().skip(from).any(|(h, _)| h.intersects(r)) {
                continue;
            }
            let stroke = Stroke::new(1.0, JUMP);
            painter.rect(r, 3.0, Color32::from_rgba_unmultiplied(20, 22, 26, 204), stroke, StrokeKind::Inside);
            painter.galley(r.center() - text.size() / 2.0, text, Color32::WHITE);
            hits.push((r, Hit::Label(i)));
        }
    }

    /// "!" where the path comes near the ground, or into it.
    fn ground_marks(&self, painter: &Painter, project: Project, hits: &mut Vec<(Rect, Hit)>) {
        const CELL: f32 = 7.0;
        let clip = painter.clip_rect().expand(24.0);
        let t = theme::of(painter.ctx());
        let mut kept = self.scratch.borrow_mut();
        let Scratch { cells, marks } = &mut *kept;
        cells.clear();
        marks.clear();
        for (i, m) in self.marks.iter().enumerate() {
            let Some(mut p) = place(project, &m.at).filter(|p| clip.contains(*p)) else {
                continue;
            };
            if m.badge {
                p += vec2(13.0, -13.0);
            }
            // One of those that would cover each other: the first, the worst.
            if cells.insert(((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)) {
                marks.push((p, i));
            }
        }
        for (p, i) in marks.iter().rev() {
            let Some(mark) = self.marks.get(*i) else { continue };
            let (fill, text) = if mark.danger { (t.danger, Color32::WHITE) } else { (t.warn, Color32::BLACK) };
            painter.circle_filled(*p, 9.0, Color32::from_white_alpha(153));
            painter.circle_filled(*p, 8.0, Color32::BLACK);
            painter.circle_filled(*p, 6.0, fill);
            painter.text(*p, egui::Align2::CENTER_CENTER, "!", theme::bold(11.0), text);
            hits.push((Rect::from_center_size(*p, Vec2::splat(18.0)), Hit::Mark(*i)));
        }
    }

    fn pin(&self, painter: &Painter, p: Pos2, pin: &Pin) -> Rect {
        let area = |inclusion: bool| if inclusion { (INCLUSION, rgb(0x102a1a)) } else { (EXCLUSION, rgb(0x2a1010)) };
        let survey = theme::of(painter.ctx()).survey;
        // Read from the vehicle: not to be moved.
        let fade = if self.on_vehicle { 0.5 } else { 1.0 };
        // The plan's beside the vehicle's: outlined in dashes, as its lines.
        let [_, fence, rally] = self.emphasis.map(|e| e == Emphasis::Quiet);
        let mut b = Box {
            size: Vec2::splat(12.0),
            round: 2.0,
            fill: rgb(0x2a1a08),
            border: Stroke::new(2.0, survey),
            text: Color32::WHITE,
            dashed: false,
            fade,
        };
        match pin.kind {
            PinKind::Corner(inclusion) => {
                let (color, fill) = area(inclusion);
                (b.border.color, b.fill, b.dashed) = (color, fill, fence);
                if pin.selected {
                    (b.fill, b.size) = (Color32::WHITE, Vec2::splat(16.0));
                }
            }
            PinKind::Center(inclusion) => {
                let (color, fill) = area(inclusion);
                (b.border.color, b.size, b.round) = (color, Vec2::splat(14.0), 7.0);
                b.fill = if pin.selected { Color32::WHITE } else { fill.gamma_multiply(0.85) };
            }
            PinKind::Radius(inclusion) => {
                (b.fill, b.border) = (area(inclusion).0, Stroke::new(1.5, Color32::WHITE));
                (b.size, b.round) = (Vec2::splat(10.0), 5.0);
            }
            PinKind::Return => {
                (b.size, b.round, b.dashed) = (Vec2::splat(20.0), 3.0, fence);
                (b.fill, b.border.color) = (rgb(0xb45309), rgb(0xfbbf24));
                if pin.selected {
                    (b.fill, b.text, b.size) = (b.border.color, Color32::BLACK, Vec2::splat(23.0));
                }
                return b.paint(painter, p, "R");
            }
            PinKind::Rally => {
                (b.size, b.round, b.dashed) = (Vec2::splat(22.0), 4.0, rally);
                (b.fill, b.border.color, b.text) = (DARK, RALLY, RALLY);
                if pin.selected {
                    (b.fill, b.text, b.size) = (RALLY, Color32::BLACK, Vec2::splat(25.0));
                }
            }
            PinKind::Station(color, checked) => {
                // On its point, its name below.
                let r = Rect::from_center_size(p, Vec2::splat(24.0));
                let see = |c: Color32| c.gamma_multiply(if checked { fade } else { 0.5 * fade });
                painter.circle(p, 12.0, see(DARK), Stroke::new(1.5, see(color)));
                icons::paint(painter, r.shrink(4.0), icons::ANTENNA, see(color));
                let name = painter.layout_no_wrap(pin.text.clone(), theme::bold(11.0), see(Color32::WHITE));
                let at = pos2(p.x - name.size().x / 2.0, r.bottom() + 2.0);
                let back = Rect::from_min_size(at, name.size()).expand2(vec2(3.0, 0.0));
                painter.rect_filled(back, 3.0, see(DARK));
                painter.galley(at, name, Color32::WHITE);
                return r.union(back);
            }
            PinKind::SurveyCorner => {}
            PinKind::RunwayEnd => {
                (b.fill, b.border.color) = (DARK, Color32::WHITE);
                if !pin.text.is_empty() {
                    (b.size.y, b.round) = (18.0, 4.0);
                }
            }
            PinKind::RunwayStart => {
                (b.fill, b.border.color) = (Color32::WHITE, Color32::BLACK.gamma_multiply(0.85));
                (b.size, b.round) = (Vec2::splat(14.0), 7.0);
            }
            PinKind::SurveyCenter => b.round = 6.0,
            PinKind::SurveyRadius => (b.fill, b.border.color, b.round) = (survey, Color32::WHITE, 6.0),
        }
        b.paint(painter, p, &pin.text)
    }
}

/// A small tag: a corner, or a text in a box as wide as it needs.
struct Box {
    /// At least.
    size: Vec2,
    round: f32,
    fill: Color32,
    border: Stroke,
    text: Color32,
    dashed: bool,
    fade: f32,
}

impl Box {
    fn paint(mut self, painter: &Painter, center: Pos2, text: &str) -> Rect {
        let galley = (!text.is_empty()).then(|| painter.layout_no_wrap(text.into(), theme::bold(11.0), self.text.gamma_multiply(self.fade)));
        if let Some(g) = &galley {
            self.size.x = self.size.x.max(g.size().x + 12.0);
        }
        let r = Rect::from_center_size(center, self.size);
        let round = CornerRadius::same(self.round as u8);
        let shadow = Color32::from_black_alpha(90).gamma_multiply(self.fade);
        painter.rect_filled(r.expand(1.0).translate(vec2(0.0, 1.0)), round, shadow);
        let border = Stroke::new(self.border.width, self.border.color.gamma_multiply(self.fade));
        let fill = self.fill.gamma_multiply(self.fade);
        if self.dashed {
            painter.rect_filled(r, round, fill);
            let e = r.shrink(border.width / 2.0);
            let corners = [e.left_top(), e.right_top(), e.right_bottom(), e.left_bottom(), e.left_top()];
            painter.extend(Shape::dashed_line(&corners, border, 4.0, 3.0));
        } else {
            painter.rect(r, round, fill, border, StrokeKind::Inside);
        }
        if let Some(g) = galley {
            painter.galley(pos2(center.x - g.size().x / 2.0, center.y - g.size().y / 2.0), g, Color32::WHITE);
        }
        r
    }
}
