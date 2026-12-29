//! The ground's height where home was put, and at the aim points of runway approaches; and the paths of
//! contour searches, which come from it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use mcs_map::srtm::Terrain;
use mcs_map::terrain_source::GroundSource;
use mcs_mission::missionfile::SurveyContour;

use crate::Wake;
use crate::plan::{ContourAsked, GroundAsked, Plan};
use crate::survey::contour::work_out;
use mcs_platform::{Next, Worker};

/// A home put on the map gets the height of the ground there, as in the app: waypoint altitudes
/// are measured from it. Looked up off the UI thread, once more when home moved meanwhile. So does
/// an approach whose elevation is above the ground at its aim point.
#[derive(Default)]
pub struct HomeGround {
    job: Option<Lookup>,
    runway: Option<(GroundAsked, Lookup)>,
    contour: Option<Contour>,
    /// The terrain's `changes` when contours were last asked for.
    terrain: u64,
}

struct Contour {
    asked: ContourAsked,
    done: Receiver<Result<SurveyContour, &'static str>>,
    /// No longer asked for.
    moved: Arc<AtomicBool>,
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
/// An area can need several squares.
const CONTOUR_TRIES: usize = 80;

impl HomeGround {
    pub fn poll<S: GroundSource + ?Sized + 'static>(&mut self, plan: &mut Plan, heights: &Arc<S>, wake: &Wake) {
        self.poll_home(plan, heights, wake);
        self.poll_runways(plan, heights, wake);
        self.poll_contours(plan, heights, wake);
    }

    /// One at a time.
    fn poll_contours<S: GroundSource + ?Sized + 'static>(&mut self, plan: &mut Plan, heights: &Arc<S>, wake: &Wake) {
        if std::mem::replace(&mut self.terrain, heights.changes()) != self.terrain {
            plan.retry_contours();
        }
        let asked = plan.contours_asked();
        if let Some(job) = &self.contour {
            if !asked.contains(&job.asked) {
                job.moved.store(true, Ordering::Relaxed);
            }
            match job.done.try_recv() {
                Err(TryRecvError::Empty) => return,
                // It was told to stop: what it says is no answer, even if it is asked for again.
                _ if job.moved.load(Ordering::Relaxed) => {}
                Ok(got) => plan.set_contour(&job.asked, got),
                Err(TryRecvError::Disconnected) => plan.set_contour(&job.asked, Err("The contours couldn't be worked out")),
            }
            self.contour = None;
            return wake.now();
        }
        if let Some(asked) = asked.into_iter().next() {
            self.contour = Some(contours(asked, heights, wake));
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

fn contours<S: GroundSource + ?Sized + 'static>(asked: ContourAsked, heights: &Arc<S>, wake: &Wake) -> Contour {
    let (tx, done) = channel();
    let moved = Arc::new(AtomicBool::new(false));
    let (heights, wake, stop, of) = (heights.clone(), wake.clone(), moved.clone(), asked.1.clone());
    let mut tries = 1..CONTOUR_TRIES;
    let work = move || {
        let mut waits = false;
        let got = work_out(&of, |[lat, lon]| match heights.lookup(lat, lon) {
            _ if stop.load(Ordering::Relaxed) => None,
            Terrain::Height(h) => Some(h),
            Terrain::Ocean => Some(0.0),
            // Go on: every square that is missing is asked for at once.
            Terrain::Downloading => {
                waits = true;
                Some(0.0)
            }
            _ => None,
        });
        if waits && !stop.load(Ordering::Relaxed) {
            if tries.next().is_some() {
                return Next::At(Instant::now() + RETRY);
            }
            let _ = tx.send(Err("The terrain is still being downloaded"));
        } else {
            let _ = tx.send(got);
        }
        wake.now();
        Next::Stop
    };
    Worker::start("contours", work).detach();
    Contour { asked, done, moved }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    /// The first answers are that it is being downloaded.
    #[test]
    fn a_contour_search_waits_for_the_terrain() {
        struct Hill(std::sync::atomic::AtomicUsize);
        impl GroundSource for Hill {
            fn lookup(&self, lat: f64, lon: f64) -> Terrain {
                if self.0.fetch_add(1, Ordering::Relaxed) < 5 {
                    return Terrain::Downloading;
                }
                Terrain::Height((900.0 - crate::geo::distance_m((46.0, 8.0), (lat, lon)) / 2.0) as f32 as _)
            }
        }
        let mut plan = Plan::default();
        let mut v = crate::survey_rows::new_circle_survey(&[], [46.0, 8.0], 60.0, 3);
        v.settings.pattern = mcs_mission::missionfile::SurveyPattern::Contour;
        plan.edit_surveys(None, |all| all.push(v));
        let heights = Arc::new(Hill(Default::default()));
        let mut g = HomeGround::default();
        for _ in 0..1500 {
            g.poll(&mut plan, &heights, &Wake::default());
            if !plan.rows().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(plan.rows().len() > 8 && plan.contours_asked().is_empty());
    }

    /// Changed and changed back while the terrain downloads: the first job's end is no failure.
    #[test]
    fn a_contour_search_changed_back_is_worked_out() {
        struct Slow(AtomicBool);
        impl GroundSource for Slow {
            fn lookup(&self, lat: f64, lon: f64) -> Terrain {
                if !self.0.load(Ordering::Relaxed) {
                    return Terrain::Downloading;
                }
                Terrain::Height((900.0 - crate::geo::distance_m((46.0, 8.0), (lat, lon)) / 2.0) as f32 as _)
            }
        }
        let mut plan = Plan::default();
        let mut v = crate::survey_rows::new_circle_survey(&[], [46.0, 8.0], 60.0, 3);
        v.settings.pattern = mcs_mission::missionfile::SurveyPattern::Contour;
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        let heights = Arc::new(Slow(AtomicBool::new(false)));
        let mut g = HomeGround::default();
        g.poll(&mut plan, &heights, &Wake::default());
        plan.edit_survey(id, None, |v| v.settings.spacing *= 2.0);
        g.poll(&mut plan, &heights, &Wake::default());
        plan.undo();
        heights.0.store(true, Ordering::Relaxed);
        for _ in 0..1500 {
            g.poll(&mut plan, &heights, &Wake::default());
            if !plan.rows().is_empty() {
                break;
            }
            assert_eq!(plan.contour_problem(plan.survey_of(id).unwrap()), None);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(plan.rows().len() > 8);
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
