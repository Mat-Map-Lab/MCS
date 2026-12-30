//! The Elements panel: the mission's surveys, runways, ground stations and overlays in one list,
//! and the settings of the one selected. They shape the lists written to the vehicle, or are there
//! to look at: none is sent itself.

use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use mcs_ui::tr;

use super::geo::{LatLon, home_set};
use super::los::LosReport;
use super::map_menu::{element_items, lock_hint};
use super::overlay_ui::FONT;
use super::survey_rows::{self, AreaSource};
use super::survey_ui::{SurveyPanel, sources};
use super::table::pattern_name;
use super::tools::add_survey;
use super::{gcs_ui, overlay_ui, runway, runway_ui};
use crate::map_ui::icons::{self, Icon};
use crate::plan::{Element, Plan, Tool};
use crate::settings::Key;
use crate::theme;
use crate::units::{self, Quantity, Units};

const ROW: f32 = 26.0;
/// How wide each of a row's buttons is.
const BUTTON: f32 = 24.0;
/// From here on the settings are beside the list, if the panel is low.
const WIDE: f32 = 620.0;
const LIST: f32 = 280.0;
/// The strip between the list and the settings, which is dragged.
const STRIP: f32 = 6.0;
/// The list's height, or its width beside the settings, as the user dragged it; None: as its rows
/// need.
const LIST_HEIGHT: Key<Option<f32>> = Key::new("elements.listHeight", || None);
const LIST_WIDTH: Key<Option<f32>> = Key::new("elements.listWidth", || None);

#[derive(Default)]
pub struct ElementsPanel {
    survey: SurveyPanel,
    /// Whose settings were shown last.
    shown: Option<Element>,
}

/// What it needs beside the mission.
pub struct Cx<'a> {
    /// Of the panel.
    pub copy: &'a str,
    /// The shown vehicle's; (0, 0) is none.
    pub vehicle_home: Option<LatLon>,
    /// From a map with Antenna LOS on.
    pub los: Option<&'a LosReport>,
}

/// For the app to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wish {
    /// Pick a KML file to import.
    OverlayFile,
}

fn icon(e: Element) -> Icon {
    match e {
        Element::Survey(_) => icons::SURVEY,
        Element::Runway(_) => icons::RUNWAY,
        Element::Home | Element::Station(_) => icons::ANTENNA,
        Element::Overlay(_) => icons::OVERLAY,
    }
}

fn color(ui: &Ui, plan: &Plan, e: Element) -> Color32 {
    let t = theme::of(ui.ctx());
    match e {
        Element::Survey(_) => t.survey,
        Element::Runway(_) => t.text,
        Element::Home => gcs_ui::HOME_COLOR,
        Element::Station(id) => plan.station(id).and_then(|p| theme::from_hex(&p.color)).unwrap_or(t.text),
        Element::Overlay(id) => plan.overlay(id).and_then(|o| theme::from_hex(&o.color)).unwrap_or(t.text),
    }
}

pub fn name(plan: &Plan, e: Element) -> String {
    match e {
        Element::Survey(id) => plan.survey_of(id).map(|v| v.name.clone()),
        Element::Runway(id) => plan.runway_of(id).map(|r| r.name.clone()),
        Element::Home => Some(tr!("ground station at the home position" => "Home").into()),
        Element::Station(id) => plan.station(id).map(|p| p.name.clone()),
        Element::Overlay(id) => plan.overlay(id).map(|o| o.name.clone()),
    }
    .unwrap_or_default()
}

/// The faint text after its name.
fn summary(plan: &Plan, e: Element, units: &Units) -> String {
    let station = |height: f64| format!("{} · {}", tr!("Ground station"), units.format(Quantity::Alt, height, 0));
    match e {
        Element::Survey(id) => plan.survey_of(id).map(|v| {
            let pattern = pattern_name(v.settings.pattern);
            let count = plan.rows().iter().filter(|r| r.survey == Some(id)).count();
            match survey_rows::block_start(plan.rows(), id) {
                Some(at) => format!("{pattern} · #{}–{}", at + 1, at + count),
                None => format!("{pattern} · {}", tr!("not in the mission yet")),
            }
        }),
        Element::Runway(id) => plan.runway_of(id).map(|r| {
            let length = units.format(Quantity::Short, runway::length(r), 0);
            let held: Vec<String> = plan.held_on(r).iter().map(|h| h.n.to_string()).collect();
            if held.is_empty() {
                length
            } else {
                format!(
                    "{length} · {}",
                    tr!("a runway's waypoints, by number" => "holds {waypoints}", waypoints = held.join(", "))
                )
            }
        }),
        Element::Home => Some(station(plan.gcs().home_height)),
        Element::Station(id) => plan.station(id).map(|p| station(p.height)),
        Element::Overlay(id) => plan.overlay(id).map(|o| overlay_ui::describe(&o.shapes)),
    }
    .unwrap_or_default()
}

impl ElementsPanel {
    pub fn ui(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>) -> Option<Wish> {
        let mut wish = None;
        ui.horizontal(|ui| wish = add_menu(ui, plan));
        let all = ui.available_rect_before_wrap();
        let beside = all.width() >= WIDE && all.width() > 1.3 * all.height();
        let size = if beside { LIST_WIDTH } else { LIST_HEIGHT }.at(cx.copy);
        let whole = if beside { all.width() } else { all.height() };
        // Room for a row, and for some of the settings.
        let most = (whole - STRIP - if beside { 240.0 } else { 3.0 * ROW }).max(0.0);
        let least = if beside { 140.0 } else { ROW };
        let fit = if beside {
            LIST
        } else {
            (plan.elements().len() as f32 * ROW).min(whole * 0.45)
        };
        let share = size.get().unwrap_or(fit).max(least).min(most);
        let split = |r: Rect, at: f32| {
            if beside {
                r.split_left_right_at_x(r.left() + at)
            } else {
                r.split_top_bottom_at_y(r.top() + at)
            }
        };
        let (list_at, rest) = split(all, share);
        let (strip, form) = split(rest, STRIP);
        ui.scope_builder(UiBuilder::new().max_rect(list_at), |ui| list(ui, plan));
        let r = ui.interact(strip, ui.scope_id().with("strip"), Sense::click_and_drag());
        let t = theme::of(ui.ctx());
        ui.painter()
            .rect_filled(strip, 0.0, if r.hovered() || r.dragged() { t.accent_dim } else { t.bg_bar });
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            let to = if beside { at.x - all.left() } else { at.y - all.top() } - STRIP / 2.0;
            size.set(&Some(to.max(least).min(most)));
        }
        if r.double_clicked() {
            size.set(&None);
        }
        let dragged = r.dragged();
        let r = r.on_hover_cursor(if beside { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
        if !dragged {
            r.on_hover_text(tr!("Drag to give the list more or less room; double-click: as it was"));
        }
        // The one shown before is drawn once more when another is chosen: what was being typed in it
        // counts.
        let last = self.shown.filter(|e| plan.has_element(*e));
        let now = plan.element();
        if self.shown != now {
            self.shown = now;
            ui.ctx().request_repaint();
        }
        ui.scope_builder(UiBuilder::new().max_rect(form), |ui| {
            let Some(e) = last.or(now) else {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.weak(tr!("Select an element here or on the map to change it."));
                });
                return;
            };
            egui::ScrollArea::both().id_salt(("element", e)).auto_shrink(false).show(ui, |ui| {
                ui.push_id(e, |ui| {
                    ui.style_mut().override_font_id = Some(FontId::proportional(FONT));
                    let right = ui.max_rect().left() + form.width() - 8.0;
                    if let Element::Survey(id) = e {
                        return self.survey.ui(ui, plan, id, right);
                    }
                    egui::Frame::new().inner_margin(8.0).show(ui, |ui| match e {
                        Element::Survey(_) => {}
                        Element::Runway(id) => runway_ui::ui(ui, plan, id, right),
                        Element::Home | Element::Station(_) => {
                            let home = cx.vehicle_home.filter(|h| *h != (0.0, 0.0));
                            let home = home.or_else(|| home_set(plan.home()).map(|h| (h.x, h.y)));
                            gcs_ui::ui(ui, plan, e, home, cx.los, right);
                        }
                        Element::Overlay(id) => overlay_ui::ui(ui, plan, id),
                    });
                });
            });
        });
        wish
    }
}

fn list(ui: &mut Ui, plan: &mut Plan) {
    let t = theme::of(ui.ctx());
    let units = units::of(ui.ctx());
    egui::ScrollArea::vertical().id_salt("elements").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for e in plan.elements() {
            // Deleted by the row before.
            if !plan.has_element(e) {
                continue;
            }
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let id = ui.scope_id().with(e);
            let (selected, hidden) = (plan.element() == Some(e), plan.is_hidden(e));
            let label = name(plan, e);
            let (at, buttons) = row.split_left_right_at_x(row.right() - 3.0 * BUTTON);
            let r = ui.interact(at, id, Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, &label));
            let p = ui.painter_at(row);
            if selected || r.hovered() {
                p.rect_filled(row, 0.0, t.bg_raised);
            }
            let see = |c: Color32| if hidden { c.gamma_multiply(0.45) } else { c };
            let mark = Rect::from_center_size(pos2(row.left() + 17.0, row.center().y), vec2(18.0, 18.0));
            icons::paint(&p, mark, icon(e), see(color(ui, plan, e)));
            let (font, ink) = if selected {
                (theme::semibold(t.font_size), t.accent)
            } else {
                (FontId::proportional(t.font_size), t.text)
            };
            let one_line = |text: String, font: FontId, ink: Color32, width: f32| {
                let mut job = egui::text::LayoutJob::simple_singleline(text, font, ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
                p.layout_job(job)
            };
            let from = mark.right() + 7.0;
            let text = one_line(label.clone(), font, see(ink), at.right() - from);
            let after = from + text.size().x + 8.0;
            p.galley(pos2(from, row.center().y - text.size().y / 2.0), text, ink);
            if at.right() - after > 24.0 {
                let text = one_line(summary(plan, e, &units), FontId::proportional(11.5), see(t.text_muted), at.right() - after);
                p.galley(pos2(after, row.center().y - text.size().y / 2.0), text, t.text_muted);
            }
            if r.clicked() {
                plan.select_element(Some(e));
            }
            let [padlock, eye, cross] = [0.0, 1.0, 2.0].map(|i| Rect::from_min_size(buttons.min + vec2(i * BUTTON, 0.0), vec2(BUTTON, ROW)));
            // Home may not be set yet.
            if e != Element::Home || plan.home().is_some() {
                let locked = plan.is_locked(e);
                let lock = ui.interact(padlock, id.with("lock"), Sense::click());
                let what = if locked {
                    tr!("Unlock {name}", name = label)
                } else {
                    tr!("Lock {name}", name = label)
                };
                lock.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &what));
                let ink = match (locked, lock.hovered()) {
                    (true, _) => t.accent,
                    (false, true) => t.text,
                    (false, false) => t.text_muted.gamma_multiply(0.6),
                };
                let picture = if locked { icons::LOCKED } else { icons::UNLOCKED };
                icons::paint(&p, Rect::from_center_size(padlock.center(), vec2(15.0, 15.0)), picture, ink);
                if lock.on_hover_text(lock_hint(locked)).clicked() {
                    plan.set_locked(e, !locked);
                }
            }
            if e == Element::Home {
                r.context_menu(|ui| element_items(ui, plan, e, false));
                continue;
            }
            let show = ui.interact(eye, id.with("show"), Sense::click());
            let what = if hidden {
                tr!("Show {name}", name = label)
            } else {
                tr!("Hide {name}", name = label)
            };
            show.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &what));
            let ink = see(if show.hovered() { t.text } else { t.text_muted });
            icons::paint(&p, Rect::from_center_size(eye.center(), vec2(16.0, 16.0)), icons::COCKPIT, ink);
            if hidden {
                let d = vec2(6.0, -6.0);
                p.line_segment([eye.center() - d, eye.center() + d], Stroke::new(1.5, ink));
            }
            let what = if hidden {
                tr!("Show it on the maps")
            } else {
                tr!("Hide it on the maps: what it does in the mission stays")
            };
            if show.on_hover_text(what).clicked() {
                plan.set_hidden(e, !hidden);
            }
            let delete = ui.interact(cross, id.with("delete"), Sense::click());
            delete.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Delete {name}", name = label)));
            let ink = if delete.hovered() { t.text } else { t.text_muted };
            p.text(cross.center(), Align2::CENTER_CENTER, "✕", FontId::proportional(t.font_size), ink);
            let what = match e {
                Element::Survey(_) => tr!("Delete the survey and its waypoints (Undo brings them back)"),
                Element::Runway(_) => tr!("Delete this runway: the waypoints held on it stay where they are, unlocked (Undo brings it back)"),
                _ => tr!("Delete it (Undo brings it back)"),
            };
            if delete.on_hover_text(what).clicked() {
                plan.remove_element(e);
            }
            r.context_menu(|ui| {
                ui.weak(&label);
                element_items(ui, plan, e, false);
            });
        }
    });
}

fn add_menu(ui: &mut Ui, plan: &mut Plan) -> Option<Wish> {
    let mut wish = None;
    ui.menu_button(tr!("+ Add ▾"), |ui| {
        let tools = |ui: &mut Ui, plan: &mut Plan, rows: &[(Tool, &str, &str)]| {
            for (tool, name, hint) in rows {
                if ui.button(*name).on_hover_text(*hint).clicked() {
                    plan.pick_up_once(*tool);
                    ui.close();
                }
            }
        };
        let surveys = [
            (Tool::Survey, tr!("Survey polygon"), tr!("Click the map for each corner, then Finish (or Esc)")),
            (
                Tool::SurveyCircle,
                tr!("Survey circle"),
                tr!("Click its center on the map, then drag its edge or type the radius"),
            ),
            (
                Tool::SurveyLine,
                tr!("Survey line"),
                tr!("Click the map along a road, river or shore, then Finish (or Esc)"),
            ),
        ];
        tools(ui, plan, &surveys);
        let from = sources(plan);
        let hint = tr!("From a fence polygon, or an overlay's polygon or line (it is copied: changing one doesn't change the other)");
        ui.add_enabled_ui(!from.is_empty(), |ui| {
            ui.menu_button(tr!("Survey from a shape…"), |ui| shapes(ui, plan, from))
                .response
                .on_hover_text(hint)
                .on_disabled_hover_text(tr!("No fence polygons, overlay polygons or lines to start from"));
        });
        ui.separator();
        let others = [
            (
                Tool::Runway,
                tr!("mission table column: the runway whose approach the waypoint is held on" => "Runway"),
                tr!("Click its landing threshold on the map, then its far end"),
            ),
            (
                Tool::Gcs,
                tr!("Ground station"),
                tr!("Click the map where another crew's antenna is, for Antenna LOS"),
            ),
        ];
        tools(ui, plan, &others);
        ui.separator();
        let drawn = [
            (
                Tool::ShapePolygon,
                tr!("Overlay area"),
                tr!("Click the map for each corner, then Finish (or Esc)"),
            ),
            (Tool::ShapeLine, tr!("Overlay line"), tr!("Click the map for each point, then Finish (or Esc)")),
            (Tool::ShapePoint, tr!("Overlay point"), tr!("Click the map where it is")),
        ];
        tools(ui, plan, &drawn);
        let hint = tr!("Lines from a KML, GPX, GeoJSON or shapefile, for reference (airspace, boundaries, roads)");
        if ui.button(tr!("Overlay from a file…")).on_hover_text(hint).clicked() {
            wish = Some(Wish::OverlayFile);
            ui.close();
        }
    });
    wish
}

/// Starts a survey from the shape chosen.
pub fn shapes(ui: &mut Ui, plan: &mut Plan, from: Vec<AreaSource>) {
    for s in from {
        if ui.button(&s.label).clicked() {
            add_survey(plan, s.area, s.line);
            plan.fit = Some(Vec::new());
            ui.close();
        }
    }
}

/// Settings that are for every element of a kind.
pub(super) fn shared(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().max(100.0), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::of(ui.ctx()).border));
    ui.add_space(4.0);
    ui.label(RichText::new(title).font(theme::semibold(FONT)));
    ui.add_space(4.0);
}

/// On while this tool is in hand: a click on it starts it, or puts it down.
pub(super) fn tool_toggle(ui: &mut Ui, plan: &mut Plan, tool: Tool, name: &str, hint: &str) {
    let on = plan.tool() == Some(tool);
    let hint = if on { tr!("Click a map to place it (Esc cancels)") } else { hint };
    let r = gcs_ui::toggle(ui, on, name, hint);
    if on && r.is_pointer_button_down_on() {
        plan.keep_tool();
    }
    if r.clicked() {
        if on {
            plan.put_down();
        } else {
            plan.pick_up_once(tool);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::overlay_ui::tests::Hand;
    use super::*;

    pub fn draw(panel: &mut ElementsPanel, ui: &mut Ui, plan: &mut Plan) {
        let cx = Cx {
            copy: "",
            vehicle_home: None,
            los: None,
        };
        panel.ui(ui, plan, &cx);
    }

    #[test]
    fn the_strip_is_dragged_and_goes_back() {
        use egui::{Event, Modifiers, PointerButton};
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(180.0), None);
        plan.select_element(Some(Element::Home));
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| {
            let cx = Cx {
                copy: "strip test",
                vehicle_home: None,
                los: None,
            };
            // Narrow: the settings are below the list.
            ui.set_width(400.0);
            let at = Rect::from_min_size(ui.max_rect().min, vec2(400.0, 800.0));
            ui.scope_builder(UiBuilder::new().max_rect(at), |ui| panel.ui(ui, p, &cx));
        };
        h.idle(draw);
        let size = LIST_HEIGHT.at("strip test");
        assert_eq!(size.get(), None);
        let row = h.find("Home").y;
        let from = pos2(200.0, row + ROW / 2.0 + STRIP / 2.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.frame(vec![Event::PointerMoved(from)], Modifiers::NONE, draw);
        h.frame(vec![button(from, true)], Modifiers::NONE, draw);
        for y in [40.0, 100.0] {
            h.frame(vec![Event::PointerMoved(from + vec2(0.0, y))], Modifiers::NONE, draw);
        }
        let high = size.get().expect("dragged");
        assert!((high - ROW - 100.0).abs() < 4.0, "{high}");
        h.frame(vec![Event::PointerMoved(from + vec2(0.0, 5000.0))], Modifiers::NONE, draw);
        assert!(size.get().is_some_and(|s| s < 800.0 - 3.0 * ROW), "the settings keep some room");
        h.frame(vec![button(from, false)], Modifiers::NONE, draw);
    }

    #[test]
    fn every_kind_is_in_one_list_and_added_from_one_menu() {
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(180.0), None);
        plan.runway_click((41.0, -87.0));
        plan.runway_click((41.0, -86.99));
        let gcs = plan.add_station(41.3, -87.0);
        plan.add_overlay("Roads".into(), "roads.kml".into(), Vec::new());
        plan.select_element(None);
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| draw(&mut panel, ui, p);
        h.idle(draw);
        for text in ["RWY 09/27", "Home", "Roads", "Select an element"] {
            assert!(h.shows(text), "{text}");
        }
        h.click("Roads", draw);
        assert_eq!(h.plan.element(), Some(Element::Overlay(1)));
        assert!(h.shows("New survey from it…"));
        h.click("Home", draw);
        assert!(h.shows("Use for Antenna LOS") && h.shows("Antenna LOS · all ground stations"));
        for (item, tool) in [("Survey polygon", Tool::Survey), ("Runway", Tool::Runway), ("Ground station", Tool::Gcs)] {
            h.click("+ Add ▾", draw);
            h.click(item, draw);
            assert_eq!(h.plan.tool(), Some(tool));
        }
        h.click("✕", draw);
        assert!(h.plan.overlays().is_empty() && h.plan.station(gcs).is_some());
        h.plan.undo();
        assert_eq!(h.plan.overlays().len(), 1);
    }
}
