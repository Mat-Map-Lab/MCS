//! Watching the Hub off the UI thread: a new state wakes the UI, and every position becomes a track
//! point whether or not a frame was drawn for it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_vehicle::hub::{Hub, Snapshot};

use crate::camera::world;

/// How often the Hub is looked at: what this adds to a message's way to the screen, at most.
const EVERY: Duration = Duration::from_millis(5);
/// Without a new message, states are still passed on this often (a lost link shows by its age).
const AT_LEAST: Duration = Duration::from_millis(500);

pub struct Update {
    pub snapshot: Snapshot,
    pub at: Instant,
    /// Another link was opened: earlier vehicles and tracks are not this one's.
    pub new_link: bool,
    /// Track points (world coordinates, m AMSL) since the last update taken, by vehicle.
    pub points: BTreeMap<u8, Vec<([f64; 2], f32)>>,
}

pub struct Telemetry {
    latest: Arc<Mutex<Option<Update>>>,
    stop: Arc<AtomicBool>,
}

impl Telemetry {
    pub fn start(hub: Arc<Hub>, wake: impl Fn() + Send + 'static) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let t = Self {
            latest: latest.clone(),
            stop: stop.clone(),
        };
        let spawned = std::thread::Builder::new()
            .name("telemetry".into())
            .spawn(move || watch(&hub, &latest, &stop, &wake));
        if let Err(e) = spawned {
            log::error!("telemetry thread could not start: {e}");
        }
        t
    }

    /// What is new since the last call.
    pub fn take(&self) -> Option<Update> {
        self.latest.lock().unwrap().take()
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn watch(hub: &Hub, latest: &Mutex<Option<Update>>, stop: &AtomicBool, wake: &dyn Fn()) {
    // A jump in a played log is as another link: its track doesn't follow on.
    let run = |link| (link, hub.playback().map(|p| p.status().epoch));
    let mut last: Option<(u64, (u64, Option<u32>), Instant)> = None;
    let mut last_point: BTreeMap<u8, (f64, f64)> = BTreeMap::new();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(EVERY);
        let before = hub.playback().map(|p| p.status().epoch);
        let snapshot = hub.snapshot();
        let run = run(snapshot.link);
        if run.1 != before {
            // It may be of before the jump or after it.
            continue;
        }
        let now = Instant::now();
        let new_link = last.is_some_and(|(_, last, _)| last != run);
        if last.is_some_and(|(version, _, at)| !new_link && version == snapshot.version && now - at < AT_LEAST) {
            continue;
        }
        last = Some((snapshot.version, run, now));
        if new_link {
            last_point.clear();
        }
        let mut slot = latest.lock().unwrap();
        // A state the UI has not taken yet: replaced, its track points kept.
        let (mut points, pending_new_link) = match slot.take() {
            Some(u) if !new_link => (u.points, u.new_link),
            _ => (BTreeMap::new(), false),
        };
        for v in snapshot.vehicles.iter().filter(|v| v.has_position) {
            if last_point.insert(v.sysid, (v.lat, v.lon)) != Some((v.lat, v.lon)) {
                points.entry(v.sysid).or_default().push((world(v.lat, v.lon), v.alt_msl));
            }
        }
        *slot = Some(Update {
            snapshot,
            at: now,
            new_link: new_link || pending_new_link,
            points,
        });
        drop(slot);
        wake();
    }
}
