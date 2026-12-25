//! The maps' Expected path: an estimate of what an ArduPlane aircraft flies of its mission, from its
//! parameters (src/panels/map3d/expectedPath.ts). The mission's line (`flown_path`) joins the items;
//! this flies a simple aircraft along them in still air, a fraction of a second at a time, so turns
//! are cut or overshot, loiters are joined and left on curves, and climbs take the time they take.
//!
//! Behavior looked up in the parameter docs (ardupilot.org, ArduPlane) and ArduPlane 4.7.3's source
//! (4.6 is the same where used here); none of its code is used:
//!
//! - Altitude along a leg: a straight slope from the previous waypoint's altitude to the next one's,
//!   over the leg's length. At once instead when the change is under ALT_SLOPE_MIN (0: always), and
//!   for climbs with FLIGHT_OPTIONS bit 14 ("climb to next waypoint altitude immediately instead of
//!   linear climb"). Climbs below CLIMB_SLOPE_HGT above home are at once too. More than
//!   ALT_SLOPE_MAXHGT above a climbing slope, the slope is laid again from where the aircraft is. A
//!   Terrain waypoint blends the height over the ground along the leg, whatever those say.
//! - LOITER_TO_ALT is no exception: its slope runs to the circle's center, and the rest of the
//!   change is flown at once when the circle is reached. It is done within 5 m of its altitude.
//! - TECS: the altitude asked for moves at most at TECS_CLMB_MAX / TECS_SINK_MAX, smoothed over
//!   TECS_HDEM_TCONST, and no steeper than the pitch limits.
//! - L1 navigation: NAVL1_PERIOD and NAVL1_DAMPING give the turns, up to ROLL_LIMIT_DEG of bank,
//!   rolling in with RLL2SRV_TCONST / RLL2SRV_RMAX. A waypoint is reached at WP_RADIUS (less for a
//!   gentle turn, at most the L1 distance) or where its finish line is crossed.
//! - A loiter is left when the heading is within 10° of the next waypoint (10° more each lap).
//!
//! Not modeled: wind, energy (climbs in steep turns are slower), a QuadPlane's transitions (drawn
//! straight up and down), terrain lookahead, WP_MAX_RADIUS, and the return home after a mission's
//! last item. A LOITER_UNLIM is left after a lap, as the mission line draws it. A loiter too tight
//! for the aircraft is left after a few turns; the autopilot may keep circling.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use eframe::egui;
use mcs_mission::MissionItem;
use mcs_mission::mission_commands::PLANE;

use super::geo::{LatLon, home_set};
use super::ground_check::Ground;
use super::jumps::JumpLine;
use super::radii::LoiterDirection;
use super::terrain_legs::{LegEnd, LoiterPaths, RTL, VehicleModel, rtl_leg};
use super::worker::Worker;
use crate::plan::{ABSOLUTE, Item, TERRAIN, get_field, has_position};
use crate::units::{Quantity, Units};

type Lookup<'a> = &'a dyn Fn(&str) -> Option<f64>;

const G: f64 = 9.80665;
/// Meters per degree of latitude.
const M_DEG: f64 = 111_195.0;

const LOITER_UNLIM: u16 = 17;
const LOITER_TURNS: u16 = 18;
const LOITER_TIME: u16 = 19;
const LAND: u16 = 21;
const TAKEOFF: u16 = 22;
const CONTINUE_AND_CHANGE_ALT: u16 = 30;
const LOITER_TO_ALT: u16 = 31;
const VTOL_TAKEOFF: u16 = 84;
const VTOL_LAND: u16 = 85;
const DO_CHANGE_SPEED: u16 = 178;

/// FLIGHT_OPTIONS bit 14: in AUTO, climb to the next waypoint's altitude immediately.
const IMMEDIATE_CLIMB: u32 = 1 << 14;
/// A loiter's altitude counts as reached this close to it (m).
const ALT_REACHED_M: f64 = 5.0;

/// Seconds per step; per step while flying straight with nothing changing.
const DT: f64 = 0.1;
const DT_STEADY: f64 = 1.0;
/// Most steps worked out for a mission (then the line ends): 100 minutes of turning, far more flown
/// straight.
const MAX_STEPS: usize = 60_000;
/// A circle too tight to fly: the aircraft turns round and round beside its center, and the laps
/// (counted round the center) never add up. After this many turns without a lap, it goes on.
const LOST_TURNS: f64 = 5.0;
/// The line is thinned to within this of the points worked out (m).
const THIN_M: f64 = 0.5;
/// Ground is looked up every so many meters along a leg that follows it.
const GROUND_STEP_M: f64 = 30.0;

/// The parameters read, with the names before a rename (4.6 and older).
pub const PARAMS: [&str; 45] = [
    "AIRSPEED_CRUISE",
    "TRIM_ARSPD_CM",
    "TECS_CLMB_MAX",
    "TECS_SINK_MAX",
    "PTCH_LIM_MAX_DEG",
    "LIM_PITCH_MAX",
    "PTCH_LIM_MIN_DEG",
    "LIM_PITCH_MIN",
    "TECS_PITCH_MAX",
    "TECS_PITCH_MIN",
    "WP_LOITER_RAD",
    "RTL_RADIUS",
    "RLL2SRV_RMAX",
    "AIRSPEED_MIN",
    "ARSPD_FBW_MIN",
    "AIRSPEED_MAX",
    "ARSPD_FBW_MAX",
    "TECS_SINK_MIN",
    "TECS_APPR_SMAX",
    "TECS_HDEM_TCONST",
    "ROLL_LIMIT_DEG",
    "LIM_ROLL_CD",
    "RLL2SRV_TCONST",
    "NAVL1_PERIOD",
    "NAVL1_DAMPING",
    "NAVL1_LIM_BANK",
    "WP_RADIUS",
    "ALT_SLOPE_MIN",
    "GLIDE_SLOPE_MIN",
    "ALT_SLOPE_MAXHGT",
    "GLIDE_SLOPE_THR",
    "CLIMB_SLOPE_HGT",
    "FLIGHT_OPTIONS",
    "TERRAIN_ENABLE",
    "RTL_ALTITUDE",
    "ALT_HOLD_RTL",
    "RALLY_LIMIT_KM",
    "RALLY_INCL_HOME",
    // `rtl_leg` asks for a copter's too; a plane has none of them.
    "RTL_ALT_M",
    "RTL_ALT",
    "RTL_CLIMB_MIN_M",
    "RTL_CLIMB_MIN",
    "RTL_CONE_SLOPE",
    "RTL_ALT_TYPE",
    "LOIT_RADIUS",
];

/// What the estimate takes from the parameters (SI, radians).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Aircraft {
    /// Indicated airspeeds, m/s.
    pub cruise: f64,
    pub min_speed: f64,
    pub max_speed: f64,
    pub climb: f64,
    pub sink: f64,
    pub sink_min: f64,
    pub land_sink: f64,
    pub height_lag: f64,
    pub pitch_max: f64,
    pub pitch_min: f64,
    pub bank: f64,
    pub roll_time: f64,
    /// rad/s; infinite: no limit.
    pub roll_rate: f64,
    pub l1_period: f64,
    pub l1_damping: f64,
    pub loiter_bank: f64,
    pub wp_radius: f64,
    pub slope_min: f64,
    pub slope_max_height: f64,
    pub climb_slope_height: f64,
    pub immediate_climb: bool,
    pub terrain: bool,
    /// Negative: counter-clockwise.
    pub rtl_radius: f64,
}

/// The aircraft's numbers; None when its parameters lack a cruise airspeed or TECS rates. A missing
/// one is its firmware default.
pub fn aircraft_of(param: Lookup) -> Option<Aircraft> {
    let get = |n: &str| param(n).filter(|v| v.is_finite());
    let centi = |n: &str| get(n).map(|v| v / 100.0);
    let positive = |v: Option<f64>| v.filter(|v| *v > 0.0);
    let cruise = positive(get("AIRSPEED_CRUISE")).or_else(|| positive(centi("TRIM_ARSPD_CM")))?;
    let climb = positive(get("TECS_CLMB_MAX"))?;
    let sink = positive(get("TECS_SINK_MAX"))?;
    let up = positive(get("PTCH_LIM_MAX_DEG").or_else(|| centi("LIM_PITCH_MAX"))).unwrap_or(20.0);
    let down = positive(get("PTCH_LIM_MIN_DEG").or_else(|| centi("LIM_PITCH_MIN")).map(f64::abs)).unwrap_or(25.0);
    let tecs_up = positive(get("TECS_PITCH_MAX")).unwrap_or(up);
    let tecs_down = positive(get("TECS_PITCH_MIN").map(f64::abs)).unwrap_or(down);
    let set = |n: &str| get(n).filter(|v| *v != 0.0);
    let loiter = get("WP_LOITER_RAD").unwrap_or(60.0).abs();
    let signed = set("RTL_RADIUS").or_else(|| set("WP_LOITER_RAD")).unwrap_or(60.0);
    let rtl = match signed.abs() {
        r if r > 1.0 => r,
        _ if loiter > 1.0 => loiter,
        _ => 60.0,
    };
    let bank = positive(get("ROLL_LIMIT_DEG").or_else(|| centi("LIM_ROLL_CD"))).unwrap_or(45.0);
    Some(Aircraft {
        cruise,
        min_speed: get("AIRSPEED_MIN").or_else(|| get("ARSPD_FBW_MIN")).unwrap_or(0.0),
        max_speed: get("AIRSPEED_MAX").or_else(|| get("ARSPD_FBW_MAX")).unwrap_or(f64::INFINITY),
        climb,
        sink,
        sink_min: positive(get("TECS_SINK_MIN")).unwrap_or(2.0),
        land_sink: positive(get("TECS_APPR_SMAX")).unwrap_or(sink),
        height_lag: positive(get("TECS_HDEM_TCONST")).unwrap_or(3.0),
        pitch_max: up.min(tecs_up).to_radians(),
        pitch_min: down.min(tecs_down).to_radians(),
        bank: bank.min(80.0).to_radians(),
        roll_time: positive(get("RLL2SRV_TCONST")).unwrap_or(0.5),
        roll_rate: positive(get("RLL2SRV_RMAX")).map_or(f64::INFINITY, f64::to_radians),
        l1_period: positive(get("NAVL1_PERIOD")).unwrap_or(17.0),
        l1_damping: positive(get("NAVL1_DAMPING")).unwrap_or(0.75),
        loiter_bank: get("NAVL1_LIM_BANK").unwrap_or(0.0).clamp(0.0, 89.0).to_radians(),
        wp_radius: positive(get("WP_RADIUS")).unwrap_or(90.0),
        slope_min: get("ALT_SLOPE_MIN").or_else(|| get("GLIDE_SLOPE_MIN")).unwrap_or(15.0),
        slope_max_height: get("ALT_SLOPE_MAXHGT").or_else(|| get("GLIDE_SLOPE_THR")).unwrap_or(5.0),
        // Not before 4.7.
        climb_slope_height: get("CLIMB_SLOPE_HGT").unwrap_or(0.0),
        immediate_climb: get("FLIGHT_OPTIONS").unwrap_or(0.0) as u32 & IMMEDIATE_CLIMB != 0,
        terrain: get("TERRAIN_ENABLE") != Some(0.0),
        rtl_radius: rtl.copysign(signed),
    })
}

/// A point of the line and its altitude (m AMSL).
pub type Point = (LatLon, f64);

#[derive(Clone, PartialEq, Debug, Default)]
pub struct ExpectedPath {
    /// Broken where the altitude isn't known (no ground under a Terrain leg).
    pub lines: Vec<Vec<Point>>,
    /// The ground was asked for (Terrain altitudes): more of it known changes the path.
    pub on_ground: bool,
    pub tight: Vec<TightLoiter>,
}

/// A loiter circle tighter than the aircraft turns at its bank limit: it may never get round it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TightLoiter {
    /// Mission row.
    pub index: usize,
    /// The circle's center, at the loiter's altitude.
    pub at: Point,
    /// m, as the item (or the parameter it falls back to) has it.
    pub radius: f64,
    /// The least radius (m) it can fly: speed² / (g · tan(bank)), in still air. As the item would
    /// have it: at altitude the autopilot widens the circle as much as the turn widens.
    pub least: f64,
    /// The airspeed (m/s) and bank limit (degrees) that give it.
    pub speed: f64,
    pub bank: f64,
}

/// The mission to fly.
pub struct Route<'a> {
    pub home: Option<&'a MissionItem>,
    pub rows: &'a [Item],
    pub jumps: &'a [JumpLine],
    /// The loiter circles as drawn, with the parameter fallback.
    pub loiters: &'a LoiterPaths,
    pub rally: &'a [Item],
}

/// An altitude to fly at: m AMSL, or above the ground.
#[derive(Clone, Copy, Debug)]
struct Alt {
    z: f64,
    terrain: bool,
}

#[derive(Clone, Copy, Debug)]
struct Target {
    at: LatLon,
    alt: Alt,
}

#[derive(Clone, Copy)]
struct Circle {
    at: LatLon,
    radius: f64,
    /// 1 clockwise, -1 counter-clockwise.
    way: f64,
}

fn wrap_pi(a: f64) -> f64 {
    a - TAU * (a / TAU).round()
}

/// Meters north and east from `a` to `b` (flat, as good as the legs of a mission need).
fn ne(a: LatLon, b: LatLon) -> (f64, f64) {
    let d = b.1 - a.1;
    let across = M_DEG * f64::midpoint(a.0, b.0).to_radians().cos();
    ((b.0 - a.0) * M_DEG, (d - 360.0 * (d / 360.0).round()) * across)
}

fn dist(a: LatLon, b: LatLon) -> f64 {
    let (n, e) = ne(a, b);
    n.hypot(e)
}

fn course_to(a: LatLon, b: LatLon) -> f64 {
    let (n, e) = ne(a, b);
    e.atan2(n)
}

fn moved(p: LatLon, n: f64, e: f64) -> LatLon {
    (p.0 + n / M_DEG, p.1 + e / (M_DEG * p.0.to_radians().cos()))
}

fn ahead(p: LatLon, course: f64, m: f64) -> LatLon {
    moved(p, m * course.cos(), m * course.sin())
}

/// True over indicated airspeed in the standard atmosphere (troposphere).
fn true_over_indicated(alt: f64) -> f64 {
    (1.0 - 2.25577e-5 * alt).max(0.3).powf(-2.12794)
}

/// The rows as flown, each DO_JUMP taken once (as `flown_visits`), the mission ending at a
/// RETURN_TO_LAUNCH or LAND.
fn sequence(rows: &[Item], jumps: &[JumpLine]) -> Vec<usize> {
    let mut at: HashMap<usize, usize> = jumps.iter().filter(|j| j.repeat != 0.0).map(|j| (j.index, j.target_index)).collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while let Some(r) = rows.get(i) {
        if let Some(target) = at.remove(&i) {
            i = target;
            continue;
        }
        out.push(i);
        if matches!(r.item.command, RTL | LAND) {
            break;
        }
        i += 1;
    }
    out
}

/// How a leg's line is flown at the moment.
struct Along {
    acc: f64,
    /// How far along it (0..1), and m left.
    f: f64,
    left: f64,
    steady: bool,
}

/// How a step's altitude is flown.
#[derive(Clone, Copy, PartialEq)]
enum Climb {
    Cruise,
    /// Followed without the lag.
    Takeoff,
    /// That, with the sink limit of an approach.
    Landing,
}

struct Flight<'a> {
    a: Aircraft,
    ground_at: &'a dyn Fn(LatLon) -> Option<f64>,
    pos: LatLon,
    alt: f64,
    /// The altitude asked of the aircraft, after the climb and sink limits.
    demand: f64,
    course: f64,
    roll: f64,
    last_eta: f64,
    speed: f64,
    wanted_speed: f64,
    /// Seconds flown.
    time: f64,
    steps: usize,
    /// The altitude can't be placed: no ground known under a Terrain target.
    lost: bool,
    line: Vec<Point>,
    lines: Vec<Vec<Point>>,
    looked: Option<LatLon>,
}

impl Flight<'_> {
    fn spent(&self) -> bool {
        self.steps >= MAX_STEPS
    }

    fn ratio(&self) -> f64 {
        true_over_indicated(self.alt)
    }

    /// m/s over the ground (still air).
    fn v(&self) -> f64 {
        (self.speed * self.ratio()).max(1.0)
    }

    fn l1(&self) -> f64 {
        self.a.l1_damping * self.a.l1_period * self.v() / PI
    }

    fn here(&self) -> Target {
        Target {
            at: self.pos,
            alt: Alt { z: self.alt, terrain: false },
        }
    }

    /// Between lookups: the ground where it was last asked.
    fn ground(&mut self, p: LatLon) -> Option<f64> {
        let at = match self.looked {
            Some(q) if dist(q, p) < GROUND_STEP_M => q,
            _ => *self.looked.insert(p),
        };
        (self.ground_at)(at)
    }

    fn amsl(&mut self, t: Target) -> Option<f64> {
        if t.alt.terrain { Some(self.ground(t.at)? + t.alt.z) } else { Some(t.alt.z) }
    }

    /// The altitude now for a fixed target: a Terrain one over the ground under the aircraft.
    fn fixed(&mut self, alt: Alt) -> Option<f64> {
        self.amsl(Target { at: self.pos, alt })
    }

    fn record(&mut self) {
        if self.lost {
            return self.cut();
        }
        self.line.push((self.pos, self.alt));
    }

    fn cut(&mut self) {
        let line = std::mem::take(&mut self.line);
        if line.len() > 1 {
            self.lines.push(thin(&line));
        }
    }

    /// Straight up or down to `z` (a QuadPlane's takeoff and landing).
    fn vertical(&mut self, z: f64) {
        (self.alt, self.demand, self.lost) = (z, z, false);
        self.record();
    }

    /// One step with sideways acceleration `acc` (m/s², + right) toward `target` (m AMSL; None: not
    /// known).
    fn step(&mut self, acc: f64, target: Option<f64>, dt: f64, how: Climb) {
        self.steps += 1;
        self.time += dt;
        let (a, v) = (self.a, self.v());
        // Speed: what TECS leaves for it, half the climb and most of the sink it can do.
        let dv = self.wanted_speed - self.speed;
        self.speed += dv.max(-0.9 * a.sink_min * G * dt / v).min(0.5 * a.climb * G * dt / v);
        // Height.
        let was = self.alt;
        self.lost = target.is_none();
        if let Some(target) = target {
            let up = a.climb.min(v * a.pitch_max.sin());
            let sink = if how == Climb::Landing { a.land_sink } else { a.sink };
            let down = sink.min(v * a.pitch_min.sin());
            self.demand += (target - self.demand).max(-down * dt).min(up * dt);
            self.alt = match how {
                Climb::Cruise => self.alt + (self.demand - self.alt) * (1.0 - (-dt / a.height_lag).exp()),
                _ => self.demand,
            };
        }
        // Bank, then turn.
        let bank = (acc / G).atan().max(-a.bank).min(a.bank);
        let roll = (bank - self.roll) * (1.0 - (-dt / a.roll_time).exp());
        self.roll += roll.max(-a.roll_rate * dt).min(a.roll_rate * dt);
        let turn = G * self.roll.tan() * dt / v;
        let across = ((v * dt).powi(2) - (self.alt - was).powi(2)).max(0.0).sqrt();
        self.pos = ahead(self.pos, self.course + turn / 2.0, across);
        self.course = wrap_pi(self.course + turn);
        self.record();
    }

    /// The L1 law's acceleration to turn onto `bearing`. Nearly opposite, it keeps turning the way
    /// it was.
    fn toward(&mut self, bearing: f64) -> f64 {
        let mut eta = wrap_pi(bearing - self.course);
        if eta.abs() > 0.9 * PI && self.last_eta.abs() > 0.5 * PI && eta * self.last_eta < 0.0 {
            eta = self.last_eta;
        }
        self.last_eta = eta;
        4.0 * self.a.l1_damping.powi(2) * self.v().powi(2) / self.l1() * eta.clamp(-FRAC_PI_2, FRAC_PI_2).sin()
    }

    /// Along the line from `from` to `to`.
    fn along(&mut self, from: LatLon, to: LatLon) -> Along {
        let (n, e) = ne(from, to);
        let len = n.hypot(e);
        if len < 0.1 {
            return Along {
                acc: self.toward(course_to(self.pos, to)),
                f: 1.0,
                left: 0.0,
                steady: false,
            };
        }
        let (pn, pe) = ne(from, self.pos);
        let along = (pn * n + pe * e) / len;
        let right = (pe * n - pn * e) / len;
        let behind = pn.hypot(pe);
        let track = e.atan2(n);
        let l1 = self.l1();
        // Well behind the start: to the start first. Else onto the line, at most 45° to it.
        let bearing = if behind > l1 && along < -FRAC_1_SQRT_2 * behind {
            (-pe).atan2(-pn)
        } else {
            track - (right / l1).clamp(-FRAC_1_SQRT_2, FRAC_1_SQRT_2).asin()
        };
        Along {
            acc: self.toward(bearing),
            f: along / len,
            left: len - along,
            steady: right.abs() < 0.5 && self.roll.abs() < 0.004 && wrap_pi(track - self.course).abs() < 0.004,
        }
    }

    /// The circle's radius as flown at this altitude (the air is thinner: it grows).
    fn radius(&self, r: f64) -> f64 {
        let k = self.ratio().powi(2);
        let side = self.a.loiter_bank.tan() * G;
        if side <= 0.0 {
            return r * k;
        }
        let least = self.wanted_speed.powi(2) / side;
        if least > r { r * k } else { (least * k).max(r) }
    }

    /// To and round a circle: the acceleration, and whether it is on it (`was`: it already was).
    fn around(&mut self, c: &Circle, was: bool) -> (f64, bool) {
        let r = self.radius(c.radius);
        let (n, e) = ne(c.at, self.pos);
        let d = n.hypot(e).max(0.1);
        let v = self.v();
        let off = self.course - e.atan2(n);
        let outward = v * off.cos();
        let round = v * off.sin() * c.way;
        let w = TAU / self.a.l1_period;
        let mut hold = (d - r) * w * w + outward * 2.0 * self.a.l1_damping * w;
        if outward > 0.0 && round < 0.0 {
            hold = hold.max(0.0);
        }
        let inward = hold + round.powi(2) / (r / 2.0).max(d);
        let capture = self.toward((-e).atan2(-n)) * c.way;
        // Outside, straight at the center until the turn onto the circle asks for less.
        if d > r && capture < inward {
            (capture * c.way, was)
        } else {
            (inward * c.way, true)
        }
    }

    /// Along the line to a waypoint until it is within `accept` or its finish line is crossed.
    fn fly_line(&mut self, from: LatLon, to: LatLon, accept: &dyn Fn(&Self) -> f64, alt: &mut dyn FnMut(&mut Self, f64) -> Option<f64>, how: Climb) {
        while !self.spent() {
            let l = self.along(from, to);
            let near = accept(self);
            if l.f >= 1.0 || dist(self.pos, to) <= near {
                return;
            }
            let steady = l.steady && l.left > near + 3.0 * self.v();
            let z = alt(self, l.f);
            self.step(l.acc, z, if steady { DT_STEADY } else { DT }, how);
        }
    }

    /// Straight on until it is at `alt`, or `near` enough.
    fn fly_on(&mut self, alt: Alt, how: Climb, done: &dyn Fn(f64) -> bool) {
        let (begin, far) = (self.pos, ahead(self.pos, self.course, 1e5));
        while !self.spent() {
            let Some(z) = self.fixed(alt).filter(|z| !done(self.alt - z)) else { return };
            let acc = self.along(begin, far).acc;
            self.step(acc, Some(z), DT, how);
        }
    }

    /// To a circle and round it until `done` (laps flown, altitude reached); then, with a next
    /// waypoint, on until the heading points at it. `far`: along the line to it first.
    #[allow(clippy::too_many_arguments)]
    fn fly_circle(&mut self, c: &Circle, from: LatLon, mut far: bool, goal: Alt, slope: &mut Slope, next: Option<LatLon>, done: &dyn Fn(&Circling) -> bool) {
        let mut s = Circling::default();
        let (mut on, mut angle, mut was, mut since) = (false, 0.0, 0.0, 0.0);
        // The angle flown when it began to line up.
        let mut lining = None;
        let (mut check_at, mut check_alt) = (3.0, 0.0);
        // Turned since the last lap gained.
        let (mut turned, mut laps_then) = (0.0, 0.0);
        while !self.spent() {
            let line = self.along(from, c.at);
            let r = self.radius(c.radius);
            far = far && dist(self.pos, c.at) > 3.0 * r;
            let heading = self.course;
            let (acc, now_on) = if far { (line.acc, false) } else { self.around(c, on) };
            let target = if on { self.fixed(goal) } else { slope.at(self, line.f) };
            let steady = far && line.steady && line.left > 4.0 * r;
            self.step(acc, target, if steady { DT_STEADY } else { DT }, Climb::Cruise);
            let bearing = course_to(c.at, self.pos);
            turned += wrap_pi(self.course - heading).abs() / TAU;
            if turned > LOST_TURNS {
                return;
            }
            if !on {
                if now_on {
                    (on, since, check_alt) = (true, self.time, self.alt);
                }
                was = bearing;
                continue;
            }
            angle += wrap_pi(bearing - was) * c.way;
            was = bearing;
            s.laps = angle / TAU;
            if s.laps >= laps_then + 1.0 {
                (turned, laps_then) = (0.0, s.laps);
            }
            s.seconds = self.time - since;
            s.reached_alt |= self.fixed(goal).is_some_and(|z| (self.alt - z).abs() < ALT_REACHED_M);
            // It gives up on an altitude it gets no nearer to in three laps.
            if s.laps >= check_at {
                s.stuck = (self.alt - check_alt).abs() < ALT_REACHED_M;
                (check_at, check_alt) = (check_at + 3.0, self.alt);
            }
            if lining.is_none() && !done(&s) {
                continue;
            }
            let Some(next) = next else { return };
            let waited = (angle - *lining.get_or_insert(angle)) / TAU;
            if lined_up(c, self.radius(c.radius), bearing, next, waited) {
                return;
            }
        }
    }
}

#[derive(Default)]
struct Circling {
    laps: f64,
    reached_alt: bool,
    seconds: f64,
    /// It gets no nearer to its altitude.
    stuck: bool,
}

impl Circling {
    /// Whole laps over the same circle add nothing to the line.
    fn same(&self) -> bool {
        self.laps >= 1.0 && (self.reached_alt || self.stuck)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Leg {
    Auto,
    Land,
    Rtl,
}

/// The altitude asked for along a leg, by how far along it is.
enum Slope {
    /// The height over the ground, blended; None: not known where it starts.
    Terrain {
        agl: Option<f64>,
        to: f64,
    },
    /// `change` is left to climb or descend; `least`: a smaller one is made at once.
    Straight {
        from: f64,
        to: f64,
        change: f64,
        least: f64,
        home: f64,
    },
    Level(f64),
}

/// A change of altitude that is sloped, not made at once.
fn sloped(change: f64, least: f64) -> f64 {
    if least <= 0.0 || change.abs() < least { 0.0 } else { change }
}

impl Slope {
    fn new(f: &mut Flight, from: Target, to: Target, leg: Leg, home: f64) -> Self {
        let start = f.amsl(from);
        if to.alt.terrain {
            let ground = f.ground(from.at);
            return Slope::Terrain {
                agl: start.zip(ground).map(|(z, g)| z - g),
                to: to.alt.z,
            };
        }
        let to = to.alt.z;
        let Some(from) = start else { return Slope::Level(to) };
        let now = f.alt <= to && (leg == Leg::Rtl || leg == Leg::Auto && f.a.immediate_climb);
        // A landing always slopes.
        let least = if leg == Leg::Land { f64::MIN_POSITIVE } else { f.a.slope_min };
        let change = if now { 0.0 } else { sloped(to - from, least) };
        Slope::Straight { from, to, change, least, home }
    }

    fn at(&mut self, f: &mut Flight, along: f64) -> Option<f64> {
        match self {
            Slope::Level(z) => Some(*z),
            Slope::Terrain { agl, to } => {
                let (agl, here) = ((*agl)?, f.ground(f.pos)?);
                Some(here + agl + (*to - agl) * along.clamp(0.0, 1.0))
            }
            Slope::Straight { from, to, change, least, home } => {
                if *change == 0.0 || along >= 1.0 || *change > 0.0 && f.alt - *home < f.a.climb_slope_height {
                    return Some(*to);
                }
                let left = 1.0 - along.max(0.0);
                let above = f.a.slope_max_height;
                if *change > 0.0 && above > 0.0 && f.alt > *to - *change * left + above {
                    *change = sloped(*to - f.alt, *least) / left;
                }
                Some((*to - *change * left).max(from.min(*to)).min(from.max(*to)))
            }
        }
    }
}

/// The heading round the circle at `bearing` (from its center) points at `next`, within 10° and 10°
/// more for each lap spent waiting. A `next` inside the circle never lines up: the tangent nearest
/// to passing it counts, the earlier the nearer it is to the center.
fn lined_up(c: &Circle, r: f64, bearing: f64, next: LatLon, laps: f64) -> bool {
    let (n, e) = ne(c.at, next);
    let d = n.hypot(e);
    if d < 0.1 {
        return true;
    }
    let heading = bearing + c.way * FRAC_PI_2;
    let want = if d >= r {
        (e - r * bearing.sin()).atan2(n - r * bearing.cos())
    } else {
        e.atan2(n) + c.way * (FRAC_PI_2 - 2.0 * ((r - d) / (2.0 * r)).asin())
    };
    wrap_pi(want - heading).abs() <= 10f64.to_radians() * (1.0 + laps.floor())
}

/// Points thinned at a time: on a line that keeps circling, the work grows with its square.
const THIN_RUN: usize = 500;

/// The line without the points within THIN_M of it (Douglas-Peucker).
fn thin(line: &[Point]) -> Vec<Point> {
    let place = |p: &Point| {
        let (n, e) = ne(line[0].0, p.0);
        [n, e, p.1]
    };
    let p: Vec<[f64; 3]> = line.iter().map(place).collect();
    let last = line.len() - 1;
    let mut keep = vec![false; line.len()];
    let mut todo: Vec<(usize, usize)> = (0..last).step_by(THIN_RUN).map(|i| (i, (i + THIN_RUN).min(last))).collect();
    for (i, j) in &todo {
        (keep[*i], keep[*j]) = (true, true);
    }
    while let Some((i, j)) = todo.pop() {
        let less = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let d = less(p[j], p[i]);
        let len2 = dot(d, d);
        let mut worst = (THIN_M, None);
        for (k, q) in p.iter().enumerate().take(j).skip(i + 1) {
            let q = less(*q, p[i]);
            let t = if len2 > 0.0 { (dot(q, d) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let off = less(q, d.map(|v| v * t));
            let off = dot(off, off).sqrt();
            if off > worst.0 {
                worst = (off, Some(k));
            }
        }
        if let Some(k) = worst.1 {
            keep[k] = true;
            todo.extend([(i, k), (k, j)]);
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Fly the mission: its expected path; None without home or the parameters it takes. `ground`: m
/// AMSL, None while not known.
pub fn expected_path(r: &Route, param: Lookup, ground: &dyn Fn(LatLon) -> Option<f64>) -> Option<ExpectedPath> {
    let a = aircraft_of(param)?;
    let home = home_set(r.home)?;
    let start = Target {
        at: (home.x, home.y),
        alt: Alt { z: home.z, terrain: false },
    };
    let rows = r.rows;
    let command = |i: usize| rows[i].item.command;
    let mut order = sequence(rows, r.jumps);
    // Those that fly somewhere; the rest (DO_…, delays) don't move the aircraft.
    order.retain(|i| match command(*i) {
        DO_CHANGE_SPEED | RTL | TAKEOFF | VTOL_TAKEOFF | CONTINUE_AND_CHANGE_ALT => true,
        16 | LOITER_UNLIM | LOITER_TURNS | LOITER_TIME | LAND | LOITER_TO_ALT | VTOL_LAND => has_position(&rows[*i].item),
        _ => false,
    });
    let flown: Vec<usize> = order.iter().copied().filter(|i| command(*i) != DO_CHANGE_SPEED).collect();
    if flown.is_empty() {
        return None;
    }
    // A Terrain altitude is above home while the plane has no terrain data.
    let alt_of = |z: f64, frame: u8| match frame {
        TERRAIN | 11 if a.terrain => Alt { z, terrain: true },
        ABSOLUTE | 5 => Alt { z, terrain: false },
        _ => Alt { z: z + home.z, terrain: false },
    };
    let place = |i: usize| Target {
        at: rows[i].at(),
        alt: alt_of(rows[i].item.z, rows[i].item.frame),
    };
    let located = |i: Option<&usize>| {
        let i = *i?;
        (has_position(&rows[i].item) && !matches!(command(i), TAKEOFF | VTOL_TAKEOFF)).then(|| rows[i].at())
    };
    // Off home toward the first place flown to (a takeoff holds the runway's heading, not known).
    let first = flown.iter().filter_map(|i| located(Some(i))).find(|p| dist(start.at, *p) > 1.0);
    let mut f = Flight {
        a,
        ground_at: ground,
        pos: start.at,
        alt: home.z,
        demand: home.z,
        course: first.map_or(0.0, |p| course_to(start.at, p)),
        roll: 0.0,
        last_eta: 0.0,
        speed: a.cruise,
        wanted_speed: a.cruise,
        time: 0.0,
        steps: 0,
        lost: false,
        line: Vec::new(),
        lines: Vec::new(),
        looked: None,
    };
    f.record();

    // By row: a jump may fly one again.
    let mut tight: BTreeMap<usize, TightLoiter> = BTreeMap::new();
    let mut check = |f: &mut Flight, index: usize, c: &Circle, goal: Target| {
        let least = f.wanted_speed.powi(2) / (G * a.bank.tan());
        if c.radius < least {
            let z = f.amsl(goal).unwrap_or(f.alt);
            let own = TightLoiter {
                index,
                at: (c.at, z),
                radius: c.radius,
                least,
                speed: f.wanted_speed,
                bank: a.bank.to_degrees(),
            };
            tight.insert(index, own);
        }
    };

    // Where the leg starts, as the autopilot has it: the item before, not where the aircraft is;
    // None: where the aircraft is (after a takeoff).
    let mut prev = Some(start);
    let mut n = 0; // into `flown`
    for i in order {
        if f.spent() {
            break;
        }
        let it = &rows[i].item;
        let field = |name: &str| get_field(it, name, PLANE).filter(|v| v.is_finite()).unwrap_or(0.0);
        if it.command == DO_CHANGE_SPEED {
            let speed = field("speed");
            if field("speedType") != 0.0 {
                continue; // ground speed: a least one, met in still air
            }
            if speed == -2.0 {
                f.wanted_speed = a.cruise;
            } else if speed > 0.0 && speed >= a.min_speed && speed <= a.max_speed {
                f.wanted_speed = speed;
            }
            continue;
        }
        n += 1;
        let next = located(flown.get(n));
        let from = prev.unwrap_or_else(|| f.here());
        let own_alt = alt_of(it.z, it.frame);
        match it.command {
            TAKEOFF => {
                f.fly_on(own_alt, Climb::Takeoff, &|over| over >= -0.01);
                prev = None;
                continue;
            }
            VTOL_TAKEOFF => {
                if let Some(z) = f.fixed(own_alt) {
                    f.vertical(z);
                }
                prev = None;
                continue;
            }
            CONTINUE_AND_CHANGE_ALT => {
                f.fly_on(own_alt, Climb::Cruise, &|over| over.abs() <= ALT_REACHED_M);
                prev = None;
                continue;
            }
            RTL => {
                // 4.6 renamed ALT_HOLD_RTL (cm) to RTL_ALTITUDE (m).
                let renamed = |n: &str| match n {
                    "ALT_HOLD_RTL" => param("RTL_ALTITUDE").map(|m| m * 100.0).or_else(|| param(n)),
                    _ => param(n),
                };
                let vehicle = VehicleModel {
                    family: PLANE,
                    param: &renamed,
                    rally: r.rally,
                };
                let here = LegEnd::new(f.pos, f.alt, ABSOLUTE);
                let Some((_, back, _)) = rtl_leg(&here, &LegEnd::new(start.at, home.z, ABSOLUTE), &vehicle) else {
                    break;
                };
                let to = Target {
                    at: back.at,
                    alt: if back.hold { f.here().alt } else { alt_of(back.alt, back.frame) },
                };
                let c = Circle {
                    at: to.at,
                    radius: a.rtl_radius.abs(),
                    way: a.rtl_radius.signum(),
                };
                check(&mut f, i, &c, to);
                let from = f.here();
                let mut slope = Slope::new(&mut f, from, to, Leg::Rtl, home.z);
                f.fly_circle(&c, from.at, false, to.alt, &mut slope, None, &Circling::same);
                break;
            }
            _ => {}
        }

        let to = place(i);
        // Already past it (a jump): the leg starts where the aircraft is.
        let leg = if f.along(from.at, to.at).f >= 1.0 { f.here() } else { from };
        if it.command == VTOL_LAND {
            let hold = f.alt;
            f.fly_line(leg.at, to.at, &|_| 0.0, &mut |_, _| Some(hold), Climb::Cruise);
            if let Some(z) = f.fixed(to.alt) {
                f.vertical(z);
            }
            if flown.get(n).is_none_or(|i| command(*i) != VTOL_TAKEOFF) {
                break;
            }
            prev = None;
            continue;
        }
        if it.command == LAND {
            let mut down = Slope::new(&mut f, leg, to, Leg::Land, home.z);
            f.fly_line(leg.at, to.at, &|_| 0.0, &mut |f, x| down.at(f, x), Climb::Landing);
            // Too steep for it: it flies on until it is down.
            f.fly_on(to.alt, Climb::Landing, &|over| over <= 0.01);
            break;
        }
        let mut slope = Slope::new(&mut f, leg, to, Leg::Auto, home.z);
        if let Some(l) = r.loiters.get(&i) {
            let c = Circle {
                at: to.at,
                radius: l.circle.radius,
                way: if l.circle.direction == Some(LoiterDirection::Ccw) { -1.0 } else { 1.0 },
            };
            check(&mut f, i, &c, to);
            let (turns, seconds) = (field("turns"), field("hold"));
            let done = |s: &Circling| match it.command {
                LOITER_TO_ALT => s.reached_alt || s.stuck,
                // Left early only where it would be at the end: a whole number of laps before it.
                LOITER_TURNS => s.laps >= turns || s.same() && (turns - s.laps) % 1.0 < 0.02,
                LOITER_TIME => s.seconds >= seconds || s.same(),
                _ => s.same(),
            };
            f.fly_circle(&c, leg.at, prev.is_some(), to.alt, &mut slope, next, &done);
            // "Exit tangent": the next leg is tracked from where the circle is left, not its center.
            prev = Some(if field("exitTangent") != 0.0 { f.here() } else { to });
            continue;
        }
        let (own, past) = (field("acceptRadius"), field("passRadius"));
        let track = course_to(leg.at, to.at);
        let turn = next.map_or(FRAC_PI_2, |p| wrap_pi(course_to(to.at, p) - track).abs());
        let accept = |f: &Flight| {
            if own > 0.0 {
                own
            } else if past > 0.0 {
                0.0
            } else {
                (a.wp_radius * f.ratio().powi(2)).min(f.l1()) * (turn / FRAC_PI_2).min(1.0)
            }
        };
        let past = past.max(0.0);
        let goal = if past > 0.0 { ahead(to.at, track, past) } else { to.at };
        let stretch = 1.0 + past / dist(leg.at, to.at).max(1.0);
        f.fly_line(leg.at, goal, &accept, &mut |f, x| slope.at(f, x * stretch), Climb::Cruise);
        prev = Some(to);
    }
    f.cut();
    Some(ExpectedPath {
        on_ground: f.looked.is_some(),
        lines: f.lines,
        tight: tight.into_values().collect(),
    })
}

/// Why there is no expected path (its switch is grayed out); None: there can be one. `loaded`: the
/// autopilot's full list is there; MCS never reads it on its own.
pub fn expected_path_off(family: u8, loaded: bool, param: Lookup) -> Option<&'static str> {
    if family != PLANE {
        Some("Only for ArduPlane aircraft.")
    } else if !loaded {
        Some("No parameters loaded: read them first (VEHICLE > Refresh Params).")
    } else if aircraft_of(param).is_none() {
        Some("This vehicle's parameters have no cruise airspeed or TECS climb and sink rates.")
    } else {
        None
    }
}

/// The label on a loiter too tight to fly, and its hover text.
pub fn tight_label(l: &TightLoiter, units: &Units) -> (String, String) {
    let [radius, least] = [l.radius, l.least].map(|m| units.format(Quantity::Dist, m, 0));
    let speed = units.format(Quantity::Speed, l.speed, 0);
    let title = format!(
        "Item {}: a {radius} circle is tighter than this aircraft turns: about {least} at {speed} and its {:.0}° bank limit, in still air. It may keep circling beside it and never go on with the mission, whatever the expected path shows after it.",
        l.index + 1,
        l.bank
    );
    (format!("Too tight: min ~{least}"), title)
}

/// A mission as given to the thread.
pub struct Mission {
    pub home: Option<MissionItem>,
    pub rows: Vec<Item>,
    pub jumps: Vec<JumpLine>,
    pub loiters: LoiterPaths,
    pub rally: Vec<Item>,
}

struct Job {
    mission: Mission,
    params: HashMap<&'static str, f64>,
    ground: Arc<Ground>,
}

/// Keeps a mission's expected path current, while a map shows it.
pub struct Follower {
    /// Why there can't be one.
    pub off: Option<&'static str>,
    /// Asked for since the last `update`, and before that one.
    wanted: Cell<bool>,
    watched: bool,
    of: Option<u64>,
    worker: Worker<Job, Option<Arc<ExpectedPath>>>,
}

impl Default for Follower {
    fn default() -> Self {
        Self {
            off: None,
            wanted: Cell::new(false),
            watched: false,
            of: None,
            worker: Worker::new("expected-path"),
        }
    }
}

impl Follower {
    /// Called by a map in every frame it shows the path. True: another frame is needed for it.
    pub fn want(&self) -> bool {
        self.wanted.set(true);
        !self.watched
    }

    /// The path: may be of the plan just before this one, while that is worked out.
    pub fn latest(&self) -> Option<Arc<ExpectedPath>> {
        self.worker.latest().filter(|_| self.off.is_none())?.as_ref().clone()
    }

    /// Call every frame. `loaded`, `param`: the vehicle's full list. `revision`: the mission's.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        family: u8,
        loaded: bool,
        param: Lookup,
        revision: u64,
        ground: &Arc<Ground>,
        ctx: &egui::Context,
        mission: impl FnOnce() -> Mission,
    ) {
        self.off = expected_path_off(family, loaded, param);
        self.watched = self.wanted.take();
        if !self.watched || self.off.is_some() {
            return;
        }
        let params: HashMap<&'static str, f64> = PARAMS.iter().filter_map(|n| Some((*n, param(n)?))).collect();
        let mut h = DefaultHasher::new();
        revision.hash(&mut h);
        for n in PARAMS {
            params.get(n).map(|v| v.to_bits()).hash(&mut h);
        }
        // More ground matters only where a leg follows it.
        let on_ground = self.latest().is_some_and(|p| p.on_ground);
        on_ground.then(|| ground.revision()).hash(&mut h);
        let of = Some(h.finish());
        if self.of == of {
            return;
        }
        self.of = of;
        let (mission, ground) = (mission(), ground.clone());
        self.worker.request(Job { mission, params, ground }, || {
            let ctx = ctx.clone();
            (work, move || ctx.request_repaint())
        });
    }
}

fn work(job: Job) -> Option<Arc<ExpectedPath>> {
    let Job { mission: m, params, ground } = job;
    let route = Route {
        home: m.home.as_ref(),
        rows: &m.rows,
        jumps: &m.jumps,
        loiters: &m.loiters,
        rally: &m.rally,
    };
    expected_path(&route, &|n| params.get(n).copied(), &|p| ground.at(p).height()).map(Arc::new)
}

#[cfg(test)]
mod tests {
    use mcs_mission::DO_JUMP;
    use mcs_mission::mission_commands::COPTER;

    use super::super::jumps::mission_jumps;
    use super::super::radii::mission_radii;
    use super::super::terrain_legs::loiter_paths;
    use super::*;

    const H: LatLon = (41.86, -87.6);
    const HOME: f64 = 200.0;
    /// ArduPlane 4.7's defaults.
    const DEFAULTS: [(&str, f64); 19] = [
        ("AIRSPEED_CRUISE", 20.0),
        ("AIRSPEED_MIN", 12.0),
        ("AIRSPEED_MAX", 30.0),
        ("TECS_CLMB_MAX", 5.0),
        ("TECS_SINK_MAX", 5.0),
        ("TECS_SINK_MIN", 2.0),
        ("TECS_HDEM_TCONST", 3.0),
        ("PTCH_LIM_MAX_DEG", 20.0),
        ("PTCH_LIM_MIN_DEG", -25.0),
        ("ROLL_LIMIT_DEG", 45.0),
        ("NAVL1_PERIOD", 17.0),
        ("NAVL1_DAMPING", 0.75),
        ("WP_RADIUS", 90.0),
        ("WP_LOITER_RAD", 60.0),
        ("ALT_SLOPE_MIN", 15.0),
        ("ALT_SLOPE_MAXHGT", 5.0),
        ("CLIMB_SLOPE_HGT", 25.0),
        ("FLIGHT_OPTIONS", 0.0),
        ("RTL_ALTITUDE", 100.0),
    ];
    type Changed<'a> = &'a [(&'a str, f64)];

    /// `p`: param1 to param4.
    fn row(command: u16, north: f64, east: f64, z: f64, [param1, param2, param3, param4]: [f64; 4]) -> Item {
        let item = MissionItem {
            command,
            frame: 3,
            param1,
            param2,
            param3,
            param4,
            ..MissionItem::home(H.0 + north, H.1 + east, z)
        };
        Item {
            uid: 0,
            item,
            locks: vec![],
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }
    fn wp(north: f64, east: f64, z: f64) -> Item {
        row(16, north, east, z, [0.0; 4])
    }
    /// Without a position.
    fn cmd(command: u16, z: f64, param1: f64, param2: f64) -> Item {
        let mut r = row(command, 0.0, 0.0, z, [param1, param2, 0.0, 0.0]);
        (r.item.x, r.item.y) = (0.0, 0.0);
        r
    }
    fn takeoff(z: f64) -> Item {
        cmd(TAKEOFF, z, 0.0, 0.0)
    }
    fn turns(north: f64, n: f64, radius: f64) -> Item {
        row(LOITER_TURNS, north, 0.0, 100.0, [n, 0.0, radius, 0.0])
    }
    fn frame(mut r: Item, frame: u8) -> Item {
        r.item.frame = frame;
        r
    }

    fn fly_over(rows: &[Item], changed: Changed, ground: &dyn Fn(LatLon) -> Option<f64>) -> ExpectedPath {
        let param = |n: &str| changed.iter().chain(&DEFAULTS).find(|p| p.0 == n).map(|p| p.1);
        let home = MissionItem::home(H.0, H.1, HOME);
        let route = Route {
            home: Some(&home),
            rows,
            jumps: &mission_jumps(Some(&home), rows, PLANE, 1),
            loiters: &loiter_paths(rows, PLANE, &mission_radii(rows, PLANE, &param)),
            rally: &[],
        };
        expected_path(&route, &param, ground).unwrap()
    }
    fn fly(rows: &[Item], changed: Changed) -> ExpectedPath {
        fly_over(rows, changed, &|_| Some(HOME))
    }
    fn all(p: &ExpectedPath) -> Vec<Point> {
        p.lines.concat()
    }
    fn at(north: f64, east: f64) -> LatLon {
        (H.0 + north, H.1 + east)
    }
    fn most(v: impl Iterator<Item = f64>) -> f64 {
        v.fold(f64::NEG_INFINITY, f64::max)
    }
    fn north(p: &ExpectedPath) -> f64 {
        most(all(p).iter().map(|q| q.0.0)) - H.0
    }
    /// Altitude above home where the line first comes within `m` of a point.
    fn alt_near(p: &ExpectedPath, to: LatLon, m: f64) -> f64 {
        for w in p.lines.iter().flat_map(|l| l.windows(2)) {
            let n = (dist(w[0].0, w[1].0) / 5.0).ceil().max(1.0);
            for k in 0..=n as usize {
                let t = k as f64 / n;
                let mix = |a: f64, b: f64| a + (b - a) * t;
                if dist((mix(w[0].0.0, w[1].0.0), mix(w[0].0.1, w[1].0.1)), to) <= m {
                    return mix(w[0].1, w[1].1) - HOME;
                }
            }
        }
        panic!("never there");
    }
    #[track_caller]
    fn within(v: f64, from: f64, to: f64) {
        assert!(v > from && v < to, "{v} is not within {from} to {to}");
    }

    /// ~3.3 km north at 100 m, then ~4.4 km to a circle at `z`.
    fn climbing(z: f64, f: u8) -> [Item; 4] {
        let circle = row(LOITER_TO_ALT, 0.07, 0.0, z, [0.0, 100.0, 0.0, 0.0]);
        [takeoff(100.0), frame(wp(0.03, 0.0, 100.0), f), frame(circle, f), frame(wp(0.07, 0.04, z), f)]
    }

    #[test]
    fn a_loiter_to_alt_climbs_and_descends_on_the_way() {
        let halfway = |z, p: Changed| alt_near(&fly(&climbing(z, 3), p), at(0.05, 0.0), 20.0);
        let arriving = |z| alt_near(&fly(&climbing(z, 3), &[]), at(0.07, 0.0), 150.0);
        within(halfway(300.0, &[]), 185.0, 205.0);
        within(halfway(40.0, &[]), 65.0, 80.0);
        within(arriving(300.0), 280.0, 301.0);
        within(arriving(1500.0), 100.0, 1300.0);
        // FLIGHT_OPTIONS bit 14 climbs at once (descents still slope), ALT_SLOPE_MIN 0 does both.
        let now = [("FLIGHT_OPTIONS", f64::from(IMMEDIATE_CLIMB))];
        within(halfway(300.0, &now), 299.5, 300.5);
        within(halfway(40.0, &now) - halfway(40.0, &[]), -0.5, 0.5);
        within(halfway(300.0, &[("ALT_SLOPE_MIN", 0.0)]), 299.5, 300.5);
        within(halfway(40.0, &[("ALT_SLOPE_MIN", 0.0)]), 39.5, 40.5);
        // On to the next waypoint once lined up.
        let end = *all(&fly(&climbing(300.0, 3), &[])).last().unwrap();
        assert!(dist(end.0, at(0.07, 0.04)) < 91.0);
    }

    #[test]
    fn names_before_a_rename() {
        let old = |n: &str| match n {
            "GLIDE_SLOPE_MIN" => Some(0.0),
            "TRIM_ARSPD_CM" => Some(2200.0),
            "LIM_ROLL_CD" => Some(3000.0),
            "TECS_CLMB_MAX" | "TECS_SINK_MAX" => Some(5.0),
            _ => None,
        };
        let a = aircraft_of(&old).unwrap();
        assert_eq!((a.slope_min, a.cruise, a.rtl_radius), (0.0, 22.0, 60.0));
        assert!((a.bank.to_degrees() - 30.0).abs() < 1e-9);
    }

    #[test]
    fn circles_up_what_the_leg_is_too_steep_for() {
        let lap = |rate: f64| {
            let p = fly(&climbing(1500.0, 3), &[("TECS_CLMB_MAX", rate)]);
            let on: Vec<Point> = all(&p).into_iter().filter(|q| dist(q.0, at(0.07, 0.0)) < 125.0).collect();
            let m: f64 = on.windows(2).map(|w| dist(w[0].0, w[1].0)).sum();
            (m, most(on.iter().map(|q| q.1)) - HOME)
        };
        let (slow, fast) = (lap(4.0), lap(6.0));
        assert!(slow.1 > 1494.0 && slow.0 > fast.0 * 1.3, "{slow:?} {fast:?}");
    }

    #[test]
    fn over_the_ground_the_height_is_blended() {
        let slope = |p: LatLon| HOME + (p.0 - H.0) * 2000.0;
        let options = [("FLIGHT_OPTIONS", f64::from(IMMEDIATE_CLIMB))];
        let p = fly_over(&climbing(300.0, 10), &options, &|p| Some(slope(p)));
        let there = at(0.05, 0.0);
        within(alt_near(&p, there, 20.0) + HOME - slope(there), 185.0, 210.0);
        assert!(p.on_ground);
        // No ground known: those legs aren't drawn at a guess.
        assert!(north(&fly_over(&climbing(300.0, 10), &[], &|_| None)) < 0.03);
    }

    #[test]
    fn a_terrain_loiter_follows_the_ground_under_the_aircraft() {
        // Rising 5% to the east: 30 m from one side of the circle to the other.
        let ground = |p: LatLon| HOME + (p.1 - H.1) * 83_000.0 * 0.05;
        let rows = [
            takeoff(100.0),
            frame(wp(0.02, 0.0, 100.0), 10),
            frame(turns(0.04, 2.0, 300.0), 10),
            frame(wp(0.07, 0.0, 100.0), 10),
        ];
        let p = all(&fly_over(&rows, &[], &|p| Some(ground(p))));
        let on: Vec<Point> = p.into_iter().filter(|q| (dist(q.0, rows[2].at()) - 305.0).abs() < 25.0).collect();
        assert!(on.len() > 20);
        on.iter().for_each(|q| within(q.1 - ground(q.0), 92.0, 108.0));
    }

    #[test]
    fn turns_are_cut_overshot_and_wider_with_speed() {
        let corner = [takeoff(100.0), wp(0.03, 0.0, 100.0), wp(0.03, 0.04, 100.0)];
        let cut = all(&fly(&corner, &[])).iter().map(|q| dist(q.0, at(0.03, 0.0))).fold(f64::MAX, f64::min);
        assert!(cut > 20.0);
        let over = |name, v| north(&fly(&corner, &[("WP_RADIUS", 5.0), (name, v)]));
        let plain = over("WP_LOITER_RAD", 60.0);
        assert!((plain - 0.03) * M_DEG > 20.0);
        assert!(over("ROLL_LIMIT_DEG", 20.0) > plain && over("AIRSPEED_CRUISE", 28.0) > plain);
        // DO_CHANGE_SPEED counts from the leg after it, within AIRSPEED_MIN and MAX.
        let at_speed = |v: f64| {
            let first = row(16, 0.03, 0.0, 100.0, [0.0, 5.0, 0.0, 0.0]);
            north(&fly(&[takeoff(100.0), cmd(DO_CHANGE_SPEED, 0.0, 0.0, v), first, wp(0.03, 0.04, 100.0)], &[]))
        };
        assert!(at_speed(29.0) > at_speed(20.0));
        within(at_speed(99.0) - at_speed(20.0), -1e-8, 1e-8);
    }

    #[test]
    fn landing_and_returning_end_it() {
        let rows = [takeoff(100.0), wp(0.03, 0.0, 60.0), row(LAND, 0.02, 0.0, 0.0, [0.0; 4]), wp(0.1, 0.0, 100.0)];
        let end = *all(&fly(&rows, &[])).last().unwrap();
        assert!((end.1 - HOME).abs() < 0.05 && dist(end.0, at(0.02, 0.0)) < 60.0);
        // Home at RTL_ALTITUDE, a jump taken once, not to a region of interest.
        let rows = [
            takeoff(100.0),
            wp(0.02, 0.0, 150.0),
            row(195, 1.0, 1.0, 0.0, [0.0; 4]),
            wp(0.02, 0.02, 150.0),
            cmd(DO_JUMP, 0.0, 2.0, -1.0),
            cmd(RTL, 0.0, 0.0, 0.0),
        ];
        let p = fly(&rows, &[]);
        let end = *all(&p).last().unwrap();
        assert!((end.1 - HOME - 100.0).abs() < 5.0 && dist(end.0, H) < 90.0 && north(&p) < 0.03);
    }

    #[test]
    fn no_climb_beyond_the_limits() {
        let steepest = |name, v| {
            let p = fly(&[takeoff(400.0), wp(0.05, 0.0, 400.0)], &[(name, v)]);
            most(p.lines[0].windows(2).map(|w| (w[1].1 - w[0].1) / dist(w[0].0, w[1].0).max(0.1)))
        };
        assert!(steepest("TECS_CLMB_MAX", 5.0) < 5.0 / 375f64.sqrt() + 0.01);
        assert!(steepest("TECS_PITCH_MAX", 5.0) < 5f64.to_radians().tan() + 0.01);
    }

    #[test]
    fn what_cannot_be_flown_ends_too() {
        // 10 m circle, 10° of bank.
        let rows = [takeoff(100.0), turns(0.03, 500.0, 10.0), wp(0.06, 0.0, 100.0)];
        assert!(north(&fly(&rows, &[("ROLL_LIMIT_DEG", 10.0)])) > 0.058);
        // SITL's plane-jet, and faster.
        for cruise in [22.0, 55.0, 85.0] {
            for radius in [2.0, 30.0, 1000.0] {
                for command in [LOITER_UNLIM, LOITER_TURNS, LOITER_TO_ALT] {
                    let p = if command == LOITER_TO_ALT {
                        [0.0, radius, 0.0, 0.0]
                    } else {
                        [3.0, 0.0, radius, 0.0]
                    };
                    let jet = [
                        ("ROLL_LIMIT_DEG", 70.0),
                        ("NAVL1_PERIOD", 18.0),
                        ("WP_RADIUS", 140.0),
                        ("TECS_CLMB_MAX", 14.0),
                        ("TECS_SINK_MAX", 16.0),
                        ("AIRSPEED_MAX", 90.0),
                        ("RLL2SRV_TCONST", 0.3),
                        ("RLL2SRV_RMAX", 90.0),
                        ("AIRSPEED_CRUISE", cruise),
                    ];
                    let p = fly(&[wp(0.03, 0.0, 100.0), row(command, 0.07, 0.0, 300.0, p), wp(0.11, 0.02, 300.0)], &jet);
                    assert!(all(&p).len() < 1500 && north(&p) > 0.107, "{cruise} m/s, {radius} m, {command}");
                }
            }
        }
    }

    #[test]
    fn marks_the_circles_tighter_than_the_bank_allows() {
        let speed = |v| cmd(DO_CHANGE_SPEED, 0.0, 0.0, v);
        let of = |rows: &[Item], p: Changed| -> Vec<(usize, i64)> { fly(rows, p).tight.iter().map(|t| (t.index, t.least.round() as i64)).collect() };
        // 45° of bank: 20 m/s needs 400 / 9.81 = 41 m, 28 m/s 80 m.
        let one = |north, r| turns(north, 1.0, r);
        let rows = [
            takeoff(100.0),
            one(0.03, 10.0),
            one(0.06, 40.0),
            one(0.09, 42.0),
            speed(28.0),
            one(0.12, 60.0),
            one(0.15, -60.0),
            one(0.18, 90.0),
        ];
        assert_eq!(of(&rows, &[]), [(1, 41), (2, 41), (5, 80), (6, 80)]);
        assert_eq!(of(&[takeoff(100.0), one(0.03, 60.0)], &[("ROLL_LIMIT_DEG", 30.0)]), [(1, 71)]);
        assert_eq!(fly(&rows[..2], &[]).tight[0].at, (at(0.03, 0.0), HOME + 100.0));
        // Radius 0 is WP_LOITER_RAD; the circle over home after a RETURN_TO_LAUNCH counts too.
        let rows = [takeoff(100.0), one(0.03, 0.0), cmd(RTL, 0.0, 0.0, 0.0)];
        assert_eq!(of(&rows, &[("WP_LOITER_RAD", 30.0)]), [(1, 41), (2, 41)]);
    }

    #[test]
    fn why_there_is_none() {
        let param = |n: &str| DEFAULTS.iter().find(|p| p.0 == n).map(|p| p.1);
        assert_eq!(expected_path_off(PLANE, true, &param), None);
        assert!(expected_path_off(PLANE, false, &param).unwrap().contains("No parameters loaded"));
        assert!(expected_path_off(COPTER, true, &param).unwrap().contains("Only for ArduPlane"));
        assert!(expected_path_off(PLANE, true, &|_| None).unwrap().contains("TECS"));
    }
}
