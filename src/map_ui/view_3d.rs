//! Where the 3D view is looked from (src/panels/map3d/Map3dPanel.tsx): around a point, behind the
//! vehicle or out of it; and how the view around a point moves (orbit.ts): it eases to where it is
//! sent, and a drag let go while moving turns on for a moment.

use super::icons::{self, Icon};
use crate::settings::Key;
use crate::terrain::{MAX_DIST, MAX_TILT, MIN_DIST, MIN_TILT, Orbit};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Seat {
    Orbit,
    Chase,
    Cockpit,
}

/// One of [`Seat::ALL`], by its id. Orbit while there is no vehicle to be with.
pub const CAMERA: Key<String> = Key::new("map3d.camera", || Seat::Chase.id().into());
/// Cockpit: the HUD drawn over the view.
pub const HUD: Key<bool> = Key::new("map3d.hud", || true);

impl Seat {
    pub const ALL: [Self; 3] = [Self::Orbit, Self::Chase, Self::Cockpit];

    pub fn id(self) -> &'static str {
        ["orbit", "chase", "cockpit"][self as usize]
    }

    pub fn of(id: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.id() == id).unwrap_or(Self::Chase)
    }

    pub fn icon(self) -> Icon {
        [icons::ORBIT, icons::CHASE, icons::COCKPIT][self as usize]
    }

    pub fn name(self) -> &'static str {
        ["Orbit", "Chase", "Cockpit"][self as usize]
    }

    pub fn hint(self) -> &'static str {
        [
            "Orbit: Drag: turn · Right-drag or Shift-drag: move · Wheel: zoom · Double-click: orbit that point · Home: back to the vehicle (with none: to home)",
            "Chase: behind and above the vehicle",
            "Cockpit: from the vehicle, looking ahead",
        ][self as usize]
    }
}

/// How fast the view eases to its goal, 1/s.
const EASE: f64 = 14.0;
/// Turning on after a drag: what is left of the speed after a second.
const SPIN_LEFT: f64 = 0.02;
/// Slower than this (°/s) it stops.
const SPIN_LEAST: f64 = 0.5;
/// Held still this long before it is let go (s), a drag was no flick.
const IDLE_S: f64 = 0.08;
/// Going to another point takes this long, s.
const GLIDE_S: f64 = 0.7;
const DEG_PER_POINT: f64 = 0.3;

fn wrap180(a: f64) -> f64 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

/// On the way to another point.
struct Glide {
    /// Where to; None: to the vehicle, wherever it is by then.
    to: Option<[f64; 2]>,
    /// How far from there it began (world coordinates, m).
    from: [f64; 2],
    up: f64,
    /// 0 to 1.
    done: f64,
}

#[derive(Default)]
pub struct Mover {
    /// The bearing, tilt and distance it is easing to.
    goal: Option<[f64; 3]>,
    /// °/s: bearing, tilt.
    spin: [f64; 2],
    held: bool,
    idle: f64,
    glide: Option<Glide>,
    /// The height a view moved off the vehicle stays at (m AMSL), not on the ground.
    level: Option<f64>,
}

impl Mover {
    fn goal(&mut self, o: &Orbit) -> &mut [f64; 3] {
        self.goal.get_or_insert([o.bearing, o.tilt, o.dist])
    }

    /// Turned by this much, with no turning on.
    pub fn nudge(&mut self, o: &Orbit, bearing: f64, tilt: f64) {
        self.spin = [0.0; 2];
        let g = self.goal(o);
        g[0] += bearing;
        g[1] = (g[1] + tilt).clamp(MIN_TILT, MAX_TILT);
    }

    /// Dragged by this many points in this frame.
    pub fn turn(&mut self, o: &Orbit, [dx, dy]: [f64; 2], dt: f64) {
        self.idle = if dx == 0.0 && dy == 0.0 && self.held { self.idle + dt } else { 0.0 };
        self.held = true;
        if self.idle > 0.0 {
            return;
        }
        let by = [dx * DEG_PER_POINT, dy * DEG_PER_POINT];
        let was = self.spin;
        self.nudge(o, by[0], by[1]);
        self.spin = std::array::from_fn(|i| was[i] * 0.5 + by[i] / dt.max(0.008) * 0.5);
    }

    /// No button is down.
    pub fn release(&mut self) {
        if std::mem::take(&mut self.held) && self.idle > IDLE_S {
            self.spin = [0.0; 2];
        }
    }

    pub fn zoom(&mut self, o: &Orbit, levels: f64) {
        let g = self.goal(o);
        g[2] = (g[2] * (-levels).exp2()).clamp(MIN_DIST, MAX_DIST);
    }

    /// The ground follows a drag of so many physical px. `followed`: off the vehicle.
    pub fn pan(&mut self, o: &mut Orbit, d: [f64; 2], height_px: f64, followed: bool) {
        self.glide = None;
        if followed {
            self.level = Some(o.alt);
        }
        o.pan_px(d[0], d[1], height_px);
    }

    /// To this point on the ground, seen from `dist` m if given. `near`: glide there.
    pub fn go(&mut self, o: &mut Orbit, to: [f64; 2], dist: Option<f64>, near: bool) {
        self.level = None;
        let dx = o.pivot[0] - to[0];
        self.glide = near.then_some(Glide {
            to: Some(to),
            from: [dx - dx.round(), o.pivot[1] - to[1]],
            up: 0.0,
            done: 0.0,
        });
        if !near {
            o.pivot = to;
        }
        if let Some(d) = dist {
            self.goal(o)[2] = d.clamp(MIN_DIST, MAX_DIST);
        }
    }

    /// To the vehicle, which is there now.
    pub fn go_to_vehicle(&mut self, o: &Orbit, at: [f64; 2], alt: f64, near: bool) {
        self.level = None;
        let dx = o.pivot[0] - at[0];
        self.glide = near.then_some(Glide {
            to: None,
            from: [dx - dx.round(), o.pivot[1] - at[1]],
            up: o.alt - alt,
            done: 0.0,
        });
    }

    /// Whether the point looked at is above the ground.
    pub fn off_ground(&self) -> bool {
        self.level.is_some()
    }

    /// One frame on. `vehicle`: where the one followed is. The height to look at (None: the
    /// ground's), and whether it still moves.
    pub fn step(&mut self, o: &mut Orbit, vehicle: Option<([f64; 2], f64)>, dt: f64) -> (Option<f64>, bool) {
        if !self.held && self.spin != [0.0; 2] {
            if self.spin[0].abs() + self.spin[1].abs() > SPIN_LEAST {
                let by = self.spin.map(|s| s * dt);
                let spin = self.spin.map(|s| s * SPIN_LEFT.powf(dt));
                self.nudge(o, by[0], by[1]);
                self.spin = spin;
            } else {
                self.spin = [0.0; 2];
            }
        }
        if let Some(g) = self.goal {
            let k = 1.0 - (-EASE * dt).exp();
            let (turn, tilt, nearer) = (wrap180(g[0] - o.bearing), g[1] - o.tilt, (g[2] / o.dist).ln());
            if turn.abs() < 0.01 && tilt.abs() < 0.01 && nearer.abs() < 1e-4 {
                (o.bearing, o.tilt, o.dist) = (g[0].rem_euclid(360.0), g[1], g[2]);
                self.goal = None;
            } else {
                o.bearing = (o.bearing + turn * k).rem_euclid(360.0);
                o.tilt += tilt * k;
                o.dist *= (nearer * k).exp();
            }
        }
        if vehicle.is_some() {
            self.level = None;
        }
        let mut alt = vehicle.map(|v| v.1).or(self.level);
        if let Some((at, _)) = vehicle {
            o.pivot = at;
        }
        if let Some(g) = &mut self.glide {
            g.done = (g.done + dt / GLIDE_S).min(1.0);
            let x = g.done;
            let left = if x < 0.5 { 1.0 - 2.0 * x * x } else { (2.0 - 2.0 * x).powi(2) / 2.0 };
            let to = vehicle.map(|v| v.0).or(g.to).unwrap_or(o.pivot);
            o.pivot = [(to[0] + g.from[0] * left).rem_euclid(1.0), to[1] + g.from[1] * left];
            alt = alt.map(|a| a + g.up * left);
            if x >= 1.0 {
                self.glide = None;
            }
        }
        let moving = self.goal.is_some() || self.glide.is_some() || (!self.held && self.spin != [0.0; 2]);
        (alt, moving)
    }
}

/// A line's stretches (from, to: 0 to 1) that are seen and that aren't. Asked at few places, as
/// each looks over much ground, and closer only around a change.
pub fn stretches(seen: impl Fn(f64) -> bool) -> Vec<(f64, f64, bool)> {
    const PARTS: u32 = 4;
    let mut all = Vec::new();
    let (mut from, mut last) = (0.0, seen(0.0));
    for i in 1..=PARTS {
        let k = f64::from(i) / f64::from(PARTS);
        let now = seen(k);
        if now != last {
            let (mut a, mut b) = (k - 1.0 / f64::from(PARTS), k);
            for _ in 0..4 {
                let m = f64::midpoint(a, b);
                if seen(m) == last { a = m } else { b = m }
            }
            all.push((from, b, last));
            (from, last) = (b, now);
        }
    }
    all.push((from, 1.0, last));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    fn orbit() -> Orbit {
        Orbit {
            pivot: [0.5, 0.5],
            alt: 0.0,
            bearing: 350.0,
            tilt: 30.0,
            dist: 1000.0,
        }
    }

    fn settle(m: &mut Mover, o: &mut Orbit, vehicle: Option<([f64; 2], f64)>) -> Option<f64> {
        for _ in 0..2000 {
            let (alt, more) = m.step(o, vehicle, DT);
            if !more {
                return alt;
            }
        }
        panic!("it never comes to rest");
    }

    #[test]
    fn it_eases_to_where_it_is_sent_and_stops_there() {
        let (mut m, mut o) = (Mover::default(), orbit());
        m.nudge(&o, 30.0, 100.0);
        m.zoom(&o, 1.0);
        m.step(&mut o, None, DT);
        assert!((350.0..360.0).contains(&o.bearing) || o.bearing < 20.0);
        assert!(o.dist < 1000.0 && o.dist > 500.0);
        settle(&mut m, &mut o, None);
        assert!((o.bearing - 20.0).abs() < 1e-9 && o.tilt == MAX_TILT && (o.dist - 500.0).abs() < 1e-9);
    }

    #[test]
    fn only_a_flick_turns_on() {
        let turned = |wait: usize| {
            let (mut m, mut o) = (Mover::default(), orbit());
            for _ in 0..10 {
                m.turn(&o, [10.0, 0.0], DT);
                m.step(&mut o, None, DT);
            }
            for _ in 0..wait {
                m.turn(&o, [0.0; 2], DT);
                m.step(&mut o, None, DT);
            }
            m.release();
            settle(&mut m, &mut o, None);
            wrap180(o.bearing - 350.0)
        };
        assert!((turned(30) - 30.0).abs() < 0.1);
        assert!(turned(0) > 35.0);
    }

    #[test]
    fn it_glides_to_a_point_and_to_the_vehicle_as_it_flies() {
        let (mut m, mut o) = (Mover::default(), orbit());
        m.go(&mut o, [0.6, 0.4], Some(300.0), true);
        m.step(&mut o, None, DT);
        assert!(o.pivot[0] < 0.51);
        assert_eq!(settle(&mut m, &mut o, None), None);
        assert_eq!((o.pivot, o.dist), ([0.6, 0.4], 300.0));
        o.alt = 50.0;
        m.go_to_vehicle(&o, [0.5, 0.5], 250.0, true);
        let (alt, _) = m.step(&mut o, Some(([0.5, 0.5], 250.0)), DT);
        assert!((50.0..60.0).contains(&alt.unwrap()) && o.pivot[0] > 0.59);
        assert_eq!(settle(&mut m, &mut o, Some(([0.51, 0.5], 260.0))), Some(260.0));
        assert_eq!(o.pivot, [0.51, 0.5]);
    }

    #[test]
    fn moved_off_the_vehicle_it_stays_at_its_height() {
        let (mut m, mut o) = (Mover::default(), orbit());
        o.alt = 300.0;
        m.pan(&mut o, [5.0, 0.0], 800.0, true);
        assert_eq!(m.step(&mut o, None, DT).0, Some(300.0));
        assert!(m.off_ground());
        m.go(&mut o, [0.5, 0.5], None, false);
        assert_eq!(m.step(&mut o, None, DT).0, None);
    }

    #[test]
    fn a_line_is_cut_where_the_ground_begins_to_hide_it() {
        assert_eq!(stretches(|_| true), [(0.0, 1.0, true)]);
        let cut = stretches(|k| k < 0.6);
        assert_eq!(cut.len(), 2);
        assert!((cut[0].1 - 0.6).abs() < 0.02 && cut[0].2 && !cut[1].2, "{cut:?}");
        assert_eq!((cut[1].0, cut[1].1), (cut[0].1, 1.0));
    }
}
