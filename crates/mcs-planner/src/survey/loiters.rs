//! Surveys a plane flies as loiters: a racetrack and a figure 8 along a line, and loops, rings,
//! spirals and the turns between lines as LOITER_TURNS (src/mission/survey.ts, "mission items").
//!
//! LOITER_TURNS: "Fractional turns between 0 and 1 are supported, while turns greater than 1 must be
//! integers"; radius "Positive values specify clockwise, negative values specify counter-clockwise";
//! after its turns the plane loiters on until its heading points at the next waypoint, and with
//! XTrack Tangent 1 tracks "the line tangent to the circle to the next waypoint"
//! (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html).

use super::*;
use crate::fallbacks::loiter_radius_flown;
use crate::tangent::{Round, entry_waypoint, tangent_point};
use mcs_mission::mav_cmd;

/// Largest turn radius the editor takes (m): ArduPlane's largest loiter.
pub const MAX_TURN_RADIUS: f64 = crate::ardupilot::plane::LOITER_RADIUS_MAX_M;
/// Smallest: ArduPlane flies its WP_LOITER_RAD for a radius of 1 m or less.
pub const MIN_TURN_RADIUS: f64 = 2.0;
/// Most laps of a racetrack the editor takes (-1 = forever).
pub const MAX_LAPS: i32 = 1000;

/// A circle `r` m in radius a LOITER_TURNS can fly, as ArduPlane keeps its radius, no tighter than
/// `tightest` m.
pub fn loiter_flies(r: f64, tightest: f64) -> bool {
    r < MAX_TURN_RADIUS + 10.0 && loiter_radius_flown((r + 1e-6).floor()) >= tightest
}
/// Laps that need a DO_JUMP: more than one, or forever (-1). 0 skips it: once round, as 1.
fn laps_jump(laps: i32) -> bool {
    !(0..=1).contains(&laps)
}

/// One end of a racetrack or figure 8, or one loop, in local meters or [lat, lon].
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub center: [f64; 2],
    /// The waypoint on its circle it is entered at.
    pub entry: [f64; 2],
    /// Where its loiter is left, on its circle: the next leg's start.
    pub exit: [f64; 2],
    /// Its loiter's turns, from the entry round to the exit (a racetrack's half turn).
    pub turns: f64,
    /// Its loiter's way round: 1 clockwise, -1 counter-clockwise.
    pub hand: f64,
    /// The waypoints after its turn, on the bends of the leg to the next one.
    pub via: Vec<[f64; 2]>,
}

impl Stop {
    pub(super) fn lat_lon(&self, f: &Frame) -> Self {
        Stop {
            center: f.lat_lon(self.center),
            entry: f.lat_lon(self.entry),
            exit: f.lat_lon(self.exit),
            via: f.all_lat_lon(&self.via),
            turns: self.turns,
            hand: self.hand,
        }
    }
}

pub(super) fn hand_of(s: &SurveySettings) -> f64 {
    if s.turn == RingTurn::Ccw { -1.0 } else { 1.0 }
}

/// The angle (0 to under a whole turn) from `a` round to `b`, `hand`'s way, of points seen from `c`
/// (x east, y north).
fn sweep(c: Xy, a: Xy, b: Xy, hand: f64) -> f64 {
    let angle = |p: Xy| (p[1] - c[1]).atan2(p[0] - c[0]);
    (hand * (angle(a) - angle(b))).rem_euclid(TAU)
}

/// `n` points round `c` (radius `r`) from `from` on through `angle`, `hand`'s way (clockwise: angles
/// going down), past `from`, the end included.
fn arc(c: Xy, r: f64, from: Xy, angle: f64, hand: f64, n: usize) -> impl Iterator<Item = Xy> {
    let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
    (1..=n).map(move |k| {
        let (sin, cos) = (a0 - hand * angle * k as f64 / n as f64).sin_cos();
        add(c, [r * cos, r * sin])
    })
}

/// A racetrack along the line, between its two ends (in the order flown): a half turn round each
/// end, `r` across, joined by legs that follow the line `r` to either side of it, with a waypoint at
/// each bend. Going from end A to B the leg runs on the side the turn keeps away from the center
/// (left of the way flown, clockwise), back on the other, so each end is entered on its circle going
/// round the loiter's way and left half a turn later along the next leg's first stretch. What is
/// drawn, from A's entry, and the two loiters; empty: the line bends too sharply.
pub(super) fn racetrack(way: &[Xy], radius: f64, hand: f64) -> (Vec<Xy>, Vec<Stop>) {
    let none = (Vec::new(), Vec::new());
    let r = loiter_radius_flown(radius);
    let [a, .., b] = way else { return none };
    if length_of(way) < 0.01 || r.is_nan() || r <= 0.0 {
        return none;
    }
    let home = reversed(way);
    // Each leg moved to the left of its way (clockwise; right counter-clockwise).
    let (out, back) = (offset_line(way, hand * r), offset_line(&home, hand * r));
    // Each leg must start and end on its loiters' circles, where it touches them: a bend too sharp
    // or too near an end for the radius takes away the leg's own first or last stretch.
    let touches = |leg: &[Xy], along: &[Xy]| {
        let ([first, .., last], [a, after, ..], [.., before, b]) = (leg, along, along) else {
            return false;
        };
        let beside = |p: Xy, a: Xy, u: Xy| dist(p, add(a, mul(left(u), hand * r))) < 0.01;
        beside(*first, *a, unit(sub(*after, *a))) && beside(*last, *b, unit(sub(*b, *before)))
    };
    if !touches(&out, way) || !touches(&back, &home) {
        return none;
    }
    let ([out_from, out_via @ .., out_to], [back_from, back_via @ .., back_to]) = (out.as_slice(), back.as_slice()) else {
        return none;
    };
    let stop = |center: &Xy, entry: &Xy, exit: &Xy, via: &[Xy]| Stop {
        center: *center,
        entry: *entry,
        exit: *exit,
        turns: 0.5,
        hand,
        via: via.to_vec(),
    };
    let stops = vec![stop(a, back_to, out_from, out_via), stop(b, out_to, back_from, back_via)];
    let n = points_round(r, r).div_ceil(2);
    let mut pts = Vec::new();
    for s in &stops {
        pts.push(s.entry);
        pts.extend(arc(s.center, r, s.entry, PI, hand, n));
        pts.extend(&s.via);
    }
    pts.push(*back_to);
    (pts, stops)
}

/// A figure 8 between the line's two ends (in the order flown): a loiter round each, the first the
/// turn's way, the second the other way, joined by the two lines that touch both circles and cross
/// between them (none unless the ends are more than 2r apart). Each loiter is entered where the leg
/// in touches it and left, round its far side, where the leg out does.
pub(super) fn figure8(way: &[Xy], radius: f64, hand: f64) -> (Vec<Xy>, Vec<Stop>) {
    let r = loiter_radius_flown(radius);
    let ends = way.first().zip(way.last()).map(|(a, b)| (*a, *b, dist(*a, *b)));
    let Some((a, b, len)) = ends.filter(|e| r > 0.0 && e.2 > 2.0 * r + 0.01) else {
        return (Vec::new(), Vec::new());
    };
    // The leg from one circle to the other: as `tangent_point`.
    let leg = |from: Xy, hf: f64, to: Xy, ht: f64| {
        let d = sub(to, from);
        let (sin, cos) = (d[1].atan2(d[0]) - ((hf - ht) * r / len).asin()).sin_cos();
        (add(from, mul([-sin, cos], hf * r)), add(to, mul([-sin, cos], ht * r)))
    };
    let (exit_a, entry_b) = leg(a, hand, b, -hand);
    let (exit_b, entry_a) = leg(b, -hand, a, hand);
    let stop = |center, entry, exit, hand| Stop {
        center,
        entry,
        exit,
        // A little less than the arc (rounded down to 0.01), so the turns end just before the exit
        // and the plane leaves there.
        turns: ((sweep(center, entry, exit, hand) / TAU * 100.0 + 1e-6).floor() / 100.0).max(0.01),
        hand,
        via: Vec::new(),
    };
    let stops = vec![stop(a, entry_a, exit_a, hand), stop(b, entry_b, exit_b, -hand)];
    let mut pts = Vec::new();
    for s in &stops {
        let angle = sweep(s.center, s.entry, s.exit, s.hand);
        let n = ((points_round(r, r) as f64 * angle / TAU).ceil() as usize).max(2);
        pts.push(s.entry);
        pts.extend(arc(s.center, r, s.entry, angle, s.hand, n));
    }
    pts.push(entry_a);
    (pts, stops)
}

// ---------------------------------------------------------------- mission items

/// Makes a survey's items.
pub struct Maker<'a> {
    pub s: &'a SurveySettings,
    pub family: u8,
    pub waypoint: &'a dyn Fn(f64, f64) -> MissionItem,
}

impl Maker<'_> {
    pub(super) fn at(&self, [lat, lon]: Point) -> MissionItem {
        MissionItem {
            command: NAV_WAYPOINT,
            frame: self.s.frame,
            z: self.s.alt,
            ..(self.waypoint)(lat, lon)
        }
    }

    /// A waypoint reached half of `radius` early.
    fn enter(&self, at: Point, radius: f64) -> MissionItem {
        entry_waypoint(self.at(at), radius, self.family)
    }

    /// An item with no position.
    pub(super) fn command(&self, command: u16, fields: &[(&str, f64)]) -> MissionItem {
        let mut it = MissionItem {
            command,
            frame: self.s.frame,
            param1: 0.0,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            autocontinue: true,
        };
        for (field, value) in fields {
            set_field(&mut it, field, *value, self.family);
        }
        it
    }

    /// A LOITER_TURNS left on its tangent. `r` negative: counter-clockwise.
    fn loiter(&self, [lat, lon]: Point, turns: f64, r: f64) -> MissionItem {
        MissionItem {
            x: lat,
            y: lon,
            z: self.s.alt,
            ..self.command(mav_cmd::NAV_LOITER_TURNS, &[("turns", turns), ("radius", r), ("exitTangent", 1.0)])
        }
    }

    /// With the camera on after the first waypoint and off at the end, when it is used.
    pub(super) fn camera(&self, mut items: Vec<MissionItem>) -> Vec<MissionItem> {
        if self.s.cam_dist > 0.0 && !items.is_empty() {
            items.insert(1, self.command(CAM_TRIGG_DIST, &[("distance", self.s.cam_dist)]));
            items.push(self.command(CAM_TRIGG_DIST, &[("distance", 0.0)]));
        }
        items
    }
}

/// The part of a circle round `c` (0 to under 1) flown from `a` to `b`, the way of `hand`.
fn arc_between(c: Point, a: Point, b: Point, hand: f64) -> f64 {
    let f = Frame::at(&[c]);
    sweep([0.0; 2], f.xy(a), f.xy(b), hand) / TAU
}

/// A tangent entry this little of a turn (45°) from the first loiter's exit, before or past it,
/// skips that loiter on the first lap.
const SHORT_ENTRY: f64 = 1.0 / 8.0;

/// Where a racetrack is first entered.
struct Start {
    entry: Point,
    /// The first loiter's turns.
    turns: f64,
    /// Straight onto the first leg here instead, that loiter not flown on the first lap.
    straight: Option<Point>,
}

/// Without a tangent entry (or with nothing to enter from on one: the point before inside the
/// circle), at the loop's own entry, half a turn. With one, where the leg from `from` touches the
/// circle going its way round, and as many turns as from there round to where it is left (at most
/// half, so a lap entering at the loop's entry leaves there too).
fn racetrack_start(end: &Stop, r: f64, from: Option<Point>) -> Start {
    let c = end.center;
    let circle = Round::circle(c, r, end.hand);
    let Some((from, touch)) = from.and_then(|p| Some((p, tangent_point(Round::point(p), circle)?))) else {
        return Start {
            entry: end.entry,
            turns: end.turns,
            straight: None,
        };
    };
    let f = Frame::at(&[c]);
    let (out, inward) = (f.xy(end.exit), f.xy(touch));
    let part = arc_between(c, touch, end.exit, end.hand);
    // Joined within an eighth of a turn of its exit, before it (the plane can miss that heading) or
    // just past it (round again to reach it): in along the line in (tangent to the circle at the
    // tangent point) to where it meets the first leg's line (tangent at the exit): a turn of less
    // than 45° onto the leg there. Two tangents meet r / cos(half the angle between) from the
    // center, on the bisector.
    // Past the exit, that place is back along the line in: `from` must be farther out than it, else
    // the plane would turn back to it.
    let past = part > 1.0 - SHORT_ENTRY && dist(f.xy(from), inward) > r * ((1.0 - part) * PI).tan();
    if part < SHORT_ENTRY || past {
        let (u, v) = (unit(out), unit(inward));
        return Start {
            entry: touch,
            turns: end.turns,
            straight: Some(f.lat_lon(mul(add(u, v), r / (1.0 + dot(u, v))))),
        };
    }
    Start {
        entry: touch,
        turns: ((part * 100.0).round() / 100.0).min(end.turns).max(0.01),
        straight: None,
    }
}

/// A racetrack or figure 8: for each end in the order flown, its entry waypoint and a LOITER_TURNS
/// there, left on its tangent toward the next waypoint, then a waypoint at each bend of the leg on;
/// then a waypoint back on the first loiter's entry (the lap is whole), and for more than one lap a
/// DO_JUMP back to the first loiter (its target set where the block is: `survey_rows::survey_jumps`),
/// "-1 will cause the command to repeat indefinitely", else laps - 1 repeats. A tangent entry changes
/// only how the first lap comes in (`racetrack_start`): straight onto the first leg, the first loiter
/// is flown at the end of each lap, before the DO_JUMP, which then goes back to the first leg.
/// The last lap is flown whole, back to where the first was entered (`track_end`).
pub fn racetrack_items(stops: &[Stop], width: f64, mk: &Maker, from: Option<Point>) -> Vec<MissionItem> {
    let [a, b] = stops else { return Vec::new() };
    let s = mk.s;
    // Unsigned: each loiter's radius takes its own way round.
    let r = loiter_radius_flown(width / 2.0);
    let first = racetrack_start(a, r, from.filter(|_| s.tangent_entry));
    let loiter = |end: &Stop, turns: f64| mk.loiter(end.center, turns, end.hand * r);
    let mut items = match first.straight {
        Some(p) => vec![mk.enter(p, r)],
        None => vec![mk.enter(first.entry, r), loiter(a, first.turns)],
    };
    items.extend(a.via.iter().map(|p| mk.at(*p)));
    items.extend([mk.enter(b.entry, r), loiter(b, b.turns)]);
    items.extend(b.via.iter().map(|p| mk.at(*p)));
    items.push(mk.enter(a.entry, r));
    let end = track_end(a, &first, r);
    let again = end.as_ref().and_then(|e| e.turns).map(|turns| loiter(a, turns));
    if first.straight.is_some() {
        items.extend(again.clone());
    }
    if laps_jump(s.laps) {
        let repeat = if s.laps < 0 { -1.0 } else { f64::from(s.laps - 1) };
        items.push(mk.command(mav_cmd::DO_JUMP, &[("jumpTo", 1.0), ("repeat", repeat)]));
    }
    // Laps without end never get there.
    if let Some(end) = end.filter(|_| s.laps >= 0) {
        if first.straight.is_none() {
            items.extend(again);
        }
        items.push(mk.enter(end.at, end.reach));
    }
    mk.camera(items)
}

/// Joined less than this part of a circle past the loop's own entry is joined at it.
const LEAST_ROUND: f64 = 0.01;

/// How a racetrack or figure 8 joined on a tangent ends: the first loiter again, from the loop's own entry round
/// to where it was joined.
struct End {
    /// None: too little of the circle for a loiter, flown straight to `at`.
    turns: Option<f64>,
    /// The waypoint it is left toward, and the radius that one is entered with.
    at: Point,
    reach: f64,
}

/// None: joined at the loop's own entry or before it, where the last leg ends the lap already.
fn track_end(a: &Stop, first: &Start, r: f64) -> Option<End> {
    let round = arc_between(a.center, a.entry, first.entry, a.hand);
    if let Some(at) = first.straight {
        // On both the line in and the first leg's: left along whichever the circle comes to first.
        let turns = ((round * 100.0 + 1e-6).floor() / 100.0).min(a.turns);
        return Some(End {
            turns: Some(turns),
            at,
            reach: r,
        });
    }
    // Only when joined between the loop's entry and its exit.
    if !(LEAST_ROUND..a.turns).contains(&round) {
        return None;
    }
    // Straight on from there, off the circle for the heading to point at, and reached at once, as
    // a ring's (`ring_items`).
    let f = Frame::at(&[a.center]);
    let on = f.xy(first.entry);
    let ahead = MOST_AHEAD.min(r / 3.0);
    let along = mul(unit([on[1], -on[0]]), a.hand * ahead);
    Some(End {
        turns: (round >= 2.0 * LOOP_MARGIN).then(|| ((round - LOOP_MARGIN) * 100.0).round() / 100.0),
        at: f.lat_lon(add(on, along)),
        reach: 2.5 * ahead,
    })
}

/// A loop's turns are done this much of a circle before it is where it leaves, so the heading alone
/// ends it: ArduPlane counts turns from where it is established on the circle, and one that is done
/// past the exit goes round again until its heading points at the next waypoint.
const LOOP_MARGIN: f64 = 0.05;
/// Least of a circle a loop flies where the line's bend has it leave before a whole one.
const LEAST_LOOP: f64 = 0.75;

/// Loops: for each, a waypoint where the leg touches its circle and a LOITER_TURNS round it left on
/// its tangent, then a waypoint at each of the line's bends before the next (`lead`: those before
/// the first). A loop goes round once, on to where its circle points at the next waypoint: a little
/// over or under a whole turn at a bend. The last waypoint is a radius straight on from the last
/// loop, for it to leave toward: on the circle itself, no heading on it would point there. With a
/// tangent entry the first loop is entered along the leg from `from`.
pub fn loop_items(stops: &[Stop], lead: &[Point], width: f64, mk: &Maker, from: Option<Point>) -> Vec<MissionItem> {
    let Some(last) = stops.last() else { return Vec::new() };
    let s = mk.s;
    let wide = width / 2.0 - s.margin.max(0.0);
    let radius = loiter_radius_flown(wide);
    let hand = hand_of(s);
    // Beside the line, on the circle flown (its radius may be rounded down).
    let beside = |stop: &Stop| {
        let f = Frame::at(&[stop.center]);
        f.lat_lon(mul(f.xy(stop.entry), radius / wide))
    };
    let entry = |last: Option<&Stop>, stop: &Stop| {
        let bends = last.map_or(lead, |l| &l.via);
        let before = match (bends.last(), last) {
            (Some(p), _) => Some(Round::point(*p)),
            (None, Some(l)) => Some(Round::circle(l.center, radius, hand)),
            (None, None) => from.filter(|_| s.tangent_entry).map(Round::point),
        };
        let on = before.and_then(|b| tangent_point(b, Round::circle(stop.center, radius, hand)));
        on.unwrap_or_else(|| beside(stop))
    };
    // Straight on from the last loop, its heading beside the line.
    let f = Frame::at(&[last.center]);
    let [ex, ey] = f.xy(beside(last));
    let end = f.lat_lon([ex + hand * ey, ey - hand * ex]);
    let mut items: Vec<MissionItem> = lead.iter().map(|p| mk.at(*p)).collect();
    for (k, stop) in stops.iter().enumerate() {
        // Left where the leg on touches the circle: seen from its far end, a circle flown the other way.
        let next = match (stop.via.first(), stops.get(k + 1)) {
            (Some(p), _) => Round::point(*p),
            (None, Some(n)) => Round::circle(n.center, radius, -hand),
            (None, None) => Round::point(end),
        };
        let exit = tangent_point(next, Round::circle(stop.center, radius, -hand)).unwrap_or_else(|| beside(stop));
        let entry = entry(k.checked_sub(1).and_then(|k| stops.get(k)), stop);
        let part = arc_between(stop.center, entry, exit, hand);
        let flown = if part < LEAST_LOOP { 1.0 + part } else { part };
        let turns = (((flown - LOOP_MARGIN) * 100.0).round() / 100.0).min(1.0);
        items.extend([mk.enter(entry, radius), mk.loiter(stop.center, turns, hand * radius)]);
        items.extend(stop.via.iter().map(|p| mk.at(*p)));
    }
    if last.via.is_empty() {
        items.push(mk.at(end));
    }
    mk.camera(items)
}

/// How near a waypoint between two rings counts as reached (m): room to turn onto the leg across, or
/// onto the next ring, without cutting inside it.
const RING_ACCEPT: f64 = 40.0;
/// Turns of a whole ring and of a spiral's half turn: short of where each is left, however late the
/// plane is established on it; past them the heading alone ends it, at the exit.
const RING_TURNS: f64 = 0.8;
const HALF_TURNS: f64 = 0.35;
/// Farthest the waypoint a ring is left toward is past its exit (m): an accept radius, 255 m at
/// most, must reach a quarter past it.
const MOST_AHEAD: f64 = 200.0;

/// A stretch of rings or a spiral, in m from the area's center.
enum RoundLeg {
    /// Too tight for a loiter.
    Points(Vec<Xy>),
    Loiter(RoundLoiter),
}
struct RoundLoiter {
    center: Xy,
    radius: f64,
    /// The bearing (rad) from its own center it is left at.
    out: f64,
    turns: f64,
    /// The waypoint on its circle it is entered at, where the leg across to it touches it.
    enter: Option<Xy>,
    /// How far past its exit the waypoint it leaves toward is (m); 0: the next one's `enter` is it.
    ahead: f64,
}

fn on_bearing(r: f64, b: f64) -> Xy {
    [r * b.sin(), r * b.cos()]
}

/// Concentric rings from bearing `b0`, each a whole circle round the center. From one to the next
/// is a straight leg touching the smaller of the two: inward, turned onto just past the exit and
/// flown until it runs along the next ring; outward, straight on along the exit's tangent to where
/// it crosses the next. So the plane turns one way only, and each ring is flown from where it is met
/// right round to there again.
fn ring_legs(top: f64, s: &SurveySettings, b0: f64, tightest: f64) -> Vec<RoundLeg> {
    let hand = hand_of(s);
    let outward = s.rings == RingOrder::Outward;
    let mut radii: Vec<f64> = Vec::new();
    let mut r = top;
    while (r > s.spacing / 4.0 || radii.is_empty()) && radii.len() <= MAX_POINTS {
        let flown = if loiter_flies(r, tightest) {
            loiter_radius_flown((r + 1e-6).floor())
        } else {
            r
        };
        if radii.last() != Some(&flown) {
            radii.push(flown);
        }
        r -= s.spacing;
    }
    if outward {
        radii.reverse();
    }
    // Where the ring before is left: how far out its waypoint ahead is, at which bearing.
    let (mut from, mut b) = ((0.0, b0), b0);
    let last = radii.len() - 1;
    let leg = |(k, radius): (usize, f64)| {
        if k > 0 {
            b = from.1 + hand * (radius.min(from.0) / radius.max(from.0)).acos();
        }
        if !loiter_flies(radius, tightest) {
            from = (radius, b);
            let n = points_round(radius, s.spacing);
            return RoundLeg::Points((0..=n).map(|j| on_bearing(radius, b + hand * TAU * (j % n) as f64 / n as f64)).collect());
        }
        let ahead = if outward && k < last { 0.0 } else { MOST_AHEAD.min(radius / 3.0) };
        from = (radius.hypot(ahead), b + hand * ahead.atan2(radius));
        RoundLeg::Loiter(RoundLoiter {
            center: [0.0; 2],
            radius,
            out: b,
            turns: RING_TURNS,
            enter: (k > 0).then(|| on_bearing(radius, b)),
            ahead,
        })
    };
    radii.into_iter().enumerate().map(leg).collect()
}

/// A spiral from bearing `b0` as half circles joined end to end, their centers on one line through
/// the area's center, each `spacing` / 2 less in radius than the one before (more, outward). Two
/// meet with both centers on the same radius, so in the same direction. A loiter's radius is a whole
/// number of meters (of 10 m over 255 m): each half circle makes up for the rounding of the one
/// before it.
fn spiral_legs(top: f64, s: &SurveySettings, b0: f64, tightest: f64) -> Vec<RoundLeg> {
    let hand = hand_of(s);
    let step = s.spacing / 2.0;
    let halves = ((top - top.min(s.spacing / 4.0)) / step).round().clamp(1.0, MAX_POINTS as f64) as usize;
    // How far out half circle k begins (and the one before it ends).
    let want = |k: usize| {
        let k = if s.rings == RingOrder::Outward { halves - k } else { k };
        (top - k as f64 * step).max(0.0)
    };
    let mut legs = Vec::new();
    let mut at = want(0);
    for k in 0..halves {
        let b = b0 + hand * PI * k as f64;
        let next = want(k + 1);
        let exact = (at + next) / 2.0;
        let grain = if exact > 255.0 { 10.0 } else { 1.0 };
        let mut radius = grain * (exact / grain).round();
        // Not out over the edge.
        if 2.0 * radius - at > top + 1e-6 {
            radius = grain * (exact / grain).floor();
        }
        if radius < tightest || radius > MAX_TURN_RADIUS {
            let n = points_round(exact, s.spacing).div_ceil(2);
            let on = |j: usize| {
                let part = j as f64 / n as f64;
                on_bearing(at + (next - at) * part, b + hand * PI * part)
            };
            // The last half circle ended where this one begins.
            legs.push(RoundLeg::Points((usize::from(k > 0)..=n).map(on).collect()));
            at = next;
            continue;
        }
        legs.push(RoundLeg::Loiter(RoundLoiter {
            center: on_bearing(at - radius, b),
            radius,
            out: b + hand * PI,
            turns: HALF_TURNS,
            enter: None,
            ahead: MOST_AHEAD.min(radius / 3.0),
        }));
        at = 2.0 * radius - at;
    }
    legs
}

/// Concentric rings or a spiral over a circular area as LOITER_TURNS, the first with an entry
/// waypoint on its circle, each left on its tangent toward a waypoint ahead of where it is left
/// (outward rings: the next one's own entry, out on that ring). The one ahead is reached at once
/// (its accept radius is longer than the way to it): it is there for the heading to point at, which
/// is what ends a loiter once its turns are done. The next loiter's own center is inside the circle,
/// where no heading on it points.
///
/// Circles under `tightest` m (WP_LOITER_RAD, the radius the plane is set up to fly), or wider than
/// ArduPlane's widest loiter, are waypoints: ArduPlane counts a loiter's turns only once it is on
/// the circle, and one tighter than it can turn may keep it circling for good. `from`: as for
/// `path_for`; with a tangent entry a first loiter is entered along the leg from it.
pub fn ring_items(circle: &SurveyCircle, mk: &Maker, from: Option<Point>, tightest: f64) -> Vec<MissionItem> {
    let s = mk.s;
    let top = circle.radius - s.margin.max(0.0);
    if top.is_nan() || top <= 0.0 || !spacing_ok(s) {
        return Vec::new();
    }
    let center = [circle.lat, circle.lon];
    let f = Frame::at(&[center]);
    let hand = hand_of(s);
    let legs = |b0: f64| {
        let make = if s.pattern == SurveyPattern::Spiral { spiral_legs } else { ring_legs };
        make(top, s, b0, tightest)
    };
    let bearing = |p: Point| {
        let [x, y] = f.xy(p);
        x.atan2(y)
    };
    // Where a first loiter begins: how far out from the area's center, and its radius.
    let first = match legs(0.0).first() {
        Some(RoundLeg::Loiter(l)) => Some((l.center[1] + l.radius, l.radius)),
        _ => None,
    };
    let touch = from
        .zip(first)
        .filter(|_| s.tangent_entry)
        .and_then(|(p, (out, _))| tangent_point(Round::point(p), Round::circle(center, out, hand)));
    let b0 = touch.or(from).map_or(0.0, bearing);
    let mut items: Vec<MissionItem> = first.iter().map(|(out, r)| mk.enter(f.lat_lon(on_bearing(*out, b0)), *r)).collect();
    for leg in legs(b0) {
        let l = match leg {
            RoundLeg::Points(points) => {
                items.extend(points.into_iter().map(|p| mk.at(f.lat_lon(p))));
                continue;
            }
            RoundLeg::Loiter(l) => l,
        };
        if let Some(p) = l.enter {
            items.push(mk.enter(f.lat_lon(p), l.radius.min(2.0 * RING_ACCEPT)));
        }
        items.push(mk.loiter(f.lat_lon(l.center), l.turns, hand * l.radius));
        if l.ahead > 0.0 {
            let leave = add(add(l.center, on_bearing(l.radius, l.out)), on_bearing(l.ahead, l.out + hand * PI / 2.0));
            // Accepted at half the radius given: a quarter more than the way there.
            items.push(mk.enter(f.lat_lon(leave), 2.5 * l.ahead));
        }
    }
    mk.camera(items)
}

/// How near the end of a line, or the start of the next, counts as reached (m), and how far past the
/// area's edge a line is flown at least before its turn, so the turn begins outside it.
const LINE_LEAD: f64 = 30.0;
/// Turns of a loiter from one line to the next, half a circle or more: see RING_TURNS.
const LINE_TURNS: f64 = 0.35;
/// Most a plane turns away before the loop round onto a line closer than its turn is wide (rad).
const TURN_AWAY: f64 = PI / 3.0;

/// The way round from the end of one line to the start of the next, coming back alongside it.
struct LineTurn {
    /// Where the line flown is left, on past its end.
    leave: Xy,
    /// Where the loiter is met, when that isn't where the line is left.
    enter: Option<Xy>,
    center: Xy,
    /// Signed: negative counter-clockwise.
    radius: f64,
}

/// How a plane turns from line `a` onto line `b`: half a circle as wide as the gap when it can turn
/// that tight (`tightest`), else out to the side away from `b` and round a circle that tight that
/// touches `b` (a teardrop). Either comes back onto `b`'s line before its start, so all of it is
/// flown straight. None where corners do as well: lines not side by side (a crosshatch's second
/// set), or so far apart that each corner is a turn of its own.
fn line_turn(a: &[Xy], b: &[Xy], tightest: f64) -> Option<LineTurn> {
    if length_of(a) < 1.0 || length_of(b) < 1.0 {
        return None;
    }
    let end = *a.last()?;
    let u = along_line(a, f64::INFINITY).1;
    if dot(u, along_line(b, 0.0).1) > -0.96 {
        return None;
    }
    let to = sub(*b.first()?, end);
    let right = [u[1], -u[0]];
    let hand = if dot(to, right) < 0.0 { -1.0 } else { 1.0 };
    let side = mul(right, hand);
    let (gap, past) = (dot(to, side), dot(to, u));
    if !(0.5..=4.0 * tightest).contains(&gap) {
        return None;
    }
    // `x` toward the next line, `y` on past the end of this one.
    let place = |x: f64, y: f64| add(end, add(mul(side, x), mul(u, y)));
    let half = loiter_radius_flown((gap / 2.0).round());
    if half >= tightest {
        // Wider than ArduPlane's steps of 10 m let it meet both lines.
        if (2.0 * half - gap).abs() > 1.01 {
            return None;
        }
        let y = LINE_LEAD.max(past + half / 2.0);
        return Some(LineTurn {
            leave: place(0.0, y),
            enter: None,
            center: place(gap / 2.0, y),
            radius: hand * half,
        });
    }
    // Rounded up to one ArduPlane keeps.
    let radius = if tightest > 255.0 { 10.0 * (tightest / 10.0).ceil() } else { tightest.ceil() };
    if radius > MAX_TURN_RADIUS {
        return None;
    }
    let away = TURN_AWAY * ((2.0 * radius - gap) / radius).max(0.0).sqrt().clamp(0.25, 1.0);
    let (sin, cos) = away.sin_cos();
    // How far on the center is for the leg out, `away` off the line, to touch the circle.
    let on = (radius - (gap - radius) * cos) / sin;
    let y = LINE_LEAD.max(past + radius / 2.0 - on);
    let center = place(gap - radius, y + on);
    Some(LineTurn {
        leave: place(0.0, y),
        enter: Some(add(center, add(mul(side, -radius * cos), mul(u, -radius * sin)))),
        center,
        radius: hand * radius,
    })
}

/// Lines (a crosshatch's too): each flown between waypoints as for other vehicles, and from one to
/// the next a LOITER_TURNS (`line_turn`) left on its tangent toward the next line's first waypoint,
/// half a radius or more on, so its heading there is along the line (what ends a loiter once its
/// turns are done).
pub fn line_items(lines: &[Vec<Point>], mk: &Maker, tightest: f64) -> Vec<MissionItem> {
    let f = Frame::at(&lines.concat());
    let xy: Vec<Vec<Xy>> = lines.iter().map(|l| f.all_xy(l)).collect();
    let near = |p: Xy| mk.enter(f.lat_lon(p), 2.0 * LINE_LEAD);
    let mut items = Vec::new();
    let mut turned = false;
    for (k, (line, line_xy)) in lines.iter().zip(&xy).enumerate() {
        let ([first, rest @ ..], [first_xy, ..]) = (line.as_slice(), line_xy.as_slice()) else {
            continue;
        };
        items.push(if turned { near(*first_xy) } else { mk.at(*first) });
        let turn = xy.get(k + 1).and_then(|next| line_turn(line_xy, next, tightest));
        turned = turn.is_some();
        let kept = if turned { rest.len().saturating_sub(1) } else { rest.len() };
        items.extend(rest.iter().take(kept).map(|p| mk.at(*p)));
        if let Some(t) = turn {
            items.push(near(t.leave));
            items.extend(t.enter.map(near));
            items.push(mk.loiter(f.lat_lon(t.center), LINE_TURNS, t.radius));
        }
    }
    mk.camera(items)
}
