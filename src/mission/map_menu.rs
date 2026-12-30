//! The right-click menu of a map that edits the mission. What it adds never changes the
//! Mission panel's tab.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::BTreeSet;

use eframe::egui::{self, Response, Ui};
use mcs_mission::MissionKind;
use mcs_mission::missionfile::LockAttr;

use super::analysis::Analysis;
use super::geo::LatLon;
use super::runway_ui::REVERSE;
use super::survey::{Point, survey_handles};
use super::tools::{add_circle_survey, start_survey};
use super::{overlay_ui, runway, selection, survey_rows};
use crate::map_edit::{Hit, MissionLayer, Space};
use crate::plan::drawn::{kind_of, rings};
use crate::plan::{
    Corner, Drawing, Element, Plan, ShapeKey, ShapeKind, Tool, Uid, can_hold, cmd, has_altitude, is_circle, is_inclusion, is_made, is_vertex,
    leg_touches_survey,
};

/// Why something is grayed out in a map's menu.
pub(super) const LOCKED: Msg = msg!("It is locked on the maps: unlock it first, or change it in Elements");
pub(super) const HOME_LOCKED: Msg = msg!("Home is locked on the maps: unlock it in Elements, or type its position in the Mission panel");

/// What was right-clicked, and where.
#[derive(Clone, Copy)]
pub struct At {
    pub at: LatLon,
    /// An item of a list; None: the map.
    item: Option<(MissionKind, Uid)>,
    /// A survey's corner, and where it was: another may have its number by now.
    corner: Option<(u32, usize, Point)>,
    /// A corner of an overlay's shape, and where it was.
    shape_corner: Option<(Corner, [f64; 2])>,
    /// The element it is (of).
    element: Option<Element>,
    /// The row a leg goes to.
    leg: Option<Uid>,
}

impl MissionLayer {
    /// `more`: items of the map itself, for the point clicked.
    pub fn menu(&mut self, response: &Response, plan: &mut Plan, a: &Analysis, space: &Space<'_>, more: impl FnOnce(&mut Ui, LatLon)) {
        if !self.editing {
            return;
        }
        if let Some(p) = response.interact_pointer_pos().filter(|_| response.secondary_clicked())
            && let Some(ground) = (space.ground)(p)
        {
            let hit = self.hit(p);
            let item = hit.and_then(Hit::row).and_then(|(k, r)| Some((k, plan.doc(k).rows().get(r)?)));
            let runway = match hit {
                Some(Hit::Runway(id, end)) => plan.runway_of(id).and_then(|r| Some((id, *runway::ends(r).get(end)?))),
                _ => None,
            };
            let home = plan.home().filter(|_| hit == Some(Hit::Home)).map(|h| (h.x, h.y));
            let element = match hit {
                Some(h) => h.element(),
                None => self.element_at(plan, p, space),
            };
            self.menu = Some(At {
                at: item.map(|(_, r)| r.at()).or(home).or(runway.map(|r| r.1)).unwrap_or(ground),
                item: item.map(|(k, r)| (k, r.uid)),
                corner: match hit {
                    Some(Hit::Survey(id, i)) => plan.survey_of(id).and_then(|v| Some((id, i, *survey_handles(v).get(i)?))),
                    _ => None,
                },
                shape_corner: match hit {
                    Some(Hit::Corner(c)) => corner_at(plan, c).map(|at| (c, at)),
                    _ => None,
                },
                element,
                leg: self.leg_at(p, space).filter(|_| hit.is_none()).and_then(|r| Some(plan.rows().get(r)?.uid)),
            });
            match (hit, element) {
                (Some(Hit::Corner(c)), _) => plan.select_shape(c.of),
                (_, Some(Element::Overlay(id))) => plan.select_shape_near(id, ground),
                (_, Some(Element::Home)) => {}
                (_, Some(_)) => plan.select_element(element),
                _ => {}
            }
        }
        egui::Popup::context_menu(response).show(|ui| {
            let Some(m) = self.menu else { return };
            ui.set_min_width(210.0);
            crate::map_ui::position(ui, m.at);
            ui.separator();
            if let Some((id, i, at)) = m.corner {
                survey_corner(ui, plan, id, i, at);
                ui.separator();
            }
            if let Some((c, at)) = m.shape_corner {
                shape_corner(ui, plan, c, at);
                ui.separator();
            }
            if let Some(e) = m.element {
                if let (Element::Overlay(_), Some(k)) = (e, plan.shape()) {
                    shape_items(ui, plan, k);
                    ui.separator();
                }
                if let Element::Runway(id) = e {
                    reverse(ui, plan, id);
                }
                element_items(ui, plan, e, true);
                ui.separator();
            }
            // Inside a survey, on an overlay and at home something can still be added.
            let on = matches!(m.element, None | Some(Element::Home | Element::Survey(_) | Element::Overlay(_)));
            if m.corner.is_none() && m.shape_corner.is_none() && m.item.is_none() && on {
                self.add_items(ui, plan, m.at);
                ui.separator();
            }
            more(ui, m.at);
            if let Some(uid) = m.leg {
                leg_locks(ui, plan, a, uid);
            }
            if let Some((k, uid)) = m.item {
                self.item(ui, plan, a, k, uid);
            }
            selected(ui, plan, m.item);
        });
    }

    /// What every list can add there; an area being drawn first.
    fn add_items(&mut self, ui: &mut Ui, plan: &mut Plan, at: LatLon) {
        let item = |ui: &mut Ui, text: &str| ui.button(text).clicked();
        match self.drawing(plan) {
            Some(Drawing::Fence(_)) => {
                if item(ui, tr!("Add corner here")) {
                    Self::click_fence(plan, at, Tool::PolyIn);
                }
                if item(ui, tr!("Finish polygon")) {
                    plan.finish_drawing();
                }
                ui.separator();
            }
            Some(Drawing::Survey(id)) => {
                let line = plan.survey_of(id).is_some_and(|v| v.line.is_some());
                if item(ui, if line { tr!("Add point here") } else { tr!("Add corner here") }) {
                    plan.edit_survey(id, None, |v| {
                        survey_rows::add_corner(v, [at.0, at.1], None);
                    });
                }
                if item(ui, if line { tr!("Finish line") } else { tr!("Finish area") }) {
                    plan.finish_drawing();
                }
                ui.separator();
            }
            Some(Drawing::Shape(k)) => {
                let line = plan.shape_of(k).is_some_and(|s| kind_of(s) == ShapeKind::Line);
                if item(ui, if line { tr!("Add point here") } else { tr!("Add corner here") }) {
                    plan.add_shape_corner(k, None, at, None);
                }
                if item(ui, if line { tr!("Finish line") } else { tr!("Finish area") }) {
                    plan.finish_drawing();
                }
                ui.separator();
            }
            Some(Drawing::Runway(_)) | None => {}
        }
        heading(ui, tr!("Mission"));
        if item(ui, tr!("Add waypoint here")) {
            plan.add_waypoint(at.0, at.1, true);
        }
        if item(ui, tr!("Insert waypoint after selected")) {
            plan.add_waypoint(at.0, at.1, false);
        }
        let home = ui.add_enabled(!plan.is_locked(Element::Home), egui::Button::new(tr!("Set home here")));
        if home.on_disabled_hover_text(HOME_LOCKED.tr()).clicked() {
            plan.set_home(at.0, at.1, None, None);
        }
        heading(ui, tr!("Geofence"));
        let fence = [
            (tr!("Start inclusion polygon here"), Tool::PolyIn),
            (tr!("Start exclusion polygon here"), Tool::PolyOut),
            (tr!("Inclusion circle here"), Tool::CircleIn),
            (tr!("Exclusion circle here"), Tool::CircleOut),
            (tr!("Set return point here"), Tool::Return),
        ];
        for (text, tool) in fence {
            if item(ui, text) {
                if matches!(tool, Tool::PolyIn | Tool::PolyOut) {
                    plan.put_down();
                }
                Self::click_fence(plan, at, tool);
            }
        }
        heading(ui, tr!("Rally points and surveys"));
        if item(ui, tr!("Add rally point here")) {
            plan.add_rally(at.0, at.1);
        }
        for (text, line) in [(tr!("Start a survey area here"), false), (tr!("Start a survey line here"), true)] {
            if item(ui, text) {
                plan.put_down();
                start_survey(plan, at, line);
            }
        }
        if item(ui, tr!("Survey circle here")) {
            add_circle_survey(plan, at);
        }
        if item(ui, tr!("Start a runway here")) {
            // Its threshold; the next click puts the far end. An area being drawn ends.
            plan.put_down();
            plan.runway_click(at);
        }
        ui.menu_button(tr!("Overlay"), |ui| {
            let shapes = [
                (tr!("Start an overlay area here"), ShapeKind::Polygon),
                (tr!("Start an overlay line here"), ShapeKind::Line),
                (tr!("Overlay point here"), ShapeKind::Point),
            ];
            for (text, kind) in shapes {
                if item(ui, text) {
                    plan.put_down();
                    plan.start_shape(kind, at);
                    ui.close();
                }
            }
        });
    }

    fn item(&mut self, ui: &mut Ui, plan: &mut Plan, a: &Analysis, k: MissionKind, uid: Uid) {
        let Some(row) = plan.doc(k).row_of(uid) else { return };
        let Some(it) = plan.doc(k).rows().get(row).cloned() else { return };
        ui.separator();
        let one = BTreeSet::from([uid]);
        let command = it.item.command;
        match k {
            MissionKind::Mission => {
                heading(ui, &tr!("Waypoint {n}", n = row + 1));
                if !is_made(&it) {
                    lock(ui, plan, a, uid, LockAttr::Pos, tr!("Lock position"));
                    if has_altitude(&it.item) {
                        lock(ui, plan, a, uid, LockAttr::Alt, tr!("Lock altitude"));
                    }
                    if can_hold(&it) {
                        approaches(ui, plan, uid);
                    }
                    ui.separator();
                }
                if ui.button(tr!("Delete item {itemNumber}", itemNumber = row + 1)).clicked() {
                    plan.delete(k, &one);
                }
            }
            MissionKind::Fence if is_vertex(command) => {
                if ui.button(tr!("Delete this corner")).clicked() {
                    plan.delete(k, &one);
                }
                if ui.button(tr!("Delete polygon")).clicked()
                    && let Some(p) = it.poly
                {
                    let all = plan.polygon_uids(p);
                    plan.delete(k, &all);
                }
                let (text, to) = if is_inclusion(command) {
                    (tr!("Make it an exclusion polygon"), cmd::POLY_OUT)
                } else {
                    (tr!("Make it an inclusion polygon"), cmd::POLY_IN)
                };
                if ui.button(text).clicked() {
                    plan.set_fence_type(uid, to, None);
                }
                if ui.button(tr!("Add corners to this polygon")).clicked() {
                    it.poly.iter().for_each(|p| plan.draw(Drawing::Fence(*p)));
                }
            }
            MissionKind::Fence if is_circle(command) => {
                if ui.button(tr!("Delete circle")).clicked() {
                    plan.delete(k, &one);
                }
                let (text, to) = if is_inclusion(command) {
                    (tr!("Make it an exclusion circle"), cmd::CIRCLE_OUT)
                } else {
                    (tr!("Make it an inclusion circle"), cmd::CIRCLE_IN)
                };
                if ui.button(text).clicked() {
                    plan.set_fence_type(uid, to, None);
                }
            }
            MissionKind::Fence => {
                if ui.button(tr!("Delete return point")).clicked() {
                    plan.delete(k, &one);
                }
            }
            MissionKind::Rally => {
                if ui.button(tr!("Delete rally point R{itemNumber}", itemNumber = row + 1)).clicked() {
                    plan.delete(k, &one);
                }
            }
        }
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.weak(text);
}

/// What a switch on this row is for: on a selected row every selected one, and how `label` says that.
fn rows_for(plan: &Plan, uid: Uid) -> (BTreeSet<Uid>, impl Fn(&str) -> String + use<>) {
    let selected = plan.selected();
    let (rows, count) = if selected.len() > 1 && selected.contains(&uid) {
        (selected.clone(), Some(selected.len()))
    } else {
        (BTreeSet::from([uid]), None)
    };
    let said = move |label: &str| match count {
        Some(count) => tr!("{label} ({count} selected)", label, count),
        None => label.to_string(),
    };
    (rows, said)
}

/// A lock's switch, as the table's padlock: on a selected row it is for every selected row. By uid:
/// the switch before it may have changed how many rows there are.
fn lock(ui: &mut Ui, plan: &mut Plan, a: &Analysis, uid: Uid, attr: LockAttr, text: &str) {
    let Some(row) = plan.row_of(uid) else { return };
    let Some(on) = plan.rows().get(row).map(|r| r.locks.contains(&attr)) else {
        return;
    };
    let (rows, of) = rows_for(plan, uid);
    let mark = if on { "✓" } else { "   " };
    let can = on || plan.can_lock(row, attr, &a.legs);
    let why = match a.legs.get(row).copied().flatten() {
        Some(l) if l.terrain => tr!("This leg follows the ground (a Terrain end): its climb angle can't be locked"),
        _ => tr!("Can't compare these altitude frames"),
    };
    if ui
        .add_enabled(can, egui::Button::new(format!("{mark} {}", of(text))))
        .on_disabled_hover_text(why)
        .clicked()
    {
        plan.set_lock(&rows, attr, !on);
    }
}

/// Hold the waypoint (on a selected row: every selected one) on a runway's approach.
fn approaches(ui: &mut Ui, plan: &mut Plan, uid: Uid) {
    let Some(r) = plan.row_of(uid).and_then(|i| plan.rows().get(i)) else { return };
    let (rows, of) = rows_for(plan, uid);
    let mut picked = None;
    for w in plan.runways() {
        let on = r.runway == Some(w.id);
        let mark = if on { "✓" } else { "   " };
        if ui
            .button(format!("{mark} {}", of(&tr!("Hold on {runwayName}'s approach", runwayName = w.name))))
            .clicked()
        {
            picked = Some((!on).then_some(w.id));
        }
    }
    if let Some(id) = picked {
        plan.hold_on_approach(&rows, id);
    }
}

fn reverse(ui: &mut Ui, plan: &mut Plan, id: u32) {
    if plan.runway_of(id).is_none() {
        return;
    }
    let button = egui::Button::new(tr!("Reverse landing direction"));
    let r = ui.add_enabled(!plan.is_locked(Element::Runway(id)), button);
    if r.on_hover_text(REVERSE.tr()).on_disabled_hover_text(LOCKED.tr()).clicked() {
        plan.reverse_runway(id);
    }
}

/// What locking an element does, or unlocking it.
pub(super) fn lock_hint(locked: bool) -> &'static str {
    if locked {
        tr!("Let it be changed on the maps again")
    } else {
        tr!("Keep it from being moved, changed or deleted on the maps; in the panels it still can be")
    }
}

/// What the menu of an element has, on the map (`on_map`: there a locked one isn't changed) and in
/// the Elements panel.
pub fn element_items(ui: &mut Ui, plan: &mut Plan, e: Element, on_map: bool) {
    // Deleted or undone since: gone.
    if !plan.has_element(e) || (e == Element::Home && plan.home().is_none()) {
        return;
    }
    let locked = plan.is_locked(e);
    let text = match (e, locked) {
        (Element::Home, false) => tr!("Lock home"),
        (Element::Home, true) => tr!("Unlock home"),
        (_, false) => tr!("menu: keep an element from being changed on the maps" => "Lock"),
        (_, true) => tr!("menu: let an element be changed on the maps again" => "Unlock"),
    };
    if ui.button(text).on_hover_text(lock_hint(locked)).clicked() {
        plan.set_locked(e, !locked);
        ui.close();
    }
    // It is always there.
    if e == Element::Home {
        return;
    }
    let can = !(on_map && locked);
    let hidden = plan.is_hidden(e);
    let hint = match e {
        Element::Survey(_) => tr!("Its area and corners on the maps; its track is always shown"),
        Element::Runway(_) => tr!("The runway and its approaches on the maps; waypoints stay held on it"),
        Element::Station(_) => tr!("Its marker on the maps; Antenna LOS still uses it"),
        Element::Home | Element::Overlay(_) => tr!("Its lines on the maps"),
    };
    if ui.button(if hidden { tr!("Show") } else { tr!("Hide") }).on_hover_text(hint).clicked() {
        plan.set_hidden(e, !hidden);
        ui.close();
    }
    if let Element::Survey(id) = e
        && ui
            .add_enabled(can, egui::Button::new(tr!("button: turn a survey into plain rows" => "Decompose")))
            .on_hover_text(tr!("Turn it into plain waypoints; the survey is gone"))
            .on_disabled_hover_text(LOCKED.tr())
            .clicked()
    {
        plan.decompose_survey(id);
        ui.close();
    }
    let delete = ui.add_enabled(can, egui::Button::new(tr!("Delete")));
    if delete.on_disabled_hover_text(LOCKED.tr()).clicked() {
        plan.remove_element(e);
        ui.close();
    }
}

fn leg_locks(ui: &mut Ui, plan: &mut Plan, a: &Analysis, uid: Uid) {
    let Some(row) = plan.row_of(uid) else { return };
    // A survey's legs, and those into and out of it, are made from its settings: nothing to lock.
    let Some(leg) = a.legs.get(row).copied().flatten() else { return };
    if leg_touches_survey(plan.rows(), row) {
        return;
    }
    ui.separator();
    let from = leg.from.map_or("H".into(), |r| (r + 1).to_string());
    heading(ui, &tr!("Leg {legName}", legName = format!("{from} → {}", row + 1)));
    lock(ui, plan, a, uid, LockAttr::Dist, tr!("Lock distance"));
    lock(ui, plan, a, uid, LockAttr::Bearing, tr!("Lock bearing"));
    lock(ui, plan, a, uid, LockAttr::Aoc, tr!("Lock climb angle"));
}

fn corner_at(plan: &Plan, c: Corner) -> Option<[f64; 2]> {
    rings(plan.shape_of(c.of)?).get(c.ring)?.get(c.i).copied()
}

/// A corner of an overlay's shape.
fn shape_corner(ui: &mut Ui, plan: &mut Plan, c: Corner, at: [f64; 2]) {
    // Undone or changed since it was clicked: gone.
    let Some(s) = plan.shape_of(c.of).filter(|_| corner_at(plan, c) == Some(at)) else {
        return;
    };
    let (kind, n) = (kind_of(s), rings(s).get(c.ring).map_or(0, Vec::len));
    if kind == ShapeKind::Point {
        return;
    }
    let line = kind == ShapeKind::Line;
    let least = if line {
        tr!("A line needs at least 2 points")
    } else {
        tr!("An area needs at least 3 corners")
    };
    let delete = egui::Button::new(if line { tr!("Delete this point") } else { tr!("Delete this corner") });
    // A hole can go whole.
    let can = n > kind.least() || c.ring > 0;
    if ui.add_enabled(can, delete).on_disabled_hover_text(least).clicked() {
        plan.remove_shape_corner(c);
    }
    let add = if line {
        tr!("Add points to this line")
    } else {
        tr!("Add corners to this area")
    };
    if ui.button(add).clicked() {
        plan.draw(Drawing::Shape(c.of));
    }
}

/// The overlay's shape that was clicked.
fn shape_items(ui: &mut Ui, plan: &mut Plan, k: ShapeKey) {
    let Some(s) = plan.shape_of(k) else { return };
    heading(ui, &overlay_ui::title(s, k.shape));
    let can_delete = !plan.is_locked(Element::Overlay(k.overlay));
    overlay_ui::uses(ui, plan, k, can_delete);
}

fn survey_corner(ui: &mut Ui, plan: &mut Plan, id: u32, i: usize, at: Point) {
    // Undone or changed since it was clicked: gone.
    let Some(v) = plan.survey_of(id).filter(|v| survey_handles(v).get(i) == Some(&at)) else {
        return;
    };
    let (line, circle) = (v.line.is_some(), v.circle.is_some());
    if circle {
        heading(ui, &v.name);
        return;
    }
    let last = survey_handles(v).len() <= survey_rows::min_corners(v);
    let title = if line {
        tr!("{name}, point {n}", name = v.name, n = i + 1)
    } else {
        tr!("{name}, corner {n}", name = v.name, n = i + 1)
    };
    heading(ui, &title);
    let least = if line {
        tr!("A line needs at least 2 points")
    } else {
        tr!("An area needs at least 3 corners")
    };
    let delete = egui::Button::new(if line { tr!("Delete this point") } else { tr!("Delete this corner") });
    if ui.add_enabled(!last, delete).on_disabled_hover_text(least).clicked() {
        plan.edit_survey(id, None, |v| {
            survey_rows::remove_corner(v, i);
        });
    }
    if ui
        .button(if line {
            tr!("Add points to this line")
        } else {
            tr!("Add corners to this area")
        })
        .clicked()
    {
        plan.select_element(Some(Element::Survey(id)));
        plan.draw(Drawing::Survey(id));
    }
}

/// Of a selection of several: on one of its items, or on the map when it spans lists.
fn selected(ui: &mut Ui, plan: &mut Plan, item: Option<(MissionKind, Uid)>) {
    let n = plan.selected_counts();
    let (all, lists) = (n.iter().sum::<usize>(), n.iter().filter(|n| **n > 0).count());
    let on = item.map_or(lists > 1, |(k, uid)| plan.doc(k).selected().contains(&uid));
    if all > 1 && on {
        ui.separator();
        selection::items(ui, plan, item.map_or(plan.active(), |i| i.0), true);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::analysis::Rally;
    use super::super::overlay_ui::tests::Hand;
    use super::super::tools::add_survey;
    use super::*;
    use crate::heights::FakeHeights;

    fn analysis(ui: &Ui, plan: &Plan) -> Analysis {
        let wake = crate::mission::waker(ui.ctx());
        let mut a = Analysis::new(Arc::new(FakeHeights), &wake);
        a.update(plan, None, Rally::Plan, &crate::mission::lengths(ui.ctx()), &wake);
        a
    }

    /// The menu stays open while the plan changes: it is for the leg clicked, or for none.
    #[test]
    fn a_legs_menu_is_for_the_same_leg_after_a_change() {
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(180.0), None);
        let uids: Vec<Uid> = (1..=3).map(|i| plan.add_waypoint(41.0 + 0.01 * f64::from(i), -87.0, true)).collect();
        let last = uids[2];
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| {
            let a = analysis(ui, p);
            leg_locks(ui, p, &a, last);
        };
        h.idle(draw);
        assert!(h.shows("Leg 2 → 3"));
        h.plan.delete(MissionKind::Mission, &BTreeSet::from([uids[0]]));
        h.idle(draw);
        assert!(h.shows("Leg 1 → 2"));
        h.click("    Lock distance", draw);
        assert!(h.plan.rows()[1].locks.contains(&LockAttr::Dist) && h.plan.rows()[0].locks.is_empty());
        h.plan.delete(MissionKind::Mission, &BTreeSet::from([last]));
        h.idle(draw);
        assert!(!h.shows("Leg"));
    }

    /// On the map a locked element can only be unlocked, hidden or copied; in the panel all is as ever.
    #[test]
    fn a_locked_elements_menu() {
        let mut plan = Plan::default();
        let e = Element::Station(plan.add_station(41.0, -87.0));
        plan.set_locked(e, true);
        let mut h = Hand::new(plan);
        let on_map = &mut |ui: &mut Ui, p: &mut Plan| element_items(ui, p, e, true);
        h.idle(on_map);
        h.click("Delete", on_map);
        assert!(h.plan.has_element(e));
        h.click("Unlock", on_map);
        assert!(!h.plan.is_locked(e));
        h.plan.set_locked(e, true);
        let in_panel = &mut |ui: &mut Ui, p: &mut Plan| element_items(ui, p, e, false);
        h.idle(in_panel);
        h.click("Delete", in_panel);
        assert!(!h.plan.has_element(e));
    }

    /// Deleted with other waypoints, a locked survey would go too.
    #[test]
    fn a_locked_survey_is_not_deleted_with_a_selection() {
        let mut plan = Plan::default();
        let uid = plan.add_waypoint(41.0, -87.0, true);
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
        add_survey(&mut plan, area, false);
        let e = Element::Survey(plan.surveys()[0].id);
        plan.set_locked(e, true);
        plan.select_all(MissionKind::Mission);
        assert!(plan.selects_locked());
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| selected(ui, p, Some((MissionKind::Mission, uid)));
        h.idle(draw);
        h.click("Delete selected", draw);
        assert!(h.plan.has_element(e) && h.plan.row_of(uid).is_some());
        h.plan.set_locked(e, false);
        h.idle(draw);
        h.click("Delete selected", draw);
        assert!(!h.plan.has_element(e) && h.plan.row_of(uid).is_none());
    }

    #[test]
    fn a_corners_menu_is_gone_when_another_corner_has_its_number() {
        let mut plan = Plan::default();
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
        let v = survey_rows::new_survey(plan.surveys(), area, 100.0, 3);
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| survey_corner(ui, p, id, 1, [41.1, -87.002]);
        h.idle(draw);
        assert!(h.shows("Delete this corner"));
        h.plan.edit_survey(id, None, |v| {
            survey_rows::remove_corner(v, 0);
        });
        h.idle(draw);
        assert!(!h.shows("Delete this corner"));
    }
}
