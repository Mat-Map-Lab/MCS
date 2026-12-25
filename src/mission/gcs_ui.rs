//! GCS mode of the Mission panel (src/panels/plan/GcsPanel.tsx): the plan's ground stations, where
//! a 3D map's Antenna LOS checks the line of sight to the path from. Home is one (while on); each
//! point is another crew's. Below them the radio's criterion, Earth curvature and the cruise speed
//! the obstructed stretches are timed at, and what the 3D map found ([`LosReport`]). All of it is
//! in the plan, never sent to the vehicle.

use eframe::egui::{self, Color32, Sense, Ui, vec2};
use mcs_map::antenna_los::LosStatus;
use mcs_mission::missionfile::LosCriterion;

use super::geo::{LatLon, home_set, wrap_lon};
use super::overlay_ui::{FONT, Head, color_cell, empty, name_cell, plural, remove_button, table};
use crate::coords;
use crate::plan::Plan;
use crate::theme;
use crate::units::{self, Input, Quantity, Units};

/// Home's color (its marker, and where the path is hovered).
pub const HOME_COLOR: Color32 = Color32::from_rgb(0x2f, 0x7f, 0xd8);

/// A new ground station, in `Plan::gcs_pick`.
const NEW: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Station {
    Home,
    /// A point, by its id.
    Point(u32),
}

/// The line to the vehicle now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    pub status: LosStatus,
    /// m against the criterion (negative: obstructed by that much).
    pub clearance: Option<f64>,
}

/// What a map in 3D with Antenna LOS on found (src/panels/map3d/antennaLos.ts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LosReport {
    /// The stations checked; `live` follows their order.
    pub stations: Vec<Station>,
    /// Why the check failed.
    pub error: Option<String>,
    /// The obstructed stretches' lengths, m.
    pub obstructed: Vec<f64>,
    /// With several stations: the lengths of the stretches two or more see clearly.
    pub overlapped: Vec<f64>,
    /// The share (0..1) of the path whose terrain isn't known; None: not checked yet.
    pub unknown: Option<f64>,
    /// The share where a second clear link isn't known.
    pub overlap_unknown: Option<f64>,
    /// Parts of the path have no known altitude.
    pub partial: bool,
    /// None: no vehicle position.
    pub live: Vec<Option<Live>>,
    /// Used while the plan has no cruise speed, m/s.
    pub vehicle_cruise: Option<f64>,
}

impl LosReport {
    /// None: this station isn't checked.
    fn live_of(&self, s: Station) -> Option<Option<Live>> {
        let i = self.stations.iter().position(|x| *x == s)?;
        Some(self.live.get(i).copied().flatten())
    }
}

pub fn status_color(ui: &Ui, s: LosStatus) -> Color32 {
    match s {
        LosStatus::Clear => Color32::from_rgb(0x1a, 0x9e, 0x4b),
        LosStatus::Fresnel => Color32::from_rgb(0xf2, 0xc2, 0x00),
        LosStatus::Blocked => Color32::from_rgb(0xd4, 0x2a, 0x2a),
        LosStatus::Unknown => theme::of(ui.ctx()).text_muted,
    }
}

pub fn status_label(s: LosStatus) -> &'static str {
    match s {
        LosStatus::Clear => "Clear",
        LosStatus::Fresnel => "Fresnel zone obstructed",
        LosStatus::Blocked => "Terrain blocked",
        LosStatus::Unknown => "Terrain not known",
    }
}

const CRITERIA: [(LosCriterion, &str); 4] = [
    (LosCriterion::Geometric, "Geometric line of sight"),
    (LosCriterion::F2400, "2.4 GHz, 60% of the first Fresnel zone"),
    (LosCriterion::F900, "900 MHz, 30% of the first Fresnel zone"),
    (LosCriterion::Custom, "Custom Fresnel zone"),
];

/// A button that is on or off (the app's `button.active`).
pub(super) fn toggle(ui: &mut Ui, on: bool, text: &str, hint: &str) -> bool {
    let t = theme::of(ui.ctx());
    let mut b = egui::Button::new(text);
    if on {
        b = b.fill(t.accent_dim).stroke(egui::Stroke::new(1.0, t.accent));
    }
    ui.add(b).on_hover_text(hint).clicked()
}

/// One pick at a time: a click on the map is a station, a survey's center or its corner.
fn pick(plan: &mut Plan, target: u32) {
    let on = plan.gcs_pick != Some(target);
    plan.gcs_pick = on.then_some(target);
    if on {
        (plan.survey_pick, plan.survey_drawing) = (None, None);
    }
}

/// The toolbar's part after the mode switch.
pub fn toolbar(ui: &mut Ui, plan: &mut Plan) {
    let picking = plan.gcs_pick == Some(NEW);
    let hint = if picking {
        "Click the MISSION map or a 3D map's terrain to place it (Esc cancels)"
    } else {
        "Add a ground station where you next click the MISSION map or a 3D map's terrain"
    };
    if toggle(ui, picking, "Add on map", hint) {
        pick(plan, NEW);
    }
    let checked = usize::from(plan.gcs.home) + plan.gcs.points.iter().filter(|p| p.enabled).count();
    let n = plural(checked, "ground station checked", "ground stations checked");
    ui.weak(format!("{n} · for Antenna LOS on a map in 3D, never sent to the vehicle"));
}

#[derive(Clone)]
struct Draft {
    text: String,
    /// The position it was typed over: another one (picked, dragged) ends it.
    of: String,
    bad: bool,
}

/// A position, typed in any format MCS reads; what can't be read is marked and stays. The new one
/// on Enter or leaving.
pub(super) fn position_input(ui: &mut Ui, id: impl egui::AsIdSalt, at: LatLon, width: f32, hint: &str) -> Option<LatLon> {
    let shown = units::of(ui.ctx()).position(at.0, at.1, 6);
    let id = ui.scope_id().with(("position", id));
    let draft = ui.data(|d| d.get_temp::<Draft>(id)).filter(|d| d.of == shown);
    let bad = draft.as_ref().is_some_and(|d| d.bad);
    let mut text = draft.as_ref().map_or_else(|| shown.clone(), |d| d.text.clone());
    let r = ui.scope(|ui| {
        if bad {
            let danger = egui::Stroke::new(1.0, theme::of(ui.ctx()).danger);
            let v = ui.visuals_mut();
            (v.widgets.inactive.bg_stroke, v.widgets.hovered.bg_stroke, v.selection.stroke) = (danger, danger, danger);
        }
        ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(width)).on_hover_text(hint)
    });
    let r = r.inner;
    if r.has_focus() {
        let bad = bad && !r.changed();
        ui.data_mut(|d| d.insert_temp(id, Draft { text, of: shown, bad }));
        return None;
    }
    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut draft = draft?;
    if draft.bad && !(r.lost_focus() && escaped) {
        return None;
    }
    let typed = text.trim();
    let new = if escaped || typed.is_empty() || typed == shown {
        None
    } else {
        Some(coords::parse(typed, None))
    };
    if new == Some(None) {
        draft.bad = true;
        ui.data_mut(|d| d.insert_temp(id, draft));
        return None;
    }
    ui.data_mut(|d| d.remove::<Draft>(id));
    new.flatten()
}

fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(r.center(), size / 2.0, color);
}

/// `live`: None: not checked (off, or no 3D map checking).
fn live_cell(ui: &mut Ui, live: Option<Option<Live>>, units: &Units) {
    match live {
        None => {
            ui.weak("–");
        }
        Some(None) => {
            ui.weak("No vehicle position");
        }
        Some(Some(l)) => {
            dot(ui, status_color(ui, l.status), 8.0);
            let clearance = l.clearance.map(|c| format!(" ({})", units.format(Quantity::Alt, c, 0)));
            ui.label(format!("{}{}", status_label(l.status), clearance.unwrap_or_default()));
        }
    }
}

/// The antenna's height; empty is 0.
fn height(ui: &mut Ui, id: impl egui::AsIdSalt, m: &mut f64) -> bool {
    let mut v = Some(*m);
    let field = Input::new(Quantity::Alt).range(0.0, f64::INFINITY).width(f32::INFINITY);
    let changed = field.ui_or_empty(ui, id, &mut v).changed();
    if changed {
        *m = v.unwrap_or(0.0);
    }
    changed
}

/// Everything below the toolbar. `vehicle_home`: the shown vehicle's (0, 0 is none); `report`: from
/// a map in 3D with Antenna LOS on.
pub fn ui(ui: &mut Ui, plan: &mut Plan, vehicle_home: Option<LatLon>, report: Option<&LosReport>) {
    let units = units::of(ui.ctx());
    if plan.gcs_pick.is_some_and(|id| id != NEW && plan.gcs.points.iter().all(|p| p.id != id)) {
        plan.gcs_pick = None;
    }
    let home = vehicle_home.filter(|h| *h != (0.0, 0.0)).or_else(|| home_set(plan.home()).map(|h| (h.x, h.y)));
    egui::ScrollArea::both().id_salt("gcs").auto_shrink(false).show(ui, |ui| {
        let mut changed = stations(ui, plan, home, report, &units);
        if plan.gcs.points.is_empty() {
            let text = [
                ("Home is the only ground station. Click the map (or ", false),
                ("Add on map", true),
                (") to place another crew's, to check where the link can be handed over.", false),
            ];
            empty(ui, &text);
        }
        changed |= settings(ui, plan, report, &units);
        if changed {
            plan.touch();
        }
    });
}

fn stations(ui: &mut Ui, plan: &mut Plan, home: Option<LatLon>, report: Option<&LosReport>, units: &Units) -> bool {
    const MARKER: &str = "Its marker on the maps, and its name where the path is hovered";
    let high = format!("Height ({})", units.label(Quantity::Alt));
    let heads: [Head; 7] = [
        ("Use", 28.0, "Checked for line of sight (off: kept in the plan, not checked)"),
        ("Color", 38.0, MARKER),
        ("Name", 150.0, ""),
        ("Position", 246.0, ""),
        (&high, 92.0, "The antenna's height above the ground"),
        ("Vehicle now", 210.0, "The line of sight to the vehicle now"),
        ("", 72.0, ""),
    ];
    let g = &plan.gcs;
    let dim: Vec<bool> = std::iter::once(!g.home).chain(g.points.iter().map(|p| !p.enabled)).collect();
    let live = |s, on: bool| report.filter(|_| on).and_then(|r| r.live_of(s));
    let (mut changed, mut picked, mut gone) = (false, None, None);
    let picking = plan.gcs_pick;
    let g = &mut plan.gcs;
    table(ui, "gcs", &heads, &dim, |ui, row, col| {
        let Some(i) = row.checked_sub(1) else {
            match col {
                0 => {
                    ui.vertical_centered(|ui| changed |= ui.checkbox(&mut g.home, "").on_hover_text("Use home").changed());
                }
                1 => {
                    ui.add_space(12.0);
                    dot(ui, HOME_COLOR, 14.0);
                }
                2 => {
                    ui.label("Home").on_hover_text("Home: the vehicle's, else the mission's");
                }
                3 => {
                    ui.weak(home.map_or("No home yet".into(), |h| units.position(h.0, h.1, 6)));
                }
                4 => changed |= height(ui, "home", &mut g.home_height),
                5 => live_cell(ui, live(Station::Home, g.home), units),
                _ => {}
            }
            return;
        };
        let Some(p) = g.points.get_mut(i) else { return };
        match col {
            0 => {
                let hint = format!("Use {}", p.name);
                ui.vertical_centered(|ui| changed |= ui.checkbox(&mut p.enabled, "").on_hover_text(hint).changed());
            }
            1 => changed |= color_cell(ui, &mut p.color, MARKER),
            2 => {
                if let Some(name) = name_cell(ui, p.id, &p.name, f32::INFINITY) {
                    p.name = name;
                    changed = true;
                }
            }
            3 => {
                let hint = "The antenna's position, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it";
                if let Some((lat, lon)) = position_input(ui, p.id, (p.lat, p.lon), 190.0, hint) {
                    (p.lat, p.lon) = (lat, wrap_lon(lon));
                    changed = true;
                }
                let on = picking == Some(p.id);
                let hint = if on {
                    "Click the MISSION map or a 3D map's terrain to place it (Esc cancels)"
                } else {
                    "Place it with a click on the MISSION map or a 3D map's terrain"
                };
                if toggle(ui, on, "Pick", hint) {
                    picked = Some(p.id);
                }
            }
            4 => changed |= height(ui, p.id, &mut p.height),
            5 => live_cell(ui, live(Station::Point(p.id), p.enabled), units),
            _ => {
                let id = ui.scope_id().with(("remove station", p.id));
                if remove_button(ui, id, "Remove this ground station from the plan") {
                    gone = Some(p.id);
                }
            }
        }
    });
    if let Some(id) = picked {
        pick(plan, id);
    }
    if let Some(id) = gone {
        plan.gcs.points.retain(|p| p.id != id);
        plan.gcs_pick = plan.gcs_pick.filter(|p| *p != id);
        changed = true;
    }
    changed
}

/// The radio, and what was found.
fn settings(ui: &mut Ui, plan: &mut Plan, report: Option<&LosReport>, units: &Units) -> bool {
    let g = &mut plan.gcs;
    let mut changed = false;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.style_mut().override_font_id = Some(egui::FontId::proportional(FONT));
        egui::Grid::new("radio").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            const WIDTH: f32 = 430.0;
            const FIELD: f32 = WIDTH - 10.0;
            ui.weak("Criterion");
            let now = CRITERIA.iter().find(|c| c.0 == g.criterion).map_or("", |c| c.1);
            let r = egui::ComboBox::from_id_salt("criterion").width(WIDTH).selected_text(now).show_ui(ui, |ui| {
                for (c, name) in CRITERIA {
                    changed |= ui.selectable_value(&mut g.criterion, c, name).changed();
                }
            });
            r.response
                .on_hover_text("What must be clear of the terrain: the straight line only, or also part of the radio's first Fresnel zone");
            ui.end_row();
            if g.criterion == LosCriterion::Custom {
                let field = || Input::plain().decimals(2).width(FIELD);
                ui.weak("MHz");
                let r = field().range(1.0, f64::INFINITY).ui(ui, "mhz", &mut g.custom_mhz);
                changed |= r.on_hover_text("Frequency (MHz)").changed();
                ui.end_row();
                ui.weak("% of F1");
                let r = field().range(0.0, 100.0).ui(ui, "pct", &mut g.custom_pct);
                changed |= r.on_hover_text("Fresnel zone clearance (% of its radius)").changed();
                ui.end_row();
            }
            ui.weak("Curvature");
            ui.horizontal(|ui| {
                let hint = "The Earth's bulge between the antenna and the vehicle, with the effective Earth radius factor k (4/3 in a standard atmosphere)";
                changed |= ui.checkbox(&mut g.curvature, "").on_hover_text(hint).changed();
                ui.label("k =");
                ui.add_enabled_ui(g.curvature, |ui| {
                    let r = Input::plain()
                        .decimals(4)
                        .range(0.1, f64::INFINITY)
                        .width(ui.available_width().clamp(60.0, FIELD - 56.0))
                        .ui(ui, "k", &mut g.k_factor);
                    changed |= r.on_hover_text("Effective Earth radius factor k").changed();
                });
            });
            ui.end_row();
            ui.weak(format!("Cruise ({})", units.label(Quantity::Speed)))
                .on_hover_text("The speed the obstructed stretches are timed at");
            let mut cruise = g.cruise.or(report.and_then(|r| r.vehicle_cruise));
            let field = Input::new(Quantity::Speed).hint("Not known").width(FIELD);
            if field.ui_or_empty(ui, "cruise", &mut cruise).changed() {
                cruise = cruise.filter(|v| *v > 0.0);
                changed |= g.cruise != cruise;
                g.cruise = cruise;
            }
            ui.end_row();
            findings(ui, report, cruise, units);
        });
    });
    ui.add_space(10.0);
    changed
}

fn findings(ui: &mut Ui, report: Option<&LosReport>, cruise: Option<f64>, units: &Units) {
    let text = |ui: &mut Ui, text: egui::RichText| {
        ui.add(egui::Label::new(text).wrap());
        ui.end_row();
    };
    let Some(r) = report else {
        ui.weak("Path");
        let muted = theme::of(ui.ctx()).text_muted;
        return text(
            ui,
            egui::RichText::new("Not checked: turn Antenna LOS on in the Layers of a map in 3D").color(muted),
        );
    };
    if let Some(e) = &r.error {
        ui.weak("Path");
        let danger = theme::of(ui.ctx()).danger;
        return text(ui, egui::RichText::new(e).color(danger));
    }
    let several = r.stations.len() > 1;
    let label = ui.weak("Obstructed");
    if several {
        label.on_hover_text("Where no ground station sees the path clearly");
    }
    text(ui, with_unknown(obstructed_text(&r.obstructed, cruise, units), r.unknown, r.partial).into());
    if several {
        ui.weak("Overlap")
            .on_hover_text("Where two or more ground stations see the path clearly: the windows to hand the link over in");
        text(
            ui,
            with_unknown(overlap_text(&r.overlapped, cruise, units), r.overlap_unknown, r.partial).into(),
        );
    }
}

/// A list's text, said to be partial where some of the path's terrain isn't known: none found there
/// isn't "nowhere". `partial`: parts weren't checked at all, so no share of the whole can be given.
fn with_unknown(text: Option<String>, unknown: Option<f64>, partial: bool) -> String {
    let Some(unknown) = unknown else { return "Not checked yet".into() };
    if unknown <= 0.0 && !partial {
        return text.unwrap_or_else(|| "Nowhere along the path".into());
    }
    let what = if partial {
        "altitude or terrain not known for part of the path".into()
    } else {
        format!("terrain not known for {}% of the path", (unknown * 100.0).round().clamp(1.0, 100.0))
    };
    match text {
        Some(t) => format!("{t}; {what}"),
        None => format!("None found, {what}"),
    }
}

/// Roughly: "<1s", "42s", "3m56s", "1h02m05s".
fn short_time(seconds: f64) -> String {
    if seconds < 1.0 {
        return "<1s".into();
    }
    let t = seconds.round() as u64;
    match (t / 3600, t % 3600 / 60, t % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m{s:02}s"),
        (h, m, s) => format!("{h}h{m:02}m{s:02}s"),
    }
}

/// How much is obstructed: the time in all, or the length while no speed is known.
fn obstructed_text(lengths: &[f64], cruise: Option<f64>, units: &Units) -> Option<String> {
    let n = plural(lengths.len(), "stretch", "stretches");
    let length: f64 = lengths.iter().sum();
    (!lengths.is_empty()).then(|| match cruise {
        Some(v) => format!("{n}, ~{} in all", short_time(length / v)),
        None => format!("{n}, {} (no cruise speed for a time)", units.format(Quantity::Dist, length, 0)),
    })
}

/// The handover windows: how many, and the shortest.
fn overlap_text(lengths: &[f64], cruise: Option<f64>, units: &Units) -> Option<String> {
    let least = lengths.iter().copied().reduce(f64::min)?;
    let handover = match cruise {
        Some(v) => format!("~{}", short_time(least / v)),
        None => units.format(Quantity::Dist, least, 0),
    };
    let n = plural(lengths.len(), "stretch", "stretches");
    Some(if lengths.len() == 1 {
        format!("{n}, {handover}")
    } else {
        format!("{n}, shortest {handover}")
    })
}

#[cfg(test)]
mod tests {
    use super::super::overlay_ui::tests::Hand;
    use super::*;
    use units::METRIC;

    #[test]
    fn a_station_is_typed_picked_and_removed() {
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(100.0), None);
        plan.add_station(41.5, -87.5);
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| {
            ui.horizontal(|ui| toolbar(ui, p));
            super::ui(ui, p, None, None);
        };
        h.idle(draw);
        assert!(h.shows("41.000000, -87.000000") && h.shows("2 ground stations checked") && h.shows("Not checked: turn"));
        h.retype("41.500000, -87.500000", "nowhere", draw);
        h.enter(draw);
        assert!(h.shows("nowhere") && h.plan.gcs.points[0].lat == 41.5, "marked, not taken");
        h.retype("nowhere", "42.25 -88.5", draw);
        h.enter(draw);
        assert_eq!((h.plan.gcs.points[0].lat, h.plan.gcs.points[0].lon), (42.25, -88.5));
        h.click("Pick", draw);
        assert_eq!(h.plan.gcs_pick, Some(h.plan.gcs.points[0].id));
        h.click("Add on map", draw);
        assert_eq!(h.plan.gcs_pick, Some(NEW));
        h.click("Add on map", draw);
        assert_eq!(h.plan.gcs_pick, None);
        h.click("✕", draw);
        h.click("Remove?", draw);
        assert!(h.plan.gcs.points.is_empty());
        h.idle(draw);
        assert!(h.shows("Home is the only ground station"));
    }

    #[test]
    fn what_the_map_found_is_said_as_in_the_app() {
        assert_eq!([0.4, 42.0, 236.0, 3725.0].map(short_time), ["<1s", "42s", "3m56s", "1h02m05s"]);
        let some = obstructed_text(&[100.0, 200.0], Some(10.0), &METRIC);
        assert_eq!(some.as_deref(), Some("2 stretches, ~30s in all"));
        assert_eq!(
            obstructed_text(&[100.0], None, &METRIC).as_deref(),
            Some("1 stretch, 100 m (no cruise speed for a time)")
        );
        assert_eq!(overlap_text(&[90.0, 50.0], Some(10.0), &METRIC).as_deref(), Some("2 stretches, shortest ~5s"));
        assert_eq!(with_unknown(None, None, false), "Not checked yet");
        assert_eq!(with_unknown(None, Some(0.0), false), "Nowhere along the path");
        assert_eq!(with_unknown(None, Some(0.001), false), "None found, terrain not known for 1% of the path");
        assert!(with_unknown(some, Some(0.2), true).ends_with("in all; altitude or terrain not known for part of the path"));
    }
}
