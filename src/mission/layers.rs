//! What of the plan and of the vehicle's lists a map shows, by the switches in its Layers panel. The list being edited is always drawn.

use eframe::egui::{self, Color32, Ui};
use mcs_map::antenna_los::LosStatus;
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::draw::{EXPECTED, LINE_COPTER, LINE_PLANE, LINE_RHUMB, LINE_SHORTEST, PLAN, VEHICLE};
use super::gcs_ui::los_color;
use super::tools::{Adds, adds};
use crate::map_ui::layers::{self, Layer, Swatch, section};
use crate::plan::{KINDS, Tool};
use crate::theme;
use mcs_mission::MissionKind;

const fn list(id: &'static str, label: Msg, color: Option<Color32>, hint: Msg) -> Layer {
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
    list(
        "vmission",
        msg!("map layer: mission path" => "Mission"),
        Some(VEHICLE),
        msg!("The selected vehicle's mission, as read from it"),
    ),
    list("vfence", msg!("Geofence"), None, msg!("The selected vehicle's geofence, as read from it")),
    list(
        "vrally",
        msg!("Rally points"),
        None,
        msg!("The selected vehicle's rally points, as read from it"),
    ),
];
const OF_PLAN: [Layer; 3] = [
    list(
        "pmission",
        msg!("map layer: mission path" => "Mission"),
        Some(PLAN),
        msg!("The path of the mission being edited (MISSION, the Mission panel)"),
    ),
    list("pfence", msg!("Geofence"), None, msg!("The mission's geofence (MISSION, the Mission panel)")),
    list(
        "prally",
        msg!("Rally points"),
        None,
        msg!("The mission's rally points (MISSION, the Mission panel)"),
    ),
];
/// Of the mission's elements: each can also be hidden by itself (the Elements panel).
const SURVEYS: Layer = list(
    "survey",
    msg!("Surveys"),
    None,
    msg!("The surveys' areas; their tracks are part of the mission"),
);
const RUNWAYS: Layer = list("runway", msg!("Runways"), None, msg!("The runways and their approaches"));
const STATIONS: Layer = list(
    "gcs",
    msg!("Ground stations"),
    None,
    msg!("The ground stations for Antenna LOS; home's is home"),
);
const OVERLAYS: Layer = list(
    "kml",
    msg!("map layer: KML overlays" => "Overlays"),
    None,
    msg!("Lines from files or drawn here, for reference"),
);
const PLUGINS: Layer = list(
    "plugins",
    msg!("Plugin drawings"),
    None,
    msg!("What plugins with the map permission draw (SETTINGS > Plugins)"),
);
/// Off until switched on. Only in 2D: seen from above, where the lines differ.
const LEG_LINES: Layer = Layer {
    off: true,
    ..list(
        "legLines",
        msg!("Leg comparison"),
        None,
        msg!(
            "How ArduPilot flies long legs: green Plane, orange Copter and Rover. Beside them, white a rhumb line (constant course) and blue the great circle (the shortest way). Where they are the same they cover each other. The numbers are how far the vehicle type planned for gets from the great circle; there are none for PX4. Calculated from ArduPilot's navigation math, without wind or turns; Copter's and Rover's as if started at the planned home."
        ),
    )
};
const EDITED: Msg = msg!("Shown in the Mission panel: show another list there (Command, Fence, Rally) to hide this one");

/// The layer of the list the Mission panel shows.
fn edited(k: MissionKind) -> &'static str {
    match k {
        MissionKind::Mission => "pmission",
        MissionKind::Fence => "pfence",
        MissionKind::Rally => "prally",
    }
}

/// Switch on what this tool adds to, so that nothing is added out of sight.
pub fn show_for(tool: Tool, three_d: bool, hidden: &mut Vec<String>) {
    let list = |k| KINDS.iter().position(|x| *x == k).unwrap_or(0);
    let l = match (adds(tool), three_d) {
        (Some(Adds::List(k)), false) => OF_PLAN.get(list(k)),
        (Some(Adds::List(k)), true) => IN_3D.get(list(k)),
        (Some(Adds::Survey), false) => Some(&SURVEYS),
        (Some(Adds::Runway), false) => Some(&RUNWAYS),
        (Some(Adds::Station), false) => Some(&STATIONS),
        (Some(Adds::Shape), false) => Some(&OVERLAYS),
        (Some(Adds::Shape), true) => Some(&OVERLAYS_3D),
        // In 3D always drawn.
        _ => None,
    };
    if let Some(l) = l.filter(|l| if three_d { !l.shown(hidden) } else { !is_on(l, false, hidden) }) {
        if three_d {
            l.show(hidden, true);
        } else {
            switch(l, false, true, hidden);
        }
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
    /// Long legs as ArduPilot flies them, beside the mission's line.
    pub leg_lines: bool,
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
        msg!("map layer: mission path" => "Mission"),
        Some(VEHICLE),
        msg!("The missions' paths at their altitudes: the selected vehicle's, and the one being edited where it differs"),
    ),
    list(
        "fence",
        msg!("map layer: geofence" => "Fence"),
        Some(Color32::from_rgb(0x3d, 0xdc, 0x84)),
        msg!("The geofence on the ground: inclusion areas green, exclusion areas red"),
    ),
    list("rally", msg!("Rally points"), None, msg!("The rally points")),
];
const WARNINGS: Layer = list(
    "groundCheck",
    msg!("Terrain warnings"),
    None,
    msg!(
        "The mission's ground check, as on the 2D maps and in the mission table: a yellow ! where a leg or loiter comes within the terrain caution distance of the ground, a red ! where it goes into it. Point at one for why."
    ),
);
const OVERLAYS_3D: Layer = list(
    "kml",
    msg!("map layer: KML overlays" => "Overlays"),
    None,
    msg!("Lines from files or drawn here, for reference"),
);

/// What the 3D view draws. `hidden`: its own setting.
pub fn shown_3d(role: Role, mode: MissionKind, hidden: &[String], waypoints: bool) -> Drawn {
    if role == Role::Log {
        return shown(role, mode, hidden);
    }
    let editing = |id: &str| role == Role::Plan && edited(mode) == id;
    let list = |l: &Layer, of_plan: &Layer| {
        let on = l.shown(hidden);
        [on, on || editing(of_plan.id)]
    };
    Drawn {
        lists: [list(&IN_3D[0], &OF_PLAN[0]), list(&IN_3D[1], &OF_PLAN[1]), list(&IN_3D[2], &OF_PLAN[2])],
        surveys: role == Role::Plan,
        runways: role == Role::Plan,
        gcs: role == Role::Plan,
        overlays: OVERLAYS_3D.shown(hidden),
        marks: WARNINGS.shown(hidden),
        waypoints,
        expected: false,
        los: false,
        leg_lines: false,
    }
}

/// The 3D view's switches for the lists. True: `waypoints` was switched.
pub fn ui_3d(ui: &mut Ui, role: Role, mode: MissionKind, hidden: &mut Vec<String>, waypoints: &mut bool) -> bool {
    let mut changed = false;
    for (l, plan) in IN_3D.iter().zip(&OF_PLAN) {
        let locked = role == Role::Plan && edited(mode) == plan.id;
        // In the color of what this map is for.
        let color = if role == Role::Plan { plan.color.or(l.color) } else { l.color };
        let mut on = locked || l.shown(hidden);
        ui.add_enabled_ui(!locked, |ui| {
            if layers::switch(ui, &mut on, l.label.tr(), Swatch::of(color), l.hint.tr())
                .on_disabled_hover_text(EDITED.tr())
                .changed()
            {
                l.show(hidden, on);
            }
        });
        if l.id == "mission" {
            let hint = tr!("Numbered markers at the waypoints, each on a line down to the ground");
            changed = layers::switch(ui, waypoints, tr!("Waypoints"), Swatch::Blank, hint).changed();
            WARNINGS.ui(ui, hidden);
        }
    }
    changed
}

/// `off`: why there can't be an expected path.
pub fn expected_path(ui: &mut Ui, on: &mut bool, off: Option<&str>) -> bool {
    let help = tr!(
        "An estimate of what the aircraft will fly of the mission, from its parameters: airspeed, turns (L1 navigation, bank limit), climbs and descents (TECS). Hypothetical performance, not a prediction to rely on: still air, and an aircraft that achieves what its parameters ask for. Climbs in steep turns may take a little longer than shown. Don't use it to judge terrain or obstacle clearance."
    );
    let mut shown = *on && off.is_none();
    let changed = ui.add_enabled_ui(off.is_none(), |ui| {
        let r = layers::switch(ui, &mut shown, tr!("Expected path"), Swatch::Color(EXPECTED), help);
        match off {
            Some(why) => r.on_disabled_hover_text(format!("{why} {help}")),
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
    let help = tr!(
        "Line of sight from the mission's ground stations (MISSION, the Elements panel), by the best line any of them has: the mission path purple where two or more see it clearly (a window to hand the link over in), green where one does, yellow where the Fresnel zone is obstructed, red where terrain blocks it, gray where the terrain isn't known. Where paths cover each other, red is on top. Hover the path to see each ground station's line there."
    );
    let t = theme::of(ui.ctx());
    let scale = [
        t.los_overlap,
        los_color(LosStatus::Clear),
        los_color(LosStatus::Fresnel),
        los_color(LosStatus::Blocked),
    ];
    let changed = layers::switch(ui, on, tr!("Antenna LOS"), Swatch::Scale(scale), help).changed();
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
pub fn shown(role: Role, mode: MissionKind, hidden: &[String]) -> Drawn {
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
            leg_lines: false,
        };
    }
    let flight = role == Role::Flight;
    let on = |l: &Layer| !flight && edited(mode) == l.id || is_on(l, flight, hidden);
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
        leg_lines: LEG_LINES.shown(hidden),
    }
}

/// Whether it was switched.
fn row(ui: &mut Ui, l: &Layer, flight: bool, mode: MissionKind, hidden: &mut Vec<String>) {
    let locked = !flight && edited(mode) == l.id;
    // Of "On this map" on a Mission Map none has a color.
    let swatch = if [OVERLAYS.id, PLUGINS.id].contains(&l.id) {
        Swatch::None
    } else {
        Swatch::of(l.color)
    };
    ui.add_enabled_ui(!locked, |ui| {
        let mut on = locked || is_on(l, flight, hidden);
        if layers::switch(ui, &mut on, l.label.tr(), swatch, l.hint.tr())
            .on_disabled_hover_text(EDITED.tr())
            .changed()
        {
            switch(l, flight, on, hidden);
            ui.ctx().request_repaint();
        }
    });
}

/// The switches in the Layers panel, in 2D.
pub fn ui(ui: &mut Ui, role: Role, mode: MissionKind, hidden: &mut Vec<String>) {
    let flight = role != Role::Plan;
    let sections = if flight {
        [(tr!("On vehicle"), &ON_VEHICLE[..]), (tr!("In MCS"), &OF_PLAN[..])]
    } else {
        [(tr!("Editing"), &OF_PLAN[..]), (tr!("On vehicle"), &ON_VEHICLE[..])]
    };
    for (i, (name, layers)) in sections.into_iter().enumerate() {
        section(ui, name);
        layers.iter().for_each(|l| row(ui, l, flight, mode, hidden));
        if !flight && i == 0 {
            section(ui, tr!("Elements"));
            for l in [&SURVEYS, &RUNWAYS, &STATIONS, &OVERLAYS] {
                row(ui, l, flight, mode, hidden);
            }
        }
    }
    section(ui, tr!("On this map"));
    if !flight {
        row(ui, &PLUGINS, flight, mode, hidden);
    }
}

pub fn leg_lines(ui: &mut Ui, hidden: &mut Vec<String>) {
    let mut on = LEG_LINES.shown(hidden);
    let scale = [LINE_PLANE, LINE_COPTER, LINE_RHUMB, LINE_SHORTEST];
    if layers::switch(ui, &mut on, LEG_LINES.label.tr(), Swatch::Scale(scale), LEG_LINES.hint.tr()).changed() {
        LEG_LINES.show(hidden, on);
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
        let d = shown(Role::Plan, MissionKind::Mission, &hidden);
        assert_eq!(d.lists, [[true, true], [false, false], [false, true]]);
        assert!(shown(Role::Plan, MissionKind::Fence, &hidden).lists[1][1], "edited: always drawn");
        switch(&OF_PLAN[1], false, true, &mut hidden);
        switch(&ON_VEHICLE[0], false, false, &mut hidden);
        switch(&OF_PLAN[2], false, false, &mut hidden);
        assert_eq!(hidden, ["prally"]);
    }

    #[test]
    fn the_leg_comparison_starts_off() {
        let on = |hidden: &[String]| [Role::Flight, Role::Plan, Role::Log].map(|r| shown(r, MissionKind::Mission, hidden).leg_lines);
        assert_eq!(on(&[]), [false; 3]);
        assert_eq!(on(&["+legLines".into()]), [true, true, false]);
    }

    #[test]
    fn in_3d_one_switch_is_for_both_groups() {
        let hidden = ["mission".to_owned(), "groundCheck".into()];
        let d = shown_3d(Role::Flight, MissionKind::Mission, &hidden, false);
        assert_eq!(d.lists, [[false; 2], [true; 2], [true; 2]]);
        assert!(!d.marks && !d.waypoints && d.overlays && !d.surveys);
        assert_eq!(d.of_vehicle().lists, [[false; 2], [true, false], [true, false]]);
        let d = shown_3d(Role::Plan, MissionKind::Mission, &hidden, true);
        assert_eq!(d.lists[0], [false, true], "edited: always drawn");
    }

    /// The Flight Map starts with both groups on, the Mission Map without the vehicle's.
    #[test]
    fn the_two_maps_start_apart() {
        assert_eq!(shown(Role::Flight, MissionKind::Mission, &[]).lists, [[true, true]; 3]);
        assert_eq!(shown(Role::Plan, MissionKind::Mission, &[]).lists, [[false, true]; 3]);
        assert!(!shown(Role::Flight, MissionKind::Mission, &[]).surveys);
    }
}
