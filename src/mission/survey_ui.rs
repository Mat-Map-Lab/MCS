//! A survey's settings in the Elements panel: the one editor for them. In the mission a survey is
//! one block of rows, made again by `Plan` with every change here. Its area is drawn and edited on
//! the map.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Align2, Color32, ComboBox, FontId, Grid, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};
use mcs_mission::MissionKind;
use mcs_mission::mission_commands::PLANE;
use mcs_mission::missionfile::{RingOrder, RingTurn, Survey, SurveyCircle, SurveyLine, SurveyPattern, SurveySettings, SurveyStart};

use super::elements_ui::tool_toggle;
use super::gcs_ui::position_input;
use super::geo::{distance_m, wrap_lon};
use super::overlay_ui::{FONT, bold, rich};
use super::search_ui;
use super::survey::{
    MAX_LAPS, MAX_RADIUS, MAX_SKIP, MAX_TURN_RADIUS, MAX_WIDTH, MIN_RADIUS, MIN_SPACING, MIN_TURN_RADIUS, MIN_WIDTH, Point, SECTOR_PASSES, area_m2, can_drift,
    ends_only, first_leg, flies_pattern, follow_drift, is_grid, is_loiter_track, is_rings, is_search, longest_edge_angle, set_first_leg, start_corner_names,
};
use super::survey_rows::{self, AreaSource, FencePolygon};
use crate::plan::{ABSOLUTE, Drawing, Plan, RELATIVE, TERRAIN, Tool, is_inclusion, is_vertex};
use crate::theme;
use crate::units::{self, Input, Quantity, Units, parse_number, trimmed};

const MISSION: MissionKind = MissionKind::Mission;
/// Wheel ticks less than this apart (s) are one undo step.
const WHEEL_BURST: f64 = 1.0;

/// In the order offered, with their tooltips.
const PATTERNS: [(SurveyPattern, Msg, Msg); 11] = [
    (
        SurveyPattern::Lines,
        msg!("survey pattern" => "Lines"),
        msg!("Parallel lines across the area, flown back and forth (lawnmower)"),
    ),
    (
        SurveyPattern::Crosshatch,
        msg!("survey pattern" => "Crosshatch"),
        msg!("The lines, then a second set at 90° to them"),
    ),
    (
        SurveyPattern::Zigzag,
        msg!("survey pattern" => "Zigzag"),
        msg!("Diagonal legs from side to side, with one waypoint per turn"),
    ),
    (
        SurveyPattern::Concentric,
        msg!("survey pattern" => "Concentric"),
        msg!("Rings inside the boundary, each `spacing` inside the last"),
    ),
    (
        SurveyPattern::Spiral,
        msg!("survey pattern" => "Spiral"),
        msg!("One continuous path winding in from the boundary (or out to it), without closing each ring"),
    ),
    (
        SurveyPattern::Sector,
        msg!("survey pattern" => "Sector"),
        msg!("Sector search: passes through the area's center at even angles, starting and ending there"),
    ),
    (
        SurveyPattern::Square,
        msg!("survey pattern" => "Expanding square"),
        msg!("Expanding square search: from the area's center outward in legs of 1, 1, 2, 2, 3, 3… spacings with 90° turns, until a leg would leave the area"),
    ),
    (
        SurveyPattern::Contour,
        msg!("survey pattern" => "Contour"),
        msg!("Contour search: round a mountain at one height, then lower by the height step, from the top down. Worked out from the terrain data"),
    ),
    (
        SurveyPattern::Loops,
        msg!("survey pattern" => "Loops"),
        msg!("Circles across the strip, one after the other along the line, to look at each stretch from all sides"),
    ),
    (
        SurveyPattern::Racetrack,
        msg!("survey pattern" => "Racetrack"),
        msg!(
            "A half-turn loiter at each end of the line, joined by legs that follow the line the turn radius to either side (a waypoint at each bend): each \
         loiter entered on its circle and left on its tangent, lapped with DO_JUMP"
        ),
    ),
    (
        SurveyPattern::Figure8,
        msg!("survey pattern" => "Figure 8"),
        msg!(
            "A loiter at each end of the line, turning opposite ways, joined by legs that cross between them (from one end of the line to the other: bends \
         are not followed): each loiter entered on its circle and left on its tangent, lapped with DO_JUMP"
        ),
    ),
];

const FRAMES: [(u8, Msg); 3] = [
    (RELATIVE, msg!("altitude frame: above home" => "Relative")),
    (ABSOLUTE, msg!("altitude frame: above mean sea level" => "Absolute (MSL)")),
    (TERRAIN, msg!("altitude frame: above the ground" => "Terrain")),
];

/// The fence's polygons and the overlays' shapes a survey can start from.
pub(super) fn sources(plan: &Plan) -> Vec<AreaSource> {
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
    all.extend(survey_rows::overlay_areas(plan.overlays()));
    all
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
    // Lines that drift are flown by waypoints: their time is worked out.
    let drifts = can_drift(v) && v.settings.drift_speed > 0.0;
    family == PLANE && !drifts && (p == SurveyPattern::Loops || between_lines(p) || (is_rings(p) && v.circle.is_some()))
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
}

impl SurveyPanel {
    /// `right`: the panel's edge, where what wraps does so.
    pub(super) fn ui(&mut self, ui: &mut Ui, plan: &mut Plan, id: u32, right: f32) {
        let Some(v) = plan.shown_survey(id).cloned() else { return };
        if self.facts.as_ref().is_none_or(|f| f.of != (plan.revision, plan.draft_revision(), v.id)) {
            self.facts = Some(Facts::new(&v, plan));
        }
        let Some(facts) = &self.facts else { return };
        editor(ui, plan, &v, facts, right);
        summary(ui, plan, &v, facts, right);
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

/// A drop-down as wide as its widest choice, up to the panel's edge (`right`). The one chosen now.
pub(super) fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: T, all: &[(T, String)], right: f32, hint: &str) -> Option<T> {
    let font = FontId::proportional(FONT);
    let wide = |s: &String| ui.painter().layout_no_wrap(s.clone(), font.clone(), Color32::WHITE).size().x;
    let width = all.iter().map(|(_, s)| wide(s)).fold(0.0, f32::max) + 34.0;
    let width = width.min((right - ui.cursor().left()).max(80.0));
    let text = all.iter().find(|(v, _)| *v == now).map_or("", |(_, s)| s.as_str());
    let mut chosen = None;
    let r = ComboBox::from_id_salt(id).width(width).truncate().selected_text(text).show_ui(ui, |ui| {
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
        let (name, hint) = (name.tr(), hint.tr());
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
fn corners_button(ui: &mut Ui, on: bool, line: bool) -> egui::Response {
    let t = theme::of(ui.ctx());
    let names = if line {
        [tr!("Add points"), tr!("Finish points")]
    } else {
        [tr!("Add corners"), tr!("Finish corners")]
    };
    let hint = match (on, line) {
        (true, true) => tr!("Stop adding points (Esc)"),
        (true, false) => tr!("Stop adding corners (Esc)"),
        (false, true) => {
            tr!("Click the map to add points at the end of this line (drag a point to move it; ⊕ on the line inserts one; right-click a point to delete it)")
        }
        (false, false) => {
            tr!("Click the map to add corners at the end of this area (drag a corner to move it; ⊕ on an edge inserts one; right-click a corner to delete it)")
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
    ui.add(button).on_hover_text(hint)
}

/// Every setting of one survey (the only editor for them).
fn editor(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts, right: f32) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        let grid = Grid::new(("survey form", v.id)).num_columns(2).spacing(vec2(10.0, 4.0));
        grid.show(ui, |ui| {
            area_rows(ui, plan, v, facts);
            ui.weak(tr!("survey pattern" => "Pattern"));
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
            pattern_rows(ui, plan, v, facts, right);
            start_rows(ui, plan, v, facts, right);
            height_rows(ui, plan, v, right);
        });
    });
}

fn area_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts) {
    let units = units::of(ui.ctx());
    let short = units.label(Quantity::Short);

    ui.weak(tr!("Name"));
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

    ui.weak(tr!("survey area" => "Area"));
    ui.horizontal(|ui| {
        ui.label(match &v.line {
            _ if v.circle.is_some() => tr!("survey area shape" => "Circle").into(),
            Some(l) => tr!("{n} point" | "{n} points" % l.points.len()),
            None => tr!("{n} corner" | "{n} corners" % v.area.len()),
        });
        if v.area.len() >= 3 {
            ui.weak(if short == "ft" {
                format!("· {}", tr!("{acres} acres", acres = format!("{:.2}", facts.area / 4046.8564224)))
            } else {
                format!("· {:.2} ha", facts.area / 10000.0)
            });
        }
        let on = plan.survey_drawing() == Some(v.id);
        if v.circle.is_none() {
            let r = corners_button(ui, on, v.line.is_some());
            if on && r.is_pointer_button_down_on() {
                plan.keep_tool();
            }
            if r.clicked() {
                if on {
                    plan.put_down();
                } else {
                    plan.draw(Drawing::Survey(v.id));
                }
            }
        }
    });
    ui.end_row();

    if let Some(c) = &v.circle {
        ui.weak(tr!("survey area" => "Center"));
        ui.horizontal(|ui| {
            let hint = tr!("The center, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it");
            if let Some((lat, lon)) = position_input(ui, v.id, (c.lat, c.lon), 190.0, hint) {
                set_circle(plan, v.id, |c| (c.lat, c.lon) = (lat, wrap_lon(lon)));
            }
            tool_toggle(
                ui,
                plan,
                Tool::Center(v.id),
                tr!("button: pick a position on the map" => "Pick"),
                tr!("Place the center with a click on a map"),
            );
        });
        ui.end_row();

        ui.weak(tr!("Radius ({shortUnit})", shortUnit = short));
        let hint = tr!(
            "Distance from the center to the edge (or drag the handle on the circle's east edge). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)"
        );
        let put = |s: &mut Survey, m: f64| {
            survey_rows::set_circle(s, |c| c.radius = m);
        };
        Num::length(MIN_RADIUS, MAX_RADIUS).ui(ui, plan, v.id, ("radius", c.radius), hint, put);
        ui.end_row();
    }
    if let Some(l) = v.line.as_ref().filter(|_| is_loiter_track(v.settings.pattern)) {
        ui.weak(tr!("Turn radius ({shortUnit})", shortUnit = short));
        let hint = tr!(
            "Radius of the loiter at each end of the line (the strip's half width); ArduPlane rounds one over 255 m down to a multiple of 10 m, 2550 m at most. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)"
        );
        let put = |s: &mut Survey, m: f64| {
            survey_rows::set_line(s, |l: &mut SurveyLine| l.width = 2.0 * m);
        };
        Num::length(MIN_TURN_RADIUS, MAX_TURN_RADIUS).ui(ui, plan, v.id, ("turn", l.width / 2.0), hint, put);
        ui.end_row();
    } else if let Some(l) = &v.line {
        ui.weak(tr!("Width ({shortUnit})", shortUnit = short));
        let hint = tr!(
            "Width of the strip along the line, half on each side; loops and searches are as wide as it. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)"
        );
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
        ui.weak(tr!("racetrack: times round" => "Laps"));
        let hint = tr!("Times round before the mission goes on. As for a DO_JUMP's repeat: -1 = forever, 0 = no DO_JUMP (once round)");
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
            tr!(
                "Turn from one line to the next with a LOITER_TURNS outside the area, back on the next line before it begins. Off: a waypoint at each end of a line"
            )
        } else {
            tr!("Fly the circles as LOITER_TURNS. Off: rings of waypoints")
        };
        check(
            ui,
            plan,
            tr!("survey: a plane's turns flown as loiters" => "Loiter turns"),
            s.loiter_turns,
            hint,
            |s, on| s.loiter_turns = on,
        );
    }
    let loiters = loiters && s.loiter_turns;
    if loiters && s.pattern != SurveyPattern::Loops {
        ui.weak(tr!("Min turn radius ({shortUnit})", shortUnit = units.label(Quantity::Short)));
        ui.horizontal(|ui| {
            let hint = if lines {
                tr!(
                    "The tightest turn between lines (0 = the plane's WP_LOITER_RAD): closer lines get a teardrop turn this tight. Don't go under what the plane can turn: it may circle for good"
                )
            } else {
                tr!(
                    "The tightest circle flown as a loiter (0 = the plane's WP_LOITER_RAD); tighter ones are waypoints. Don't go under what the plane can turn: it may circle for good"
                )
            };
            Num::length(0.0, MAX_TURN_RADIUS).ui(ui, plan, v.id, ("min turn", s.turn_radius), hint, |s, m| s.settings.turn_radius = m);
            if s.turn_radius == 0.0 {
                ui.weak(format!("WP_LOITER_RAD ({})", units.format(Quantity::Short, plan.loiter_radius(), 0)));
            }
        });
        ui.end_row();
    }
    if track || (loiters && !lines) {
        let hint = if track {
            tr!(
                "Fly in along the first loiter's circle: its first waypoint goes where the leg from the waypoint before touches the circle, going the turn's way, and that loiter turns only as far as where it is left"
            )
        } else {
            tr!(
                "Fly into the first loiter along its circle: its first waypoint goes where the leg from the waypoint before touches the circle, going the turn's way"
            )
        };
        check(ui, plan, tr!("mission table column" => "Entry tangent"), s.tangent_entry, hint, |s, on| {
            s.tangent_entry = on
        });
    }
}

fn pattern_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts, right: f32) {
    use SurveyPattern as P;

    let units = units::of(ui.ctx());
    let (short, speed) = (units.label(Quantity::Short), units.label(Quantity::Speed));
    let s = &v.settings;
    let p = s.pattern;
    let lines = is_grid(p);
    // Lines or a zigzag along the survey's line.
    let along = v.line.is_some() && lines;

    let track = is_loiter_track(p);

    if p == P::Contour {
        ui.weak(tr!("Height step ({altUnit})", altUnit = units.label(Quantity::Alt)));
        let hint = tr!("How much lower each circuit is than the one before. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)");
        let step = Num {
            q: Some(Quantity::Alt),
            ..Num::length(MIN_SPACING, f64::INFINITY)
        };
        step.ui(ui, plan, v.id, ("spacing", s.spacing), hint, |s, m| s.settings.spacing = m);
        ui.end_row();
    } else if p != P::Sector && !track {
        ui.weak(tr!("Spacing ({shortUnit})", shortUnit = short));
        let hint = match p {
            P::Zigzag => tr!(
                "Distance between turns on the same side (at least {MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)",
                MIN_SPACING
            ),
            P::Lines | P::Crosshatch => tr!(
                "Distance between lines (at least {MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)",
                MIN_SPACING
            ),
            P::Loops => tr!(
                "Distance along the line from one loop to the next (at least {MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)",
                MIN_SPACING
            ),
            P::Square => tr!(
                "Length of the first leg and distance between legs side by side (at least {MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)",
                MIN_SPACING
            ),
            _ => tr!(
                "Distance between rings (at least {MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)",
                MIN_SPACING
            ),
        };
        ui.horizontal(|ui| {
            Num::length(MIN_SPACING, f64::INFINITY).ui(ui, plan, v.id, ("spacing", s.spacing), &hint, |s, m| s.settings.spacing = m);
            search_ui::sweep_button(ui, v);
        });
        ui.end_row();
        search_ui::sweep_rows(ui, plan, v, right);
    }

    if matches!(p, P::Lines | P::Crosshatch) {
        ui.weak(tr!("survey lines skipped between passes" => "Skip lines"));
        let hint = tr!(
            "Lines skipped between one pass and the next, for wider turns; they are flown later (0 = in order, up to {MAX_SKIP}). An area with few lines skips as many as it can",
            MAX_SKIP
        );
        Num::whole(MAX_SKIP.into()).ui(ui, plan, v.id, ("skip", s.skip.into()), &hint, |s, n| s.settings.skip = n.round() as u32);
        ui.end_row();
    }

    if p == P::Sector {
        ui.weak(tr!("survey sector search" => "Passes"));
        let hint = tr!("Passes through the center (3 = the standard sector search: nine legs with 120° turns over a round area)");
        ui.horizontal(|ui| {
            if let Some(n) = choice(ui, "passes", s.sectors, &SECTOR_PASSES.map(|n| (n, n.to_string())), right, hint) {
                set(plan, v.id, |s| s.sectors = n);
            }
            search_ui::search_again(ui, plan, v);
        });
        ui.end_row();
    }

    if !is_rings(p) && !ends_only(p) && !along && p != P::Contour {
        ui.weak(tr!("direction of the survey lines" => "Angle (°)"));
        ui.horizontal(|ui| {
            let hint = match p {
                P::Sector => tr!(
                    "Direction of the first leg out from the center, degrees true; for a second search over the same area, turn it by 30°. Mouse wheel while focused: steps it"
                ),
                P::Square => tr!("Direction of the first leg out from the center, degrees true. Mouse wheel while focused: steps it"),
                P::Zigzag => tr!(
                    "Direction the legs cross the area, degrees true (0 = north / south, 90 = east / west); each leg slants from it to reach the next turn. Mouse wheel while focused: steps it"
                ),
                _ => tr!("Direction of the lines, degrees true (0 = flown north / south, 90 = east / west). Mouse wheel while focused: steps it"),
            };
            Num::degrees(1, 1.0).ui(ui, plan, v.id, ("angle", first_leg(v)), hint, set_first_leg);
            if can_drift(v) {
                let mut on = s.angle_follows_drift;
                let hint = if lines {
                    tr!("The lines go the way the drift goes. Without a drift, the angle is as set")
                } else { tr!("The first leg goes where the drift goes, as search and rescue crews fly it: the pattern keeps its shape best around something that drifts. Without a drift, the angle is as set") };
                if ui.checkbox(&mut on, tr!("search: the first leg's direction" => "Along the drift")).on_hover_text(hint).changed() {
                    plan.edit_survey(v.id, None, |v| follow_drift(v, on));
                }
            }
            if lines && v.circle.is_none() && !can_drift(v) {
                let hint = tr!("Lines along the area's longest edge: usually the fewest turns");
                let r = ui.add_enabled(facts.longest.is_some(), egui::Button::new(tr!("Along longest edge")));
                if r.on_hover_text(hint).on_disabled_hover_text(hint).clicked()
                    && let Some(a) = facts.longest
                {
                    plan.edit_survey(v.id, None, |v| set_first_leg(v, a));
                }
            }
        });
        ui.end_row();
    }

    if between_lines(p) && v.line.is_none() {
        ui.weak(tr!("survey: the lines move with what drifts" => "Follow a drift"));
        let mut on = s.lines_drift;
        let hint = tr!("Search lines for something in the water: they move along with it as they are flown");
        if ui.checkbox(&mut on, "").on_hover_text(hint).changed() {
            set(plan, v.id, |s| s.lines_drift = on);
        }
        ui.end_row();
    }

    if can_drift(v) {
        ui.weak(tr!("Search speed ({speedUnit})", speedUnit = speed));
        let hint = tr!(
            "Speed the search is flown at, set on the vehicle (DO_CHANGE_SPEED) at its first waypoint and kept after the search (0 = left as it is). A plane's is its airspeed: in wind, the drift is matched less closely"
        );
        Num::speed().ui(ui, plan, v.id, ("speed", s.speed), hint, |s, n| s.settings.speed = n);
        ui.end_row();

        ui.weak(tr!("Drift ({speedUnit})", speedUnit = speed));
        ui.horizontal(|ui| {
            let hint = if v.line.is_some() {
                tr!("How fast what is searched for drifts along the line, from its first point (0 = it doesn't): each waypoint is moved to where its place in the pattern will be by then, and the search is repeated to the end of the line. Needs the search speed")
            } else {
                tr!("How fast what is searched for drifts (0 = it doesn't): each waypoint is moved to where its place in the pattern will be by then, from when the search starts. Needs the search speed")
            };
            // Slow against the search: a person in the water drifts at a tenth of a meter a second or so.
            let drift = Num {
                decimals: 2,
                step: 0.1,
                ..Num::speed()
            };
            drift.ui(ui, plan, v.id, ("drift", s.drift_speed), hint, |s, n| s.settings.drift_speed = n);
            if v.line.is_some() {
                ui.weak(tr!("along the line"));
            } else {
                ui.label(tr!("drift: toward this direction" => "toward"));
                let hint = tr!("Direction it drifts toward, degrees true (90 = to the east). Mouse wheel while focused: steps it");
                Num::degrees(0, 5.0).ui(ui, plan, v.id, ("toward", s.drift_dir), hint, |s, a| s.settings.drift_dir = a);
                ui.label("°");
            }
        });
        ui.end_row();
        search_ui::drift_rows(ui, plan, v, right);
    }

    if lines && !(along && p == P::Zigzag) {
        ui.weak(tr!("Overshoot ({shortUnit})", shortUnit = short));
        let hint = tr!("Each line goes on past the area's edge by this much, so the turn is made outside the area");
        Num::length(0.0, f64::INFINITY).ui(ui, plan, v.id, ("overshoot", s.overshoot), hint, |s, m| s.settings.overshoot = m);
        ui.end_row();
    }

    if track {
        return;
    }
    ui.weak(tr!("Edge margin ({shortUnit})", shortUnit = short));
    let hint = match p {
        P::Sector => tr!("Each leg ends this far inside the boundary (0 = on it)"),
        P::Contour => tr!("The circuits stay at least this far inside the boundary (0 = up to it)"),
        P::Square => tr!("Every leg stays at least this far inside the boundary (0 = up to it)"),
        _ if lines => tr!("The first line is this far inside the boundary (0 = on it)"),
        _ => tr!("The first ring is this far inside the boundary (0 = on it)"),
    };
    Num::length(0.0, f64::INFINITY).ui(ui, plan, v.id, ("margin", s.margin), hint, |s, m| s.settings.margin = m);
    ui.end_row();
}

/// Where it starts, and which way round it goes.
fn start_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts, right: f32) {
    use SurveyStart::{Auto, Corner};
    let s = &v.settings;
    let (lines, rings) = (is_grid(s.pattern), is_rings(s.pattern));
    let one_side = ends_only(s.pattern);
    let nearest = || (Auto, tr!("Nearest the waypoint before it (or home)").to_string());

    if v.line.is_some() && !is_search(s.pattern) {
        ui.weak(tr!("where a survey starts" => "Start"));
        let ends: &[(u8, &str)] = if one_side {
            &[(0, tr!("First point")), (2, tr!("Last point"))]
        } else {
            &[
                (0, tr!("First point, left side")),
                (1, tr!("First point, right side")),
                (2, tr!("Last point, left side")),
                (3, tr!("Last point, right side")),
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
        let hint = tr!("Which end of the line is flown first, and on which side of it (as seen from its first point)");
        if let Some(start) = choice(ui, "line start", now, &all, right, hint) {
            set(plan, v.id, |s| s.start = start);
        }
        ui.end_row();
    }
    if lines {
        if v.line.is_none() {
            ui.weak(tr!("where a survey starts" => "Start"));
            let corner = |(i, name): (usize, &&str)| {
                let text = if i % 2 == 1 {
                    tr!("{name} corner, along the other way", name)
                } else {
                    tr!("{name} corner", name)
                };
                (Corner(i as u8), text)
            };
            let all: Vec<_> = std::iter::once(nearest()).chain(facts.corners.iter().enumerate().map(corner)).collect();
            if let Some(start) = choice(ui, "start", s.start, &all, right, tr!("Where the first line starts")) {
                set(plan, v.id, |s| s.start = start);
            }
            ui.end_row();
        }
        return;
    }
    ui.weak(if rings {
        tr!("survey rings" => "Rings")
    } else {
        tr!("survey sector search: which way round" => "Turns")
    });
    ui.horizontal(|ui| {
        if rings {
            let all = [
                (RingOrder::Inward, tr!("Outside to inside").into()),
                (RingOrder::Outward, tr!("Inside to outside").into()),
            ];
            let hint = tr!("Fly the rings from the boundary in, or from the middle out");
            if let Some(order) = choice(ui, "rings", s.rings, &all, right, hint) {
                set(plan, v.id, |s| s.rings = order);
            }
        }
        let hint = match s.pattern {
            SurveyPattern::Figure8 => tr!("Direction around the first loiter, as seen on the map; the second turns the other way"),
            SurveyPattern::Racetrack => tr!("Direction around both loiters, as seen on the map: it sets which side of the line each straight leg is on"),
            SurveyPattern::Contour => tr!("Direction around the mountain, as seen on the map"),
            _ if rings || one_side => tr!("Direction around each ring, as seen on the map"),
            _ => tr!("Direction around the center, as seen on the map (clockwise = right turns, the standard)"),
        };
        let all = [(RingTurn::Cw, tr!("Clockwise").into()), (RingTurn::Ccw, tr!("Counterclockwise").into())];
        if let Some(turn) = choice(ui, "turn", s.turn, &all, right, hint) {
            set(plan, v.id, |s| s.turn = turn);
        }
    });
    ui.end_row();
}

fn height_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, right: f32) {
    let units = units::of(ui.ctx());
    let s = &v.settings;
    ui.weak(tr!("Altitude ({altUnit})", altUnit = units.label(Quantity::Alt)));
    ui.horizontal(|ui| {
        if s.pattern == SurveyPattern::Contour {
            let hint = tr!(
                "How far above the ground each circuit is flown. It is level: its altitude above mean sea level is worked out from the terrain data. Leave room for trees and for errors in the data"
            );
            Num::altitude().ui(ui, plan, v.id, ("alt", s.alt), hint, |s, m| s.settings.alt = m);
            ui.weak(tr!("above the ground"));
            return;
        }
        let hint = tr!("Altitude of every survey waypoint, in the frame next to it");
        Num::altitude().ui(ui, plan, v.id, ("alt", s.alt), hint, |s, m| s.settings.alt = m);
        let all = FRAMES.map(|(f, name)| (f, name.tr().to_string()));
        if let Some(frame) = choice(ui, "frame", s.frame, &all, right, tr!("Altitude frame of the survey's waypoints")) {
            set(plan, v.id, |s| s.frame = frame);
        }
    });
    ui.end_row();

    ui.weak(tr!("Camera every ({shortUnit})", shortUnit = units.label(Quantity::Short)));
    let hint =
        tr!("DO_SET_CAM_TRIGG_DIST: the camera is triggered every this far, from the first waypoint to the last (then set back to 0). 0 = no camera commands");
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
pub fn duration(seconds: f64) -> String {
    let t = seconds.max(0.0) as u64;
    match (t / 3600, t % 3600 / 60, t % 60) {
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

fn summary(ui: &mut Ui, plan: &mut Plan, v: &Survey, facts: &Facts, right: f32) {
    let t = theme::of(ui.ctx());
    let units = units::of(ui.ctx());
    let s = &v.settings;
    let top = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), top, Stroke::new(1.0, t.row_line));
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
        ui.set_max_width((right - ui.cursor().left()).max(80.0));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 2.0);
            let part = |ui: &mut Ui, text: String| {
                let job = rich(ui, &text);
                ui.label(job);
            };
            // Its number is bold.
            let count = |ui: &mut Ui, n: usize, text: String| {
                let n = n.to_string();
                part(ui, text.replacen(&n, &bold(&n), 1));
            };
            let total = |m: f64| bold(&format_total(m, &units));
            if let Some(why) = plan.contour_problem(v) {
                ui.label(egui::RichText::new(why).color(t.warn));
                let hint = tr!("Read the terrain data once more");
                if ui.button(tr!("Try again")).on_hover_text(hint).clicked() {
                    plan.retry_contours();
                }
            } else if s.pattern == SurveyPattern::Contour && plan.contour_waits(v) {
                ui.weak(tr!("Working out the contours from the terrain data"));
            } else if let Some(problem) = &facts.problem {
                ui.label(egui::RichText::new(problem).color(t.warn));
            } else if is_loiter_track(s.pattern) {
                match s.laps {
                    ..0 => part(ui, tr!("Laps {forever}", forever = bold(tr!("laps of a racetrack: without end" => "forever")))),
                    // 0 (no DO_JUMP) is once round, as 1.
                    n => {
                        let n = n.max(1) as usize;
                        count(ui, n, tr!("{n} lap" | "{n} laps" % n));
                    }
                }
                part(ui, tr!("Lap length {lengthText}", lengthText = total(facts.length)));
            } else {
                let n = facts.waypoints;
                let text = if s.cam_dist > 0.0 {
                    tr!("{n} waypoint + {cam} camera commands" | "{n} waypoints + {cam} camera commands" % n, cam = 2)
                } else {
                    tr!("{n} waypoint" | "{n} waypoints" % n)
                };
                count(ui, n, text);
                let n = facts.passes;
                let text = match s.pattern {
                    SurveyPattern::Sector => tr!("{n} pass" | "{n} passes" % n),
                    SurveyPattern::Loops => tr!("{n} loop" | "{n} loops" % n),
                    SurveyPattern::Square => tr!("{n} leg" | "{n} legs" % n),
                    SurveyPattern::Contour => tr!("{n} circuit" | "{n} circuits" % n),
                    SurveyPattern::Concentric | SurveyPattern::Spiral => tr!("{n} ring" | "{n} rings" % n),
                    _ => tr!("{n} line" | "{n} lines" % n),
                };
                count(ui, n, text);
                part(ui, tr!("Length {lengthText}", lengthText = total(facts.length)));
                // A search at a set speed: how long it takes, and how far its center drifts meanwhile.
                if can_drift(v) && s.speed > 0.0 && facts.length > 0.0 {
                    let seconds = facts.length / s.speed;
                    part(ui, tr!("how long a search takes" => "Time {time}", time = bold(&duration(seconds))));
                    if s.drift_speed > 0.0 {
                        let far = (s.drift_speed * seconds).min(facts.line_length.unwrap_or(f64::INFINITY));
                        part(ui, tr!("Drifts {driftText}", driftText = total(far)));
                    }
                }
            }
            if let Some((first, last)) = facts.rows {
                part(ui, tr!("In the mission: one row, items {items}", items = bold(&format!("{first}–{last}"))));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::super::elements_ui::{self, ElementsPanel};
    use super::super::overlay_ui::tests::Hand;
    use super::super::tools::add_survey as add;
    use super::*;
    use crate::plan::Element;
    use eframe::egui::Modifiers;

    fn square() -> Vec<Point> {
        vec![[41.0, -87.0], [41.0, -86.99], [41.01, -86.99], [41.01, -87.0]]
    }

    fn drawn(panel: &mut ElementsPanel, ui: &mut Ui, plan: &mut Plan) {
        elements_ui::tests::draw(panel, ui, plan);
    }

    fn select(plan: &mut Plan, id: u32) {
        plan.select_element(Some(Element::Survey(id)));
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
        let mut panel = ElementsPanel::default();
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
        let mut panel = ElementsPanel::default();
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
        h.plan.undo();
        h.idle(draw);
        h.plan.undo();
        h.idle(draw);
        assert_eq!((h.plan.surveys()[0].settings.spacing, h.plan.rows().len()), (30.0, rows));
        h.click("Spiral", draw);
        assert_eq!(h.plan.surveys()[0].settings.pattern, SurveyPattern::Spiral);
        assert!(h.shows("Outside to inside"));
        h.click("Add corners", draw);
        assert_eq!(h.plan.survey_drawing(), Some(1));
        h.click("Finish corners", draw);
        assert_eq!((h.plan.survey_drawing(), h.plan.tool()), (None, None));
    }

    /// Choosing another survey takes the one's typed value, never into the other.
    #[test]
    fn a_value_being_typed_counts_when_another_survey_is_chosen() {
        let mut plan = Plan::default();
        add(&mut plan, square(), false);
        add(&mut plan, square(), false);
        select(&mut plan, 1);
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        h.retype("30", "45", draw);
        h.click("Survey 2", draw);
        let spacing = |h: &Hand, i: usize| h.plan.surveys()[i].settings.spacing;
        assert_eq!((h.plan.survey(), spacing(&h, 0), spacing(&h, 1)), (Some(2), 45.0, 30.0));
    }

    #[test]
    fn the_drift_is_measured_from_two_places() {
        let mut plan = Plan::default();
        let mut v = survey_rows::new_circle_survey(plan.surveys(), [41.0, -87.0], 300.0, 3);
        v.settings.speed = 10.0;
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        select(&mut plan, id);
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        h.click("Measure drift", draw);
        assert_eq!(h.plan.tool(), Some(Tool::Sighting(id, 0)));
        h.plan.sighting_click(id, 0, (41.0, -87.0));
        h.plan.sighting_click(id, 1, (41.0009, -87.0));
        h.idle(draw);
        assert!(h.shows("Needs both places and the time"));
        h.plan.set_time_between(id, Some(200.0));
        h.idle(draw);
        assert!(h.shows("0.50 m/s → 000°"));
        h.click("Set drift", draw);
        assert!((h.plan.surveys()[0].settings.drift_speed - 0.5).abs() < 0.01);
        assert!(!h.shows("Seen again"));
    }

    #[test]
    fn a_search_is_centered_from_the_last_sighting_and_flown_again() {
        let mut plan = Plan::default();
        let mut v = survey_rows::new_circle_survey(plan.surveys(), [41.0, -87.0], 300.0, 3);
        (v.settings.speed, v.settings.drift_speed, v.settings.drift_dir) = (10.0, 0.5, 90.0);
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        select(&mut plan, id);
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        h.click("Last seen", draw);
        assert_eq!(h.plan.tool(), Some(Tool::LastSeen(id)));
        h.plan.set_last_seen(id, (41.1, -87.0));
        h.idle(draw);
        assert!(h.shows("Needs the place and the time"));
        h.plan.set_time_until(id, Some(1200.0));
        h.idle(draw);
        assert!(h.shows("600 m → 090°"));
        h.click("Set center", draw);
        let c = h.plan.surveys()[0].circle.unwrap();
        assert!((c.lat - 41.1).abs() < 1e-4 && c.lon > -86.995);
        h.click("Search again", draw);
        assert_eq!((h.plan.surveys().len(), h.plan.survey()), (2, Some(2)));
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
        let mut panel = ElementsPanel::default();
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
        h.plan.undo();
        assert_eq!(h.plan.surveys()[0].settings.spacing, 40.0);
        h.plan.undo();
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
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| drawn(&mut panel, ui, p);
        h.idle(draw);
        h.click("+ Add ▾", draw);
        h.click("Survey from a shape…", draw);
        h.click("Farm: Field", draw);
        assert!(h.plan.surveys()[0].area == square() && !h.plan.rows().is_empty() && h.plan.fit == Some(Vec::new()));
        let survey = Element::Survey(1);
        assert_eq!(h.plan.element(), Some(survey));
        h.plan.remove_element(survey);
        assert!(h.plan.surveys().is_empty() && h.plan.rows().is_empty() && h.plan.survey().is_none());
    }
}
