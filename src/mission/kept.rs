//! The plan kept between runs (src/mission/planAutosave.ts): one .mission file, the same as the app
//! before this one used, read at start and written a moment after each change. It isn't the user's
//! own file: keeping it marks no list saved. Also the last home (lastHome.ts), for when the plan
//! has none.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;
use mcs_mission::missionfile::{self, PlanFile};
use serde::{Deserialize, Serialize};

use super::files::GENERATOR;
use super::geo::{LatLon, home_set};
use crate::plan::Plan;
use crate::platform;
use crate::settings::Key;

/// At most one save this long after a change (a drag makes many).
const SAVE_DELAY: Duration = Duration::from_millis(1000);
/// The window waits no longer than this for a disk that doesn't answer.
const READ_WAIT: Duration = Duration::from_secs(3);
/// The .mission file the plan was opened from or last saved to.
const FILE: Key<Option<PathBuf>> = Key::new("plan.file", || None);
const LAST_HOME: Key<Option<HomePlace>> = Key::new("plan.lastHome", || None);

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct HomePlace {
    lat: f64,
    lon: f64,
    alt: f64,
}

/// Where maps start that were never moved, once there was a home.
pub fn last_home() -> Option<LatLon> {
    let h = LAST_HOME.get()?;
    let real = h.lat.abs() <= 90.0 && h.lon.abs() <= 180.0 && (h.lat, h.lon) != (0.0, 0.0);
    real.then_some((h.lat, h.lon))
}

/// `MCS_PLAN_FILE` names another file. A trial run with a layout of its own keeps its plan beside
/// that, never the user's.
pub fn file() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let trial = || Some(var("MCS_NATIVE_LAYOUT")?.with_file_name("plan.mission"));
    let own = || Some(var("LOCALAPPDATA")?.join("MCS").join("plan.mission"));
    var("MCS_PLAN_FILE").or_else(trial).or_else(own)
}

/// What was found at start.
#[derive(Default, Debug, PartialEq)]
struct Found {
    /// None: none was kept, or it couldn't be read.
    plan: Option<PlanFile>,
    /// Why it couldn't be read, and where it is now.
    problem: Option<String>,
    /// It is still there, the only copy: nothing may be written over it.
    keep_off: bool,
}

/// A plan that can't be read (a newer version's, damaged) is moved aside, never written over.
fn read(path: &Path) -> Found {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::default(),
        Err(e) => {
            let problem = format!(
                "The plan from the last run couldn't be read ({}: {e}); it is left as it is, and changes aren't kept until MCS starts again",
                path.display()
            );
            return Found {
                plan: None,
                problem: Some(problem),
                keep_off: true,
            };
        }
    };
    let parsed = String::from_utf8(bytes)
        .map_err(|_| "not a text file".to_string())
        .and_then(|t| missionfile::parse(&t));
    let e = match parsed {
        Ok(plan) => {
            return Found {
                plan: Some(plan),
                ..Found::default()
            };
        }
        Err(e) => e,
    };
    let aside = free_name(path);
    let (moved, keep_off) = match std::fs::rename(path, &aside) {
        Ok(()) => (format!("; it was moved to {}", aside.display()), false),
        Err(m) => (
            format!("; it couldn't be moved aside ({m}), so it is left as it is and changes aren't kept until MCS starts again"),
            true,
        ),
    };
    Found {
        plan: None,
        problem: Some(format!("The plan from the last run couldn't be opened: {e}{moved}")),
        keep_off,
    }
}

/// `plan.unreadable.mission`, or with a number: an earlier one moved aside stays too.
fn free_name(path: &Path) -> PathBuf {
    let name = |n: u32| match n {
        1 => path.with_extension("unreadable.mission"),
        n => path.with_extension(format!("unreadable-{n}.mission")),
    };
    (1..1000).map(name).find(|p| !p.exists()).unwrap_or_else(|| name(1000))
}

/// Whole and on the disk before it takes the old one's place: after a power cut there is one or the
/// other. For a user's plans.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}.new", std::process::id()));
    let written = std::fs::File::create(&part)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// The kept plan's file, and the thread that reads and writes it.
#[derive(Default)]
pub struct Kept {
    /// Dropped to end the thread. None: nothing is kept.
    save: Option<Sender<PlanFile>>,
    failed: Option<Receiver<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    /// In a page, which has no threads: writes what was sent.
    in_page: Option<Box<dyn FnMut()>>,
    /// The plan's revision last looked at, and what was sent then.
    revision: u64,
    last: Option<PlanFile>,
    due: Option<Instant>,
    /// The last write failed.
    broken: bool,
    path: Option<PathBuf>,
}

impl Kept {
    /// Starts reading; [`Self::restore`] takes what was found.
    pub fn start(file: Option<PathBuf>, ctx: &egui::Context) -> Reading {
        let (found_tx, found) = channel();
        let (save, plans) = channel::<PlanFile>();
        let (failed_tx, failed) = channel();
        let Some(file) = file else { return Reading { found, kept: Self::default() } };
        let ctx = ctx.clone();
        let mut said = false;
        let from = file.clone();
        let mut write_all = move || {
            while let Ok(mut plan) = plans.recv() {
                // Only the newest of those that came while one was written.
                while let Ok(newer) = plans.try_recv() {
                    plan = newer;
                }
                let text = missionfile::write(&plan, GENERATOR);
                let error = write(&file, text.as_bytes()).err();
                // Said once until it works again.
                if error.is_some() != said {
                    said = error.is_some();
                    let _ = failed_tx.send(error.map(|e| format!("The plan couldn't be kept for the next run: {e}")));
                    ctx.request_repaint();
                }
            }
        };
        if !platform::DESKTOP {
            let _ = found_tx.send(read(&from));
            let kept = Self {
                save: Some(save),
                failed: Some(failed),
                in_page: Some(Box::new(write_all)),
                ..Self::default()
            };
            return Reading { found, kept };
        }
        let work = move || {
            let f = read(&from);
            let keep_off = f.keep_off;
            if found_tx.send(f).is_ok() && !keep_off {
                write_all();
            }
        };
        let thread = std::thread::Builder::new().name("kept-plan".into()).spawn(work);
        if let Err(e) = &thread {
            log::error!("the plan isn't kept: {e}");
        }
        let kept = Self {
            save: Some(save),
            failed: Some(failed),
            thread: thread.ok(),
            ..Self::default()
        };
        Reading { found, kept }
    }

    /// Whether what is in the plan will be there at the next start.
    pub fn works(&self) -> bool {
        self.save.is_some() && !self.broken
    }

    /// Each frame: write what changed, a moment later. Something to tell the user, if any.
    pub fn poll(&mut self, plan: &Plan, ctx: &egui::Context) -> Option<String> {
        let mut problem = None;
        for e in self.failed.iter().flat_map(Receiver::try_iter) {
            self.broken = e.is_some();
            problem = e;
        }
        if self.path != plan.path {
            self.path.clone_from(&plan.path);
            FILE.set(&self.path);
        }
        if plan.revision != self.revision {
            self.revision = plan.revision;
            self.due.get_or_insert_with(|| Instant::now() + SAVE_DELAY);
        }
        if let Some(due) = self.due {
            let left = due.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.keep(plan);
            } else {
                ctx.request_repaint_after(left);
            }
        }
        problem
    }

    fn keep(&mut self, plan: &Plan) {
        self.due = None;
        if let Some(h) = home_set(plan.home()) {
            LAST_HOME.set(&Some(HomePlace { lat: h.x, lon: h.y, alt: h.z }));
        }
        let Some(save) = &self.save else { return };
        let now = plan.file();
        if self.last.as_ref() != Some(&now) || self.broken {
            self.last = Some(now.clone());
            let _ = save.send(now);
            if let Some(write) = &mut self.in_page {
                write();
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn keep_now(&mut self, plan: &Plan) {
        if plan.revision != self.revision || self.due.is_some() {
            self.revision = plan.revision;
            self.keep(plan);
        }
    }

    /// The window closes: what changed in the last second too.
    pub fn stop(&mut self, plan: &Plan) {
        self.keep(plan);
        self.save = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The kept plan on its way.
pub struct Reading {
    found: Receiver<Found>,
    kept: Kept,
}

impl Reading {
    /// Put it in the (empty) plan. What to tell the user, if it couldn't be.
    pub fn restore(self, plan: &mut Plan) -> (Kept, Option<String>) {
        let mut kept = self.kept;
        if kept.save.is_none() {
            return (kept, None);
        }
        let found = self.found.recv_timeout(READ_WAIT).unwrap_or_else(|_| Found {
            plan: None,
            problem: Some("The plan from the last run couldn't be read in time; it is left as it is, and changes aren't kept until MCS starts again".into()),
            keep_off: true,
        });
        if let Some(p) = found.plan {
            plan.restore(p, FILE.get());
        }
        if found.keep_off {
            // Not waited for either: the disk may never answer.
            (kept.save, kept.thread) = (None, None);
        }
        if let Some(p) = &found.problem {
            log::warn!("{p}");
        }
        (kept.revision, kept.last, kept.path) = (plan.revision, Some(plan.file()), plan.path.clone());
        (kept, found.problem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_mission::MissionKind;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcs-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn open(file: &Path) -> (Plan, Kept, Option<String>) {
        let mut plan = Plan::default();
        let (kept, problem) = Kept::start(Some(file.into()), &egui::Context::default()).restore(&mut plan);
        (plan, kept, problem)
    }

    #[test]
    fn a_plan_is_there_at_the_next_start() {
        let dir = scratch("back");
        let file = dir.join("sub").join("plan.mission");
        let (mut p, mut kept, problem) = open(&file);
        assert!(problem.is_none() && p.is_empty() && kept.works());
        p.set_home(41.0, -87.0, Some(180.0), None);
        p.add_waypoint(41.01, -87.0, true);
        p.add_circle(41.0, -87.0, true);
        p.add_overlay("a".into(), "a.kml".into(), Vec::new());
        kept.stop(&p);
        let (mut back, mut kept, _) = open(&file);
        assert_eq!(back.file(), p.file());
        assert!(!back.doc(MissionKind::Mission).can_undo() && !back.is_dirty());
        // Nothing changed: nothing written.
        std::fs::remove_file(&file).unwrap();
        kept.stop(&back);
        assert!(!file.exists());
        // Emptied: that is kept too.
        let (_, mut kept, _) = open(&file);
        back.clear(MissionKind::Mission);
        kept.stop(&back);
        assert!(open(&file).0.rows().is_empty());
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unreadable_plan_is_moved_aside_not_lost() {
        let dir = scratch("aside");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plan.mission");
        let future = "{\"format\":\"mcs-mission\",\"version\":99,\"generator\":\"MCS 9.0.0\"}";
        std::fs::write(&file, future).unwrap();
        let (p, mut kept, problem) = open(&file);
        let problem = problem.unwrap();
        assert!(problem.contains("version 99") && problem.contains("plan.unreadable.mission"), "{problem}");
        assert!(kept.works());
        kept.stop(&p);
        assert_eq!(std::fs::read_to_string(dir.join("plan.unreadable.mission")).unwrap(), future);
        // Not text; and the earlier one stays.
        std::fs::write(&file, [0xff, 0xfe, 0, 0x7b]).unwrap();
        assert!(open(&file).2.unwrap().contains("not a text file"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_that_cannot_be_moved_is_left_alone() {
        // A folder in its place can't be read, nor replaced.
        let dir = scratch("stuck");
        let file = dir.join("plan.mission");
        std::fs::create_dir_all(&file).unwrap();
        let (mut p, mut kept, problem) = open(&file);
        assert!(problem.is_some() && !kept.works());
        p.add_waypoint(1.0, 2.0, true);
        kept.stop(&p);
        assert!(file.is_dir());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
