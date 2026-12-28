//! A runway's settings in the Elements panel: its ends, heading and length, and for each landing
//! direction its approach angle, aim point and elevation. It is drawn on the map with two clicks;
//! waypoints are held on its approach from the table's Runway column or a waypoint's right-click menu.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Align, Color32, ComboBox, FontId, Grid, Layout, RichText, Ui, vec2};
use mcs_mission::missionfile::{Runway, RunwayAim};

use super::elements_ui::shared;
use super::gcs_ui::position_input;
use super::overlay_ui::{FONT, name_cell};
use super::runway::{self, End};
use super::table::FRAMES;
use crate::plan::{Plan, height_frame};
use crate::settings::Key;
use crate::theme;
use crate::units::{self, Input, Quantity};

/// Draw each held waypoint's distance on the maps (the app's key).
pub const DIMS: Key<bool> = Key::new("plan.runwayDims", || false);

/// Changes of one field less than this apart (s) are one undo step.
const BURST: f64 = 1.0;

const AIMS: [(RunwayAim, Msg); 5] = [
    (RunwayAim::Start, msg!("aim point: the runway end landed over" => "Runway start")),
    (RunwayAim::Quarter, msg!("aim point: a quarter of the way down the runway" => "1/4 down")),
    (RunwayAim::Third, msg!("aim point: a third of the way down the runway" => "1/3 down")),
    (RunwayAim::Half, msg!("aim point: halfway down the runway" => "Midpoint")),
    (
        RunwayAim::End,
        msg!("aim point: the end of the runway away from the one landed over" => "Runway end"),
    ),
];
const POSITION: Msg = msg!("In any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it");
pub const REVERSE: Msg = msg!("Land the other way: the waypoints held on one approach move to the other. Each end keeps its own approach angle");

/// `right`: the panel's edge.
pub(super) fn ui(ui: &mut Ui, plan: &mut Plan, id: u32, right: f32) {
    let Some(shown) = plan.runway_of(id).cloned() else { return };
    // The approaches beside the runway; below it in a narrow panel.
    let place = |ui: &mut Ui| {
        editor(ui, plan, &shown);
        ui.add_space(16.0);
        approaches(ui, plan, &shown, right);
    };
    if right - ui.cursor().left() >= 680.0 {
        ui.with_layout(Layout::left_to_right(Align::Min), place);
    } else {
        ui.vertical(place);
    }
    shared(ui, tr!("All runways"));
    let mut on = DIMS.get();
    let hint = tr!("Draw on the maps how far each waypoint held on an approach is from the runway's nearer end");
    if ui.checkbox(&mut on, tr!("Show distances")).on_hover_text(hint).changed() {
        DIMS.set(&on);
        ui.ctx().request_repaint();
    }
}

/// The undo step a change of this field belongs to: that of the change before, if it was just now
/// (ticks of the wheel).
pub(super) fn step(ui: &Ui, plan: &mut Plan, id: egui::Id) -> Option<u64> {
    let (at, now) = (id.with("changed"), ui.input(|i| i.time));
    let last: Option<f64> = ui.data(|d| d.get_temp(at));
    if last.is_none_or(|l| now - l > BURST) {
        plan.end_live();
    }
    ui.data_mut(|d| d.insert_temp(at, now));
    let mut h = DefaultHasher::new();
    ("field", id).hash(&mut h);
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
        label(ui, tr!("Name"), "");
        if let Some(name) = name_cell(ui, r.id, &r.name, 200.0) {
            plan.rename_runway(r.id, &name);
        }
        ui.end_row();
        let ends = runway::ends(r);
        for ((end, name, hint), at) in [
            (0, tr!("runway: the end landed over" => "Threshold"), tr!("The end landed over")),
            (1, tr!("runway: the end away from the threshold" => "Far end"), ""),
        ]
        .into_iter()
        .zip(ends)
        {
            label(ui, name, hint);
            if let Some(at) = position_input(ui, (r.id, end), at, 200.0, POSITION.tr()) {
                plan.move_runway_end(r.id, end, at, None);
            }
            ui.end_row();
        }
        label(
            ui,
            tr!("Heading (°)"),
            tr!("The landing direction, true: typed, the runway turns about its threshold"),
        );
        let mut heading = runway::heading(r);
        let f = Input::plain().width(80.0).wheel(1.0, false).ui(ui, (r.id, "heading"), &mut heading);
        if f.changed() {
            let live = step(ui, plan, f.id);
            plan.set_runway_heading(r.id, heading.rem_euclid(360.0), live);
        }
        ui.end_row();
        label(
            ui,
            tr!("runway: its length, with the unit" => "Length ({lengthUnit})", lengthUnit = units.label(Quantity::Short)),
            tr!("Typed, the far end moves"),
        );
        let mut length = runway::length(r);
        let f = Input::new(Quantity::Short).width(80.0).wheel(1.0, true).ui(ui, (r.id, "length"), &mut length);
        if f.changed() {
            let live = step(ui, plan, f.id);
            plan.set_runway_length(r.id, length, live);
        }
        ui.end_row();
        ui.label("");
        if ui.button(tr!("Reverse")).on_hover_text(REVERSE.tr()).clicked() {
            plan.reverse_runway(r.id);
        }
        ui.end_row();
    });
}

/// The two landing directions, each with its own approach.
fn approaches(ui: &mut Ui, plan: &mut Plan, r: &Runway, right: f32) {
    const GAP: f32 = 12.0;
    const FRAME: f32 = 52.0;
    let units = units::of(ui.ctx());
    let angle = tr!("runway: its approach angle" => "Approach angle (°)");
    let aim = tr!("runway: where on it the approach angle leads to" => "Aim point");
    let elevation = tr!("runway: its aim point's elevation, with the unit" => "Elevation ({altUnit})", altUnit = units.label(Quantity::Alt));
    let held_on = tr!("runway: the waypoints held on its approach" => "On approach");
    // Both directions in view: narrower in a narrow panel.
    let wide = |s: &str| ui.painter().layout_no_wrap(s.into(), FontId::proportional(FONT), Color32::WHITE).size().x;
    let labels = [angle, aim, &elevation, held_on].map(wide).into_iter().fold(0.0, f32::max);
    let each = ((right - ui.cursor().left() - labels - 2.0 * GAP) / 2.0).clamp(FRAME + 4.0 + 44.0, FRAME + 4.0 + 80.0);
    let number = each - FRAME - 4.0;
    let ends: [End; 2] = [0, 1];
    let of = ends.map(|end| runway::approach(r, end));
    Grid::new(("approaches", r.id)).num_columns(3).spacing(vec2(GAP, 6.0)).show(ui, |ui| {
        let head = |ui: &mut Ui, s: String| ui.label(RichText::new(s).font(theme::semibold(FONT)));
        head(ui, tr!("runway: a landing direction, as 09 or 27" => "Direction").into()).on_hover_text(tr!("The runway's two landing directions, each with its own approach"));
        for name in runway::direction_names(r) {
            head(ui, name);
        }
        ui.end_row();
        label(
            ui,
            angle,
            tr!("The approach angle above horizontal: waypoints held on the approach get their altitude from it, down to the elevation at the aim point. Empty: their altitudes are free"),
        );
        for (end, a) in ends.into_iter().zip(&of) {
            let mut angle = a.angle;
            let f = Input::plain().decimals(2).width(80.0).wheel(1.0, false).hint("–");
            let f = f.ui_or_empty(ui, (r.id, end, "angle"), &mut angle);
            if f.changed() {
                let live = step(ui, plan, f.id);
                plan.set_runway_angle(r.id, end, angle, live);
            }
        }
        ui.end_row();
        label(
            ui,
            aim,
            tr!("Where on the runway the approach angle leads to, counted from the end landed over"),
        );
        for (end, a) in ends.into_iter().zip(&of) {
            let now = a.aim.unwrap_or(RunwayAim::Start);
            let text = AIMS.iter().find(|a| a.0 == now).map_or("", |a| a.1.tr());
            ComboBox::from_id_salt((r.id, end, "aim")).width(each.min(110.0)).truncate().selected_text(text).show_ui(ui, |ui| {
                for (aim, name) in AIMS {
                    if ui.selectable_label(aim == now, name.tr()).clicked() && aim != now {
                        plan.set_runway_aim(r.id, end, aim);
                    }
                }
            });
        }
        ui.end_row();
        label(
            ui,
            &elevation,
            tr!("How high the approach angle is at the aim point, in the frame next to it. 0 above the terrain: it meets the ground there; 15: it passes 15 above it"),
        );
        for (end, a) in ends.into_iter().zip(&of) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut height = a.height.or(Some(0.0));
                let f = Input::new(Quantity::Alt).width(number).wheel(1.0, true);
                let f = f.ui_or_empty(ui, (r.id, end, "height"), &mut height);
                if f.changed() {
                    let live = step(ui, plan, f.id);
                    plan.set_runway_height(r.id, end, height.unwrap_or(0.0), live);
                }
                let now = height_frame(a);
                let short = FRAMES.iter().find(|f| f.0 == now).map_or("", |f| f.1.tr());
                let r2 = ComboBox::from_id_salt((r.id, end, "frame")).width(FRAME).selected_text(short).show_ui(ui, |ui| {
                    for (frame, short, name) in FRAMES {
                        if ui.selectable_label(frame == now, short.tr()).on_hover_text(name.tr()).clicked() && frame != now {
                            plan.set_runway_height_frame(r.id, end, frame);
                        }
                    }
                });
                r2.response.on_hover_text(
                    tr!("What the elevation is measured from: home (Rel), sea level (Abs) or the ground at the aim point (Terrain). Changing it keeps the approach where it is"),
                );
            });
        }
        ui.end_row();
        label(ui, held_on, tr!("Mission waypoints held on its approach (the Command list's Runway column)"));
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
    use crate::mission::elements_ui::{self, ElementsPanel};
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
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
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
        assert!(h.plan.runways().is_empty() && !h.shows("Threshold"));
        assert_eq!(h.plan.rows()[0].runway, None);
    }
}
