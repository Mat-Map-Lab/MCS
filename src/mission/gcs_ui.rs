//! A ground station's settings in the Elements panel, where a map's Antenna LOS checks the line of
//! sight to the path from. Home is one (while on); the others are other crews'. Below them, for all
//! stations, the radio's criterion, Earth curvature and the cruise speed the obstructed stretches
//! are timed at, and what a map found ([`LosReport`]). Never sent to the vehicle.

use eframe::egui::{self, Color32, Sense, Ui, vec2};
use mcs_map::antenna_los::LosStatus;
use mcs_mission::missionfile::{GroundStations, LosCriterion};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::elements_ui::{shared, tool_toggle};
use super::geo::LatLon;
use super::los::{Live, LosReport, Site, Station};
use super::overlay_ui::{color_cell, name_cell};
use super::runway_ui::step;
use crate::coords;
use crate::plan::{Element, Plan, Tool};
use crate::theme;
use crate::units::{self, Input, Quantity, Units};

/// Home's color (its marker, and where the path is hovered).
pub const HOME_COLOR: Color32 = Color32::from_rgb(0x2f, 0x7f, 0xd8);

/// Map data, the same in every theme.
pub const fn los_color(s: LosStatus) -> Color32 {
    match s {
        LosStatus::Clear => Color32::from_rgb(0x1a, 0x9e, 0x4b),
        LosStatus::Fresnel => Color32::from_rgb(0xf2, 0xc2, 0x00),
        LosStatus::Blocked => Color32::from_rgb(0xd4, 0x2a, 0x2a),
        LosStatus::Unknown => Color32::from_rgb(0x8a, 0x8f, 0x98),
    }
}

/// A station's, as in its table.
pub fn site_color(s: &Site) -> Color32 {
    match s.station {
        Station::Home => HOME_COLOR,
        Station::Point(_) => theme::from_hex(&s.color).unwrap_or(Color32::WHITE),
    }
}

pub fn status_color(ui: &Ui, s: LosStatus) -> Color32 {
    match s {
        LosStatus::Unknown => theme::of(ui.ctx()).text_muted,
        s => los_color(s),
    }
}

pub fn status_label(s: LosStatus) -> &'static str {
    match s {
        LosStatus::Clear => tr!("line of sight: nothing in the way" => "Clear"),
        LosStatus::Fresnel => tr!("Fresnel zone obstructed"),
        LosStatus::Blocked => tr!("Terrain blocked"),
        LosStatus::Unknown => tr!("Terrain not known"),
    }
}

const CRITERIA: [(LosCriterion, Msg); 4] = [
    (LosCriterion::Geometric, msg!("Geometric line of sight")),
    (LosCriterion::F2400, msg!("2.4 GHz, 60% of the first Fresnel zone")),
    (LosCriterion::F900, msg!("900 MHz, 30% of the first Fresnel zone")),
    (LosCriterion::Custom, msg!("Custom Fresnel zone")),
];

/// A button that is on or off (the app's `button.active`).
pub(super) fn toggle(ui: &mut Ui, on: bool, text: &str, hint: &str) -> egui::Response {
    let t = theme::of(ui.ctx());
    let mut b = egui::Button::new(text);
    if on {
        b = b.fill(t.accent_dim).stroke(egui::Stroke::new(1.0, t.accent));
    }
    ui.add(b).on_hover_text(hint)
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
    position_input_or_empty(ui, id, Some(at), width, hint)
}

/// The same for one that may not be known yet.
pub(super) fn position_input_or_empty(ui: &mut Ui, id: impl egui::AsIdSalt, at: Option<LatLon>, width: f32, hint: &str) -> Option<LatLon> {
    let shown = at.map_or_else(String::new, |at| units::of(ui.ctx()).position(at.0, at.1, 6));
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
            ui.weak(tr!("No vehicle position"));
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
    let field = Input::new(Quantity::Alt).range(0.0, f64::INFINITY).width(80.0);
    let changed = field.ui_or_empty(ui, id, &mut v).changed();
    if changed {
        *m = v.unwrap_or(0.0);
    }
    changed
}

/// `e`: home or a station. `home`: where that is; `report`: from a map with Antenna LOS on; `right`:
/// the panel's edge.
pub(super) fn ui(ui: &mut Ui, plan: &mut Plan, e: Element, home: Option<LatLon>, report: Option<&LosReport>, right: f32) {
    let units = units::of(ui.ctx());
    let was = plan.gcs().clone();
    let mut g = was.clone();
    let live = |s, on: bool| report.filter(|_| on).and_then(|r| r.live_of(s));
    let high = tr!("Height ({altUnit})", altUnit = units.label(Quantity::Alt));
    const HIGH: Msg = msg!("The antenna's height above the ground");
    const NOW: Msg = msg!("The line of sight to the vehicle now");
    const USE: Msg = msg!("Checked for line of sight. Off: it stays in the mission, not checked");
    egui::Grid::new("station").num_columns(2).spacing(vec2(10.0, 5.0)).show(ui, |ui| match e {
        Element::Station(id) => {
            let Some(p) = g.points.iter_mut().find(|p| p.id == id) else { return };
            ui.weak(tr!("Name"));
            if let Some(name) = name_cell(ui, id, &p.name, 200.0) {
                p.name = name;
            }
            ui.end_row();
            ui.weak(tr!("Color"));
            ui.scope(|ui| color_cell(ui, &mut p.color, tr!("Its marker on the maps, and its name where the path is hovered")));
            ui.end_row();
            ui.weak(tr!("Position"));
            ui.horizontal(|ui| {
                let hint = tr!("The antenna's position, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it");
                if let Some(at) = position_input(ui, id, (p.lat, p.lon), 170.0, hint) {
                    (p.lat, p.lon) = (at.0, super::geo::wrap_lon(at.1));
                }
                tool_toggle(
                    ui,
                    plan,
                    Tool::Place(id),
                    tr!("button: pick a position on the map" => "Pick"),
                    tr!("Place it with a click on a map"),
                );
            });
            ui.end_row();
            ui.weak(&high).on_hover_text(HIGH.tr());
            height(ui, id, &mut p.height);
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut p.enabled, tr!("Use for Antenna LOS")).on_hover_text(USE.tr());
            ui.end_row();
            ui.weak(tr!("Vehicle now")).on_hover_text(NOW.tr());
            ui.horizontal(|ui| live_cell(ui, live(Station::Point(id), p.enabled), &units));
            ui.end_row();
        }
        _ => {
            ui.weak(tr!("Position")).on_hover_text(tr!("Home: the vehicle's, else the mission's"));
            ui.label(home.map_or(tr!("No home yet").into(), |h| units.position(h.0, h.1, 6)));
            ui.end_row();
            ui.weak(&high).on_hover_text(HIGH.tr());
            height(ui, "home", &mut g.home_height);
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut g.home, tr!("Use for Antenna LOS")).on_hover_text(USE.tr());
            ui.end_row();
            ui.weak(tr!("Vehicle now")).on_hover_text(NOW.tr());
            ui.horizontal(|ui| live_cell(ui, live(Station::Home, g.home), &units));
            ui.end_row();
        }
    });
    shared(ui, tr!("Antenna LOS · all ground stations"));
    settings(ui, &mut g, report, &units, right);
    if g != was {
        let live = step(ui, plan, ui.scope_id().with("stations changed"));
        plan.edit_gcs(live, |x| *x = g);
    }
}

/// The radio, and what was found.
fn settings(ui: &mut Ui, g: &mut GroundStations, report: Option<&LosReport>, units: &Units, right: f32) {
    let wide = (right - ui.cursor().left() - 100.0).clamp(150.0, 430.0);
    {
        egui::Grid::new("radio").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            ui.weak(tr!("Criterion"));
            let now = CRITERIA.iter().find(|c| c.0 == g.criterion && !g.criterion_unknown);
            let now = now.map_or(tr!("Not known: choose one"), |c| c.1.tr());
            let r = egui::ComboBox::from_id_salt("criterion").width(wide).selected_text(now).show_ui(ui, |ui| {
                for (c, name) in CRITERIA {
                    if ui.selectable_label(g.criterion == c && !g.criterion_unknown, name.tr()).clicked() {
                        (g.criterion, g.criterion_unknown) = (c, false);
                    }
                }
            });
            r.response.on_hover_text(tr!(
                "What must be clear of the terrain: the straight line only, or also part of the radio's first Fresnel zone"
            ));
            ui.end_row();
            if g.criterion == LosCriterion::Custom && !g.criterion_unknown {
                let field = || Input::plain().decimals(2).width(80.0);
                ui.weak("MHz");
                let r = field().range(1.0, f64::INFINITY).ui(ui, "mhz", &mut g.custom_mhz);
                r.on_hover_text(tr!("Frequency (MHz)"));
                ui.end_row();
                ui.weak(tr!("% of F1"));
                let r = field().range(0.0, 100.0).ui(ui, "pct", &mut g.custom_pct);
                r.on_hover_text(tr!("Fresnel zone clearance (% of its radius)"));
                ui.end_row();
            }
            ui.weak(tr!("Earth curvature" => "Curvature"));
            ui.horizontal(|ui| {
                let hint =
                    tr!("The Earth's bulge between the antenna and the vehicle, with the effective Earth radius factor k (4/3 in a standard atmosphere)");
                ui.checkbox(&mut g.curvature, "").on_hover_text(hint);
                ui.label("k =");
                ui.add_enabled_ui(g.curvature, |ui| {
                    let r = Input::plain()
                        .decimals(4)
                        .range(0.1, f64::INFINITY)
                        .width(ui.available_width().clamp(60.0, 120.0))
                        .ui(ui, "k", &mut g.k_factor);
                    r.on_hover_text(tr!("Effective Earth radius factor k"));
                });
            });
            ui.end_row();
            ui.weak(tr!("cruise speed, with its unit" => "Cruise ({speedUnit})", speedUnit = units.label(Quantity::Speed)))
                .on_hover_text(tr!("The speed the obstructed stretches are timed at"));
            let mut cruise = g.cruise.or(report.and_then(|r| r.vehicle_cruise));
            let field = Input::new(Quantity::Speed).hint(tr!("Not known")).width(80.0);
            if field.ui_or_empty(ui, "cruise", &mut cruise).changed() {
                cruise = cruise.filter(|v| *v > 0.0);
                g.cruise = cruise;
            }
            ui.end_row();
            findings(ui, report, cruise, units, wide);
        });
    }
}

fn findings(ui: &mut Ui, report: Option<&LosReport>, cruise: Option<f64>, units: &Units, wide: f32) {
    let text = |ui: &mut Ui, text: egui::RichText| {
        ui.scope(|ui| {
            ui.set_max_width(wide);
            ui.add(egui::Label::new(text).wrap());
        });
        ui.end_row();
    };
    let Some(r) = report else {
        ui.weak(tr!("the mission's flight path" => "Path"));
        let muted = theme::of(ui.ctx()).text_muted;
        return text(
            ui,
            egui::RichText::new(tr!("Not checked: turn Antenna LOS on in the Layers of a map")).color(muted),
        );
    };
    if let Some(e) = &r.error {
        ui.weak(tr!("the mission's flight path" => "Path"));
        let danger = theme::of(ui.ctx()).danger;
        return text(ui, egui::RichText::new(e).color(danger));
    }
    let several = r.stations.len() > 1;
    let label = ui.weak(tr!("Obstructed"));
    if several {
        label.on_hover_text(tr!("Where no ground station sees the path clearly"));
    }
    text(ui, with_unknown(obstructed_text(&r.obstructed, cruise, units), r.unknown, r.partial).into());
    if several {
        ui.weak(tr!("Overlap")).on_hover_text(tr!(
            "Where two or more ground stations see the path clearly: the windows to hand the link over in"
        ));
        text(
            ui,
            with_unknown(overlap_text(&r.overlapped, cruise, units), r.overlap_unknown, r.partial).into(),
        );
    }
}

/// A list's text, said to be partial where some of the path's terrain isn't known: none found there
/// isn't "nowhere". `partial`: parts weren't checked at all, so no share of the whole can be given.
fn with_unknown(text: Option<String>, unknown: Option<f64>, partial: bool) -> String {
    let Some(unknown) = unknown else { return tr!("Not checked yet").into() };
    if unknown <= 0.0 && !partial {
        return text.unwrap_or_else(|| tr!("Nowhere along the path").into());
    }
    let percent = (unknown * 100.0).round().clamp(1.0, 100.0);
    match text {
        Some(text) if partial => tr!("{text}; altitude or terrain not known for part of the path", text),
        None if partial => tr!("None found, altitude or terrain not known for part of the path").into(),
        Some(text) => tr!("{text}; terrain not known for {percent}% of the path", text, percent),
        None => tr!("None found, terrain not known for {percent}% of the path", percent),
    }
}

/// Roughly: "<1s", "42s", "3m56s", "1h02m05s".
pub(super) fn short_time(seconds: f64) -> String {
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
    let n = lengths.len();
    let length: f64 = lengths.iter().sum();
    (n > 0).then(|| match cruise {
        Some(v) => tr!(
            "{n} stretch, ~{time} in all" | "{n} stretches, ~{time} in all" % n,
            time = short_time(length / v)
        ),
        None => tr!(
            "{n} stretch, {distance} (no cruise speed for a time)" | "{n} stretches, {distance} (no cruise speed for a time)" % n,
            distance = units.format(Quantity::Dist, length, 0)
        ),
    })
}

/// The handover windows: how many, and the shortest.
fn overlap_text(lengths: &[f64], cruise: Option<f64>, units: &Units) -> Option<String> {
    let least = lengths.iter().copied().reduce(f64::min)?;
    let handover = match cruise {
        Some(v) => format!("~{}", short_time(least / v)),
        None => units.format(Quantity::Dist, least, 0),
    };
    Some(tr!("{n} stretch, {handover}" | "{n} stretches, shortest {handover}" % lengths.len(), handover))
}

#[cfg(test)]
mod tests {
    use super::super::elements_ui::{self, ElementsPanel};
    use super::super::overlay_ui::tests::Hand;
    use super::*;
    use units::METRIC;

    #[test]
    fn a_station_is_typed_picked_and_removed() {
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(100.0), None);
        plan.add_station(41.5, -87.5);
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
        h.idle(draw);
        for t in ["Antenna LOS", "Criterion", "Curvature", "Cruise", "Path", "Not checked"] {
            assert!(h.shows(t), "{t}");
        }
        h.retype("41.500000, -87.500000", "nowhere", draw);
        h.enter(draw);
        assert!(h.shows("nowhere") && h.plan.gcs().points[0].lat == 41.5, "marked, not taken");
        h.retype("nowhere", "42.25 -88.5", draw);
        h.enter(draw);
        assert_eq!((h.plan.gcs().points[0].lat, h.plan.gcs().points[0].lon), (42.25, -88.5));
        let id = h.plan.gcs().points[0].id;
        h.click("Pick", draw);
        assert_eq!(h.plan.tool(), Some(Tool::Place(id)));
        h.click("Pick", draw);
        assert_eq!(h.plan.tool(), None);
        h.click("✕", draw);
        assert!(h.plan.gcs().points.is_empty());
        h.click("Home", draw);
        assert!(h.shows("41.000000, -87.000000"));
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
