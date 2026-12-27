//! The table as used with a mouse and keyboard.

use std::sync::Arc;

use eframe::egui::{Event, Modifiers, PointerButton};
use mcs_mission::MissionKind::Mission;

use super::super::analysis::{Analysis, Rally};
use super::super::overlay_ui::tests::Hand;
use super::*;
use crate::heights::FakeHeights;

/// Three waypoints north of home, 100, 110 and 120 m high.
fn plan() -> Plan {
    let mut p = Plan::default();
    p.set_home(41.0, -87.0, Some(180.0), None);
    for i in 1..=3 {
        let uid = p.add_waypoint(41.0 + 0.01 * f64::from(i), -87.0, true);
        p.edit_point(Some(uid), None, None, Some(90.0 + 10.0 * f64::from(i)), None);
    }
    p.unselect_all();
    p
}

fn alts(p: &Plan) -> Vec<f64> {
    p.rows().iter().map(|r| r.item.z).collect()
}

fn shown() -> impl FnMut(&mut Ui, &mut Plan) {
    let (mut table, mut a) = (Table::default(), None);
    move |ui: &mut Ui, plan: &mut Plan| {
        let a = a.get_or_insert_with(|| Analysis::new(Arc::new(FakeHeights), &crate::mission::waker(ui.ctx())));
        a.update(plan, None, Rally::Plan, &crate::mission::lengths(ui.ctx()), &crate::mission::waker(ui.ctx()));
        table.ui(ui, plan, Mission, a);
    }
}

#[test]
fn a_cell_is_typed_in() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    h.retype("110", "150", &mut draw);
    h.enter(&mut draw);
    assert_eq!(alts(&h.plan), [100.0, 150.0, 120.0]);
    h.plan.undo(Mission);
    assert_eq!(alts(&h.plan), [100.0, 110.0, 120.0]);
    // Not a number: refused.
    h.idle(&mut draw);
    h.retype("110", "abc", &mut draw);
    h.enter(&mut draw);
    assert_eq!(alts(&h.plan), [100.0, 110.0, 120.0]);
}

#[test]
fn a_legs_length_moves_its_waypoint() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    assert!(h.shows("H → 1") && h.shows("2 → 3"));
    // All three are as long: the last is the one found.
    let leg = h.plan.legs()[2].unwrap();
    h.retype(&format!("{:.0}", leg.dist), "2000", &mut draw);
    h.enter(&mut draw);
    let dist = h.plan.legs()[2].unwrap().dist;
    assert!((dist - 2000.0).abs() < 1.0, "{dist}");
}

#[test]
fn a_row_is_dragged_by_its_number() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    let (from, to) = (h.find("3"), h.find("1") - vec2(0.0, 10.0));
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let none = Modifiers::NONE;
    h.frame(vec![Event::PointerMoved(from)], none, &mut draw);
    h.frame(vec![button(from, true)], none, &mut draw);
    for i in 1..=6 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * i as f32 / 6.0)], none, &mut draw);
    }
    h.frame(vec![button(to, false)], none, &mut draw);
    h.idle(&mut draw);
    assert_eq!(alts(&h.plan), [120.0, 100.0, 110.0]);
}

#[test]
fn a_row_is_moved_and_deleted_by_its_buttons() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    // The last row's.
    h.click("↑", &mut draw);
    assert_eq!(alts(&h.plan), [100.0, 120.0, 110.0]);
    h.click("✕", &mut draw);
    assert_eq!(alts(&h.plan), [100.0, 120.0]);
}

/// Shift+click marks a column's cells in the rows: what is typed in one goes to all.
#[test]
fn a_value_goes_to_all_rows_marked() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    h.click("100", &mut draw);
    h.enter(&mut draw);
    let at = h.find("120");
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::SHIFT,
    };
    h.frame(vec![Event::PointerMoved(at)], Modifiers::SHIFT, &mut draw);
    h.frame(vec![button(true)], Modifiers::SHIFT, &mut draw);
    h.frame(vec![button(false)], Modifiers::SHIFT, &mut draw);
    h.idle(&mut draw);
    assert_eq!(h.plan.selected().len(), 3);
    h.retype("110", "200", &mut draw);
    h.enter(&mut draw);
    assert_eq!(alts(&h.plan), [200.0; 3]);
}

/// Over the cell being edited the wheel steps it, a run of ticks being one undo step.
#[test]
fn the_wheel_steps_the_cell_being_edited() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    let at = h.find("110");
    // Not before it is clicked: the table scrolls.
    h.wheel(at, true, Modifiers::NONE, &mut draw);
    assert_eq!(alts(&h.plan), [100.0, 110.0, 120.0]);
    h.click_at(at, &mut draw);
    h.wheel(at, true, Modifiers::NONE, &mut draw);
    h.wheel(at, true, Modifiers::NONE, &mut draw);
    assert_eq!(alts(&h.plan), [100.0, 112.0, 120.0]);
    h.wheel(at, false, Modifiers::SHIFT, &mut draw);
    assert_eq!(alts(&h.plan), [100.0, 110.0, 120.0]);
    h.wheel(at, true, Modifiers::COMMAND, &mut draw);
    assert_eq!(alts(&h.plan), [100.0, 110.1, 120.0]);
    h.enter(&mut draw);
    h.plan.undo(Mission);
    assert_eq!(alts(&h.plan), [100.0, 110.0, 120.0]);
}

/// A tick moves all cells edited together by as much, keeping what is between them.
#[test]
fn the_wheel_steps_all_rows_marked() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    h.click("100", &mut draw);
    h.enter(&mut draw);
    let at = h.find("120");
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::SHIFT,
    };
    h.frame(vec![Event::PointerMoved(at), button(true)], Modifiers::SHIFT, &mut draw);
    h.frame(vec![button(false)], Modifiers::SHIFT, &mut draw);
    h.idle(&mut draw);
    let at = h.find("110");
    h.click_at(at, &mut draw);
    h.wheel(at, true, Modifiers::NONE, &mut draw);
    h.wheel(at, true, Modifiers::NONE, &mut draw);
    assert_eq!(alts(&h.plan), [102.0, 112.0, 122.0]);
}

/// A cell clicked, or reached with Tab, has its whole value selected: typing replaces it.
#[test]
fn typing_replaces_the_value_of_a_cell_entered() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    let write = |h: &mut Hand, text: &str, draw: &mut dyn FnMut(&mut Ui, &mut Plan)| h.frame(vec![Event::Text(text.into())], Modifiers::NONE, draw);
    h.click("110", &mut draw);
    write(&mut h, "15", &mut draw);
    write(&mut h, "0", &mut draw);
    h.enter(&mut draw);
    assert_eq!(alts(&h.plan), [100.0, 150.0, 120.0]);
    // Stepped with the wheel, it still is.
    let at = h.find("120");
    h.click_at(at, &mut draw);
    h.wheel(at, true, Modifiers::NONE, &mut draw);
    write(&mut h, "9", &mut draw);
    h.enter(&mut draw);
    assert_eq!(alts(&h.plan), [100.0, 150.0, 9.0]);
    // From the longitude to the altitude.
    h.click_at(h.find("100") - vec2(73.0, 0.0), &mut draw);
    let tab = Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![tab], Modifiers::NONE, &mut draw);
    h.idle(&mut draw);
    write(&mut h, "77", &mut draw);
    h.enter(&mut draw);
    assert_eq!(alts(&h.plan), [77.0, 150.0, 9.0]);
}

/// With a runway a column holds the waypoints on its approach, which then sets their legs.
#[test]
fn waypoints_are_held_on_a_runway() {
    let (mut h, mut draw) = (Hand::new(plan()), shown());
    h.idle(&mut draw);
    assert!(!h.shows("Runway"));
    // South of them, landed on southwards.
    h.plan.runway_click((40.99, -87.0));
    h.plan.runway_click((40.98, -87.0));
    h.idle(&mut draw);
    assert!(h.shows("Runway"));
    let uids = [0, 1, 2].map(|i| h.plan.uid(i));
    h.plan.click(Mission, uids[1], false, false);
    h.plan.click(Mission, uids[2], true, false);
    h.idle(&mut draw);
    // The last row's: for both selected ones.
    h.click("–", &mut draw);
    h.idle(&mut draw);
    let name = h.plan.runways()[0].name.clone();
    h.click(&name, &mut draw);
    let held: Vec<_> = h.plan.rows().iter().map(|r| r.runway).collect();
    assert_eq!(held, [None, Some(1), Some(1)]);
    let legs = h.plan.legs().to_vec();
    let by = |attr| [0, 1, 2].map(|i| set_by(&h.plan, i, attr, &legs).is_some());
    assert_eq!(by(LockAttr::Bearing), [false, false, true]);
    assert_eq!(by(LockAttr::Aoc), [false; 3], "no approach angle");
    h.plan.set_runway_angle(1, 0, Some(3.0), None);
    for of in h.plan.ground_asked() {
        h.plan.ground_runway(of, Some(180.0));
    }
    let legs = h.plan.legs().to_vec();
    assert!(set_by(&h.plan, 2, LockAttr::Aoc, &legs).is_some());
}

#[test]
fn a_tangent_entry_is_ticked_and_shown_as_one_row() {
    let mut p = plan();
    p.family = mcs_mission::mission_commands::PLANE;
    let uid = p.uid(1);
    p.set_command(Mission, uid, 18, None);
    let (mut h, mut draw) = (Hand::new(p), shown());
    h.idle(&mut draw);
    assert!(h.shows("Entry"));
    let tick = |h: &Hand| Pos2::new(h.find("Entry").x, h.find("LOITER_TURNS").y);
    let at = tick(&h);
    h.click_at(at, &mut draw);
    h.idle(&mut draw);
    assert_eq!(h.plan.rows().len(), 4);
    assert!(h.shows("2–3") && !h.shows("Item 2"), "one row, both items' numbers");
    let row = h.plan.rows()[2].clone();
    assert!(row.tangent_entry && row.item.command == 18 && h.plan.rows()[1].entry_point);
    // Its altitude is the loiter's.
    h.retype("110", "150", &mut draw);
    h.enter(&mut draw);
    assert_eq!(h.plan.rows()[2].item.z, 150.0);
    let at = tick(&h);
    h.click_at(at, &mut draw);
    assert_eq!(h.plan.rows().len(), 3);
}

/// A waypoint 105 m north of a loiter of 100 m radius with a tangent entry, then two waypoints.
/// With a radius over 105 m there is no entry: a row less.
fn entered() -> Plan {
    let mut p = plan();
    p.family = mcs_mission::mission_commands::PLANE;
    let uids = [0, 1, 2].map(|i| p.uid(i));
    p.edit_point(Some(uids[0]), Some(41.02 + 105.0 / 111_195.0), None, None, None);
    p.set_command(Mission, uids[1], 18, None);
    p.update(Mission, uids[1], None, |m| m.param3 = 100.0);
    p.edit_point(Some(uids[1]), None, None, Some(555.0), None);
    p.set_tangent_entry(&BTreeSet::from([uids[1]]), true);
    let last = p.add_waypoint(41.04, -87.0, true);
    p.edit_point(Some(last), None, None, Some(130.0), None);
    p.unselect_all();
    assert_eq!(p.rows().len(), 5);
    p
}

/// The rows are drawn as they are after the wheel, not as they were before it.
#[test]
fn the_wheel_may_leave_fewer_rows_before_a_survey() {
    let mut p = entered();
    let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
    let v = mcs_planner::survey_rows::new_survey(p.surveys(), area, 100.0, RELATIVE);
    p.edit_surveys(None, |all| all.push(v));
    p.unselect_all();
    let n = p.rows().len();
    assert!(p.rows()[n - 1].survey.is_some(), "it is last");
    let (mut h, mut draw) = (Hand::new(p), shown());
    h.idle(&mut draw);
    let at = Pos2::new(h.find("Radius").x, h.find("LOITER_TURNS").y);
    h.click_at(at, &mut draw);
    for _ in 0..10 {
        h.wheel(at, true, Modifiers::NONE, &mut draw);
    }
    assert_eq!(h.plan.rows().len(), n - 1);
    h.idle(&mut draw);
    assert!(h.shows("SURVEY"));
}

/// What was typed is taken first, and may move the row clicked: it is still the one selected.
#[test]
fn the_row_clicked_is_the_one_selected_after_a_value_typed_removes_a_row() {
    let (mut h, mut draw) = (Hand::new(entered()), shown());
    h.idle(&mut draw);
    let (number, uid) = (h.find("4"), h.plan.uid(3));
    let at = Pos2::new(h.find("Radius").x, h.find("LOITER_TURNS").y);
    h.click_at(at, &mut draw);
    let all = Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    h.frame(vec![all], Modifiers::COMMAND, &mut draw);
    h.frame(vec![Event::Text("300".into())], Modifiers::NONE, &mut draw);
    h.click_at(number, &mut draw);
    assert_eq!(h.plan.rows().len(), 4);
    assert_eq!(h.plan.selected(), &BTreeSet::from([uid]));
}

#[test]
fn a_long_column_name_is_split_where_it_gets_narrowest() {
    let two = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(head_lines("Accept radius (m)"), two("Accept", "radius (m)"));
    assert_eq!(head_lines("Alt (m)"), two("Alt", "(m)"));
    assert_eq!(head_lines("Command"), two("Command", ""));
}
