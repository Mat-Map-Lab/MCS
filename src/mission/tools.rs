//! The tools that add to the mission on a map: their column, what a click with each does, the area
//! being drawn, and what is selected across lists. The one in hand is the mission's
//! (`plan::Tool`): picking one never changes the Mission panel's tab.

use eframe::egui::{self, Color32, Key as Button, Modifiers, Rect, Ui, pos2, vec2};
use mcs_mission::MissionKind;
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::geo::LatLon;
use super::survey::survey_handles;
use super::survey_rows;
use crate::map_edit::MissionLayer;
use crate::map_ui::controls::{Face, TOOL, menu_arrow, tool_button};
use crate::map_ui::icons::{self, Icon};
use crate::plan::drawn::{corners, kind_of};
use crate::plan::{DEFAULT_ALT, DEFAULT_FRAME, Drawing, Element, KINDS, Plan, ShapeKind, Tool, is_inclusion};
use crate::theme;

/// Between two tools, and around them.
const GAP: f32 = 2.0;
const PAD: f32 = 3.0;

/// Where each tool of these groups goes (its column and top), how many columns there are and how
/// high they are. Each column is filled before the next, so that they cover little of a low map.
fn arrange(groups: &[usize], height: f32) -> (Vec<Vec<(usize, f32)>>, usize, f32) {
    let step = TOOL.y + GAP;
    let room = height - PAD;
    let (mut col, mut y, mut high) = (0, PAD, 0.0f32);
    let mut spots = Vec::new();
    for n in groups {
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

/// Where a menu of the tools opens: beside all of them (`back`), so that it covers none, or under
/// them where they are one row. `at`: its button.
fn menu_place(back: Rect, at: Rect) -> (Rect, egui::RectAlign) {
    if one_row(back) {
        (Rect::from_x_y_ranges(at.x_range(), back.y_range()), egui::RectAlign::BOTTOM_START)
    } else {
        (Rect::from_x_y_ranges(back.x_range(), at.y_range()), egui::RectAlign::RIGHT_START)
    }
}

fn one_row(back: Rect) -> bool {
    back.height() < TOOL.y * 2.0
}

/// The tools in groups, as the column has them. `clear`: with Clear track.
fn groups(clear: bool) -> &'static [usize] {
    const ALL: [usize; 4] = [ADD.len(), MENUS.len(), AREAS.len(), 1];
    if clear { &ALL } else { ALL.split_last().map_or(&[], |(_, tools)| tools) }
}

/// How wide `columns` are.
fn columns_wide(columns: usize) -> f32 {
    columns as f32 * (TOOL.x + PAD * 2.0)
}

/// How wide the tools are on a map with room this `high`.
pub fn width(high: f32, clear: bool) -> f32 {
    columns_wide(arrange(groups(clear), high).1)
}

const GREEN: Color32 = Color32::from_rgb(0x3d, 0xdc, 0x84);
const RED: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);
const AMBER: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
/// The waypoint markers' yellow, and a darker one that shows on a light theme's white.
const YELLOW: Color32 = Color32::from_rgb(0xff, 0xe1, 0x4d);
const DARK_YELLOW: Color32 = Color32::from_rgb(0xa8, 0x7b, 0x00);

/// Icon, name and hint. Those used all the time are in the column itself, the others in its menus.
type Row = (Tool, Icon, Msg, Msg);
const ADD: [Row; 2] = [
    (
        Tool::Home,
        icons::HOME,
        msg!("map tool: the plan's home" => "Home"),
        msg!("Home tool: a click on the map puts the mission's home there, on the ground"),
    ),
    (
        Tool::Waypoint,
        icons::WAYPOINT,
        msg!("map tool" => "Waypoint"),
        msg!("Waypoint tool: a click on the map adds a waypoint at the end of the mission"),
    ),
];
const PLACES: [Row; 3] = [
    (
        Tool::Rally,
        icons::RALLY,
        msg!("map tool" => "Rally point"),
        msg!("Rally point tool: a click on the map adds a rally point"),
    ),
    (
        Tool::Gcs,
        icons::ANTENNA,
        msg!("map tool: ground station" => "GCS"),
        msg!("Ground station tool: a click on the map adds another crew's ground station (Antenna LOS); drag one to move it"),
    ),
    (
        Tool::Runway,
        icons::RUNWAY,
        msg!("map tool: draw a runway, abbreviated" => "RWY"),
        msg!("Runway tool: click the landing threshold, then the far end; waypoints can then be held on its approach"),
    ),
];
const SURVEY: [Row; 3] = [
    (
        Tool::Survey,
        icons::SURVEY,
        msg!("map tool" => "Survey polygon"),
        msg!("Survey polygon: click the map for each corner, then Finish; a click on an area selects it"),
    ),
    (
        Tool::SurveyCircle,
        icons::SURVEY_CIRCLE,
        msg!("map tool" => "Survey circle"),
        msg!("Survey circle: click its center, then drag its edge or type the radius; a click on an area selects it"),
    ),
    (
        Tool::SurveyLine,
        icons::SURVEY_LINE,
        msg!("map tool" => "Survey line"),
        msg!("Survey line: click the map along a road, river or shore, then Finish; a click on an area selects it"),
    ),
];
const FENCE: [Row; 5] = [
    (
        Tool::PolyIn,
        icons::POLYGON,
        msg!("fence tool: inclusion polygon" => "Inclusion"),
        msg!("Polygon the vehicle must stay inside: click the map for each corner, then Finish (or Esc)"),
    ),
    (
        Tool::PolyOut,
        icons::POLYGON_OUT,
        msg!("fence tool: exclusion polygon" => "Exclusion"),
        msg!("Polygon the vehicle must stay out of: click the map for each corner, then Finish (or Esc)"),
    ),
    (
        Tool::CircleIn,
        icons::CIRCLE,
        msg!("fence tool: inclusion circle, abbreviated" => "Incl. circle"),
        msg!("Circle the vehicle must stay inside: click the center (radius from the Circle radius default; drag its handle to change)"),
    ),
    (
        Tool::CircleOut,
        icons::CIRCLE_OUT,
        msg!("fence tool: exclusion circle, abbreviated" => "Excl. circle"),
        msg!("Circle the vehicle must stay out of: click the center"),
    ),
    (
        Tool::Return,
        icons::RETURN,
        msg!("fence tool: the fence return point" => "Return"),
        msg!(
            "Fence return point: click to place or move it. ArduPlane flies here after a breach only if FENCE_ACTION is 6 or 7 (Guided) and FENCE_RET_RALLY is 0"
        ),
    ),
];
const SHAPES: [Row; 3] = [
    (
        Tool::ShapePolygon,
        icons::DRAW_POLYGON,
        msg!("Overlay area"),
        msg!(
            "Draw an area into the selected overlay, or a new one: click the map for each corner, then Finish. It is for reference, until you make a survey or fence from it"
        ),
    ),
    (
        Tool::ShapeLine,
        icons::DRAW_LINE,
        msg!("Overlay line"),
        msg!(
            "Draw a line into the selected overlay, or a new one: click the map for each point, then Finish. It is for reference, until you make a survey from it"
        ),
    ),
    (
        Tool::ShapePoint,
        icons::DRAW_POINT,
        msg!("Overlay point"),
        msg!("Put a point into the selected overlay, or a new one, for reference: click the map"),
    ),
];
/// Tools of one kind behind one button of the column: it is the one used last,
/// under the name of them all until it is in hand; its arrow opens them.
struct Menu {
    id: &'static str,
    name: Msg,
    hint: Msg,
    rows: &'static [Row],
}

const MENUS: [Menu; 4] = [
    Menu {
        id: "places menu",
        name: msg!("map tools, a menu: rally point, ground station, runway" => "Places"),
        hint: msg!("Tools for places on the ground: a rally point, another crew's ground station, a runway"),
        rows: &PLACES,
    },
    Menu {
        id: "survey menu",
        name: msg!("map tools, a menu" => "Survey"),
        hint: msg!("Survey tools: a polygon, a circle, or a line along a road, river or shore"),
        rows: &SURVEY,
    },
    Menu {
        id: "fence menu",
        name: msg!("map tools, a menu" => "Fence"),
        hint: msg!("Fence tools: polygons and circles to stay inside or out of, and the return point"),
        rows: &FENCE,
    },
    Menu {
        id: "overlay menu",
        name: msg!("map tools, a menu" => "Overlay"),
        hint: msg!("Overlay tools: draw an area, a line or a point for reference"),
        rows: &SHAPES,
    },
];
/// The places of these in `MENUS`, for what is shown beside them.
const PLACES_MENU: usize = 0;
const SURVEY_MENU: usize = 1;
const FENCE_MENU: usize = 2;
const OVERLAY_MENU: usize = 3;

/// Not a tool to pick: on a 3D map, which shows the vehicle's track while the plan is edited.
const CLEAR: (Icon, Msg, Msg) = (icons::CLEAR, msg!("Clear track"), crate::map_ui::CLEAR_TRACK);

const AREAS: [Row; 2] = [
    (
        Tool::Box,
        icons::BOX,
        msg!("map tool: box select" => "Box"),
        msg!(
            "Box select: drag a rectangle to select the points inside it, of every list shown (hold Ctrl to add to the selection). Shift+drag does this without picking the tool."
        ),
    ),
    (
        Tool::Lasso,
        icons::LASSO,
        msg!("map tool: lasso select" => "Lasso"),
        msg!("Lasso select: draw a loop around the points to select, of every list shown (hold Ctrl to add to the selection)."),
    ),
];

/// The kind of thing it adds, whose layer has to be shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Adds {
    List(MissionKind),
    Survey,
    Station,
    Runway,
    /// Of an overlay.
    Shape,
}

pub fn adds(tool: Tool) -> Option<Adds> {
    Some(match tool {
        Tool::Home | Tool::Waypoint => Adds::List(MissionKind::Mission),
        Tool::Rally => Adds::List(MissionKind::Rally),
        Tool::Survey | Tool::SurveyCircle | Tool::SurveyLine | Tool::Center(_) => Adds::Survey,
        Tool::Gcs | Tool::Place(_) => Adds::Station,
        Tool::Runway => Adds::Runway,
        Tool::ShapePolygon | Tool::ShapeLine | Tool::ShapePoint => Adds::Shape,
        Tool::PolyIn | Tool::PolyOut | Tool::CircleIn | Tool::CircleOut | Tool::Return => Adds::List(MissionKind::Fence),
        Tool::Box | Tool::Lasso => return None,
    })
}

/// It selects what is dragged round.
pub fn selects(tool: Option<Tool>) -> bool {
    matches!(tool, Some(Tool::Box | Tool::Lasso))
}

/// Its picture's color and, when on, its button's.
fn colors(tool: Tool, t: theme::Theme) -> Option<(Color32, Color32)> {
    match tool {
        Tool::PolyIn | Tool::CircleIn => Some((GREEN, Color32::from_rgb(0x1f, 0x51, 0x33))),
        Tool::PolyOut | Tool::CircleOut => Some((RED, Color32::from_rgb(0x5a, 0x1f, 0x1c))),
        Tool::Waypoint => Some((if t.light { DARK_YELLOW } else { YELLOW }, Color32::from_rgb(0x5c, 0x4d, 0x0a))),
        Tool::Return => Some((AMBER, Color32::from_rgb(0x6b, 0x3a, 0x0c))),
        Tool::Survey | Tool::SurveyCircle | Tool::SurveyLine => Some((t.survey, t.accent_dim)),
        _ => None,
    }
}

pub fn kind_name(k: MissionKind) -> &'static str {
    match k {
        MissionKind::Mission => tr!("Waypoints"),
        MissionKind::Fence => tr!("plan list: the geofence" => "Fence"),
        MissionKind::Rally => tr!("plan list: the rally points" => "Rally"),
    }
}

impl MissionLayer {
    /// The tool in hand, if it is for this map.
    pub fn tool(&self, plan: &Plan) -> Option<Tool> {
        plan.tool().filter(|_| self.editing && plan.tool_on(self.id))
    }

    /// What clicks on this map add to.
    pub fn drawing(&self, plan: &Plan) -> Option<Drawing> {
        plan.drawing().filter(|_| self.tool(plan).is_some())
    }

    fn corners(plan: &Plan) -> usize {
        let rows = plan.doc(MissionKind::Fence).rows();
        plan.fence_drawing().map_or(0, |d| rows.iter().filter(|r| r.poly == Some(d)).count())
    }

    /// Esc ends what is being drawn, then puts the tool down; Enter only ends. Taken from the input:
    /// each is for one map, and one of the two.
    pub(crate) fn keys(&self, ctx: &egui::Context, plan: &mut Plan) {
        let busy = ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        if self.tool(plan).is_none() || busy {
            return;
        }
        let pressed = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if pressed(Button::Escape) {
            plan.escape();
        } else if plan.drawing().is_some() && pressed(Button::Enter) {
            plan.finish_drawing();
        }
    }

    /// A click with a fence tool. While a polygon is being drawn it gets a corner, of its own kind.
    pub(crate) fn click_fence(plan: &mut Plan, at: LatLon, tool: Tool) {
        match tool {
            Tool::CircleIn | Tool::CircleOut => {
                plan.add_circle(at.0, at.1, tool == Tool::CircleIn);
            }
            Tool::Return => plan.set_return_point(at.0, at.1),
            _ => {
                let rows = plan.doc(MissionKind::Fence).rows();
                let drawn = plan.fence_drawing();
                let first = drawn.and_then(|d| rows.iter().find(|r| r.poly == Some(d)));
                let inclusion = first.map_or(tool != Tool::PolyOut, |r| is_inclusion(r.item.command));
                let poly = match (first.is_some(), drawn) {
                    (true, Some(d)) => d,
                    _ => plan.new_polygon(),
                };
                plan.add_vertex(at.0, at.1, poly, inclusion, None, None);
                plan.draw(Drawing::Fence(poly));
            }
        }
    }

    /// A click on the map itself. `under`: the element there.
    pub(crate) fn click_ground(&mut self, plan: &mut Plan, at: LatLon, under: Option<Element>) {
        let tool = self.tool(plan);
        match self.drawing(plan) {
            Some(Drawing::Runway(_)) => {
                plan.runway_click(at);
                // Drawn: the next click doesn't start another one.
                if plan.runway_drawing().is_none() {
                    plan.put_down();
                }
                return;
            }
            Some(Drawing::Survey(id)) => {
                return plan.edit_survey(id, None, |v| {
                    survey_rows::add_corner(v, [at.0, at.1], None);
                });
            }
            Some(Drawing::Shape(k)) => return plan.add_shape_corner(k, None, at, None),
            Some(Drawing::Fence(_)) => return Self::click_fence(plan, at, tool.unwrap_or(Tool::PolyIn)),
            None => {}
        }
        let on_survey = matches!(tool, Some(Tool::Waypoint | Tool::Survey | Tool::SurveyCircle | Tool::SurveyLine));
        if let Some(e) = under.filter(|e| tool.is_none() || (on_survey && matches!(e, Element::Survey(_)))) {
            return match e {
                Element::Overlay(id) => plan.select_shape_near(id, at),
                _ => plan.select_element(Some(e)),
            };
        }
        let Some(tool) = tool else { return };
        match tool {
            Tool::Home if plan.is_locked(Element::Home) => plan.warn(super::map_menu::HOME_LOCKED.tr()),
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
            Tool::PolyIn | Tool::PolyOut | Tool::CircleIn | Tool::CircleOut | Tool::Return => Self::click_fence(plan, at, tool),
            Tool::Center(id) => plan.edit_survey(id, None, |v| {
                survey_rows::set_circle(v, |c| (c.lat, c.lon) = at);
            }),
            Tool::Place(id) => {
                plan.edit_station(id, None, |p| (p.lat, p.lon) = at);
            }
            Tool::ShapePolygon => _ = plan.start_shape(ShapeKind::Polygon, at),
            Tool::ShapeLine => _ = plan.start_shape(ShapeKind::Line, at),
            Tool::ShapePoint => _ = plan.start_shape(ShapeKind::Point, at),
            Tool::Box | Tool::Lasso => {}
        }
        plan.used_tool();
    }

    /// The column, from `at` down; in more columns where the map isn't high enough. Where
    /// there is room for the map's notes beside it. `clear`: Clear track is there too, and is set when
    /// it is clicked.
    pub fn toolbar(&mut self, ui: &mut Ui, at: Rect, plan: &mut Plan, clear: Option<&mut bool>) -> egui::Pos2 {
        let picked = self.tool(plan);
        let (spots, columns, high) = arrange(groups(clear.is_some()), at.height());
        let back = Rect::from_min_size(at.min, vec2(columns_wide(columns), high));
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
        let spots_of = |group: usize| spots.get(group).into_iter().flatten().map(|s| place(*s));
        for (row, at) in ADD.iter().zip(spots_of(0)).chain(AREAS.iter().zip(spots_of(2))) {
            self.row(ui, at, row, None, picked, plan);
        }
        self.tools_open = false;
        for (i, at) in spots_of(1).enumerate() {
            self.tools_open |= self.menu_of(ui, (back, at), i, picked, plan);
        }
        if let Some((clear, at)) = clear.zip(spots_of(3).next()) {
            let (icon, name, hint) = CLEAR;
            let face = Face {
                icon,
                name: name.tr(),
                colors: None,
            };
            *clear = tool_button(ui, at, "clear track", &face, false, hint.tr()).clicked();
        }
        // Beside the menu with the tool that draws it, so that no tool moves.
        let beside = |menu: usize| pos2(back.right() + 6.0, spots_of(1).nth(menu).map_or(back.top(), |r| r.top()));
        let drawing = self.drawing(plan);
        let done = match drawing {
            Some(Drawing::Runway(_)) => runway_status(ui, beside(PLACES_MENU)),
            Some(Drawing::Survey(id)) => plan.survey_of(id).is_some_and(|v| {
                let line = v.line.is_some();
                let hint = if line {
                    tr!("Finish this survey line (Esc); drag its points to change it")
                } else {
                    tr!("Finish this survey area (Esc); drag its corners to change it")
                };
                status(ui, beside(SURVEY_MENU), survey_handles(v).len(), line, hint)
            }),
            Some(Drawing::Shape(k)) => plan.shape_of(k).is_some_and(|s| {
                let line = kind_of(s) == ShapeKind::Line;
                let hint = if line {
                    tr!("Finish this line (Esc); the next click starts a new one")
                } else {
                    tr!("Finish this polygon (Esc); the next click starts a new one")
                };
                status(ui, beside(OVERLAY_MENU), corners(s), line, hint)
            }),
            Some(Drawing::Fence(_)) => {
                let hint = tr!("Finish this polygon (Esc); the next click starts a new one");
                status(ui, beside(FENCE_MENU), Self::corners(plan), false, hint)
            }
            None => false,
        };
        if done {
            plan.finish_drawing();
        }
        self.below(ui, pos2(back.right() + 6.0, at.top()), plan)
    }

    /// One tool: a click picks it up, or puts it down. `group`: its button's name while it isn't in
    /// hand; the hint says which tool it is.
    fn row(&self, ui: &mut Ui, at: Rect, row: &Row, group: Option<Msg>, picked: Option<Tool>, plan: &mut Plan) -> egui::Response {
        let (tool, icon, name, hint) = row;
        let on = picked == Some(*tool);
        let name = name.tr();
        let mut hint = format!(
            "{}. {}",
            hint.tr().trim_end_matches('.'),
            tr!("Click again, press Esc or click off the map to put it down.")
        );
        if group.is_some() && !hint.starts_with(name) {
            hint = format!("{name}\n{hint}");
        }
        let face = Face {
            icon,
            name: group.filter(|_| !on).map_or(name, |g| g.tr()),
            colors: colors(*tool, theme::of(ui.ctx())),
        };
        let button = tool_button(ui, at, name, &face, on, &hint);
        if button.clicked() {
            if on {
                plan.put_down();
            } else {
                plan.pick_up(*tool, self.id);
            }
        }
        button
    }

    /// The tool of a menu used last, with an arrow (or a right-click) for the others of it, which
    /// open beside all the tools (`back`). Whether they are open.
    fn menu_of(&mut self, ui: &mut Ui, (back, at): (Rect, Rect), i: usize, picked: Option<Tool>, plan: &mut Plan) -> bool {
        let (Some(menu), Some(last)) = (MENUS.get(i), self.tools_last.get_mut(i)) else {
            return false;
        };
        if picked.is_some_and(|p| menu.rows.iter().any(|r| r.0 == p)) {
            *last = picked;
        }
        let shown = menu.rows.iter().find(|r| *last == Some(r.0)).or(menu.rows.first());
        let Some(shown) = shown else { return false };
        let button = self.row(ui, at, shown, Some(menu.name), picked, plan);
        let arrow = menu_arrow(ui, at, menu.id, one_row(back), menu.hint.tr());
        let toggle = arrow.clicked() || button.secondary_clicked() || arrow.secondary_clicked();
        let (from, align) = menu_place(back, at);
        let popup = egui::Popup::menu(&arrow).anchor(from).align(align).gap(4.0);
        let popup = popup.open_memory(toggle.then_some(egui::SetOpenCommand::Toggle));
        let shown = popup.show(|ui| {
            let step = TOOL.x + GAP;
            let wide = menu.rows.len() as f32 * step - GAP;
            let (all, _) = ui.allocate_exact_size(vec2(wide, TOOL.y), egui::Sense::hover());
            for (i, row) in menu.rows.iter().enumerate() {
                let at = Rect::from_min_size(all.min + vec2(i as f32 * step, 0.0), TOOL);
                self.row(ui, at, row, None, picked, plan);
            }
        });
        shown.is_some()
    }

    /// Beside the column's top: what is selected of each list, and which line is which.
    fn below(&mut self, ui: &mut Ui, at: egui::Pos2, plan: &mut Plan) -> egui::Pos2 {
        let n = plan.selected_counts();
        let b = egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(260.0, 200.0)));
        let r = ui.scope_builder(b, |ui| {
            if n.iter().filter(|n| **n > 0).count() >= 2 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (k, n) in KINDS.into_iter().zip(n).filter(|l| l.1 > 0) {
                        let hint = match k {
                            MissionKind::Mission => tr!("Show the selected waypoints in the Mission panel"),
                            MissionKind::Fence => tr!("Show the selected fence items in the Mission panel"),
                            MissionKind::Rally => tr!("Show the selected rally points in the Mission panel"),
                        };
                        let show = ui.button(format!("{} {n}", kind_name(k)));
                        if show.on_hover_text(hint).clicked() {
                            plan.show_list(k);
                        }
                        if ui.small_button("✕").on_hover_text(tr!("Take these out of the selection")).clicked() {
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
        ui.label(tr!("Click the runway's far end"));
        ui.button(tr!("Cancel")).on_hover_text(tr!("Drop this runway (Esc)")).clicked()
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
    let least = if line { 2 } else { 3 };
    let text = match (line, n < least) {
        (true, true) => tr!("{n} point (needs {least}+)" | "{n} points (needs {least}+)" % n, least),
        (true, false) => tr!("{n} point" | "{n} points" % n),
        (false, true) => tr!("{n} corner (needs {least}+)" | "{n} corners (needs {least}+)" % n, least),
        (false, false) => tr!("{n} corner" | "{n} corners" % n),
    };
    beside(ui, at, |ui| {
        ui.label(text);
        ui.button(tr!("Finish")).on_hover_text(hint).clicked()
    })
}

pub fn add_circle_survey(plan: &mut Plan, at: LatLon) {
    let v = survey_rows::new_circle_survey(plan.surveys(), [at.0, at.1], DEFAULT_ALT.get(), DEFAULT_FRAME.get());
    let id = v.id;
    plan.edit_surveys(None, |all| all.push(v));
    plan.select_element(Some(Element::Survey(id)));
}

/// A new survey area or line with its first corner; clicks add more.
pub fn start_survey(plan: &mut Plan, at: LatLon, line: bool) {
    let id = add_survey(plan, vec![[at.0, at.1]], line);
    plan.draw(Drawing::Survey(id));
}

/// A new survey, selected.
pub fn add_survey(plan: &mut Plan, points: Vec<[f64; 2]>, line: bool) -> u32 {
    let make = if line { survey_rows::new_line_survey } else { survey_rows::new_survey };
    let v = make(plan.surveys(), points, DEFAULT_ALT.get(), DEFAULT_FRAME.get());
    let id = v.id;
    plan.edit_surveys(None, |all| all.push(v));
    plan.select_element(Some(Element::Survey(id)));
    id
}

/// The survey area there; the smallest of several.
pub fn survey_at(plan: &Plan, at: LatLon) -> Option<u32> {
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
    let inside = plan.surveys().iter().filter(|v| !v.hidden && v.area.len() >= 3 && holds(&v.area));
    inside.min_by(|a, b| size(&a.area).total_cmp(&size(&b.area))).map(|v| v.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_ui::draw::testing::Hand;

    #[test]
    fn tools_take_more_columns_on_a_low_map() {
        let groups = [5, 3, 5, 3, 2]; // More than there are, for more columns.
        for height in [1000.0, 480.0, 240.0, 160.0, 60.0] {
            let (spots, columns, high) = arrange(&groups, height);
            assert_eq!(spots.iter().map(Vec::len).collect::<Vec<_>>(), groups);
            assert!(high <= height, "{height}: {high}");
            let mut all: Vec<_> = spots.into_iter().flatten().map(|(c, y)| (c, y as i32)).collect();
            assert!(all.iter().all(|s| s.0 < columns));
            all.dedup();
            assert_eq!(all.len(), 18, "{height}: each has a place of its own");
        }
        assert_eq!([1000.0, 480.0].map(|h| arrange(&groups, h).1), [1, 2]);
    }

    #[test]
    fn a_menu_opens_clear_of_the_tools_however_they_wrap() {
        for height in [1000.0, 200.0, 110.0, 60.0] {
            let room = Rect::from_min_size(pos2(10.0, 10.0), vec2(900.0, height));
            let (_, columns, high) = arrange(groups(false), height);
            let back = Rect::from_min_size(room.min, vec2(columns_wide(columns), high));
            let (mut layer, mut plan) = (MissionLayer::default(), Plan::default());
            let mut hand = Hand::new(1200.0, 1100.0);
            let mut panel = |ui: &mut Ui| {
                layer.toolbar(ui, room, &mut plan, None);
            };
            hand.frame(vec![], &mut panel);
            open(&mut hand, back, PLACES_MENU, height, &mut panel);
            assert!(hand.shows("RWY"), "{height}: open");
            // Every tool can still be reached.
            for x in 0..columns {
                for y in 0..(high / TOOL.y) as usize {
                    let at = back.min + vec2(columns_wide(x) + 30.0, PAD + 20.0 + y as f32 * (TOOL.y + GAP));
                    let over = hand.ctx.layer_id_at(at);
                    assert!(over.is_none_or(|l| l.order != egui::Order::Foreground), "{height}: {at:?}");
                }
            }
        }
        assert_eq!(arrange(groups(false), 200.0).1, 2, "eight tools, four high");
    }

    #[test]
    fn every_tool_is_in_the_column_or_a_menu_once() {
        let menus = [PLACES_MENU, SURVEY_MENU, FENCE_MENU, OVERLAY_MENU].map(|i| MENUS[i].id);
        assert_eq!(menus, ["places menu", "survey menu", "fence menu", "overlay menu"]);
        let menu_rows = MENUS.iter().flat_map(|m| m.rows);
        let all: Vec<Tool> = ADD.iter().chain(menu_rows).chain(&AREAS).map(|r| r.0).collect();
        assert_eq!(all.len(), 18);
        assert!(all.iter().enumerate().all(|(i, t)| !all[..i].contains(t)));
    }

    /// Click the arrow of a menu.
    fn open(hand: &mut Hand, back: Rect, menu: usize, height: f32, panel: &mut dyn FnMut(&mut Ui)) {
        let (spots, ..) = arrange(groups(false), height);
        let (c, y) = spots[1][menu];
        let pos = back.min + vec2(PAD + columns_wide(c) + TOOL.x - 5.0, y + 10.0);
        hand.frame(vec![egui::Event::PointerMoved(pos)], panel);
        for pressed in [true, false] {
            let (button, modifiers) = (egui::PointerButton::Primary, Modifiers::NONE);
            hand.frame(
                vec![egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
                panel,
            );
        }
        hand.frame(vec![], panel);
    }

    #[test]
    fn a_click_takes_the_tool_used_last_and_the_arrow_shows_the_others() {
        let layer = std::cell::RefCell::new(MissionLayer::default());
        (layer.borrow_mut().editing, layer.borrow_mut().id) = (true, 1);
        let plan = std::cell::RefCell::new(Plan::default());
        let room = Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 1000.0));
        let mut hand = Hand::new(600.0, 1000.0);
        let mut panel = |ui: &mut Ui| {
            layer.borrow_mut().toolbar(ui, room, &mut plan.borrow_mut(), None);
        };
        let left = egui::PointerButton::Primary;
        let tool = || plan.borrow().tool();
        hand.frame(vec![], &mut panel);
        assert!(hand.shows("Fence") && !hand.shows("Inclusion"));
        hand.click("Fence", left, &mut panel);
        assert_eq!(tool(), Some(Tool::PolyIn), "one click");
        assert!(hand.shows("Inclusion") && !hand.shows("Fence"), "in hand it has its own name");
        assert!(!layer.borrow().tools_open);
        hand.click("Inclusion", left, &mut panel);
        assert_eq!(tool(), None, "and it is put down");
        open(&mut hand, room, FENCE_MENU, 1000.0, &mut panel);
        assert!(layer.borrow().tools_open);
        assert_eq!(tool(), None, "the arrow only opens");
        hand.click("Exclusion", left, &mut panel);
        assert_eq!(tool(), Some(Tool::PolyOut));
        assert!(!layer.borrow().tools_open);
        plan.borrow_mut().put_down();
        hand.frame(vec![], &mut panel);
        assert!(hand.shows("Fence") && !hand.shows("Exclusion"));
        hand.click("Fence", left, &mut panel);
        assert_eq!(tool(), Some(Tool::PolyOut), "it stays the button's");
        hand.click("Exclusion", egui::PointerButton::Secondary, &mut panel);
        assert!(layer.borrow().tools_open && hand.shows("Inclusion"), "a right-click opens it too");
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
