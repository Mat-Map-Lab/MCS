//! The ground's height where home was put.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui;
use mcs_map::srtm::Terrain;

use crate::heights::HeightSource;
use crate::plan::Plan;

/// A home put on the map gets the height of the ground there, as in the app: waypoint altitudes
/// are measured from it. Looked up off the UI thread, once more when home moved meanwhile.
#[derive(Default)]
pub struct HomeGround {
    job: Option<Lookup>,
}

struct Lookup {
    ground: Receiver<Option<f64>>,
    at: (f64, f64),
    moved: Arc<AtomicBool>,
}

/// While the square downloads: ask again this often, this many times (as the app).
const RETRY: Duration = Duration::from_millis(1500);
const TRIES: usize = 20;

impl HomeGround {
    pub fn poll(&mut self, plan: &mut Plan, heights: &Arc<dyn HeightSource>, ctx: &egui::Context) {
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
        let (tx, ground) = channel();
        let moved = Arc::new(AtomicBool::new(false));
        let (heights, ctx, stop) = (heights.clone(), ctx.clone(), moved.clone());
        let spawned = std::thread::Builder::new().name("home-ground".into()).spawn(move || {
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
            Ok(_) => self.job = Some(Lookup { ground, at, moved }),
            Err(e) => log::error!("home's ground height not looked up: {e}"),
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
}
