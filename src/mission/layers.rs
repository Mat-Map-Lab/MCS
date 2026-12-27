//! What of the plan and of the vehicle's lists a map shows, by the switches in its Layers panel
//! (src/panels/map/listLayers.ts and PlanMode.tsx). The list being edited is always drawn.

use eframe::egui::{self, Color32, Ui};
use mcs_map::antenna_los::LosStatus;

use super::draw::{EXPECTED, PLAN, VEHICLE};
use super::gcs_ui::los_color;
use crate::map_ui::layers::{self, Layer, Swatch, section};
use crate::plan::Mode;
use crate::theme;

const fn list(id: &'static str, label: &'static str, color: Option<Color32>, hint: &'static str) -> Layer {
    Layer {
        id,
        label,
        color,
        hint,
        off: false,
    }
}

/// By `KINDS`.
const ON_VEHICLE: [Layer; 3] = [
    list("vmission", "Mission", Some(VEHICLE), "The selected vehicle's mission, as read from it"),
    list("vfence", "Geofence", None, "The selected vehicle's geofence, as read from it"),
    list("vrally", "Rally points", None, "The selected vehicle's rally points, as read from it"),
];
const OF_PLAN: [Layer; 3] = [
    list("pmission", "Mission", Some(PLAN), "The plan's mission (MISSION, the Mission panel)"),
    list("pfence", "Geofence", None, "The plan's geofence (MISSION, the Mission panel)"),
    list("prally", "Rally points", None, "The plan's rally points (MISSION, the Mission panel)"),
];
const SURVEYS: Layer = list("survey", "Survey areas", None, "The plan's survey areas (Survey)");
const RUNWAYS: Layer = list("runway", "Runways", None, "The plan's runways and their approaches (RWY)");
const STATIONS: Layer = list(
    "gcs",
    "Ground stations",
    None,
    "The plan's ground stations for Antenna LOS (GCS); home's is home",
);
const OVERLAYS: Layer = list("kml", "Overlays", None, "The overlay files (Overlay)");
const PLUGINS: Layer = list(
    "plugins",
    "Plugin drawings",
    None,
    "What plugins with the map permission draw (SETTINGS > Plugins)",
);
const EDITED: &str = "Shown in the Mission panel: show another list there (Mission, Fence, Rally…) to hide this one";

/// The layers of the list the Mission panel shows (a survey makes mission items).
fn edited(mode: Mode) -> &'static [&'static str] {
    match mode {
        Mode::Mission => &["pmission"],
        Mode::Fence => &["pfence"],
        Mode::Rally => &["prally"],
        Mode::Survey => &["survey", "pmission"],
        Mode::Runway => &["runway", "pmission"],
        Mode::Overlay => &["kml"],
        Mode::Gcs => &["gcs"],
    }
}

/// The ids saved before the vehicle's and the plan's lists were apart.
fn old_id(id: &str, flight: bool) -> Option<&'static str> {
    match id {
        "vmission" if flight => Some("mission"),
        "vfence" if flight => Some("fence"),
        "vrally" if flight => Some("rally"),
        "pmission" if !flight => Some("mission"),
        "pfence" if !flight => Some("fence"),
        "prally" if !flight => Some("rally"),
        _ => None,
    }
}

/// The vehicle's lists on MISSION: only once switched on, to compare with the plan.
fn starts_off(l: &Layer, flight: bool) -> bool {
    l.off || !flight && l.id.starts_with('v')
}

fn is_on(l: &Layer, flight: bool, hidden: &[String]) -> bool {
    if starts_off(l, flight) {
        return hidden.iter().any(|x| x.strip_prefix('+') == Some(l.id));
    }
    let old = old_id(l.id, flight);
    hidden.iter().all(|x| x != l.id && Some(x.as_str()) != old)
}

fn switch(l: &Layer, flight: bool, on: bool, hidden: &mut Vec<String>) {
    let old = old_id(l.id, flight);
    hidden.retain(|x| x.strip_prefix('+').unwrap_or(x) != l.id && Some(x.as_str()) != old);
    match (starts_off(l, flight), on) {
        (true, true) => hidden.push(format!("+{}", l.id)),
        (false, false) => hidden.push(l.id.into()),
        _ => {}
    }
}

/// What a map is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// It shows the vehicles flying: nothing of the plan can be changed.
    Flight,
    /// The plan is edited on it.
    Plan,
    /// A flight of the past (REVIEW).
    Log,
}

/// What to draw.
#[derive(Clone, Copy)]
pub struct Drawn {
    /// By `KINDS`: the vehicle's, the plan's.
    pub lists: [[bool; 2]; 3],
    pub surveys: bool,
    pub runways: bool,
    pub gcs: bool,
    pub overlays: bool,
    /// Warnings where the mission comes near the ground.
    pub marks: bool,
    /// The markers at the waypoints.
    pub waypoints: bool,
    /// The expected path: a setting of its own.
    pub expected: bool,
    /// Antenna LOS: as well.
    pub los: bool,
}

impl Drawn {
    /// Only what is on the vehicle, nothing of the plan on this PC.
    pub fn of_vehicle(self) -> Self {
        Self {
            lists: self.lists.map(|[vehicle, _]| [vehicle, false]),
            ..self
        }
    }
}

/// In 3D one switch is for both groups' lists (Map3dPanel.tsx).
const IN_3D: [Layer; 3] = [
    list(
        "mission",
        "Mission",
        Some(VEHICLE),
        "The missions' paths at their altitudes: the selected vehicle's, and the plan's where it differs",
    ),
    list(
        "fence",
        "Fence",
        Some(Color32::from_rgb(0x3d, 0xdc, 0x84)),
        "The geofence on the ground: inclusion areas green, exclusion areas red",
    ),
    list("rally", "Rally points", None, "The rally points"),
];
const WARNINGS: Layer = list(
    "groundCheck",
    "Terrain warnings",
    None,
    "The mission's ground check, as on the 2D maps and in the mission table: a yellow ! where a leg or loiter comes within the terrain caution distance of the ground, a red ! where it goes into it. Point at one for why.",
);
const OVERLAYS_3D: Layer = list("kml", "Overlays", None, "The overlay files (MISSION > Overlay)");

/// What the 3D view draws. `hidden`: its own setting.
pub fn shown_3d(role: Role, mode: Mode, hidden: &[String], waypoints: bool) -> Drawn {
    if role == Role::Log {
        return shown(role, mode, hidden);
    }
    let editing = |id: &str| role == Role::Plan && edited(mode).contains(&id);
    let list = |l: &Layer, of_plan: &Layer| {
        let on = l.shown(hidden);
        [on, on || editing(of_plan.id)]
    };
    Drawn {
        lists: [list(&IN_3D[0], &OF_PLAN[0]), list(&IN_3D[1], &OF_PLAN[1]), list(&IN_3D[2], &OF_PLAN[2])],
        surveys: role == Role::Plan,
        runways: role == Role::Plan,
        gcs: role == Role::Plan,
        overlays: OVERLAYS_3D.shown(hidden) || editing("kml"),
        marks: WARNINGS.shown(hidden),
        waypoints,
        expected: false,
        los: false,
    }
}

/// The 3D view's switches for the lists. True: `waypoints` was switched.
pub fn ui_3d(ui: &mut Ui, role: Role, mode: Mode, hidden: &mut Vec<String>, waypoints: &mut bool) -> bool {
    let mut changed = false;
    for (l, plan) in IN_3D.iter().zip(&OF_PLAN) {
        let locked = role == Role::Plan && edited(mode).contains(&plan.id);
        // In the color of what this map is for.
        let color = if role == Role::Plan { plan.color.or(l.color) } else { l.color };
        let mut on = locked || l.shown(hidden);
        ui.add_enabled_ui(!locked, |ui| {
            if layers::switch(ui, &mut on, l.label, Swatch::of(color), l.hint)
                .on_disabled_hover_text(EDITED)
                .changed()
            {
                l.show(hidden, on);
            }
        });
        if l.id == "mission" {
            let hint = "Numbered markers at the waypoints, each on a line down to the ground";
            changed = layers::switch(ui, waypoints, "Waypoints", Swatch::Blank, hint).changed();
            WARNINGS.ui(ui, hidden);
        }
    }
    changed
}

/// `off`: why there can't be an expected path.
pub fn expected_path(ui: &mut Ui, on: &mut bool, off: Option<&str>) -> bool {
    const HELP: &str = "An estimate of what the aircraft will fly of the mission, from its parameters: airspeed, turns (L1 navigation, bank limit), climbs and descents (TECS). Hypothetical performance, not a prediction to rely on: still air, and an aircraft that achieves what its parameters ask for. Climbs in steep turns may take a little longer than shown. Don't use it to judge terrain or obstacle clearance.";
    let mut shown = *on && off.is_none();
    let changed = ui.add_enabled_ui(off.is_none(), |ui| {
        let r = layers::switch(ui, &mut shown, "Expected path", Swatch::Color(EXPECTED), HELP);
        match off {
            Some(why) => r.on_disabled_hover_text(format!("{why} {HELP}")),
            None => r,
        }
        .changed()
    });
    if changed.inner {
        *on = shown;
    }
    changed.inner
}

/// `note`: what is to be said of it while it is on; true: an error.
pub fn antenna_los(ui: &mut Ui, on: &mut bool, note: Option<&(String, bool)>) -> bool {
    const HELP: &str = "Line of sight from the plan's ground stations (MISSION > GCS), by the best line any of them has: the mission path purple where two or more see it clearly (a window to hand the link over in), green where one does, yellow where the Fresnel zone is obstructed, red where terrain blocks it, gray where the terrain isn't known. Where paths cover each other, red is on top. Hover the path to see each ground station's line there.";
    let t = theme::of(ui.ctx());
    let scale = [
        t.los_overlap,
        los_color(LosStatus::Clear),
        los_color(LosStatus::Fresnel),
        los_color(LosStatus::Blocked),
    ];
    let changed = layers::switch(ui, on, "Antenna LOS", Swatch::Scale(scale), HELP).changed();
    if let Some((text, error)) = note.filter(|_| *on) {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let color = if *error { t.danger } else { t.text_muted };
            ui.add(egui::Label::new(egui::RichText::new(text).small().color(color)).wrap());
        });
    }
    changed
}

pub fn overlays_3d(ui: &mut Ui, hidden: &mut Vec<String>) {
    OVERLAYS_3D.ui(ui, hidden);
}

/// `hidden`: the map's own setting.
pub fn shown(role: Role, mode: Mode, hidden: &[String]) -> Drawn {
    if role == Role::Log {
        // Its own switches, the same in 2D and 3D.
        let on = |id: &str| crate::log_map::shown(hidden, id);
        return Drawn {
            lists: [[true, false], [false; 2], [false; 2]],
            surveys: false,
            runways: false,
            gcs: false,
            overlays: on("kml"),
            marks: on("groundCheck"),
            waypoints: on("waypoints"),
            expected: false,
            los: false,
        };
    }
    let flight = role == Role::Flight;
    let on = |l: &Layer| !flight && edited(mode).contains(&l.id) || is_on(l, flight, hidden);
    let list = |of_vehicle: &Layer, of_plan: &Layer| [on(of_vehicle), on(of_plan)];
    Drawn {
        lists: [
            list(&ON_VEHICLE[0], &OF_PLAN[0]),
            list(&ON_VEHICLE[1], &OF_PLAN[1]),
            list(&ON_VEHICLE[2], &OF_PLAN[2]),
        ],
        surveys: !flight && on(&SURVEYS),
        runways: !flight && on(&RUNWAYS),
        gcs: !flight && on(&STATIONS),
        overlays: flight || on(&OVERLAYS),
        marks: true,
        waypoints: true,
        expected: false,
        los: false,
    }
}

/// Whether it was switched.
fn row(ui: &mut Ui, l: &Layer, flight: bool, mode: Mode, hidden: &mut Vec<String>) {
    let locked = !flight && edited(mode).contains(&l.id);
    // Of "On this map" on a Mission Map none has a color.
    let swatch = if [OVERLAYS.id, PLUGINS.id].contains(&l.id) {
        Swatch::None
    } else {
        Swatch::of(l.color)
    };
    ui.add_enabled_ui(!locked, |ui| {
        let mut on = locked || is_on(l, flight, hidden);
        if layers::switch(ui, &mut on, l.label, swatch, l.hint).on_disabled_hover_text(EDITED).changed() {
            switch(l, flight, on, hidden);
            ui.ctx().request_repaint();
        }
    });
}

/// The switches in the Layers panel, in 2D.
pub fn ui(ui: &mut Ui, role: Role, mode: Mode, hidden: &mut Vec<String>) {
    let flight = role != Role::Plan;
    let sections = if flight {
        [("On vehicle", &ON_VEHICLE[..]), ("Plan", &OF_PLAN[..])]
    } else {
        [("Plan", &OF_PLAN[..]), ("On vehicle", &ON_VEHICLE[..])]
    };
    for (name, layers) in sections {
        section(ui, name);
        layers.iter().for_each(|l| row(ui, l, flight, mode, hidden));
        if !flight && name == "Plan" {
            row(ui, &SURVEYS, flight, mode, hidden);
            row(ui, &RUNWAYS, flight, mode, hidden);
            row(ui, &STATIONS, flight, mode, hidden);
        }
    }
    section(ui, "On this map");
    if !flight {
        row(ui, &OVERLAYS, flight, mode, hidden);
        row(ui, &PLUGINS, flight, mode, hidden);
    }
}

/// Whether a 2D map shows what plugins draw.
pub fn plugins(role: Role, hidden: &[String]) -> bool {
    match role {
        Role::Flight => true,
        Role::Plan => is_on(&PLUGINS, false, hidden),
        Role::Log => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_as_the_app_saves_them() {
        let mut hidden = vec!["fence".into(), "+vmission".into()];
        let d = shown(Role::Plan, Mode::Mission, &hidden);
        assert_eq!(d.lists, [[true, true], [false, false], [false, true]]);
        assert!(shown(Role::Plan, Mode::Fence, &hidden).lists[1][1], "edited: always drawn");
        switch(&OF_PLAN[1], false, true, &mut hidden);
        switch(&ON_VEHICLE[0], false, false, &mut hidden);
        switch(&OF_PLAN[2], false, false, &mut hidden);
        assert_eq!(hidden, ["prally"]);
    }

    #[test]
    fn in_3d_one_switch_is_for_both_groups() {
        let hidden = ["mission".to_owned(), "groundCheck".into()];
        let d = shown_3d(Role::Flight, Mode::Mission, &hidden, false);
        assert_eq!(d.lists, [[false; 2], [true; 2], [true; 2]]);
        assert!(!d.marks && !d.waypoints && d.overlays && !d.surveys);
        assert_eq!(d.of_vehicle().lists, [[false; 2], [true, false], [true, false]]);
        let d = shown_3d(Role::Plan, Mode::Mission, &hidden, true);
        assert_eq!(d.lists[0], [false, true], "edited: always drawn");
    }

    /// The Flight Map starts with both groups on, the Mission Map without the vehicle's.
    #[test]
    fn the_two_maps_start_apart() {
        assert_eq!(shown(Role::Flight, Mode::Mission, &[]).lists, [[true, true]; 3]);
        assert_eq!(shown(Role::Plan, Mode::Mission, &[]).lists, [[false, true]; 3]);
        assert!(!shown(Role::Flight, Mode::Survey, &[]).surveys);
    }
}
