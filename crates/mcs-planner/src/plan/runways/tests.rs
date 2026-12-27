use super::*;
use crate::runway::{along, length, on_centerline};
use MissionKind::Mission as M;

/// A runway landed on heading 090, 1.1 km long, at 40°N.
fn draw(p: &mut Plan) -> u32 {
    p.runway_click((40.0, -87.0));
    p.runway_click((40.0, -86.987));
    p.runways().last().unwrap().id
}

fn add(p: &mut Plan, lat: f64, lon: f64) -> Uid {
    p.add_waypoint(lat, lon, true)
}

fn add_at(p: &mut Plan, m: f64) -> Uid {
    let at = on_centerline(&p.runways()[0], m);
    add(p, at.0, at.1)
}

fn it(p: &Plan, uid: Uid) -> Item {
    p.rows()[p.row_of(uid).unwrap()].clone()
}

fn z(p: &Plan, uid: Uid) -> f64 {
    it(p, uid).item.z
}

fn far(p: &Plan, uid: Uid) -> f64 {
    along(&p.runways()[0], it(p, uid).at())
}

/// How far (m) a waypoint is from the extended centerline.
fn off(p: &Plan, uid: Uid) -> f64 {
    let r = &p.runways()[0];
    geo::distance_m(on_centerline(r, far(p, uid)), it(p, uid).at())
}

fn hold(p: &mut Plan, uids: &[Uid], id: Option<u32>) -> bool {
    p.hold_on_approach(&uids.iter().copied().collect(), id)
}

fn lock(p: &mut Plan, uid: Uid, l: LockAttr, on: bool) {
    p.set_lock(&BTreeSet::from([uid]), l, on);
}

#[track_caller]
fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() < by, "{a}, not {b}");
}

fn tan(deg: f64) -> f64 {
    deg.to_radians().tan()
}

#[test]
fn two_clicks_draw_one() {
    let mut p = Plan::default();
    p.runway_click((40.0, -87.0));
    p.runway_click((40.0, -87.0)); // on the threshold: still waiting for the far end
    assert!(p.runways().is_empty() && p.runway_drawing().is_some());
    p.runway_click((40.0, -86.987));
    assert!(p.runway_drawing().is_none() && p.is_unsaved() && !p.doc(M).dirty);
    assert_eq!((p.runways()[0].id, p.runways()[0].name.as_str()), (1, "RWY 09/27"));
    p.undo();
    assert!(p.runways().is_empty());
    p.redo();
    assert_eq!(p.runways().len(), 1);
}

#[test]
fn its_name_follows_its_heading() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let name = |p: &Plan, i: usize| p.runways()[i].name.clone();
    p.reverse_runway(id);
    assert_eq!(name(&p, 0), "RWY 09/27");
    p.reverse_runway(id);
    p.set_runway_heading(id, 356.0, None); // 4° west declination: 360 magnetic
    assert_eq!(name(&p, 0), "RWY 18/36");
    p.undo();
    assert_eq!(name(&p, 0), "RWY 09/27");
    let second = draw(&mut p);
    assert_eq!(name(&p, 1), "RWY 09/27 (2)");
    p.set_runway_length(second, 500.0, None);
    assert_eq!(name(&p, 1), "RWY 09/27 (2)");
    p.rename_runway(id, "Grass strip");
    p.set_runway_heading(id, 200.0, None);
    assert_eq!(name(&p, 0), "Grass strip");
    near(runway::heading(&p.runways()[0]), 200.0, 1e-6);
    assert!(!p.set_runway_length(id, 0.0, None));
}

#[test]
fn a_held_waypoint_slides_along() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let a = add(&mut p, 40.002, -87.03);
    assert!(hold(&mut p, &[a], Some(id)));
    assert!(off(&p, a) < 0.02);
    near(geo::distance_m((40.002, -87.03), it(&p, a).at()), 222.4, 1.0);
    p.drag_point(Some(a), 40.01, -87.05, 1);
    assert!(off(&p, a) < 0.02);
    near(it(&p, a).item.y, -87.05, 1e-3);
    // Moved with others by hand too.
    let b = add(&mut p, 40.02, -87.06);
    p.select_many(M, [a, b], false);
    p.shift_selected(0.01, -0.01, 2);
    assert!(off(&p, a) < 0.02);
    near(it(&p, a).item.y, -87.06, 1e-3);
    near(it(&p, b).item.x, 40.03, 1e-9);
    // Free again: it goes where it is put.
    hold(&mut p, &[a], None);
    p.drag_point(Some(a), 40.01, -87.05, 3);
    near(it(&p, a).item.x, 40.01, 1e-9);
}

#[test]
fn waypoints_go_with_the_runway() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let all = [-87.04, -87.02, -87.0].map(|lon| add(&mut p, 40.0, lon));
    hold(&mut p, &all, Some(id));
    lock(&mut p, all[2], LockAttr::Aoc, true);
    lock(&mut p, all[1], LockAttr::Dist, true);
    let was = all.map(|u| far(&p, u));
    assert!(p.move_runway_end(id, 1, (40.009, -86.99), None));
    assert!(p.move_runway_end(id, 0, (40.001, -87.002), None));
    for (u, was) in all.into_iter().zip(was) {
        assert!(off(&p, u) < 0.02);
        near(far(&p, u), was, 0.1);
    }
    // Landed the other way: the approach is at the other end.
    let r = p.runways()[0].clone();
    p.reverse_runway(id);
    assert_eq!(runway::ends(&p.runways()[0]), [(r.end_lat, r.end_lon), (r.lat, r.lon)]);
    near(far(&p, all[0]), was[0], 0.1);
    p.undo();
    assert_eq!(p.runways()[0], r);
    near(far(&p, all[0]), was[0], 0.1);
}

#[test]
fn past_the_far_end_it_keeps_that_distance() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let l = length(&p.runways()[0]);
    let a = add_at(&mut p, l + 900.0);
    hold(&mut p, &[a], Some(id));
    p.set_runway_length(id, 2000.0, None);
    near(far(&p, a), 2900.0, 0.1);
}

#[test]
fn a_dragged_end_is_one_step_and_drifts_nothing() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let a = add(&mut p, 40.0, -87.05);
    hold(&mut p, &[a], Some(id));
    let (before, was, r) = (it(&p, a), far(&p, a), p.runways()[0].clone());
    for k in 1..=200 {
        p.move_runway_end(id, 1, (40.0 + f64::from(k) * 1e-4, -86.987), Some(7));
    }
    p.end_live();
    near(far(&p, a), was, 0.1);
    p.undo();
    assert_eq!((it(&p, a), &p.runways()[0]), (before, &r));
}

#[test]
fn a_locked_position_refuses() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let a = add(&mut p, 40.002, -87.03);
    lock(&mut p, a, LockAttr::Pos, true);
    assert!(!hold(&mut p, &[a], Some(id)) && it(&p, a).runway.is_none());
    lock(&mut p, a, LockAttr::Pos, false);
    hold(&mut p, &[a], Some(id));
    lock(&mut p, a, LockAttr::Pos, true);
    let revision = p.revision;
    assert!(!p.move_runway_end(id, 1, (40.009, -86.99), None));
    assert_eq!(p.revision, revision);
    // Its name is in the reason: no padlock shows that lock.
    p.said.clear();
    lock(&mut p, a, LockAttr::Pos, false);
    assert!(!p.edit_point(Some(a), Some(40.1), Some(-87.03), None, None));
    assert!(p.said.last().unwrap().1.contains("RWY 09/27's approach"));
}

#[test]
fn unlock_and_delete_free_them() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let (a, b) = (add(&mut p, 40.0, -87.03), add(&mut p, 40.0, -87.02));
    hold(&mut p, &[a, b], Some(id));
    p.clear_locks(&BTreeSet::from([a]));
    assert_eq!((it(&p, a).runway, it(&p, b).runway), (None, Some(id)));
    let at = it(&p, b).at();
    p.remove_runway(id);
    assert!(p.runways().is_empty());
    assert_eq!((it(&p, b).runway, it(&p, b).at()), (None, at));
    p.undo();
    assert_eq!(it(&p, b).runway, Some(id));
}

/// Home at 100 m, two held waypoints, 3° down to 120 m above sea level at the threshold.
fn glide() -> (Plan, u32, Uid, Uid) {
    let mut p = Plan::default();
    let id = draw(&mut p);
    p.set_home(40.01, -87.0, Some(100.0), None);
    let (a, b) = (add(&mut p, 40.0, -87.04), add(&mut p, 40.0, -87.02));
    hold(&mut p, &[a, b], Some(id));
    assert!(p.set_runway_angle(id, 0, Some(3.0), None));
    assert!(p.set_runway_height_frame(id, 0, ABSOLUTE));
    assert!(p.set_runway_height(id, 0, 120.0, None));
    (p, id, a, b)
}

/// How far (m) a waypoint is above the glide path to a threshold at `elev` (above sea level).
fn high(p: &Plan, uid: Uid, elev: f64) -> f64 {
    z(p, uid) + 100.0 - elev - tan(3.0) * (-far(p, uid)).max(0.0)
}

/// The path the 3D map draws is the one held waypoints are on, whatever frame its height is in.
#[test]
fn the_glide_path_above_sea_level() {
    let (mut p, id, a, _) = glide();
    let on_path = |p: &Plan| {
        let g = p.glide_path(&p.runways()[0], 0).unwrap();
        near(g.alt + g.tan * (g.at - far(p, a)), z(p, a) + 100.0, 0.02);
        g.alt
    };
    near(on_path(&p), 120.0, 1e-9);
    assert!(p.set_runway_height_frame(id, 0, RELATIVE));
    assert!(p.set_runway_height(id, 0, 15.0, None));
    near(on_path(&p), 115.0, 1e-9);
    assert!(p.glide_path(&p.runways()[0], 1).is_none(), "no angle set for the far end");
}

#[test]
fn on_the_glide_path() {
    let (mut p, id, a, b) = glide();
    near(high(&p, a, 120.0), 0.0, 0.02);
    near(high(&p, b, 120.0), 0.0, 0.02);
    let was = z(&p, a);
    p.drag_point(Some(a), 40.0, -87.06, 1);
    assert!(z(&p, a) > was + 50.0);
    assert!(p.move_runway_end(id, 1, (40.009, -86.99), None));
    for u in [a, b] {
        near(high(&p, u, 120.0), 0.0, 0.02);
        assert!(off(&p, u) < 0.02);
    }
    // An altitude typed slides it to where the path is that high; past the threshold it is level.
    assert!(p.edit_point(Some(a), None, None, Some(80.0), None));
    near(z(&p, a), 80.0, 1e-6);
    near(-far(&p, a), 60.0 / tan(3.0), 0.5);
    let c = add_at(&mut p, 400.0);
    hold(&mut p, &[c], Some(id));
    near(z(&p, c), 20.0, 0.01);
}

#[test]
fn it_follows_home_and_the_frame() {
    let (mut p, id, a, b) = glide();
    let amsl = z(&p, a) + 100.0;
    p.set_home(40.01, -87.0, Some(70.0), None);
    near(z(&p, a), amsl - 70.0, 0.05);
    p.update(M, b, None, |it| it.frame = ABSOLUTE);
    near(z(&p, b), 120.0 + tan(3.0) * -far(&p, b), 0.05);
    p.set_runway_angle(id, 0, None, None);
    assert!(p.edit_point(Some(a), None, None, Some(80.0), None));
    assert!(-far(&p, a) > 3000.0);
}

#[test]
fn locks_refuse_another_angle() {
    let (mut p, id, a, _) = glide();
    lock(&mut p, a, LockAttr::Alt, true);
    lock(&mut p, a, LockAttr::Pos, true);
    assert!(!p.set_runway_angle(id, 0, Some(5.0), None));
    assert_eq!(p.runways()[0].approach.angle, Some(3.0));
}

#[test]
fn its_elevation_in_every_frame() {
    let (mut p, id, a, _) = glide();
    let mut r = p.runways()[0].clone();
    r.approach.ground = Some(105.0);
    p.put_runway(r, None, false);
    let was = z(&p, a);
    for (frame, height) in [(RELATIVE, 20.0), (TERRAIN, 15.0), (ABSOLUTE, 120.0)] {
        assert!(p.set_runway_height_frame(id, 0, frame));
        let a_ = &p.runways()[0].approach;
        assert_eq!((a_.height_frame, a_.height), (Some(frame), Some(height)));
        near(z(&p, a), was, 0.01);
    }
    p.set_runway_height_frame(id, 0, TERRAIN);
    p.set_runway_height(id, 0, 0.0, None);
    near(high(&p, a, 105.0), 0.0, 0.02);
}

#[test]
fn each_end_has_its_own() {
    let (mut p, id, a, b) = glide();
    let l = length(&p.runways()[0]);
    let c = add_at(&mut p, l + 1000.0);
    p.update(M, c, None, |it| it.z = 77.0);
    hold(&mut p, &[c], Some(id));
    near(z(&p, c), 77.0, 1e-9); // no angle on that side: free
    p.set_runway_height_frame(id, 1, RELATIVE);
    p.set_runway_height(id, 1, 10.0, None);
    let was = [z(&p, a), z(&p, b)];
    assert!(p.set_runway_angle(id, 1, Some(6.0), None));
    near(z(&p, c), 10.0 + tan(6.0) * 1000.0, 0.05);
    assert_eq!([z(&p, a), z(&p, b)], was);
    // Dragged across the runway, it is on the other end's path.
    let q = on_centerline(&p.runways()[0], -1500.0);
    p.drag_point(Some(c), q.0, q.1, 1);
    p.end_live();
    near(high(&p, c, 120.0), 0.0, 0.02);
    // An altitude below this end's path is refused, not found on the other side.
    assert!(!p.edit_point(Some(c), None, None, Some(15.0), None));
    near(far(&p, c), -1500.0, 0.5);
    p.reverse_runway(id);
    let r = &p.runways()[0];
    assert_eq!((r.approach.angle, r.far.as_ref().unwrap().angle), (Some(6.0), Some(3.0)));
    near(z(&p, c), 10.0 + tan(6.0) * 1500.0, 0.05);
}

#[test]
fn it_leads_to_the_aim_point() {
    let (mut p, id, a, _) = glide();
    let l = length(&p.runways()[0]);
    let c = add_at(&mut p, l + 1000.0);
    hold(&mut p, &[c], Some(id));
    p.set_runway_height_frame(id, 1, ABSOLUTE);
    p.set_runway_height(id, 1, 120.0, None);
    p.set_runway_angle(id, 1, Some(3.0), None);
    let aims = [
        (RunwayAim::Quarter, 0.25),
        (RunwayAim::Third, 1.0 / 3.0),
        (RunwayAim::Half, 0.5),
        (RunwayAim::End, 1.0),
        (RunwayAim::Start, 0.0),
    ];
    for (aim, share) in aims {
        assert!(p.set_runway_aim(id, 0, aim) && p.set_runway_aim(id, 1, aim));
        near(z(&p, a) - 20.0, tan(3.0) * (share * l - far(&p, a)), 0.05);
        near(z(&p, c) - 20.0, tan(3.0) * (1000.0 + share * l), 0.05);
    }
}

#[test]
fn a_landing_goes_to_the_aim_point() {
    let (mut p, id, _, b) = glide();
    let l = length(&p.runways()[0]);
    p.set_runway_aim(id, 0, RunwayAim::Third);
    let c = add(&mut p, 40.004, -86.98); // drawn past the far end, but flown to from the west
    p.update(M, c, None, |it| it.command = 21);
    hold(&mut p, &[c], Some(id));
    let on_aim = |p: &Plan, share: f64| {
        near(far(p, c), share * l, 0.05);
        assert!(off(p, c) < 0.02);
        near(z(p, c), 20.0, 0.05);
    };
    on_aim(&p, 1.0 / 3.0);
    assert!(p.held_on(&p.runways()[0]).iter().all(|h| h.end == 0));
    // Past the middle it is still this end's.
    p.set_runway_aim(id, 0, RunwayAim::End);
    on_aim(&p, 1.0);
    p.set_runway_aim(id, 0, RunwayAim::Half);
    on_aim(&p, 0.5);
    let q = on_centerline(&p.runways()[0], 200.0);
    p.drag_point(Some(c), q.0, q.1, 1);
    p.end_live();
    p.set_runway_aim(id, 0, RunwayAim::Quarter);
    near(far(&p, c), 200.0, 0.1);
    // A held waypoint made a landing goes there too, in one undo step.
    let was = it(&p, b);
    p.update(M, b, None, |it| it.command = 21);
    near(far(&p, b), l / 4.0, 0.05);
    p.undo();
    assert_eq!(it(&p, b), was);
}

/// The ground at the aim point is asked for, again when that moves, in the step that needed it.
#[test]
fn from_the_ground() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    p.set_home(40.01, -87.0, Some(100.0), None);
    let a = add(&mut p, 40.0, -87.04);
    hold(&mut p, &[a], Some(id));
    let was = z(&p, a);
    assert!(p.ground_asked().is_empty());
    p.set_runway_angle(id, 0, Some(3.0), None);
    let asked = p.ground_asked();
    assert_eq!(asked, [(id, 0, (40.0, -87.0))]);
    p.ground_runway(asked[0], Some(150.0));
    near(high(&p, a, 150.0), 0.0, 0.02);
    assert!(p.ground_asked().is_empty());
    p.move_runway_end(id, 0, (40.0, -87.001), None);
    p.ground_runway(asked[0], Some(1.0)); // the old place: not taken
    let asked = p.ground_asked();
    p.ground_runway(asked[0], Some(90.0));
    near(high(&p, a, 90.0), 0.0, 0.02);
    p.undo();
    assert_eq!(p.runways()[0].approach.ground, Some(150.0));
    p.undo();
    assert_eq!((z(&p, a), p.runways()[0].approach.angle), (was, None));
    // Not known: asked for once, until the angle is set again.
    p.set_runway_angle(id, 0, Some(3.0), None);
    let asked = p.ground_asked();
    p.ground_runway(asked[0], None);
    assert!(p.ground_asked().is_empty() && p.said.last().unwrap().1.contains("isn't known"));
    p.set_runway_angle(id, 0, Some(4.0), None);
    assert_eq!(p.ground_asked().len(), 1);
}

#[test]
fn no_home_needed_when_both_are_from_it() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let a = add(&mut p, 40.0, -87.04);
    hold(&mut p, &[a], Some(id));
    p.set_runway_height_frame(id, 0, RELATIVE);
    p.set_runway_angle(id, 0, Some(3.0), None);
    near(z(&p, a), tan(3.0) * -far(&p, a), 0.05);
}

#[test]
fn kept_in_the_file() {
    let mut p = Plan::default();
    let id = draw(&mut p);
    let a = add(&mut p, 40.0, -87.03);
    hold(&mut p, &[a], Some(id));
    p.update(M, a, None, |it| it.param1 = 2.0);
    let f = p.file();
    let mut q = Plan::default();
    q.open(f.clone(), None);
    assert_eq!((q.runways(), q.rows()[0].runway), (p.runways(), Some(id)));
    // A file whose runway is missing: held on none.
    q.open(PlanFile { runways: Vec::new(), ..f }, None);
    assert_eq!(q.rows()[0].runway, None);
}
