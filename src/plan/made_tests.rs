//! The rows MCS makes: tangent entries' waypoints, and surveys flown as loiters
//! (src/mission/tangentEntry.test.ts).

use mcs_mission::mission_commands::{COPTER, PLANE};
use mcs_mission::missionfile::{RingOrder, RingTurn, SurveyPattern, SurveySettings};

use super::*;
use crate::mission::radii::mission_radii;
use crate::mission::survey::{SurveyPath, circle_area, default_settings, path_for};
use crate::mission::survey_rows::{new_circle_survey, new_line_survey, new_survey, set_circle, set_line};
use crate::mission::tangent::entry_waypoint;
use crate::mission::terrain_legs::{flown_visits, loiter_arc, loiter_paths};

const M: MissionKind = MissionKind::Mission;
// Meigs Field.
const LAT0: f64 = 41.8586;
const LON0: f64 = -87.6075;
const PER_DEG: f64 = 111_319.49;
type En = [f64; 2];

fn kx() -> f64 {
    PER_DEG * LAT0.to_radians().cos()
}
/// A point `e` m east and `n` m north of LAT0 / LON0.
fn pt(e: f64, n: f64) -> [f64; 2] {
    [LAT0 + n / PER_DEG, LON0 + e / kx()]
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} is not {b}");
}
fn item(command: u16, e: f64, n: f64, p: [f64; 4]) -> MissionItem {
    let [x, y] = pt(e, n);
    let [param1, param2, param3, param4] = p;
    MissionItem {
        command,
        frame: 3,
        param1,
        param2,
        param3,
        param4,
        ..MissionItem::home(x, y, 100.0)
    }
}
fn wp(e: f64, n: f64) -> MissionItem {
    item(16, e, n, [0.0; 4])
}
/// LOITER_TURNS, radius `r` (negative: counter-clockwise).
fn turns(e: f64, n: f64, r: f64) -> MissionItem {
    item(18, e, n, [1.0, 0.0, r, 0.0])
}
fn planned(items: Vec<MissionItem>) -> Plan {
    let mut p = Plan::default();
    p.replace_mission(Mission { home: None, items });
    p
}

impl Plan {
    fn commands(&self) -> Vec<u16> {
        self.rows().iter().map(|r| r.item.command).collect()
    }
    /// Meters east / north of a row.
    fn en(&self, row: usize) -> En {
        let it = &self.rows()[row].item;
        [(it.y - LON0) * kx(), (it.x - LAT0) * PER_DEG]
    }
    fn get(&self, row: usize, field: &str) -> f64 {
        get_field(&self.rows()[row].item, field, self.family).unwrap()
    }
    fn enter(&mut self, rows: &[usize], on: bool) {
        let uids = rows.iter().map(|i| self.uid(*i)).collect();
        self.set_tangent_entry(&uids, on);
    }
    fn change(&mut self, row: usize, f: impl FnOnce(&mut MissionItem)) {
        self.update(M, self.uid(row), None, f);
    }
    fn entries(&self) -> usize {
        self.rows().iter().filter(|r| r.entry_point).count()
    }
    /// The rows of its LOITER_TURNS.
    fn loiters(&self) -> Vec<usize> {
        (0..self.rows().len()).filter(|i| self.rows()[*i].item.command == 18).collect()
    }
    fn radii(&self) -> Vec<f64> {
        self.loiters().iter().map(|i| self.get(*i, "radius")).collect()
    }
}

fn connect(p: &mut Plan, family: u8) {
    p.family = family;
    p.follow_vehicle(Some(family), None);
}

/// A plan of a waypoint and a survey after it.
fn surveyed(before: MissionItem, mut v: Survey, f: impl FnOnce(&mut SurveySettings)) -> Plan {
    let mut p = planned(vec![before]);
    p.select_only(M, p.uid(0));
    (v.settings.alt, v.settings.start) = (120.0, SurveyStart::Corner(0));
    f(&mut v.settings);
    p.edit_surveys(None, |s| s.push(v));
    p
}
fn set(p: &mut Plan, f: impl FnOnce(&mut SurveySettings)) {
    let id = p.surveys()[0].id;
    p.edit_survey(id, None, |v| f(&mut v.settings));
}
fn along(points: &[[f64; 2]], width: f64) -> Survey {
    let mut v = new_line_survey(&[], points.iter().map(|p| pt(p[0], p[1])).collect(), 100.0, 3);
    set_line(&mut v, |l| l.width = width);
    v
}

// ---------------------------------------------------------------- a loiter's own entry

fn entered() -> Plan {
    let mut p = planned(vec![wp(800., 0.), turns(0., 0., 100.), wp(0., 600.)]);
    p.enter(&[1], true);
    p
}

#[test]
fn a_loiter_gets_its_waypoint_before_it_on_the_circle() {
    let mut p = entered();
    assert_eq!(p.commands(), [16, 16, 18, 16]);
    assert!(p.rows()[1].entry_point);
    let [e, n] = p.en(1);
    near(e.hypot(n), 100., 0.5);
    // From the east, clockwise: entered on its south side; counter-clockwise the north, the same row.
    assert!(n < 0.0);
    let uid = p.uid(1);
    p.change(2, |it| it.param3 = -100.0);
    assert!(p.en(1)[1] > 0.0 && p.uid(1) == uid);
}

#[test]
fn it_follows_the_radius_and_the_loiter() {
    let mut p = entered();
    assert_eq!(p.get(1, "acceptRadius"), 50.0);
    p.change(2, |it| it.param3 = 200.0);
    let [e, n] = p.en(1);
    near(e.hypot(n), 200., 0.5);
    assert_eq!((p.get(1, "acceptRadius"), p.get(1, "passRadius")), (100.0, 0.0));
    // Stored in whole meters up to 255.
    assert_eq!(get_field(&entry_waypoint(wp(0., 0.), -600., PLANE), "acceptRadius", PLANE), Some(255.0));
    let [x, y] = pt(0., -300.);
    p.change(2, |it| (it.x, it.y) = (x, y));
    let [e, n] = p.en(1);
    near(e.hypot(n + 300.), 200., 0.5);
}

#[test]
fn it_is_one_row_with_its_loiter() {
    let mut p = entered();
    let loiter = p.uid(2);
    p.select_only(M, loiter);
    assert_eq!(p.selected(), &BTreeSet::from([p.uid(1), loiter]));
    assert_eq!(list_rows(p.rows()), [0..1, 1..3, 3..4]);
    // Moved first (no home here): nothing to enter from; moved back, it has one again.
    p.move_row(M, loiter, false);
    assert_eq!(p.commands(), [18, 16, 16]);
    p.move_row(M, loiter, true);
    assert_eq!(p.commands(), [16, 16, 18, 16]);
    p.delete(M, &BTreeSet::from([loiter]));
    assert_eq!((p.commands(), p.entries()), (vec![16, 16], 0));
    // Picked alone, it takes its loiter along.
    let mut p = entered();
    p.select_only(M, p.uid(1));
    p.delete_selected();
    assert_eq!(p.commands(), [16, 16]);
}

#[test]
fn it_goes_when_turned_off_or_no_longer_a_loiter() {
    let mut p = entered();
    p.enter(&[2], false);
    assert_eq!(p.commands(), [16, 18, 16]);
    p.undo(M);
    assert_eq!(p.commands(), [16, 16, 18, 16]);
    p.set_command(M, p.uid(2), 16, None);
    assert_eq!((p.commands(), p.entries()), (vec![16, 16, 16], 0));
    assert!(p.rows().iter().all(|r| !r.tangent_entry));
}

#[test]
fn it_is_on_the_tangent_to_both_circles_after_a_loiter_left_on_its_own() {
    let mut p = planned(vec![item(18, 1000., 0., [1., 0., 100., 1.]), turns(0., 0., 100.)]);
    p.enter(&[1], true);
    let [e, n] = p.en(1);
    near(e, 0., 0.5);
    near(n, -100., 0.5);
}

#[test]
fn a_loiter_to_alt_takes_none_and_loiter_time_flies_the_vehicles_radius() {
    let mut time = item(19, 0., 1000., [0., 0., 100., 0.]);
    time.z = 250.0;
    let mut p = planned(vec![wp(800., 0.), item(31, 0., 0., [0., 100., 0., 0.]), time]);
    p.enter(&[1, 2], true);
    assert_eq!(p.commands(), [16, 31, 16, 19]);
    assert!(!p.rows()[1].tangent_entry && p.rows()[2].item.z == 250.0);
    let [e, n] = p.en(2);
    near(e.hypot(n - 1000.), 60., 1.);
}

#[test]
fn none_while_the_point_before_is_inside_the_circle() {
    let mut p = planned(vec![wp(20., 0.), turns(0., 0., 100.)]);
    p.enter(&[1], true);
    assert_eq!(p.commands(), [16, 18]);
    assert!(p.rows()[1].tangent_entry);
}

#[test]
fn it_follows_the_vehicle_connected() {
    let mut p = planned(vec![wp(-3000., 0.), item(19, 0., 0., [0.; 4])]);
    p.enter(&[1], true);
    let off = |p: &Plan| p.en(1)[0].hypot(p.en(1)[1]);
    near(off(&p), 60., 0.5);
    p.mark_saved(M, p.revisions()[0]);
    let steps = p.mission.undo.len();
    p.follow_vehicle(Some(PLANE), None);
    assert!(!p.is_dirty());
    p.follow_vehicle(Some(PLANE), Some(150.0));
    near(off(&p), 150., 0.5);
    assert!(p.is_dirty() && p.mission.undo.len() == steps);
    // Another type: none; a lost link changes nothing.
    connect(&mut p, COPTER);
    assert_eq!(p.entries(), 0);
    p.family = PLANE;
    p.follow_vehicle(None, None);
    assert_eq!(p.entries(), 0);
    p.follow_vehicle(Some(PLANE), None);
    assert_eq!(p.entries(), 1);
}

// The only test that picks one: every test shares the settings.
#[test]
fn it_comes_and_goes_with_the_type_picked() {
    let mut p = planned(vec![wp(-3000., 0.), turns(0., 0., 100.)]);
    p.enter(&[1], true);
    let is = |p: &Plan, family, rows| assert_eq!((p.family, FAMILY.get(), p.rows().len()), (family, family, rows));
    p.set_manual_family(COPTER);
    is(&p, COPTER, 2);
    p.undo(M);
    is(&p, PLANE, 3);
    p.redo(M);
    is(&p, COPTER, 2);
    p.set_manual_family(PLANE);
    is(&p, PLANE, 3);
}

#[test]
fn it_is_selected_once_made_and_on_the_circle_flown() {
    let mut p = planned(vec![wp(-3000., 0.), turns(0., 0., 257.)]);
    p.select_only(M, p.uid(1));
    p.enter(&[1], true);
    assert_eq!(p.selected(), &BTreeSet::from([p.uid(1), p.uid(2)]));
    // A large LOITER_TURNS is kept at whole tens of meters.
    near(p.en(1)[0].hypot(p.en(1)[1]), 250., 0.5);
    p.enter(&[2], false);
    assert_eq!(p.selected(), &BTreeSet::from([p.uid(1)]));
}

#[test]
fn made_rows_take_no_locks_and_follow_a_file() {
    let mut p = entered();
    let legs = p.legs();
    assert!(!p.can_lock(1, LockAttr::Pos, &legs) && p.can_lock(2, LockAttr::Pos, &legs));
    assert!(!p.can_lock(2, LockAttr::Dist, &legs) && p.can_lock(3, LockAttr::Dist, &legs));
    // Opened again as saved: one row, and it still follows.
    let mut q = Plan::default();
    q.open(p.file(), None);
    assert_eq!(q.file().mission, p.file().mission);
    q.change(2, |it| it.param3 = -100.0);
    assert!(q.en(1)[1] > 0.0 && q.rows().len() == 4);
    // The unlocked loiter takes its altitude to its waypoint.
    p.change(2, |it| it.z = 42.0);
    assert_eq!(p.rows()[1].item.z, 42.0);
}

// ---------------------------------------------------------------- racetracks and figure 8s

fn racetrack(laps: i32, turn: RingTurn) -> Plan {
    surveyed(wp(-500., -500.), along(&[[0., 0.], [1000., 0.]], 220.), |s| {
        (s.pattern, s.laps, s.turn) = (SurveyPattern::Racetrack, laps, turn);
    })
}

#[test]
fn a_racetrack_is_a_half_turn_at_each_end() {
    let p = racetrack(1, RingTurn::Cw);
    assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16]);
    // Clockwise, west to east: in on the west circle's south side, east along the north, and back.
    for (row, at) in [(1, [0., -110.]), (3, [1000., 110.]), (5, [0., -110.])] {
        near(p.en(row)[0], at[0], 0.5);
        near(p.en(row)[1], at[1], 0.5);
        assert_eq!((p.get(row, "acceptRadius"), p.get(row, "passRadius")), (55.0, 0.0));
    }
    for l in [2, 4] {
        assert_eq!((p.get(l, "turns"), p.get(l, "radius"), p.get(l, "exitTangent")), (0.5, 110.0, 1.0));
        assert_eq!(p.rows()[l].item.z, 120.0);
    }
    let p = racetrack(1, RingTurn::Ccw);
    near(p.en(1)[1], 110., 0.5);
    assert_eq!(p.get(2, "radius"), -110.0);
}

#[test]
fn a_racetrack_follows_a_bent_line() {
    let v = along(&[[0., 0.], [500., 300.], [1000., 0.]], 220.);
    let p = surveyed(wp(-500., -500.), v, |s| s.pattern = SurveyPattern::Racetrack);
    assert_eq!(p.commands(), [16, 16, 18, 16, 16, 18, 16, 16]);
    assert!(p.en(3)[1] > 300.0 && p.en(6)[1] < 300.0);
    // Each bend waypoint 110 m off both stretches of the line.
    let off = |q: En, a: En, b: En| ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])).abs() / (b[0] - a[0]).hypot(b[1] - a[1]);
    for q in [p.en(3), p.en(6)] {
        near(off(q, [0., 0.], [500., 300.]), 110., 0.5);
        near(off(q, [500., 300.], [1000., 0.]), 110., 0.5);
    }
    let [x, y] = p.en(4);
    near((x - 1000.).hypot(y), 110., 0.5);
    near((x - 1000.) * 500. - y * 300., 0., 1.);
    assert!(y > 0.0);
}

#[test]
fn a_racetracks_laps_jump_back_to_its_first_loiter() {
    let p = racetrack(3, RingTurn::Cw);
    assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 177]);
    assert_eq!((p.get(6, "jumpTo"), p.get(6, "repeat")), (3.0, 2.0));
    assert_eq!(racetrack(0, RingTurn::Cw).commands(), [16, 16, 18, 16, 18, 16]);
    let mut p = racetrack(-1, RingTurn::Cw);
    assert_eq!(p.get(6, "repeat"), -1.0);
    // The waypoint moved after the block: its first loiter is row 2 now.
    p.move_row(M, p.uid(0), true);
    assert!(p.rows()[0].survey.is_some());
    assert_eq!(p.get(5, "jumpTo"), 2.0);
}

#[test]
fn a_racetrack_entered_on_a_tangent() {
    let mut p = racetrack(2, RingTurn::Cw);
    set(&mut p, |s| s.tangent_entry = true);
    assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 177, 18, 16]);
    // From the south-west: on the circle's west side, the leg in square to its radius.
    let [x, y] = p.en(1);
    near(x.hypot(y), 110., 0.5);
    near((x + 500.) * x + (y + 500.) * y, 0., 1.);
    assert!(x < 0.0);
    // Round to the north point: 54° of the circle. Every lap after comes in at the loop's own entry.
    assert_eq!((p.get(2, "turns"), p.get(4, "turns"), p.get(6, "jumpTo")), (0.15, 0.5, 3.0));
    near(p.en(5)[1], -110., 0.5);
    // After the last, the rest of the half turn, left straight on from where it was joined.
    near(p.get(7, "turns"), 0.3, 0.011);
    let [ex, ey] = p.en(8);
    near((ex - x).hypot(ey - y), 110. / 3., 0.5);
    set(&mut p, |s| s.tangent_entry = false);
    assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 177]);
    near(p.en(1)[1], -110., 0.5);
    assert_eq!(p.get(2, "turns"), 0.5);
}

#[test]
fn a_racetrack_joined_near_its_exit_flies_the_first_loiter_last() {
    let go = |from: MissionItem, points: &[En], width: f64, laps| {
        surveyed(from, along(points, width), |s| {
            (s.pattern, s.laps, s.tangent_entry) = (SurveyPattern::Racetrack, laps, true);
        })
    };
    let line = [[0., 0.], [1000., 0.]];
    // From due west: joined about 6° before its north point, in along the tangent to the north leg.
    let p = go(wp(-1000., 0.), &line, 220., 1);
    assert_eq!(p.commands(), [16, 16, 16, 18, 16, 18, 16]);
    // Its half turn at the end, back to where it was joined.
    assert_eq!(p.en(6), p.en(1));
    let [x, y] = p.en(1);
    near(y, 110., 0.5);
    assert!((-15.0..0.0).contains(&x));
    near((y * 1000.).abs() / (x + 1000.).hypot(y), 110., 0.5);
    assert_eq!(p.get(1, "acceptRadius"), 55.0);
    // Two laps: that half turn (on to where it was joined), then back to the leg after the start.
    let p = go(wp(-1000., 0.), &line, 220., 2);
    assert_eq!(p.commands(), [16, 16, 16, 18, 16, 18, 177, 16]);
    assert_eq!((p.get(6, "jumpTo"), p.get(6, "repeat")), (3.0, 1.0));
    near(p.get(5, "turns"), 0.48, 0.011);
    assert_eq!(p.en(7), p.en(1));
    assert_eq!(go(wp(-1000., 0.), &line, 220., -1).commands(), [16, 16, 16, 18, 16, 18, 177]);
    // Just past its exit: the same, not nearly all the way round.
    let p = go(wp(-600., 200.), &line, 220., 1);
    assert_eq!(p.commands(), [16, 16, 16, 18, 16, 18, 16]);
    assert_eq!((p.get(5, "turns"), p.en(6)), (0.5, p.en(1)));
    assert!(p.en(1)[0] > 0.0);
    near(p.en(1)[1], 110., 0.5);
    // From close by: round the first loiter, not back to a point behind.
    let far = [[0., 0.], [10000., 0.]];
    let p = go(wp(560., 830.), &far, 2000., 1);
    assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16]);
    near(p.en(1)[0], 600., 3.);
    near(p.en(1)[1], 800., 3.);
    assert_eq!(go(wp(-200., 1400.), &far, 2000., 1).commands(), [16, 16, 16, 18, 16, 18, 16]);
}

fn problem(v: &Survey) -> String {
    let SurveyPath { problem, .. } = path_for(v, None);
    problem.unwrap_or_default()
}

#[test]
fn loiter_tracks_say_why_there_is_no_path() {
    let mut v = along(&[[0., 0.], [100., 0.], [100., 100.]], 300.);
    v.settings.pattern = SurveyPattern::Racetrack;
    for turn in [RingTurn::Cw, RingTurn::Ccw] {
        v.settings.turn = turn;
        assert!(problem(&v).contains("bends too sharply"));
    }
    let mut v = along(&[[0., 0.], [1000., 0.], [1000., 1000.]], 300.);
    v.settings.pattern = SurveyPattern::Racetrack;
    assert_eq!(problem(&v), "");
    for (length, ok) in [(200., false), (300., true)] {
        let mut v = along(&[[0., 0.], [length, 0.]], 220.);
        v.settings.pattern = SurveyPattern::Figure8;
        assert_eq!(problem(&v).is_empty(), ok);
        assert_eq!(surveyed(wp(-500., -500.), v, |_| ()).loiters().is_empty(), !ok);
    }
}

#[test]
fn a_figure_8_turns_opposite_ways() {
    let go = |laps, turn| {
        surveyed(wp(-500., -500.), along(&[[0., 0.], [1000., 0.]], 220.), |s| {
            (s.pattern, s.laps, s.turn) = (SurveyPattern::Figure8, laps, turn);
        })
    };
    let p = go(1, RingTurn::Cw);
    assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16]);
    assert_eq!(p.radii(), [110.0, -110.0]);
    // Round the far side: 180° + 2 asin(2r / 1000) = 205.4°, rounded down.
    assert!([2, 4].iter().all(|l| p.get(*l, "turns") == 0.57 && p.get(*l, "exitTangent") == 1.0));
    near(p.en(1)[0].hypot(p.en(1)[1]), 110., 0.5);
    near((p.en(3)[0] - 1000.).hypot(p.en(3)[1]), 110., 0.5);
    assert!(p.en(1)[1] < -100.0 && p.en(3)[1] < -100.0);
    near(p.en(5)[0], p.en(1)[0], 0.5);
    let p = go(1, RingTurn::Ccw);
    assert!(p.radii() == [-110.0, 110.0] && p.en(1)[1] > 100.0);
    let mut p = go(3, RingTurn::Cw);
    assert_eq!((p.get(6, "jumpTo"), p.get(6, "repeat")), (3.0, 2.0));
    set(&mut p, |s| s.tangent_entry = true);
    assert!((0.01..=0.57).contains(&p.get(2, "turns")));
    near(p.en(1)[0].hypot(p.en(1)[1]), 110., 0.5);
}

#[test]
fn a_figure_8_ends_where_it_was_entered() {
    let go = |from: En, laps, turn| {
        surveyed(wp(from[0], from[1]), along(&[[0., 0.], [1000., 0.]], 220.), |s| {
            (s.pattern, s.laps, s.turn, s.tangent_entry) = (SurveyPattern::Figure8, laps, turn, true);
        })
    };
    let same = |p: &Plan, a: usize, b: usize| (0..2).for_each(|k| near(p.en(a)[k], p.en(b)[k], 0.5));
    for (turn, side) in [(RingTurn::Cw, 1.), (RingTurn::Ccw, -1.)] {
        // Joined near the first loiter's exit, just before it and just past it: straight onto the
        // leg, and that loiter flown at the end.
        for from in [[-1000., 0.], [-600., 200. * side]] {
            let p = go(from, 1, turn);
            assert_eq!(p.commands(), [16, 16, 16, 18, 16, 18, 16]);
            assert_eq!(p.radii(), [-110. * side, 110. * side]);
            assert!((0.45..=0.57).contains(&p.get(5, "turns")));
            same(&p, 6, 1);
            let p = go(from, 3, turn);
            assert_eq!(p.commands(), [16, 16, 16, 18, 16, 18, 177, 16]);
            assert_eq!((p.get(6, "jumpTo"), p.get(6, "repeat")), (3.0, 2.0));
            same(&p, 7, 1);
            assert_eq!(go(from, -1, turn).commands(), [16, 16, 16, 18, 16, 18, 177]);
        }
        // Joined partway round it: the rest of it at the end, left straight on from there.
        let p = go([-500., -500. * side], 1, turn);
        assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 18, 16]);
        near(p.get(2, "turns") + p.get(6, "turns"), 0.52, 0.02);
        let ([x, y], [ex, ey]) = (p.en(1), p.en(7));
        near((ex - x).hypot(ey - y), 110. / 3., 0.5);
        near((ex - x) * x + (ey - y) * y, 0., 20.);
        let p = go([-500., -500. * side], 3, turn);
        assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 177, 18, 16]);
        assert_eq!(p.get(6, "jumpTo"), 3.0);
    }
}

#[test]
fn a_lap_joined_just_past_its_start_ends_there_with_no_loiter() {
    for pattern in [SurveyPattern::Racetrack, SurveyPattern::Figure8] {
        for (turn, side) in [(RingTurn::Cw, 1.), (RingTurn::Ccw, -1.)] {
            let go = |deg: f64, laps| {
                // On the tangent to the west circle that far round from the loop's own entry.
                let start = if pattern == SurveyPattern::Figure8 { -(0.22f64.asin()) } else { 0.0 };
                let (sin, cos) = (start + deg.to_radians()).sin_cos();
                let from = [-110. * sin + 1000. * cos, side * (-110. * cos - 1000. * sin)];
                surveyed(wp(from[0], from[1]), along(&[[0., 0.], [1000., 0.]], 220.), |s| {
                    (s.pattern, s.laps, s.turn, s.tangent_entry) = (pattern, laps, turn, true);
                })
            };
            for deg in [6., 18., 34.] {
                let p = go(deg, 1);
                assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 16], "{pattern:?} {turn:?} {deg}");
                let ([x, y], [ex, ey]) = (p.en(1), p.en(6));
                near(x.hypot(y), 110., 0.5);
                near((ex - x).hypot(ey - y), 110. / 3., 0.5);
                near((ex - x) * x + (ey - y) * y, 0., 20.);
                assert_eq!(go(deg, 3).commands(), [16, 16, 18, 16, 18, 16, 177, 16]);
                assert_eq!(go(deg, -1).commands(), [16, 16, 18, 16, 18, 16, 177]);
            }
            // Farther round: a loiter. At its own entry, or before it: the lap is whole.
            assert_eq!(go(40., 1).commands(), [16, 16, 18, 16, 18, 16, 18, 16]);
            for deg in [0., -20.] {
                assert_eq!(go(deg, 1).commands(), [16, 16, 18, 16, 18, 16], "{pattern:?} {turn:?} {deg}");
            }
        }
    }
}

#[test]
fn a_closing_turn_is_drawn_only_where_it_is_flown() {
    // Joined at, or a few degrees from, the first loiter's exit: the last waypoint is on its circle.
    for (pattern, turn, side) in [
        (SurveyPattern::Racetrack, RingTurn::Cw, 1.),
        (SurveyPattern::Racetrack, RingTurn::Ccw, -1.),
        (SurveyPattern::Figure8, RingTurn::Cw, 1.),
        (SurveyPattern::Figure8, RingTurn::Ccw, -1.),
    ] {
        for n in [0., 60., 110., 130., 200.] {
            let p = surveyed(wp(-1000., n * side), along(&[[0., 0.], [1000., 0.]], 220.), |s| {
                (s.pattern, s.turn, s.tangent_entry) = (pattern, turn, true);
            });
            let paths = loiter_paths(p.rows(), PLANE, &mission_radii(p.rows(), PLANE, &|_| None));
            let visits = flown_visits(None, p.rows(), &[], &paths, None);
            assert_eq!(paths.len(), 2);
            for (row, l) in &paths {
                assert!(loiter_arc(l, &visits).is_some(), "{pattern:?} {turn:?} from {n}: row {row} is a whole circle");
            }
        }
    }
}

// ---------------------------------------------------------------- loops

fn loops(points: &[En], width: f64, f: impl FnOnce(&mut SurveySettings)) -> Plan {
    surveyed(wp(-900., -500.), along(points, width), |s| {
        (s.pattern, s.loiter_turns, s.spacing) = (SurveyPattern::Loops, true, 300.0);
        f(s);
    })
}
const STRAIGHT: [En; 2] = [[0., 0.], [600., 0.]];

#[test]
fn a_planes_loops_are_loiters() {
    for (turn, side) in [(RingTurn::Cw, 100.), (RingTurn::Ccw, -100.)] {
        let p = loops(&STRAIGHT, 200., |s| s.turn = turn);
        assert_eq!(p.commands(), [16, 16, 18, 16, 18, 16, 18, 16]);
        for k in 0..3 {
            let [e, n] = p.en(1 + 2 * k);
            near(e, 300. * k as f64, 0.5);
            near(n, side, 0.5);
            let l = 2 + 2 * k;
            near(p.en(l)[1], 0., 0.5);
            assert_eq!((p.get(l, "radius"), p.get(l, "exitTangent"), p.get(l, "turns")), (side, 1.0, 0.95));
        }
        near(p.en(7)[0], 700., 0.5);
        near(p.en(7)[1], side, 0.5);
        // 45° to the left at the second of three loops.
        let p = loops(&[[0., 0.], [300., 0.], [513., 213.]], 200., |s| s.turn = turn);
        near(p.get(p.loiters()[1], "turns"), if side > 0. { 0.83 } else { 1. }, 0.006);
        let at = p.loiters()[2];
        let ([ex, ey], [cx, cy]) = (p.en(at - 1), p.en(at));
        near((ex - cx).hypot(ey - cy), 100., 0.5);
        near((ex - cx + ey - cy) * 212.13, 0., 300.);
    }
    let p = loops(&[[0., 0.], [505., 0.], [505., 505.]], 200., |s| s.spacing = 1000.0);
    assert_eq!(p.commands(), [16, 16, 18, 16, 16, 18, 16]);
    near(p.en(3)[0], 405., 0.5);
    near(p.en(3)[1], 100., 0.5);
}

#[test]
fn loops_take_an_entry_a_margin_and_other_vehicles() {
    let p = loops(&STRAIGHT, 200., |s| (s.tangent_entry, s.cam_dist) = (true, 20.0));
    assert_eq!(p.commands(), [16, 16, 206, 18, 16, 18, 16, 18, 16, 206]);
    let [x, y] = p.en(1);
    near(x.hypot(y), 100., 0.5);
    near((x + 900.) * x + (y + 500.) * y, 0., 1.);
    // With no path, they keep their rows.
    let mut p = loops(&STRAIGHT, 200., |s| s.margin = 20.0);
    near(p.en(1)[1], 80., 0.5);
    let before = p.commands();
    set(&mut p, |s| s.margin = 500.0);
    assert_eq!(p.commands(), before);
    connect(&mut p, COPTER);
    set(&mut p, |s| s.margin = 0.0);
    assert_eq!(p.commands(), [16; 1 + 3 * 9]);
}

// ---------------------------------------------------------------- rings and spirals

fn round(radius: f64, f: impl FnOnce(&mut SurveySettings)) -> Plan {
    let mut v = new_circle_survey(&[], pt(0., 0.), 100.0, 3);
    set_circle(&mut v, |c| c.radius = radius);
    assert_eq!(v.area, circle_area(&v.circle.unwrap()));
    v.settings = default_settings(100.0, 3);
    surveyed(wp(-900., -500.), v, |s| {
        (s.loiter_turns, s.spacing, s.pattern) = (true, 50.0, SurveyPattern::Concentric);
        f(s);
    })
}
const WAYS: [(RingTurn, RingOrder); 4] = [
    (RingTurn::Cw, RingOrder::Inward),
    (RingTurn::Cw, RingOrder::Outward),
    (RingTurn::Ccw, RingOrder::Inward),
    (RingTurn::Ccw, RingOrder::Outward),
];

#[test]
fn rings_are_a_loiter_each() {
    let p = round(250., |_| ());
    assert_eq!(p.radii(), [250., 200., 150., 100.]);
    assert!(p.loiters().iter().all(|l| p.en(*l)[0].hypot(p.en(*l)[1]) < 0.5));
    // Tighter than WP_LOITER_RAD's 60 m: waypoints.
    let inner = p.loiters()[3] + 2..p.rows().len();
    assert!(inner.len() >= 8);
    inner.for_each(|i| near(p.en(i)[0].hypot(p.en(i)[1]), 50., 0.5));
    let p = round(250., |s| (s.rings, s.turn) = (RingOrder::Outward, RingTurn::Ccw));
    assert_eq!(p.radii(), [-100., -150., -200., -250.]);
    assert_eq!(p.commands()[1..9], [16; 8]);
}

#[test]
fn a_straight_leg_touching_the_smaller_joins_two_rings() {
    for (turn, rings) in WAYS {
        let p = round(400., |s| (s.spacing, s.turn, s.rings) = (80.0, turn, rings));
        let at = p.loiters();
        assert!(at.len() > 3);
        for w in at.windows(2) {
            let r = p.get(w[1], "radius").abs();
            let [ex, ey] = p.en(w[1] - 1);
            near(ex.hypot(ey), r, 1.);
            if rings == RingOrder::Inward {
                let [px, py] = p.en(w[1] - 2);
                near(((ex - px) * ex + (ey - py) * ey) / r, 0., 1.);
                assert_eq!((ex - px) * ey - (ey - py) * ex > 0.0, turn == RingTurn::Cw);
            } else {
                assert_eq!(w[1] - w[0], 2);
            }
        }
    }
}

#[test]
fn a_spiral_is_half_circles_joined_end_to_end() {
    for (turn, rings) in WAYS {
        for (radius, spacing) in [(250., 50.), (237., 33.), (900., 140.)] {
            let p = round(radius, |s| {
                (s.pattern, s.spacing, s.turn, s.rings) = (SurveyPattern::Spiral, spacing, turn, rings);
            });
            let ls: Vec<(f64, En)> = p.loiters().iter().map(|l| (p.get(*l, "radius").abs(), p.en(*l))).collect();
            assert!(ls.len() > 3);
            for (r, [x, y]) in &ls {
                // ArduPlane's whole meters, or tens of them; not out over the edge.
                assert!(r % (if *r > 255. { 10. } else { 1. }) == 0. && *r >= 60.);
                assert!(r + x.hypot(*y) <= radius + 1.);
            }
            for w in ls.windows(2) {
                let ((a, p), (b, q)) = (w[0], w[1]);
                near((q[0] - p[0]).hypot(q[1] - p[1]), (a - b).abs(), 1.);
                near((a - b).abs(), spacing / 2., if radius > 255. { 20.5 } else { 2.5 });
            }
        }
    }
}

#[test]
fn each_ring_leaves_toward_a_waypoint_reached_at_once() {
    for pattern in [SurveyPattern::Spiral, SurveyPattern::Concentric] {
        let mut p = round(250., |s| s.pattern = pattern);
        for l in p.loiters() {
            let ([cx, cy], [x, y], r) = (p.en(l), p.en(l + 1), p.get(l, "radius"));
            let ahead = ((x - cx).hypot(y - cy).powi(2) - r * r).sqrt();
            near(ahead, r / 3., 1.);
            assert!(p.get(l + 1, "acceptRadius") > ahead && p.get(l, "exitTangent") == 1.0);
        }
        set(&mut p, |s| s.tangent_entry = true);
        let [x, y] = p.en(1);
        near(x.hypot(y), 250., 0.5);
        near((x + 900.) * x + (y + 500.) * y, 0., 1.);
    }
    let p = round(900., |s| s.spacing = 100.0);
    let l = p.loiters()[0];
    let [x, y] = p.en(l + 1);
    assert!(p.get(l + 1, "acceptRadius") > (x.hypot(y).powi(2) - 900f64.powi(2)).sqrt());
}

#[test]
fn rings_too_wide_or_tight_and_other_vehicles_are_waypoints() {
    let widest = |p: &Plan| {
        (1..p.rows().len())
            .map(|i| p.en(i))
            .map(|[e, n]| e.hypot(n))
            .filter(|r| *r < 1e5)
            .fold(0.0, f64::max)
    };
    let p = round(3000., |s| s.spacing = 100.0);
    assert_eq!(p.radii()[..2], [2500., 2400.]);
    assert!(widest(&p) > 2999.0);
    let p = round(5000., |s| (s.pattern, s.spacing) = (SurveyPattern::Spiral, 200.0));
    assert!(p.radii().iter().all(|r| *r <= 2550.0) && widest(&p) > 4999.0);
    // 262.5 m is kept as 260 m.
    let p = round(400., |s| {
        (s.pattern, s.rings, s.turn_radius) = (SurveyPattern::Spiral, RingOrder::Outward, 261.0)
    });
    assert!(p.radii().iter().all(|r| *r >= 261.0));
    let p = round(50., |s| (s.pattern, s.spacing) = (SurveyPattern::Spiral, 10.0));
    assert!(p.loiters().is_empty() && p.rows().len() > 10);
    assert_eq!(round(250., |s| s.turn_radius = 120.0).loiters().len(), 3);
    assert_eq!(round(250., |s| s.loiter_turns = false).loiters().len(), 0);
    let square = [[-300., -300.], [300., -300.], [300., 300.], [-300., 300.]].map(|p| pt(p[0], p[1])).to_vec();
    let p = surveyed(wp(-900., -500.), new_survey(&[], square, 100.0, 3), |s| {
        (s.pattern, s.loiter_turns, s.spacing) = (SurveyPattern::Concentric, true, 50.0);
    });
    assert!(p.loiters().is_empty());
    // Choosing the vehicle type makes them again for it.
    let mut p = round(250., |_| ());
    connect(&mut p, COPTER);
    assert!(p.loiters().is_empty());
    connect(&mut p, PLANE);
    assert_eq!(p.loiters().len(), 4);
}

// ---------------------------------------------------------------- the turns between lines

/// Lines north and south over an area `width` wide, 600 m long, its north edge slanted.
fn lines(spacing: f64, width: f64, f: impl FnOnce(&mut SurveySettings)) -> Plan {
    let area = [[0., 0.], [width, 0.], [width, 600. - width / 3.], [0., 600.]].map(|p| pt(p[0], p[1])).to_vec();
    surveyed(wp(-900., -500.), new_survey(&[], area, 100.0, 3), |s| {
        (s.loiter_turns, s.spacing) = (true, spacing);
        f(s);
    })
}

#[test]
fn between_lines_half_a_circle_as_wide_as_the_gap() {
    let p = lines(150., 600., |_| ());
    assert_eq!(p.commands()[..6], [16, 16, 16, 18, 16, 16]);
    let at = p.loiters();
    assert_eq!(p.radii(), [75., -75., 75., -75.]);
    for (k, i) in at.into_iter().enumerate() {
        let (c, met, next, x) = (p.en(i), p.en(i - 1), p.en(i + 1), 150. * k as f64);
        near(met[0], x, 1.);
        near(met[1], c[1], 1.);
        near(c[0], x + 75., 1.);
        assert!((if k % 2 == 1 { next[1] - c[1] } else { c[1] - next[1] }) > 37.0);
    }
}

#[test]
fn a_teardrop_where_the_plane_cant_turn_that_tight() {
    let p = lines(30., 150., |_| ());
    assert_eq!(p.commands()[..7], [16, 16, 16, 16, 18, 16, 16]);
    assert_eq!(p.loiters().len(), 5);
    for i in p.loiters() {
        let (c, met, next, out) = (p.en(i), p.en(i - 1), p.en(i + 1), p.en(i - 2));
        assert_eq!(p.get(i, "radius").abs(), 60.0);
        near((met[0] - c[0]).hypot(met[1] - c[1]), 60., 1.);
        near(c[0] + 60., next[0], 1.);
        // The leg out to it runs along the circle there, to the side away from the next line.
        near(((met[0] - out[0]) * (met[0] - c[0]) + (met[1] - out[1]) * (met[1] - c[1])) / 60., 0., 1.);
        assert!(met[0] < out[0]);
    }
}

#[test]
fn lines_turn_by_their_own_radius_and_keep_every_line() {
    let mut p = lines(150., 600., |s| s.loiter_turns = false);
    assert_eq!(p.commands(), [16; 1 + 2 * 5]);
    // Under half the gap: the half circle stays; over it: a teardrop that wide.
    for (radius, flown) in [(70., 75.), (90., 90.)] {
        set(&mut p, |s| (s.loiter_turns, s.turn_radius) = (true, radius));
        assert_eq!(p.radii().iter().map(|r| r.abs()).collect::<Vec<_>>(), [flown; 4]);
    }
    let n = p.rows().len();
    set(&mut p, |s| s.spacing = 0.1);
    set(&mut p, |s| s.alt = 45.0);
    assert!(p.rows().len() == n && p.rows()[1..].iter().all(|r| r.item.z == 45.0));
    let v = along(&[[0., 0.], [500., 0.], [900., 300.]], 100.);
    let p = surveyed(wp(-900., -500.), v, |s| (s.loiter_turns, s.spacing) = (true, 50.0));
    assert_eq!(p.commands()[1..], [16, 16, 16, 16, 18, 16, 16, 16, 16, 18, 16, 16, 16]);
    assert_eq!(lines(300., 700., |_| ()).commands(), [16; 1 + 2 * 3]);
    let p = lines(150., 600., |s| (s.pattern, s.cam_dist) = (SurveyPattern::Crosshatch, 20.0));
    assert_eq!(p.commands().iter().filter(|c| **c == 206).count(), 2);
}
