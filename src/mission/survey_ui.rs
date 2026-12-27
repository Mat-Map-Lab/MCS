//! Survey mode of the Mission panel (src/panels/plan/SurveyPanel.tsx): the survey areas, and the
//! one editor for a survey's settings. In the mission a survey is one block of rows, made again by
//! `Plan` with every change here. The area is drawn and edited on the map.

use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Align2, Color32, ComboBox, FontId, Grid, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2};
use mcs_mission::MissionKind;
use mcs_mission::mission_commands::PLANE;
use mcs_mission::missionfile::{RingOrder, RingTurn, Survey, SurveyCircle, SurveyLine, SurveyPattern, SurveySettings, SurveyStart};

use super::gcs_ui::{position_input, toggle};
use super::geo::{distance_m, wrap_lon};
use super::overlay_ui::{FONT, empty, plural, rich};
use super::survey::{
    MAX_LAPS, MAX_RADIUS, MAX_SKIP, MAX_TURN_RADIUS, MAX_WIDTH, MIN_RADIUS, MIN_SPACING, MIN_TURN_RADIUS, MIN_WIDTH, Point, SECTOR_PASSES, area_m2, ends_only,
    flies_pattern, is_grid, is_loiter_track, is_rings, is_search, longest_edge_angle, start_corner_names,
};
use super::survey_rows::{self, AreaSource, FencePolygon};
use crate::plan::{ABSOLUTE, DEFAULT_ALT, DEFAULT_FRAME, Plan, RELATIVE, TERRAIN, is_inclusion, is_vertex};
use crate::theme;
use crate::units::{self, Input, Quantity, Units, parse_number, trimmed};

const MISSION: MissionKind = MissionKind::Mission;
/// A new circle, in `Plan::survey_pick`.
const NEW: u32 = 0;
const LIST: f32 = 150.0;
const ROW: f32 = 24.0;
/// Wheel ticks less than this apart (s) are one undo step.
const WHEEL_BURST: f64 = 1.0;

/// In the order offered, with their tooltips.
const PATTERNS: [(SurveyPattern, &str, &str); 10] = [
    (
        SurveyPattern::Lines,
        "Lines",
        "Parallel lines across the area, flown back and forth (lawnmower)",
    ),
    (SurveyPattern::Crosshatch, "Crosshatch", "The lines, then a second set at 90° to them"),
    (SurveyPattern::Zigzag, "Zigzag", "Diagonal legs from side to side, with one waypoint per turn"),
    (
        SurveyPattern::Concentric,
        "Concentric",
        "Rings inside the boundary, each `spacing` inside the last",
    ),
    (
        SurveyPattern::Spiral,
        "Spiral",
        "One continuous path winding in from the boundary (or out to it), without closing each ring",
    ),
    (
        SurveyPattern::Sector,
        "Sector",
        "Sector search: passes through the area's center at even angles, starting and ending there",
    ),
    (
        SurveyPattern::Square,
        "Expanding square",
        "Expanding square search: from the area's center outward in legs of 1, 1, 2, 2, 3, 3… spacings with 90° turns, until a leg would leave the area",
    ),
    (
        SurveyPattern::Loops,
        "Loops",
        "Circles across the strip, one after the other along the line, to look at each stretch from all sides",
    ),
    (
        SurveyPattern::Racetrack,
        "Racetrack",
        "A half-turn loiter at each end of the line, joined by legs that follow the line the turn radius to either side (a waypoint at each bend): each \
         loiter entered on its circle and left on its tangent, lapped with DO_JUMP",
    ),
    (
        SurveyPattern::Figure8,
        "Figure 8",
        "A loiter at each end of the line, turning opposite ways, joined by legs that cross between them (from one end of the line to the other: bends \
         are not followed): each loiter entered on its circle and left on its tangent, lapped with DO_JUMP",
    ),
];

const FRAMES: [(u8, &str); 3] = [(RELATIVE, "Relative"), (ABSOLUTE, "Absolute (AMSL)"), (TERRAIN, "Terrain")];

// ---------------------------------------------------------------- selecting, drawing, picking

/// Select a survey; one whose area was being drawn stops being drawn.
pub fn select(plan: &mut Plan, id: u32) {
    plan.survey_drawing = plan.survey_drawing.filter(|d| *d == id);
    plan.survey = Some(id);
}

/// Clicks add corners to this one (None: no more). One thing at a time: corners or a center.
pub fn draw(plan: &mut Plan, id: Option<u32>) {
    plan.survey_drawing = id;
    if id.is_some() {
        (plan.survey_pick, plan.gcs_pick) = (None, None);
    }
}

fn pick(plan: &mut Plan, target: u32) {
    let on = plan.survey_pick != Some(target);
    plan.survey_pick = on.then_some(target);
    plan.gcs_pick = None;
    if on {
        plan.survey_drawing = None;
    }
}

/// What named a survey that is gone (deleted, undone) lets go of it.
fn settle(plan: &mut Plan) {
    let gone = |id: Option<u32>| id.is_some_and(|id| plan.survey_of(id).is_none());
    let (selected, drawing, picking) = (gone(plan.survey), gone(plan.survey_drawing), gone(plan.survey_pick.filter(|p| *p != NEW)));
    if selected {
        plan.survey = plan.surveys().first().map(|v| v.id);
    }
    if drawing {
        plan.survey_drawing = None;
    }
    if picking {
        plan.survey_pick = None;
    }
}

pub fn add(plan: &mut Plan, points: Vec<Point>, line: bool) -> u32 {
    let make = if line { survey_rows::new_line_survey } else { survey_rows::new_survey };
    let v = make(plan.surveys(), points, DEFAULT_ALT.get(), DEFAULT_FRAME.get());
    let id = v.id;
    plan.edit_surveys(None, |all| all.push(v));
    select(plan, id);
    id
}

/// The fence's polygons and the overlays' shapes a survey can start from.
fn sources(plan: &Plan) -> Vec<AreaSource> {
    let mut polygons: Vec<FencePolygon> = Vec::new();
    for r in plan.doc(MissionKind::Fence).rows().iter().filter(|r| is_vertex(r.item.command)) {
        let Some(key) = r.poly else { continue };
        let at = [r.item.x, r.item.y];
        match polygons.last_mut().filter(|p| p.key == key) {
            Some(p) => p.vertices.push(at),
            None => polygons.push(FencePolygon {
                key,
                inclusion: is_inclusion(r.item.command),
                vertices: vec![at],
            }),
        }
    }
    let mut all = survey_rows::fence_areas(&polygons);
    all.extend(survey_rows::overlay_areas(&plan.overlays));
    all
}

/// The toolbar's part after the mode switch.
pub fn toolbar(ui: &mut Ui, plan: &mut Plan) {
    settle(plan);
    let hint = "Start a survey area: click the map for each corner, then Finish (or Esc)";
    if ui.button("+ Survey polygon").on_hover_text(hint).clicked() {
        let id = add(plan, Vec::new(), false);
        draw(plan, Some(id));
    }
    let picking = plan.survey_pick == Some(NEW);
    let hint = if picking {
        "Click the MISSION map or a 3D map's terrain to place its center (Esc cancels)"
    } else {
        "Survey circle: click its center, then drag its edge or type the radius; a click on an area selects it"
    };
    if toggle(ui, picking, "+ Survey circle", hint) {
        pick(plan, NEW);
    }
    let hint = "Start a survey line: click the map along a road, river or shore, then Finish (or Esc)";
    if ui.button("+ Survey line").on_hover_text(hint).clicked() {
        let id = add(plan, Vec::new(), true);
        draw(plan, Some(id));
    }
    new_from_shape(ui, plan);
    ui.separator();
    let (undo, redo) = (plan.doc(MISSION).can_undo(), plan.doc(MISSION).can_redo());
    let hint = "Undo (Ctrl+Z): survey edits and their waypoints go back together";
    let r = ui.add_enabled(undo, egui::Button::new("↶ Undo"));
    if r.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
        plan.undo(MISSION);
    }
    let r = ui.add_enabled(redo, egui::Button::new("↷ Redo"));
    if r.on_hover_text("Redo (Ctrl+Y)").on_disabled_hover_text("Redo (Ctrl+Y)").clicked() {
        plan.redo(MISSION);
    }
}

fn new_from_shape(ui: &mut Ui, plan: &mut Plan) {
    use mcs_mission::kml::Shape;
    let overlay = plan.overlays.iter().flat_map(|o| &o.shapes).any(|s| match s {
        Shape::Polygon { .. } => true,
        Shape::Line { points, .. } => points.len() >= 2,
        Shape::Point { .. } => false,
    });
    // A polygon's rows say how many corners it has.
    let any = overlay
        || plan
            .doc(MissionKind::Fence)
            .rows()
            .iter()
            .any(|r| is_vertex(r.item.command) && r.item.param1 >= 3.0);
    let mut chosen = None;
    // With its size said first, it goes to the next line where there is no room.
    ui.allocate_ui(vec2(148.0, ui.spacing().interact_size.y), |ui| {
        if !any {
            ui.disable();
        }
        let r = ComboBox::from_id_salt("from shape")
            .width(140.0)
            .truncate()
            .selected_text("New from a shape…")
            .show_ui(ui, |ui| {
                for s in sources(plan) {
                    if ui.selectable_label(false, &s.label).clicked() {
                        chosen = Some(s);
                    }
                }
            });
        let hint = "Start a survey from a fence polygon, or a KML overlay's polygon or line (it is copied: changing one doesn't change the other)";
        r.response
            .on_hover_text(hint)
            .on_disabled_hover_text("No fence polygons, KML overlay polygons or lines to start from");
    });
    if let Some(s) = chosen {
        add(plan, s.area, s.line);
        plan.fit = Some(Vec::new());
    }
}

// ---------------------------------------------------------------- the panel

/// What of a survey takes working out, kept until the plan changes.
struct Facts {
    of: (u64, Option<u64>, u32),
    /// m².
    area: f64,
    longest: Option<f64>,
    corners: Vec<&'static str>,
    waypoints: usize,
    passes: usize,
    /// m.
    length: f64,
    line_length: Option<f64>,
    problem: Option<String>,
    /// Its rows in the mission, counted from 1.
    rows: Option<(usize, usize)>,
}

/// Lines, whose turns from one to the next a plane can fly as loiters.
fn between_lines(p: SurveyPattern) -> bool {
    matches!(p, SurveyPattern::Lines | SurveyPattern::Crosshatch)
}

/// A plane can fly its loops, its rings over a circle, or its turns between lines as loiters.
fn can_loiter(v: &Survey, family: u8) -> bool {
    let p = v.settings.pattern;
    family == PLANE && (p == SurveyPattern::Loops || between_lines(p) || (is_rings(p) && v.circle.is_some()))
}

fn length_of(points: &[Point]) -> f64 {
    points.array_windows().map(|[a, b]| distance_m((a[0], a[1]), (b[0], b[1]))).sum()
}

impl Facts {
    fn new(v: &Survey, plan: &Plan) -> Self {
        let rows = plan.rows();
        let path = survey_rows::path_of(v, plan.home(), rows, plan.doc(MISSION).anchor);
        let count = rows.iter().filter(|r| r.survey == Some(v.id)).count();
        Self {
            of: (plan.revision, plan.draft_revision(), v.id),
            area: area_m2(&v.area),
            longest: longest_edge_angle(&v.area),
            corners: start_corner_names(&v.area, &v.settings),
            // Of loiters, only the waypoints between them count.
            waypoints: if can_loiter(v, plan.family) && v.settings.loiter_turns {
                rows.iter().filter(|r| r.survey == Some(v.id) && r.item.command == 16).count()
            } else {
                path.points.len()
            },
            passes: path.passes,
            length: length_of(&path.points),
            line_length: v.line.as_ref().map(|l| length_of(&l.points)),
            problem: path.problem.clone(),
            rows: survey_rows::block_start(rows, v.id).map(|at| (at + 1, at + count)),
        }
    }
}

#[derive(Default)]
pub struct SurveyPanel {
    facts: Option<Facts>,
    /// The survey the editor showed last.
    shown: Option<u32>,
}

impl SurveyPanel {
    /// Everything below the toolbar.
    pub fn ui(&mut self, ui: &mut Ui, plan: &mut Plan) {
        settle(plan);
        let all = ui.available_rect_before_wrap();
        let mut main = all;
        if !plan.surveys().is_empty() {
            let (left, right) = all.split_left_right_at_x(all.left() + LIST.min(all.width() / 2.0));
            main = right;
            ui.painter()
                .vline(left.right() - 0.5, left.y_range(), Stroke::new(1.0, theme::of(ui.ctx()).border));
            ui.scope_builder(UiBuilder::new().max_rect(left.with_max_x(left.right() - 1.0)), |ui| list(ui, plan));
        }
        // The one shown before is drawn once more when another is chosen: what was being typed in
        // it counts.
        let last = self.shown.filter(|id| plan.survey_of(*id).is_some());
        let id = if self.shown == plan.survey { plan.survey } else { last.or(plan.survey) };
        if self.shown != plan.survey {
            self.shown = plan.survey;
            ui.ctx().request_repaint();
        }
        ui.scope_builder(UiBuilder::new().max_rect(main), |ui| {
            let Some(v) = id.and_then(|id| plan.shown_survey(id)).cloned() else {
                let rest = " and click the map for each corner of the area, or start from a fence or KML polygon. \
                            Once it has 3 corners it is in the mission; pick a pattern, spacing and altitude.";
                return empty(ui, &[("No surveys. ", false), ("+ Survey polygon", true), (rest, false)]);
            };
            if self.facts.as_ref().is_none_or(|f| f.of != (plan.revision, plan.draft_revision(), v.id)) {
                self.facts = Some(Facts::new(&v, plan));
            }
            let Some(facts) = &self.facts else { return };
            egui::ScrollArea::both().id_salt(("survey", v.id)).auto_shrink(false).show(ui, |ui| {
                // What wraps does so at the panel's edge, whatever is wider beside it.
                let right = ui.max_rect().left() + main.width() - 8.0;
                ui.style_mut().override_font_id = Some(FontId::proportional(FONT));
                editor(ui, plan, &v, facts, right);
                summary(ui, &v, facts, right);
            });
        });
    }
}

fn list(ui: &mut Ui, plan: &mut Plan) {
    let t = theme::of(ui.ctx());
    let (mut chosen, mut gone) = (None, None);
    egui::ScrollArea::vertical().id_salt("surveys").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for v in plan.surveys() {
            let active = plan.survey == Some(v.id);
            let added = survey_rows::block_start(plan.rows(), v.id).is_some();
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let (name_at, delete_at) = r.split_left_right_at_x(r.right() - 24.0);
            let id = ui.scope_id().with(("survey", v.id));
            let name = ui.interact(name_at, id, Sense::click());
            let delete = ui.interact(delete_at, id.with("delete"), Sense::click());
            let p = ui.painter();
            if active {
                p.rect_filled(r, 0.0, t.bg_raised);
            }
            let dot = egui::pos2(r.left() + 12.0, r.center().y);
            if added {
                p.circle_filled(dot, 4.0, t.survey);
            } else {
                let round: Vec<egui::Pos2> = (0..=16)
                    .map(|k| dot + 3.5 * egui::Vec2::angled(k as f32 * std::f32::consts::TAU / 16.0))
                    .collect();
                p.extend(egui::Shape::dashed_line(&round, Stroke::new(1.0, t.text_muted), 2.0, 2.0));
            }
            let size = t.font_size;
            let (font, color) = if active {
                (theme::semibold(size), t.accent)
            } else {
                (FontId::proportional(size), t.text)
            };
            let mut job = egui::text::LayoutJob::simple_singleline(v.name.clone(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(name_at.right() - dot.x - 10.0);
            let text = p.layout_job(job);
            p.galley(egui::pos2(dot.x + 10.0, r.center().y - text.size().y / 2.0), text, color);
            let color = if delete.hovered() { t.text } else { t.text_muted };
            p.text(delete_at.center(), Align2::CENTER_CENTER, "✕", FontId::proportional(size), color);
            if name.clicked() {
                chosen = Some(v.id);
            }
            if delete.clicked() {
                gone = Some(v.id);
            }
            name.on_hover_text(if added {
                "In the mission"
            } else if v.line.is_some() {
                "Not in the mission until it has a path (at least 2 points)"
            } else {
                "Not in the mission until it has a path (at least 3 corners)"
            });
            delete.on_hover_text("Delete the survey and its waypoints (Undo brings them back)");
        }
    });
    if let Some(id) = chosen {
        select(plan, id);
    }
    if let Some(id) = gone {
        plan.remove_survey(id);
        settle(plan);
    }
}

// ---------------------------------------------------------------- number fields

/// A number of a survey, typed or stepped by the wheel while it has the focus.
struct Num {
    q: Option<Quantity>,
    decimals: usize,
    /// In SI.
    range: (f64, f64),
    step: f64,
    /// The step grows with the value: about 1 % of it.
    scaled: bool,
    /// Degrees: wraps round at 360.
    wraps: bool,
}

/// One undo step's key.
fn live_key(id: egui::Id) -> u64 {
    let mut h = DefaultHasher::new();
    ("survey", id).hash(&mut h);
    h.finish()
}

impl Num {
    fn length(least: f64, most: f64) -> Self {
        Self {
            q: Some(Quantity::Short),
            decimals: 1,
            range: (least, most),
            step: 1.0,
            scaled: true,
            wraps: false,
        }
    }

    fn speed() -> Self {
        Self {
            q: Some(Quantity::Speed),
            ..Self::length(0.0, f64::INFINITY)
        }
    }

    fn altitude() -> Self {
        Self {
            q: Some(Quantity::Alt),
            ..Self::length(f64::NEG_INFINITY, f64::INFINITY)
        }
    }

    fn degrees(decimals: usize, step: f64) -> Self {
        Self {
            q: None,
            decimals,
            step,
            scaled: false,
            wraps: true,
            ..Self::length(f64::NEG_INFINITY, f64::INFINITY)
        }
    }

    fn whole(most: f64) -> Self {
        Self {
            q: None,
            decimals: 0,
            scaled: false,
            ..Self::length(0.0, most)
        }
    }

    fn settled(&self, v: f64) -> f64 {
        let v = v.clamp(self.range.0, self.range.1);
        if self.wraps { v.rem_euclid(360.0) } else { v }
    }

    /// `put` stores the new value in the survey.
    fn ui(&self, ui: &mut Ui, plan: &mut Plan, survey: u32, (name, si): (&str, f64), hint: &str, put: impl Fn(&mut Survey, f64)) {
        let units = units::of(ui.ctx());
        let shown = |si: f64| self.q.map_or(si, |q| units.convert(q, si));
        let mut v = si;
        let input = self.q.map_or_else(Input::plain, Input::new).decimals(self.decimals).width(62.0);
        let r = input.range(self.range.0, self.range.1).ui(ui, (survey, name), &mut v);
        if r.changed() {
            let v = self.settled(v);
            plan.edit_survey(survey, None, |s| put(s, v));
        }
        if r.has_focus() && r.contains_pointer() {
            for (up, modifiers) in units::wheel_ticks(ui) {
                // From a number typed and not yet taken, else from the exact value.
                let old = trimmed(shown(v), self.decimals);
                let draft: Option<String> = ui.data(|d| d.get_temp(r.id));
                let typed = draft.filter(|t| t.trim() != old).and_then(|t| parse_number(&t));
                let from = typed.unwrap_or(shown(v));
                let to = units::wheeled(from, self.step, self.scaled, up, modifiers);
                v = self.settled(self.q.map_or(to, |q| units.to_si(q, to)));
                if !v.is_finite() {
                    break;
                }
                let (at, now) = (r.id.with("wheel"), ui.input(|i| i.time));
                let last: Option<f64> = ui.data(|d| d.get_temp(at));
                if last.is_none_or(|l| now - l > WHEEL_BURST) {
                    plan.end_live();
                }
                plan.edit_survey(survey, Some(live_key(r.id)), |s| put(s, v));
                ui.data_mut(|d| {
                    d.insert_temp(at, now);
                    // Taken already: leaving the field doesn't take it again.
                    d.insert_temp(r.id, trimmed(shown(v), self.decimals));
                });
            }
        }
        r.on_hover_text(hint);
    }
}

// ---------------------------------------------------------------- the editor

/// A drop-down as wide as its widest choice. The one chosen now.
fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: T, all: &[(T, String)], hint: &str) -> Option<T> {
    let font = FontId::proportional(FONT);
    let wide = |s: &String| ui.painter().layout_no_wrap(s.clone(), font.clone(), Color32::WHITE).size().x;
    let width = all.iter().map(|(_, s)| wide(s)).fold(0.0, f32::max) + 34.0;
    let text = all.iter().find(|(v, _)| *v == now).map_or("", |(_, s)| s.as_str());
    let mut chosen = None;
    let r = ComboBox::from_id_salt(id).width(width).selected_text(text).show_ui(ui, |ui| {
        for (v, name) in all {
            if ui.selectable_label(*v == now, name).clicked() && *v != now {
                chosen = Some(*v);
            }
        }
    });
    r.response.on_hover_text(hint);
    chosen
}

/// The pattern's switch: one row of joined buttons, that breaks where there is no room.
fn patterns(ui: &mut Ui, v: &Survey, right: f32) -> Option<SurveyPattern> {
    const HEIGHT: f32 = 22.0;
    let t = theme::of(ui.ctx());
    let room = right - ui.cursor().left();
    // Laid out first: a grid gives a row the height it asks for at once, not what it wraps to.
    let (mut at, mut size) = (egui::Vec2::ZERO, vec2(0.0, HEIGHT));
    let mut buttons = Vec::new();
    for (p, name, hint) in PATTERNS.into_iter().filter(|p| flies_pattern(v, p.0)) {
        // Room for the bold name always: it never changes size.
        let bold = ui.painter().layout_no_wrap(name.into(), theme::bold(FONT), Color32::BLACK);
        let width = bold.size().x + 20.0;
        if at.x > 0.0 && at.x + width > room {
            at = vec2(0.0, at.y + HEIGHT + 2.0);
        }
        buttons.push((p, name, hint, bold, at, width));
        at.x += width;
        size = size.max(vec2(at.x, at.y + HEIGHT));
    }
    let (all, _) = ui.allocate_exact_size(size + vec2(1.0, 0.0), Sense::hover());
    let mut chosen = None;
    for (p, name, hint, bold, at, width) in buttons {
        let r = egui::Rect::from_min_size(all.min + at, vec2(width, HEIGHT));
        let response = ui.interact(r, ui.scope_id().with(("pattern", v.id, name)), Sense::click());
        let active = v.settings.pattern == p;
        let painter = ui.painter();
        let fill = if active { t.survey } else { Color32::TRANSPARENT };
        let border = if response.hovered() { t.accent } else { t.border };
        // Joined: neighbors share a border.
        painter.rect(r.with_max_x(r.right() + 1.0), 0.0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        if active {
            let text = Align2::CENTER_CENTER.align_size_within_rect(bold.size(), r).min;
            painter.galley(text, bold, Color32::BLACK);
        } else {
            painter.text(r.center(), Align2::CENTER_CENTER, name, FontId::proportional(FONT), t.text);
        }
        if response.on_hover_text(hint).clicked() && !active {
            chosen = Some(p);
        }
    }
    chosen
}

/// Adding corners on or off, with room for either name.
fn corners_button(ui: &mut Ui, on: bool, line: bool) -> bool {
    let t = theme::of(ui.ctx());
    let names = if line {
        ["Add points", "Finish points"]
    } else {
        ["Add corners", "Finish corners"]
    };
    let hint = match (on, line) {
        (true, true) => "Stop adding points (Esc)",
        (true, false) => "Stop adding corners (Esc)",
        (false, true) => {
            "Click the map to add points at the end of this line (drag a point to move it; ⊕ on the line inserts one; right-click a point to delete it)"
        }
        (false, false) => {
            "Click the map to add corners at the end of this area (drag a corner to move it; ⊕ on an edge inserts one; right-click a corner to delete it)"
        }
    };
    let wide = |s: &str| ui.painter().layout_no_wrap(s.into(), FontId::proportional(FONT), t.text).size().x;
    let width = names.map(wide).into_iter().fold(0.0, f32::max) + 2.0 * ui.spacing().button_padding.x + 2.0;
    let mut text = egui::RichText::new(if on { names[1] } else { names[0] });
    let mut stroke = Stroke::new(1.0, t.border);
    if on {
        (text, stroke) = (text.color(t.accent), Stroke::new(1.0, t.accent));
    }
    let button = egui::Button::new(text)
        .fill(if on { t.accent_dim } else { t.bg_raised })
        .stroke(stroke)
        .min_size(vec2(width, 0.0));
    ui.add(button).on_hover_text(hint).clicked()
}

/// Every setting of one survey (the only editor for them).
fn editor(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts, right: f32) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        let grid = Grid::new(("survey form", v.id)).num_columns(2).spacing(vec2(10.0, 4.0));
        grid.show(ui, |ui| {
            area_rows(ui, plan, v, facts);
            ui.weak("Pattern");
            if let Some(p) = patterns(ui, v, right) {
                plan.edit_survey(v.id, None, |s| {
                    s.settings.pattern = p;
                    // Its width is two of its loiters': no wider, or tighter, than ArduPlane flies them.
                    if is_loiter_track(p) {
                        survey_rows::set_line(s, |l| l.width = l.width.clamp(2.0 * MIN_TURN_RADIUS, 2.0 * MAX_TURN_RADIUS));
                    }
                });
            }
            ui.end_row();
            loiter_rows(ui, plan, v);
            pattern_rows(ui, plan, v, facts);
            start_rows(ui, plan, v, facts);
            height_rows(ui, plan, v);
        });
    });
}

fn area_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts) {
    let units = units::of(ui.ctx());
    let short = units.label(Quantity::Short);

    ui.weak("Name");
    let id = ui.scope_id().with(("survey name", v.id));
    let mut name = v.name.clone();
    let r = ui.add(TextEdit::singleline(&mut name).id(id).desired_width(192.0));
    if r.changed() {
        plan.edit_survey(v.id, Some(live_key(id)), |s| s.name = name);
    }
    if r.lost_focus() {
        plan.end_live();
    }
    ui.end_row();

    ui.weak("Area");
    ui.horizontal(|ui| {
        ui.label(match &v.line {
            _ if v.circle.is_some() => "Circle".into(),
            Some(l) => plural(l.points.len(), "point", "points"),
            None => plural(v.area.len(), "corner", "corners"),
        });
        if v.area.len() >= 3 {
            ui.weak(if short == "ft" {
                format!("· {:.2} acres", facts.area / 4046.8564224)
            } else {
                format!("· {:.2} ha", facts.area / 10000.0)
            });
        }
        let on = plan.survey_drawing == Some(v.id);
        if v.circle.is_none() && corners_button(ui, on, v.line.is_some()) {
            draw(plan, (!on).then_some(v.id));
        }
    });
    ui.end_row();

    if let Some(c) = &v.circle {
        ui.weak("Center");
        ui.horizontal(|ui| {
            let hint = "The center, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it";
            if let Some((lat, lon)) = position_input(ui, v.id, (c.lat, c.lon), 190.0, hint) {
                set_circle(plan, v.id, |c| (c.lat, c.lon) = (lat, wrap_lon(lon)));
            }
            let picking = plan.survey_pick == Some(v.id);
            let hint = if picking {
                "Click the MISSION map or a 3D map's terrain to place its center (Esc cancels)"
            } else {
                "Place the center with a click on the MISSION map or a 3D map's terrain"
            };
            if toggle(ui, picking, "Pick", hint) {
                pick(plan, v.id);
            }
        });
        ui.end_row();

        ui.weak(format!("Radius ({short})"));
        let hint =
            "Distance from the center to the edge (or drag the handle on the circle's east edge). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)";
        let put = |s: &mut Survey, m: f64| {
            survey_rows::set_circle(s, |c| c.radius = m);
        };
        Num::length(MIN_RADIUS, MAX_RADIUS).ui(ui, plan, v.id, ("radius", c.radius), hint, put);
        ui.end_row();
    }
    if let Some(l) = v.line.as_ref().filter(|_| is_loiter_track(v.settings.pattern)) {
        ui.weak(format!("Turn radius ({short})"));
        let hint = "Radius of the loiter at each end of the line (the strip's half width); ArduPlane rounds one over 255 m down to a multiple of 10 m, \
                    2550 m at most. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)";
        let put = |s: &mut Survey, m: f64| {
            survey_rows::set_line(s, |l: &mut SurveyLine| l.width = 2.0 * m);
        };
        Num::length(MIN_TURN_RADIUS, MAX_TURN_RADIUS).ui(ui, plan, v.id, ("turn", l.width / 2.0), hint, put);
        ui.end_row();
    } else if let Some(l) = &v.line {
        ui.weak(format!("Width ({short})"));
        let hint = "Width of the strip along the line, half on each side; loops and searches are as wide as it. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)";
        let put = |s: &mut Survey, m: f64| {
            survey_rows::set_line(s, |l: &mut SurveyLine| l.width = m);
        };
        Num::length(MIN_WIDTH, MAX_WIDTH).ui(ui, plan, v.id, ("width", l.width), hint, put);
        ui.end_row();
    }
}

fn set_circle(plan: &mut Plan, id: u32, change: impl FnOnce(&mut SurveyCircle)) {
    plan.edit_survey(id, None, |s| {
        survey_rows::set_circle(s, change);
    });
}

fn set(plan: &mut Plan, id: u32, change: impl FnOnce(&mut SurveySettings)) {
    plan.edit_survey(id, None, |s| change(&mut s.settings));
}

/// The laps of a racetrack or figure 8, and how a plane's circles and turns are flown.
fn loiter_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey) {
    let units = units::of(ui.ctx());
    let s = &v.settings;
    let (track, lines) = (is_loiter_track(s.pattern), between_lines(s.pattern));
    let loiters = can_loiter(v, plan.family);
    if track {
        ui.weak("Laps");
        let hint = "Times round before the mission goes on. As for a DO_JUMP's repeat: -1 = forever, 0 = no DO_JUMP (once round)";
        let laps = Num {
            range: (-1.0, MAX_LAPS.into()),
            ..Num::whole(0.0)
        };
        laps.ui(ui, plan, v.id, ("laps", s.laps.into()), hint, |s, n| s.settings.laps = n.round() as i32);
        ui.end_row();
    }
    let check = |ui: &mut Ui, plan: &mut Plan, name: &str, on: bool, hint: &str, put: fn(&mut SurveySettings, bool)| {
        ui.weak(name);
        let mut now = on;
        if ui.checkbox(&mut now, "").on_hover_text(hint).changed() {
            set(plan, v.id, |s| put(s, now));
        }
        ui.end_row();
    };
    if loiters {
        let hint = if lines {
            "Turn from one line to the next with a LOITER_TURNS outside the area, back on the next line before it begins. Off: a waypoint at each end of a line"
        } else {
            "Fly the circles as LOITER_TURNS. Off: rings of waypoints"
        };
        check(ui, plan, "Loiter turns", s.loiter_turns, hint, |s, on| s.loiter_turns = on);
    }
    let loiters = loiters && s.loiter_turns;
    if loiters && s.pattern != SurveyPattern::Loops {
        ui.weak(format!("Min turn radius ({})", units.label(Quantity::Short)));
        ui.horizontal(|ui| {
            let what = if lines {
                "The tightest turn between lines (0 = the plane's WP_LOITER_RAD): closer lines get a teardrop turn this tight"
            } else {
                "The tightest circle flown as a loiter (0 = the plane's WP_LOITER_RAD); tighter ones are waypoints"
            };
            let hint = format!("{what}. Don't go under what the plane can turn: it may circle for good");
            Num::length(0.0, MAX_TURN_RADIUS).ui(ui, plan, v.id, ("min turn", s.turn_radius), &hint, |s, m| s.settings.turn_radius = m);
            if s.turn_radius == 0.0 {
                ui.weak(format!("WP_LOITER_RAD ({})", units.format(Quantity::Short, plan.loiter_radius(), 0)));
            }
        });
        ui.end_row();
    }
    if track || (loiters && !lines) {
        let hint = if track {
            "Fly in along the first loiter's circle: its first waypoint goes where the leg from the waypoint before touches the circle, going the turn's \
             way, and that loiter turns only as far as where it is left"
        } else {
            "Fly into the first loiter along its circle: its first waypoint goes where the leg from the waypoint before touches the circle, going the turn's way"
        };
        check(ui, plan, "Entry tangent", s.tangent_entry, hint, |s, on| s.tangent_entry = on);
    }
}

fn pattern_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts) {
    use SurveyPattern as P;
    const WHEEL: &str = "Mouse wheel while focused: steps it";
    let units = units::of(ui.ctx());
    let (short, speed) = (units.label(Quantity::Short), units.label(Quantity::Speed));
    let s = &v.settings;
    let p = s.pattern;
    let lines = is_grid(p);
    // Lines or a zigzag along the survey's line.
    let along = v.line.is_some() && lines;

    let track = is_loiter_track(p);

    if p != P::Sector && !track {
        ui.weak(format!("Spacing ({short})"));
        let what = match p {
            P::Zigzag => "Distance between turns on the same side",
            P::Lines | P::Crosshatch => "Distance between lines",
            P::Loops => "Distance along the line from one loop to the next",
            P::Square => "Length of the first leg and distance between legs side by side",
            _ => "Distance between rings",
        };
        let hint = format!("{what} (at least {MIN_SPACING} m). {WHEEL} (Shift ×10, Ctrl ×0.1)");
        Num::length(MIN_SPACING, f64::INFINITY).ui(ui, plan, v.id, ("spacing", s.spacing), &hint, |s, m| s.settings.spacing = m);
        ui.end_row();
    }

    if matches!(p, P::Lines | P::Crosshatch) {
        ui.weak("Skip lines");
        let hint = format!(
            "Lines skipped between one pass and the next, for wider turns; they are flown later (0 = in order, up to {MAX_SKIP}). \
             An area with few lines skips as many as it can"
        );
        Num::whole(MAX_SKIP.into()).ui(ui, plan, v.id, ("skip", s.skip.into()), &hint, |s, n| s.settings.skip = n.round() as u32);
        ui.end_row();
    }

    if p == P::Sector {
        ui.weak("Passes");
        let hint = "Passes through the center (3 = the standard sector search: nine legs with 120° turns over a round area)";
        if let Some(n) = choice(ui, "passes", s.sectors, &SECTOR_PASSES.map(|n| (n, n.to_string())), hint) {
            set(plan, v.id, |s| s.sectors = n);
        }
        ui.end_row();
    }

    if !is_rings(p) && !ends_only(p) && !along {
        ui.weak("Angle (°)");
        ui.horizontal(|ui| {
            let what = match p {
                P::Sector => "Direction of the first leg out from the center, degrees true; for a second search over the same area, turn it by 30°",
                P::Square => "Direction of the first leg out from the center, degrees true",
                P::Zigzag => {
                    "Direction the legs cross the area, degrees true (0 = north / south, 90 = east / west); each leg slants from it to reach the next turn"
                }
                _ => "Direction of the lines, degrees true (0 = flown north / south, 90 = east / west)",
            };
            let hint = format!("{what}. {WHEEL}");
            Num::degrees(1, 1.0).ui(ui, plan, v.id, ("angle", s.angle), &hint, |s, a| s.settings.angle = a);
            if lines && v.circle.is_none() {
                let hint = "Lines along the area's longest edge: usually the fewest turns";
                let r = ui.add_enabled(facts.longest.is_some(), egui::Button::new("Along longest edge"));
                if r.on_hover_text(hint).on_disabled_hover_text(hint).clicked()
                    && let Some(a) = facts.longest
                {
                    set(plan, v.id, |s| s.angle = a);
                }
            }
        });
        ui.end_row();
    }

    if is_search(p) {
        ui.weak(format!("Search speed ({speed})"));
        let hint = "Speed the search is flown at, set on the vehicle (DO_CHANGE_SPEED) at its first waypoint and kept after the search \
                    (0 = left as it is). A plane's is its airspeed: in wind, the drift is matched less closely";
        Num::speed().ui(ui, plan, v.id, ("speed", s.speed), hint, |s, n| s.settings.speed = n);
        ui.end_row();

        ui.weak(format!("Drift ({speed})"));
        ui.horizontal(|ui| {
            let hint = if v.line.is_some() {
                "How fast what is searched for drifts along the line, from its first point (0 = it doesn't): each waypoint is moved to where \
                 its place in the pattern will be by then, and the search is repeated to the end of the line. Needs the search speed"
            } else {
                "How fast what is searched for drifts (0 = it doesn't): each waypoint is moved to where its place in the pattern will be by then, \
                 from when the search starts. Needs the search speed"
            };
            Num::speed().ui(ui, plan, v.id, ("drift", s.drift_speed), hint, |s, n| s.settings.drift_speed = n);
            if v.line.is_some() {
                ui.weak("along the line");
            } else {
                ui.label("toward");
                let hint = format!("Direction it drifts toward, degrees true (90 = to the east). {WHEEL}");
                Num::degrees(0, 5.0).ui(ui, plan, v.id, ("toward", s.drift_dir), &hint, |s, a| s.settings.drift_dir = a);
                ui.label("°");
            }
        });
        ui.end_row();
    }

    if lines && !(along && p == P::Zigzag) {
        ui.weak(format!("Overshoot ({short})"));
        let hint = "Each line goes on past the area's edge by this much, so the turn is made outside the area";
        Num::length(0.0, f64::INFINITY).ui(ui, plan, v.id, ("overshoot", s.overshoot), hint, |s, m| s.settings.overshoot = m);
        ui.end_row();
    }

    if track {
        return;
    }
    ui.weak(format!("Edge margin ({short})"));
    let hint = match p {
        P::Sector => "Each leg ends this far inside the boundary (0 = on it)",
        P::Square => "Every leg stays at least this far inside the boundary (0 = up to it)",
        _ if lines => "The first line is this far inside the boundary (0 = on it)",
        _ => "The first ring is this far inside the boundary (0 = on it)",
    };
    Num::length(0.0, f64::INFINITY).ui(ui, plan, v.id, ("margin", s.margin), hint, |s, m| s.settings.margin = m);
    ui.end_row();
}

/// Where it starts, and which way round it goes.
fn start_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts) {
    use SurveyStart::{Auto, Corner};
    let s = &v.settings;
    let (lines, rings) = (is_grid(s.pattern), is_rings(s.pattern));
    let one_side = ends_only(s.pattern);
    let nearest = || (Auto, "Nearest the waypoint before it (or home)".to_string());

    if v.line.is_some() && !is_search(s.pattern) {
        ui.weak("Start");
        let ends: &[(u8, &str)] = if one_side {
            &[(0, "First point"), (2, "Last point")]
        } else {
            &[
                (0, "First point, left side"),
                (1, "First point, right side"),
                (2, "Last point, left side"),
                (3, "Last point, right side"),
            ]
        };
        let all: Vec<_> = std::iter::once(nearest())
            .chain(ends.iter().map(|(c, name)| (Corner(*c), name.to_string())))
            .collect();
        // These start at an end, on neither side.
        let now = match s.start {
            Corner(c) if one_side => Corner(c & 2),
            start => start,
        };
        let hint = "Which end of the line is flown first, and on which side of it (as seen from its first point)";
        if let Some(start) = choice(ui, "line start", now, &all, hint) {
            set(plan, v.id, |s| s.start = start);
        }
        ui.end_row();
    }
    if lines {
        if v.line.is_none() {
            ui.weak("Start");
            let corner = |(i, name): (usize, &&str)| {
                let way = if i % 2 == 1 { ", along the other way" } else { "" };
                (Corner(i as u8), format!("{name} corner{way}"))
            };
            let all: Vec<_> = std::iter::once(nearest()).chain(facts.corners.iter().enumerate().map(corner)).collect();
            if let Some(start) = choice(ui, "start", s.start, &all, "Where the first line starts") {
                set(plan, v.id, |s| s.start = start);
            }
            ui.end_row();
        }
        return;
    }
    ui.weak(if rings { "Rings" } else { "Turns" });
    ui.horizontal(|ui| {
        if rings {
            let all = [
                (RingOrder::Inward, "Outside to inside".into()),
                (RingOrder::Outward, "Inside to outside".into()),
            ];
            let hint = "Fly the rings from the boundary in, or from the middle out";
            if let Some(order) = choice(ui, "rings", s.rings, &all, hint) {
                set(plan, v.id, |s| s.rings = order);
            }
        }
        let hint = match s.pattern {
            SurveyPattern::Figure8 => "Direction around the first loiter, as seen on the map; the second turns the other way",
            SurveyPattern::Racetrack => "Direction around both loiters, as seen on the map: it sets which side of the line each straight leg is on",
            _ if rings || one_side => "Direction around each ring, as seen on the map",
            _ => "Direction around the center, as seen on the map (clockwise = right turns, the standard)",
        };
        let all = [(RingTurn::Cw, "Clockwise".into()), (RingTurn::Ccw, "Counterclockwise".into())];
        if let Some(turn) = choice(ui, "turn", s.turn, &all, hint) {
            set(plan, v.id, |s| s.turn = turn);
        }
    });
    ui.end_row();
}

fn height_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey) {
    let units = units::of(ui.ctx());
    let s = &v.settings;
    ui.weak(format!("Altitude ({})", units.label(Quantity::Alt)));
    ui.horizontal(|ui| {
        let hint = "Altitude of every survey waypoint, in the frame next to it";
        Num::altitude().ui(ui, plan, v.id, ("alt", s.alt), hint, |s, m| s.settings.alt = m);
        let all = FRAMES.map(|(f, name)| (f, name.to_string()));
        if let Some(frame) = choice(ui, "frame", s.frame, &all, "Altitude frame of the survey's waypoints") {
            set(plan, v.id, |s| s.frame = frame);
        }
    });
    ui.end_row();

    ui.weak(format!("Camera every ({})", units.label(Quantity::Short)));
    let hint =
        "DO_SET_CAM_TRIGG_DIST: the camera is triggered every this far, from the first waypoint to the last (then set back to 0). 0 = no camera commands";
    Num::length(0.0, f64::INFINITY).ui(ui, plan, v.id, ("camera", s.cam_dist), hint, |s, m| s.settings.cam_dist = m);
    ui.end_row();
}

// ---------------------------------------------------------------- what it makes

/// A mission's length: meters shown as km, feet as miles.
pub fn format_total(m: f64, units: &Units) -> String {
    match units.label(Quantity::Dist) {
        "m" => format!("{:.2} km", m / 1000.0),
        "ft" => units.with(Quantity::Dist, "mi").format(Quantity::Dist, m, 0),
        _ => units.format(Quantity::Dist, m, 0),
    }
}

/// "3:05", "1:02:05".
fn duration(seconds: f64) -> String {
    let t = seconds.max(0.0) as u64;
    match (t / 3600, t % 3600 / 60, t % 60) {
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

fn summary(ui: &mut Ui, v: &Survey, facts: &Facts, right: f32) {
    let t = theme::of(ui.ctx());
    let units = units::of(ui.ctx());
    let s = &v.settings;
    let top = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), top, Stroke::new(1.0, t.row_line));
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
        ui.set_max_width((right - ui.cursor().left()).max(80.0));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 2.0);
            let part = |ui: &mut Ui, before: &str, bold: &str, after: &str| {
                let job = rich(ui, &[(before, false), (bold, true), (after, false)]);
                ui.label(job);
            };
            let count = |ui: &mut Ui, n: usize, one: &str, other: &str, more: &str| {
                part(ui, "", &n.to_string(), &format!(" {}{more}", if n == 1 { one } else { other }));
            };
            if let Some(problem) = &facts.problem {
                ui.label(egui::RichText::new(problem).color(t.warn));
            } else if is_loiter_track(s.pattern) {
                match s.laps {
                    ..0 => part(ui, "Laps ", "forever", ""),
                    // 0 (no DO_JUMP) is once round, as 1.
                    n => count(ui, n.max(1) as usize, "lap", "laps", ""),
                }
                part(ui, "Lap length ", &format_total(facts.length, &units), "");
            } else {
                let camera = if s.cam_dist > 0.0 { " + 2 camera commands" } else { "" };
                count(ui, facts.waypoints, "waypoint", "waypoints", camera);
                let (one, other) = match s.pattern {
                    SurveyPattern::Sector => ("pass", "passes"),
                    SurveyPattern::Loops => ("loop", "loops"),
                    SurveyPattern::Square => ("leg", "legs"),
                    SurveyPattern::Concentric | SurveyPattern::Spiral => ("ring", "rings"),
                    _ => ("line", "lines"),
                };
                count(ui, facts.passes, one, other, "");
                part(ui, "Length ", &format_total(facts.length, &units), "");
                // A search at a set speed: how long it takes, and how far its center drifts meanwhile.
                if is_search(s.pattern) && s.speed > 0.0 && facts.length > 0.0 {
                    let seconds = facts.length / s.speed;
                    part(ui, "Time ", &duration(seconds), "");
                    if s.drift_speed > 0.0 {
                        let far = (s.drift_speed * seconds).min(facts.line_length.unwrap_or(f64::INFINITY));
                        part(ui, "Drifts ", &format_total(far, &units), "");
                    }
                }
            }
            if let Some((first, last)) = facts.rows {
                part(ui, "In the mission: one row, items ", &format!("{first}–{last}"), "");
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::super::overlay_ui::tests::Hand;
    use super::*;
    use eframe::egui::Modifiers;

    fn square() -> Vec<Point> {
        vec![[41.0, -87.0], [41.0, -86.99], [41.01, -86.99], [41.01, -87.0]]
    }

    fn drawn(panel: &mut SurveyPanel, ui: &mut Ui, plan: &mut Plan) {
        ui.horizontal_wrapped(|ui| toolbar(ui, plan));
        panel.ui(ui, plan);
    }

    #[test]
    fn every_pattern_of_every_area_is_drawn() {
        let mut plan = Plan::default();
        add(&mut plan, square(), false);
        add(&mut plan, vec![[41.0, -87.0], [41.02, -87.0]], true);
        let c = survey_rows::new_circle_survey(plan.surveys(), [41.0, -87.0], 100.0, 3);
        plan.edit_surveys(None, |all| all.push(c));
        // Nothing drawn yet, and what a broken file may hold.
        add(&mut plan, Vec::new(), false);
        let odd = add(&mut plan, square(), false);
        plan.edit_survey(odd, None, |s| {
            (s.settings.spacing, s.settings.start, s.settings.frame) = (f64::NAN, SurveyStart::Corner(3), 5);
        });
        let mut h = Hand::new(plan);
        let mut panel = SurveyPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        let ids: Vec<u32> = h.plan.surveys().iter().map(|v| v.id).collect();
        for id in ids {
            for (p, ..) in PATTERNS {
                select(&mut h.plan, id);
                set(&mut h.plan, id, |s| (s.pattern, s.speed, s.drift_speed) = (p, 10.0, 0.5));
                h.idle(draw);
                let own = if is_loiter_track(p) { "Laps" } else { "Edge margin (m)" };
                assert!(h.shows(own) && h.shows("Camera every (m)"), "{p:?}");
            }
        }
    }

    #[test]
    fn typed_and_picked_settings_make_the_rows_again() {
        let mut plan = Plan::default();
        add(&mut plan, square(), false);
        let mut h = Hand::new(plan);
        let mut panel = SurveyPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        let rows = h.plan.rows().len();
        assert!(h.shows("4 corners") && h.shows("In the mission: one row, items 1–"));
        h.retype("30", "60", draw);
        h.enter(draw);
        assert_eq!(h.plan.surveys()[0].settings.spacing, 60.0);
        assert!(h.plan.rows().len() < rows);
        h.retype("60", "0.1", draw);
        h.enter(draw);
        assert_eq!(h.plan.surveys()[0].settings.spacing, MIN_SPACING, "brought within the limits");
        h.click("↶ Undo", draw);
        h.click("↶ Undo", draw);
        assert_eq!((h.plan.surveys()[0].settings.spacing, h.plan.rows().len()), (30.0, rows));
        h.click("Spiral", draw);
        assert_eq!(h.plan.surveys()[0].settings.pattern, SurveyPattern::Spiral);
        assert!(h.shows("Outside to inside"));
        h.click("Add corners", draw);
        assert_eq!(h.plan.survey_drawing, Some(1));
        h.click("+ Survey circle", draw);
        assert_eq!((h.plan.survey_drawing, h.plan.survey_pick), (None, Some(NEW)));
        h.click("+ Survey polygon", draw);
        assert_eq!((h.plan.survey, h.plan.survey_drawing, h.plan.survey_pick), (Some(2), Some(2), None));
        assert!(h.shows("Draw at least 3 corners"));
        h.click("↶ Undo", draw);
        assert_eq!((h.plan.survey, h.plan.survey_drawing), (Some(1), None), "the undone one is let go");
    }

    /// Choosing another survey takes the one's typed value, never into the other.
    #[test]
    fn a_value_being_typed_counts_when_another_survey_is_chosen() {
        let mut plan = Plan::default();
        add(&mut plan, square(), false);
        add(&mut plan, square(), false);
        select(&mut plan, 1);
        let mut h = Hand::new(plan);
        let mut panel = SurveyPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        h.retype("30", "45", draw);
        h.click("Survey 2", draw);
        let spacing = |h: &Hand, i: usize| h.plan.surveys()[i].settings.spacing;
        assert_eq!((h.plan.survey, spacing(&h, 0), spacing(&h, 1)), (Some(2), 45.0, 30.0));
    }

    #[test]
    fn a_run_of_wheel_ticks_is_one_undo_step() {
        assert_eq!(
            [(133.4, true), (134.0, true), (134.0, false)].map(|(v, up)| units::wheeled(v, 1.0, false, up, Modifiers::NONE)),
            [134.0, 135.0, 133.0]
        );
        let mut plan = Plan::default();
        add(&mut plan, square(), false);
        let mut h = Hand::new(plan);
        let mut panel = SurveyPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        let at = h.find("30");
        h.wheel(at, true, Modifiers::NONE, draw);
        assert_eq!(h.plan.surveys()[0].settings.spacing, 30.0, "only while focused");
        h.click_at(at, draw);
        h.wheel(at, true, Modifiers::NONE, draw);
        h.wheel(at, true, Modifiers::NONE, draw);
        h.wheel(at, true, Modifiers::SHIFT, draw);
        assert_eq!(h.plan.surveys()[0].settings.spacing, 40.0);
        h.wait(2.0);
        h.wheel(at, false, Modifiers::NONE, draw);
        assert_eq!(h.plan.surveys()[0].settings.spacing, 39.0);
        h.enter(draw);
        h.plan.undo(MISSION);
        assert_eq!(h.plan.surveys()[0].settings.spacing, 40.0);
        h.plan.undo(MISSION);
        assert_eq!(h.plan.surveys()[0].settings.spacing, 30.0);
    }

    #[test]
    fn a_survey_starts_from_a_shape() {
        let mut plan = Plan::default();
        let outer = square();
        let area = mcs_mission::kml::Shape::Polygon {
            name: "Field".into(),
            outer,
            holes: Vec::new(),
            outer_alts: Vec::new(),
            hole_alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        plan.add_overlay("Farm".into(), "farm.kml".into(), vec![area]);
        let mut h = Hand::new(plan);
        let mut panel = SurveyPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        assert!(h.shows("No surveys."));
        h.click("New from a shape…", draw);
        h.click("Farm: Field", draw);
        assert!(h.plan.surveys()[0].area == square() && !h.plan.rows().is_empty() && h.plan.fit == Some(Vec::new()));
        h.click("✕", draw);
        assert!(h.plan.surveys().is_empty() && h.plan.rows().is_empty() && h.plan.survey.is_none());
    }
}
