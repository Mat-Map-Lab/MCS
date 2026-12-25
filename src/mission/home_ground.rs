//! The ground's height where home was put, and at the aim points of runway approaches.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui;
use mcs_map::srtm::Terrain;

use crate::heights::HeightSource;
use crate::plan::{GroundAsked, Plan};

/// A home put on the map gets the height of the ground there, as in the app: waypoint altitudes
/// are measured from it. Looked up off the UI thread, once more when home moved meanwhile. So does
/// an approach whose elevation is above the ground at its aim point.
#[derive(Default)]
pub struct HomeGround {
    job: Option<Lookup>,
    runway: Option<(GroundAsked, Lookup)>,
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
    pub fn poll(&mut self, plan: &mut Plan, heights: &Arc<dyn HeightSource>, ctx: &egui::Context) {
        self.poll_home(plan, heights, ctx);
        self.poll_runways(plan, heights, ctx);
    }

    fn poll_home(&mut self, plan: &mut Plan, heights: &Arc<dyn HeightSource>, ctx: &egui::Context) {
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
        self.job = lookup(at, heights, ctx);
    }

    /// One at a time.
    fn poll_runways(&mut self, plan: &mut Plan, heights: &Arc<dyn HeightSource>, ctx: &egui::Context) {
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
            return ctx.request_repaint();
        }
        if let Some(of) = asked.first() {
            self.runway = lookup(of.2, heights, ctx).map(|job| (*of, job));
        }
    }
}

fn lookup(at: (f64, f64), heights: &Arc<dyn HeightSource>, ctx: &egui::Context) -> Option<Lookup> {
    let (tx, ground) = channel();
    let moved = Arc::new(AtomicBool::new(false));
    let (heights, ctx, stop) = (heights.clone(), ctx.clone(), moved.clone());
    let spawned = std::thread::Builder::new().name("ground-height".into()).spawn(move || {
        let mut alt = None;
        for _ in 0..TRIES {
            match heights.lookup(at.0, at.1) {
                Terrain::Height(h) => alt = Some(h),
                Terrain::Ocean => alt = Some(0.0),
                Terrain::Downloading if !stop.load(Ordering::Relaxed) => {
                    std::thread::sleep(RETRY);
                    continue;
                }
                _ => {}
            }
            break;
        }
        let _ = tx.send(alt);
        ctx.request_repaint();
    });
    match spawned {
        Ok(_) => Some(Lookup { ground, at, moved }),
        Err(e) => {
            log::error!("ground height not looked up: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heights::{FAKE_GROUND, FakeHeights};
    use mcs_mission::MissionKind::Mission;

    /// Home gets the ground's height as part of the step that put it there.
    #[test]
    fn home_is_put_on_the_ground() {
        let mut plan = Plan::default();
        let heights: Arc<dyn HeightSource> = Arc::new(FakeHeights);
        let mut g = HomeGround::default();
        plan.set_home(41.0, -87.0, None, None);
        for _ in 0..500 {
            g.poll(&mut plan, &heights, &egui::Context::default());
            if g.job.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(plan.home().unwrap().z, FAKE_GROUND);
        plan.undo(Mission);
        assert!(plan.home().is_none() && !plan.doc(Mission).can_undo());
    }
    /// An approach meets the ground at its aim point: it asks until it knows.
    #[test]
    fn an_approach_is_put_on_the_ground() {
        let mut plan = Plan::default();
        let heights: Arc<dyn HeightSource> = Arc::new(FakeHeights);
        let mut g = HomeGround::default();
        plan.set_home(41.0, -87.0, Some(FAKE_GROUND), None);
        let a = plan.add_waypoint(41.0, -87.04, true);
        plan.runway_click((41.0, -87.0));
        plan.runway_click((41.0, -86.99));
        plan.set_runway_angle(1, 0, Some(3.0), None);
        assert!(!plan.ground_asked().is_empty());
        for _ in 0..500 {
            g.poll(&mut plan, &heights, &egui::Context::default());
            if g.runway.is_none() && plan.ground_asked().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(plan.ground_asked().is_empty());
        plan.hold_on_approach(&[a].into(), Some(1));
        let out = crate::mission::geo::distance_m((41.0, -87.04), (41.0, -87.0));
        let z = plan.rows()[0].item.z;
        assert!((z - out * 3f64.to_radians().tan()).abs() < 1.0, "{z}");
    }
}
