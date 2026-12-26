//! RWY mode of the Mission panel (src/panels/plan/RunwayPanel.tsx): the plan's runways, drawn on
//! the map with two clicks, and the one editor for the selected one: its ends, heading and length,
//! and for each landing direction its approach angle, aim point and elevation. Waypoints are held
//! on a runway's approach from the table's Runway column or a waypoint's right-click menu.

use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Align, ComboBox, FontId, Grid, Layout, RichText, Sense, Stroke, Ui, UiBuilder, vec2};
use mcs_mission::missionfile::{Runway, RunwayAim};

use super::gcs_ui::position_input;
use super::overlay_ui::{FONT, empty, name_cell, plural, remove_button};
use super::runway::{self, End};
use super::table::FRAMES;
use crate::plan::{Plan, height_frame};
use crate::settings::Key;
use crate::theme;
use crate::units::{self, Input, Quantity};

/// Draw each held waypoint's distance on the maps (the app's key).
pub const DIMS: Key<bool> = Key::new("plan.runwayDims", || false);

const LIST: f32 = 210.0;
const ROW: f32 = 24.0;
/// Changes of one field less than this apart (s) are one undo step.
const BURST: f64 = 1.0;

const AIMS: [(RunwayAim, &str); 5] = [
    (RunwayAim::Start, "Runway start"),
    (RunwayAim::Quarter, "1/4 down"),
    (RunwayAim::Third, "1/3 down"),
    (RunwayAim::Half, "Midpoint"),
    (RunwayAim::End, "Runway end"),
];
const POSITION: &str = "In any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it";
pub const REVERSE: &str = "Land the other way: the waypoints held on one approach move to the other. Each end keeps its own approach angle";

/// The toolbar's part after the mode switch.
pub fn toolbar(ui: &mut Ui, plan: &Plan) {
    let n = plural(plan.runways().len(), "runway", "runways");
    ui.weak(format!("{n} · never sent to the vehicle"));
    let mut on = DIMS.get();
    let hint = "Draw on the maps how far each waypoint held on an approach is from the runway's nearer end";
    if ui.checkbox(&mut on, "Show distances").on_hover_text(hint).changed() {
        DIMS.set(&on);
        ui.ctx().request_repaint();
    }
}

/// Everything below the toolbar.
pub fn ui(ui: &mut Ui, plan: &mut Plan) {
    let Some(shown) = plan.shown_runway().cloned() else {
        let rest = " in the map's tools, then click the landing threshold and the far end.";
        return empty(ui, &[("No runways. Pick ", false), ("RWY", true), (rest, false)]);
    };
    let all = ui.available_rect_before_wrap();
    let (left, right) = all.split_left_right_at_x(all.left() + LIST.min(all.width() / 2.0));
    let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
    ui.painter().vline(left.right() - 0.5, left.y_range(), line);
    ui.scope_builder(UiBuilder::new().max_rect(left.with_max_x(left.right() - 1.0)), |ui| list(ui, plan, shown.id));
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
        // Named by the runway: each one's fields start from its own values.
        egui::ScrollArea::both().id_salt(("runway", shown.id)).auto_shrink(false).show(ui, |ui| {
            ui.style_mut().override_font_id = Some(FontId::proportional(FONT));
            let width = right.width() - 16.0;
            egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
                // The approaches beside the runway; below it in a narrow panel.
                let place = |ui: &mut Ui| {
                    editor(ui, plan, &shown);
                    ui.add_space(16.0);
                    approaches(ui, plan, &shown);
                };
                if width >= 680.0 {
                    ui.with_layout(Layout::left_to_right(Align::Min), place);
                } else {
                    ui.vertical(place);
                }
            });
        });
    });
}

fn list(ui: &mut Ui, plan: &mut Plan, shown: u32) {
    let t = theme::of(ui.ctx());
    let (mut chosen, mut gone) = (None, None);
    egui::ScrollArea::vertical().id_salt("runways").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for r in plan.runways() {
            let active = shown == r.id;
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let (name_at, remove_at) = row.split_left_right_at_x(row.right() - 72.0);
            let id = ui.scope_id().with(("runway", r.id));
            let name = ui.interact(name_at, id, Sense::click());
            name.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, active, &r.name));
            let p = ui.painter();
            if active || name.hovered() {
                p.rect_filled(row, 0.0, t.bg_raised);
            }
            let size = t.font_size;
            let (font, color) = if active {
                (theme::semibold(size), t.accent)
            } else {
                (FontId::proportional(size), t.text)
            };
            let mut job = egui::text::LayoutJob::simple_singleline(r.name.clone(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(name_at.width() - 14.0);
            let text = p.layout_job(job);
            p.galley(egui::pos2(row.left() + 8.0, row.center().y - text.size().y / 2.0), text, color);
            if name.clicked() {
                chosen = Some(r.id);
            }
            let place = UiBuilder::new().max_rect(remove_at).layout(Layout::left_to_right(Align::Center));
            ui.scope_builder(place, |ui| {
                let hint = "Remove this runway: the waypoints held on its approach stay where they are, unlocked";
                if remove_button(ui, id.with("remove"), hint) {
                    gone = Some(r.id);
                }
            });
        }
    });
    if chosen.is_some() {
        plan.runway = chosen;
    }
    if let Some(id) = gone {
        plan.remove_runway(id);
    }
}

/// The undo step a change of this field belongs to: that of the change before, if it was just now
/// (ticks of the wheel).
fn step(ui: &Ui, plan: &mut Plan, r: &egui::Response) -> Option<u64> {
    let (at, now) = (r.id.with("changed"), ui.input(|i| i.time));
    let last: Option<f64> = ui.data(|d| d.get_temp(at));
    if last.is_none_or(|l| now - l > BURST) {
        plan.end_live();
    }
    ui.data_mut(|d| d.insert_temp(at, now));
    let mut h = DefaultHasher::new();
    ("runway", r.id).hash(&mut h);
    Some(h.finish())
}

/// A row's name, faint, with its tooltip.
fn label(ui: &mut Ui, text: impl Into<String>, hint: &str) {
    let r = ui.label(RichText::new(text).color(theme::of(ui.ctx()).text_muted));
    if !hint.is_empty() {
        r.on_hover_text(hint);
    }
}

fn editor(ui: &mut Ui, plan: &mut Plan, r: &Runway) {
    let units = units::of(ui.ctx());
    Grid::new(("runway editor", r.id)).num_columns(2).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
        label(ui, "Name", "");
        if let Some(name) = name_cell(ui, r.id, &r.name, 200.0) {
            plan.rename_runway(r.id, &name);
        }
        ui.end_row();
        let ends = runway::ends(r);
        for ((end, name, hint), at) in [(0, "Threshold", "The end landed over"), (1, "Far end", "")].into_iter().zip(ends) {
            label(ui, name, hint);
            if let Some(at) = position_input(ui, (r.id, end), at, 200.0, POSITION) {
                plan.move_runway_end(r.id, end, at, None);
            }
            ui.end_row();
        }
        label(ui, "Heading (°)", "The landing direction, true: typed, the runway turns about its threshold");
        let mut heading = runway::heading(r);
        let f = Input::plain().width(80.0).wheel(1.0, false).ui(ui, (r.id, "heading"), &mut heading);
        if f.changed() {
            let live = step(ui, plan, &f);
            plan.set_runway_heading(r.id, heading.rem_euclid(360.0), live);
        }
        ui.end_row();
        label(ui, format!("Length ({})", units.label(Quantity::Short)), "Typed, the far end moves");
        let mut length = runway::length(r);
        let f = Input::new(Quantity::Short).width(80.0).wheel(1.0, true).ui(ui, (r.id, "length"), &mut length);
        if f.changed() {
            let live = step(ui, plan, &f);
            plan.set_runway_length(r.id, length, live);
        }
        ui.end_row();
        ui.label("");
        if ui.button("Reverse").on_hover_text(REVERSE).clicked() {
            plan.reverse_runway(r.id);
        }
        ui.end_row();
    });
}

/// The two landing directions, each with its own approach.
fn approaches(ui: &mut Ui, plan: &mut Plan, r: &Runway) {
    let units = units::of(ui.ctx());
    let ends: [End; 2] = [0, 1];
    let of = ends.map(|end| runway::approach(r, end));
    Grid::new(("approaches", r.id)).num_columns(3).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        let head = |ui: &mut Ui, s: String| ui.label(RichText::new(s).font(theme::semibold(FONT)));
        head(ui, "Direction".into()).on_hover_text("The runway's two landing directions, each with its own approach");
        for name in runway::direction_names(r) {
            head(ui, name);
        }
        ui.end_row();
        label(
            ui,
            "Approach angle (°)",
            "The approach angle above horizontal: waypoints held on the approach get their altitude from it, down to the elevation at the aim \
             point. Empty: their altitudes are free",
        );
        for (end, a) in ends.into_iter().zip(&of) {
            let mut angle = a.angle;
            let f = Input::plain().decimals(2).width(80.0).wheel(1.0, false).hint("–");
            let f = f.ui_or_empty(ui, (r.id, end, "angle"), &mut angle);
            if f.changed() {
                let live = step(ui, plan, &f);
                plan.set_runway_angle(r.id, end, angle, live);
            }
        }
        ui.end_row();
        label(
            ui,
            "Aim point",
            "Where on the runway the approach angle leads to, counted from the end landed over",
        );
        for (end, a) in ends.into_iter().zip(&of) {
            let now = a.aim.unwrap_or(RunwayAim::Start);
            let text = AIMS.iter().find(|a| a.0 == now).map_or("", |a| a.1);
            ComboBox::from_id_salt((r.id, end, "aim")).width(110.0).selected_text(text).show_ui(ui, |ui| {
                for (aim, name) in AIMS {
                    if ui.selectable_label(aim == now, name).clicked() && aim != now {
                        plan.set_runway_aim(r.id, end, aim);
                    }
                }
            });
        }
        ui.end_row();
        label(
            ui,
            format!("Elevation ({})", units.label(Quantity::Alt)),
            "How high the approach angle is at the aim point, in the frame next to it. 0 above the terrain: it meets the ground there; 15: it \
             passes 15 above it",
        );
        for (end, a) in ends.into_iter().zip(&of) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut height = a.height.or(Some(0.0));
                let f = Input::new(Quantity::Alt).width(80.0).wheel(1.0, true);
                let f = f.ui_or_empty(ui, (r.id, end, "height"), &mut height);
                if f.changed() {
                    let live = step(ui, plan, &f);
                    plan.set_runway_height(r.id, end, height.unwrap_or(0.0), live);
                }
                let now = height_frame(a);
                let short = FRAMES.iter().find(|f| f.0 == now).map_or("", |f| f.1);
                let r2 = ComboBox::from_id_salt((r.id, end, "frame")).width(52.0).selected_text(short).show_ui(ui, |ui| {
                    for (frame, short, name) in FRAMES {
                        if ui.selectable_label(frame == now, short).on_hover_text(name).clicked() && frame != now {
                            plan.set_runway_height_frame(r.id, end, frame);
                        }
                    }
                });
                r2.response.on_hover_text(
                    "What the elevation is measured from: home (Rel), sea level (Abs) or the ground at the aim point (Terrain). Changing it keeps \
                     the approach where it is",
                );
            });
        }
        ui.end_row();
        label(ui, "On approach", "Mission waypoints held on its approach (the Command list's Runway column)");
        let held = plan.held_on(r);
        for end in ends {
            let numbers: Vec<String> = held.iter().filter(|p| p.end == end).map(|p| p.n.to_string()).collect();
            ui.label(if numbers.is_empty() { "–".into() } else { numbers.join(", ") });
        }
        ui.end_row();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::overlay_ui::tests::Hand;

    #[test]
    fn a_runway_is_edited_and_removed() {
        let mut plan = Plan::default();
        plan.set_home(40.01, -87.0, Some(100.0), None);
        let a = plan.add_waypoint(40.0, -87.04, true);
        plan.runway_click((40.0, -87.0));
        plan.runway_click((40.0, -86.987));
        plan.hold_on_approach(&[a].into(), Some(1));
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| super::ui(ui, p);
        h.idle(draw);
        for text in ["RWY 09/27", "Threshold", "09", "27", "Runway start", "Ter"] {
            assert!(h.shows(text), "{text}");
        }
        h.retype("90", "180", draw);
        h.enter(draw);
        assert!((runway::heading(&h.plan.runways()[0]) - 180.0).abs() < 1e-6 && h.shows("RWY 18/36"));
        h.click("Reverse", draw);
        assert!((runway::heading(&h.plan.runways()[0]) - 360.0).abs() < 1e-6 || runway::heading(&h.plan.runways()[0]) < 1e-6);
        h.click("✕", draw);
        assert_eq!(h.plan.runways().len(), 1, "asks first");
        h.click("Remove?", draw);
        assert!(h.plan.runways().is_empty() && h.shows("No runways."));
        assert_eq!(h.plan.rows()[0].runway, None);
    }
}
