//! The buttons over the map (src/panels/map/MapControls.tsx): tools top left, the view top right,
//! and the Layers panel.

use eframe::egui::{self, Color32, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use mcs_ui::tr;

use super::MapCx;
use super::layers::{self, Swatch, section};
use super::view_3d::Seat;
use crate::map_view::MapView;
use crate::map_world::{MapWorld, Offer};
use crate::mission::layers::Role;
use crate::mission::tools;
use crate::plan::Plan;
use crate::theme;
use crate::units::{self, Quantity};
use mcs_mission::MissionKind;
use mcs_ui::icons::{self, Icon, plate, side, view};

pub const TOOL: egui::Vec2 = vec2(58.0, 42.0);
const VIEW: f32 = 29.0;
/// Between a column and the map's edge.
const EDGE: f32 = 10.0;

/// A tool: a picture over its name.
pub fn tool(ui: &mut Ui, icon: Icon, name: &str, on: bool, hint: &str) -> bool {
    let (r, response, color) = plate(ui, TOOL, on, hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    icons::paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 6.0), vec2(22.0, 22.0)), icon, color);
    let at = pos2(r.center().x, r.bottom() - 4.0);
    let font = crate::draw::no_wider(ui, name, egui::FontId::proportional(10.0), r.width() - 4.0);
    ui.painter().text(at, egui::Align2::CENTER_BOTTOM, name, font, color);
    response.clicked()
}

/// What a tool of the plan's column shows. `colors`: its picture's, and its background's when on.
pub struct Face<'a> {
    pub icon: Icon,
    pub name: &'a str,
    pub colors: Option<(Color32, Color32)>,
}

/// A tool of the plan's column, which is drawn round them. `id`: the same whatever it shows.
pub fn tool_button(ui: &mut Ui, at: Rect, id: &str, face: &Face<'_>, on: bool, hint: &str) -> egui::Response {
    let Face { icon, name, colors } = *face;
    let r = ui.interact(at, ui.scope_id().with(id), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let t = theme::of(ui.ctx());
    let (color, back) = colors.unwrap_or((t.text, t.accent_dim));
    let (fill, edge) = match (on, r.hovered()) {
        (true, _) => (back, if colors.is_some() { color } else { t.accent }),
        (false, true) => (t.button_hover(), t.border),
        _ => (Color32::TRANSPARENT, Color32::TRANSPARENT),
    };
    ui.painter().rect(at, 3.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let (icon_color, name_color) = if on { (Color32::WHITE, Color32::WHITE) } else { (color, t.text_muted) };
    icons::paint(
        ui.painter(),
        Rect::from_center_size(at.center() - vec2(0.0, 6.0), vec2(22.0, 22.0)),
        icon,
        icon_color,
    );
    let bottom = pos2(at.center().x, at.bottom() - 3.0);
    let font = |size| egui::FontId::proportional(size);
    let mut text = ui.painter().layout_no_wrap(name.into(), font(10.0), name_color);
    if text.size().x > at.width() - 2.0 {
        let size = 10.0 * (at.width() - 2.0) / text.size().x;
        text = ui.painter().layout_no_wrap(name.into(), font(size), name_color);
    }
    let corner = egui::Align2::CENTER_BOTTOM.anchor_size(bottom, text.size()).min;
    ui.painter().galley(corner, text, name_color);
    r.on_hover_text(hint)
}

/// The arrow at the right of a tool's button (`tool`), which opens the menu with the others of its
/// kind: to the right, or `down`.
pub fn menu_arrow(ui: &mut Ui, tool: Rect, id: &str, down: bool, hint: &str) -> egui::Response {
    const WIDE: f32 = 16.0;
    let at = Rect::from_min_max(pos2(tool.right() - WIDE, tool.top()), tool.max);
    let r = ui.interact(at, ui.scope_id().with(id), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    let t = theme::of(ui.ctx());
    let c = pos2(at.center().x, at.center().y - 6.0);
    if r.hovered() {
        let mark = Rect::from_center_size(c, vec2(WIDE - 2.0, 22.0));
        ui.painter()
            .rect(mark, 3.0, t.button_hover(), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    }
    let turned = |x: f32, y: f32| c + if down { vec2(-y, x) } else { vec2(x, y) };
    let corners = vec![turned(-2.0, -4.0), turned(2.0, 0.0), turned(-2.0, 4.0)];
    let color = if r.hovered() { t.text } else { t.text_muted };
    ui.painter().add(egui::Shape::convex_polygon(corners, color, Stroke::NONE));
    r.on_hover_text(hint)
}

/// `count` of the view's buttons fit in a map this `high`: smaller ones on a low map.
fn side_for(count: f32, high: f32) -> f32 {
    const GAP: f32 = 4.0;
    let room = high - 2.0 * EDGE - 18.0 - 2.0 * GAP;
    (room / count - GAP).clamp(18.0, VIEW)
}

/// The same setting as on SETTINGS > ADS-B traffic, for every Flight Map.
fn traffic_switch(ui: &mut Ui) {
    let mut d = super::adsb::DISPLAY.get();
    let hint = tr!("Aircraft from the vehicles' ADS-B receivers, on every Flight Map (more in SETTINGS > ADS-B traffic)");
    if layers::switch(ui, &mut d.show, tr!("ADS-B traffic"), Swatch::Blank, hint).changed() {
        super::adsb::DISPLAY.set(&d);
    }
}

/// The web planner has none, nor what is theirs.
pub(crate) fn has_vehicles() -> bool {
    crate::platform::edition() != crate::platform::Edition::Planner
}

/// A column of buttons under each other from `at` down.
fn column<R>(ui: &mut Ui, at: Rect, content: impl FnOnce(&mut Ui) -> R) -> R {
    let b = egui::UiBuilder::new().max_rect(at).layout(egui::Layout::top_down(egui::Align::Min));
    ui.scope_builder(b, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        content(ui)
    })
    .inner
}

/// The size (1: normal) for the Layers panel to fit without scrolling, a step nearer than `scale`, at
/// which it is `high`. It grows again only with room to spare, so it never goes to and fro.
fn fitting(high: f32, room: f32, scale: f32) -> f32 {
    const STEP: f32 = 0.05;
    const LEAST: f32 = 0.7;
    if high > room {
        (scale - STEP).max(LEAST)
    } else if scale < 1.0 && high * (scale + STEP) / scale + 10.0 < room {
        (scale + STEP).min(1.0)
    } else {
        scale
    }
}

/// What the Layers panel says of the mission.
struct Notes {
    /// Why there is no expected path.
    no_path: Option<&'static str>,
    /// Of Antenna LOS; true: an error.
    sight: Option<(String, bool)>,
}

impl MapView {
    pub(crate) fn controls(&mut self, w: &mut MapWorld, ui: &mut Ui, rect: Rect, plan: &mut Plan, cx: &MapCx<'_>) {
        self.hud(w, ui, rect, cx);
        let (flight, editing) = (self.flight, self.role() == Role::Plan);
        let left = Rect::from_min_size(rect.min + vec2(EDGE, EDGE), vec2(TOOL.x, rect.height()));
        let mut beside = None;
        if editing {
            let mut clear = false;
            let shows_track = self.three_d.is_some() && has_vehicles();
            let cursor = &self.over.cursor;
            let down_to = |top: Option<f32>| {
                let bottom = top.map_or(rect.bottom() - EDGE, |y| y - 4.0);
                Rect::from_min_max(left.min, pos2(rect.right() - 2.0 * EDGE - VIEW, bottom))
            };
            // Above the scale and the lines under it. On a map too low for that only above whose
            // pictures these are: every tool can be reached.
            let mut room = down_to(cursor.top);
            if tools::width(room.height(), shows_track) > room.width() {
                room = down_to(cursor.credit.map(|c| c.top()));
            }
            let notes = self.mission.toolbar(ui, room, plan, shows_track.then_some(&mut clear));
            if clear {
                w.clear_tracks();
            }
            beside = Some(notes);
        }
        let under = column(ui, left, |ui| {
            if let Some(log) = &mut self.log {
                log.tools(ui);
                return ui.min_rect().bottom();
            }
            if flight {
                let hint = tr!("Edit mission: change the commands, geofence and rally points on this map (Done switches back)");
                if tool(ui, icons::WAYPOINT, tr!("Edit mission"), false, hint) {
                    self.over.edit_plan = true;
                }
                if tool(ui, icons::CLEAR, tr!("Clear track"), false, super::CLEAR_TRACK.tr()) {
                    w.clear_tracks();
                }
            }
            ui.min_rect().bottom()
        });
        let mut under = under;
        if flight && self.log.is_none() {
            let at = Rect::from_min_size(pos2(left.left(), under + 4.0), vec2(300.0, 120.0));
            let lists = &self.mission.lists;
            let used = column(ui, at, |ui| {
                lists.legend.ui(ui, lists.home.as_ref());
                ui.min_rect().height()
            });
            under += if used > 1.0 { used + 4.0 } else { 0.0 };
        }
        self.notes(w, ui, rect, beside.unwrap_or(pos2(left.left(), under + 4.0)));

        let right = Rect::from_min_size(rect.right_top() + vec2(-EDGE - VIEW, EDGE), vec2(VIEW, rect.height()));
        column(ui, right, |ui| self.view_buttons(w, ui, rect, plan, cx));
    }

    fn view_buttons(&mut self, w: &MapWorld, ui: &mut Ui, rect: Rect, plan: &Plan, cx: &MapCx<'_>) {
        let (flight, flat) = (self.flight, self.three_d.is_none());
        let usual = ui.spacing().interact_size;
        let count = if !flat {
            11.0
        } else if flight {
            7.0
        } else {
            5.0
        };
        ui.spacing_mut().interact_size = Vec2::splat(side_for(count, rect.height()));
        let seat = if flat { Seat::Orbit } else { self.seat(w) };
        // The other cameras are where the vehicle is.
        let free = seat == Seat::Orbit;
        for (icon, name, by) in [(icons::PLUS, tr!("Zoom in"), 1.0), (icons::MINUS, tr!("Zoom out"), -1.0)] {
            if ui.add_enabled_ui(free, |ui| view(ui, icon, name, false, name)).inner {
                match &self.three_d {
                    Some(t) => self.mover.zoom(&t.orbit, by),
                    None => {
                        let mut to = self.going_to();
                        to.zoom_at(by, [0.0; 2]);
                        self.ease_to(to, 0.3);
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        if let Some(t) = &self.three_d {
            ui.add_enabled_ui(free, |ui| {
                let (r, response, color) = plate(ui, Vec2::splat(side(ui)), false, tr!("North up"));
                icons::compass(ui.painter(), r.shrink(r.width() * 0.1), t.bearing() as f32, color);
                if response.clicked() {
                    self.mover.nudge(&t.orbit, -t.orbit.bearing, 0.0);
                    ui.ctx().request_repaint();
                }
            });
        }
        let zoom = self.three_d.as_ref().map_or(self.camera.zoom, |t| t.orbit.to_2d(self.size_px[1]).zoom);
        let t = theme::of(ui.ctx());
        let (r, response) = ui.allocate_exact_size(vec2(side(ui), 18.0), Sense::hover());
        ui.painter().rect_filled(r, 4.0, t.bg_panel.gamma_multiply(0.92));
        let center = egui::Align2::CENTER_CENTER;
        ui.painter().text(r.center(), center, format!("{zoom:.1}"), theme::bold(11.0), t.text);
        response.on_hover_text(tr!("Zoom level"));
        ui.add_space(4.0);

        if view(ui, icons::THREE_D, "3D", !flat, tr!("3D terrain")) {
            self.switch_three_d(flat, w, ui.ctx());
        }
        if !flat {
            self.cameras(w, ui, seat, plan);
        } else if flight {
            let hint = tr!("Follow: keep the selected vehicle centered (dragging the map stops it)");
            if view(ui, icons::FOLLOW, tr!("map button: follow the vehicle" => "Follow"), self.follow, hint) {
                self.set_follow(!self.follow);
            }
            if view(
                ui,
                icons::CENTER,
                tr!("map button: center on the vehicle" => "Center"),
                false,
                tr!("Center on the selected vehicle"),
            ) {
                self.center_on_vehicle(w);
            }
        }
        // The Log Map's are the log's, whatever the plan has.
        let (none, hint) = match &self.log {
            Some(l) => (l.extent.is_empty(), tr!("Zoom to the log's tracks")),
            None => {
                let hint = tr!("Fit: zoom to show the whole mission (path, geofence, rally points, survey areas, runways, ground stations)");
                (
                    self.to_fit(plan, cx).is_empty(),
                    if flight {
                        tr!("Fit: zoom to the mission, geofence and rally points")
                    } else {
                        hint
                    },
                )
            }
        };
        ui.add_enabled_ui(!none, |ui| {
            if view(ui, icons::FIT, tr!("map button: zoom to fit" => "Fit"), false, hint) {
                match self.log.as_ref().map(|l| l.extent.clone()) {
                    Some(points) => self.show_points(&points, 0.4),
                    None => self.show_all(&self.to_fit(plan, cx)),
                }
            }
        });
        if !flat {
            let on = seat == Seat::Cockpit;
            let hint = if on {
                tr!("Draw the HUD over the cockpit view")
            } else {
                tr!("The HUD over the view (Cockpit camera)")
            };
            let key = &self.keys.three_d.hud;
            let shown = key.get();
            if ui.add_enabled_ui(on, |ui| view(ui, icons::HUD, "HUD", on && shown, hint)).inner {
                key.set(&!shown);
            }
        }
        let open = self.over.layers_open;
        if view(ui, icons::LAYERS, tr!("Layers"), open, tr!("Map type and what the map shows")) {
            self.over.layers_open = !open;
        }
        if self.over.layers_open {
            let top = ui.min_rect().bottom() - side(ui);
            ui.spacing_mut().interact_size = usual;
            let of = if self.flight { cx.shown.of_vehicle } else { cx.shown.of_plan };
            let notes = Notes {
                no_path: of.expected.off,
                sight: cx.shown.sighted(!self.flight).los.note(),
            };
            self.layers_panel(ui, rect, top, plan.active(), &w.offer, &notes);
        }
    }

    /// The only button over Synthetic Vision, top left.
    pub(crate) fn layers_button(&mut self, ui: &mut Ui, rect: Rect, mode: MissionKind, offer: &Offer) {
        let at = Rect::from_min_size(rect.min + vec2(EDGE, EDGE), vec2(VIEW, rect.height()));
        column(ui, at, |ui| {
            let usual = ui.spacing().interact_size;
            ui.spacing_mut().interact_size = Vec2::splat(VIEW);
            let open = self.over.layers_open;
            if view(ui, icons::LAYERS, tr!("Layers"), open, tr!("Map type and what the map shows")) {
                self.over.layers_open = !open;
            }
            if self.over.layers_open {
                ui.spacing_mut().interact_size = usual;
                self.layers_panel(ui, rect, at.top(), mode, offer, &Notes { no_path: None, sight: None });
            }
        });
    }

    /// Where the 3D view is looked from.
    fn cameras(&mut self, w: &MapWorld, ui: &mut Ui, seat: Seat, plan: &Plan) {
        let vehicle = self.pose_3d(w, std::time::Instant::now()).is_some();
        for s in Seat::ALL {
            let can = vehicle || s == Seat::Orbit;
            let hint = if can {
                s.hint().to_owned()
            } else {
                tr!("{title} (needs a vehicle's position)", title = s.hint())
            };
            if ui.add_enabled_ui(can, |ui| view(ui, s.icon(), s.name(), seat == s, &hint)).inner && vehicle {
                self.set_seat(s);
                ui.ctx().request_repaint();
            }
        }
        let (orbits, with) = (seat == Seat::Orbit, vehicle && self.with_vehicle());
        let (name, hint) = match (vehicle, orbits, with) {
            (false, ..) => (tr!("Orbit home"), tr!("Orbit home again (Home)")),
            (true, false, _) => (tr!("Orbit the vehicle"), tr!("Orbit the vehicle again (Orbit camera)")),
            (true, true, true) => (tr!("Orbit the vehicle"), tr!("Orbiting the vehicle")),
            (true, true, false) => (tr!("Orbit the vehicle"), tr!("Orbit the vehicle again (Home)")),
        };
        if ui.add_enabled_ui(orbits && !with, |ui| view(ui, icons::CENTER, name, false, hint)).inner {
            self.orbit_vehicle(w, plan);
            ui.ctx().request_repaint();
        }
    }

    fn layers_panel(&mut self, ui: &mut Ui, rect: Rect, top: f32, mode: MissionKind, offer: &Offer, notes: &Notes) {
        const WIDTH: f32 = 250.0;
        // Beside its button; higher when there is no room below.
        let right = if self.synthetic {
            (rect.left() + EDGE + VIEW + 6.0 + WIDTH).min(rect.right() - EDGE)
        } else {
            rect.right() - EDGE - VIEW - 6.0
        };
        let id = ui.scope_id().with("layers");
        let (high, scale): (f32, f32) = ui.data(|d| d.get_temp(id)).unwrap_or((300.0, 1.0));
        let top = top.min(rect.bottom() - high - EDGE).max(rect.top() + EDGE);
        let area = Rect::from_min_max(pos2((right - WIDTH).max(rect.left()), top), pos2(right, rect.bottom() - EDGE));
        let t = theme::of(ui.ctx());
        let shown = Rect::from_min_size(area.min, vec2(area.width(), high.min(area.height())));
        super::cover(ui, shown, "layers cover");
        let r = ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            layers::shrink(ui, scale);
            egui::Frame::new()
                .fill(t.bg_panel)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(4.0)
                .shadow(egui::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(115),
                })
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(area.width() - 22.0);
                    let content = egui::ScrollArea::vertical().max_height(area.height() - 18.0).show(ui, |ui| {
                        self.layers_content(ui, mode, offer, notes);
                    });
                    // Its whole height, scrolled or not.
                    content.content_size.y + 18.0
                })
                .inner
        });
        let now = (r.inner, fitting(r.inner, rect.height() - 2.0 * EDGE, scale));
        if now != (high, scale) {
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint();
        }
    }

    fn layers_content(&mut self, ui: &mut Ui, mode: MissionKind, offer: &Offer, notes: &Notes) {
        let three_d = self.three_d.is_some();
        let mut hidden = if three_d { self.keys.three_d.hidden.get() } else { self.hidden().get() };
        let was = hidden.clone();
        if three_d {
            self.terrain_section(ui, &mut hidden);
        }
        if !three_d || !self.keys.three_d.elevation() {
            section(ui, tr!("Base map"));
            self.type_menu(ui, offer, |ui, name, control| layers::field(ui, name, |ui| control(ui)));
        }
        match &self.log {
            Some(log) => log.layers(ui),
            None if three_d => {
                self.layers_3d(ui, mode, &mut hidden);
                if !self.synthetic {
                    self.expected_switch(ui, notes.no_path);
                    self.sight_switch(ui, notes);
                }
            }
            None => {
                crate::mission::layers::ui(ui, self.role(), mode, &mut hidden);
                if self.flight {
                    layers::track(ui, &layers::TRACK, &mut hidden);
                    for l in [&layers::HEADING, &layers::BEARING, &layers::GUIDED] {
                        l.ui(ui, &mut hidden);
                    }
                    traffic_switch(ui);
                }
                self.start_switch(ui, Swatch::Blank);
                self.expected_switch(ui, notes.no_path);
                self.sight_switch(ui, notes);
                crate::mission::layers::leg_lines(ui, &mut hidden);
                super::coverage::switch(ui, &mut hidden);
            }
        }
        if hidden != was {
            let key = if three_d { &self.keys.three_d.hidden } else { self.hidden() };
            key.set(&hidden);
            ui.ctx().request_repaint();
        }
    }

    fn terrain_section(&self, ui: &mut Ui, hidden: &mut Vec<String>) {
        let Some(t) = &self.three_d else { return };
        let keys = &self.keys.three_d;
        section(ui, tr!("Terrain"));
        layers::field(ui, tr!("3D map: what covers the terrain" => "Ground"), |ui| {
            let mut map = !keys.elevation();
            let name = |map: bool| {
                if map {
                    tr!("3D map: terrain covered by the base map" => "Map")
                } else {
                    tr!("Elevation colors")
                }
                .to_owned()
            };
            let hint = tr!("What covers the terrain: colors by elevation, or a map (the base maps of the 2D maps)");
            if layers::choose(ui, "ground", &mut map, &[false, true], name, hint) {
                keys.ground.set(&if map { "map" } else { "elevation" }.into());
            }
        });
        layers::field(ui, tr!("Exaggeration"), |ui| {
            let mut now = keys.exaggeration.get();
            let hint = tr!("How much taller the terrain is drawn than it is");
            if layers::choose(ui, "exaggeration", &mut now, &layers::EXAGGERATIONS, |x| format!("{x}×"), hint) {
                keys.exaggeration.set(&now);
            }
        });
        layers::GRID.ui(ui, hidden);
        let step = t.contours().map(|m| units::of(ui.ctx()).format(Quantity::Alt, m, 0));
        let label = step.map_or(tr!("Contours").into(), |s| tr!("Contours ({contourStep})", contourStep = s));
        layers::CONTOURS.ui_as(ui, hidden, &label);
    }

    fn layers_3d(&mut self, ui: &mut Ui, mode: MissionKind, hidden: &mut Vec<String>) {
        section(ui, tr!("On this map"));
        let mut waypoints = self.keys.three_d.waypoints.get();
        if crate::mission::layers::ui_3d(ui, self.role(), mode, hidden, &mut waypoints) {
            self.keys.three_d.waypoints.set(&waypoints);
        }
        // While the plan is edited too: the selected vehicle's.
        if has_vehicles() {
            layers::track(ui, &layers::TRAIL, hidden);
            for l in [&layers::HEADING, &layers::BEARING].into_iter().filter(|_| !self.synthetic) {
                l.ui(ui, hidden);
            }
        }
        if self.flight && !self.synthetic {
            layers::GUIDED.ui(ui, hidden);
        }
        if !self.synthetic {
            self.start_switch(ui, Swatch::Blank);
        }
        crate::mission::layers::overlays_3d(ui, hidden);
    }

    fn expected_switch(&self, ui: &mut Ui, no_path: Option<&str>) {
        let key = &self.keys.three_d.expected;
        let mut on = key.get();
        if crate::mission::layers::expected_path(ui, &mut on, no_path) {
            key.set(&on);
            ui.ctx().request_repaint();
        }
    }

    fn sight_switch(&self, ui: &mut Ui, notes: &Notes) {
        let key = &self.keys.three_d.los;
        let mut on = key.get();
        if crate::mission::layers::antenna_los(ui, &mut on, notes.sight.as_ref()) {
            key.set(&on);
            ui.ctx().request_repaint();
        }
    }

    fn start_switch(&mut self, ui: &mut Ui, swatch: Swatch) {
        if crate::platform::edition() == crate::platform::Edition::Remote {
            return; // SIMULATE is on the PC
        }
        let hint = tr!("Where SIMULATE starts the simulated vehicle (right-click the map: Set simulator start here)");
        layers::switch(ui, &mut self.sim_start.shown, tr!("Simulator start"), swatch, hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layers_panel_shrinks_to_fit_and_settles() {
        let settle = |full: f32, room: f32| {
            let mut scale = 1.0;
            for _ in 0..20 {
                scale = fitting(full * scale, room, scale);
            }
            assert_eq!(fitting(full * scale, room, scale), scale);
            scale
        };
        assert_eq!(settle(480.0, 700.0), 1.0);
        let s = settle(560.0, 480.0);
        assert!(560.0 * s <= 480.0 && s > 0.75, "{s}");
        assert_eq!(settle(900.0, 300.0), 0.7);
        assert_eq!(fitting(300.0, 700.0, 0.95), 1.0);
    }

    #[test]
    fn the_views_buttons_fit_a_low_map() {
        assert_eq!(side_for(11.0, 800.0), VIEW);
        let s = side_for(11.0, 385.0);
        assert!(s > 24.0 && 11.0 * (s + 4.0) + 26.0 <= 365.1, "{s}");
    }
}
