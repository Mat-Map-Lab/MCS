//! When a part of the window that panicked is tried again: at once (from the next frame), after 2 s
//! and after 5 s, then left off. Used by the app's `guard`, its panels and the pages.

use crate::tr;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Before the next try, by how often it failed; more often, and it is left off.
pub const WAITS: [Duration; 3] = [Duration::ZERO, Duration::from_secs(2), Duration::from_secs(5)];
/// Without a failure for this long, it counts from the start again.
pub const FORGET: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy)]
struct Failed {
    times: usize,
    last: Instant,
    /// Never twice in a frame: a frame drawn again has the same clicks.
    frame: u64,
}

/// What failed, by its key.
pub struct Tries<K>(BTreeMap<K, Failed>);

impl<K> Default for Tries<K> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: Ord> Tries<K> {
    /// `frame`: egui's `cumulative_frame_nr`.
    pub fn may_run(&mut self, key: &K, now: Instant, frame: u64) -> bool {
        let Some(f) = self.0.get(key) else { return true };
        let since = now.saturating_duration_since(f.last);
        match WAITS.get(f.times - 1) {
            None => false,
            Some(_) if since >= FORGET => {
                self.0.remove(key);
                true
            }
            Some(wait) => f.frame != frame && since >= *wait,
        }
    }

    /// It panicked: when it is tried again (never: None).
    pub fn failed(&mut self, key: K, now: Instant, frame: u64) -> Option<Duration> {
        let f = self.0.entry(key).or_insert(Failed { times: 0, last: now, frame });
        (f.times, f.last, f.frame) = (f.times + 1, now, frame);
        WAITS.get(f.times - 1).copied()
    }

    /// Left off: not tried again by itself.
    pub fn is_off(&self, key: &K) -> bool {
        self.0.get(key).is_some_and(|f| f.times > WAITS.len())
    }

    /// Those left off.
    pub fn off(&self) -> impl Iterator<Item = &K> {
        self.0.iter().filter(|(_, f)| f.times > WAITS.len()).map(|(k, _)| k)
    }

    /// Forget the failures of all others.
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.0.retain(|k, _| keep(k));
    }

    /// It gets all its tries again.
    pub fn forget(&mut self, key: &K) {
        self.0.remove(key);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// What to say when `name` failed; None as `wait`: it is left off, which its place says.
pub fn restarted(name: &str, many: bool, wait: Duration) -> String {
    if wait.is_zero() {
        if many {
            tr!(
                "{name} stopped working and were started again. If you just clicked something there, check whether it was done: it is not done again.",
                name
            )
        } else {
            tr!(
                "{name} stopped working and was started again. If you just clicked something there, check whether it was done: it is not done again.",
                name
            )
        }
    } else {
        tr!("{name} stopped working again. Next try in {seconds} s.", name, seconds = wait.as_secs())
    }
}

/// In the place of a panel or page that failed. True: start it again now.
pub fn in_its_place(ui: &mut egui::Ui, name: &str, off: bool) -> bool {
    let mut again = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 30.0).max(0.0));
        if off {
            ui.label(tr!("{name} keeps failing and is off. The System Log says why.", name));
            ui.add_space(6.0);
            again = ui.button(tr!("Start again")).clicked();
        } else {
            ui.label(tr!("{name} stopped working and starts again in a moment.", name));
        }
    });
    again
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_has_its_own_tries_and_can_be_started_again() {
        let mut t = Tries::default();
        let now = Instant::now();
        let later = now + Duration::from_secs(10);
        assert!(t.failed("a", now, 1).is_some_and(|w| w.is_zero()));
        assert!(!t.may_run(&"a", now, 1) && t.may_run(&"a", now, 2) && t.may_run(&"b", now, 1));
        t.failed("a", now, 2);
        assert!(!t.may_run(&"a", now, 3) && t.may_run(&"a", later, 3));
        t.failed("a", now, 3);
        assert_eq!(t.failed("a", now, 4), None);
        assert!(t.is_off(&"a") && !t.may_run(&"a", later, 5));
        t.forget(&"a");
        assert!(t.may_run(&"a", now, 5));
    }
}
