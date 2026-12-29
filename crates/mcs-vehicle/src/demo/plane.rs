//! How the demo's plane flies: a coordinated turn toward the target, a limited climb rate, a steady
//! wind. Good to look at, not a flight model (that is SITL, on the desktop). It flies the mission it
//! holds: waypoints, loiters, DO_JUMP, RTL, landing.

use std::collections::HashMap;

use mcs_geo::{EQUATOR_M_PER_DEG as M_PER_DEG, wrap180};
use mcs_mission::{MissionItem, mav_cmd, mav_frame};

use super::params::Params;

/// On Meigs Field's old runway, Chicago, as in samples/: latitude, longitude, m MSL.
pub const HOME: (f64, f64, f64) = (41.8594298, -87.6086869, 181.1);
/// It blows from there: degrees, m/s.
pub const WIND: (f64, f64) = (250.0, 4.0);
const G: f64 = 9.81;
pub const MAX_BANK: f64 = 45.0;

/// ArduPlane's mode numbers.
pub mod mode {
    pub const MANUAL: u32 = 0;
    pub const CIRCLE: u32 = 1;
    pub const AUTO: u32 = 10;
    pub const RTL: u32 = 11;
    pub const LOITER: u32 = 12;
    pub const TAKEOFF: u32 = 13;
    pub const GUIDED: u32 = 15;
    /// The ones it flies: no Q modes, it isn't a VTOL.
    pub const ALL: [u32; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 15];
}

/// `m` meters along `bearing`. The earth is flat: the demo stays within a few km.
pub fn moved(lat: f64, lon: f64, bearing: f64, m: f64) -> (f64, f64) {
    let (east, north) = bearing.to_radians().sin_cos();
    (lat + m * north / M_PER_DEG, lon + m * east / (M_PER_DEG * lat.to_radians().cos()))
}

/// Meters and bearing from `a` to `b`.
fn toward(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let north = (b.0 - a.0) * M_PER_DEG;
    let east = wrap180(b.1 - a.1) * M_PER_DEG * a.0.to_radians().cos();
    (north.hypot(east), east.atan2(north).to_degrees().rem_euclid(360.0))
}

#[derive(Clone, Copy)]
struct Orbit {
    at: (f64, f64),
    radius: f64,
    /// 1: clockwise, -1: counter-clockwise.
    dir: f64,
}

/// Where guidance wants it: the course over the ground, degrees, and m MSL.
#[derive(Clone, Copy)]
struct Target {
    course: f64,
    alt: f64,
}

/// What NAV_CONTROLLER_OUTPUT says.
#[derive(Clone, Copy, Default)]
pub struct Nav {
    pub distance: f64,
    pub bearing: f64,
    pub crosstrack: f64,
}

pub struct Plane {
    /// The ground is as high everywhere.
    pub home: (f64, f64, f64),
    pub at: (f64, f64),
    /// m MSL
    pub alt: f64,
    /// Degrees, as are roll and pitch.
    pub heading: f64,
    pub roll: f64,
    pub pitch: f64,
    /// Degrees a second about each axis.
    pub rates: [f64; 3],
    pub airspeed: f64,
    pub climb: f64,
    /// %
    pub throttle: f64,
    pub on_ground: bool,
    pub armed: bool,
    pub mode: u32,
    pub mission: Vec<MissionItem>,
    /// The item flown, from 1.
    pub current: usize,
    pub nav: Nav,
    /// m MSL and m/s it is told to fly; None: nothing.
    pub commanded: Option<(f64, f64)>,
    /// Roll and pitch it steers to.
    pub demanded: (f64, f64),
    /// Ah
    pub used: f64,
    /// s
    pub time: f64,
    /// For the ground station: severity (MAV_SEVERITY) and text.
    pub said: Vec<(u8, String)>,
    /// Items reached since they were last sent.
    pub reached: Vec<usize>,
    /// Jumps left, by item.
    jumps: HashMap<usize, i64>,
    loiter_since: Option<f64>,
    guided: Option<((f64, f64), f64)>,
    loiter: Option<((f64, f64), f64)>,
    /// From "Change altitude", until the next waypoint.
    other_alt: Option<f64>,
    low_said: bool,
}

/// Of the battery: Ah.
pub const CAPACITY: f64 = 5.0;
const INFO: u8 = 6;
const CRITICAL: u8 = 2;

impl Plane {
    /// On the ground at `home`, disarmed, with a full battery.
    pub fn new(home: (f64, f64, f64), heading: f64) -> Self {
        Self {
            home,
            at: (home.0, home.1),
            alt: home.2,
            heading: heading.rem_euclid(360.0),
            roll: 0.0,
            pitch: 0.0,
            rates: [0.0; 3],
            airspeed: 0.0,
            climb: 0.0,
            throttle: 0.0,
            on_ground: true,
            armed: false,
            mode: mode::MANUAL,
            mission: Vec::new(),
            current: 1,
            nav: Nav::default(),
            commanded: None,
            demanded: (0.0, 0.0),
            used: 0.0,
            time: 0.0,
            said: Vec::new(),
            reached: Vec::new(),
            jumps: HashMap::new(),
            loiter_since: None,
            guided: None,
            loiter: None,
            other_alt: None,
            low_said: false,
        }
    }

    /// In the air on its way to the first waypoint: something to watch from the start.
    pub fn fly(&mut self, mission: Vec<MissionItem>, p: &Params) {
        self.current = mission.iter().position(|i| i.command == mav_cmd::NAV_WAYPOINT).map_or(1, |i| i + 1);
        if let Some(wp) = mission.get(self.current - 1) {
            self.heading = toward(self.at, (wp.x, wp.y)).1;
        }
        self.mission = mission;
        self.alt = self.home.2 + 100.0;
        self.airspeed = p.get("AIRSPEED_CRUISE");
        (self.on_ground, self.armed, self.mode) = (false, true, mode::AUTO);
        self.throttle = 45.0;
        self.used = 0.6;
    }

    fn say(&mut self, severity: u8, text: impl Into<String>) {
        self.said.push((severity, text.into()));
    }

    // ---- commands

    pub fn arm(&mut self, on: bool, force: bool) -> bool {
        if on == self.armed {
            return true;
        }
        if !on && !self.on_ground && !force {
            self.say(CRITICAL, "Disarm: the plane is flying");
            return false;
        }
        self.armed = on;
        self.say(INFO, if on { "Throttle armed" } else { "Throttle disarmed" });
        true
    }

    pub fn set_mode(&mut self, to: u32) -> bool {
        if !mode::ALL.contains(&to) {
            return false;
        }
        if to != self.mode {
            self.mode = to;
            (self.loiter_since, self.other_alt) = (None, None);
            match to {
                mode::LOITER | mode::CIRCLE => self.loiter = Some((self.at, self.alt)),
                mode::GUIDED => self.guided = Some((self.at, self.alt)),
                _ => {}
            }
        }
        true
    }

    /// `alt`: m MSL.
    pub fn fly_to(&mut self, at: (f64, f64), alt: f64) {
        self.set_mode(mode::GUIDED);
        self.guided = Some((at, alt));
    }

    pub fn change_altitude(&mut self, alt: f64) {
        match (self.mode, &mut self.guided, &mut self.loiter) {
            (mode::GUIDED, Some(g), _) => g.1 = alt,
            (mode::LOITER | mode::CIRCLE, _, Some(l)) => l.1 = alt,
            _ => self.other_alt = Some(alt),
        }
    }

    pub fn set_current(&mut self, seq: usize) -> bool {
        let Some(item) = seq.checked_sub(1).and_then(|i| self.mission.get(i)) else {
            return false;
        };
        let text = format!("Mission: {seq} {}", name(item.command));
        self.current = seq;
        self.loiter_since = None;
        self.jumps.clear();
        self.say(INFO, text);
        true
    }

    pub fn set_mission(&mut self, items: Vec<MissionItem>) {
        self.mission = items;
        self.jumps.clear();
        self.loiter_since = None;
        if self.current > self.mission.len() {
            self.current = 1;
        }
    }

    // ---- flying

    pub fn step(&mut self, dt: f64, p: &Params) {
        self.time += dt;
        let was = [self.roll, self.pitch, self.heading];
        let target = if self.armed { self.guidance(p) } else { None };
        let (mut want_roll, mut want_climb, mut want_speed) = (0.0, 0.0, 0.0);
        if let Some(t) = target {
            want_speed = p.get("AIRSPEED_CRUISE");
            if !self.on_ground {
                want_roll = (wrap180(t.course - self.heading) * 1.5).clamp(-MAX_BANK, MAX_BANK);
                want_climb = ((t.alt - self.alt) * 0.25).clamp(-4.0, 5.0);
            } else if self.airspeed > 12.0 {
                // The takeoff run is over.
                self.on_ground = false;
                self.climb = 1.0;
            }
        }
        self.commanded = target.map(|t| (t.alt, want_speed));

        let faster = if self.on_ground && want_speed < self.airspeed { 3.0 } else { 2.0 };
        self.airspeed += (want_speed - self.airspeed).clamp(-faster * dt, faster * dt);
        if !self.on_ground && self.armed {
            self.airspeed = self.airspeed.max(10.0);
        }

        let bank = if self.on_ground { 0.0 } else { want_roll };
        self.roll += (bank - self.roll).clamp(-40.0 * dt, 40.0 * dt);
        if !self.on_ground && self.airspeed > 1.0 {
            let turn = (G * self.roll.to_radians().tan() / self.airspeed).to_degrees();
            self.heading = (self.heading + turn * dt).rem_euclid(360.0);
        }

        let pitch = |climb: f64, speed: f64| climb.atan2(speed.max(1.0)).to_degrees() + 2.0;
        if self.on_ground {
            (self.climb, self.pitch, self.demanded) = (0.0, 0.0, (0.0, 0.0));
        } else {
            if !self.armed {
                // It glides.
                want_climb = -2.0;
            }
            self.demanded = (want_roll, pitch(want_climb, self.airspeed));
            self.climb += (want_climb - self.climb).clamp(-2.0 * dt, 2.0 * dt);
            self.alt += self.climb * dt;
            if self.alt <= self.home.2 && self.climb < 0.0 {
                self.touch_down();
            }
            self.alt = self.alt.max(self.home.2);
            self.pitch = if self.on_ground { 0.0 } else { pitch(self.climb, self.airspeed) };
        }
        self.throttle = match (self.armed, self.on_ground) {
            (false, _) => 0.0,
            (true, true) => target.map_or(0.0, |_| 100.0),
            (true, false) => (40.0 + self.climb * 8.0 + (want_speed - self.airspeed) * 5.0).clamp(0.0, 100.0),
        };

        let (north, east) = self.over_ground();
        let speed = north.hypot(east);
        if speed > 0.01 {
            self.at = moved(self.at.0, self.at.1, east.atan2(north).to_degrees(), speed * dt);
        }
        if dt > 0.0 {
            self.rates = [self.roll - was[0], self.pitch - was[1], wrap180(self.heading - was[2])].map(|d| d / dt);
        }
        self.used = (self.used + self.amps() * dt / 3600.0).min(CAPACITY);
        self.check_battery(p);
    }

    /// Its velocity north and east, m/s: through the air, and the wind.
    pub fn over_ground(&self) -> (f64, f64) {
        let (e, n) = self.heading.to_radians().sin_cos();
        let (we, wn) = WIND.0.to_radians().sin_cos();
        let wind = if self.on_ground { 0.0 } else { WIND.1 };
        (self.airspeed * n - wind * wn, self.airspeed * e - wind * we)
    }

    pub fn amps(&self) -> f64 {
        0.6 + if self.armed { self.throttle * 0.35 } else { 0.0 }
    }

    /// % left.
    pub fn charge(&self) -> f64 {
        100.0 * (1.0 - self.used / CAPACITY)
    }

    /// Of one of its four cells.
    pub fn volts(&self) -> f64 {
        3.5 + 0.7 * (1.0 - self.used / CAPACITY) - self.amps() * 0.004
    }

    /// The low battery failsafe: said once, and home unless its action is None.
    fn check_battery(&mut self, p: &Params) {
        if self.charge() > 25.0 {
            self.low_said = false;
        }
        if self.charge() >= 20.0 || self.low_said {
            return;
        }
        self.low_said = true;
        let text = format!("Battery 1 is low {:.2}V used {:.0} mAh", self.volts() * 4.0, self.used * 1000.0);
        self.say(CRITICAL, text);
        if self.armed && !self.on_ground && p.get("BATT_FS_LOW_ACT") != 0.0 && self.mode != mode::RTL {
            self.set_mode(mode::RTL);
            self.say(CRITICAL, "Battery failsafe: RTL");
        }
    }

    fn touch_down(&mut self) {
        self.on_ground = true;
        self.climb = 0.0;
        self.airspeed = self.airspeed.min(8.0);
        if self.armed {
            self.armed = false;
            self.say(INFO, "Landed");
            self.say(INFO, "Throttle disarmed");
        }
        // Armed again in Auto, it flies the mission from the start.
        self.current = 1;
        self.jumps.clear();
    }

    /// None: nothing. The manual modes hold heading and altitude.
    fn guidance(&mut self, p: &Params) -> Option<Target> {
        let hold = Target {
            course: self.heading,
            alt: self.other_alt.unwrap_or(self.alt),
        };
        let circle = |at| Orbit {
            at,
            radius: loiter_radius(p),
            dir: 1.0,
        };
        match self.mode {
            mode::AUTO => return self.auto(p),
            mode::RTL => {
                let home = (self.home.0, self.home.1);
                return Some(self.orbit(circle(home), self.home.2 + p.get("RTL_ALTITUDE")));
            }
            mode::GUIDED => {
                if let Some((at, alt)) = self.guided {
                    return Some(self.orbit(circle(at), alt));
                }
            }
            mode::LOITER | mode::CIRCLE => {
                if let Some((at, alt)) = self.loiter {
                    return Some(self.orbit(circle(at), alt));
                }
            }
            mode::TAKEOFF => {
                let alt = self.home.2 + p.get("TKOFF_ALT");
                if self.alt >= alt - 2.0 {
                    self.set_mode(mode::LOITER);
                }
                return Some(Target { course: self.heading, alt });
            }
            _ => self.nav.distance = 0.0,
        }
        (!self.on_ground).then_some(hold)
    }

    fn auto(&mut self, p: &Params) -> Option<Target> {
        // Each turn is done with an item: only jumps in a circle go on for longer.
        for _ in 0..=self.mission.len() {
            let Some(item) = self.mission.get(self.current - 1).cloned() else {
                self.say(INFO, "Mission complete, changing mode to RTL");
                self.set_mode(mode::RTL);
                return self.guidance(p);
            };
            let alt = if item.frame == mav_frame::GLOBAL { item.z } else { self.home.2 + item.z };
            let to = (item.x, item.y);
            let (d, bearing) = toward(self.at, to);
            match item.command {
                mav_cmd::NAV_TAKEOFF if self.alt < alt - 2.0 => return Some(Target { course: self.heading, alt }),
                mav_cmd::NAV_TAKEOFF => self.done(d, &item),
                mav_cmd::NAV_LOITER_UNLIM | mav_cmd::NAV_LOITER_TURNS | mav_cmd::NAV_LOITER_TIME | mav_cmd::NAV_LOITER_TO_ALT => {
                    let r = if item.command == mav_cmd::NAV_LOITER_TO_ALT {
                        item.param2
                    } else {
                        item.param3
                    };
                    let orbit = Orbit {
                        at: to,
                        radius: if r == 0.0 { loiter_radius(p) } else { r.abs() },
                        dir: if r < 0.0 { -1.0 } else { 1.0 },
                    };
                    let alt = self.other_alt.unwrap_or(alt);
                    if self.loiter_since.is_none() && d < orbit.radius + 25.0 {
                        self.loiter_since = Some(self.time);
                    }
                    let lap = std::f64::consts::TAU * orbit.radius / p.get("AIRSPEED_CRUISE").max(1.0);
                    let over = self.loiter_since.map(|t| self.time - t).is_some_and(|so_far| match item.command {
                        mav_cmd::NAV_LOITER_TIME => so_far >= item.param1,
                        mav_cmd::NAV_LOITER_TURNS => so_far >= item.param1 * lap,
                        mav_cmd::NAV_LOITER_TO_ALT => (self.alt - alt).abs() < 5.0,
                        _ => false,
                    });
                    if !over {
                        return Some(self.orbit(orbit, alt));
                    }
                    self.done(d, &item);
                }
                mav_cmd::DO_JUMP => {
                    let to = item.param1 as usize;
                    let left = *self.jumps.entry(self.current).or_insert(item.param2 as i64);
                    if left != 0 && (1..=self.mission.len()).contains(&to) {
                        if left > 0 {
                            self.jumps.insert(self.current, left - 1);
                        }
                        self.current = to;
                    } else {
                        self.current += 1;
                    }
                }
                mav_cmd::NAV_RETURN_TO_LAUNCH => {
                    self.set_mode(mode::RTL);
                    return self.guidance(p);
                }
                mav_cmd::NAV_LAND => {
                    // Down a slope of 3°, from wherever it is.
                    let alt = alt + d * 3f64.to_radians().tan() - 1.0;
                    return Some(self.straight(d, bearing, alt.min(self.alt)));
                }
                c if c > mav_cmd::NAV_LAST || (item.x == 0.0 && item.y == 0.0) => self.current += 1,
                _ if d < p.get("WP_RADIUS") => self.done(d, &item),
                _ => {
                    let alt = self.other_alt.unwrap_or(alt);
                    return Some(self.straight(d, bearing, alt));
                }
            }
        }
        None
    }

    fn done(&mut self, d: f64, item: &MissionItem) {
        self.reached.push(self.current);
        if item.command < 80 {
            self.say(INFO, format!("Reached waypoint #{} dist {d:.0}m", self.current));
        }
        self.current += 1;
        (self.loiter_since, self.other_alt) = (None, None);
        if let Some(next) = self.mission.get(self.current - 1) {
            let text = format!("Mission: {} {}", self.current, name(next.command));
            self.say(INFO, text);
        }
    }

    fn straight(&mut self, distance: f64, bearing: f64, alt: f64) -> Target {
        self.nav = Nav {
            distance,
            bearing,
            crosstrack: distance * wrap180(self.heading - bearing).to_radians().sin() * 0.1,
        };
        Target { course: bearing, alt }
    }

    /// To the circle's tangent, pulled in or out to its radius.
    fn orbit(&mut self, o: Orbit, alt: f64) -> Target {
        let (distance, bearing) = toward(self.at, o.at);
        self.nav = Nav {
            distance,
            bearing,
            crosstrack: distance - o.radius,
        };
        if distance > o.radius * 3.0 {
            return Target { course: bearing, alt };
        }
        let pull = ((distance - o.radius) / o.radius * 90.0).clamp(-60.0, 80.0);
        Target {
            course: (bearing + 180.0 + o.dir * (90.0 + pull)).rem_euclid(360.0),
            alt,
        }
    }
}

fn loiter_radius(p: &Params) -> f64 {
    match p.get("WP_LOITER_RAD").abs() {
        0.0 => 60.0,
        r => r,
    }
}

/// As ArduPilot's "Mission: 3 WP" names them.
fn name(command: u16) -> String {
    let known = match command {
        mav_cmd::NAV_WAYPOINT => "WP",
        mav_cmd::NAV_LOITER_UNLIM => "LoitUnlim",
        mav_cmd::NAV_LOITER_TURNS => "LoitTurns",
        mav_cmd::NAV_LOITER_TIME => "LoitTime",
        mav_cmd::NAV_RETURN_TO_LAUNCH => "RTL",
        mav_cmd::NAV_LAND => "Land",
        mav_cmd::NAV_TAKEOFF => "Takeoff",
        mav_cmd::NAV_LOITER_TO_ALT => "LoitAltitude",
        mav_cmd::DO_JUMP => "Jump",
        c => return format!("Cmd {c}"),
    };
    known.into()
}

#[cfg(test)]
mod tests {
    use mavlink::dialects::ardupilotmega::{MavCmd, MavFrame};
    use mcs_mission::{mav_cmd, mav_frame};

    #[test]
    fn mcs_missions_numbers_are_mavlinks() {
        macro_rules! same {
            ($($ours:ident = $theirs:ident),* $(,)?) => { $(assert_eq!(u32::from(mav_cmd::$ours), MavCmd::$theirs as u32, stringify!($ours));)* };
        }
        same!(
            NAV_WAYPOINT = MAV_CMD_NAV_WAYPOINT,
            NAV_LOITER_UNLIM = MAV_CMD_NAV_LOITER_UNLIM,
            NAV_LOITER_TURNS = MAV_CMD_NAV_LOITER_TURNS,
            NAV_LOITER_TIME = MAV_CMD_NAV_LOITER_TIME,
            NAV_RETURN_TO_LAUNCH = MAV_CMD_NAV_RETURN_TO_LAUNCH,
            NAV_LAND = MAV_CMD_NAV_LAND,
            NAV_TAKEOFF = MAV_CMD_NAV_TAKEOFF,
            NAV_CONTINUE_AND_CHANGE_ALT = MAV_CMD_NAV_CONTINUE_AND_CHANGE_ALT,
            NAV_LOITER_TO_ALT = MAV_CMD_NAV_LOITER_TO_ALT,
            NAV_SPLINE_WAYPOINT = MAV_CMD_NAV_SPLINE_WAYPOINT,
            NAV_VTOL_TAKEOFF = MAV_CMD_NAV_VTOL_TAKEOFF,
            NAV_VTOL_LAND = MAV_CMD_NAV_VTOL_LAND,
            NAV_LAST = MAV_CMD_NAV_LAST,
            DO_JUMP = MAV_CMD_DO_JUMP,
            DO_CHANGE_SPEED = MAV_CMD_DO_CHANGE_SPEED,
            DO_SET_CAM_TRIGG_DIST = MAV_CMD_DO_SET_CAM_TRIGG_DIST,
            PREFLIGHT_REBOOT_SHUTDOWN = MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN,
            NAV_FENCE_RETURN_POINT = MAV_CMD_NAV_FENCE_RETURN_POINT,
            NAV_FENCE_POLYGON_VERTEX_INCLUSION = MAV_CMD_NAV_FENCE_POLYGON_VERTEX_INCLUSION,
            NAV_FENCE_POLYGON_VERTEX_EXCLUSION = MAV_CMD_NAV_FENCE_POLYGON_VERTEX_EXCLUSION,
            NAV_FENCE_CIRCLE_INCLUSION = MAV_CMD_NAV_FENCE_CIRCLE_INCLUSION,
            NAV_FENCE_CIRCLE_EXCLUSION = MAV_CMD_NAV_FENCE_CIRCLE_EXCLUSION,
            NAV_RALLY_POINT = MAV_CMD_NAV_RALLY_POINT,
        );
        for (ours, theirs) in [
            (mav_frame::GLOBAL, MavFrame::MAV_FRAME_GLOBAL),
            (mav_frame::GLOBAL_RELATIVE_ALT, MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT),
            (mav_frame::GLOBAL_TERRAIN_ALT, MavFrame::MAV_FRAME_GLOBAL_TERRAIN_ALT),
        ] {
            assert_eq!(u32::from(ours), theirs as u32);
        }
    }
}
