//! The ground's height where home was put, at the aim points of runway approaches, and under a survey
//! whose photos are worked out.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use mcs_map::srtm::Terrain;
use mcs_map::terrain_source::GroundSource;

use crate::plan::{GroundAsked, Plan};
use crate::{Wake, photos};
use mcs_platform::{Next, Worker};

/// A home put on the map gets the height of the ground there, as in the app: waypoint altitudes
/// are measured from it. Looked up off the UI thread, once more when home moved meanwhile. So does
/// an approach whose elevation is above the ground at its aim point.
#[derive(Default)]
pub struct HomeGround {
    job: Option<Lookup>,
    runway: Option<(GroundAsked, Lookup)>,
    area: Option<(Vec<[f64; 2]>, AreaLookup)>,
}

struct AreaLookup {
    /// Lowest and highest.
    ground: Receiver<Option<(f64, f64)>>,
    /// No longer asked for.
    stop: Arc<AtomicBool>,
}

struct Lookup {
    ground: Receiver<Option<f64>>,
    at: (f64, f64),
    /// No longer asked for.
    moved: Arc<AtomicBool>,
}

/// While the square downloads: ask again this often, this many times (as the app).
const RETRY: Duration = Duration::from_millis(1500);
const TRIES: usize = 20;

impl HomeGround {
    pub fn poll<S: GroundSource + ?Sized + 'static>(&mut self, plan: &mut Plan, heights: &Arc<S>, wake: &Wake) {
        self.poll_home(plan, heights, wake);
        self.poll_runways(plan, heights, wake);
        self.poll_area(plan, heights, wake);
    }

    fn poll_area<S: GroundSource + ?Sized + 'static>(&mut self, plan: &mut Plan, heights: &Arc<S>, wake: &Wake) {
        if let Some((area, job)) = &self.area {
            if plan.area_ground_asked() != Some(area) {
                job.stop.store(true, Ordering::Relaxed);
            }
            match job.ground.try_recv() {
                Err(TryRecvError::Empty) => return,
                got => plan.set_area_ground(area, got.ok().flatten()),
            }
            self.area = None;
        }
        if let Some(area) = plan.area_ground_asked() {
            self.area = Some((area.to_vec(), area_lookup(area.to_vec(), heights, wake)));
        }
    }

    fn poll_home<S: GroundSource + ?Sized + 'static>(&mut self, plan: &mut Plan, heights: &Arc<S>, wake: &Wake) {
        if let Some(job) = &self.job {
            if plan.home_needs_ground {
                job.moved.store(true, Ordering::Relaxed);
            }
            match job.ground.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Some(alt)) => plan.ground_home(job.at, alt),
                _ => {}
            }
            self.job = None;
        }
        if !std::mem::take(&mut plan.home_needs_ground) {
            return;
        }
        let Some(at) = plan.home().map(|h| (h.x, h.y)) else { return };
        self.job = Some(lookup(at, heights, wake));
    }

    /// One at a time.
    fn poll_runways<S: GroundSource + ?Sized + 'static>(&mut self, plan: &mut Plan, heights: &Arc<S>, wake: &Wake) {
        let asked = plan.ground_asked();
        if let Some((of, job)) = &self.runway {
            if !asked.contains(of) {
                job.moved.store(true, Ordering::Relaxed);
            }
            match job.ground.try_recv() {
                Err(TryRecvError::Empty) => return,
                got => plan.ground_runway(*of, got.ok().flatten()),
            }
            self.runway = None;
            return wake.now();
        }
        if let Some(of) = asked.first() {
            self.runway = Some((*of, lookup(of.2, heights, wake)));
        }
    }
}

fn lookup<S: GroundSource + ?Sized + 'static>(at: (f64, f64), heights: &Arc<S>, wake: &Wake) -> Lookup {
    let (tx, ground) = channel();
    let moved = Arc::new(AtomicBool::new(false));
    let (heights, wake, stop) = (heights.clone(), wake.clone(), moved.clone());
    let mut tries = 1..TRIES;
    let ask = move || {
        let alt = match heights.lookup(at.0, at.1) {
            Terrain::Height(h) => Some(h),
            Terrain::Ocean => Some(0.0),
            Terrain::Downloading if !stop.load(Ordering::Relaxed) && tries.next().is_some() => return Next::At(Instant::now() + RETRY),
            _ => None,
        };
        let _ = tx.send(alt);
        wake.now();
        Next::Stop
    };
    Worker::start("ground-height", ask).detach();
    Lookup { ground, at, moved }
}

/// The lowest and highest ground in an area. None: some of it isn't known.
fn area_lookup<S: GroundSource + ?Sized + 'static>(area: Vec<[f64; 2]>, heights: &Arc<S>, wake: &Wake) -> AreaLookup {
    let (tx, ground) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (heights, wake, stopped) = (heights.clone(), wake.clone(), stop.clone());
    let mut tries = 1..TRIES;
    let ask = move || {
        let (mut found, mut downloading) = (Some((f64::INFINITY, f64::NEG_INFINITY)), false);
        for [lat, lon] in photos::ground_points(&area) {
            if stopped.load(Ordering::Relaxed) {
                found = None;
                break;
            }
            let height = match heights.lookup(lat, lon) {
                Terrain::Height(h) => Some(h),
                Terrain::Ocean => Some(0.0),
                Terrain::Downloading => {
                    downloading = true;
                    None
                }
                _ => None,
            };
            found = found.zip(height).map(|((low, high), h)| (low.min(h), high.max(h)));
        }
        if downloading && !stopped.load(Ordering::Relaxed) && tries.next().is_some() {
            return Next::At(Instant::now() + RETRY);
        }
        let _ = tx.send(found.filter(|(low, high)| low <= high));
        wake.now();
        Next::Stop
    };
    Worker::start("area-ground", ask).detach();
    AreaLookup { ground, stop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::AreaGround;

    const GROUND: f64 = 900.0;
    struct Flat;
    impl GroundSource for Flat {
        fn lookup(&self, _: f64, _: f64) -> Terrain {
            Terrain::Height(GROUND)
        }
    }

    /// Home gets the ground's height as part of the step that put it there.
    #[test]
    fn home_is_put_on_the_ground() {
        let mut plan = Plan::default();
        let heights = Arc::new(Flat);
        let mut g = HomeGround::default();
        plan.set_home(41.0, -87.0, None, None);
        for _ in 0..500 {
            g.poll(&mut plan, &heights, &Wake::default());
            if g.job.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(plan.home().unwrap().z, GROUND);
        plan.undo();
        assert!(plan.home().is_none() && !plan.can_undo());
    }

    /// Rises to the east; nothing is known west of 88° W.
    struct Slope;
    impl GroundSource for Slope {
        fn lookup(&self, _: f64, lon: f64) -> Terrain {
            if lon < -88.0 {
                Terrain::Missing
            } else {
                Terrain::Height((lon + 88.0) * 1000.0)
            }
        }
    }

    #[test]
    fn a_surveys_lowest_and_highest_ground_is_found() {
        let mut plan = Plan::default();
        let square = |west: f64| vec![[41.0, west], [41.0, west + 0.01], [41.01, west + 0.01], [41.01, west]];
        let v = crate::survey_rows::new_survey(&[], square(-87.5), 100.0, 3);
        plan.edit_surveys(None, |all| all.push(v));
        let mut g = HomeGround::default();
        let mut ask = |plan: &mut Plan| {
            for _ in 0..500 {
                match plan.area_ground(1) {
                    AreaGround::Waiting => g.poll(plan, &Arc::new(Slope), &Wake::default()),
                    found => return found,
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            AreaGround::Waiting
        };
        let AreaGround::Between(low, high) = ask(&mut plan) else { panic!() };
        assert!((low - 500.0).abs() < 1e-6 && (high - 510.0).abs() < 1e-6, "{low} {high}");
        // Moved: the answer was for where it was.
        plan.edit_survey(1, None, |s| s.area = square(-88.005));
        assert_eq!(plan.area_ground(1), AreaGround::Waiting);
        assert_eq!(ask(&mut plan), AreaGround::Unknown);
    }

    /// An approach meets the ground at its aim point: it asks until it knows.
    #[test]
    fn an_approach_is_put_on_the_ground() {
        let mut plan = Plan::default();
        let heights = Arc::new(Flat);
        let mut g = HomeGround::default();
        plan.set_home(41.0, -87.0, Some(GROUND), None);
        let a = plan.add_waypoint(41.0, -87.04, true);
        plan.runway_click((41.0, -87.0));
        plan.runway_click((41.0, -86.99));
        plan.set_runway_angle(1, 0, Some(3.0), None);
        assert!(!plan.ground_asked().is_empty());
        for _ in 0..500 {
            g.poll(&mut plan, &heights, &Wake::default());
            if g.runway.is_none() && plan.ground_asked().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(plan.ground_asked().is_empty());
        plan.hold_on_approach(&[a].into(), Some(1));
        let out = crate::geo::distance_m((41.0, -87.04), (41.0, -87.0));
        let z = plan.rows()[0].item.z;
        assert!((z - out * 3f64.to_radians().tan()).abs() < 1.0, "{z}");
    }
}
