//! Where the 3D view is looked from (src/panels/map3d/Map3dPanel.tsx): around a point, behind the
//! vehicle or out of it; and how the view around a point moves (orbit.ts): it eases to where it is
//! sent, and a drag let go while moving turns on a very little.

use super::icons::{self, Icon};
use crate::settings::Key;
use crate::terrain::{MAX_DIST, MAX_TILT, MIN_DIST, MIN_TILT, Orbit, meters_per_world};
use mcs_ui::tr;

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
        match self {
            Self::Orbit => "orbit",
            Self::Chase => "chase",
            Self::Cockpit => "cockpit",
        }
    }

    pub fn of(id: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.id() == id).unwrap_or(Self::Chase)
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Orbit => icons::ORBIT,
            Self::Chase => icons::CHASE,
            Self::Cockpit => icons::COCKPIT,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Orbit => tr!("3D map camera" => "Orbit"),
            Self::Chase => tr!("3D map camera" => "Chase"),
            Self::Cockpit => tr!("3D map camera" => "Cockpit"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Orbit => {
                tr!(
                    "Orbit: Drag: move · Right-drag: turn · Wheel: zoom on the mouse (with the vehicle: on it) · Double-click: orbit that point · Home: back to the vehicle (with none: to home)"
                )
            }
            Self::Chase => tr!("Chase: behind and above the vehicle"),
            Self::Cockpit => tr!("Cockpit: from the vehicle, looking ahead"),
        }
    }
}

/// How fast the view eases to its goal, 1/s.
const EASE: f64 = 14.0;
/// The same while turned by a drag: close behind the mouse, so it stops with it.
const DRAG_EASE: f64 = 40.0;
/// Turning on after a drag: what is left of the speed after a second.
const SPIN_LEFT: f64 = 1e-12;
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
    /// The goal's bearing and tilt are a drag's.
    by_drag: bool,
    held: bool,
    idle: f64,
    glide: Option<Glide>,
    /// The height a view moved off the vehicle stays at (m AMSL), not on the ground.
    level: Option<f64>,
    /// What it zooms about (world coordinates, m AMSL). None: the point it turns around.
    about: Option<([f64; 2], f64)>,
    /// Zoomed about something else: the point it turns around has left the ground, or the ground
    /// seen in the middle.
    zoomed: bool,
}

impl Mover {
    fn goal(&mut self, o: &Orbit) -> &mut [f64; 3] {
        self.goal.get_or_insert([o.bearing, o.tilt, o.dist])
    }

    /// Turned by this much, with no turning on.
    pub fn nudge(&mut self, o: &Orbit, bearing: f64, tilt: f64) {
        self.spin = [0.0; 2];
        self.by_drag = false;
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
        self.by_drag = true;
        let spin = |was: f64, by: f64| was * 0.5 + by / dt.max(0.008) * 0.5;
        self.spin = [spin(was[0], by[0]), spin(was[1], by[1])];
    }

    /// No button is down.
    pub fn release(&mut self) {
        if std::mem::take(&mut self.held) && self.idle > IDLE_S {
            self.spin = [0.0; 2];
        }
    }

    pub fn zoom(&mut self, o: &Orbit, levels: f64) {
        self.about = None;
        let g = self.goal(o);
        let to = (g[2] * (-levels).exp2()).clamp(MIN_DIST, MAX_DIST);
        // Already past a limit (`land`), it isn't thrown back to it.
        g[2] = if levels > 0.0 { to.min(g[2]) } else { to.max(g[2]) };
    }

    /// Zoomed so that this point (world coordinates, m AMSL) stays where it is on the screen.
    pub fn zoom_about(&mut self, o: &Orbit, levels: f64, at: ([f64; 2], f64)) {
        self.zoom(o, levels);
        // On the way to another point it stops here: both would move the point it turns around.
        self.glide = None;
        self.about = Some(at);
    }

    /// Whether a zoom about another point is over, and `land` is due.
    pub fn landing(&self) -> bool {
        self.zoomed && self.goal.is_none() && self.glide.is_none()
    }

    /// Turn around the ground seen in the middle from now on, `dist` from the eye: the picture stays
    /// the same. `lifted`: the eye isn't where the orbit has it, so around the ground where it is.
    /// False: no ground near enough there; it stays at its height, and `land` stays due.
    pub fn land(&mut self, o: &mut Orbit, middle: Option<([f64; 2], f64, f64)>, lifted: bool) -> bool {
        if !lifted {
            let Some((at, alt, dist)) = middle.filter(|m| m.2 <= MAX_DIST) else {
                return false;
            };
            let was = meters_per_world(o.pivot);
            o.pivot = [at[0].rem_euclid(1.0), at[1].clamp(0.0, 1.0)];
            // The ground is drawn in the meters of the point turned around: at another latitude
            // larger or smaller, and so is the distance.
            (o.alt, o.dist) = (alt, dist * meters_per_world(o.pivot) / was);
        }
        (self.level, self.zoomed) = (None, false);
        true
    }

    /// The ground follows a drag of so many physical px. `followed`: off the vehicle.
    pub fn pan(&mut self, o: &mut Orbit, d: [f64; 2], height_px: f64, followed: bool) {
        self.glide = None;
        self.about = None;
        if followed {
            self.level = Some(o.alt);
        }
        o.pan_px(d[0], d[1], height_px);
    }

    /// To this point on the ground, seen from `dist` m if given. `near`: glide there.
    pub fn go(&mut self, o: &mut Orbit, to: [f64; 2], dist: Option<f64>, near: bool) {
        (self.level, self.about, self.zoomed) = (None, None, false);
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
        (self.level, self.about, self.zoomed) = (None, None, false);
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
                self.by_drag = true;
                self.spin = spin;
            } else {
                self.spin = [0.0; 2];
            }
        }
        let dist = o.dist;
        if let Some(g) = self.goal {
            let k = |ease: f64| 1.0 - (-ease * dt).exp();
            let turned = k(if self.by_drag { DRAG_EASE } else { EASE });
            let (turn, tilt, nearer) = (wrap180(g[0] - o.bearing), g[1] - o.tilt, (g[2] / o.dist).ln());
            if turn.abs() < 0.01 && tilt.abs() < 0.01 && nearer.abs() < 1e-4 {
                (o.bearing, o.tilt, o.dist) = (g[0].rem_euclid(360.0), g[1], g[2]);
                self.goal = None;
            } else {
                o.bearing = (o.bearing + turn * turned).rem_euclid(360.0);
                o.tilt += tilt * turned;
                o.dist *= (nearer * k(EASE)).exp();
            }
        }
        if vehicle.is_some() {
            (self.level, self.about, self.zoomed) = (None, None, false);
        }
        if let Some((at, alt)) = self.about {
            // Everything nearer to that point by as much: from the eye it stays the same way.
            let left = o.dist / dist;
            let (from, was) = (o.pivot, meters_per_world(o.pivot));
            let dx = from[0] - at[0];
            // By as much in meters, which are the new point's: found in a few rounds.
            for _ in 0..6 {
                let k = left * was / meters_per_world(o.pivot).max(1.0);
                o.pivot = [(at[0] + (dx - dx.round()) * k).rem_euclid(1.0), (at[1] + (from[1] - at[1]) * k).clamp(0.0, 1.0)];
            }
            self.level = Some(alt + (self.level.unwrap_or(o.alt) - alt) * left);
            self.zoomed = true;
            if self.goal.is_none() {
                self.about = None;
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::world;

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
    fn only_a_flick_turns_on_and_not_far() {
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
        assert!((32.0..40.0).contains(&turned(0)), "{}", turned(0));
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

    /// From the eye to a point (world coordinates, m AMSL), a unit long.
    fn seen(o: &Orbit, at: ([f64; 2], f64)) -> [f64; 3] {
        let (eye, k) = (o.eye(), meters_per_world(o.pivot));
        let d = [(at.0[0] - o.pivot[0]) * k - eye[0], (o.pivot[1] - at.0[1]) * k - eye[1], at.1 - o.alt - eye[2]];
        let long = d.iter().map(|v| v * v).sum::<f64>().sqrt();
        d.map(|v| v / long)
    }

    fn same(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6)
    }

    #[test]
    fn far_north_the_picture_stays_too() {
        let (mut m, mut o) = (Mover::default(), orbit());
        (o.pivot, o.bearing, o.dist) = (world(70.0, 10.0), 0.0, 60_000.0);
        let at = (world(70.4, 10.3), 0.0);
        let before = seen(&o, at);
        m.zoom_about(&o, 1.0, at);
        let alt = settle(&mut m, &mut o, None);
        o.alt = alt.unwrap_or(0.0);
        assert!(same(before, seen(&o, at)), "zoomed: {before:?} {:?}", seen(&o, at));
        // Around flat ground ahead, where the middle of the view meets it.
        (o.pivot, o.alt, o.dist) = (world(70.0, 10.0), 10_000.0, 20_000.0);
        let away = 20_000.0 + 10_000.0 / o.tilt.to_radians().sin();
        let ahead = 10_000.0 / o.tilt.to_radians().tan() / meters_per_world(o.pivot);
        let ground = [o.pivot[0], o.pivot[1] - ahead];
        let before = seen(&o, at);
        assert!(m.land(&mut o, Some((ground, 0.0, away)), false));
        assert!(same(before, seen(&o, at)), "landed: {before:?} {:?}", seen(&o, at));
    }

    #[test]
    fn with_the_ground_too_far_away_it_stays_at_its_height() {
        let (mut m, mut o) = (Mover::default(), orbit());
        o.dist = 40_000.0;
        m.zoom_about(&o, -1.0, ([0.5, 0.5], -1000.0));
        let level = settle(&mut m, &mut o, None);
        assert!(level.is_some());
        assert!(!m.land(&mut o, Some(([0.5, 0.49], 0.0, MAX_DIST + 1.0)), false) && !m.land(&mut o, None, false));
        assert_eq!(m.step(&mut o, None, DT).0, level);
        assert!(m.landing(), "still due");
        assert!(m.land(&mut o, None, true) && !m.landing());
    }

    #[test]
    fn zoomed_on_the_way_to_a_point_it_stops_there() {
        let (mut m, mut o) = (Mover::default(), orbit());
        m.go(&mut o, [0.6, 0.4], None, true);
        for _ in 0..10 {
            m.step(&mut o, None, DT);
        }
        let at = ([o.pivot[0] + 1e-5, o.pivot[1]], 0.0);
        let before = seen(&o, at);
        m.zoom_about(&o, 1.0, at);
        settle(&mut m, &mut o, None);
        assert!(same(before, seen(&o, at)));
    }

    #[test]
    fn zoomed_about_a_point_it_stays_where_it_is_seen() {
        let (mut m, mut o) = (Mover::default(), orbit());
        let at = ([0.50001, 0.49998], 120.0);
        let before = seen(&o, at);
        let run = |m: &mut Mover, o: &mut Orbit, levels: f64| {
            m.zoom_about(o, levels, at);
            for _ in 0..200 {
                let (alt, _) = m.step(o, None, DT);
                o.alt = alt.unwrap();
                let now = seen(o, at);
                assert!(before.iter().zip(now).all(|(a, b)| (a - b).abs() < 1e-6), "{before:?} {now:?}");
            }
        };
        run(&mut m, &mut o, 1.5);
        assert!(o.dist < 360.0 && m.landing());
        run(&mut m, &mut o, -1.5);
        assert!(
            (o.pivot[0] - 0.5).abs() < 1e-9 && (o.pivot[1] - 0.5).abs() < 1e-9 && o.alt.abs() < 1e-3,
            "and back"
        );
        assert!(m.land(&mut o, Some(([0.5, 0.5], 10.0, 20.0)), false));
        assert!(!m.landing() && !m.off_ground());
        // Nearer than the limit, zooming in doesn't throw it back out.
        m.zoom(&o, 1.0);
        settle(&mut m, &mut o, None);
        assert_eq!(o.dist, 20.0);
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
}
