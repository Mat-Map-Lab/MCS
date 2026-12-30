//! Watching the Hub off the UI thread: a new state wakes the UI, and every position becomes a track
//! point whether or not a frame was drawn for it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mcs_vehicle::hub::{Hub, Snapshot};

use crate::camera::world_past;
use crate::platform::{self, Next, Worker};

/// How often the Hub is looked at: what this adds to a message's way to the screen, at most.
const EVERY: Duration = Duration::from_millis(if platform::DESKTOP { 5 } else { 20 });
/// Without a new message, states are still passed on this often (a lost link shows by its age), while
/// there is a vehicle or a link.
const AT_LEAST: Duration = Duration::from_millis(500);

/// World coordinates, m MSL, and the moment of the log playing, ms (live: not a number).
pub type TrackPoint = ([f64; 2], f32, f64);

pub struct Update {
    pub snapshot: Snapshot,
    pub at: Instant,
    /// Another link was opened: earlier vehicles and tracks are not this one's.
    pub new_link: bool,
    /// The log playing jumped to this moment of it, ms.
    pub jump: Option<f64>,
    /// Track points since the last update taken, by vehicle.
    pub points: BTreeMap<u8, Vec<TrackPoint>>,
}

pub struct Telemetry {
    latest: Arc<Mutex<Option<Update>>>,
    /// Ends when this is dropped.
    _watch: Worker,
}

impl Telemetry {
    pub fn start(hub: Arc<Hub>, wake: impl Fn() + Send + 'static) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let watch = Worker::start("telemetry", watch(hub, latest.clone(), wake));
        Self { latest, _watch: watch }
    }

    /// What is new since the last call.
    pub fn take(&self) -> Option<Update> {
        self.latest.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

fn watch(hub: Arc<Hub>, latest: Arc<Mutex<Option<Update>>>, wake: impl Fn() + Send + 'static) -> impl FnMut() -> Next + Send + 'static {
    let mut last: Option<(u64, (u64, Option<u32>), Instant)> = None;
    // Of the last state passed on.
    let mut no_vehicles = false;
    let mut last_point: BTreeMap<u8, (f64, f64)> = BTreeMap::new();
    move || {
        let next = Next::At(Instant::now() + EVERY);
        // The link, and the jumps in the log played on it.
        let run = |link| (link, hub.playback().map(|p| p.status().epoch));
        let before = hub.playback().map(|p| p.status().epoch);
        // Nothing new: not worth copying every vehicle's state for, some 200 times a second.
        let resting = |at: Instant| at.elapsed() < AT_LEAST || (no_vehicles && !hub.is_connected());
        let unchanged = |&(version, run, at): &(u64, _, Instant)| run == (hub.link_id(), before) && version == hub.version() && resting(at);
        if last.as_ref().is_some_and(unchanged) {
            return next;
        }
        let snapshot = hub.snapshot();
        let run = run(snapshot.link);
        if run.1 != before {
            // It may be of before the jump or after it.
            return next;
        }
        let now = Instant::now();
        let changed = last.is_some_and(|(_, last, _)| last != run);
        let same_log = last.is_some_and(|(_, last, _)| last.0 == run.0 && last.1.is_some() && run.1.is_some());
        let new_link = changed && !same_log;
        let jump = snapshot.playback_ms.filter(|_| changed && same_log);
        if last.is_some_and(|(version, _, at)| !changed && version == snapshot.version && now - at < AT_LEAST) {
            return next;
        }
        last = Some((snapshot.version, run, now));
        no_vehicles = snapshot.vehicles.is_empty();
        if changed {
            last_point.clear();
        }
        let mut slot = latest.lock().unwrap_or_else(PoisonError::into_inner);
        // A state the UI has not taken yet: replaced, its track points kept.
        let (mut points, pending) = match slot.take() {
            Some(u) if !changed => (u.points, (u.new_link, u.jump)),
            Some(u) if !new_link => (BTreeMap::new(), (u.new_link, None)),
            _ => (BTreeMap::new(), (false, None)),
        };
        let ms = snapshot.playback_ms.unwrap_or(f64::NAN);
        for v in snapshot.vehicles.iter().filter(|v| v.has_position) {
            if last_point.insert(v.sysid, (v.lat, v.lon)) != Some((v.lat, v.lon)) {
                points.entry(v.sysid).or_default().push((world_past(v.lat, v.lon), v.alt_msl, ms));
            }
        }
        *slot = Some(Update {
            snapshot,
            at: now,
            new_link: new_link || pending.0,
            jump: jump.or(pending.1),
            points,
        });
        drop(slot);
        wake();
        next
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use mcs_vehicle::link::LinkConfig;

    use super::*;

    #[test]
    fn only_a_new_state_wakes_the_ui_and_one_now_and_then() {
        let hub = Arc::new(Hub::new(|_| {}));
        let woken = Arc::new(AtomicU32::new(0));
        let latest = Arc::new(Mutex::new(None));
        let mut look = watch(hub.clone(), latest.clone(), {
            let woken = woken.clone();
            move || _ = woken.fetch_add(1, Ordering::Relaxed)
        });
        let start = Instant::now();
        look();
        look();
        if start.elapsed() < AT_LEAST {
            assert_eq!(woken.load(Ordering::Relaxed), 1);
        }
        let before = woken.load(Ordering::Relaxed);
        hub.watch_sources(Vec::new()); // a new version
        look();
        assert_eq!(woken.load(Ordering::Relaxed), before + 1);
        assert_eq!(latest.lock().unwrap().as_ref().unwrap().snapshot.version, hub.version());
        // Without a link or a vehicle no age goes on.
        std::thread::sleep(AT_LEAST);
        look();
        assert_eq!(woken.load(Ordering::Relaxed), before + 1);
        hub.connect(LinkConfig::UdpIn { port: 0, local_only: true }).unwrap();
        look();
        let before = woken.load(Ordering::Relaxed);
        std::thread::sleep(AT_LEAST);
        look();
        assert_eq!(woken.load(Ordering::Relaxed), before + 1);
    }
}
