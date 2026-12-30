//! MISSION > Mission Graph (src/panels/graph/MissionGraphPanel.tsx): the mission along its route,
//! one of several graphs (`graphs`), over the ground the mission table looks up. Hover: the values
//! there, the leg lit on the map as when pointed at in the table. Click: selects the nearest
//! waypoint. Wheel: zoom, drag: pan, double click: all of it; a waypoint's altitude can be dragged.

use mcs_ui::tr;
use std::collections::{BTreeSet, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Label, Layout, Painter, PointerButton, Pos2, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui, pos2, vec2,
};
use mcs_mission::MissionKind;

use super::analysis::{Analysis, CLEARANCE};
use super::geo::{LatLon, home_set};
use super::graphs::{Caution, Graph, GraphKind, GraphWorker, Ink, Input, Measure, Request, Shown, nice_ticks, terrain_assumption};
use super::ground_check::Level;
use super::profile::RouteLeg;
use super::terrain_legs::{GroundStatus, clearance_of, has_terrain_waypoint};
use crate::data_dir::mission_ground;
use crate::plan::{Plan, Uid};
use crate::settings::Key;
use crate::theme::{self, Theme};
use crate::units::{self, Quantity, Units};

/// Each copy of the panel has its own.
const KIND: Key<GraphKind> = Key::new("plan.graph", GraphKind::default);

/// Room round the plot for the axes' labels.
const LEFT: f32 = 52.0;
const RIGHT: f32 = 12.0;
const TOP: f32 = 18.0;
const BOTTOM: f32 = 24.0;
const FONT: f32 = 11.0;
/// How near the pointer takes hold of a mark or an altitude.
const NEAR: f32 = 8.0;

#[derive(Default)]
pub struct GraphPanel {
    /// Which copy of the panel this is ("": the first).
    pub copy: String,
    /// The place pointed at, for the map to mark; set anew by each `ui`.
    pub hover: Option<LatLon>,
    worker: GraphWorker,
    input: Option<([u64; 3], Arc<Input>)>,
    /// The part of the x axis in view, of 0..1 (None: all).
    view: Option<(f64, f64)>,
    drag: Option<Drag>,
    drags: u64,
    drawn: Option<(DrawnOf, Drawn)>,
    /// This panel lit legs on the map.
    lit: bool,
}

enum Drag {
    Pan {
        view: (f64, f64),
    },
    Altitude {
        uid: Uid,
        /// Where along the route it is held.
        s: f64,
        /// Its altitude at the start, in its own frame.
        z: f64,
        /// The y range stays while dragging, else the line would run away from the pointer.
        range: (f64, f64),
        live: u64,
        tried: Option<f64>,
        /// Said once a drag.
        refused: bool,
    },
}

/// What the drawing was made for.
struct DrawnOf {
    /// Held, so that no other graph can be at its address.
    shown: Arc<Shown>,
    axes: Axes,
    selected: BTreeSet<Uid>,
    theme: Theme,
    units: Units,
}

impl PartialEq for DrawnOf {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.shown, &o.shown) && (&self.axes, &self.selected, &self.theme, &self.units) == (&o.axes, &o.selected, &o.theme, &o.units)
    }
}

struct Text {
    at: Pos2,
    align: Align2,
    text: String,
    color: Color32,
    strong: bool,
    /// On the panel's color, to be read over lines.
    outlined: bool,
}

/// A graph's shapes, kept from frame to frame.
#[derive(Default)]
struct Drawn {
    /// Within the plot.
    back: Vec<Shape>,
    top: Vec<Shape>,
    texts: Vec<Text>,
    marks: Vec<DrawnMark>,
    /// (where, row, point)
    handles: Vec<(Pos2, usize, usize)>,
    /// Hover texts; a later one lies over the ones before.
    tips: Vec<(Rect, String)>,
}

struct DrawnMark {
    at: Pos2,
    row: usize,
    level: Level,
    title: String,
}

fn ink(i: Ink, t: &Theme) -> Color32 {
    match i {
        Ink::Accent => t.accent,
        Ink::Muted => t.text_muted,
        Ink::Warn => t.warn,
        Ink::Danger => t.danger,
    }
}

fn format_y(y: Option<Quantity>, v: f64, u: &Units) -> String {
    match y {
        Some(q) => u.format(q, v, 0),
        None => format!("{}°", units::fixed(v, 1)),
    }
}

/// The x axis's unit: a route is usually kilometers (miles) long, meters (feet) when short.
struct XUnit {
    label: &'static str,
    per_m: f64,
}

impl XUnit {
    fn of(length: f64, u: &Units) -> Self {
        let (label, per_m) = (u.label(Quantity::Dist), u.convert(Quantity::Dist, 1.0));
        match label {
            "m" if length >= 2000.0 => Self { label: "km", per_m: 0.001 },
            "ft" if length >= 1609.344 => Self {
                label: "mi",
                per_m: 1.0 / 1609.344,
            },
            _ => Self { label, per_m },
        }
    }

    fn format(&self, s: f64) -> String {
        let decimals = if matches!(self.label, "km" | "mi" | "nm") { 2 } else { 0 };
        format!("{} {}", units::fixed(s * self.per_m, decimals), self.label)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Axes {
    all: Rect,
    plot: Rect,
    /// In view, of 0..1.
    x: (f64, f64),
    y: (f64, f64),
}

impl Axes {
    fn new(all: Rect, x: (f64, f64), y: (f64, f64)) -> Self {
        let min = all.min + vec2(LEFT, TOP);
        let size = (all.size() - vec2(LEFT + RIGHT, TOP + BOTTOM)).max(vec2(1.0, 1.0));
        Self {
            all,
            plot: Rect::from_min_size(min, size),
            x,
            y,
        }
    }

    /// `f`: of the whole x axis.
    fn px(&self, f: f64) -> f32 {
        let f = (f - self.x.0) / (self.x.1 - self.x.0);
        self.plot.left() + f.clamp(-10.0, 11.0) as f32 * self.plot.width()
    }

    fn py(&self, v: f64) -> f32 {
        let f = 1.0 - (v - self.y.0) / (self.y.1 - self.y.0);
        self.plot.top() + f.clamp(-100.0, 100.0) as f32 * self.plot.height()
    }

    fn f(&self, px: f32) -> f64 {
        self.x.0 + f64::from((px - self.plot.left()) / self.plot.width()) * (self.x.1 - self.x.0)
    }

    fn sees(&self, px: f32) -> bool {
        px >= self.plot.left() - 0.5 && px <= self.plot.right() + 0.5
    }

    fn clamp(&self, px: f32) -> f32 {
        px.clamp(self.plot.left(), self.plot.right())
    }
}

/// `view` zoomed by `by` around `f`, showing at least `least` of the axis; None: all of it.
fn zoomed(view: (f64, f64), f: f64, by: f64, least: f64) -> Option<(f64, f64)> {
    let was = view.1 - view.0;
    let width = (was / by).clamp(least.min(1.0), 1.0);
    let start = f - (f - view.0) * width / was;
    moved((start, start + width), 0.0)
}

/// `view` moved by `by`, kept on the axis; None: all of it.
fn moved(view: (f64, f64), by: f64) -> Option<(f64, f64)> {
    let width = view.1 - view.0;
    if !width.is_finite() || !by.is_finite() || width >= 1.0 - 1e-9 {
        return None;
    }
    let start = (view.0 + by).clamp(0.0, 1.0 - width);
    Some((start, start + width))
}

/// As few points as look the same: in each pixel column the first, the last, the highest and the lowest.
fn thinned(points: impl Iterator<Item = Pos2>) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::new();
    let mut column: [(usize, Pos2); 4] = [(0, Pos2::ZERO); 4];
    let mut of = None;
    let flush = |c: &mut [(usize, Pos2); 4], out: &mut Vec<Pos2>| {
        c.sort_by_key(|p| p.0);
        let mut before = None;
        for p in c.iter() {
            if before.replace(p.0) != Some(p.0) {
                out.push(p.1);
            }
        }
    };
    for (n, p) in points.enumerate() {
        let c = p.x.floor() as i32;
        if of == Some(c) {
            column[1] = (n, p);
            if p.y < column[2].1.y {
                column[2] = (n, p);
            }
            if p.y > column[3].1.y {
                column[3] = (n, p);
            }
        } else {
            if of.is_some() {
                flush(&mut column, &mut out);
            }
            (of, column) = (Some(c), [(n, p); 4]);
        }
    }
    if of.is_some() {
        flush(&mut column, &mut out);
    }
    out
}

fn dashed(points: &[Pos2], stroke: Stroke) -> Vec<Shape> {
    // Up and down in every column: dashes would only be noise, and very many.
    let length: f32 = points.array_windows().map(|[a, b]| a.distance(*b)).sum();
    if length > 40_000.0 {
        return vec![Shape::line(points.to_vec(), stroke)];
    }
    Shape::dashed_line(points, stroke, 4.0, 3.0)
}

/// The area under a line.
fn area(points: &[Pos2], bottom: f32, color: Color32) -> Shape {
    let mut mesh = egui::Mesh::default();
    for p in points {
        mesh.colored_vertex(pos2(p.x, p.y.min(bottom)), color);
        mesh.colored_vertex(pos2(p.x, bottom), color);
    }
    for k in 0..u32::try_from(points.len()).unwrap_or(0).saturating_sub(1) {
        let k = k * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    Shape::mesh(mesh)
}

/// Rough width of a label.
fn label_width(text: &str) -> f32 {
    text.chars().count() as f32 * 6.6 + 6.0
}

fn vline(px: f32, axes: &Axes, stroke: Stroke) -> Shape {
    Shape::vline(px, axes.plot.y_range(), stroke)
}

fn quantity(m: Measure) -> Quantity {
    match m {
        Measure::Alt => Quantity::Alt,
        Measure::Dist => Quantity::Dist,
    }
}

/// The grid, the y axis, and the lines to read the values against.
fn frame(g: &Graph, axes: &Axes, u: &Units, t: &Theme, x_label: &str, d: &mut Drawn) {
    let plot = axes.plot;
    let muted = |at, align, text| Text {
        at,
        align,
        text,
        color: t.text_muted,
        strong: false,
        outlined: false,
    };
    let per = g.y.map_or(1.0, |m| u.convert(quantity(m), 1.0));
    for v in nice_ticks(axes.y.0 * per, axes.y.1 * per, f64::from((plot.height() / 40.0).floor()).max(2.0)) {
        let y = axes.py(v / per);
        d.back.push(Shape::hline(plot.x_range(), y, Stroke::new(1.0, t.row_line)));
        let text = units::trimmed(v, 6) + if g.y.is_none() { "°" } else { "" };
        d.texts.push(muted(pos2(plot.left() - 4.0, y), Align2::RIGHT_CENTER, text));
    }
    let unit = g.y.map_or("deg", |m| u.label(quantity(m)));
    d.texts.push(muted(axes.all.min + vec2(4.0, 13.0), Align2::LEFT_BOTTOM, unit.into()));
    d.texts.push(muted(pos2(plot.right(), axes.all.bottom()), Align2::RIGHT_BOTTOM, x_label.into()));
}

fn ref_lines(g: &Graph, axes: &Axes, t: &Theme, labels: bool, d: &mut Drawn) {
    let plot = axes.plot;
    for r in &g.refs {
        let (y, color) = (axes.py(r.y), ink(r.ink, t));
        if r.shade_below && y < plot.bottom() {
            let under = Rect::from_min_max(pos2(plot.left(), y.max(plot.top())), plot.max);
            d.back.push(Shape::rect_filled(under, 0.0, color.gamma_multiply(0.12)));
        }
        let ends = [pos2(plot.left(), y), pos2(plot.right(), y)];
        if r.dashed {
            d.back.extend(dashed(&ends, Stroke::new(1.0, color)));
        } else {
            d.back.push(Shape::line_segment(ends, Stroke::new(1.0, color)));
        }
        if labels && plot.y_range().contains(y) {
            d.texts.push(Text {
                at: pos2(plot.right() - 2.0, if r.shade_below { y + 15.0 } else { y }),
                align: Align2::RIGHT_BOTTOM,
                text: r.label.clone(),
                color: t.text_muted,
                strong: false,
                outlined: false,
            });
        }
    }
}

/// A survey's waypoints, flown one after another: one band with its name.
struct Band {
    id: u32,
    x: (f32, f32),
    rows: (usize, usize),
    selected: bool,
}

fn survey_bands(s: &Shown, axes: &Axes, selected: &HashSet<usize>) -> Vec<Band> {
    let survey = |row: usize| s.input.rows.get(row).and_then(|r| r.survey);
    let mut out: Vec<Band> = Vec::new();
    for w in &s.profile.waypoints {
        let Some((row, id)) = w.row.and_then(|r| Some((r, survey(r)?))) else {
            continue;
        };
        let px = axes.px(along(s, w.s));
        // The next waypoint of the same block (the rows between are its camera commands); a jump
        // back into it starts a new band.
        match out.last_mut() {
            Some(b) if b.id == id && row > b.rows.1 && (b.rows.1 + 1..row).all(|r| survey(r) == Some(id)) => {
                b.x.1 = px;
                b.rows.1 = row;
            }
            _ => out.push(Band {
                id,
                x: (px, px),
                rows: (row, row),
                selected: selected.contains(&row),
            }),
        }
    }
    out
}

/// `s` meters as a part of the whole route.
fn along(shown: &Shown, s: f64) -> f64 {
    if shown.profile.length > 0.0 { s / shown.profile.length } else { 0.0 }
}

/// A DO_JUMP's leg or a loiter's lap: its label, as much of it as fits, and its hover text.
fn stretch(l: &RouteLeg, width: f32) -> Option<(String, String)> {
    let fit = |full: String, short: String, mark: &str| {
        let fits = |t: &str| width >= t.chars().count() as f32 * 6.2 + 8.0;
        [full, short].into_iter().find(|t| fits(t)).unwrap_or_else(|| mark.into())
    };
    let to = l.to + 1;
    if l.lap {
        let hint = if l.a.at == l.b.at {
            tr!(
                "Loiter (item {item}): its circle flown once round, from where the leg in reaches it.",
                item = to
            )
        } else {
            tr!(
                "Loiter (item {item}): its circle flown once round, from where the leg in reaches it on to where it leaves on the exit tangent.",
                item = to
            )
        };
        return Some((fit(tr!("Loiter {item}, once round", item = to), tr!("Loiter {item}", item = to), "⟳"), hint));
    }
    let jump = l.jump? + 1;
    let hint = match l.from {
        None => tr!(
            "DO_JUMP (item {jumpItem}): from home back to item {target}. The loop is drawn once more after it.",
            jumpItem = jump,
            target = to
        ),
        Some(f) => tr!(
            "DO_JUMP (item {jumpItem}): from item {fromItem} back to item {target}. The loop is drawn once more after it.",
            jumpItem = jump,
            fromItem = f + 1,
            target = to
        ),
    };
    Some((
        fit(
            tr!("Jump (item {jumpItem}) to {target}", jumpItem = jump, target = to),
            tr!("Jump {target}", target = to),
            "↩",
        ),
        hint,
    ))
}

/// Series along the route, over its distance.
fn draw(s: &Shown, axes: &Axes, u: &Units, t: &Theme, chosen: &BTreeSet<Uid>) -> Drawn {
    let mut d = Drawn::default();
    let (p, g, plot) = (&s.profile, &s.graph, axes.plot);
    let px = |m: f64| axes.px(along(s, m));
    let x = XUnit::of(p.length, u);
    frame(g, axes, u, t, x.label, &mut d);
    let shown_x = |f: f64| f * p.length * x.per_m;
    for v in nice_ticks(shown_x(axes.x.0), shown_x(axes.x.1), f64::from((plot.width() / 80.0).floor()).max(2.0)) {
        d.texts.push(Text {
            at: pos2(px(v / x.per_m), plot.bottom() + 17.0),
            align: Align2::CENTER_BOTTOM,
            text: units::trimmed(v, 6),
            color: t.text_muted,
            strong: false,
            outlined: false,
        });
    }

    // DO_JUMP legs and loiter laps: a faint band behind everything, a bracket and label on top.
    let bracket_y = plot.top() + 14.0;
    let mut tips = Vec::new();
    let mut last_px = f32::NEG_INFINITY;
    for l in p.legs.iter().filter(|l| l.lap || l.jump.is_some()) {
        let (x0, x1) = (px(l.s0), px(l.s0 + l.length()));
        // Out of view, or many on one pixel.
        if x1 < plot.left() || x0 > plot.right() || x1 < last_px + 1.0 {
            continue;
        }
        last_px = x1;
        let (x0, x1) = (axes.clamp(x0), axes.clamp(x1));
        let Some((text, title)) = stretch(l, x1 - x0) else { continue };
        let color = if l.lap { t.loiter } else { t.jump };
        let band = Rect::from_min_max(pos2(x0, plot.top()), pos2(x1, plot.bottom()));
        d.back.push(Shape::rect_filled(band, 0.0, color.gamma_multiply(0.08)));
        let (a, b) = (x0 + 1.0, (x1 - 1.0).max(x0 + 1.0));
        let bracket = [(a, 5.0), (a, 0.0), (b, 0.0), (b, 5.0)].map(|(x, y)| pos2(x, bracket_y + y));
        d.top.push(Shape::line(bracket.to_vec(), Stroke::new(1.5, color)));
        let at = pos2(f32::midpoint(x0, x1), bracket_y);
        let half = label_width(&text) / 2.0;
        let label = Rect::from_x_y_ranges(at.x - half..=at.x + half, at.y - 14.0..=at.y + 5.0);
        tips.push((label.union(Rect::from_x_y_ranges(x0..=x1, at.y - 3.0..=at.y + 5.0)), title));
        d.texts.push(Text {
            at,
            align: Align2::CENTER_BOTTOM,
            text,
            color,
            strong: true,
            outlined: true,
        });
    }

    ref_lines(g, axes, t, true, &mut d);

    // Surveys: a band from their first waypoint to their last, named (selected: brighter).
    let selected: HashSet<usize> = s
        .input
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| chosen.contains(&r.uid))
        .map(|(i, _)| i)
        .collect();
    let mut bands = survey_bands(s, axes, &selected);
    bands.retain(|b| b.x.1 >= plot.left() && b.x.0 <= plot.right());
    let mut labels: Vec<(f32, String, Color32, bool, bool)> = Vec::new();
    for b in &bands {
        let name = s.input.survey_names.get(&b.id).map_or(tr!("Survey"), String::as_str);
        let (x0, x1) = (axes.clamp(b.x.0), axes.clamp(b.x.1));
        let rect = Rect::from_min_max(pos2(x0, plot.top()), pos2(x1.max(x0 + 1.0), plot.bottom()));
        let (color, opacity) = if b.selected { (t.accent, 0.16) } else { (t.survey, 0.08) };
        d.back.push(Shape::rect_filled(rect, 0.0, color.gamma_multiply(opacity)));
        for edge in [b.x.0, b.x.1].into_iter().filter(|e| axes.sees(*e)) {
            d.back.push(vline(edge, axes, Stroke::new(1.0, t.survey.gamma_multiply(0.6))));
        }
        d.tips
            .push((rect, tr!("{name}: items {first}–{last}", name, first = b.rows.0 + 1, last = b.rows.1 + 1)));
        labels.push((f32::midpoint(x0, x1), name.into(), t.survey, true, true));
    }
    d.tips.append(&mut tips);

    // Waypoints: a faint line each, labeled where there is room; the selected ones in the accent color.
    let (mut chosen_labels, mut others) = (Vec::new(), Vec::new());
    let mut last_px = [f32::NEG_INFINITY; 2];
    for w in &p.waypoints {
        let at = px(w.s);
        if !axes.sees(at) || w.row.is_some_and(|r| s.input.rows.get(r).is_some_and(|r| r.survey.is_some())) {
            continue;
        }
        let sel = w.row.is_some_and(|r| selected.contains(&r));
        let last = if sel { &mut last_px[1] } else { &mut last_px[0] };
        if at >= *last + 0.75 {
            *last = at;
            let line = vline(at, axes, Stroke::new(1.0, if sel { t.accent } else { t.border }));
            d.back.push(line);
        }
        let label = w.row.map_or("H".into(), |r| (r + 1).to_string());
        let color = if sel { t.accent } else { t.text_muted };
        if sel { &mut chosen_labels } else { &mut others }.push((at, label, color, sel, false));
    }
    // None overlap: the selected first, then surveys, then the rest in order.
    let mut placed: Vec<RangeInclusive<f32>> = Vec::new();
    for (at, text, color, strong, outlined) in chosen_labels.into_iter().chain(labels).chain(others) {
        let half = label_width(&text) / 2.0;
        if placed.iter().any(|r| at + half > *r.start() && at - half < *r.end()) {
            continue;
        }
        placed.push(at - half..=at + half);
        d.texts.push(Text {
            at: pos2(at, plot.top() - 2.0),
            align: Align2::CENTER_BOTTOM,
            text,
            color,
            strong,
            outlined,
        });
    }

    // The series, broken where a value is missing.
    let (s0, s1) = (axes.x.0 * p.length, axes.x.1 * p.length);
    let first = p.points.partition_point(|q| q.s < s0).saturating_sub(1);
    let end = (p.points.partition_point(|q| q.s <= s1) + 1).min(p.points.len());
    for series in &g.series {
        let color = ink(series.ink, t);
        let known = |k: &usize| series.values.get(*k).copied().flatten().filter(|v| v.is_finite());
        let all: Vec<usize> = (first..end).collect();
        for run in all.chunk_by(|a, b| known(a).is_some() == known(b).is_some()) {
            let line = thinned(run.iter().filter_map(|k| Some(pos2(px(p.points.get(*k)?.s), axes.py(known(k)?)))));
            if line.len() < 2 {
                continue;
            }
            if series.area {
                d.back.push(area(&line, plot.bottom(), color.gamma_multiply(0.25)));
            }
            if series.dashed {
                d.back.extend(dashed(&line, Stroke::new(1.0, color)));
            } else {
                d.back.push(Shape::line(line, Stroke::new(2.0, color)));
            }
        }
    }

    // On the flown line: the ground check's marks, and the altitudes that can be dragged.
    if let Some(series) = g.mark_series.and_then(|i| g.series.get(i)) {
        let on_line = |point: usize| {
            let v = series.values.get(point).copied().flatten().filter(|v| v.is_finite())?;
            let at = pos2(px(p.points.get(point)?.s), axes.py(v));
            axes.sees(at.x).then_some(at)
        };
        for m in &s.marks {
            let Some(at) = on_line(m.point) else { continue };
            // Very many on one spot look as one.
            if d.marks.last().is_some_and(|l| l.level == m.mark.level && l.at.distance(at) < 1.0) {
                continue;
            }
            d.marks.push(DrawnMark {
                at,
                row: m.row,
                level: m.mark.level,
                title: tr!("Item {item}: {text}", item = m.row + 1, text = m.mark.text),
            });
        }
        d.handles = s.handles.iter().filter_map(|(row, point)| Some((on_line(*point)?, *row, *point))).collect();
    }
    d
}

fn paint_texts(p: &Painter, texts: &[Text], t: &Theme) {
    for x in texts {
        let font = if x.strong { theme::semibold(FONT) } else { FontId::proportional(FONT) };
        let galley = p.layout_no_wrap(x.text.clone(), font, x.color);
        let at = x.align.anchor_size(x.at, galley.size()).min;
        if x.outlined {
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let by = vec2(dx as f32, dy as f32) * 1.2;
                p.galley_with_override_text_color(at + by, galley.clone(), t.bg_panel);
            }
        }
        p.galley(at, galley, x.color);
    }
}

fn paint(p: &Painter, d: &Drawn, axes: &Axes, t: &Theme) {
    p.with_clip_rect(axes.plot.expand(1.0).intersect(p.clip_rect())).extend(d.back.iter().cloned());
    p.extend(d.top.iter().cloned());
    paint_texts(p, &d.texts, t);
    for m in &d.marks {
        let (fill, text) = match m.level {
            Level::Warn => (t.warn, Color32::BLACK),
            Level::Danger => (t.danger, Color32::WHITE),
        };
        p.circle(m.at, 8.0, fill, Stroke::new(2.0, Color32::BLACK));
        p.text(m.at, Align2::CENTER_CENTER, "!", theme::semibold(FONT), text);
    }
}

/// A line of the readout: its series' color, and its pieces (strong or not).
type TipLine = (Option<Color32>, Color32, Vec<(String, bool)>);

/// The readout beside `x`, on the side with more room (src/panels/graph/GraphTip.tsx).
fn paint_tip(p: &Painter, all: Rect, x: f32, gap: f32, lines: Vec<TipLine>, t: &Theme) {
    let size = t.font_size;
    let laid: Vec<_> = lines
        .into_iter()
        .map(|(swatch, color, pieces)| {
            let mut job = egui::text::LayoutJob::default();
            for (text, strong) in pieces {
                let font = if strong { theme::bold(size) } else { FontId::proportional(size) };
                job.append(&text, 0.0, egui::TextFormat::simple(font, color));
            }
            (swatch, color, p.layout_job(job))
        })
        .collect();
    let indent = |s: &Option<Color32>| if s.is_some() { 14.0 } else { 0.0 };
    let width = laid.iter().map(|(s, _, g)| indent(s) + g.size().x).fold(0.0, f32::max);
    let height: f32 = laid.iter().map(|l| l.2.size().y).sum();
    let left = if x > all.center().x { x - gap - width - 16.0 } else { x + gap };
    let r = Rect::from_min_size(pos2(left, all.top() + 20.0), vec2(width + 16.0, height + 8.0));
    p.rect(r, 4.0, t.bg_raised, Stroke::new(1.0, t.border), StrokeKind::Inside);
    let mut at = r.min + vec2(8.0, 4.0);
    for (swatch, color, g) in laid {
        if let Some(c) = swatch {
            p.rect_filled(Rect::from_center_size(at + vec2(5.0, g.size().y / 2.0), vec2(10.0, 3.0)), 2.0, c);
        }
        let h = g.size().y;
        p.galley(at + vec2(indent(&swatch), 0.0), g, color);
        at.y += h;
    }
}

fn muted_line(text: String, t: &Theme) -> TipLine {
    (None, t.text_muted, vec![(text, false)])
}

impl GraphPanel {
    pub fn new(copy: String) -> Self {
        Self { copy, ..Default::default() }
    }

    fn kind_key(&self) -> Key<GraphKind> {
        KIND.at(&self.copy)
    }

    /// A copy starts with the first one's.
    fn kind(&self) -> GraphKind {
        let own = self.kind_key();
        if own.is_saved() { own.get() } else { KIND.get() }
    }

    fn ask(&mut self, plan: &Plan, a: &Analysis, kind: GraphKind, ctx: &egui::Context) {
        let [mission, _, rally] = plan.revisions();
        let of = [a.revision, mission, rally];
        let input = match &self.input {
            Some((was, input)) if *was == of && (input.family, input.leg_path) == (plan.family, plan.leg_path()) => input.clone(),
            _ => {
                let input = Arc::new(Input {
                    home: plan.home().cloned(),
                    rows: plan.rows().to_vec(),
                    family: plan.family,
                    leg_path: plan.leg_path(),
                    rally: plan.doc(MissionKind::Rally).rows().to_vec(),
                    params: a.params.clone(),
                    limits: a.limits.clone(),
                    survey_names: plan.surveys().iter().map(|v| (v.id, v.name.clone())).collect(),
                });
                self.input = Some((of, input.clone()));
                input
            }
        };
        let m = clearance_of(CLEARANCE.get());
        let request = Request {
            input,
            check: a.ground(),
            ground: a.heights().revision(),
            kind,
            caution: Caution {
                m,
                text: units::of(ctx).format(Quantity::Alt, m, 0),
            },
            dataset: mission_ground(),
        };
        self.worker.request(request, a.heights(), || {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        });
    }

    /// Call after `Analysis::update`.
    pub fn ui(&mut self, ui: &mut Ui, plan: &mut Plan, a: &Analysis) {
        self.hover = None;
        let t = theme::of(ui.ctx());
        let mut kind = self.kind();
        self.ask(plan, a, kind, ui.ctx());
        let shown = self.worker.latest();

        ui.spacing_mut().item_spacing.y = 0.0;
        // The panel's own size: a legend that doesn't fit is cut off, not made room for.
        let whole = ui.available_rect_before_wrap();
        let bar = Rect::from_min_size(whole.min, vec2(whole.width(), ui.spacing().interact_size.y + 8.0));
        ui.advance_cursor_after_rect(whole);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 4.0))), |ui| {
            ui.shrink_clip_rect(bar);
            self.toolbar(ui, &mut kind, shown.as_deref(), &t);
        });
        ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, t.border));
        let all = Rect::from_min_max(pos2(whole.left(), (bar.bottom() + 1.0).min(whole.bottom())), whole.max);
        let mut bottom = all.bottom();
        let small = FontId::proportional(t.font_size * 0.85);
        let inside = all.x_range().shrink(6.0);
        // In a low panel the graph needs the room more than the texts under it, except for a warning.
        const LOWEST: f32 = 60.0;
        let mut lowest = LOWEST;
        let assumed = terrain_assumption(kind, has_terrain_waypoint(plan.rows()), a.terrain_off.as_ref()).map(|(text, warn)| {
            let color = if warn {
                lowest = LOWEST / 2.0;
                t.warn
            } else {
                t.text_muted
            };
            ui.painter().layout(text.into(), small.clone(), color, inside.span().max(1.0))
        });
        let assumed = assumed.filter(|g| g.size().y + 2.0 <= all.height() - lowest);
        let height = small.size * 1.35;
        let left = all.height() - LOWEST - assumed.as_ref().map_or(0.0, |g| g.size().y + 2.0);
        if let Some(s) = shown.as_ref().filter(|_| height + 6.0 <= left) {
            let r = Rect::from_x_y_ranges(inside, bottom - 4.0 - height..=bottom - 4.0);
            bottom = r.top() - 2.0;
            let note = RichText::new(&s.graph.note).font(small.clone()).color(t.text_muted);
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| ui.add(Label::new(note).truncate()));
        }
        if let Some(galley) = assumed {
            bottom -= galley.size().y + 2.0;
            ui.painter().galley(pos2(inside.min, bottom + 2.0), galley, t.text_muted);
        }
        let plot = Rect::from_min_max(all.min, pos2(all.right(), bottom.max(all.top() + lowest)));

        let empty = if home_set(plan.home()).is_none() {
            Some(tr!("Set home to draw the mission along its route."))
        } else if plan.rows().is_empty() || shown.as_ref().is_some_and(|s| s.profile.legs.is_empty()) {
            Some(tr!("Add waypoints to the mission to draw it."))
        } else {
            None
        };
        let mut lit = BTreeSet::new();
        match (empty, &shown) {
            (Some(text), _) => {
                self.view = None;
                self.let_go(plan);
                message(ui, plot, text, &t);
            }
            (None, Some(s)) if s.graph.bars.is_some() => self.bars(ui, plot, s, plan, &mut lit),
            (None, Some(s)) => self.lines(ui, plot, s, plan, &mut lit),
            (None, None) => {}
        }
        if !lit.is_empty() {
            plan.lit_legs.1 = lit;
            self.lit = true;
        } else if std::mem::take(&mut self.lit) {
            plan.lit_legs.1.clear();
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, kind: &mut GraphKind, shown: Option<&Shown>, t: &Theme) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let was = *kind;
            // Always as wide as its longest choice, as the app's.
            let font = egui::TextStyle::Button.resolve(ui.style());
            let width = |k: GraphKind| ui.painter().layout_no_wrap(k.label().into(), font.clone(), t.text).size().x;
            let widest = GraphKind::ALL.map(width).into_iter().fold(0.0, f32::max);
            egui::ComboBox::from_id_salt("graph")
                .selected_text(kind.label())
                .width(widest + 2.0 * ui.spacing().button_padding.x + ui.spacing().icon_width + 8.0)
                .truncate()
                .show_ui(ui, |ui| {
                    for k in GraphKind::ALL {
                        ui.selectable_value(kind, k, k.label()).on_hover_text(k.title());
                    }
                })
                .response
                .on_hover_text(was.title());
            if *kind != was {
                self.kind_key().set(kind);
                // Another x axis.
                if (*kind == GraphKind::Turn) != (was == GraphKind::Turn) {
                    self.view = None;
                }
                ui.ctx().request_repaint();
            }
            let Some(s) = shown else { return };
            for series in s.graph.series.iter().filter(|_| s.graph.series.len() > 1) {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 3.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, ink(series.ink, t));
                    ui.add(Label::new(series.name).extend());
                });
            }
            let status = match s.profile.status {
                _ if !s.graph.needs_ground || s.profile.legs.is_empty() => "",
                GroundStatus::Ok => "",
                GroundStatus::Loading => tr!("Looking up terrain…"),
                GroundStatus::Missing => tr!("No terrain data for part of the route (offline?)"),
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !status.is_empty() {
                    ui.add(Label::new(RichText::new(status).color(t.text_muted)).truncate());
                }
            });
        });
    }

    /// The wheel zooms around the pointer, sideways it pans; a double click shows it all.
    fn zoom(&mut self, ui: &Ui, r: &Response, axes: &Axes, least: f64) {
        if r.double_clicked() {
            self.view = None;
            ui.ctx().request_repaint();
        }
        let Some(p) = r.hover_pos().filter(|_| r.contains_pointer() && self.drag.is_none()) else {
            return;
        };
        let (pinch, wheel) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta()));
        let by = f64::from(pinch) * f64::from(wheel.y / 200.0).exp();
        let mut view = Some(axes.x);
        if (by - 1.0).abs() > 1e-6 {
            view = zoomed(axes.x, axes.f(p.x), by, least);
        }
        if wheel.x != 0.0 {
            view = view.and_then(|v| moved(v, -f64::from(wheel.x / axes.plot.width()) * (v.1 - v.0)));
        }
        if view.unwrap_or((0.0, 1.0)) != axes.x {
            self.view = view;
            ui.ctx().request_repaint();
        }
    }

    fn let_go(&mut self, plan: &mut Plan) {
        if let Some(Drag::Altitude { .. }) = self.drag.take() {
            plan.end_live();
        }
    }

    /// `held`: the altitude under the pointer (row, point), when a drag may take it.
    fn drags(&mut self, r: &Response, axes: &Axes, s: &Shown, held: Option<(usize, usize)>, plan: &mut Plan) {
        if r.drag_started_by(PointerButton::Primary) {
            self.let_go(plan);
            let uid = held.and_then(|(row, _)| s.input.rows.get(row)).map(|r| r.uid);
            let z = uid.and_then(|u| plan.rows().get(plan.row_of(u)?)).map(|r| r.item.z);
            let along = held.and_then(|(_, point)| s.profile.points.get(point)).map(|p| p.s);
            self.drag = match (along, uid, z) {
                (Some(along), Some(uid), Some(z)) => {
                    self.drags += 1;
                    if !plan.doc(MissionKind::Mission).selected().contains(&uid) {
                        plan.click(MissionKind::Mission, uid, false, false);
                    }
                    Some(Drag::Altitude {
                        uid,
                        s: along,
                        z,
                        range: axes.y,
                        // Apart from the map's and the table's.
                        live: (1 << 62) + self.drags,
                        tried: None,
                        refused: false,
                    })
                }
                _ => self.view.map(|view| Drag::Pan { view }),
            };
        }
        if !r.dragged_by(PointerButton::Primary) {
            return self.let_go(plan);
        }
        let by = r.total_drag_delta().unwrap_or_default();
        match &mut self.drag {
            Some(Drag::Pan { view }) => {
                let width = view.1 - view.0;
                self.view = moved(*view, -f64::from(by.x / axes.plot.width()) * width);
            }
            Some(Drag::Altitude {
                uid,
                z,
                range,
                live,
                tried,
                refused,
                ..
            }) => {
                let u = units::of(&r.ctx);
                let to = *z - f64::from(by.y / axes.plot.height()) * (range.1 - range.0);
                // A whole meter or foot.
                let to = u.to_si(Quantity::Alt, u.convert(Quantity::Alt, to).round());
                if !to.is_finite() || *tried == Some(to) || plan.row_of(*uid).is_none() {
                    return;
                }
                *tried = Some(to);
                let said = plan.said.len();
                if !plan.edit_point(Some(*uid), None, None, Some(to), Some(*live)) && std::mem::replace(refused, true) {
                    plan.said.truncate(said);
                }
                r.ctx.request_repaint();
            }
            None => {}
        }
    }

    fn lines(&mut self, ui: &mut Ui, rect: Rect, s: &Arc<Shown>, plan: &mut Plan, lit: &mut BTreeSet<usize>) {
        let (t, u) = (theme::of(ui.ctx()), units::of(ui.ctx()));
        let r = ui.interact(rect, ui.scope_id().with("plot"), Sense::click_and_drag());
        let range = match &self.drag {
            Some(Drag::Altitude { range, .. }) => *range,
            _ => s.range,
        };
        let axes = Axes::new(rect, self.view.unwrap_or((0.0, 1.0)), range);
        self.zoom(ui, &r, &axes, 50.0 / s.profile.length.max(50.0));

        let of = DrawnOf {
            shown: s.clone(),
            axes,
            selected: plan.doc(MissionKind::Mission).selected().clone(),
            theme: t,
            units: u,
        };
        if self.drawn.as_ref().is_none_or(|d| d.0 != of) {
            let drawn = draw(s, &axes, &u, &t, &of.selected);
            self.drawn = Some((of, drawn));
        }
        // Taken out while it is used beside `self`.
        let Some((of, d)) = self.drawn.take() else { return };
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        paint(&p, &d, &axes, &t);

        let pointer = r.hover_pos().filter(|_| r.contains_pointer() || self.drag.is_some());
        let mark = pointer.and_then(|at| d.marks.iter().rev().find(|m| m.at.distance(at) <= NEAR + 1.0));
        let from = ui.input(|i| i.pointer.press_origin()).filter(|_| r.is_pointer_button_down_on()).or(pointer);
        let near = |at: Pos2| {
            let off = |h: &(Pos2, usize, usize)| h.0.distance(at);
            d.handles.iter().filter(|h| off(h) <= NEAR).min_by(|a, b| off(a).total_cmp(&off(b)))
        };
        let handle = from.and_then(near);
        self.drags(&r, &axes, s, handle.map(|h| (h.1, h.2)), plan);

        if r.clicked()
            && let Some(at) = pointer
        {
            // A mark's item, else the nearest waypoint.
            let off = |s_m: f64| (axes.px(along(s, s_m)) - at.x).abs();
            let waypoints = s.profile.waypoints.iter().filter(|w| w.row.is_some());
            let nearest = || waypoints.min_by(|a, b| off(a.s).total_cmp(&off(b.s))).and_then(|w| w.row);
            select(ui, s, mark.map(|m| m.row).or_else(nearest), plan);
        }

        let point = match (&self.drag, pointer) {
            (Some(Drag::Altitude { s: held, .. }), _) => s.point_at(*held),
            (_, Some(at)) => s.point_at(axes.f(at.x) * s.profile.length),
            _ => None,
        };
        if let Some((k, q)) = point.and_then(|k| Some((k, s.profile.points.get(k)?))) {
            self.hover = Some(q.at);
            let leg = s.leg_of(q);
            // A jump's leg lights its jump line (by the DO_JUMP's row).
            lit.extend(leg.map(|l| l.jump.unwrap_or(l.to)));
            let x = axes.px(along(s, q.s));
            let inside = p.with_clip_rect(axes.plot.expand(5.0).intersect(p.clip_rect()));
            inside.vline(x, axes.plot.y_range(), Stroke::new(1.0, t.text_muted));
            let mut lines = Vec::new();
            if let Some(l) = leg {
                let from = l.from.map_or("H".into(), |f| (f + 1).to_string());
                let note = match l.jump {
                    Some(j) => format!(" {}", tr!("(jump, item {item})", item = j + 1)),
                    None if l.lap => format!(" {}", tr!("(loiter circle)")),
                    None => String::new(),
                };
                let s_text = XUnit::of(s.profile.length, &u).format(q.s);
                lines.push(muted_line(format!("{from} → {}{note} · {s_text}", l.to + 1), &t));
            }
            for series in &s.graph.series {
                let (v, color) = (series.values.get(k).copied().flatten(), ink(series.ink, &t));
                if let Some(v) = v.filter(|v| v.is_finite()) {
                    inside.circle(pos2(x, axes.py(v)), 4.0, color, Stroke::new(2.0, t.bg_panel));
                }
                let value = v.map_or("—".into(), |v| format_y(s.graph.y.map(quantity), v, &u));
                lines.push((Some(color), t.text, vec![(format!("{}: ", series.name), false), (value, true)]));
            }
            if s.graph.y != Some(Measure::Alt)
                && let Some(alt) = q.alt
            {
                lines.push(muted_line(tr!("Altitude {alt} MSL", alt = u.format(Quantity::Alt, alt, 0)), &t));
            }
            if let Some(h) = handle.filter(|_| self.drag.is_none()) {
                inside.circle(h.0, 5.0, t.accent, Stroke::new(2.0, t.text));
            }
            paint_tip(&p, rect, x, 10.0, lines, &t);
        }
        let cursor = match &self.drag {
            Some(Drag::Altitude { .. }) => CursorIcon::ResizeVertical,
            Some(Drag::Pan { .. }) => CursorIcon::Grabbing,
            None if handle.is_some() => CursorIcon::ResizeVertical,
            None if mark.is_some() => CursorIcon::PointingHand,
            None => CursorIcon::Crosshair,
        };
        let tip = pointer.filter(|_| self.drag.is_none()).and_then(|at| {
            let under = || d.tips.iter().rev().find(|(r, _)| r.contains(at)).map(|t| &t.1);
            mark.map(|m| &m.title).or_else(under)
        });
        let r = r.on_hover_cursor(cursor);
        if let Some(text) = tip {
            r.on_hover_text_at_pointer(text);
        }
        self.drawn = Some((of, d));
    }

    /// Bars by waypoint, evenly spaced in route order (the turn at each one).
    fn bars(&mut self, ui: &mut Ui, rect: Rect, s: &Shown, plan: &mut Plan, lit: &mut BTreeSet<usize>) {
        let (t, u) = (theme::of(ui.ctx()), units::of(ui.ctx()));
        let bars = s.graph.bars.as_deref().unwrap_or_default();
        if bars.is_empty() {
            self.let_go(plan);
            return message(ui, rect, tr!("No turns: the route needs a waypoint between two others."), &t);
        }
        let r = ui.interact(rect, ui.scope_id().with("plot"), Sense::click_and_drag());
        let n = bars.len() as f64;
        let axes = Axes::new(rect, self.view.unwrap_or((0.0, 1.0)), s.range);
        self.zoom(ui, &r, &axes, 4.0 / n);
        self.drags(&r, &axes, s, None, plan);

        let plot = axes.plot;
        let slot = (f64::from(plot.width()) / (n * (axes.x.1 - axes.x.0))) as f32;
        let center = |k: usize| axes.px((k as f64 + 0.5) / n);
        let width = (slot * 0.6).clamp(2.0, 28.0);
        let pointer = r.hover_pos().filter(|p| r.contains_pointer() && plot.x_range().contains(p.x));
        let hover = pointer.map(|p| (axes.f(p.x) * n).max(0.0) as usize).filter(|k| *k < bars.len());

        let mut d = Drawn::default();
        frame(&s.graph, &axes, &u, &t, tr!("x axis label of the turn graph" => "waypoint"), &mut d);
        if let Some(k) = hover {
            let r = Rect::from_center_size(pos2(center(k), plot.center().y), vec2(slot.max(1.0), plot.height()));
            d.back.push(Shape::rect_filled(r, 0.0, t.hover()));
        }
        let selected = plan.doc(MissionKind::Mission).selected();
        let is_selected = |row: usize| s.input.rows.get(row).is_some_and(|r| selected.contains(&r.uid));
        let every = (18.0 / slot).ceil().max(1.0) as usize;
        let zero = axes.py(0.0);
        let first = (axes.x.0 * n).floor().max(0.0) as usize;
        let end = ((axes.x.1 * n).ceil() as usize).min(bars.len());
        // Thinner than they can be drawn: one for all that share its place.
        let mut merged: Option<(i32, Rect)> = None;
        for (k, (row, value)) in bars.iter().enumerate().take(end).skip(first).filter(|b| b.1.1.is_finite()) {
            let (x, y) = (center(k), axes.py(*value));
            let bar = Rect::from_x_y_ranges(x - width / 2.0..=x + width / 2.0, y.min(zero)..=y.max(zero));
            if slot < 2.0 {
                let place = (x / 2.0).floor() as i32;
                merged = match merged {
                    Some((at, r)) if at == place => Some((at, r.union(bar))),
                    was => {
                        d.back.extend(was.map(|(_, r)| Shape::rect_filled(r, 0.0, t.accent)));
                        Some((place, bar))
                    }
                };
            } else {
                // The end away from 0 is rounded.
                let round = 4f32.min(bar.height()).min(width / 2.0) as u8;
                let corners = match *value >= 0.0 {
                    true => CornerRadius {
                        nw: round,
                        ne: round,
                        ..CornerRadius::ZERO
                    },
                    false => CornerRadius {
                        sw: round,
                        se: round,
                        ..CornerRadius::ZERO
                    },
                };
                let faint = hover.is_some_and(|h| h != k);
                let color = t.accent.gamma_multiply(if faint { 0.6 } else { 1.0 });
                d.back.push(Shape::rect_filled(bar, corners, color));
            }
            let sel = is_selected(*row);
            if k % every == 0 || sel {
                d.texts.push(Text {
                    at: pos2(x, plot.bottom() + 17.0),
                    align: Align2::CENTER_BOTTOM,
                    text: (row + 1).to_string(),
                    color: if sel { t.accent } else { t.text_muted },
                    strong: sel,
                    outlined: false,
                });
            }
        }
        d.back.extend(merged.map(|(_, r)| Shape::rect_filled(r, 0.0, t.accent)));
        ref_lines(&s.graph, &axes, &t, false, &mut d);
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        paint(&p, &d, &axes, &t);

        if let Some((k, &(row, value))) = hover.and_then(|k| Some((k, bars.get(k)?))) {
            let legs = &s.profile.legs;
            let into = legs.iter().find(|l| l.to == row);
            // On to the next waypoint, not a loiter's lap.
            let out = legs.iter().find(|l| l.from == Some(row) && !l.lap);
            lit.extend(into.iter().chain(&out).map(|l| l.to));
            self.hover = into.map(|l| l.b.at);
            let way = match value {
                v if v > 0.0 => tr!("a turn's direction, after its angle" => "right"),
                v if v < 0.0 => tr!("a turn's direction, after its angle" => "left"),
                _ => tr!("a turn's direction, after its angle" => "straight on"),
            };
            let mut lines = vec![
                muted_line(tr!("Waypoint {n}", n = row + 1), &t),
                (None, t.text, vec![(format_y(None, value.abs(), &u), true), (format!(" {way}"), false)]),
            ];
            if let (Some(a), Some(b)) = (into, out) {
                let dist = |l: &RouteLeg| u.format(Quantity::Dist, l.length(), 0);
                lines.push(muted_line(tr!("{legIn} in, {legOut} out", legIn = dist(a), legOut = dist(b)), &t));
            }
            paint_tip(&p, rect, center(k), width, lines, &t);
            if r.clicked() {
                select(ui, s, Some(row), plan);
            }
        }
        r.on_hover_cursor(match self.drag {
            Some(_) => CursorIcon::Grabbing,
            None => CursorIcon::Crosshair,
        });
    }
}

/// Select this row (as it was when the graph was made), as a click in the table does.
fn select(ui: &Ui, s: &Shown, row: Option<usize>, plan: &mut Plan) {
    let uid = row.and_then(|r| s.input.rows.get(r)).map(|r| r.uid);
    if let Some(uid) = uid.filter(|u| plan.row_of(*u).is_some()) {
        let m = ui.input(|i| i.modifiers);
        plan.click(MissionKind::Mission, uid, m.command, m.shift);
        ui.ctx().request_repaint();
    }
}

fn message(ui: &Ui, rect: Rect, text: &str, t: &Theme) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let wrap = (rect.width() - 24.0).max(1.0);
    let mut job = egui::text::LayoutJob::simple(text.into(), FontId::proportional(t.font_size), t.text_muted, wrap);
    job.halign = Align::Center;
    let galley = p.layout_job(job);
    p.galley(pos2(rect.center().x, rect.center().y - galley.size().y / 2.0), galley, t.text_muted);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use eframe::egui::{Event, Modifiers, MouseWheelUnit, TouchPhase};
    use mcs_mission::missionfile::LockAttr;

    use super::super::analysis::Rally;
    use super::*;
    use crate::heights::{FAKE_GROUND, FakeHeights};

    const SIZE: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::new(800.0, 400.0),
    };

    /// The panel in a window of its own, a mouse over it.
    struct Test {
        ctx: egui::Context,
        panel: GraphPanel,
        plan: Plan,
        a: Analysis,
        time: f64,
    }

    impl Test {
        /// `copy`: another for each test, for settings of its own.
        fn new(copy: &str, kind: GraphKind, plan: Plan) -> Self {
            let ctx = egui::Context::default();
            theme::set_fonts(&ctx);
            let panel = GraphPanel {
                copy: copy.into(),
                ..Default::default()
            };
            panel.kind_key().set(&kind);
            let a = Analysis::new(Arc::new(FakeHeights), &crate::mission::waker(&ctx));
            let mut t = Self {
                ctx,
                panel,
                plan,
                a,
                time: 0.0,
            };
            t.settle();
            t
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(SIZE),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.clone().run_ui(input, |ui| {
                self.a.update(
                    &self.plan,
                    None,
                    Rally::Plan,
                    &crate::mission::lengths(ui.ctx()),
                    &crate::mission::waker(ui.ctx()),
                );
                self.panel.ui(ui, &mut self.plan, &self.a);
            });
            out.textures_delta.clear();
        }

        /// Frames until the ground is known and drawn.
        fn settle(&mut self) {
            for _ in 0..500 {
                self.frame(Vec::new());
                let newest = self.panel.input.as_ref().map(|i| &i.1);
                let done = self.panel.worker.latest().is_some_and(|s| {
                    s.profile.status == GroundStatus::Ok
                        && newest.is_some_and(|i| Arc::ptr_eq(i, &s.input))
                        && s.graph.bars.is_some() == (self.panel.kind() == GraphKind::Turn)
                });
                if done && !self.a.ground().loading {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            self.frame(Vec::new());
        }

        fn to(&mut self, p: Pos2) {
            self.frame(vec![Event::PointerMoved(p)]);
        }

        /// Press at the first point, go through the others, let go at the last.
        fn go(&mut self, path: &[Pos2]) {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.to(path[0]);
            self.frame(vec![button(path[0], true)]);
            for p in &path[1..] {
                self.to(*p);
            }
            self.frame(vec![button(path[path.len() - 1], false)]);
            self.frame(Vec::new());
            self.time += 1.0;
        }

        fn handle(&self, row: usize) -> Pos2 {
            let d = &self.panel.drawn.as_ref().unwrap().1;
            d.handles.iter().find(|h| h.1 == row).unwrap().0
        }

        fn alt(&self, row: usize) -> f64 {
            self.plan.rows()[row].item.z
        }
    }

    /// Three waypoints 100 m above a home on the made-up ground.
    fn plan() -> Plan {
        let mut p = Plan::default();
        p.set_home(41.0, -87.0, Some(FAKE_GROUND), None);
        for (lat, lon) in [(41.0, -86.99), (41.01, -86.99), (41.01, -87.0)] {
            let uid = p.add_waypoint(lat, lon, true);
            p.edit_point(Some(uid), None, None, Some(100.0), None);
        }
        p.unselect_all();
        p
    }

    #[test]
    fn pointing_reads_the_graph_and_marks_the_map() {
        let mut t = Test::new("point", GraphKind::Agl, plan());
        assert!(t.panel.hover.is_none());
        t.to(t.handle(1) - vec2(20.0, 0.0));
        let at = t.panel.hover.unwrap();
        assert!(at.0 > 41.0 && at.0 < 41.01 && (at.1 + 86.99).abs() < 1e-6, "{at:?}");
        assert_eq!(t.plan.lit_legs.1, BTreeSet::from([1]));
        t.to(pos2(-50.0, -50.0));
        t.frame(vec![Event::PointerGone]);
        assert!(t.panel.hover.is_none() && t.plan.lit_legs.1.is_empty());
    }

    #[test]
    fn a_click_selects_the_nearest_waypoint() {
        let mut t = Test::new("click", GraphKind::HomeDist, plan());
        let d = &t.panel.drawn.as_ref().unwrap().0;
        let second = d.axes.px(2.0 / 3.0);
        t.go(&[pos2(second + 30.0, 200.0)]);
        assert_eq!(t.plan.selected().iter().copied().collect::<Vec<_>>(), [t.plan.uid(1)]);

        let mut t = Test::new("click-bar", GraphKind::Turn, plan());
        t.go(&[pos2(LEFT + 20.0, 200.0)]);
        assert_eq!(t.plan.selected().iter().copied().collect::<Vec<_>>(), [t.plan.uid(0)]);
        assert_eq!(t.plan.lit_legs.1, BTreeSet::from([0, 1]), "its legs in and out");
    }

    #[test]
    fn an_altitude_is_dragged_in_one_step() {
        for (copy, kind) in [("drag-agl", GraphKind::Agl), ("drag-alt", GraphKind::Alt)] {
            let mut t = Test::new(copy, kind, plan());
            let from = t.handle(1);
            t.go(&[from, from - vec2(0.0, 20.0), from - vec2(3.0, 40.0)]);
            let up = t.alt(1);
            assert!(up > 100.0 && up.fract() == 0.0, "{up}");
            assert_eq!((t.alt(0), t.alt(2)), (100.0, 100.0));
            t.plan.undo();
            assert_eq!(t.alt(1), 100.0, "one step");
            // Two drags are two steps.
            t.settle();
            for _ in 0..2 {
                let from = t.handle(1);
                t.go(&[from, from - vec2(0.0, 20.0), from - vec2(0.0, 30.0)]);
                t.settle();
            }
            let last = t.alt(1);
            t.plan.undo();
            assert!(t.alt(1) > 100.0 && t.alt(1) < last);
        }
    }

    #[test]
    fn locks_hold_while_dragging() {
        let mut p = plan();
        let uid = p.uid(1);
        p.set_lock(&BTreeSet::from([uid]), LockAttr::Alt, true);
        let mut t = Test::new("lock", GraphKind::Alt, p);
        let d = &t.panel.drawn.as_ref().unwrap().1;
        assert_eq!(d.handles.iter().map(|h| h.1).collect::<Vec<_>>(), [0, 2]);
        // The leg's climb angle and both its other ends are locked: refused, said once.
        t.plan.set_lock(&BTreeSet::from([t.plan.uid(2)]), LockAttr::Aoc, true);
        t.plan.set_lock(&BTreeSet::from([t.plan.uid(2), uid]), LockAttr::Pos, true);
        t.settle();
        t.plan.said.clear();
        let from = t.handle(2);
        t.go(&[from, from - vec2(0.0, 20.0), from - vec2(0.0, 40.0), from - vec2(0.0, 60.0)]);
        assert_eq!((t.alt(1), t.alt(2)), (100.0, 100.0));
        assert_eq!(t.plan.said.len(), 1, "{:?}", t.plan.said);
    }

    #[test]
    fn the_wheel_zooms_and_a_drag_pans() {
        let mut t = Test::new("zoom", GraphKind::Agl, plan());
        let at = pos2(400.0, 150.0);
        t.to(at);
        for _ in 0..10 {
            t.frame(vec![Event::MouseWheel {
                source: egui::MouseWheelSource::Unknown,
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 40.0),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }]);
        }
        // The wheel runs out.
        for _ in 0..20 {
            t.frame(Vec::new());
        }
        let (a, b) = t.panel.view.unwrap();
        assert!(a > 0.0 && b < 1.0 && b - a < 0.5, "{a} {b}");
        t.go(&[at, at + vec2(50.0, 0.0), at + vec2(100.0, 0.0)]);
        let (c, d) = t.panel.view.unwrap();
        assert!(c < a && ((d - c) - (b - a)).abs() < 1e-9, "the ground follows the pointer");
        t.go(&[at]);
        t.time -= 0.95;
        t.go(&[at]);
        assert!(t.panel.view.is_none());
        // The place under the pointer stays; never out of the axis.
        let v = zoomed((0.0, 1.0), 0.25, 2.0, 0.01).unwrap();
        assert!((v.0 - 0.125).abs() < 1e-9 && (v.1 - 0.625).abs() < 1e-9);
        assert!(zoomed(v, 0.3, 0.1, 0.01).is_none() && moved((0.2, 0.4), f64::NAN).is_none());
        assert_eq!(moved((0.75, 1.0), 5.0), Some((0.75, 1.0)));
    }

    #[test]
    fn odd_plans_draw_without_trouble() {
        let mut home_only = Plan::default();
        home_only.set_home(41.0, -87.0, None, None);
        let mut one = home_only_and(&[(41.0, -87.0)]);
        let uid = one.uid(0);
        one.edit_point(Some(uid), None, None, Some(-1e9), None);
        let mut nan = home_only_and(&[(41.0, -86.9), (41.1, -86.9)]);
        let uid = nan.uid(0);
        nan.update(MissionKind::Mission, uid, None, |it| it.z = f64::NAN);
        for (n, plan) in [Plan::default(), home_only, one, nan].iter().enumerate() {
            for k in GraphKind::ALL {
                let mut copy = Plan::default();
                copy.open(plan.file(), None);
                let mut t = Test::new(&format!("odd{n}{k:?}"), k, copy);
                t.go(&[pos2(300.0, 200.0), pos2(350.0, 100.0), pos2(900.0, 900.0)]);
                t.go(&[pos2(60.0, 60.0)]);
                assert!(n > 1 || t.panel.hover.is_none());
            }
        }
    }

    fn home_only_and(points: &[(f64, f64)]) -> Plan {
        let mut p = Plan::default();
        p.set_home(41.0, -87.0, Some(FAKE_GROUND), None);
        for (lat, lon) in points {
            p.add_waypoint(*lat, *lon, true);
        }
        p
    }

    #[test]
    fn a_column_keeps_its_ends_and_extremes() {
        let ys = [5.0, 1.0, 3.0, 9.0, 4.0];
        let line = thinned(ys.iter().enumerate().map(|(i, y)| pos2(10.0 + i as f32 * 0.1, *y)).chain([pos2(12.0, 0.0)]));
        assert_eq!(line.iter().map(|p| p.y).collect::<Vec<_>>(), [5.0, 1.0, 9.0, 4.0, 0.0]);
        assert!(thinned(std::iter::empty()).is_empty());
    }

    /// 10,000 waypoints: worked out once, and few shapes.
    #[test]
    fn a_large_mission_stays_light() {
        let points: Vec<(f64, f64)> = (0..10_000)
            .map(|i| (41.0 + f64::from(i % 100) * 0.001, -87.0 + f64::from(i / 100) * 0.002))
            .collect();
        let file = {
            let mut one = home_only_and(&points[..1]).file();
            let row = one.mission[0].clone();
            one.mission = points
                .iter()
                .map(|(lat, lon)| {
                    let mut r = row.clone();
                    (r.item.x, r.item.y) = (*lat, *lon);
                    r
                })
                .collect();
            one
        };
        for k in GraphKind::ALL {
            let mut plan = Plan::default();
            plan.open(file.clone(), None);
            let mut t = Test::new(&format!("large{k:?}"), k, plan);
            let start = std::time::Instant::now();
            for i in 0..20u8 {
                t.to(pos2(100.0 + f32::from(i) * 20.0, 150.0));
            }
            eprintln!("{k:?}: {:?} a frame", start.elapsed() / 20);
            if let Some((_, d)) = &t.panel.drawn {
                assert!(d.back.len() + d.top.len() + d.texts.len() + d.marks.len() < 15_000, "{k:?}: {}", d.back.len());
                let points: usize = d.back.iter().map(|s| if let Shape::Path(p) = s { p.points.len() } else { 0 }).sum();
                assert!(points < 4 * 800, "{k:?}: {points}");
            }
            assert!(t.panel.hover.is_some(), "{k:?}");
        }
    }
}
