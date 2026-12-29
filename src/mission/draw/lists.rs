//! What is on the vehicle beside the plan: which of the two draws a list, how strongly, and the
//! legend that says which line is which. As the app's src/panels/map/listLayers.ts, listGroups.ts
//! and ListsLegend.tsx.

use eframe::egui::{self, Color32, Stroke, pos2, vec2};
use mcs_mission::MissionKind;
use mcs_mission::mav_cmd;
use mcs_ui::tr;
use mcs_vehicle::modes::Firmware;

use super::{PLAN, VEHICLE};
use crate::mission::geo::{LatLon, home_set};
use crate::mission::holds;
use crate::mission::terrain_legs::{LegEnd, VehicleModel, rtl_target};
use crate::plan::{Item, KINDS, Plan, has_position};
use crate::theme;

/// How strongly a list's lines are drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Emphasis {
    #[default]
    Normal,
    /// The vehicle's, with the plan's drawn too: what the aircraft will fly stands out.
    Loud,
    /// The plan's beside the vehicle's: dashed, thinner.
    Quiet,
}

/// The vehicle holds what writing the plan's list would leave on it. Home isn't compared: the
/// vehicle sets its own.
fn same_list(theirs: &[Item], ours: &[Item], fw: Firmware) -> bool {
    holds::holds(ours.iter().map(|r| &r.item), theirs.iter().map(|r| &r.item), fw)
}

/// Whether two missions that are the same also come back the same: each RETURN_TO_LAUNCH to the
/// same rally point, or home, with both groups' rally points.
fn same_returns(vehicle: &Plan, plan: &Plan, fw: Firmware, param: &dyn Fn(&str) -> Option<f64>) -> bool {
    let rows = plan.rows();
    let rally = |p: &Plan| p.doc(MissionKind::Rally).rows().to_vec();
    let (rv, rp) = (rally(vehicle), rally(plan));
    if rows.iter().all(|r| r.item.command != mav_cmd::NAV_RETURN_TO_LAUNCH) || same_list(&rv, &rp, fw) {
        return true;
    }
    let home = |p: &Plan| home_set(p.home()).map(|h| (h.x, h.y));
    let target = |from: LatLon, home: Option<LatLon>, rally: &[Item]| {
        let home = LegEnd::new(home.unwrap_or(from), 0.0, 0);
        let family = plan.family;
        let (to, n) = rtl_target(from, &home, &VehicleModel { family, param, rally });
        n.map(|_| (to.at, to.alt, to.frame))
    };
    let mut from: Option<LatLon> = None;
    rows.iter().all(|r| {
        if r.item.command == mav_cmd::NAV_RETURN_TO_LAUNCH {
            let start = from.or(home(plan)).or(home(vehicle));
            return start.is_none_or(|s| target(s, home(vehicle), &rv) == target(s, home(plan), &rp));
        }
        if has_position(&r.item) {
            from = Some(r.at());
        }
        true
    })
}

/// Which group draws one list.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct ListDraw {
    pub vehicle: bool,
    pub plan: bool,
    /// Both are drawn (they differ).
    pub both: bool,
    /// Shown in both groups and the same: drawn once.
    pub same: bool,
}

/// `same`: the two lists are drawn alike. One shown in both groups is then drawn once: by the plan
/// where it is edited, else by the vehicle.
fn list_draw(editing: bool, shown: [bool; 2], read: bool, same: bool) -> ListDraw {
    let same = read && shown[0] && shown[1] && same;
    let vehicle = read && shown[0] && !(same && editing);
    let plan = shown[1] && !(same && !editing);
    ListDraw {
        vehicle,
        plan,
        both: vehicle && plan,
        same,
    }
}

/// The two groups of lists compared, kept until one changes.
#[derive(Default)]
pub struct Lists {
    of: Option<Of>,
    /// By [`KINDS`].
    pub draws: [ListDraw; 3],
    pub legend: Legend,
    /// How the homes compare; true: a warning.
    pub home: Option<(String, bool)>,
}

#[derive(PartialEq)]
struct Of {
    editing: bool,
    shown: [[bool; 2]; 3],
    read: [bool; 3],
    revisions: [[u64; 3]; 2],
    params: u64,
    fw: Firmware,
}

/// What the legend says.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Legend {
    pub vehicle: bool,
    pub plan: bool,
    pub both: bool,
    pub note: Option<&'static str>,
}

impl Lists {
    /// `editing`: the map edits the plan (MISSION), else it shows a flight. `shown`: by [`KINDS`],
    /// the layer switches of the vehicle's list and of the plan's. `read`: which lists were read
    /// from the vehicle (none without one), of firmware `fw`. `params`: what `Analysis::revision` is at, for the
    /// parameters `param` gives.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        editing: bool,
        shown: [[bool; 2]; 3],
        vehicle: &Plan,
        read: [bool; 3],
        plan: &Plan,
        fw: Firmware,
        params: u64,
        param: &dyn Fn(&str) -> Option<f64>,
    ) {
        let of = Of {
            editing,
            shown,
            read,
            revisions: [vehicle.revisions(), plan.revisions()],
            params,
            fw,
        };
        if self.of.as_ref() == Some(&of) {
            return;
        }
        // How it is drawn, and whether the vehicle's and the plan's have rows.
        let list = |k: MissionKind, shown: [bool; 2], read: bool| {
            let (theirs, ours) = (vehicle.doc(k).rows(), plan.doc(k).rows());
            let same = read && same_list(theirs, ours, fw) && (k != MissionKind::Mission || same_returns(vehicle, plan, fw, param));
            (list_draw(editing, shown, read, same), read && !theirs.is_empty(), !ours.is_empty())
        };
        let lists = [
            list(KINDS[0], shown[0], read[0]),
            list(KINDS[1], shown[1], read[1]),
            list(KINDS[2], shown[2], read[2]),
        ];
        self.draws = lists.map(|l| l.0);
        let compared = |(d, theirs, ours): &(ListDraw, bool, bool)| (d.same || d.both) && (*theirs || *ours);
        self.legend = Legend {
            vehicle: lists.iter().any(|(d, theirs, _)| d.vehicle && *theirs),
            plan: editing || lists.iter().any(|(d, _, ours)| d.plan && *ours),
            both: lists.iter().any(|(d, ..)| d.both),
            note: lists.iter().any(compared).then(|| {
                if lists.iter().filter(|l| compared(l)).all(|(d, ..)| d.same) {
                    tr!("Mission matches vehicle")
                } else {
                    tr!("Mission differs from vehicle")
                }
            }),
        };
        self.of = Some(of);
    }

    /// For the layer of the vehicle's lists, or of the plan's: which lists it draws, how strongly.
    pub fn of(&self, vehicle: bool) -> [(bool, Emphasis); 3] {
        self.draws.map(|d| {
            let e = match (d.both, vehicle) {
                (false, _) => Emphasis::Normal,
                (true, true) => Emphasis::Loud,
                (true, false) => Emphasis::Quiet,
            };
            (if vehicle { d.vehicle } else { d.plan }, e)
        })
    }
}

impl Legend {
    /// Under the map's tools. `home`: `Lists::home`.
    pub fn ui(&self, ui: &mut egui::Ui, home: Option<&(String, bool)>) {
        if !self.vehicle && !self.plan {
            return;
        }
        let t = theme::of(ui.ctx());
        let mut frame = egui::Frame::new().fill(t.bg_panel.gamma_multiply(0.92)).corner_radius(4.0);
        if self.both {
            frame = frame.stroke(Stroke::new(2.0, t.warn));
        }
        let row = |ui: &mut egui::Ui, color: Color32, dashed: bool, text: &str, hint: &str| {
            let r = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 12.0), egui::Sense::hover());
                let y = r.center().y;
                let step = if dashed { 12.0 } else { 22.0 };
                let mut x = r.left();
                while x < r.right() {
                    let to = (x + if dashed { 6.0 } else { 22.0 }).min(r.right());
                    for (width, color) in [(6.0, super::casing(1.0)), (3.0, color)] {
                        ui.painter().line_segment([pos2(x, y), pos2(to, y)], Stroke::new(width, color));
                    }
                    x += step;
                }
                ui.label(egui::RichText::new(text).size(12.0).color(t.text));
            });
            r.response.on_hover_text(hint);
        };
        frame.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if self.vehicle {
                let hint = tr!("The mission, geofence and rally points as read from the selected vehicle");
                row(ui, VEHICLE, false, tr!("On vehicle"), hint);
            }
            if self.plan {
                let hint = tr!("The mission being edited (MISSION, the Mission panel); Write sends it to the vehicle");
                row(ui, PLAN, self.both, tr!("Mission"), hint);
            }
            if let Some(note) = self.note {
                ui.label(egui::RichText::new(note).size(12.0).color(t.text_muted));
            }
            if let Some((text, warn)) = home.filter(|_| self.note.is_some() || self.vehicle) {
                let hint = tr!("Relative altitudes are measured from the vehicle's home, which it sets again as it arms. Use vehicle home (MISSION, the Mission panel) puts the plan's there.");
                let color = if *warn { t.warn } else { t.text_muted };
                let r = ui.label(egui::RichText::new(text).size(12.0).color(color));
                if *warn {
                    r.on_hover_text(hint);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_once_or_twice() {
        const BOTH: [bool; 2] = [true, true];
        let d = |vehicle, plan, both, same| ListDraw { vehicle, plan, both, same };
        assert_eq!(list_draw(false, BOTH, true, true), d(true, false, false, true));
        assert_eq!(list_draw(true, BOTH, true, true), d(false, true, false, true));
        assert_eq!(list_draw(true, BOTH, true, false), d(true, true, true, false));
        assert_eq!(list_draw(false, [true, false], true, true), d(true, false, false, false));
        assert_eq!(list_draw(true, BOTH, false, true), d(false, true, false, false), "not read");
    }

    #[test]
    fn compares_the_plan_with_the_vehicle() {
        let (mut plan, mut vehicle) = (Plan::default(), Plan::default());
        plan.add_waypoint(40.0, -87.0, true);
        plan.add_waypoint(40.01, -87.0, true);
        vehicle.replace(MissionKind::Mission, plan.to_mission(MissionKind::Mission));
        let mut l = Lists::default();
        let mut now = |vehicle: &Plan, plan: &Plan| {
            l.update(true, [[true; 2]; 3], vehicle, [true; 3], plan, Firmware::ArduPlane, 0, &|_| None);
            (l.legend, l.of(false)[0], l.of(true)[0])
        };
        let (legend, p, v) = now(&vehicle, &plan);
        assert_eq!(legend.note, Some("Mission matches vehicle"));
        assert_eq!((p, v), ((true, Emphasis::Normal), (false, Emphasis::Normal)));
        // What ArduPilot keeps of an altitude is not a difference.
        let kept = plan.uid(0);
        plan.update(MissionKind::Mission, kept, None, |it| it.z = 30.48768);
        let mut read = plan.to_mission(MissionKind::Mission);
        read.items[0].z = f64::from(30.48f32);
        vehicle.replace(MissionKind::Mission, read);
        assert_eq!(now(&vehicle, &plan).0.note, Some("Mission matches vehicle"));
        plan.add_waypoint(40.02, -87.0, true);
        let (legend, p, v) = now(&vehicle, &plan);
        assert!(legend.both && legend.note == Some("Mission differs from vehicle"));
        assert_eq!((p, v), ((true, Emphasis::Quiet), (true, Emphasis::Loud)));
    }
}
