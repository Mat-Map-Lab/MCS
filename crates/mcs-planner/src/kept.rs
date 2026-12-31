//! The plan kept between runs (src/mission/planAutosave.ts): one .mission file, the same as the app
//! before this one used, read at start and written a moment after each change. It isn't the user's
//! own file: what isn't in that still isn't at the next start. Also the last home (lastHome.ts), for when the plan
//! has none.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mcs_mission::missionfile::{self, PlanFile};
use mcs_util::file::write_synced;
use serde::{Deserialize, Serialize};

use super::Wake;
use super::geo::{LatLon, home_set};
use crate::plan::Plan;
use mcs_platform as platform;
use mcs_platform::settings::Key;

/// At most one save this long after a change (a drag makes many).
const SAVE_DELAY: Duration = Duration::from_millis(1000);
/// The window waits no longer than this for a disk that doesn't answer.
const READ_WAIT: Duration = Duration::from_secs(3);
/// The .mission file the plan was opened from or last saved to.
const FILE: Key<Option<PathBuf>> = Key::new("plan.file", || None);
/// It has changes that aren't in that file.
const UNSAVED: Key<bool> = Key::new("plan.unsaved", || false);
/// That file has parts this build doesn't know, which aren't in the plan.
const PARTIAL: Key<bool> = Key::new("plan.partial", || false);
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
    find(|n| std::env::var_os(n), mcs_util::app_dir::app_dir())
}

/// Beside it: the versions of the user's mission files that Save wrote over.
pub fn versions() -> Option<PathBuf> {
    Some(file()?.with_file_name("mission-versions"))
}

fn find(var: impl Fn(&str) -> Option<OsString>, own: Option<PathBuf>) -> Option<PathBuf> {
    let var = |n: &str| var(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let trial = || Some(var("MCS_NATIVE_LAYOUT")?.with_file_name("plan.mission"));
    var("MCS_PLAN_FILE").or_else(trial).or_else(|| Some(own?.join("plan.mission")))
}

/// What was found at start.
#[derive(Default, Debug, PartialEq)]
struct Found {
    /// None: none was kept, or it couldn't be read.
    plan: Option<PlanFile>,
    /// A newer MCS kept it: `plan` isn't all of it.
    partial: bool,
    /// Why it couldn't be read (or not all of it), and where it is now.
    problem: Option<String>,
    /// It is still there, the only copy: nothing may be written over it.
    keep_off: bool,
}

/// A plan that can't be read (a newer version's, damaged) is moved aside, never written over; one that
/// can't be read whole is copied aside.
fn read(path: &Path) -> Found {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::default(),
        Err(e) => {
            let problem = format!(
                "The mission from the last run couldn't be read ({}: {e}); it is left as it is, and changes aren't kept until MCS starts again",
                path.display()
            );
            return Found {
                problem: Some(problem),
                keep_off: true,
                ..Found::default()
            };
        }
    };
    let parsed = String::from_utf8(bytes)
        .map_err(|_| "not a text file".to_string())
        .and_then(|t| missionfile::open(&t));
    let e = match parsed {
        Ok((plan, unknown)) => {
            let mut found = Found {
                plan: Some(plan),
                ..Found::default()
            };
            if let Some(warning) = unknown.warning() {
                let copy = free_name(path, "newer");
                let copied = std::fs::copy(path, &copy);
                found.partial = true;
                found.keep_off = copied.is_err();
                found.problem = Some(match copied {
                    Ok(_) => format!("The mission from the last run: {warning} A whole copy is in {}", copy.display()),
                    Err(e) => format!(
                        "The mission from the last run: {warning} It couldn't be copied ({e}), so it is left as it is and changes aren't kept until MCS starts again"
                    ),
                });
            }
            return found;
        }
        Err(e) => e,
    };
    let aside = free_name(path, "unreadable");
    let (moved, keep_off) = match std::fs::rename(path, &aside) {
        Ok(()) => (format!("; it was moved to {}", aside.display()), false),
        Err(m) => (
            format!("; it couldn't be moved aside ({m}), so it is left as it is and changes aren't kept until MCS starts again"),
            true,
        ),
    };
    Found {
        problem: Some(format!("The mission from the last run couldn't be opened: {e}{moved}")),
        keep_off,
        ..Found::default()
    }
}

/// `plan.unreadable.mission`, or with a number: an earlier one moved aside stays too.
fn free_name(path: &Path, what: &str) -> PathBuf {
    let name = |n: u32| match n {
        1 => path.with_extension(format!("{what}.mission")),
        n => path.with_extension(format!("{what}-{n}.mission")),
    };
    (1..1000).map(name).find(|p| !p.exists()).unwrap_or_else(|| name(1000))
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
    unsaved: bool,
    partial: bool,
}

impl Kept {
    /// Starts reading; [`Self::restore`] takes what was found. `generator`: the program the file says
    /// it was written by.
    pub fn start(file: Option<PathBuf>, generator: &'static str, wake: &Wake) -> Reading {
        let (found_tx, found) = channel();
        let (save, plans) = channel::<PlanFile>();
        let (failed_tx, failed) = channel();
        let Some(file) = file else { return Reading { found, kept: Self::default() } };
        let wake = wake.clone();
        let mut said = false;
        let from = file.clone();
        let mut write_all = move || {
            while let Ok(mut plan) = plans.recv() {
                // Only the newest of those that came while one was written.
                while let Ok(newer) = plans.try_recv() {
                    plan = newer;
                }
                let written = missionfile::write(&plan, generator).map(|text| write_synced(&file, text.as_bytes()).map_err(|e| e.to_string()));
                let error = written.and_then(|r| r).err();
                // Said once until it works again.
                if error.is_some() != said {
                    said = error.is_some();
                    let _ = failed_tx.send(error.map(|e| format!("The mission couldn't be kept for the next run: {e}")));
                    wake.now();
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
    pub fn poll(&mut self, plan: &Plan, wake: &Wake) -> Option<String> {
        let mut problem = None;
        for e in self.failed.iter().flat_map(Receiver::try_iter) {
            self.broken = e.is_some();
            problem = e;
        }
        if self.path != plan.path {
            self.path.clone_from(&plan.path);
            FILE.set(&self.path);
        }
        if self.unsaved != plan.is_unsaved() {
            self.unsaved = plan.is_unsaved();
            UNSAVED.set(&self.unsaved);
        }
        if self.partial != plan.partial {
            self.partial = plan.partial;
            PARTIAL.set(&self.partial);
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
                wake.after(left);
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
    /// Go on with the plan of a window that failed: it is newer than the file if that couldn't be
    /// written. The file is only looked at, for whether it may be written over.
    pub fn go_on(self, plan: &Plan) -> (Kept, Option<String>) {
        let (mut kept, problem) = self.restore(&mut Plan::as_left());
        // Compared with the file at the next look, and written if it differs.
        kept.revision = plan.revision.wrapping_add(1);
        (kept, problem)
    }

    /// Put it in the (empty) plan. What to tell the user, if it couldn't be.
    pub fn restore(self, plan: &mut Plan) -> (Kept, Option<String>) {
        let mut kept = self.kept;
        if kept.save.is_none() {
            return (kept, None);
        }
        let found = self.found.recv_timeout(READ_WAIT).unwrap_or_else(|_| Found {
            problem: Some("The mission from the last run couldn't be read in time; it is left as it is, and changes aren't kept until MCS starts again".into()),
            keep_off: true,
            ..Found::default()
        });
        if let Some(p) = found.plan {
            plan.restore(p, FILE.get(), UNSAVED.get());
            let saved = PARTIAL.get();
            plan.partial = plan.path.is_some() && (found.partial || saved);
            kept.partial = saved;
        }
        if found.keep_off {
            // Not waited for either: the disk may never answer.
            (kept.save, kept.thread) = (None, None);
        }
        if let Some(p) = &found.problem {
            log::warn!("{p}");
        }
        (kept.revision, kept.last, kept.path) = (plan.revision, Some(plan.file()), plan.path.clone());
        kept.unsaved = plan.is_unsaved();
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
        let (kept, problem) = Kept::start(Some(file.into()), "MCS", &Wake::default()).restore(&mut plan);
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
        assert!(!back.can_undo() && !back.is_unsaved());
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

    /// A window failed after a write had failed: the next one's plan is the newer one, and is written.
    #[test]
    fn a_plan_newer_than_the_file_goes_on() {
        let dir = scratch("go-on");
        let file = dir.join("plan.mission");
        let (mut p, mut kept, _) = open(&file);
        p.add_waypoint(41.01, -87.0, true);
        kept.stop(&p);
        p.add_waypoint(41.02, -87.0, true);
        let next = || Kept::start(Some(file.clone()), "MCS", &Wake::default()).go_on(&p);
        let (mut kept, problem) = next();
        assert!(problem.is_none() && kept.works());
        assert_ne!(kept.revision, p.revision, "looked at again");
        kept.stop(&p);
        assert_eq!(open(&file).0.file(), p.file());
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
    fn one_a_newer_mcs_kept_opens_in_part_and_is_copied_aside() {
        let dir = scratch("newer");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plan.mission");
        let mut made = Plan::default();
        made.add_waypoint(41.0, -87.0, true);
        let whole = missionfile::write(&made.file(), "MCS 9.0.0")
            .unwrap()
            .replacen('{', "{\"weather\":{\"wind\":5},", 1);
        std::fs::write(&file, &whole).unwrap();
        let (mut p, mut kept, problem) = open(&file);
        let problem = problem.unwrap();
        assert!(problem.contains("weather") && problem.contains("plan.newer.mission"), "{problem}");
        assert!(p.rows().len() == 1 && kept.works());
        p.add_waypoint(41.1, -87.0, true);
        kept.stop(&p);
        assert_eq!(std::fs::read_to_string(dir.join("plan.newer.mission")).unwrap(), whole);
        let (p, _, problem) = open(&file);
        assert!(p.rows().len() == 2 && problem.is_none(), "said once");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Beside MCS's other files, on Linux and macOS too, where LOCALAPPDATA isn't set.
    #[test]
    fn kept_in_the_apps_folder_a_trial_runs_beside_its_layout() {
        let of = |vars: &[(&str, &str)], own: Option<&str>| find(|n| vars.iter().find(|v| v.0 == n).map(|v| v.1.into()), own.map(PathBuf::from));
        let own = Some("share/MCS");
        assert_eq!(of(&[], own), Some(Path::new("share/MCS").join("plan.mission")));
        assert_eq!(of(&[("MCS_PLAN_FILE", "")], None), None);
        let trial = ("MCS_NATIVE_LAYOUT", "trial/layout.json");
        assert_eq!(of(&[trial], own), Some(Path::new("trial").join("plan.mission")));
        assert_eq!(of(&[trial, ("MCS_PLAN_FILE", "my.mission")], own), Some(PathBuf::from("my.mission")));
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
