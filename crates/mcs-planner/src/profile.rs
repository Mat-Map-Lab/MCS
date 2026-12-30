//! The mission as a profile along its route, for the Mission Graph: every leg sampled over the
//! ground, the altitude the autopilot aims for at each sample, and what the graphs are drawn from
//! (src/mission/profile.ts). The ground comes in as a function.
//!
//! The route is the list as flown with each DO_JUMP taken once; each loiter circle is flown once
//! round, a leg of its own, on to the exit point when it has one.

use mcs_mission::MissionItem;
use mcs_mission::mav_cmd;

use super::geo::{LatLon, distance_m, home_set};
use super::ground_check::GroundAt;
use super::jumps::JumpLine;
use super::leg_path::LegPath;
use super::terrain_legs::*;
use crate::plan::{ABSOLUTE, Item, TERRAIN};

#[derive(Clone, PartialEq, Debug)]
pub struct RouteLeg {
    /// The row it starts at (None: home) and goes to.
    pub from: Option<usize>,
    pub to: usize,
    pub a: LegEnd,
    pub b: LegEnd,
    pub samples: Vec<Sample>,
    /// Meters along the route where it starts.
    pub s0: f64,
    /// Flown as a straight climb or descent (`leg_is_sloped`).
    pub sloped: bool,
    /// A plane takes a small descent on it at once (ALT_SLOPE_MIN).
    pub slope_drop: bool,
    /// A DO_JUMP's leg: the DO_JUMP's row.
    pub jump: Option<usize>,
    /// The leg back after a RETURN_TO_LAUNCH.
    pub rtl: bool,
    /// A lap of a loiter circle (from and to the loiter).
    pub lap: bool,
    /// A LOITER_TO_ALT's lap: starts at the altitude the leg in ended at.
    pub from_arrival: bool,
    /// A spline's (`curve_id`), as the ground marks name it.
    pub curve_id: Option<u64>,
    /// How any other goes.
    pub path: LegPath,
}

impl RouteLeg {
    pub fn length(&self) -> f64 {
        self.samples.last().map_or(0.0, |q| q.s)
    }
}

/// The route's legs as flown, home first; none without home.
pub fn route_legs(
    home: Option<&MissionItem>,
    rows: &[Item],
    jumps: &[JumpLine],
    loiters: &LoiterPaths,
    path: LegPath,
    vehicle: Option<&VehicleModel>,
) -> Vec<RouteLeg> {
    let mut out: Vec<RouteLeg> = Vec::new();
    if home_set(home).is_none() {
        return out;
    }
    let mut s0 = 0.0;
    for v in flown_visits(home, rows, jumps, loiters, path, vehicle) {
        let Some(it) = rows.get(v.to).map(|r| &r.item) else { continue };
        // Home counts as on the ground (the vehicle takes off from it).
        let from_ground = v.from.is_none_or(|f| rows.get(f).is_some_and(|r| is_ground_end(r.item.command)));
        let slope_drop = match v.rtl {
            true => !v.b.hold && v.b.frame != TERRAIN,
            false => !is_ground_end(it.command) && !from_ground && it.frame != TERRAIN,
        };
        let leg = RouteLeg {
            from: v.from,
            to: v.to,
            a: v.a,
            b: v.b,
            samples: v.samples(),
            s0,
            sloped: leg_is_sloped(it),
            slope_drop,
            jump: v.jump,
            rtl: v.rtl,
            lap: false,
            from_arrival: false,
            curve_id: v.curve.as_deref().map(curve_id),
            path,
        };
        s0 += leg.length();
        out.push(leg);
        let (Some(l), Some(bearing)) = (loiters.get(&v.to), v.bearing) else {
            continue;
        };
        // As far round as it is flown; on to the exit point.
        let c = &l.circle;
        let lap = RouteLeg {
            from: Some(v.to),
            to: v.to,
            a: v.b,
            b: v.leave,
            samples: arc_samples(c.at, c.radius, bearing, l.sweep(v.exit, bearing)),
            s0,
            sloped: false,
            slope_drop: false,
            jump: None,
            rtl: false,
            lap: true,
            from_arrival: it.command == mav_cmd::NAV_LOITER_TO_ALT,
            curve_id: None,
            path,
        };
        s0 += lap.length();
        out.push(lap);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ProfilePoint {
    /// Meters along the route.
    pub s: f64,
    pub at: LatLon,
    /// Ground (m MSL); None while not known.
    pub ground: Option<f64>,
    /// The altitude the autopilot aims for (m MSL); None when it can't be placed (a Terrain end
    /// over unknown ground, Relative without home).
    pub alt: Option<f64>,
    /// Index into `legs`.
    pub leg: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ProfileWaypoint {
    /// None: home.
    pub row: Option<usize>,
    pub s: f64,
    /// Change of heading there (degrees, + right); None at the ends.
    pub turn: Option<f64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct RouteProfile {
    pub legs: Vec<RouteLeg>,
    pub points: Vec<ProfilePoint>,
    pub waypoints: Vec<ProfileWaypoint>,
    /// Meters.
    pub length: f64,
    pub home_alt: Option<f64>,
    pub status: GroundStatus,
}

/// The ground under every sample of the route, one list for all legs. Where it is still being
/// looked up: `near`'s, else between the known samples either side, so a drag opens no gaps. Ground
/// with no data stays a gap.
fn route_ground(legs: &[RouteLeg], ground: &dyn Fn(LatLon) -> GroundAt, near: &dyn Fn(LatLon) -> Option<f64>) -> (Vec<Option<f64>>, GroundStatus) {
    let mut status = GroundStatus::Ok;
    let samples: Vec<(f64, LatLon)> = legs.iter().flat_map(|l| l.samples.iter().map(|q| (l.s0 + q.s, q.at))).collect();
    let mut pending = Vec::new();
    let mut look = |(n, (_, at)): (usize, &(f64, LatLon))| match ground(*at) {
        GroundAt::Height(h) => Some(h),
        GroundAt::Missing => {
            status = GroundStatus::Missing;
            None
        }
        GroundAt::Loading => {
            status = status.max(GroundStatus::Loading);
            let h = near(*at);
            if h.is_none() {
                pending.push(n);
            }
            h
        }
    };
    let known: Vec<Option<f64>> = samples.iter().enumerate().map(&mut look).collect();
    let height = |k: usize| Some((samples.get(k)?.0, (*known.get(k)?)?));
    let mut out = known.clone();
    // The known samples either side of each pending one; both only ever move forward.
    let (mut before, mut after, mut seen) = (None, 0, 0);
    for n in pending {
        while seen < n {
            before = height(seen).or(before);
            seen += 1;
        }
        after = after.max(n);
        while known.get(after) == Some(&None) {
            after += 1;
        }
        let (Some(out), Some((s, _))) = (out.get_mut(n), samples.get(n)) else {
            continue;
        };
        *out = match (before, height(after)) {
            (Some((s0, h0)), Some((s1, h1))) if s1 > s0 => Some(h0 + (h1 - h0) * (s - s0) / (s1 - s0)),
            (a, b) => a.or(b).map(|(_, h)| h),
        };
    }
    (out, status)
}

/// The profile of `legs`. `slope_min`: a plane's ALT_SLOPE_MIN (None: not a plane); `near`: the
/// ground already known next to a point, drawn while its own is looked up (`Ground::near`).
pub fn route_profile(
    legs: Vec<RouteLeg>,
    home_alt: Option<f64>,
    ground: &dyn Fn(LatLon) -> GroundAt,
    slope_min: Option<f64>,
    near: &dyn Fn(LatLon) -> Option<f64>,
) -> RouteProfile {
    let (g, status) = route_ground(&legs, ground, near);
    let mut points: Vec<ProfilePoint> = Vec::with_capacity(g.len());
    let mut g = g.into_iter();
    for (li, leg) in legs.iter().enumerate() {
        let lg: Vec<Option<f64>> = leg.samples.iter().map(|_| g.next().flatten()).collect();
        // A held approach is flown at its start's altitude: only the ground there matters.
        let placed = match leg.b.hold {
            true => leg.a.frame != TERRAIN || lg.first().is_some_and(Option::is_some),
            false => leg.a.frame != TERRAIN && leg.b.frame != TERRAIN || !lg.contains(&None),
        };
        // A LOITER_TO_ALT's lap starts where the leg in ended.
        let a = match leg.from_arrival {
            true => points.last().and_then(|p| p.alt).map(|alt| LegEnd::new(leg.a.at, alt, ABSOLUTE)),
            false => Some(leg.a),
        };
        let filled: Vec<f64> = lg.iter().map(|h| h.unwrap_or(0.0)).collect();
        let mut z = a.filter(|_| placed).and_then(|a| flown_profile(&a, &leg.b, &leg.samples, &filled, home_alt));
        if let Some(z) = z.as_mut().filter(|_| leg.slope_drop) {
            drop_small_descent(z, slope_min);
        }
        // A leg's first sample is the last one's end: kept only for the first leg, or where the
        // altitude jumps there (a plane taking a small descent at once): a step, not a slope.
        let prev = points.last().map(|p| p.alt);
        for (k, (q, ground)) in leg.samples.iter().zip(lg).enumerate() {
            let alt = z.as_ref().and_then(|z| z.get(k).copied());
            if k == 0 && prev.is_some_and(|p| p.zip(alt).is_none_or(|(p, a)| (a - p).abs() < 1e-6)) {
                continue;
            }
            points.push(ProfilePoint {
                s: leg.s0 + q.s,
                at: q.at,
                ground,
                alt,
                leg: li,
            });
        }
    }
    let mut waypoints: Vec<ProfileWaypoint> = legs
        .first()
        .map(|l| ProfileWaypoint {
            row: l.from,
            s: 0.0,
            turn: None,
        })
        .into_iter()
        .collect();
    let turn = |a: &RouteLeg, b: &RouteLeg| {
        let turn = b.path.bearing(b.a.at, b.b.at) - a.path.bearing(a.a.at, a.b.at);
        (turn + 540.0) % 360.0 - 180.0
    };
    // A loiter's waypoint is where the leg in reaches it; its turn is to the leg leaving the circle.
    for (li, leg) in legs.iter().enumerate().filter(|(_, l)| !l.lap) {
        let next = legs.iter().skip(li + 1).find(|l| !l.lap);
        waypoints.push(ProfileWaypoint {
            row: Some(leg.to),
            s: leg.s0 + leg.length(),
            turn: next.map(|n| turn(leg, n)),
        });
    }
    RouteProfile {
        length: points.last().map_or(0.0, |p| p.s),
        legs,
        points,
        waypoints,
        home_alt,
        status,
    }
}

// ---------------------------------------------------------------- what the graphs show

impl RouteProfile {
    /// Height above the ground (m) at each point.
    pub fn height_above_ground(&self) -> Vec<Option<f64>> {
        self.points.iter().map(|q| Some(q.alt? - q.ground?)).collect()
    }

    /// The climb angle (degrees, + climbing) at each point, over SLOPE_WINDOW_M centered on it,
    /// within its leg. None on legs not flown as a slope and where the altitude is unknown.
    pub fn climb_angles(&self) -> Vec<Option<f64>> {
        let pts = &self.points;
        let mut out = vec![None; pts.len()];
        let known = |k: usize| pts.get(k).filter(|p| p.alt.is_some());
        let mut end = 0;
        for (li, leg) in self.legs.iter().enumerate() {
            let ours = |k: usize| pts.get(k).is_some_and(|p| p.leg == li);
            // From its own first point where the altitude steps there, else the last one's end.
            let mut start = end;
            let steps = pts.get(start).zip(pts.get(start + 1)).is_some_and(|(p, next)| next.s == p.s);
            if steps && ours(start + 1) && !ours(start) {
                start += 1;
            }
            end = start;
            while ours(end + 1) {
                end += 1;
            }
            if !leg.sloped || pts.is_empty() {
                continue;
            }
            let half = SLOPE_WINDOW_M / 2.0;
            for k in if ours(start) { start } else { start + 1 }..=end {
                let (Some(p), Some(out)) = (known(k), out.get_mut(k)) else { continue };
                let before = |i: usize| i.checked_sub(1).filter(|i| *i >= start).and_then(|i| Some((i, known(i)?)));
                let after = |j: usize| Some(j + 1).filter(|j| *j <= end).and_then(|j| Some((j, known(j)?)));
                let (mut from, mut to) = ((k, p), (k, p));
                while let Some(q) = before(from.0).filter(|q| p.s - q.1.s <= half) {
                    from = q;
                }
                while let Some(q) = after(to.0).filter(|q| q.1.s - p.s <= half) {
                    to = q;
                }
                // Samples farther apart than the window (a long leg's): the neighbor.
                if from.0 == to.0 {
                    if let Some(q) = before(k) {
                        from = q;
                    } else if let Some(q) = after(k) {
                        to = q;
                    }
                }
                let ds = to.1.s - from.1.s;
                *out = to.1.alt.zip(from.1.alt).filter(|_| ds > 0.0).map(|(b, a)| (b - a).atan2(ds).to_degrees());
            }
        }
        out
    }

    /// Distance from home (m, along the ground) at each point.
    pub fn distance_from_home(&self) -> Vec<f64> {
        let Some(home) = self.legs.first().map(|l| l.a.at) else { return Vec::new() };
        self.points.iter().map(|q| distance_m(home, q.at)).collect()
    }

    /// Elevation angle from home to the vehicle (degrees above the horizon, from `antenna_m` above
    /// home): where a ground antenna points. None within 1 m of home.
    pub fn elevation_from_home(&self, antenna_m: f64) -> Vec<Option<f64>> {
        let angle = |(q, d): (&ProfilePoint, f64)| (d >= 1.0).then_some((q.alt? - self.home_alt? - antenna_m).atan2(d).to_degrees());
        self.points.iter().zip(self.distance_from_home()).map(angle).collect()
    }
}

#[cfg(test)]
mod tests {
    use mcs_mission::mission_commands::PLANE;

    use super::super::terrain_legs::fixtures::*;
    use super::*;
    use crate::plan::RELATIVE;

    fn legs(rows: &[Item], jumps: &[JumpLine], loiters: &LoiterPaths) -> Vec<RouteLeg> {
        route_legs(Some(&home()), rows, jumps, loiters, LegPath::GreatCircle, None)
    }
    fn plain(rows: &[Item]) -> Vec<RouteLeg> {
        legs(rows, &[], &LoiterPaths::new())
    }
    /// Over known ground, home at 200 m.
    fn fly(legs: Vec<RouteLeg>, ground: impl Fn(LatLon) -> f64, slope_min: Option<f64>) -> RouteProfile {
        route_profile(legs, Some(200.0), &|p| GroundAt::Height(ground(p)), slope_min, &|_| None)
    }
    fn only_grows(p: &RouteProfile) -> bool {
        p.points.windows(2).all(|w| w[1].s > w[0].s)
    }
    fn lowest(p: &RouteProfile) -> f64 {
        p.height_above_ground()
            .into_iter()
            .zip(&p.points)
            .filter(|(_, q)| q.leg > 0)
            .filter_map(|(h, _)| h)
            .fold(f64::INFINITY, f64::min)
    }
    fn on(p: &RouteProfile, leg: usize) -> Vec<ProfilePoint> {
        p.points.iter().filter(|q| q.leg == leg).copied().collect()
    }

    #[test]
    fn joins_the_legs() {
        assert!(route_legs(None, &[wp(40.0, -86.99, 100.0)], &[], &LoiterPaths::new(), LegPath::GreatCircle, None).is_empty());
        assert_eq!(fly(Vec::new(), |_| 0.0, None).climb_angles(), []);
        let rows = [wp(40.0, -86.99, 100.0), cmd(178), wp(40.01, -86.99, 100.0)];
        let p = fly(plain(&rows), |_| 150.0, None);
        assert!(only_grows(&p) && p.status == GroundStatus::Ok);
        assert_eq!(p.waypoints.iter().map(|w| w.row).collect::<Vec<_>>(), [None, Some(0), Some(2)]);
        near(p.waypoints[2].s, p.length, 1e-6);
        near(p.height_above_ground().last().unwrap().unwrap(), 150.0, 1e-6);
        // East, then north: a left turn.
        near(p.waypoints[1].turn.unwrap(), -90.0, 0.5);
        assert!(p.waypoints[0].turn.or(p.waypoints[2].turn).is_none());
        let (d, up) = (p.distance_from_home(), p.elevation_from_home(0.0));
        assert!(d[0] == 0.0 && up[0].is_none());
        near(up.last().unwrap().unwrap(), 100f64.atan2(d[d.len() - 1]).to_degrees(), 1e-6);
    }

    #[test]
    fn takes_each_jump_once() {
        let rows = [
            wp(40.0, -86.99, 100.0),
            wp(40.02, -86.99, 100.0),
            wp(40.02, -86.95, 100.0),
            cmd(177),
            wp(40.04, -86.95, 100.0),
        ];
        let j = jump(&rows, 3, 2, 0);
        let none = LoiterPaths::new();
        let looped = legs(&rows, &[j], &none);
        let flown: Vec<_> = looped.iter().map(|l| (l.from, l.to, l.jump)).collect();
        let s = Some;
        assert_eq!(
            flown,
            [
                (None, 0, None),
                (s(0), 1, None),
                (s(1), 2, None),
                (s(2), 0, s(3)),
                (s(0), 1, None),
                (s(1), 2, None),
                (s(2), 4, None)
            ]
        );
        assert!(legs(&rows, &[JumpLine { repeat: 0.0, ..j }], &none).iter().all(|l| l.jump.is_none()));
        // The jump is the only leg over the hill.
        let hill = |p: LatLon| if p.0 < 40.015 && p.1 > -86.975 { 600.0 } else { 150.0 };
        let p = fly(looped, hill, None);
        assert!(only_grows(&p) && lowest(&p) < 0.0 && lowest(&fly(plain(&rows), hill, None)) > 0.0);
    }

    #[test]
    fn ground_not_known() {
        let l = plain(&[wp(40.0, -86.99, 100.0), item(16, 40.0, -86.98, 60.0, TERRAIN)]);
        let p = fly(l.clone(), |p| if p.1 > -86.986 { 400.0 } else { 150.0 }, None);
        near(p.height_above_ground().last().unwrap().unwrap(), 60.0, 1e-6);
        let p = route_profile(l, Some(200.0), &|_| GroundAt::Missing, None, &|_| None);
        assert_eq!(p.status, GroundStatus::Missing);
        // The straight leg still has its altitude; the Terrain leg has none.
        near(on(&p, 0).last().unwrap().alt.unwrap(), 300.0, 1e-6);
        assert!(p.points.last().unwrap().alt.is_none());

        // Known at the ends only: drawn between them, or from what is known nearby.
        let l = plain(&[item(16, 40.0, -86.99, 100.0, TERRAIN)]);
        let (first, last) = (l[0].samples[0].at, l[0].samples.last().unwrap().at);
        let mid = l[0].samples.len() / 2;
        let ends = |rest| {
            move |p| match p {
                p if p == first => GroundAt::Height(100.0),
                p if p == last => GroundAt::Height(200.0),
                _ => rest,
            }
        };
        let p = route_profile(l.clone(), Some(100.0), &ends(GroundAt::Loading), None, &|_| None);
        assert!(p.status == GroundStatus::Loading && p.points[mid].alt.is_some());
        near(p.points[mid].ground.unwrap(), 100.0 + 100.0 * p.points[mid].s / p.length, 1e-6);
        let p = route_profile(l.clone(), Some(100.0), &ends(GroundAt::Loading), None, &|_| Some(150.0));
        assert_eq!(p.points[mid].ground, Some(150.0));
        let p = route_profile(l, Some(100.0), &ends(GroundAt::Missing), None, &|_| None);
        assert!(p.points[mid].ground.is_none());
    }

    #[test]
    fn small_descents_are_steps() {
        let l = plain(&[wp(40.0, -86.99, 100.0), wp(40.0, -86.98, 90.0)]);
        let p = fly(l.clone(), |_| 0.0, Some(15.0));
        let first = p.points.iter().position(|q| q.leg == 1).unwrap();
        assert_eq!(p.points[first].s, p.points[first - 1].s);
        near(p.points[first - 1].alt.unwrap(), 300.0, 1e-9);
        near(p.points[first].alt.unwrap(), 290.0, 1e-9);
        for (a, q) in p.climb_angles().iter().zip(&p.points).filter(|(_, q)| q.leg == 1) {
            assert!(a.unwrap().abs() < 1e-9, "a false slope at {}", q.s);
        }
        assert!(on(&fly(l, |_| 0.0, None), 1)[5].alt.unwrap() > 290.0, "a copter slopes it");
        // The leg back after an RTL too, as the ground check takes it.
        let v = VehicleModel {
            family: PLANE,
            param: &|_| None,
            rally: &[],
        };
        let l = route_legs(
            Some(&home()),
            &[wp(40.0, -86.99, 110.0), cmd(mav_cmd::NAV_RETURN_TO_LAUNCH)],
            &[],
            &LoiterPaths::new(),
            LegPath::GreatCircle,
            Some(&v),
        );
        assert!(l[1].rtl && l[1].slope_drop);
    }

    #[test]
    fn climb_angles_within_a_leg() {
        let p = fly(plain(&[item(85, 40.0, -86.99, 100.0, RELATIVE), wp(40.0, -86.98, 200.0)]), |_| 0.0, None);
        let climb = 100f64.atan2(p.legs[1].length()).to_degrees();
        for (a, q) in p.climb_angles().iter().zip(&p.points).skip(1) {
            match q.leg {
                0 => assert!(a.is_none(), "a vertical landing"),
                _ => near(a.unwrap(), climb, 1e-3),
            }
        }
    }

    #[test]
    fn laps() {
        const R: f64 = 300.0;
        let rows = [item(18, 40.0, -86.98, 100.0, RELATIVE), wp(40.02, -86.98, 100.0)];
        let c = [circle(&rows, 0, R)];
        let l = legs(&rows, &[], &paths(&c, false));
        assert_eq!(
            l.iter().map(|l| (l.from, l.to, l.lap)).collect::<Vec<_>>(),
            [(None, 0, false), (Some(0), 0, true), (Some(0), 1, false)]
        );
        near(distance_m((40.0, -86.98), l[0].b.at), R, 1.0);
        assert!(l[0].b.at.1 < -86.98 && l[2].a.at == l[1].b.at);
        near(l[1].length(), std::f64::consts::TAU * R, 1.0);
        // Ground at 280 m only on the circle's far side.
        let hill = |p: LatLon| if p.1 > -86.98 + 0.003 && (p.0 - 40.0).abs() < 1e-3 { 280.0 } else { 150.0 };
        let p = fly(l.clone(), hill, None);
        assert!(only_grows(&p));
        assert_eq!(p.waypoints.iter().map(|w| w.row).collect::<Vec<_>>(), [None, Some(0), Some(1)]);
        near(lowest(&p), 20.0, 0.5);
        near(lowest(&fly(plain(&rows), hill, None)), 150.0, 0.5);
        // From the west side clockwise to an exit in the north: a quarter turn more.
        let on = legs(&rows, &[], &paths(&c, true));
        near(on[1].length() / l[1].length(), 1.25, 0.01);
    }

    #[test]
    fn loiter_to_alt_climbs_over_its_lap() {
        // Terrain 50 over 200 m ground (250 MSL), then a Relative 200 LOITER_TO_ALT over 400 m.
        let rows = [item(16, 40.0, -86.99, 50.0, TERRAIN), item(31, 40.0, -86.98, 200.0, RELATIVE)];
        let l = legs(&rows, &[], &paths(&[circle(&rows, 1, 300.0)], false));
        let p = fly(l.clone(), |p| if p.1 < -86.985 { 200.0 } else { 400.0 }, None);
        near(on(&p, 1).last().unwrap().alt.unwrap(), 250.0, 1e-6);
        let lap = on(&p, 2);
        near(lap.last().unwrap().alt.unwrap(), 400.0, 1e-6);
        assert!(lap.iter().all(|q| q.alt.unwrap() > 249.0));
        // Ground missing between the two: a held approach keeps its altitude, and so does the lap.
        let gap = |p: LatLon| {
            if p.1 > -86.9895 && p.1 < -86.9835 {
                GroundAt::Missing
            } else {
                GroundAt::Height(200.0)
            }
        };
        let p = route_profile(l, Some(200.0), &gap, None, &|_| None);
        assert!(on(&p, 2).iter().all(|q| q.alt.is_some()));
    }
}
