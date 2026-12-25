//! What of the plan and of the vehicle's lists a map shows, by the switches in its Layers panel
//! (src/panels/map/listLayers.ts and PlanMode.tsx). The list being edited is always drawn.

use eframe::egui::{self, Color32, Ui};

use super::draw::{PLAN, VEHICLE};
use crate::map_ui::layers::Layer;
use crate::plan::Mode;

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
}

/// `hidden`: the map's own setting.
pub fn shown(role: Role, mode: Mode, hidden: &[String]) -> Drawn {
    if role == Role::Log {
        return Drawn {
            lists: [[true, false], [false; 2], [false; 2]],
            surveys: false,
            runways: false,
            gcs: false,
            overlays: false,
            // It was flown already.
            marks: false,
        };
    }
    let flight = role == Role::Flight;
    let on = |l: &Layer| !flight && edited(mode).contains(&l.id) || is_on(l, flight, hidden);
    Drawn {
        lists: std::array::from_fn(|i| [on(&ON_VEHICLE[i]), on(&OF_PLAN[i])]),
        surveys: !flight && on(&SURVEYS),
        runways: !flight && on(&RUNWAYS),
        gcs: !flight && on(&STATIONS),
        overlays: !flight && on(&OVERLAYS),
        marks: true,
    }
}

/// Whether it was switched.
fn row(ui: &mut Ui, l: &Layer, flight: bool, mode: Mode, hidden: &mut Vec<String>) {
    let locked = !flight && edited(mode).contains(&l.id);
    ui.horizontal(|ui| {
        let mut on = locked || is_on(l, flight, hidden);
        let r = ui.add_enabled(!locked, egui::Checkbox::new(&mut on, l.label));
        if r.on_hover_text(l.hint).on_disabled_hover_text(EDITED).changed() {
            switch(l, flight, on, hidden);
            ui.ctx().request_repaint();
        }
        if let Some(c) = l.color {
            let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 14.0), egui::Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, egui::Stroke::new(3.0, c));
        }
    });
}

/// The switches in the Layers panel. `title`: draws a section's heading.
pub fn ui(ui: &mut Ui, role: Role, mode: Mode, hidden: &mut Vec<String>, title: impl Fn(&mut Ui, &str)) {
    let flight = role != Role::Plan;
    let sections = if flight {
        [("On vehicle", &ON_VEHICLE[..]), ("Plan", &OF_PLAN[..])]
    } else {
        [("Plan", &OF_PLAN[..]), ("On vehicle", &ON_VEHICLE[..])]
    };
    for (name, layers) in sections {
        title(ui, name);
        layers.iter().for_each(|l| row(ui, l, flight, mode, hidden));
        if !flight && name == "Plan" {
            row(ui, &SURVEYS, flight, mode, hidden);
            row(ui, &RUNWAYS, flight, mode, hidden);
            row(ui, &STATIONS, flight, mode, hidden);
        }
    }
    title(ui, "On this map");
    if !flight {
        row(ui, &OVERLAYS, flight, mode, hidden);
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

    /// The Flight Map starts with both groups on, the Mission Map without the vehicle's.
    #[test]
    fn the_two_maps_start_apart() {
        assert_eq!(shown(Role::Flight, Mode::Mission, &[]).lists, [[true, true]; 3]);
        assert_eq!(shown(Role::Plan, Mode::Mission, &[]).lists, [[false, true]; 3]);
        assert!(!shown(Role::Flight, Mode::Survey, &[]).surveys);
    }
}
