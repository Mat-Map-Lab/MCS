//! The buttons over the map (src/panels/map/MapControls.tsx): tools top left, the view top right,
//! and the Layers panel.

use eframe::egui::{self, Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use super::icons::{self, Icon};
use super::{MapCx, layers};
use crate::map_view::MapView;
use crate::map_world::MapWorld;
use crate::mission::layers::Role;
use crate::plan::{Mode, Plan};
use crate::terrain::{MAX_DIST, MIN_DIST};
use crate::theme;
use crate::tiles::MapType;

pub const TOOL: egui::Vec2 = vec2(58.0, 42.0);
const VIEW: f32 = 29.0;
/// Between a column and the map's edge.
const EDGE: f32 = 10.0;

/// A button in one of the columns: it looks like the panel it is on until pointed at or on.
fn plate(ui: &mut Ui, size: egui::Vec2, on: bool, hint: &str) -> (Rect, Response, Color32) {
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
    ui.painter()
        .rect(rect, CornerRadius::same(4), back, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let color = if !ui.is_enabled() { t.text_muted.gamma_multiply(0.5) } else { t.text };
    (rect, r.on_hover_text(hint).on_disabled_hover_text(hint), color)
}

/// A tool: a picture over its name.
pub fn tool(ui: &mut Ui, icon: Icon, name: &str, on: bool, hint: &str) -> bool {
    let (r, response, color) = plate(ui, TOOL, on, hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    icons::paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 6.0), vec2(22.0, 22.0)), icon, color);
    let at = pos2(r.center().x, r.bottom() - 4.0);
    ui.painter()
        .text(at, egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(10.0), color);
    response.clicked()
}

/// A tool of the plan's column, which is drawn round them. `colors`: its picture's, and its
/// background's when on.
pub fn tool_button(ui: &mut Ui, at: Rect, icon: Icon, name: &str, on: bool, hint: &str, colors: Option<(Color32, Color32)>) -> bool {
    let r = ui.interact(at, ui.scope_id().with(name), Sense::click());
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
    r.on_hover_text(hint).clicked()
}

fn view(ui: &mut Ui, icon: Icon, name: &str, on: bool, hint: &str) -> bool {
    let (r, response, color) = plate(ui, vec2(VIEW, VIEW), on, hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    icons::paint(ui.painter(), r.shrink(5.5), icon, color);
    response.clicked()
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

impl MapView {
    pub(crate) fn controls(&mut self, w: &mut MapWorld, ui: &mut Ui, rect: Rect, plan: &mut Plan, cx: &MapCx<'_>) {
        let (flight, editing) = (self.flight, self.role() == Role::Plan);
        let left = Rect::from_min_size(rect.min + vec2(EDGE, EDGE), vec2(TOOL.x, rect.height()));
        if editing {
            let room = Rect::from_min_max(left.min, rect.max - vec2(EDGE, EDGE));
            self.mission.toolbar(ui, room, plan);
        }
        column(ui, left, |ui| {
            if let Some(log) = &mut self.log {
                log.tools(ui);
                return;
            }
            if flight {
                let hint = "Edit plan: switch this map to Plan mode to change the mission, geofence and rally points (Done switches back)";
                if tool(ui, icons::WAYPOINT, "Edit plan", false, hint) {
                    self.over.edit_plan = true;
                }
                if tool(ui, icons::CLEAR, "Clear track", false, super::CLEAR_TRACK) {
                    w.clear_tracks();
                }
            }
        });

        let right = Rect::from_min_size(rect.right_top() + vec2(-EDGE - VIEW, EDGE), vec2(VIEW, rect.height()));
        column(ui, right, |ui| self.view_buttons(w, ui, rect, plan, cx));
    }

    fn view_buttons(&mut self, w: &MapWorld, ui: &mut Ui, rect: Rect, plan: &Plan, cx: &MapCx<'_>) {
        let (flight, flat) = (self.flight, self.three_d.is_none());
        for (icon, name, by) in [(icons::PLUS, "Zoom in", 1.0), (icons::MINUS, "Zoom out", -1.0)] {
            if view(ui, icon, name, false, name) {
                match &mut self.three_d {
                    Some(t) => t.orbit.dist = (t.orbit.dist * f64::exp2(-by)).clamp(MIN_DIST, MAX_DIST),
                    None => {
                        let mut to = self.going_to();
                        to.zoom_at(by, [0.0; 2]);
                        self.ease_to(to, 0.3);
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        if let Some(t) = &mut self.three_d {
            let (r, response, color) = plate(ui, vec2(VIEW, VIEW), false, "North up");
            icons::compass(ui.painter(), r.shrink(3.0), t.orbit.bearing as f32, color);
            if response.clicked() {
                t.orbit.bearing = 0.0;
            }
        }
        let zoom = self.three_d.as_ref().map_or(self.camera.zoom, |t| t.orbit.to_2d(self.size_px[1]).zoom);
        let t = theme::of(ui.ctx());
        let (r, response) = ui.allocate_exact_size(vec2(VIEW, 18.0), Sense::hover());
        ui.painter().rect_filled(r, 4.0, t.bg_panel.gamma_multiply(0.92));
        let center = egui::Align2::CENTER_CENTER;
        ui.painter().text(r.center(), center, format!("{zoom:.1}"), theme::bold(11.0), t.text);
        response.on_hover_text("Zoom level");
        ui.add_space(4.0);

        if view(ui, icons::THREE_D, "3D", !flat, "3D terrain") {
            self.set_three_d(flat, w, ui.ctx());
        }
        if flight {
            let hint = "Follow: keep the selected vehicle centered (dragging the map stops it)";
            if view(ui, icons::FOLLOW, "Follow", self.follow, hint) {
                self.set_follow(!self.follow);
            }
            if view(ui, icons::CENTER, "Center", false, "Center on the selected vehicle") {
                self.center_on_vehicle(w);
            }
        }
        // The Log Map's are the log's, whatever the plan has.
        let (none, hint) = match &self.log {
            Some(l) => (l.extent.is_empty(), "Zoom to the log's tracks"),
            None => {
                let hint = "Fit: zoom to show the whole plan (mission, geofence, rally points, survey areas, ground stations)";
                (
                    self.to_fit(plan, cx).is_empty(),
                    if flight {
                        "Fit: zoom to the mission, geofence and rally points"
                    } else {
                        hint
                    },
                )
            }
        };
        ui.add_enabled_ui(!none, |ui| {
            if view(ui, icons::FIT, "Fit", false, hint) {
                match self.log.as_ref().map(|l| l.extent.clone()) {
                    Some(points) => self.show_points(&points, 0.4),
                    None => self.show_all(&self.to_fit(plan, cx)),
                }
            }
        });
        let open = self.over.layers_open;
        if view(ui, icons::LAYERS, "Layers", open, "Map type and what the map shows") {
            self.over.layers_open = !open;
        }
        if self.over.layers_open {
            let top = ui.min_rect().bottom() - VIEW;
            self.layers_panel(ui, rect, top, plan.mode());
        }
    }

    fn layers_panel(&mut self, ui: &mut Ui, rect: Rect, top: f32, mode: Mode) {
        const WIDTH: f32 = 250.0;
        // Beside its button; higher when there is no room below.
        let right = rect.right() - EDGE - VIEW - 6.0;
        let id = ui.scope_id().with("layers");
        let high: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(300.0);
        let top = top.min(rect.bottom() - high - EDGE).max(rect.top() + EDGE);
        let area = Rect::from_min_max(pos2((right - WIDTH).max(rect.left()), top), pos2(right, rect.bottom() - EDGE));
        let t = theme::of(ui.ctx());
        let shown = Rect::from_min_size(area.min, vec2(area.width(), high.min(area.height())));
        super::cover(ui, shown, "layers cover");
        let r = ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            egui::Frame::new()
                .fill(t.bg_panel)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(6.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_width(area.width() - 18.0);
                    egui::ScrollArea::vertical().max_height(area.height() - 18.0).show(ui, |ui| {
                        self.layers_content(ui, mode);
                    });
                })
                .response
                .rect
        });
        if r.inner.height() != high {
            ui.data_mut(|d| d.insert_temp(id, r.inner.height()));
            ui.ctx().request_repaint();
        }
    }

    fn layers_content(&mut self, ui: &mut Ui, mode: Mode) {
        let title = |ui: &mut Ui, text: &str| {
            ui.add_space(2.0);
            ui.label(egui::RichText::new(text.to_uppercase()).font(theme::bold(11.0)).weak());
        };
        ui.horizontal(|ui| {
            title(ui, "Base map");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✕").on_hover_text("Close").clicked() {
                    self.over.layers_open = false;
                }
            });
        });
        for m in MapType::ALL {
            if ui.radio(self.map_type() == m, m.name()).clicked() {
                self.set_map_type(m);
            }
        }
        if let Some(t) = &mut self.three_d {
            ui.add(egui::Slider::new(&mut t.exaggeration, 1.0..=5.0).text("Exaggeration"));
        }
        let mut hidden = self.hidden().get();
        crate::mission::layers::ui(ui, self.role(), mode, &mut hidden, title);
        if self.flight {
            ui.horizontal(|ui| {
                layers::TRACK.ui(ui, &mut hidden);
                layers::track_length(ui);
            });
            for l in [&layers::HEADING, &layers::BEARING, &layers::GUIDED] {
                l.ui(ui, &mut hidden);
            }
        }
        if self.log.is_none() {
            self.hidden().set(&hidden);
        }
        if let Some(log) = &self.log {
            log.layers(ui, title);
            return;
        }
        ui.checkbox(&mut self.sim_start.shown, "Simulator start")
            .on_hover_text("Where SIMULATE starts the simulated vehicle (right-click the map: Set simulator start here)");
    }
}
