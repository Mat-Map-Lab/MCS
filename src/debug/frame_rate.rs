//! The frame rate in the debug bar. The window is drawn only when something changes, so at rest there is
//! no rate: a few frames that happen to come close together (a clock, a panel's own timer) aren't one.

use std::time::{Duration, Instant};

/// After a gap this long the window was at rest.
pub const REST: Duration = Duration::from_millis(400);
/// This many frames without such a gap before there is a rate.
const IN_A_ROW: u32 = 5;
/// The rate is a mean over this long: steady enough to read.
const MEAN: Duration = Duration::from_millis(500);

pub struct FrameRate {
    last: Instant,
    /// Frames since the last rest.
    row: u32,
    /// Counted for the next mean, and how long they took.
    counted: (u32, Duration),
    ms: Option<f32>,
}

impl FrameRate {
    pub fn new(now: Instant) -> Self {
        Self {
            last: now,
            row: 0,
            counted: (0, Duration::ZERO),
            ms: None,
        }
    }

    /// A frame is drawn.
    pub fn frame(&mut self, now: Instant) {
        let since = now.saturating_duration_since(std::mem::replace(&mut self.last, now));
        if since >= REST {
            *self = Self::new(now);
            return;
        }
        self.row = self.row.saturating_add(1);
        self.counted.0 += 1;
        self.counted.1 += since;
        let over = self.counted.1 > MEAN;
        if self.row >= IN_A_ROW && (over || self.ms.is_none()) {
            self.ms = Some(self.counted.1.as_secs_f32() * 1000.0 / self.counted.0 as f32);
            if over {
                self.counted = (0, Duration::ZERO);
            }
        }
    }

    /// Mean time between frames, ms; None at rest.
    pub fn ms(&self) -> Option<f32> {
        self.ms.filter(|ms| *ms > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rate after each frame, drawn at these times (ms).
    fn rates(at: impl IntoIterator<Item = u64>) -> Vec<Option<u32>> {
        let start = Instant::now();
        let mut rate = FrameRate::new(start);
        let mut after = |ms| {
            rate.frame(start + Duration::from_millis(ms));
            rate.ms().map(|ms| (1000.0 / ms).round() as u32)
        };
        at.into_iter().map(&mut after).collect()
    }

    #[test]
    fn timers_that_fall_close_together_are_no_rate() {
        // Every 500 ms, and a clock every second that drifts through it.
        let mut at: Vec<u64> = (1..60).map(|n| n * 500).chain((1..30).map(|n| n * 1017)).collect();
        at.sort_unstable();
        assert!(rates(at).iter().all(Option::is_none));
    }

    #[test]
    fn drawing_has_a_rate_until_it_rests() {
        let drawn = rates((1..=100).map(|n| n * 20).chain([2400, 2420]));
        assert_eq!(drawn[3], None);
        assert!(drawn[4..100].iter().all(|r| *r == Some(50)), "{drawn:?}");
        assert_eq!(drawn[100..], [None, None]);
        // Slow drawing is drawing too.
        assert_eq!(rates((1..=10).map(|n| n * 250)).last(), Some(&Some(4)));
    }
}
