//! For a log line that can repeat many times a second (once per tile, per message, per panic):
//! the first is logged at once, then at most one per period, saying how many were skipped. The
//! system log keeps only the last 2000 lines; a flood would push out everything useful
//! (`.agents/skills/mcs-logging/SKILL.md`).

use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct LogThrottle {
    every: Duration,
    /// When a line was last let through, and how many were skipped since.
    state: Mutex<(Option<Instant>, u32)>,
}

impl LogThrottle {
    pub const fn new(every: Duration) -> Self {
        Self { every, state: Mutex::new((None, 0)) }
    }

    /// `Some(skipped)` when this one should be logged (with how many were skipped before it),
    /// `None` when it should be skipped.
    pub fn allow(&self) -> Option<u32> {
        self.allow_at(Instant::now())
    }

    fn allow_at(&self, now: Instant) -> Option<u32> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match s.0 {
            Some(last) if now.duration_since(last) < self.every => {
                s.1 = s.1.saturating_add(1);
                None
            }
            _ => {
                let skipped = s.1;
                *s = (Some(now), 0);
                Some(skipped)
            }
        }
    }
}

/// " (and 12 more like it)", or "" when none were skipped: to end a throttled line with.
pub fn skipped_note(skipped: u32) -> String {
    if skipped == 0 { String::new() } else { format!(" (and {skipped} more like it)") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_now_then_one_per_period_with_the_skipped_count() {
        let t = LogThrottle::new(Duration::from_secs(10));
        let t0 = Instant::now();
        assert_eq!(t.allow_at(t0), Some(0));
        assert_eq!(t.allow_at(t0 + Duration::from_secs(1)), None);
        assert_eq!(t.allow_at(t0 + Duration::from_secs(9)), None);
        assert_eq!(t.allow_at(t0 + Duration::from_secs(10)), Some(2));
        assert_eq!(t.allow_at(t0 + Duration::from_secs(30)), Some(0));
        assert_eq!(skipped_note(0), "");
        assert_eq!(skipped_note(2), " (and 2 more like it)");
    }
}
