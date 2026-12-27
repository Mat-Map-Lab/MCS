//! The tools that add to the plan on a map: their column, what a click with each does, the area
//! being drawn, and what is selected across lists (src/panels/plan/planTools.tsx).

use eframe::egui::{self, Color32, Key as Button, Rect, Ui, pos2, vec2};
use mcs_mission::MissionKind;
use serde::{Deserialize, Serialize};

use super::geo::LatLon;
use super::survey::survey_handles;
use super::{survey_rows, survey_ui};
use crate::map_edit::MissionLayer;
use crate::map_ui::controls::{TOOL, tool_button};
use crate::map_ui::icons::{self, Icon};
use crate::plan::{DEFAULT_ALT, DEFAULT_FRAME, KINDS, Mode, Plan, is_inclusion};
use crate::settings::Key;
use crate::theme;

/// The tool a click on the map uses (the app's key and values).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    Home,
    Waypoint,
    Rally,
    Survey,
    SurveyCircle,
    SurveyLine,
    Gcs,
    Runway,
    PolyIn,
    PolyOut,
    CircleIn,
    CircleOut,
    Return,
}

/// Between two tools, and around them.
const GAP: f32 = 2.0;
const PAD: f32 = 3.0;

/// Where each tool of these groups goes (its column and top), how many columns there are and how
/// high they are. A group is split only where it is higher than the map itself.
fn arrange(groups: &[usize], height: f32) -> (Vec<Vec<(usize, f32)>>, usize, f32) {
    let step = TOOL.y + GAP;
    let room = height - PAD;
    let (mut col, mut y, mut high) = (0, PAD, 0.0f32);
    let mut spots = Vec::new();
    for n in groups {
        if y > PAD && y + *n as f32 * step > room {
            (col, y) = (col + 1, PAD);
        }
        let mut group = Vec::new();
        for _ in 0..*n {
            if y > PAD && y + step > room {
                (col, y) = (col + 1, PAD);
            }
            group.push((col, y));
            y += step;
            high = high.max(y);
        }
        spots.push(group);
        y += 4.0;
    }
    (spots, col + 1, high + PAD - GAP)
}

const TOOL_PICKED: Key<Option<Tool>> = Key::new("plan.tool", || Some(Tool::Waypoint));

const GREEN: Color32 = Color32::from_rgb(0x3d, 0xdc, 0x84);
const RED: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);
const AMBER: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);

/// Icon, name and hint; the groups the column has.
type Row = (Tool, Icon, &'static str, &'static str);
const ADD: [Row; 5] = [
    (
        Tool::Home,
        icons::HOME,
        "Home",
        "Home tool: a click on the map puts the plan's home there, on the ground",
    ),
    (
        Tool::Waypoint,
        icons::WAYPOINT,
        "Waypoint",
        "Waypoint tool: a click on the map adds a waypoint at the end of the mission",
    ),
    (
        Tool::Rally,
        icons::RALLY,
        "Rally point",
        "Rally point tool: a click on the map adds a rally point",
    ),
    (
        Tool::Gcs,
        icons::ANTENNA,
        "GCS",
        "Ground station tool: a click on the map adds another crew's ground station (Antenna LOS); drag one to move it",
    ),
    (
        Tool::Runway,
        icons::RUNWAY,
        "RWY",
        "Runway tool: click the landing threshold, then the far end; waypoints can then be held on its approach",
    ),
];
const SURVEY: [Row; 3] = [
    (
        Tool::Survey,
        icons::SURVEY,
        "Survey polygon",
        "Survey polygon: click the map for each corner, then Finish; a click on an area selects it",
    ),
    (
        Tool::SurveyCircle,
        icons::SURVEY_CIRCLE,
        "Survey circle",
        "Survey circle: click its center, then drag its edge or type the radius; a click on an area selects it",
    ),
    (
        Tool::SurveyLine,
        icons::SURVEY_LINE,
        "Survey line",
        "Survey line: click the map along a road, river or shore, then Finish; a click on an area selects it",
    ),
];
const FENCE: [Row; 5] = [
    (
        Tool::PolyIn,
        icons::POLYGON,
        "Inclusion",
        "Polygon the vehicle must stay inside: click the map for each corner, then Finish (or Esc)",
    ),
    (
        Tool::PolyOut,
        icons::POLYGON_OUT,
        "Exclusion",
        "Polygon the vehicle must stay out of: click the map for each corner, then Finish (or Esc)",
    ),
    (
        Tool::CircleIn,
        icons::CIRCLE,
        "Incl. circle",
        "Circle the vehicle must stay inside: click the center (radius from the Circle radius default; drag its handle to change)",
    ),
    (
        Tool::CircleOut,
        icons::CIRCLE_OUT,
        "Excl. circle",
        "Circle the vehicle must stay out of: click the center",
    ),
    (
        Tool::Return,
        icons::RETURN,
        "Return",
        "Fence return point: click to place or move it. ArduPlane flies here after a breach only if FENCE_ACTION is 6 or 7 (Guided) and FENCE_RET_RALLY is 0",
    ),
];
/// Not a tool to pick: on a 3D map, which shows the vehicle's track while the plan is edited.
const CLEAR: (Icon, &str, &str) = (icons::CLEAR, "Clear track", crate::map_ui::CLEAR_TRACK);

const AREAS: [(Area, Icon, &str, &str); 2] = [
    (
        Area::Box,
        icons::BOX,
        "Box",
        "Box select: drag a rectangle to select the points inside it, of every list shown (hold Ctrl to add to the selection). Shift+drag does this without picking the tool. Esc puts the tool down.",
    ),
    (
        Area::Lasso,
        icons::LASSO,
        "Lasso",
        "Lasso select: draw a loop around the points to select, of every list shown (hold Ctrl to add to the selection). Esc puts the tool down.",
    ),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Area {
    Box,
    Lasso,
}

impl Tool {
    pub fn picked() -> Option<Self> {
        TOOL_PICKED.get()
    }

    /// The list it adds to.
    fn mode(self) -> Mode {
        match self {
            Self::Home | Self::Waypoint => Mode::Mission,
            Self::Rally => Mode::Rally,
            Self::Survey | Self::SurveyCircle | Self::SurveyLine => Mode::Survey,
            Self::Gcs => Mode::Gcs,
            Self::Runway => Mode::Runway,
            _ => Mode::Fence,
        }
    }

    /// Its picture's color and, when on, its button's.
    fn colors(self) -> Option<(Color32, Color32)> {
        match self {
            Self::PolyIn | Self::CircleIn => Some((GREEN, Color32::from_rgb(0x1f, 0x51, 0x33))),
            Self::PolyOut | Self::CircleOut => Some((RED, Color32::from_rgb(0x5a, 0x1f, 0x1c))),
            Self::Return => Some((AMBER, Color32::from_rgb(0x6b, 0x3a, 0x0c))),
            _ => None,
        }
    }
}

/// The map drives the table: this list is shown in the Mission panel.
pub fn show_list(plan: &mut Plan, m: Mode) {
    if plan.mode() != m {
        plan.set_mode(m);
    }
}

pub fn kind_name(k: MissionKind) -> &'static str {
    match k {
        MissionKind::Mission => "Waypoints",
        MissionKind::Fence => "Fence",
        MissionKind::Rally => "Rally",
    }
}

impl MissionLayer {
    /// Pick up a tool, or put it down.
    fn pick(&mut self, plan: &mut Plan, tool: Option<Tool>) {
        TOOL_PICKED.set(&tool);
        self.drawing = None;
        let Some(t) = tool else { return };
        self.area = None;
        if t != Tool::Runway {
            plan.runway_drawing = None;
        }
        // An area being drawn goes on only with its own tool.
        let own = plan
            .survey_drawing
            .and_then(|id| plan.survey_of(id))
            .map(|v| if v.line.is_some() { Tool::SurveyLine } else { Tool::Survey });
        if own != Some(t) {
            plan.survey_drawing = None;
        }
        (plan.survey_pick, plan.gcs_pick) = (None, None);
        plan.set_mode(t.mode());
    }

    fn pick_area(&mut self, plan: &mut Plan, area: Area) {
        self.area = (self.area != Some(area)).then_some(area);
        (plan.survey_pick, plan.gcs_pick) = (None, None);
    }

    /// Clicks add to an area.
    pub fn is_drawing(&self, plan: &Plan) -> bool {
        self.drawing.is_some() || plan.survey_drawing.is_some()
    }

    fn corners(&self, plan: &Plan) -> usize {
        let rows = plan.doc(MissionKind::Fence).rows();
        self.drawing.map_or(0, |d| rows.iter().filter(|r| r.poly == Some(d)).count())
    }

    /// Esc and Enter finish what is being drawn or placed; Esc puts Box / Lasso down.
    pub(crate) fn keys(&mut self, ctx: &egui::Context, plan: &mut Plan) {
        // Undone, deleted.
        if self.drawing.is_some() && self.corners(plan) == 0 {
            self.drawing = None;
        }
        if plan.gcs_pick.is_some() || plan.survey_pick.is_some() {
            self.area = None;
        }
        // One thing is drawn at a time.
        if self.is_drawing(plan) {
            plan.runway_drawing = None;
        }
        let busy = plan.runway_drawing.is_some() || self.is_drawing(plan) || self.area.is_some() || plan.gcs_pick.is_some() || plan.survey_pick.is_some();
        if !busy || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (esc, enter) = ctx.input(|i| (i.key_pressed(Button::Escape), i.key_pressed(Button::Enter)));
        if esc || enter {
            (self.drawing, plan.survey_drawing) = (None, None);
        }
        if esc {
            (self.area, plan.gcs_pick, plan.survey_pick) = (None, None, None);
            plan.runway_drawing = None;
        }
    }

    /// "Pick on map" of a ground station or a survey's center.
    pub(crate) fn picked(&mut self, plan: &mut Plan, at: LatLon) {
        if let Some(id) = plan.gcs_pick.take() {
            match plan.gcs.points.iter_mut().find(|p| p.id == id) {
                Some(p) => {
                    (p.lat, p.lon) = at;
                    plan.touch();
                }
                None if id == 0 => {
                    plan.add_station(at.0, at.1);
                }
                None => {}
            }
            show_list(plan, Mode::Gcs);
        } else if let Some(id) = plan.survey_pick.take() {
            show_list(plan, Mode::Survey);
            if id == 0 {
                add_circle_survey(plan, at);
            } else {
                plan.edit_survey(id, None, |v| {
                    survey_rows::set_circle(v, |c| (c.lat, c.lon) = at);
                });
            }
        }
    }

    /// A click with a fence tool. While a polygon is being drawn it gets a corner, of its own kind.
    pub(crate) fn click_fence(&mut self, plan: &mut Plan, at: LatLon, tool: Tool) {
        match tool {
            Tool::CircleIn | Tool::CircleOut => {
                plan.add_circle(at.0, at.1, tool == Tool::CircleIn);
            }
            Tool::Return => plan.set_return_point(at.0, at.1),
            _ => {
                let rows = plan.doc(MissionKind::Fence).rows();
                let first = self.drawing.and_then(|d| rows.iter().find(|r| r.poly == Some(d)));
                let inclusion = first.map_or(tool != Tool::PolyOut, |r| is_inclusion(r.item.command));
                let poly = match (first.is_some(), self.drawing) {
                    (true, Some(d)) => d,
                    _ => plan.new_polygon(),
                };
                self.drawing = Some(poly);
                plan.add_vertex(at.0, at.1, poly, inclusion, None, None);
            }
        }
    }

    /// A click on the map itself.
    pub(crate) fn click_ground(&mut self, plan: &mut Plan, at: LatLon) {
        let tool = Tool::picked();
        // A runway with its threshold set: its far end, whatever the tool.
        if plan.runway_drawing.is_some() {
            show_list(plan, Mode::Runway);
            plan.runway_click(at);
            // Drawn: the tool is put down, so the next click doesn't start another one.
            if tool == Some(Tool::Runway) && plan.runway_drawing.is_none() {
                TOOL_PICKED.set(&None);
            }
            return;
        }
        let of_survey = tool.is_some_and(|t| t.mode() == Mode::Survey);
        let drawing = plan.survey_drawing.filter(|id| plan.survey_of(*id).is_some());
        if let Some(id) = drawing {
            show_list(plan, Mode::Survey);
            return plan.edit_survey(id, None, |v| {
                survey_rows::add_corner(v, [at.0, at.1], None);
            });
        }
        if self.drawing.is_some() {
            show_list(plan, Mode::Fence);
            return self.click_fence(plan, at, tool.filter(|t| t.mode() == Mode::Fence).unwrap_or(Tool::PolyIn));
        }
        let selects = of_survey || matches!(tool, None | Some(Tool::Waypoint));
        if let Some(id) = survey_at(plan, at).filter(|_| selects) {
            survey_ui::select(plan, id);
            return show_list(plan, Mode::Survey);
        }
        let Some(tool) = tool else { return };
        show_list(plan, tool.mode());
        match tool {
            Tool::Home => plan.set_home(at.0, at.1, None, None),
            Tool::Waypoint => {
                plan.add_waypoint(at.0, at.1, true);
            }
            Tool::Rally => {
                plan.add_rally(at.0, at.1);
            }
            Tool::Gcs => {
                plan.add_station(at.0, at.1);
            }
            Tool::Runway => plan.runway_click(at),
            Tool::SurveyCircle => add_circle_survey(plan, at),
            Tool::Survey | Tool::SurveyLine => start_survey(plan, at, tool == Tool::SurveyLine),
            _ => self.click_fence(plan, at, tool),
        }
    }

    /// The column, from `at` down; in more columns where the map isn't high enough. Its place, and
    /// where there is room for the map's notes beside it. `clear`: Clear track is there too, and is set
    /// when it is clicked.
    pub fn toolbar(&mut self, ui: &mut Ui, at: Rect, plan: &mut Plan, clear: Option<&mut bool>) -> (Rect, egui::Pos2) {
        let picked = Tool::picked().filter(|_| self.area.is_none());
        let groups = [ADD.len(), SURVEY.len(), FENCE.len(), AREAS.len(), 1];
        let groups = if clear.is_some() { &groups[..] } else { &groups[..4] };
        let (spots, columns, high) = arrange(groups, at.height());
        let wide = columns as f32 * (TOOL.x + PAD * 2.0);
        let back = Rect::from_min_size(at.min, vec2(wide, high));
        crate::map_ui::cover(ui, back, "tools cover");
        let t = theme::of(ui.ctx());
        ui.painter().rect(
            back,
            4.0,
            t.bg_panel.gamma_multiply(0.92),
            egui::Stroke::new(1.0, t.border),
            egui::StrokeKind::Outside,
        );
        let place = |(c, y): (usize, f32)| Rect::from_min_size(back.min + vec2(PAD + c as f32 * (TOOL.x + PAD * 2.0), y), TOOL);
        for (c, y) in spots.iter().skip(1).filter_map(|g| g.first().copied()).filter(|s| s.1 > PAD) {
            let left = back.left() + c as f32 * (TOOL.x + PAD * 2.0);
            let line = egui::Stroke::new(1.0, t.border);
            ui.painter().hline(left..=left + TOOL.x + PAD * 2.0, back.top() + y - 3.0, line);
        }
        for (rows, spots) in [&ADD[..], &SURVEY[..], &FENCE[..]].into_iter().zip(&spots) {
            for ((tool, icon, name, hint), spot) in rows.iter().zip(spots) {
                let on = picked == Some(*tool);
                let colors = match tool.mode() {
                    Mode::Survey => Some((t.survey, t.accent_dim)),
                    _ => tool.colors(),
                };
                let hint = format!("{hint}. Click again to put it down.");
                if tool_button(ui, place(*spot), icon, name, on, &hint, colors) {
                    self.pick(plan, (!on).then_some(*tool));
                }
            }
        }
        for ((area, icon, name, hint), spot) in AREAS.iter().zip(spots.get(3).into_iter().flatten()) {
            if tool_button(ui, place(*spot), icon, name, self.area == Some(*area), hint, None) {
                self.pick_area(plan, *area);
            }
        }
        if let Some((clear, spot)) = clear.zip(spots.get(4).and_then(|g| g.first())) {
            let (icon, name, hint) = CLEAR;
            *clear = tool_button(ui, place(*spot), icon, name, false, hint, None);
        }
        // Beside the tools of the area being drawn, so that no tool moves.
        let top = |group: usize| spots.get(group).and_then(|g| g.first()).map_or(back.top(), |s| place(*s).top());
        let beside = |group: usize| pos2(back.right() + 6.0, top(group));
        if plan.runway_drawing.is_some() && runway_status(ui, beside(0) + vec2(0.0, 4.0 * (TOOL.y + GAP))) {
            plan.runway_drawing = None;
        }
        let survey = plan.survey_drawing.and_then(|id| plan.survey_of(id));
        if let Some((n, line)) = survey.map(|v| (survey_handles(v).len(), v.line.is_some())) {
            let hint = if line {
                "Finish this survey line (Esc); drag its points to change it"
            } else {
                "Finish this survey area (Esc); drag its corners to change it"
            };
            if status(ui, beside(1), n, line, hint) {
                plan.survey_drawing = None;
            }
        }
        if self.drawing.is_some()
            && status(
                ui,
                beside(2),
                self.corners(plan),
                false,
                "Finish this polygon (Esc); the next click starts a new one",
            )
        {
            self.drawing = None;
        }
        (back, self.below(ui, pos2(back.right() + 6.0, at.top()), plan))
    }

    /// Beside the column's top: what is selected of each list, and which line is which.
    fn below(&mut self, ui: &mut Ui, at: egui::Pos2, plan: &mut Plan) -> egui::Pos2 {
        let n = plan.selected_counts();
        let b = egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(260.0, 200.0)));
        let r = ui.scope_builder(b, |ui| {
            if n.iter().filter(|n| **n > 0).count() >= 2 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let what = ["waypoints", "fence items", "rally points"];
                    for ((k, n), what) in KINDS.into_iter().zip(n).zip(what).filter(|l| l.0.1 > 0) {
                        let show = ui.button(format!("{} {n}", kind_name(k)));
                        if show.on_hover_text(format!("Show the selected {what} in the Mission panel")).clicked() {
                            plan.set_mode(k.into());
                        }
                        if ui.small_button("✕").on_hover_text("Take these out of the selection").clicked() {
                            plan.unselect(k);
                        }
                    }
                });
            }
            // Only the plan drawn, and nothing to compare it with: nothing to tell apart.
            let l = &self.lists;
            if l.legend.vehicle || l.legend.note.is_some() {
                l.legend.ui(ui, l.home.as_ref());
            }
        });
        let used = r.response.rect.height();
        at + vec2(0.0, if used > 1.0 { used + 4.0 } else { 0.0 })
    }
}

/// The runway being drawn has its threshold. Whether it is given up.
fn runway_status(ui: &mut Ui, at: egui::Pos2) -> bool {
    beside(ui, at, |ui| {
        ui.label("Click the runway's far end");
        ui.button("Cancel").on_hover_text("Drop this runway (Esc)").clicked()
    })
}

/// A box beside the tools.
fn beside(ui: &mut Ui, at: egui::Pos2, add: impl FnOnce(&mut Ui) -> bool) -> bool {
    let t = theme::of(ui.ctx());
    let b = egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(230.0, 40.0)));
    let r = ui.scope_builder(b, |ui| {
        let frame = egui::Frame::new().fill(t.bg_panel).corner_radius(4.0).stroke(egui::Stroke::new(1.0, t.border));
        frame.inner_margin(6.0).show(ui, |ui| ui.horizontal(add).inner)
    });
    r.inner.inner
}

/// How many corners the area being drawn has, and Finish.
fn status(ui: &mut Ui, at: egui::Pos2, n: usize, line: bool, hint: &str) -> bool {
    let (what, least) = if line { ("point", 2) } else { ("corner", 3) };
    let s = if n == 1 { "" } else { "s" };
    let needs = if n < least { format!(" (needs {least}+)") } else { String::new() };
    beside(ui, at, |ui| {
        ui.label(format!("{n} {what}{s}{needs}"));
        ui.button("Finish").on_hover_text(hint).clicked()
    })
}

pub fn add_circle_survey(plan: &mut Plan, at: LatLon) {
    let v = survey_rows::new_circle_survey(plan.surveys(), [at.0, at.1], DEFAULT_ALT.get(), DEFAULT_FRAME.get());
    let id = v.id;
    plan.edit_surveys(None, |all| all.push(v));
    survey_ui::select(plan, id);
}

/// A new survey area or line with its first corner; clicks add more.
pub fn start_survey(plan: &mut Plan, at: LatLon, line: bool) {
    let id = survey_ui::add(plan, vec![[at.0, at.1]], line);
    survey_ui::draw(plan, Some(id));
}

/// The survey area there; the smallest of several.
fn survey_at(plan: &Plan, at: LatLon) -> Option<u32> {
    use super::geo::unwrap_lon;
    let holds = |a: &[[f64; 2]]| {
        let mut odd = false;
        for (p, q) in a.iter().zip(a.iter().cycle().skip(1)) {
            let (px, qx) = (unwrap_lon(at.1, p[1]), unwrap_lon(at.1, q[1]));
            if (p[0] > at.0) != (q[0] > at.0) && at.1 < (qx - px) * (at.0 - p[0]) / (q[0] - p[0]) + px {
                odd = !odd;
            }
        }
        odd
    };
    let size = |a: &[[f64; 2]]| super::survey::area_m2(a);
    let inside = plan.surveys().iter().filter(|v| v.area.len() >= 3 && holds(&v.area));
    inside.min_by(|a, b| size(&a.area).total_cmp(&size(&b.area))).map(|v| v.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_ui::draw::testing::Hand;

    #[test]
    fn tools_take_more_columns_on_a_low_map() {
        let groups = [5, 3, 5, 2];
        for height in [1000.0, 480.0, 240.0, 160.0, 60.0] {
            let (spots, columns, high) = arrange(&groups, height);
            assert_eq!(spots.iter().map(Vec::len).collect::<Vec<_>>(), groups);
            assert!(high <= height, "{height}: {high}");
            let mut all: Vec<_> = spots.into_iter().flatten().map(|(c, y)| (c, y as i32)).collect();
            assert!(all.iter().all(|s| s.0 < columns));
            all.dedup();
            assert_eq!(all.len(), 15, "{height}: each has a place of its own");
        }
        assert_eq!([1000.0, 480.0].map(|h| arrange(&groups, h).1), [1, 2]);
    }

    #[test]
    fn clear_track_is_a_tool_of_a_map_that_shows_the_track() {
        let (mut layer, mut plan) = (MissionLayer::default(), Plan::default());
        let room = Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 1000.0));
        let mut hand = Hand::new(600.0, 1000.0);
        hand.frame(vec![], &mut |ui| {
            layer.toolbar(ui, room, &mut plan, None);
        });
        assert!(hand.shows("Lasso") && !hand.shows("Clear track"));
        let mut cleared = 0;
        let mut panel = |ui: &mut Ui| {
            let mut clear = false;
            layer.toolbar(ui, room, &mut plan, Some(&mut clear));
            cleared += usize::from(clear);
        };
        hand.frame(vec![], &mut panel);
        hand.click("Clear track", egui::PointerButton::Primary, &mut panel);
        assert_eq!(cleared, 1);
    }
}
