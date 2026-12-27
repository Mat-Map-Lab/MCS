//! Smooth vehicle motion between telemetry messages, as src/panels/map/motion.ts with its
//! constants, so both frontends move alike.

use std::cell::Cell;
use std::time::{Duration, Instant};

use mcs_vehicle::playback::PlaybackStatus;

use mcs_platform::settings::Key;

/// Off: vehicles are drawn as last reported, in steps (SETTINGS > General).
pub const SMOOTHING: Key<bool> = Key::new("motion.smoothing", || true);
pub use crate::playback::PLAYBACK_SMOOTHING;

/// In a page what glides is drawn 60 to 75 times a second, however fast the screen is: each time is a
/// whole frame. A little less than a 75 Hz screen's frame, so that slower screens miss none.
const PAGE_FRAME: Duration = Duration::from_millis(13);
const BLEND_S: f64 = 0.3;
/// Carry on no further than this past a message (a stalled link stops the vehicle).
const MAX_AHEAD_S: f64 = 1.0;
const M_PER_DEG: f64 = 111_320.0;
/// A jump this large (a new vehicle, a reposition) is shown at once.
const JUMP_M: f64 = 500.0;
/// Attitude is carried on only within this pitch: near straight up the Euler rates have no bound.
const MAX_CARRY_PITCH: f64 = 80.0;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    /// m AMSL
    pub alt: f64,
    /// North, east, down, m/s.
    pub velocity: [f64; 3],
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Attitude {
    /// Roll, pitch, yaw, degrees.
    pub angles: [f64; 3],
    /// Body rates p, q, r, °/s.
    pub rates: [f64; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub lat: f64,
    pub lon: f64,
    pub alt: f64,
    /// Roll, pitch, yaw, degrees.
    pub angles: [f64; 3],
}

/// The vehicles' clock against the wall's: a log's plays at its speed, or stands still.
#[derive(Clone, Copy)]
struct Clock {
    /// Since when, and what it read then (s); None: it is the wall's.
    from: Option<(Instant, f64)>,
    /// Vehicle seconds in one second.
    rate: f64,
    playback: bool,
}

thread_local! {
    /// The UI thread's: one log plays at a time, and every vehicle drawn is that log's.
    static CLOCK: Cell<Clock> = const {
        Cell::new(Clock { from: None, rate: 1.0, playback: false })
    };
    /// When the frame being drawn began.
    static FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Take up the log playing, in every frame: vehicles are carried on at its speed, and stay where
/// they are while it is paused.
pub fn follow(playing: Option<&PlaybackStatus>, now: Instant) {
    FRAME.set(Some(now));
    let rate = playing.map_or(1.0, |p| if p.playing { p.speed.max(0.0) } else { 0.0 });
    let c = CLOCK.get();
    let from = if c.rate == rate { c.from } else { Some((now, c.read(now))) };
    CLOCK.set(Clock {
        from,
        rate,
        playback: playing.is_some(),
    });
}

/// Draw again for something that glides.
pub fn draw_on(ctx: &egui::Context) {
    ctx.request_repaint_after(if mcs_platform::DESKTOP {
        Duration::ZERO
    } else {
        // From the frame's start: a slow frame is followed by the next at once.
        PAGE_FRAME.saturating_sub(FRAME.get().map_or(Duration::ZERO, |at| at.elapsed()))
    });
}

/// Whether the HUD's attitude is smoothed now.
pub fn hud_smoothing() -> bool {
    if CLOCK.get().playback { PLAYBACK_SMOOTHING.get() } else { SMOOTHING.get() }
}

/// The speed of the log playing (0: paused); None: live.
pub fn playback_rate() -> Option<f64> {
    let c = CLOCK.get();
    c.playback.then_some(c.rate)
}

fn seconds(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() - from.saturating_duration_since(to).as_secs_f64()
}

impl Clock {
    /// Seconds, from the first time its speed changed.
    fn read(&self, now: Instant) -> f64 {
        self.from.map_or(0.0, |(at, was)| was + seconds(at, now) * self.rate)
    }

    fn between(&self, from: (Instant, f64), now: Instant) -> f64 {
        // Before any change of speed there is nothing to read from.
        if self.from.is_none() { seconds(from.0, now) } else { self.read(now) - from.1 }.max(0.0)
    }
}

/// The last message of a kind, and what was drawn minus what it says, faded out from its time.
struct Sample<T> {
    at: Instant,
    /// The vehicles' clock then.
    clock: f64,
    value: T,
    error: [f64; 3],
}

impl<T> Sample<T> {
    fn new(at: Instant, value: T, error: [f64; 3]) -> Self {
        let clock = CLOCK.get().read(at);
        Self { at, clock, value, error }
    }

    /// By the vehicles' clock (s).
    fn age(&self, now: Instant) -> f64 {
        CLOCK.get().between((self.at, self.clock), now)
    }

    /// How far a correction has faded (0..1): as fast as a log plays, so a vehicle at 50× isn't
    /// kept behind its track, and never slower than live.
    fn faded(&self, now: Instant) -> f64 {
        (seconds(self.at, now).max(0.0) * CLOCK.get().rate.max(1.0) / BLEND_S).min(1.0)
    }

    /// What is left of the error (smoothstep, 1 → 0 over [`BLEND_S`]).
    fn left(&self, now: Instant) -> f64 {
        let x = self.faded(now);
        1.0 - x * x * (3.0 - 2.0 * x)
    }

    fn changing(&self, now: Instant, rate: [f64; 3]) -> bool {
        let carried = rate != [0.0; 3] && CLOCK.get().rate > 0.0 && self.age(now) < MAX_AHEAD_S;
        carried || (self.error != [0.0; 3] && self.faded(now) < 1.0)
    }
}

#[derive(Default)]
pub struct Motion {
    fix: Option<Sample<Fix>>,
    attitude: Option<Sample<Attitude>>,
}

fn wrap180(a: f64) -> f64 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

/// `f` of the two on each axis.
fn each([a, b, c]: [f64; 3], [x, y, z]: [f64; 3], f: impl Fn(f64, f64) -> f64) -> [f64; 3] {
    [f(a, x), f(b, y), f(c, z)]
}

impl Motion {
    /// Feed every state; only a changed fix or attitude counts as a message.
    pub fn update(&mut self, fix: Fix, attitude: Attitude, at: Instant) {
        if self.fix.as_ref().is_none_or(|s| s.value != fix) {
            let error = self.position(at).map_or([0.0; 3], |(lat, lon, alt)| {
                let e = [
                    (lat - fix.lat) * M_PER_DEG,
                    wrap180(lon - fix.lon) * M_PER_DEG * fix.lat.to_radians().cos(),
                    alt - fix.alt,
                ];
                if e[0].hypot(e[1]).hypot(e[2]) > JUMP_M { [0.0; 3] } else { e }
            });
            self.fix = Some(Sample::new(at, fix, error));
        }
        if self.attitude.as_ref().is_none_or(|s| s.value != attitude) {
            let error = self.attitude.as_ref().map_or([0.0; 3], |s| {
                let was = Self::angles(s, at);
                each(was, attitude.angles, |was, now| wrap180(was - now))
            });
            self.attitude = Some(Sample::new(at, attitude, error));
        }
    }

    pub fn at(&self, now: Instant) -> Option<Pose> {
        let (lat, lon, alt) = self.position(now)?;
        let angles = self.attitude.as_ref().map_or([0.0; 3], |s| Self::angles(s, now));
        Some(Pose { lat, lon, alt, angles })
    }

    fn position(&self, now: Instant) -> Option<(f64, f64, f64)> {
        let s = self.fix.as_ref()?;
        let (f, ahead, left) = (&s.value, s.age(now).min(MAX_AHEAD_S), s.left(now));
        let north = f.velocity[0] * ahead + s.error[0] * left;
        let east = f.velocity[1] * ahead + s.error[1] * left;
        Some((
            f.lat + north / M_PER_DEG,
            wrap180(f.lon + east / (M_PER_DEG * f.lat.to_radians().cos())),
            f.alt - f.velocity[2] * ahead + s.error[2] * left,
        ))
    }

    /// The angles carried on with the body rates turned into Euler rates, plus what is left of the
    /// last correction.
    fn angles(s: &Sample<Attitude>, now: Instant) -> [f64; 3] {
        let ([roll, pitch, yaw], [p, q, r]) = (s.value.angles, s.value.rates);
        let mut out = s.value.angles;
        if pitch.abs() <= MAX_CARRY_PITCH {
            let dt = s.age(now).min(MAX_AHEAD_S);
            let ((sr, cr), theta) = (roll.to_radians().sin_cos(), pitch.to_radians());
            let turn = q * sr + r * cr;
            out = [
                roll + (p + turn * theta.tan()) * dt,
                pitch + (q * cr - r * sr) * dt,
                yaw + turn / theta.cos() * dt,
            ];
        }
        let left = s.left(now);
        each(out, s.error, |angle, error| angle + error * left)
    }

    /// The pose to draw: carried on, or as reported when the user wants no smoothing.
    pub fn shown(&self, now: Instant) -> Option<Pose> {
        self.shown_smooth(now, SMOOTHING.get())
    }

    pub fn shown_smooth(&self, now: Instant, smooth: bool) -> Option<Pose> {
        if smooth {
            return self.at(now);
        }
        let (f, angles) = (&self.fix.as_ref()?.value, self.attitude.as_ref().map_or([0.0; 3], |s| s.value.angles));
        Some(Pose {
            lat: f.lat,
            lon: f.lon,
            alt: f.alt,
            angles,
        })
    }

    /// Whether the drawn pose still changes without a new message.
    pub fn moving(&self, now: Instant) -> bool {
        SMOOTHING.get() && self.changing(now)
    }

    pub fn changing(&self, now: Instant) -> bool {
        self.fix.as_ref().is_some_and(|s| s.changing(now, s.value.velocity)) || self.attitude.as_ref().is_some_and(|s| s.changing(now, s.value.rates))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn carries_on_then_corrects_without_a_jump() {
        let t0 = Instant::now();
        let fix = |lat| Fix {
            lat,
            lon: 10.0,
            alt: 100.0,
            velocity: [M_PER_DEG * 0.0001, 0.0, -2.0],
        };
        let level = Attitude::default();
        let mut m = Motion::default();
        m.update(fix(50.0), level, t0);
        let t1 = t0 + Duration::from_millis(500);
        let before = m.at(t1).unwrap();
        assert!((before.lat - 50.00005).abs() < 1e-9 && (before.alt - 101.0).abs() < 1e-9);
        m.update(fix(50.00007), level, t1);
        assert!((m.at(t1).unwrap().lat - before.lat).abs() < 1e-9, "no jump when the message arrives");
        let t2 = t1 + Duration::from_secs(5);
        assert!((m.at(t2).unwrap().lat - 50.00017).abs() < 1e-9, "stops {MAX_AHEAD_S} s past the last message");
        assert!(!m.moving(t2));
    }

    fn playing(speed: f64, playing: bool) -> PlaybackStatus {
        PlaybackStatus {
            path: String::new(),
            start_time: 0,
            position: 0.0,
            duration: 100.0,
            playing,
            speed,
            ended: false,
            epoch: 0,
            generation: 0,
            messages: 1,
        }
    }

    #[test]
    fn a_log_carries_on_at_its_speed_and_stops_when_paused() {
        let ms = Duration::from_millis;
        let t0 = Instant::now();
        let fix = Fix {
            velocity: [M_PER_DEG * 0.001, 0.0, 0.0],
            ..Default::default()
        };
        let lat = |m: &Motion, t| m.at(t).unwrap().lat;
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        for speed in [0.25, 1.0, 5.0, 50.0] {
            follow(Some(&playing(speed, true)), t0);
            let mut m = Motion::default();
            m.update(fix, Attitude::default(), t0);
            let t1 = t0 + ms(10);
            near(lat(&m, t1), 0.001 * 0.01 * speed);
            follow(Some(&playing(speed, false)), t1);
            let t2 = t1 + ms(5000);
            near(lat(&m, t2), 0.001 * 0.01 * speed);
            assert!(!m.moving(t2), "nothing to draw while paused");
            follow(Some(&playing(speed, true)), t2);
            near(lat(&m, t2 + ms(10)), 0.001 * 0.02 * speed);
            near(lat(&m, t2 + ms(8000)), 0.001 * MAX_AHEAD_S);
        }
        follow(None, t0);
    }

    /// 60 frames a second of a vehicle circling at 20 m/s, reported 5 times a second of its time.
    #[test]
    fn a_log_moves_smoothly_and_near_its_track_at_every_speed() {
        const RADIUS: f64 = 100.0;
        const TURN: f64 = 0.2;
        let place = |t: f64| (RADIUS * (TURN * t).sin(), -RADIUS * (TURN * t).cos());
        for speed in [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 25.0, 50.0] {
            let t0 = Instant::now();
            follow(Some(&playing(speed, true)), t0);
            let mut m = Motion::default();
            let mut last: Option<(f64, f64)> = None;
            for frame in 0..600 {
                let wall = f64::from(frame) / 60.0;
                let now = t0 + Duration::from_secs_f64(wall);
                let t = wall * speed;
                let heard = (t * 5.0).floor() / 5.0;
                let (n, e) = place(heard);
                let velocity = [RADIUS * TURN * (TURN * heard).cos(), RADIUS * TURN * (TURN * heard).sin(), 0.0];
                let fix = Fix {
                    lat: n / M_PER_DEG,
                    lon: e / M_PER_DEG,
                    alt: 0.0,
                    velocity,
                };
                // The telemetry thread looks every 5 ms.
                let seen = ((heard / speed * 200.0).ceil() / 200.0).min(wall);
                m.update(fix, Attitude::default(), t0 + Duration::from_secs_f64(seen));
                let at = m.at(now).unwrap();
                let (n, e) = (at.lat * M_PER_DEG, at.lon * M_PER_DEG);
                let step = 20.0 * speed / 60.0;
                let off = (n - place(t).0).hypot(e - place(t).1);
                // As far behind as it goes in the 5 ms a fix may wait to be seen.
                assert!(off < 0.5 + 20.0 * speed * 0.005, "{speed}x, frame {frame}: {off} m off");
                if let Some((n0, e0)) = last {
                    let went = (n - n0).hypot(e - e0);
                    assert!((went / step - 1.0).abs() < 0.35, "{speed}x, frame {frame}: {went} m, not {step}");
                }
                last = Some((n, e));
            }
        }
        follow(None, Instant::now());
    }

    #[test]
    fn a_seek_while_paused_ends_where_the_log_is() {
        let t0 = Instant::now();
        follow(Some(&playing(1.0, false)), t0);
        let at = |lat| Fix { lat, ..Default::default() };
        let mut m = Motion::default();
        m.update(at(1.0), Attitude::default(), t0);
        m.update(at(1.0001), Attitude::default(), t0);
        assert!(m.moving(t0));
        let done = t0 + Duration::from_secs(1);
        assert!((m.at(done).unwrap().lat - 1.0001).abs() < 1e-12 && !m.moving(done));
    }

    #[test]
    fn yaw_turns_the_short_way() {
        let t0 = Instant::now();
        let yaw = |y| Attitude {
            angles: [0.0, 0.0, y],
            rates: [0.0; 3],
        };
        let mut m = Motion::default();
        m.update(Fix::default(), yaw(359.0), t0);
        let t1 = t0 + Duration::from_secs(1);
        m.update(Fix::default(), yaw(1.0), t1);
        let mid = m.at(t1 + Duration::from_millis(150)).unwrap().angles[2];
        assert!((mid - 0.0).abs() < 1e-6, "{mid}");
    }
}
