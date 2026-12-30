//! The mission's line on the 3D maps as the vehicle flies it: the Mission Graph's route
//! (`super::profile`), so loiter circles are at their altitude and joined and left where the plane
//! does (src/panels/map3d/flownPath.ts).
//!
//! - Each leg is drawn once: a loop flown again repeats legs already drawn, and a loiter a jump
//!   comes back to is drawn again only when it is joined elsewhere.
//! - A LOITER_TO_ALT climbs or descends in as many turns as that takes: at the plane's most climb
//!   (TECS_CLMB_MAX) or sink rate (TECS_SINK_MAX) at its cruise airspeed (AIRSPEED_CRUISE,
//!   TRIM_ARSPD_CM before it); until those are read, a turn per 500 ft. A rough model (TECS may
//!   climb slower), not a flight simulation.

use std::collections::HashSet;
use std::f64::consts::TAU;

use mcs_mission::MissionItem;
use mcs_mission::mav_cmd;

use super::analysis::Analysis;
use super::fallbacks::{Lookup, slope_min};
use super::geo::{LatLon, bearing_deg, destination, distance_m};
use super::ground_check::GroundAt;
use super::jumps::JumpLine;
use super::leg_path::LegPath;
use super::profile::{ProfilePoint, RouteLeg, RouteProfile, route_legs, route_profile};
use super::radii::LoiterDirection;
use super::terrain_legs::{LoiterPath, LoiterPaths, VehicleModel};
use crate::plan::{Item, TERRAIN};

/// Farther (m) than this from its sample, a point worked out isn't on that leg (a copter's spline):
/// the sample is drawn. Samples are up to ~8 m off, on the grid the ground is looked up on.
const OFF_GRID_M: f64 = 12.0;
/// Climbed or descended in a turn while the plane's rates aren't known: 500 ft.
const TURN_HEIGHT_DEFAULT_M: f64 = 152.4;
/// A turn has a point about this often (m), at least 32 in all.
const SPIRAL_STEP_M: f64 = 30.0;

/// A place, and its altitude (m MSL).
pub type Point = (LatLon, f64);

#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    /// The row whose leg this is; None: a loiter's turns, a jump, the return.
    pub leg: Option<usize>,
    /// Of the route's legs.
    of: usize,
    /// It goes on from the end of the piece before, which is its first point.
    pub joined: bool,
    pub points: Vec<Point>,
}

/// Height (m) a turn of a `radius` m circle climbs or descends.
fn turn_height(radius: f64, up: bool, param: Lookup) -> f64 {
    let positive = |v: Option<f64>| v.filter(|v| *v > 0.0);
    let rate = positive(param(if up { "TECS_CLMB_MAX" } else { "TECS_SINK_MAX" }));
    let speed = positive(param("AIRSPEED_CRUISE")).or_else(|| positive(param("TRIM_ARSPD_CM").map(|cm| cm / 100.0)));
    rate.zip(speed).map_or(TURN_HEIGHT_DEFAULT_M, |(rate, speed)| rate * TAU * radius / speed)
}

/// The mission's line; None without home. `ground` (m MSL) is only asked when a waypoint follows it;
/// where it isn't known (yet) the line is drawn as if it were as high as home.
pub fn flown_path(
    home: Option<&MissionItem>,
    rows: &[Item],
    rally: &[Item],
    family: u8,
    a: &Analysis,
    ground: &dyn Fn(LatLon) -> Option<f64>,
) -> Option<Vec<Piece>> {
    let param = |n: &str| a.param(n);
    let vehicle = VehicleModel { family, param: &param, rally };
    let legs = route_legs(home, rows, &a.jumps, &a.loiters, a.leg_path, Some(&vehicle));
    let home_alt = legs.first()?.a.alt;
    let slope_min = slope_min(family, &param);
    let follows = legs.iter().any(|l| l.a.frame == TERRAIN || l.b.frame == TERRAIN);
    let look = |p: LatLon| match follows {
        true => GroundAt::Height(ground(p).unwrap_or(home_alt)),
        false => GroundAt::Missing,
    };
    let profile = route_profile(legs, Some(home_alt), &look, slope_min, &|_| None);
    Some(pieces(&profile, rows, &a.loiters, &param))
}

/// The same line in pieces without a gap, each with whether its altitudes are known. A leg over ground
/// that isn't known at some point of it is at a guessed one, as it is drawn. None without home.
#[allow(clippy::too_many_arguments)]
pub fn known_path(
    home: Option<&MissionItem>,
    rows: &[Item],
    rally: &[Item],
    family: u8,
    path: LegPath,
    jumps: &[JumpLine],
    loiters: &LoiterPaths,
    param: Lookup,
    ground: &dyn Fn(LatLon) -> GroundAt,
) -> Option<Vec<(bool, Vec<Point>)>> {
    let vehicle = VehicleModel { family, param, rally };
    let legs = route_legs(home, rows, jumps, loiters, path, Some(&vehicle));
    let home_alt = legs.first()?.a.alt;
    let slope_min = slope_min(family, param);
    // Not between two known ones either, where it is still loading.
    let sure = |p: LatLon| ground(p).height().map_or(GroundAt::Missing, GroundAt::Height);
    let drawn = |p: LatLon| GroundAt::Height(ground(p).height().unwrap_or(home_alt));
    let mut known = vec![true; legs.len()];
    for p in route_profile(legs.clone(), Some(home_alt), &sure, slope_min, &|_| None).points {
        *known.get_mut(p.leg)? &= p.alt.is_some();
    }
    let profile = route_profile(legs, Some(home_alt), &drawn, slope_min, &|_| None);
    let mut out: Vec<(bool, Vec<Point>)> = Vec::new();
    for p in pieces(&profile, rows, loiters, param) {
        let sure = known.get(p.of).copied().unwrap_or(false);
        match out.last_mut() {
            Some((k, line)) if p.joined && *k == sure && line.last() == p.points.first() => line.extend(p.points.iter().skip(1)),
            _ => out.push((sure, p.points)),
        }
    }
    Some(out)
}

/// Not drawn: what was drawn already, and where the altitude isn't known.
fn pieces(profile: &RouteProfile, rows: &[Item], loiters: &LoiterPaths, param: Lookup) -> Vec<Piece> {
    let RouteProfile { legs, points, .. } = profile;
    let mut out: Vec<Piece> = Vec::new();
    let mut drawn = HashSet::new();
    // The line can go on from the last piece's end.
    let mut open = false;
    let mut n = 0;
    for (li, leg) in legs.iter().enumerate() {
        let first = n;
        n += points.iter().skip(n).take_while(|p| p.leg == li).count();
        let bits = |p: LatLon| [p.0.to_bits(), p.1.to_bits()];
        let end = if leg.lap { [0; 2] } else { bits(leg.b.at) };
        if !drawn.insert((leg.lap, leg.from, leg.to, bits(leg.a.at), end, leg.curve_id)) {
            open = false;
            continue;
        }
        // The profile leaves out a first sample that is the last leg's end.
        let flown = points.get(first.saturating_sub(1)..n).unwrap_or_default();
        let mut line: Vec<(LatLon, Option<f64>)> = flown.iter().map(|q| (exact(profile, q, loiters), q.alt)).collect();
        let to = rows.get(leg.to).filter(|r| leg.lap && r.item.command == mav_cmd::NAV_LOITER_TO_ALT);
        if let Some((l, to)) = loiters.get(&leg.to).zip(to) {
            // A Terrain one holds its height over the ground below it.
            let terrain = to.item.frame == TERRAIN;
            let samples = flown.iter().map(|p| ((p.s - leg.s0).max(0.0), p.ground));
            let samples: Vec<(f64, Option<f64>)> = samples.filter(|_| terrain).collect();
            if let Some(turns) = spiral(&line, leg, l, param, terrain.then_some(&samples)) {
                line = turns;
            }
        }
        let own = (!leg.lap && leg.jump.is_none() && !leg.rtl).then_some(leg.to);
        for run in line.chunk_by(|a, b| a.1.is_some() == b.1.is_some()) {
            let points: Vec<Point> = run.iter().filter_map(|p| Some((p.0, p.1?))).collect();
            if points.is_empty() {
                open = false;
                continue;
            }
            out.push(Piece {
                leg: own,
                of: li,
                joined: open,
                points,
            });
            open = true;
        }
    }
    out.retain(|p| p.points.len() > 1);
    out
}

/// Where a point of the route really is: along its leg's line or round its circle, by its
/// distance from the leg's start. Its sample is on the grid: a line through those zigzags.
fn exact(p: &RouteProfile, q: &ProfilePoint, loiters: &LoiterPaths) -> LatLon {
    let Some(leg) = p.legs.get(q.leg) else { return q.at };
    let s = q.s - leg.s0;
    let at = match loiters.get(&leg.to).filter(|_| leg.lap) {
        Some(l) => on_circle(l, leg, s / l.circle.radius),
        None if leg.length() > 0.0 => leg.path.point(leg.a.at, leg.b.at, (s / leg.length()).clamp(0.0, 1.0)),
        None => leg.a.at,
    };
    if distance_m(at, q.at) > OFF_GRID_M { q.at } else { at }
}

/// This far (radians) round from where the circle is joined.
fn on_circle(l: &LoiterPath, lap: &RouteLeg, angle: f64) -> LatLon {
    let c = &l.circle;
    let way = if c.direction == Some(LoiterDirection::Ccw) { -1.0 } else { 1.0 };
    destination(c.at, bearing_deg(c.at, lap.a.at) + way * angle.to_degrees(), c.radius)
}

/// The ground at the sample nearest `s` (m along the lap).
fn ground_near(samples: &[(f64, Option<f64>)], s: f64) -> Option<f64> {
    let k = samples.partition_point(|q| q.0 < s);
    let near = [k.checked_sub(1), Some(k)].into_iter().flatten().filter_map(|k| samples.get(k));
    near.min_by(|a, b| (a.0 - s).abs().total_cmp(&(b.0 - s).abs()))?.1
}

/// A LOITER_TO_ALT's lap as the turns it climbs or descends, then on to where it is left, at its
/// altitude. `terrain`: the ground along the lap; the height over it then changes steadily.
fn spiral(
    lap: &[(LatLon, Option<f64>)],
    leg: &RouteLeg,
    l: &LoiterPath,
    param: Lookup,
    terrain: Option<&Vec<(f64, Option<f64>)>>,
) -> Option<Vec<(LatLon, Option<f64>)>> {
    let (start, target) = (lap.first()?.1?, lap.last()?.1?);
    let r = l.circle.radius;
    if r.is_nan() || r <= 0.0 {
        return None;
    }
    let ground = |s: f64| terrain.map_or(Some(0.0), |t| ground_near(t, s));
    let (from, to) = (ground(0.0)?, ground(leg.length())?);
    // Every turn ends over the ground it started over.
    let rise = (target - to) - (start - from);
    let turns = (rise.abs() / turn_height(r, rise > 0.0, param) - 1e-9).ceil().clamp(1.0, 500.0);
    let climb = turns * TAU;
    let total = climb + leg.length() / r - TAU;
    let n = (32.0 * turns).max(total * r / SPIRAL_STEP_M).ceil().min(50_000.0) as usize;
    let point = |k: usize| {
        let angle = total * k as f64 / n as f64;
        let along = if angle < climb { angle % TAU } else { TAU + angle - climb };
        let up = (start - from) + rise * (angle / climb.min(total)).min(1.0);
        (on_circle(l, leg, angle), ground(along * r).map(|g| g + up))
    };
    Some((0..=n).map(point).collect())
}

#[cfg(test)]
mod tests {
    use super::super::terrain_legs::fixtures::*;
    use super::*;
    use mcs_mission::mission_commands::PLANE;

    const FLAT: &dyn Fn(LatLon) -> f64 = &|_| 0.0;

    fn fly(rows: &[Item], jumps: &[JumpLine], loiters: &LoiterPaths, param: Lookup, ground: &dyn Fn(LatLon) -> f64) -> Vec<Piece> {
        let legs = route_legs(Some(&home()), rows, jumps, loiters, LegPath::GreatCircle, None);
        let profile = route_profile(legs, Some(200.0), &|p| GroundAt::Height(ground(p)), None, &|_| None);
        pieces(&profile, rows, loiters, param)
    }
    fn all(p: &[Piece]) -> Vec<Point> {
        p.iter().flat_map(|p| p.points.clone()).collect()
    }
    /// How often round `c` it goes at `r`.
    fn turns(points: &[Point], c: LatLon, r: f64) -> f64 {
        let on: Vec<LatLon> = points.iter().map(|p| p.0).filter(|p| (distance_m(*p, c) - r).abs() < 1.0).collect();
        on.windows(2).map(|w| distance_m(w[0], w[1])).sum::<f64>() / (TAU * r)
    }
    /// A waypoint, a 100 m loiter to an altitude, a waypoint east of it.
    fn climbing(from: f64, to: f64, frame: u8) -> ([Item; 3], LoiterPaths) {
        let rows = [
            item(16, 40.02, -87.0, from, frame),
            item(31, 40.03, -87.0, to, frame),
            item(16, 40.03, -86.988, to, frame),
        ];
        let loiters = paths(&[circle(&rows, 1, 100.0)], true);
        (rows, loiters)
    }

    #[test]
    fn a_loiter_to_altitude_climbs_in_as_many_turns_as_it_takes() {
        // 700 m, a turn per 152.4 m: 5, and a quarter or so to the exit.
        let (rows, loiters) = climbing(100.0, 800.0, 3);
        let slow = fly(&rows, &[], &loiters, &|_| None, FLAT);
        near(turns(&all(&slow), rows_at(&rows, 1), 100.0), 5.75, 0.05);
        // 5 m/s at 25 m/s: 126 m a turn.
        let rate = |n: &str| match n {
            "TECS_CLMB_MAX" => Some(5.0),
            "AIRSPEED_CRUISE" => Some(25.0),
            _ => None,
        };
        let fast = fly(&rows, &[], &loiters, &rate, FLAT);
        near(turns(&all(&fast), rows_at(&rows, 1), 100.0), 6.75, 0.05);
        // One line, without a jump in it, never down again.
        let line = all(&fast);
        assert!(fast.iter().skip(1).all(|p| p.joined));
        assert!(line.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-6));
        near(line.last().unwrap().1, 1000.0, 1e-6);
        let turning = fast.iter().find(|p| p.leg.is_none()).unwrap();
        assert!(turning.points.windows(2).all(|w| distance_m(w[0].0, w[1].0) < 35.0));
    }

    fn rows_at(rows: &[Item], k: usize) -> LatLon {
        (rows[k].item.x, rows[k].item.y)
    }

    #[test]
    fn over_the_ground_each_turn_follows_it() {
        let slope = |p: LatLon| 1000.0 + (p.1 + 87.0) * 50_000.0;
        let (rows, loiters) = climbing(50.0, 400.0, TERRAIN);
        let line = all(&fly(&rows, &[], &loiters, &|_| None, &slope));
        let c = rows_at(&rows, 1);
        let on: Vec<Point> = line.into_iter().filter(|p| (distance_m(p.0, c) - 100.0).abs() < 1.0).collect();
        // 350 m: 3 turns, whatever the ground does.
        near(turns(&on, c, 100.0), 3.75, 0.05);
        let over: Vec<f64> = on.iter().map(|p| p.1 - slope(p.0)).collect();
        assert!(over.iter().all(|h| (40.0..410.0).contains(h)));
        near(*over.last().unwrap(), 400.0, 10.0);
    }

    struct NoGround;
    impl mcs_map::terrain_source::GroundSource for NoGround {
        fn lookup(&self, _: f64, _: f64) -> mcs_map::srtm::Terrain {
            mcs_map::srtm::Terrain::Missing
        }
    }

    /// Legs over terrain not loaded yet are drawn above home's height, without a gap.
    #[test]
    fn over_unknown_ground_the_line_goes_on() {
        let rows = [wp(40.01, -87.0, 100.0), item(16, 40.02, -87.0, 107.0, TERRAIN), wp(40.03, -87.0, 100.0)];
        let a = Analysis::new(std::sync::Arc::new(NoGround), &Default::default());
        let home = home();
        let line = |ground: Option<f64>| flown_path(Some(&home), &rows, &[], PLANE, &a, &|_| ground).unwrap();
        let line = all(&line(None));
        near(line.iter().map(|p| p.1).fold(f64::MIN, f64::max), home.z + 107.0, 1e-6);
        near(distance_m(line[0].0, line.last().unwrap().0), distance_m((home.x, home.y), (40.03, -87.0)), 1.0);
    }

    /// The same line, but its altitudes are said to be known only where the ground is.
    #[test]
    fn a_leg_over_unknown_ground_is_a_guess() {
        let rows = [
            wp(40.01, -87.0, 100.0),
            wp(40.02, -87.0, 100.0),
            item(16, 40.03, -87.0, 107.0, TERRAIN),
            wp(40.04, -87.0, 100.0),
            wp(40.05, -87.0, 100.0),
        ];
        let line = |ground: &dyn Fn(LatLon) -> GroundAt| {
            known_path(
                Some(&home()),
                &rows,
                &[],
                PLANE,
                LegPath::GreatCircle,
                &[],
                &LoiterPaths::new(),
                &|_| None,
                ground,
            )
            .unwrap()
        };
        let of = |l: &[(bool, Vec<Point>)]| l.iter().map(|l| l.0).collect::<Vec<_>>();
        assert_eq!(of(&line(&|_| GroundAt::Height(200.0))), [true]);
        let part = line(&|p| {
            if p.0 > 40.025 && p.0 < 40.026 {
                GroundAt::Loading
            } else {
                GroundAt::Height(200.0)
            }
        });
        assert_eq!(of(&part), [true, false, true]);
        assert_eq!(part[0].1.last(), part[1].1.first());
        near(part[2].1[0].0.0, 40.03, 1e-4);
        assert!(
            known_path(None, &rows, &[], PLANE, LegPath::GreatCircle, &[], &LoiterPaths::new(), &|_| None, &|_| {
                GroundAt::Missing
            })
            .is_none()
        );
    }

    #[test]
    fn a_plain_loiter_is_once_round_and_legs_are_straight() {
        let rows = [item(18, 40.02, -86.97, 100.0, 3), wp(40.05, -86.97, 100.0)];
        let line = fly(&rows, &[], &paths(&[circle(&rows, 0, 300.0)], false), &|_| None, FLAT);
        near(turns(&all(&line), rows_at(&rows, 0), 300.0), 1.0, 0.02);
        let leg = &line[0].points;
        let (a, b) = (leg[0].0, leg[leg.len() - 1].0);
        for (p, _) in leg {
            let t = distance_m(a, *p) / distance_m(a, b);
            assert!(distance_m(*p, crate::geo::great_circle_point(a, b, t)) < 0.1);
        }
    }

    #[test]
    fn a_loop_is_drawn_once() {
        let rows = [
            wp(40.01, -87.0, 100.0),
            wp(40.01, -86.99, 100.0),
            wp(40.0, -86.99, 100.0),
            cmd(177),
            wp(39.99, -87.0, 100.0),
        ];
        let line = fly(&rows, &[jump(&rows, 3, 2, 0)], &LoiterPaths::new(), &|_| None, FLAT);
        let legs: Vec<Option<usize>> = line.iter().map(|p| p.leg).collect();
        assert_eq!(legs, [Some(0), Some(1), Some(2), None, Some(4)]);
        assert!(!line[4].joined);
    }
}
