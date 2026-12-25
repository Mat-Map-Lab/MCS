//! What the HUD glides to instead of jumping (src/panels/hud/hudSmooth.ts), beside the attitude,
//! which `motion` carries on: the flight path marker, whose velocity comes a few times a second
//! and is noisy, and the heading while a log plays. What is smoothed of the marker is where the
//! vehicle goes against where it points, so it stays with the horizon and pitch ladder.

use std::time::{Duration, Instant};

use mcs_vehicle::vehicle::FlightPath;

/// About 95 % of a change shows after three of these.
const TAU_S: f32 = 0.1;
/// Closer than this (degrees) is there: no more frames are needed.
const THERE: f32 = 0.01;

fn wrap180(a: f32) -> f32 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

/// An angle on its way to the latest one.
#[derive(Default, Clone, Copy)]
struct Glide(Option<f32>);

impl Glide {
    fn to(&mut self, target: f32, share: f32) -> f32 {
        let now = self.0.map_or(target, |a| wrap180(a + wrap180(target - a) * share));
        self.0 = Some(now);
        now
    }

    fn is_there(self, target: f32) -> bool {
        self.0.is_none_or(|a| wrap180(target - a).abs() <= THERE)
    }
}

#[derive(Default)]
pub struct Smooth {
    at: Option<Instant>,
    heading: Glide,
    drift: Glide,
    angle: Glide,
    /// Still on the way: draw another frame.
    pub moving: bool,
}

impl Smooth {
    /// The heading and flight path to draw now. `rate`: how fast the vehicle's time runs (a log's
    /// playback speed), so a fast replay glides as fast. `heading_too`: else it is shown as it is.
    pub fn update(&mut self, heading: f32, path: Option<FlightPath>, now: Instant, rate: f32, heading_too: bool) -> (f32, Option<FlightPath>) {
        let since = self.at.replace(now).map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        let share = 1.0 - (-since.as_secs_f32() * rate.max(1.0) / TAU_S).exp();
        if !heading_too {
            self.heading = Glide::default();
        }
        let shown = if heading_too {
            self.heading.to(heading, share).rem_euclid(360.0)
        } else {
            heading
        };
        self.moving = !self.heading.is_there(heading);
        let Some(p) = path else {
            // The next one is shown at once.
            (self.drift, self.angle) = Default::default();
            return (shown, None);
        };
        let drift = wrap180(p.course - heading);
        let path = FlightPath {
            course: (shown + self.drift.to(drift, share)).rem_euclid(360.0),
            angle: self.angle.to(p.angle, share),
        };
        self.moving |= !self.drift.is_there(drift) || !self.angle.is_there(p.angle);
        (shown, Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_glides_the_short_way_and_comes_to_rest() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let path = |course, angle| Some(FlightPath { course, angle });
        let mut s = Smooth::default();
        let (h, p) = s.update(350.0, path(355.0, 2.0), t0, 1.0, true);
        assert!(h == 350.0 && p == path(355.0, 2.0) && !s.moving, "the first at once");
        let (h, p) = s.update(10.0, path(5.0, 2.0), ms(100), 1.0, true);
        assert!((h - 2.64).abs() < 0.1, "{h}");
        // From 5° right of the nose toward 5° left of it.
        let drift = wrap180(p.unwrap().course - h);
        assert!(s.moving && (drift + 1.32).abs() < 0.1, "{drift}");
        s.update(10.0, path(5.0, 2.0), ms(3000), 1.0, true);
        assert!(!s.moving);
        // Ten times as fast in a log at 10×.
        s.update(20.0, None, ms(3010), 10.0, true);
        assert!((s.heading.0.unwrap() - 16.32).abs() < 0.1);
        assert_eq!(s.update(30.0, None, ms(3020), 1.0, false), (30.0, None));
        assert!(!s.moving);
    }
}
