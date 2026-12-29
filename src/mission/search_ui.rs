//! What a search is worked out from, in a survey's settings: the drift (measured, or from wind and
//! current), where the object is by now, and the spacing from how far it can be seen. Sources and
//! reasons: docs/search-patterns.md.
//!
//! What is typed here is only worked with: nothing of it is in the file, and nothing changes until its
//! button is pressed.

use eframe::egui::{self, Id, Ui};
use mcs_mission::missionfile::{Survey, SurveyPattern};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::elements_ui::tool_toggle;
use super::gcs_ui::{position_input_or_empty, toggle};
use super::geo::{distance_m, wrap_lon};
use super::overlay_ui::{bold, rich};
use super::search::{Drifter, Weather, chance, spacing_for};
use super::survey::MIN_SPACING;
use super::survey_ui::choice;
use crate::plan::{Plan, Tool, has_center, later};
use crate::units::{self, Input, Quantity};

/// What is being typed for one survey while its settings are open.
#[derive(Clone, Default)]
struct Working {
    /// How late it starts, s.
    late: Option<Option<f64>>,
    weather: Option<Weather>,
    /// How wide a strip is seen, m, and the coverage.
    sweep: Option<(Option<f64>, f64)>,
}

impl Working {
    fn of(ui: &Ui, v: &Survey) -> Self {
        ui.data(|d| d.get_temp(Self::id(v))).unwrap_or_default()
    }

    fn id(v: &Survey) -> Id {
        Id::unique(("search worked out", v.id))
    }

    fn keep(self, ui: &Ui, v: &Survey) {
        ui.data_mut(|d| d.insert_temp(Self::id(v), self));
    }
}

const DRIFTERS: [(Drifter, Msg); 22] = [
    (Drifter::Person, msg!("Person in the water")),
    (Drifter::PersonUpright, msg!("Person, upright")),
    (Drifter::PersonSitting, msg!("Person, sitting")),
    (Drifter::PersonSurvivalSuit, msg!("Person in a survival suit")),
    (Drifter::PersonScuba, msg!("Person in a scuba suit")),
    (Drifter::PersonDeceased, msg!("Person, deceased")),
    (Drifter::Raft, msg!("Life raft without ballast")),
    (Drifter::RaftShallowBallast, msg!("Life raft, shallow ballast, canopy")),
    (Drifter::RaftDeepBallast, msg!("Life raft, deep ballast, canopy")),
    (Drifter::Kayak, msg!("Sea kayak with a person")),
    (Drifter::Surfboard, msg!("Surfboard with a person")),
    (Drifter::Windsurfer, msg!("Windsurfer, sail in the water")),
    (Drifter::SkiffFlat, msg!("Skiff, flat bottom")),
    (Drifter::SkiffV, msg!("Skiff, V-hull")),
    (Drifter::SkiffSwamped, msg!("Skiff, V-hull, swamped")),
    (Drifter::SportBoat, msg!("Sport boat, cuddy cabin")),
    (Drifter::SportFisher, msg!("Sport fishing boat, center console")),
    (Drifter::SailFullKeel, msg!("Sailboat, full keel")),
    (Drifter::SailFinKeel, msg!("Sailboat, fin keel")),
    (Drifter::FishingVessel, msg!("Fishing vessel")),
    (Drifter::Debris, msg!("Debris from a fishing vessel")),
    (Drifter::Current, msg!("Only the current")),
];

/// 359.7 is 000, not 360.
fn course(deg: f64) -> String {
    format!("{:03}°", deg.round() as i64 % 360)
}

/// A line under what was worked out, no wider than the panel.
fn note(ui: &mut Ui, right: f32, text: String, hint: &str) {
    ui.label("");
    ui.vertical(|ui| {
        ui.set_max_width((right - ui.cursor().left() - 8.0).max(120.0));
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap()).on_hover_text(hint);
    });
    ui.end_row();
}

/// Under the drift: how to work it out, and what it does to where the search is.
pub(super) fn drift_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, right: f32) {
    measure_rows(ui, plan, v);
    if v.line.is_some() {
        return;
    }
    weather_rows(ui, plan, v, right);
    // Both move the center: not before the area gives it one.
    if has_center(v) {
        late_rows(ui, plan, v);
        last_seen_rows(ui, plan, v);
    }
}

/// The drift from wind and current.
fn weather_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, right: f32) {
    let mut all = Working::of(ui, v);
    let Some(w) = &mut all.weather else { return };
    let units = units::of(ui.ctx());
    let speed = |ui: &mut Ui, name: &str, si: &mut f64, hint: &str| {
        let input = Input::new(Quantity::Speed).decimals(2).width(62.0).range(0.0, 100.0).wheel(0.1, true);
        input.ui(ui, (v.id, name), si).on_hover_text(hint);
    };
    let degrees = |ui: &mut Ui, name: &str, deg: &mut f64, hint: &str| {
        let input = Input::plain().decimals(0).width(62.0).range(0.0, 360.0).wheel(5.0, false);
        input.ui(ui, (v.id, name), deg).on_hover_text(hint);
        ui.label("°");
    };

    ui.weak(tr!("what is searched for" => "Object"));
    let names = DRIFTERS.map(|(d, name)| (d, name.tr().to_string()));
    let hint = tr!("How fast the wind pushes it is from the table in the U.S. Coast Guard's search and rescue manual");
    if let Some(d) = choice(ui, "drifter", w.drifter, &names, right, hint) {
        w.drifter = d;
    }
    ui.end_row();

    ui.weak(tr!("Wind ({speedUnit})", speedUnit = units.label(Quantity::Speed)));
    ui.horizontal(|ui| {
        speed(
            ui,
            "wind",
            &mut w.wind,
            tr!("Average wind over the water, 10 m above it, since the object began to drift"),
        );
        ui.label(tr!("wind: from this direction" => "from"));
        degrees(
            ui,
            "wind from",
            &mut w.wind_from,
            tr!("Direction the wind comes from, degrees true (90 = from the east)"),
        );
    });
    ui.end_row();

    ui.weak(tr!("Current ({speedUnit})", speedUnit = units.label(Quantity::Speed)));
    ui.horizontal(|ui| {
        speed(ui, "current", &mut w.current, tr!("How fast the water itself moves"));
        ui.label(tr!("drift: toward this direction" => "toward"));
        degrees(
            ui,
            "current to",
            &mut w.current_to,
            tr!("Direction the current goes toward, degrees true (90 = to the east)"),
        );
    });
    ui.end_row();

    let drift = w.drift();
    ui.weak(tr!("the drift worked out" => "Drift"));
    ui.horizontal(|ui| {
        let Some(d) = drift else {
            ui.weak(tr!("Needs wind or current"));
            return;
        };
        let text = rich(ui, &bold(&format!("{} → {}", units.format(Quantity::Speed, d.speed, 2), course(d.toward))));
        ui.label(text);
        if ui.button(tr!("Set drift")).clicked() {
            plan.edit_survey(v.id, None, |v| (v.settings.drift_speed, v.settings.drift_dir) = (d.speed, d.toward));
            all.weather = None;
        }
    });
    ui.end_row();
    if let Some(d) = drift.filter(|d| d.aside > 0.0) {
        let hint = tr!("Nobody knows to which side. If the first search finds nothing, look to both sides of downwind");
        note(ui, right, tr!("The wind may push it up to {deg}° to either side", deg = d.aside), hint);
    }
    all.keep(ui, v);
}

/// The vehicle starts later than planned.
fn late_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey) {
    ui.label("");
    let mut all = Working::of(ui, v);
    ui.horizontal(|ui| {
        let on = plan.last_seen(v.id).is_some();
        let hint = tr!("Work out the center from where it was last seen, the drift, and the time until the search starts");
        let r = toggle(ui, on, tr!("button: a search's center from where the thing was last seen" => "Last seen"), hint);
        if r.is_pointer_button_down_on() {
            plan.keep_tool();
        }
        if r.clicked() {
            if on {
                plan.stop_last_seen();
            } else {
                plan.from_last_seen(v.id);
            }
        }
        let hint = tr!("The vehicle starts later than planned? Move the search to where the drift has taken the object by then");
        if toggle(ui, all.late.is_some(), tr!("Late start"), hint).clicked() {
            all.late = if all.late.is_some() { None } else { Some(None) };
            all.clone().keep(ui, v);
        }
    });
    ui.end_row();
    let Some(seconds) = all.late else { return };

    ui.weak(tr!("Minutes late"));
    ui.horizontal(|ui| {
        let mut minutes = seconds.map(|s| s / 60.0);
        let input = Input::plain().decimals(2).width(62.0).range(0.0, 1440.0).wheel(1.0, false);
        let hint = tr!("How much later the vehicle starts the search than the place of the search was worked out for");
        input.ui_or_empty(ui, (v.id, "minutes late"), &mut minutes).on_hover_text(hint);
        let seconds = minutes.map(|m| m * 60.0);
        all.late = Some(seconds);
        let Some(by) = seconds.filter(|s| later(v, *s).is_some()) else {
            ui.weak(if v.settings.drift_speed > 0.0 {
                tr!("Needs the time")
            } else {
                tr!("No drift set")
            });
            return;
        };
        let far = units::of(ui.ctx()).format(Quantity::Dist, v.settings.drift_speed * by, 0);
        let text = rich(ui, &bold(&format!("{far} → {}", course(v.settings.drift_dir))));
        ui.label(text);
        let hint = tr!("Move the search there. Then write the mission to the vehicle again");
        if ui.button(tr!("button: move the search" => "Move")).on_hover_text(hint).clicked() {
            plan.start_late(v.id, by);
            all.late = None;
        }
    });
    ui.end_row();
    all.keep(ui, v);
}

/// Patterns whose lines are one spacing apart, each strip seen once.
fn has_sweep(v: &Survey) -> bool {
    use SurveyPattern::{Concentric, Lines, Spiral, Square};
    matches!(v.settings.pattern, Lines | Concentric | Spiral | Square)
}

/// Beside the spacing.
pub(super) fn sweep_button(ui: &mut Ui, v: &Survey) {
    if !has_sweep(v) {
        return;
    }
    let mut all = Working::of(ui, v);
    let hint = tr!("For a search: work out the spacing from how far to the sides the object can be seen");
    if toggle(
        ui,
        all.sweep.is_some(),
        tr!("button: spacing from how wide a strip is seen" => "From sweep width"),
        hint,
    )
    .clicked()
    {
        all.sweep = if all.sweep.is_some() { None } else { Some((None, 1.0)) };
        all.keep(ui, v);
    }
}

/// The spacing from what is seen, and what chance that gives.
pub(super) fn sweep_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, right: f32) {
    let mut all = Working::of(ui, v);
    let Some((width, coverage)) = all.sweep.as_mut().filter(|_| has_sweep(v)) else {
        return;
    };
    let units = units::of(ui.ctx());

    ui.weak(tr!("Sweep width ({shortUnit})", shortUnit = units.label(Quantity::Short)));
    let hint = tr!(
        "How wide a strip the object is seen in, both sides together. No book has it for drones: measure it with your camera, at the search's height and speed, with a test object"
    );
    let input = Input::new(Quantity::Short).decimals(1).width(62.0).range(0.0, 100_000.0).wheel(1.0, true);
    input.ui_or_empty(ui, (v.id, "sweep"), width).on_hover_text(hint);
    ui.end_row();

    ui.weak(tr!("search: sweep width by spacing" => "Coverage"));
    let hint = tr!("Sweep width divided by spacing. 1 = the strips seen just touch; more = they overlap, and the search takes longer");
    let input = Input::plain().decimals(2).width(62.0).range(0.1, 5.0).wheel(0.1, false);
    input.ui(ui, (v.id, "coverage"), coverage).on_hover_text(hint);
    ui.end_row();

    ui.label("");
    let mut set = false;
    ui.horizontal(|ui| {
        let Some(m) = width.and_then(|w| spacing_for(w, *coverage)) else {
            ui.weak(tr!("Needs the sweep width"));
            return;
        };
        if m < MIN_SPACING {
            let least = units.format(Quantity::Short, MIN_SPACING, 1);
            ui.weak(tr!("The spacing would be under {least}", least));
            return;
        }
        let text = rich(ui, &bold(&units.format(Quantity::Short, m, 1)));
        ui.label(text);
        if ui.button(tr!("Set spacing")).clicked() {
            plan.edit_survey(v.id, None, |v| v.settings.spacing = m);
            set = true;
        }
    });
    ui.end_row();
    if width.is_some() {
        let percent = (chance(*coverage) * 100.0).round();
        let hint = tr!("In normal conditions, by the U.S. Coast Guard's search and rescue manual. It says nothing about whether the object is in the area");
        note(ui, right, tr!("Finds it {percent} times in 100, if it is in the area", percent), hint);
    }
    if set {
        all.sweep = None;
    }
    all.keep(ui, v);
}

/// The drift measured: from two places where the thing was seen and the time between them, as search
/// crews do with a marker in the water (docs/search-patterns.md).
fn measure_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey) {
    let now = plan.sightings(v.id).cloned();
    ui.label("");
    ui.horizontal(|ui| {
        let hint = tr!("Work out the drift from two places where it was seen, and the time between them");
        let r = toggle(ui, now.is_some(), tr!("Measure drift"), hint);
        if r.is_pointer_button_down_on() {
            plan.keep_tool();
        }
        if r.clicked() {
            if now.is_some() {
                plan.stop_measuring();
            } else {
                plan.measure_drift(v.id);
            }
        }
        if v.line.is_none() {
            let mut all = Working::of(ui, v);
            let hint = tr!("Work out the drift from the wind, the current and what is searched for");
            if toggle(ui, all.weather.is_some(), tr!("Wind and current"), hint).clicked() {
                all.weather = if all.weather.is_some() { None } else { Some(Weather::default()) };
                all.keep(ui, v);
            }
        }
    });
    ui.end_row();
    let Some(now) = now else { return };

    let names = [
        tr!("where a drifting thing was seen" => "First seen"),
        tr!("where a drifting thing was seen" => "Seen again"),
    ];
    for (which, (name, at)) in names.into_iter().zip(now.places).enumerate() {
        ui.weak(name);
        ui.horizontal(|ui| {
            let hint = tr!("Where it was, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it");
            if let Some((lat, lon)) = position_input_or_empty(ui, (v.id, "seen", which), at, 170.0, hint) {
                plan.set_sighting(v.id, which, (lat, wrap_lon(lon)));
            }
            tool_toggle(
                ui,
                plan,
                Tool::Sighting(v.id, which),
                tr!("button: pick a position on the map" => "Pick"),
                tr!("Set the place with a click on a map"),
            );
        });
        ui.end_row();
    }

    ui.weak(tr!("Minutes between"));
    let mut minutes = now.seconds.map(|s| s / 60.0);
    let input = Input::plain().decimals(2).width(62.0).range(0.01, 1440.0).wheel(1.0, false);
    let r = input.ui_or_empty(ui, (v.id, "minutes between"), &mut minutes);
    if r.changed() {
        plan.set_time_between(v.id, minutes.map(|m| m * 60.0));
    }
    r.on_hover_text(tr!(
        "From the first time it was seen to the second. The longer, the less an error in the places matters"
    ));
    ui.end_row();

    ui.weak(tr!("the drift worked out" => "Measured"));
    ui.horizontal(|ui| {
        let Some((speed, toward)) = now.drift() else {
            ui.weak(tr!("Needs both places and the time"));
            return;
        };
        let speed = units::of(ui.ctx()).format(Quantity::Speed, speed, 2);
        let text = rich(ui, &bold(&format!("{speed} → {}", course(toward))));
        ui.label(text);
        if ui.button(tr!("Set drift")).clicked() {
            plan.use_sightings(v.id);
        }
    });
    ui.end_row();
}

/// The center worked out: where the thing will be when the search starts (docs/search-patterns.md).
fn last_seen_rows(ui: &mut Ui, plan: &mut Plan, v: &Survey) {
    let Some(now) = plan.last_seen(v.id).cloned() else {
        return;
    };
    ui.weak(tr!("where a drifting thing was seen" => "Last seen"));
    ui.horizontal(|ui| {
        let hint = tr!("Where it was, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it");
        if let Some((lat, lon)) = position_input_or_empty(ui, (v.id, "last seen"), now.place, 150.0, hint) {
            plan.set_last_seen(v.id, (lat, wrap_lon(lon)));
        }
        tool_toggle(
            ui,
            plan,
            Tool::LastSeen(v.id),
            tr!("button: pick a position on the map" => "Pick"),
            tr!("Set the place with a click on a map"),
        );
    });
    ui.end_row();

    ui.weak(tr!("Minutes to start"));
    let mut minutes = now.seconds.map(|s| s / 60.0);
    let input = Input::plain().decimals(2).width(62.0).range(0.0, 1440.0).wheel(1.0, false);
    let r = input.ui_or_empty(ui, (v.id, "minutes until"), &mut minutes);
    if r.changed() {
        plan.set_time_until(v.id, minutes.map(|m| m * 60.0));
    }
    r.on_hover_text(tr!(
        "From when it was last seen to when the vehicle starts the search: the time that has passed, the launch and the flight there"
    ));
    ui.end_row();

    ui.weak(tr!("how far a thing has drifted when the search starts" => "By then"));
    ui.horizontal(|ui| {
        let Some((from, to)) = now.place.zip(now.datum(v)) else {
            ui.weak(tr!("Needs the place and the time"));
            return;
        };
        if v.settings.drift_speed > 0.0 {
            let far = units::of(ui.ctx()).format(Quantity::Dist, distance_m(from, to), 0);
            let text = rich(ui, &bold(&format!("{far} → {}", course(v.settings.drift_dir))));
            ui.label(text);
        } else {
            ui.weak(tr!("No drift set"));
        }
        if ui.button(tr!("Set center")).on_hover_text(tr!("Move the search there")).clicked() {
            plan.use_last_seen(v.id);
        }
    });
    ui.end_row();
}

/// A second sector search after this one. In its settings, and in its menus (`map_menu`). Whether it
/// was added.
pub fn search_again(ui: &mut Ui, plan: &mut Plan, v: &Survey) -> bool {
    if v.settings.pattern != SurveyPattern::Sector || v.line.is_some() {
        return false;
    }
    let hint = tr!(
        "Not found? Adds a second search after this one: it starts where the drift has taken the center by then, and is turned to pass between the first one's legs (30° for 3 passes)"
    );
    let why = tr!("Needs a path, and with a drift the search speed");
    let r = ui.add_enabled(plan.can_search_again(v.id), egui::Button::new(tr!("Search again")));
    let clicked = r.on_hover_text(hint).on_disabled_hover_text(why).clicked();
    if clicked {
        plan.search_again(v.id);
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::super::elements_ui::{self, ElementsPanel};
    use super::super::overlay_ui::tests::Hand;
    use super::super::survey_rows::new_circle_survey;
    use super::*;
    use crate::plan::Element;

    fn hand(change: impl FnOnce(&mut Survey)) -> (Hand, u32) {
        let mut plan = Plan::default();
        let mut v = new_circle_survey(&[], [41.86, -87.6], 100.0, 3);
        change(&mut v);
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        plan.select_element(Some(Element::Survey(id)));
        (Hand::new(plan), id)
    }

    #[test]
    fn what_is_typed_changes_nothing_until_its_button() {
        let (mut h, id) = hand(|v| (v.settings.pattern, v.settings.speed) = (SurveyPattern::Square, 10.0));
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
        h.idle(draw);
        let before = h.plan.revision;
        h.click("Wind and current", draw);
        h.idle(draw);
        assert!(h.shows("Needs wind or current") && h.shows("Person in the water"));
        h.click("Late start", draw);
        h.idle(draw);
        assert!(h.shows("Minutes late") && h.shows("No drift set"));
        h.click("From sweep width", draw);
        h.idle(draw);
        assert!(h.shows("Needs the sweep width") && h.plan.revision == before);
        h.click("From sweep width", draw);
        h.idle(draw);
        assert!(!h.shows("Needs the sweep width") && h.plan.survey_of(id).is_some());
    }

    #[test]
    fn a_spacing_too_small_to_fly_says_so() {
        let (mut h, _) = hand(|v| (v.settings.pattern, v.settings.speed) = (SurveyPattern::Square, 10.0));
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| {
            let sweep = Some((Some(1.0), 5.0));
            Working { sweep, ..Working::default() }.keep(ui, &p.surveys()[0]);
            elements_ui::tests::draw(&mut panel, ui, p);
        };
        h.idle(draw);
        assert!(h.shows("The spacing would be under 0.5 m") && !h.shows("Needs the sweep width") && !h.shows("Set spacing"));
    }

    #[test]
    fn a_center_is_moved_only_when_there_is_one() {
        for corners in [2, 3] {
            let (mut h, _) = hand(|v| {
                v.circle = None;
                v.area = [[41.86, -87.6], [41.87, -87.6], [41.87, -87.58]][..corners].to_vec();
                v.settings.pattern = SurveyPattern::Sector;
            });
            let mut panel = ElementsPanel::default();
            let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
            h.idle(draw);
            assert!(h.shows("Wind and current"));
            assert_eq!((h.shows("Last seen"), h.shows("Late start")), (corners > 2, corners > 2));
        }
    }

    #[test]
    fn a_contour_search_says_what_it_waits_for() {
        let (mut h, id) = hand(|v| v.settings.pattern = SurveyPattern::Contour);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
        h.idle(draw);
        assert!(h.shows("Working out the contours from the terrain data") && h.shows("above the ground"));
        let asked = h.plan.contours_asked().remove(0);
        h.plan.set_contour(&asked, Err("There is no terrain data for all of the area"));
        h.idle(draw);
        assert!(h.shows("There is no terrain data for all of the area"));
        h.click("Try again", draw);
        assert!(!h.plan.contours_asked().is_empty() && h.plan.survey_of(id).is_some());
    }
}
