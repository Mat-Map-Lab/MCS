//! The Mission panel (src/panels/plan/): the switch between the plan's lists, the vehicle's Read
//! and Write, files, editing, and the line under the table. The table is `mission::table`; the
//! Overlay, Survey and GCS tabs have panels of their own. Also what each vehicle holds, read when
//! it appears (src/mission/vehicleMission.ts).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Key, Modifiers, Sense, Stroke, StrokeKind, Ui, vec2};
use mcs_mission::kml::Shape;
use mcs_mission::mission_commands as catalog;
use mcs_mission::missionfile::LoadedFile;
use mcs_mission::qgcplan::{QgcFamily, QgcVehicle};
use mcs_mission::{Mission, MissionKind};
use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::modes::Firmware;

use crate::actions::Commands;
use crate::confirm::{Confirm, How};
use crate::dock::Screen;
use crate::mission::analysis::Analysis;
use crate::mission::files::{self, Save};
use crate::mission::holds::{self, HomeMatch};
use crate::mission::los::LosReport;
use crate::mission::overlay_ui::{self, plural};
use crate::mission::survey_ui::{self, SurveyPanel};
use crate::mission::table::{FRAMES, RAW, Table};
use crate::mission::{gcs_ui, runway_ui};
use crate::plan::{self, KINDS, Mode, Plan};
use crate::platform::{self, Ask, Edition, FileDialog, edition};
use crate::services::Passed;
use crate::units::{self, Quantity};
use crate::{theme, toast};

/// The vehicle the plan is for: the one connected, else the family chosen.
#[derive(Clone, Copy)]
pub struct Target {
    pub sysid: Option<u8>,
    pub armed: bool,
    pub firmware: Firmware,
}

/// The families, as the drop-down lists them.
const FAMILIES: [(u8, &str); 4] = [
    (catalog::PLANE, "Plane / QuadPlane"),
    (catalog::COPTER, "Copter"),
    (catalog::ROVER, "Rover"),
    (catalog::SUB, "Sub"),
];

impl Target {
    /// Of the vehicle connected, when its firmware says one.
    pub fn own_family(self) -> Option<u8> {
        self.sysid?;
        match self.firmware {
            Firmware::ArduPlane => Some(catalog::PLANE),
            Firmware::ArduCopter => Some(catalog::COPTER),
            Firmware::ArduRover => Some(catalog::ROVER),
            Firmware::ArduSub => Some(catalog::SUB),
            Firmware::Px4 | Firmware::Unknown => None,
        }
    }

    pub fn family(self) -> u8 {
        self.own_family().unwrap_or_else(|| plan::FAMILY.get())
    }

    fn qgc(self) -> QgcVehicle {
        QgcVehicle {
            family: match self.family() {
                catalog::COPTER => QgcFamily::Copter,
                catalog::ROVER => QgcFamily::Rover,
                catalog::SUB => QgcFamily::Sub,
                _ => QgcFamily::Plane,
            },
            px4: self.firmware == Firmware::Px4,
        }
    }
}

/// One of three, by list.
fn by_kind<T>(k: MissionKind, [mission, fence, rally]: [T; 3]) -> T {
    match k {
        MissionKind::Mission => mission,
        MissionKind::Fence => fence,
        MissionKind::Rally => rally,
    }
}

fn index(k: MissionKind) -> usize {
    match k {
        MissionKind::Mission => 0,
        MissionKind::Fence => 1,
        MissionKind::Rally => 2,
    }
}

fn noun(k: MissionKind) -> &'static str {
    by_kind(k, ["mission", "fence", "rally points"])
}

fn capital(k: MissionKind) -> &'static str {
    by_kind(k, ["Mission", "Fence", "Rally points"])
}

fn count(k: MissionKind, n: usize) -> String {
    match k {
        MissionKind::Mission => plural(n, "item", "items"),
        _ => plural(n, "point", "points"),
    }
}

/// What came of work done off the UI thread.
enum Done {
    Read(Whose, Result<Mission, String>),
    /// The list's revision that was written.
    Written(Whose, u64, Result<Mission, String>),
    Opened(PathBuf, Result<Box<LoadedFile>, String>),
    Kml(PathBuf, Result<Vec<Shape>, String>),
    /// The lists' revisions saved in it, and what the format couldn't hold.
    Saved(Save, PathBuf, [u64; 3], Result<Vec<String>, String>),
    Canceled,
}

/// Whose list: a vehicle on a link (another link's vehicle 1 is another vehicle).
#[derive(Clone, Copy, PartialEq)]
struct Whose {
    link: u64,
    sysid: u8,
    kind: MissionKind,
    /// Read because the vehicle appeared, not because the user asked.
    unasked: bool,
}

/// A vehicle's lists are read this long after it appears, and its mission this often tried again.
const SETTLE: Duration = Duration::from_millis(1500);
const TRIES: u8 = 3;

struct Appeared {
    due: Instant,
    tries: u8,
    /// The list read next, of [`KINDS`]; past the end: done.
    next: usize,
}

/// Work running, with how far it is.
struct Job {
    name: &'static str,
    done: Receiver<Done>,
    progress: Arc<[AtomicUsize; 2]>,
}

impl Job {
    fn at(&self) -> [usize; 2] {
        self.progress.each_ref().map(|n| n.load(Ordering::Relaxed))
    }
}

enum Message {
    Fine(String),
    Warn(String),
    Problem(String),
}

#[derive(Default)]
pub struct MissionPanel {
    /// With a vehicle: one at a time.
    transfer: Option<Job>,
    file: Option<Job>,
    messages: Vec<Message>,
    link: u64,
    appeared: BTreeMap<u8, Appeared>,
    /// The lists the vehicles have, as last read or written.
    on_vehicles: BTreeMap<u8, [Option<Mission>; 3]>,
    /// Goes up with each change of them.
    pub vehicles_revision: u64,
    /// A .kml read, waiting for what it is to become.
    kml: Option<(PathBuf, Vec<Shape>)>,
    /// What each panel is at, by its screen and copy.
    views: BTreeMap<(Screen, String), View>,
}

#[derive(Default)]
struct View {
    table: Table,
    survey: SurveyPanel,
}

type Progress<'a> = &'a (dyn Fn(usize, usize) + Sync);

/// How far a transfer is, for its button.
struct Report {
    at: Arc<[AtomicUsize; 2]>,
    ctx: egui::Context,
}

impl Report {
    fn tell(&self, n: usize, of: usize) {
        let [done, all] = &*self.at;
        done.store(n, Ordering::Relaxed);
        all.store(of, Ordering::Relaxed);
        self.ctx.request_repaint();
    }
}

/// The frame that sees that work is over, also when it panicked, so its button works again.
struct Wake(egui::Context);
impl Drop for Wake {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

/// A transfer with the vehicle beside the UI.
fn start_transfer<F>(name: &'static str, ctx: &egui::Context, work: impl FnOnce(Report) -> F + Send + 'static) -> Result<Job, String>
where
    F: Future<Output = Done> + 'static,
{
    let (tx, done) = channel();
    let progress = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let report = Report {
        at: progress.clone(),
        ctx: ctx.clone(),
    };
    crate::platform::go(&format!("mission-{name}"), move || async move {
        // Dropped last, after the sender.
        let _wake = Wake(report.ctx.clone());
        let tx = tx;
        let _ = tx.send(work(report).await);
    })
    .map_err(|e| e.to_string())?;
    Ok(Job { name, done, progress })
}

/// One piece of work beside the UI.
fn start(name: &'static str, ctx: &egui::Context, work: impl FnOnce(Progress) -> Done + Send + 'static) -> Result<Job, String> {
    start_asking(Ask::Nothing, name, ctx, |_, progress| work(progress))
}

/// The same with the file the user picks first.
fn start_asking(
    ask: Ask,
    name: &'static str,
    ctx: &egui::Context,
    work: impl FnOnce(Option<PathBuf>, Progress) -> Done + Send + 'static,
) -> Result<Job, String> {
    let (tx, done) = channel();
    let progress = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let (at, ctx) = (progress.clone(), ctx.clone());
    ask.then(&format!("mission-{name}"), move |path| {
        let wake = Wake(ctx);
        let result = work(path, &|n, of| {
            let [done, all] = &*at;
            done.store(n, Ordering::Relaxed);
            all.store(of, Ordering::Relaxed);
            wake.0.request_repaint();
        });
        let _ = tx.send(result);
        drop(tx);
    })
    .map_err(|e| e.to_string())?;
    Ok(Job { name, done, progress })
}

const PLAN_FILES: [&str; 6] = ["mission", "plan", "waypoints", "txt", "fence", "rally"];
const LOG_FILES: [&str; 3] = ["bin", "log", "tlog"];

fn open_dialog() -> Ask {
    crate::platform::FileDialog::new()
        .set_title("Load")
        .add_filter("Plans and waypoint files", &[&PLAN_FILES[..], &LOG_FILES].concat())
        .add_filter("MCS plan", &["mission"])
        .add_filter("QGroundControl plan", &["plan"])
        .add_filter("Waypoint files (Mission Planner)", &PLAN_FILES[2..])
        .add_filter("Flight logs (the mission in them)", &LOG_FILES)
        .open()
}

fn save_dialog(what: Save, plan: Option<&Path>) -> Ask {
    let filter = match what {
        Save::Plan => "MCS plan",
        Save::Qgc => "QGroundControl plan",
        Save::Kml => "Google Earth",
        Save::List(_) | Save::Set => "Waypoint files",
    };
    FileDialog::new()
        .set_title("Save")
        .add_filter(filter, &[what.extension()])
        .set_file_name(what.name(plan))
        .save()
}

/// The dialog asked about the file picked; a set's other files are written too.
fn may_replace(what: Save, path: &Path) -> bool {
    let there: Vec<String> = what.paths(path).into_iter().filter(|p| p != path && p.exists()).map(|p| name_of(&p)).collect();
    let (exist, them) = if there.len() == 1 { ("exists", "it") } else { ("exist", "them") };
    there.is_empty() || platform::confirm("Export", format!("{} already {exist}. Replace {them}?", there.join(" and ")))
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

type Place = holds::Home;

/// The home a vehicle's mission is shown with: its own, else the one the vehicle reports (PX4's
/// mission has none), else the plan's, so that heights above home can be drawn. True: the plan's.
pub fn shown_home(read: Option<&Mission>, reported: Option<Place>, plan: Option<Place>) -> (Option<Place>, bool) {
    let set = |h: &Place| !holds::no_home(Some(*h));
    let own = read.and_then(|m| m.home.as_ref()).map(place).filter(set).or(reported.filter(set));
    let plans = plan.filter(set).filter(|_| own.is_none() && read.is_some_and(|m| !m.items.is_empty()));
    (own.or(plans), plans.is_some())
}

pub fn reported_home(s: Option<&Snapshot>, sysid: u8) -> Option<Place> {
    let home = s?.vehicles.iter().find(|v| v.sysid == sysid)?.home.as_ref()?;
    Some((home.lat, home.lon, home.alt))
}

pub fn place(m: &mcs_mission::MissionItem) -> Place {
    (m.x, m.y, m.z)
}

impl MissionPanel {
    fn begin(&mut self, r: Result<Job, String>, transfer: bool) {
        match r {
            Ok(j) if transfer => self.transfer = Some(j),
            Ok(j) => self.file = Some(j),
            Err(e) => self.messages.push(Message::Problem(e)),
        }
    }

    /// Take what finished work brought (every frame, whether or not the panel shows).
    pub fn poll(&mut self, plan: &mut Plan, c: &Commands, s: Option<&Snapshot>) {
        for slot in 0..2 {
            let job = if slot == 0 { &mut self.transfer } else { &mut self.file };
            let Some(j) = job else { continue };
            let done = match j.done.try_recv() {
                Ok(d) => d,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => {
                    self.messages.push(Message::Problem(format!("{} failed: see the log", j.name)));
                    *job = None;
                    continue;
                }
            };
            *job = None;
            self.take(done, plan, c, s);
        }
        self.messages.extend(
            plan.said
                .drain(..)
                .map(|(warn, text)| if warn { Message::Warn(text) } else { Message::Fine(text) }),
        );
    }

    fn fail(&mut self, c: &Commands, text: String) {
        c.inbox.say(3, text.clone());
        self.messages.push(Message::Problem(text));
    }

    fn take(&mut self, done: Done, plan: &mut Plan, c: &Commands, s: Option<&Snapshot>) {
        match done {
            Done::Canceled => {}
            // Another link by now: another vehicle's.
            Done::Read(from, _) | Done::Written(from, ..) if from.link != self.link => {}
            Done::Read(from, r) => self.take_read(from, r, plan, c, s),
            Done::Written(from, revision, Ok(m)) => {
                let what = count(from.kind, m.items.len());
                c.inbox.say(6, format!("{} written to vehicle: {what}", capital(from.kind)));
                self.messages.push(Message::Fine(format!("{} written: {what}", capital(from.kind))));
                self.keep(from.sysid, from.kind, m);
                plan.mark_saved(from.kind, revision);
            }
            Done::Written(from, _, Err(e)) => self.fail(c, format!("Write {} failed: {e}", noun(from.kind))),
            Done::Opened(path, Ok(file)) => {
                let (what, warnings) = files::open(plan, &path, *file);
                let name = name_of(&path);
                c.inbox.say(6, format!("Loaded {name}: {what}"));
                self.with_losses(c, format!("Loaded {name}: {what}"), &warnings);
            }
            Done::Opened(path, Err(e)) => self.fail(c, format!("{} not loaded: {e}", name_of(&path))),
            Done::Kml(path, Ok(shapes)) => self.kml = Some((path, shapes)),
            Done::Kml(path, Err(e)) => self.fail(c, format!("{} not loaded: {e}", name_of(&path))),
            Done::Saved(what, path, revisions, Ok(losses)) => {
                // The lists stay unsaved in the other formats: those can't be opened as the same plan.
                for (k, r) in KINDS.into_iter().zip(revisions) {
                    if matches!(what, Save::Plan | Save::Set) || what == Save::List(k) {
                        plan.mark_saved(k, r);
                    }
                }
                if what == Save::Plan {
                    plan.path = Some(path.clone());
                }
                let names: Vec<String> = what.paths(&path).iter().map(|p| name_of(p)).collect();
                c.inbox.say(6, format!("Saved {}", names.join(", ")));
                self.with_losses(c, format!("Saved {}", names.join(", ")), &losses);
            }
            Done::Saved(_, path, _, Err(e)) => self.fail(c, format!("{} not saved: {e}", name_of(&path))),
        }
    }

    fn with_losses(&mut self, c: &Commands, text: String, losses: &[String]) {
        self.messages.push(if losses.is_empty() {
            Message::Fine(text)
        } else {
            losses.iter().for_each(|l| c.inbox.say(4, l.clone()));
            Message::Warn(format!("{text}. {}", losses.join(" ")))
        });
    }

    fn take_read(&mut self, from: Whose, r: Result<Mission, String>, plan: &mut Plan, c: &Commands, s: Option<&Snapshot>) {
        let k = from.kind;
        let mut m = match r {
            Ok(m) => m,
            Err(e) if from.unasked => {
                let Some(a) = self.appeared.get_mut(&from.sysid) else { return };
                if k != MissionKind::Mission {
                    // Old firmware may have no fence or rally points in this protocol: no error.
                    a.next += 1;
                    c.inbox.say(6, format!("Could not read {} from vehicle {}: {e}", noun(k), from.sysid));
                } else if a.tries >= TRIES {
                    a.next = KINDS.len();
                    c.inbox.say(4, format!("Could not read mission from vehicle {}: {e}", from.sysid));
                }
                return;
            }
            Err(e) => return self.fail(c, format!("Read {} failed: {e}", noun(k))),
        };
        c.inbox.say(6, format!("{} read from vehicle: {}", capital(k), count(k, m.items.len())));
        self.keep(from.sysid, k, m.clone());
        if let Some(a) = self.appeared.get_mut(&from.sysid).filter(|a| from.unasked && a.next == index(k)) {
            a.next += 1;
        }
        let reported = reported_home(s, from.sysid);
        // PX4's mission has no home: the one it reports.
        let home = m.home.as_ref().map(place).filter(|h| !holds::no_home(Some(*h))).or(reported);
        if from.unasked {
            // Into the plan unless the user is working on one.
            let d = plan.doc(k);
            if d.dirty || !d.rows().is_empty() || m.items.is_empty() {
                return;
            }
        } else {
            let fw = s
                .and_then(|s| s.vehicles.iter().find(|v| v.sysid == from.sysid))
                .map_or(Firmware::Unknown, |v| v.firmware);
            if holds::holds(plan.doc(k).rows().iter().map(|r| &r.item), m.items.iter(), fw) {
                // The vehicle has a survey's waypoints, not the survey: the plan stays as it is.
                plan.mark_saved(k, plan.doc(k).revision);
                self.messages.push(identical(k, plan.home().map(place), home));
                return;
            }
        }
        // Without a position a vehicle answers 0, 0: the plan's own home isn't lost for that.
        m.home = home.map(|(lat, lon, alt)| mcs_mission::MissionItem::home(lat, lon, alt));
        let kept = k == MissionKind::Mission && m.home.is_none() && !holds::no_home(plan.home().map(place));
        let what = count(k, m.items.len());
        plan.replace(k, m);
        if from.unasked {
            return;
        }
        self.messages.push(if kept {
            Message::Warn("The vehicle has no home yet: the plan keeps its own.".into())
        } else {
            Message::Fine(format!("{} read: {what}", capital(k)))
        });
    }

    /// A logic function or a plugin read or wrote a mission. For the plan it is as with this
    /// panel's own Read and Write.
    pub fn take_passed(&mut self, p: Passed, plan: &mut Plan, c: &Commands, s: Option<&Snapshot>) {
        let kind = MissionKind::Mission;
        if !p.for_plan {
            return self.keep(p.sysid, kind, p.mission);
        }
        if p.read {
            let from = Whose {
                link: self.link,
                sysid: p.sysid,
                kind,
                unasked: false,
            };
            return self.take_read(from, Ok(p.mission), plan, c, s);
        }
        c.inbox.say(6, format!("Mission written to vehicle: {}", count(kind, p.mission.items.len())));
        // Changed since it was sent: still to be written.
        if plan.to_mission(kind).items == p.mission.items {
            plan.mark_saved(kind, plan.doc(kind).revision);
        }
        self.keep(p.sysid, kind, p.mission);
    }

    pub fn keep(&mut self, sysid: u8, k: MissionKind, m: Mission) {
        *by_kind(k, self.on_vehicles.entry(sysid).or_default().each_mut()) = Some(m);
        self.vehicles_revision += 1;
    }

    /// The list this vehicle has, once read.
    pub fn on_vehicle(&self, sysid: u8, k: MissionKind) -> Option<&Mission> {
        by_kind(k, self.on_vehicles.get(&sysid)?.each_ref()).as_ref()
    }

    /// Read the lists of each vehicle that appears (as the app does; parameters never).
    pub fn follow(&mut self, s: &Snapshot, linked: bool, c: &Commands, ctx: &egui::Context) {
        if s.link != self.link || !linked {
            self.link = s.link;
            self.appeared.clear();
            if !self.on_vehicles.is_empty() {
                self.on_vehicles.clear();
                self.vehicles_revision += 1;
            }
            if !linked {
                return;
            }
        }
        let now = Instant::now();
        for v in s.vehicles.iter().filter(|v| v.connected) {
            let first = Appeared {
                due: now + SETTLE,
                tries: 0,
                next: 0,
            };
            let a = self.appeared.entry(v.sysid).or_insert(first);
            let Some(k) = KINDS.get(a.next).copied().filter(|_| self.transfer.is_none()) else {
                continue;
            };
            if now < a.due {
                ctx.request_repaint_after(a.due - now);
                continue;
            }
            if k == MissionKind::Mission {
                (a.tries, a.due) = (a.tries + 1, now + SETTLE);
            }
            self.start_read(c, v.sysid, k, true, ctx);
        }
    }

    /// Say what was done or failed.
    pub fn toast(&mut self, ctx: &egui::Context) {
        for m in self.messages.drain(..) {
            match m {
                Message::Fine(s) => toast::info(ctx, s),
                Message::Warn(s) => toast::warn(ctx, s),
                Message::Problem(s) => toast::bad(ctx, s),
            }
        }
    }

    pub fn open_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        let job = start("Load", ctx, move |_| {
            let r = files::read(&path);
            Done::Opened(path, r.map(Box::new))
        });
        self.begin(job, false);
    }

    /// `ask`: where to; else the plan's own file, when it has one.
    fn save(&mut self, what: Save, plan: &Plan, target: Target, ask: bool, ctx: &egui::Context) {
        let (file, revisions, path) = (plan.file(), plan.revisions(), plan.path.clone());
        let own = path.clone().filter(|_| !ask);
        let dialog = if own.is_some() { Ask::Nothing } else { save_dialog(what, path.as_deref()) };
        let job = start_asking(dialog, "Save", ctx, move |picked, _| {
            let picked = picked.filter(|p| may_replace(what, p));
            let Some(to) = own.or(picked) else { return Done::Canceled };
            let r = what.write(&to, &file, target.qgc());
            Done::Saved(what, to, revisions, r)
        });
        self.begin(job, false);
    }

    fn load_kml(&mut self, ctx: &egui::Context) {
        let dialog = FileDialog::new().set_title("Load KML");
        let dialog = dialog.add_filter("Google Earth (KML / KMZ)", &["kml", "kmz"]).open();
        let job = start_asking(dialog, "Load KML", ctx, |picked, _| match picked {
            Some(p) => {
                let r = files::read_kml(&p);
                Done::Kml(p, r)
            }
            None => Done::Canceled,
        });
        self.begin(job, false);
    }

    fn start_read(&mut self, c: &Commands, sysid: u8, kind: MissionKind, unasked: bool, ctx: &egui::Context) {
        let (c, link) = (c.clone(), self.link);
        let job = start_transfer("Read", ctx, move |report| async move {
            let _one = c.transfer.held().await;
            let r = mcs_vehicle::mission::download_async(&c.hub, sysid, kind, &|n, of| report.tell(n, of)).await;
            Done::Read(Whose { link, sysid, kind, unasked }, r)
        });
        self.begin(job, true);
    }

    pub fn read(&mut self, c: &Commands, sysid: u8, kind: MissionKind, ctx: &egui::Context) {
        self.start_read(c, sysid, kind, false, ctx);
    }

    /// `fast`: several items at a time, for a slow link.
    pub fn write(&mut self, plan: &Plan, c: &Commands, sysid: u8, kind: MissionKind, fast: bool, ctx: &egui::Context) {
        let (c, m, link) = (c.clone(), plan.to_mission(kind), self.link);
        let revision = plan.doc(kind).revision;
        let job = start_transfer(if fast { "Write Fast" } else { "Write" }, ctx, move |report| async move {
            let _one = c.transfer.held().await;
            let r = mcs_vehicle::mission::upload_async(&c.hub, sysid, kind, &m, fast, &|n, of| report.tell(n, of)).await;
            let unasked = false;
            Done::Written(Whose { link, sysid, kind, unasked }, revision, r.map(|()| m))
        });
        self.begin(job, true);
    }

    pub fn is_busy(&self) -> bool {
        self.transfer.is_some() || self.file.is_some()
    }

    // ------------------------------------------------------------ the panel

    /// `at`: the screen and copy of the panel. `los`: from a map in 3D that checks it.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        at: (Screen, &str),
        plan: &mut Plan,
        c: &Commands,
        s: Option<&Snapshot>,
        target: Target,
        a: &Analysis,
        los: Option<&LosReport>,
    ) {
        // Taken out while it is used beside `self`.
        let key = (at.0, at.1.to_string());
        let mut view = self.views.remove(&key).unwrap_or_default();
        view.table.copy.clone_from(&key.1);
        self.panel(ui, &mut view, plan, c, s, target, a, los);
        self.views.insert(key, view);
    }

    #[allow(clippy::too_many_arguments)]
    fn panel(
        &mut self,
        ui: &mut Ui,
        view: &mut View,
        plan: &mut Plan,
        c: &Commands,
        s: Option<&Snapshot>,
        target: Target,
        a: &Analysis,
        los: Option<&LosReport>,
    ) {
        let vehicle_home = target.sysid.and_then(|id| reported_home(s, id));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            switch(ui, plan);
            ui.separator();
            match plan.mode() {
                Mode::Overlay => {
                    self.kml_button(ui);
                    overlay_ui::toolbar(ui, plan);
                }
                Mode::Survey => survey_ui::toolbar(ui, plan),
                Mode::Runway => runway_ui::toolbar(ui, plan),
                Mode::Gcs => gcs_ui::toolbar(ui, plan),
                Mode::Mission | Mode::Fence | Mode::Rally => self.toolbar(ui, &view.table.copy, plan, c, target, vehicle_home),
            }
        });
        match plan.mode() {
            Mode::Overlay => overlay_ui::ui(ui, plan),
            Mode::Survey => view.survey.ui(ui, plan),
            Mode::Runway => runway_ui::ui(ui, plan),
            Mode::Gcs => gcs_ui::ui(ui, plan, vehicle_home.map(|h| (h.0, h.1)), los),
            Mode::Mission | Mode::Fence | Mode::Rally => {
                let k = plan.active();
                let all = ui.available_rect_before_wrap();
                // Below the toolbar, even where that leaves the summary no room.
                let (table, summary) = all.split_top_bottom_at_y((all.bottom() - 22.0).max(all.top()));
                ui.scope_builder(egui::UiBuilder::new().max_rect(table), |ui| {
                    // A low panel has no room for even a row.
                    ui.shrink_clip_rect(table);
                    view.table.ui(ui, plan, k, a);
                });
                ui.scope_builder(egui::UiBuilder::new().max_rect(summary), |ui| summary_line(ui, plan, k, a));
            }
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, copy: &str, plan: &mut Plan, c: &Commands, target: Target, vehicle_home: Option<Place>) {
        let k = plan.active();
        if let Some(id) = target.sysid {
            ui.weak("For");
            ui.strong(format!("SYS {id} · {:?}", target.firmware));
        }
        if target.own_family().is_none() {
            together(ui, "family", |ui| families(ui, plan));
        }
        if edition() != Edition::Planner {
            self.transfers(ui, plan, c, target, k);
            ui.separator();
        }
        self.files_ui(ui, plan, target, k);
        ui.separator();
        edit_buttons(ui, plan, k, vehicle_home);
        ui.separator();
        let raw = RAW.at(copy);
        let mut on = raw.get();
        let hint = "Show the raw MAVLink parameters P1-P4 exactly as they are sent to the vehicle";
        if ui.checkbox(&mut on, "Raw P1–P4").on_hover_text(hint).changed() {
            raw.set(&on);
        }
        ui.separator();
        row_tools(ui, plan, k);
        ui.separator();
        defaults(ui, k);
    }

    fn transfers(&mut self, ui: &mut Ui, plan: &Plan, c: &Commands, target: Target, k: MissionKind) {
        let t = theme::of(ui.ctx());
        let ctx = ui.ctx().clone();
        let on = target.sysid.is_some() && self.transfer.is_none();
        // How far it is fills the button that started it, so nothing in the toolbar moves.
        let progress = |name: &str| {
            let [n, of] = self.transfer.as_ref().filter(|j| j.name == name)?.at();
            Some((n, of))
        };
        let fill = |ui: &Ui, r: egui::Rect, at: Option<(usize, usize)>| {
            if let Some((n, of)) = at {
                let full = r.with_max_x(r.left() + r.width() * (n as f32 / of.max(1) as f32));
                ui.painter().rect_filled(full, 3.0, Color32::from_rgba_unmultiplied(140, 198, 63, 110));
            }
        };
        let said = |at: Option<(usize, usize)>, doing: &str, hint: String| match at {
            Some((n, of)) => format!("{doing} {} {n}/{of}", noun(k)),
            None => hint,
        };
        let them = by_kind(k, ["its mission", "its fence", "its rally points"]);
        let at = progress("Read");
        let hint = match target.sysid {
            Some(_) => format!("Download the {} from the vehicle", noun(k)),
            None => format!("Connect a vehicle to read {them}"),
        };
        let r = ui.add_enabled(on, theme::colored("⇩ Read", t.accent_dim, t.accent));
        fill(ui, r.rect, at);
        let hint = said(at, "Reading", hint);
        let read = r.on_hover_text(&hint).on_disabled_hover_text(&hint).clicked();

        let mut write = None;
        for fast in [false, true] {
            let name = if fast { "Write Fast" } else { "Write" };
            let at = progress(name);
            let empty = if plan.doc(k).rows().is_empty() { "; empty = clears it" } else { "" };
            let hint = match target.sysid {
                None => format!("Connect a vehicle to write the {}", noun(k)),
                Some(_) if fast => {
                    "Write for a slow or poor radio link: sends several items at a time instead of waiting for the vehicle to ask for each one. Like Write, it replaces what is on the vehicle (empty = clears it) and is done only when the vehicle confirms.".into()
                }
                Some(_) => format!("Upload the {} to the vehicle (replaces {them}{empty})", noun(k)),
            };
            let hint = said(at, "Writing", hint);
            let label = format!("⇧ {name}");
            let (back, edge) = if fast { (t.bg_raised, t.border) } else { (t.accent_dim, t.accent) };
            let size = vec2(if fast { 104.0 } else { 118.0 }, ui.spacing().interact_size.y);
            room_for(ui, size.x);
            let watches = mcs_vehicle::page_link::only_watches();
            let hint = if watches { crate::actions::WATCHES.into() } else { hint };
            let clicked = ui.add_enabled_ui(on && !watches, |ui| {
                let id = ui.scope_id().with(("write", fast, index(k), target.sysid));
                if target.armed {
                    let ask = Confirm {
                        id,
                        label: &label,
                        question: "ARMED: write?",
                        how: How::As("missionWriteArmed"),
                        fill: back,
                        border: edge,
                        size,
                    };
                    return ask.ui(ui, &hint);
                }
                let b = theme::colored(&label, back, edge);
                ui.add_sized(size, b).on_hover_text(&hint).on_disabled_hover_text(&hint).clicked()
            });
            fill(ui, clicked.response.rect, at);
            if clicked.inner {
                write = Some(fast);
            }
        }
        if let Some(id) = target.sysid {
            if read {
                self.read(c, id, k, &ctx);
            } else if let Some(fast) = write {
                self.write(plan, c, id, k, fast, &ctx);
            }
        }
    }

    fn files_ui(&mut self, ui: &mut Ui, plan: &Plan, target: Target, k: MissionKind) {
        let ctx = ui.ctx().clone();
        let idle = self.file.is_none();
        let button = |ui: &mut Ui, text: &str, hint: &str| ui.add_enabled(idle, egui::Button::new(text)).on_hover_text(hint).clicked();
        let hint = "Open a .mission file (the whole plan), a QGroundControl .plan file, a .waypoints file (mission, fence or rally points: each goes to its own list), or a flight log (.bin, .tlog: the mission in it)";
        if button(ui, "Load", hint) {
            let job = start_asking(open_dialog(), "Load", &ctx, |picked, _| match picked {
                Some(p) => {
                    let r = files::read(&p);
                    Done::Opened(p, r.map(Box::new))
                }
                None => Done::Canceled,
            });
            self.begin(job, false);
        }
        let to = plan.path.as_ref().map_or("a .mission file".into(), |p| crate::platform::shown(p));
        if button(
            ui,
            "Save",
            &format!("Save the whole plan (mission, fence, rally points, surveys, overlays) to {to}"),
        ) {
            self.save(Save::Plan, plan, target, false, &ctx);
        }
        if button(ui, "Save as", "Save the whole plan to another .mission file, which Save then writes to") {
            self.save(Save::Plan, plan, target, true, &ctx);
        }
        let mut export = None;
        // As one: in a nested `Ui` the button would squeeze into what the row has left, a letter per line.
        together(ui, "export", |ui| {
            if !idle {
                ui.disable();
            }
            let hint = "Save files for other programs (surveys become plain waypoints; locks and overlays aren't in them)";
            let menu = ui.menu_button("Export ▾", |ui| {
                let items = [
                    (
                        format!("This list ({}) as .waypoints…", noun(k)),
                        format!("The {} only, as one .waypoints file", noun(k)),
                        Save::List(k),
                    ),
                    (
                        "Mission Planner set (.waypoints, .fence, .rally)…".into(),
                        "Mission, fence and rally points as three files with one name: .waypoints, .fence, .rally".into(),
                        Save::Set,
                    ),
                    (
                        "QGroundControl plan (.plan)…".into(),
                        "Mission, fence and rally points in one QGroundControl .plan file".into(),
                        Save::Qgc,
                    ),
                    (
                        "Google Earth (.kml)…".into(),
                        "The mission's path, the fence and the rally points, to look at in Google Earth (on the ground: no altitudes)".into(),
                        Save::Kml,
                    ),
                ];
                for (text, hint, what) in items {
                    if ui.button(text).on_hover_text(hint).clicked() {
                        export = Some(what);
                        ui.close();
                    }
                }
            });
            menu.response.on_hover_text(hint);
        });
        if let Some(what) = export {
            self.save(what, plan, target, true, &ctx);
        }
        self.kml_button(ui);
    }

    fn kml_button(&mut self, ui: &mut Ui) {
        let hint = "Load a Google Earth .kml / .kmz file as an inclusion zone, an exclusion zone (fence), or a map overlay (lines for reference)";
        let r = ui.add_enabled(self.file.is_none(), egui::Button::new("Load KML"));
        if r.on_hover_text(hint).clicked() {
            self.load_kml(&ui.ctx().clone());
        }
    }

    /// What the .kml file just read is to become.
    pub fn ask_kml(&mut self, ctx: &egui::Context, plan: &mut Plan, c: &Commands) {
        let Some((path, shapes)) = &self.kml else { return };
        let polygons = files::polygons(shapes);
        let answer = egui::Modal::new(egui::Id::unique("load-kml")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(egui::RichText::new("Load KML").font(theme::bold(15.0)));
            ui.weak(format!("{}: {}", name_of(path), files::describe(shapes)));
            ui.add_space(4.0);
            let stay = |where_: &str| match polygons {
                0 => "No polygons in this file".to_string(),
                1 => format!("Fence: the vehicle must stay {where_} this polygon"),
                n => format!("Fence: the vehicle must stay {where_} these {n} polygons"),
            };
            let options = [
                ("Load as inclusion zone", stay("inside"), polygons > 0),
                ("Load as exclusion zone", stay("out of"), polygons > 0),
                (
                    "Load as overlay",
                    "Lines on the maps, for reference only: never sent to the vehicle".into(),
                    true,
                ),
            ];
            let mut chosen = None;
            for (i, (label, hint, on)) in options.into_iter().enumerate() {
                let mut text = egui::text::LayoutJob::default();
                let part = |font, color| egui::TextFormat::simple(font, color);
                let v = ui.visuals();
                text.append(label, 0.0, part(theme::bold(13.0), v.text_color()));
                text.append(&format!("\n{hint}"), 0.0, part(egui::FontId::proportional(12.0), v.weak_text_color()));
                let b = egui::Button::new(text).min_size(vec2(360.0, 42.0));
                if ui.add_enabled(on, b).clicked() {
                    chosen = Some(Some(i));
                }
            }
            if ui.button("Cancel").clicked() {
                chosen = Some(None);
            }
            chosen
        });
        let Some(choice) = answer.inner.or(answer.should_close().then_some(None)) else {
            return;
        };
        let Some((path, shapes)) = self.kml.take() else { return };
        let what = match choice {
            None => return,
            Some(2) => {
                let what = files::describe(&shapes);
                files::kml_as_overlay(plan, &path, shapes);
                format!("loaded as a map overlay ({what})")
            }
            Some(i) => files::kml_as_fence(plan, &shapes, i == 0),
        };
        let text = format!("{}: {what}", name_of(&path));
        c.inbox.say(6, text.clone());
        self.messages.push(Message::Fine(text));
    }
}

/// What a Read says of a list identical to the plan's.
fn identical(k: MissionKind, plan: Option<Place>, vehicle: Option<Place>) -> Message {
    match k {
        MissionKind::Fence => return Message::Fine("The fence on the vehicle is identical: no changes".into()),
        MissionKind::Rally => return Message::Fine("The rally points on the vehicle are identical: no changes".into()),
        MissionKind::Mission => {}
    }
    match holds::match_home(plan, vehicle, &units::saved()) {
        HomeMatch::Same => Message::Fine("The mission on the vehicle is identical: no changes. Home matches.".into()),
        HomeMatch::NoVehicle => Message::Warn("The mission on the vehicle is identical. The vehicle has no home yet.".into()),
        HomeMatch::NoPlan => Message::Fine("The mission on the vehicle is identical: no changes".into()),
        HomeMatch::Off { distance, height, higher } => {
            let how = if higher { "higher" } else { "lower" };
            Message::Warn(format!(
                "The mission on the vehicle is identical, but the vehicle's home is {distance} from the plan's and {height} {how}."
            ))
        }
    }
}

const TABS: [(Mode, &str, &str); 7] = [
    (Mode::Mission, "Command", "Plan the mission (waypoints and commands)"),
    (
        Mode::Fence,
        "Fence",
        "Plan the geofence: inclusion / exclusion polygons and circles, return point",
    ),
    (Mode::Rally, "Rally", "Plan rally points: alternative places to return to instead of home"),
    (
        Mode::Overlay,
        "Overlay",
        "Map overlays loaded from KML files (lines for reference only): show / hide, color, remove",
    ),
    (
        Mode::Survey,
        "Survey",
        "Survey areas: draw an area on the map (or start from a fence or KML polygon) and cover it with a pattern of waypoints",
    ),
    (
        Mode::Runway,
        "RWY",
        "Runways: drawn on the map, to hold waypoints on their approach (never sent to the vehicle)",
    ),
    (
        Mode::Gcs,
        "GCS",
        "Ground stations: home and other crews' antennas Antenna LOS (a map in 3D) checks the path from, and their radio (never sent to the vehicle)",
    ),
];

/// The list being edited, on every map and in every Mission panel. A dot marks unsaved changes.
fn switch(ui: &mut Ui, plan: &mut Plan) {
    let t = theme::of(ui.ctx());
    let height = ui.spacing().interact_size.y;
    let mut picked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // One piece: it doesn't break over two lines.
        let size = |ui: &Ui, text: &str, n: usize| {
            let wide = |s: &str, f| ui.painter().layout_no_wrap(s.into(), f, t.text).size().x;
            wide(text, theme::bold(13.0)) + 20.0 + if n > 0 { wide(&n.to_string(), theme::bold(10.0)) + 12.0 } else { 0.0 }
        };
        let counts = [0, 0, 0, plan.overlays.len(), plan.surveys().len(), plan.runways().len(), plan.gcs.points.len()];
        let widths: Vec<f32> = TABS.iter().zip(counts).map(|(tab, n)| size(ui, tab.1, n)).collect();
        let (all, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), height), Sense::hover());
        let mut x = all.left();
        for (i, (((mode, text, hint), w), count)) in TABS.into_iter().zip(widths).zip(counts).enumerate() {
            let r = egui::Rect::from_min_size(egui::pos2(x, all.top()), vec2(w, height));
            x += w;
            let active = plan.mode() == mode;
            let dirty = !matches!(mode, Mode::Survey | Mode::Runway) && mode.list().is_some_and(|k| plan.doc(k).dirty);
            let response = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, text));
            let color = match mode {
                // Not the plan's cyan on the map: too near Overlay's.
                Mode::Mission => Color32::from_rgb(0xff, 0xe1, 0x4d),
                Mode::Fence => Color32::from_rgb(0x3d, 0xdc, 0x84),
                Mode::Rally => Color32::from_rgb(0xc0, 0x84, 0xfc),
                Mode::Overlay => Color32::from_rgb(0, 0xe5, 0xff),
                Mode::Survey => t.survey,
                Mode::Runway => Color32::from_rgb(0xd8, 0xde, 0xe6),
                Mode::Gcs => Color32::from_rgb(0x7a, 0xb8, 0xff),
            };
            let p = ui.painter();
            let end = |on: bool| if on { 4 } else { 0 };
            let round = CornerRadius {
                nw: end(i == 0),
                sw: end(i == 0),
                ne: end(i == TABS.len() - 1),
                se: end(i == TABS.len() - 1),
            };
            if active {
                p.rect_filled(r, round, color);
            } else if response.hovered() {
                p.rect_filled(r, round, t.bg_raised);
            }
            if i > 0 {
                p.vline(r.left(), r.y_range(), Stroke::new(1.0, t.border));
            }
            let ink = if active { Color32::BLACK } else { t.text };
            let font = if active { theme::bold(13.0) } else { egui::FontId::proportional(13.0) };
            let label = p.layout_no_wrap(text.into(), font, ink);
            let from = if count > 0 { r.left() + 10.0 } else { r.center().x - label.size().x / 2.0 };
            let at = egui::pos2(from, r.center().y - label.size().y / 2.0);
            let after = at.x + label.size().x + 4.0;
            p.galley(at, label, ink);
            if count > 0 {
                let n = p.layout_no_wrap(count.to_string(), theme::bold(10.0), ink);
                let pill = egui::Rect::from_center_size(egui::pos2(after + n.size().x / 2.0 + 4.0, r.center().y), n.size() + vec2(8.0, 2.0));
                let back = if active {
                    Color32::from_black_alpha(50)
                } else {
                    Color32::from_rgba_unmultiplied(0, 229, 255, 64)
                };
                p.rect_filled(pill, 6.0, back);
                p.galley(pill.center() - n.size() / 2.0, n, ink);
            }
            if dirty {
                p.circle_filled(r.right_top() + vec2(-5.0, 5.0), 2.5, Color32::from_rgb(0xff, 0x9f, 0x43));
            }
            let hint = if dirty { format!("{hint} (unsaved changes)") } else { hint.into() };
            if response.on_hover_text(hint).clicked() {
                picked = Some(mode);
            }
        }
        ui.painter().rect_stroke(all, 4.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
    });
    if let Some(m) = picked {
        plan.set_mode(m);
    }
}

/// The family planned for, while no vehicle says it.
fn families(ui: &mut Ui, plan: &mut Plan) {
    let now = plan::FAMILY.get();
    let name = FAMILIES.iter().find(|f| f.0 == now).map_or("", |f| f.1);
    let r = egui::ComboBox::from_id_salt("family").selected_text(name).width(130.0).show_ui(ui, |ui| {
        for (id, name) in FAMILIES {
            if ui.selectable_label(id == now, name).clicked() {
                plan.set_manual_family(id);
            }
        }
    });
    r.response
        .on_hover_text("The vehicle type the list is planned for (the connected vehicle's when one is connected)");
}

fn tool(ui: &mut Ui, on: bool, text: &str, hint: &str) -> bool {
    let r = ui.add_enabled(on, egui::Button::new(text));
    r.on_hover_text(hint).on_disabled_hover_text(hint).clicked()
}

fn edit_buttons(ui: &mut Ui, plan: &mut Plan, k: MissionKind, vehicle_home: Option<Place>) {
    let t = theme::of(ui.ctx());
    if tool(ui, plan.doc(k).can_undo(), "↶ Undo", "Undo (Ctrl+Z)") {
        plan.undo(k);
    }
    if tool(ui, plan.doc(k).can_redo(), "↷ Redo", "Redo (Ctrl+Y)") {
        plan.redo(k);
    }
    let hint = format!("Remove every item from the {} (Undo brings it back)", noun(k));
    let size = vec2(62.0, ui.spacing().interact_size.y);
    room_for(ui, size.x);
    ui.add_enabled_ui(!plan.doc(k).rows().is_empty(), |ui| {
        let ask = Confirm {
            id: ui.scope_id().with(("clear", index(k))),
            label: "Clear",
            question: "Clear?",
            how: How::As("missionClear"),
            fill: t.danger_dim,
            border: t.danger,
            size,
        };
        if ask.ui(ui, &hint) {
            plan.clear(k);
        }
    });
    if k == MissionKind::Mission && edition() != Edition::Planner {
        let hint = "Set home to the vehicle's home position (or right-click the map: Set home here)";
        if tool(ui, vehicle_home.is_some(), "Use vehicle home", hint)
            && let Some((lat, lon, alt)) = vehicle_home
        {
            plan.set_home(lat, lon, Some(alt), None);
        }
    }
}

fn row_tools(ui: &mut Ui, plan: &mut Plan, k: MissionKind) {
    let n = plan.picked(k).len();
    if tool(ui, n >= 2, "Reverse", "Reverse the order of the selected rows") {
        plan.reverse_selected(k);
    }
    if tool(ui, n == 2, "Swap", "Swap the two selected rows") {
        plan.reverse_selected(k);
    }
    let mission = k == MissionKind::Mission;
    if mission {
        let hint = "Shortest path through the selected rows (a survey is one stop, flown from its best corner)";
        if tool(ui, plan.can_shorten(), "Shortest", hint) {
            plan.shortest_route();
        }
    }
    // Its place is kept, so the buttons after it don't move.
    let text = if n > 1 { format!("{n} selected") } else { String::new() };
    ui.add_sized(vec2(72.0, 18.0), egui::Label::new(egui::RichText::new(text).weak()));
    if mission {
        let locked = plan
            .rows()
            .iter()
            .any(|r| plan.selected().contains(&r.uid) && (!r.locks.is_empty() || r.runway.is_some()));
        if tool(ui, locked, "Unlock", "Unlock the selected rows") {
            let uids = plan.selected().clone();
            plan.clear_locks(&uids);
        }
    }
}

/// The next row of a wrapped toolbar, unless this has room for `width` more: a widget wraps by
/// itself, a nested [`Ui`] runs over the edge.
fn room_for(ui: &mut Ui, width: f32) {
    if width > ui.available_size_before_wrap().x && ui.cursor().left() > ui.max_rect().left() + 1.0 {
        ui.end_row();
    }
}

/// Items that go to the next row of a wrapped toolbar as one, by their width in the frame before.
fn together(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(name);
    let width = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
    room_for(ui, width);
    let r = ui.horizontal(add).response.rect;
    ui.data_mut(|d| d.insert_temp(id, r.width()));
}

/// What new points get.
fn defaults(ui: &mut Ui, k: MissionKind) {
    let u = units::of(ui.ctx());
    let number = |ui: &mut Ui, name: &str, key: &crate::settings::Key<f64>, q: Quantity, least: f64, hint: &str| {
        ui.label(name).on_hover_text(hint);
        let mut v = key.get();
        let before = v;
        units::Input::new(q)
            .width(52.0)
            .range(least, 100_000.0)
            .wheel(1.0, true)
            .ui(ui, name, &mut v)
            .on_hover_text(hint);
        if v != before {
            key.set(&v);
        }
        ui.weak(u.label(q));
    };
    match k {
        MissionKind::Mission => {
            let hint = "Acceptance radius given to new waypoints (Plane). 0 = use the autopilot's WP_RADIUS. Existing waypoints are not changed.";
            together(ui, "wp radius", |ui| {
                number(ui, "WP Radius", &plan::DEFAULT_WP_RADIUS, Quantity::Short, 0.0, hint)
            });
        }
        MissionKind::Fence => {
            let hint = "Radius of new fence circles. Existing circles are not changed.";
            return together(ui, "circle radius", |ui| {
                number(ui, "Circle radius", &plan::DEFAULT_FENCE_RADIUS, Quantity::Short, 1.0, hint)
            });
        }
        MissionKind::Rally => {}
    }
    let hint = if k == MissionKind::Mission {
        "Altitude given to new waypoints and commands. Existing ones are not changed."
    } else {
        "Altitude given to new rally points. Existing ones are not changed."
    };
    together(ui, "default alt", |ui| {
        number(ui, "Default Alt", &plan::DEFAULT_ALT, Quantity::Alt, -1000.0, hint);
        let now = plan::DEFAULT_FRAME.get();
        let name = FRAMES.iter().find(|f| f.0 == now).map_or("", |f| f.2);
        let r = egui::ComboBox::from_id_salt("default frame")
            .selected_text(name)
            .width(110.0)
            .show_ui(ui, |ui| {
                for (id, _, name) in FRAMES {
                    if ui.selectable_label(id == now, name).clicked() {
                        plan::DEFAULT_FRAME.set(&id);
                    }
                }
            });
        r.response.on_hover_text("Altitude frame for new points");
    });
}

/// "2 inclusion polygons, return point", and how many polygons the vehicle would reject.
fn fence_summary(plan: &Plan) -> (String, usize) {
    let mut polygons: BTreeMap<u32, (bool, usize)> = BTreeMap::new();
    let (mut circles, mut home) = ([0; 2], false);
    for r in plan.doc(MissionKind::Fence).rows() {
        let inclusion = plan::is_inclusion(r.item.command);
        if plan::is_circle(r.item.command) {
            *if inclusion { &mut circles[0] } else { &mut circles[1] } += 1;
        } else if let Some(p) = r.poly {
            polygons.entry(p).or_insert((inclusion, 0)).1 += 1;
        } else {
            home |= r.item.command == plan::cmd::RETURN;
        }
    }
    let of = |inclusion: bool| polygons.values().filter(|p| p.0 == inclusion).count();
    let parts = [
        (of(true), "inclusion polygon"),
        (of(false), "exclusion polygon"),
        (circles[0], "inclusion circle"),
        (circles[1], "exclusion circle"),
    ];
    let mut text: Vec<String> = parts.iter().filter(|p| p.0 > 0).map(|(n, one)| plural(*n, one, &format!("{one}s"))).collect();
    if home {
        text.push("return point".into());
    }
    let bad = polygons.values().filter(|p| p.1 < 3).count();
    (if text.is_empty() { "empty".into() } else { text.join(", ") }, bad)
}

/// The line under the table.
fn summary_line(ui: &mut Ui, plan: &Plan, k: MissionKind, a: &Analysis) {
    let t = theme::of(ui.ctx());
    ui.painter().hline(ui.max_rect().x_range(), ui.max_rect().top(), Stroke::new(1.0, t.row_line));
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.style_mut().override_font_id = Some(egui::FontId::proportional(12.0));
        let bold = |ui: &mut Ui, text: String| ui.label(egui::RichText::new(text).font(theme::semibold(12.0)));
        let n = plan.doc(k).rows().len();
        match k {
            MissionKind::Mission => {
                ui.weak(plural(n, "item", "items"));
                ui.add_space(8.0);
                let own;
                let legs = if a.is_of(plan) {
                    &a.legs
                } else {
                    own = plan.legs();
                    &own
                };
                ui.weak("Distance");
                let total = legs.iter().flatten().fold(0.0, |sum, l| sum + l.dist);
                bold(ui, survey_ui::format_total(total, &units::of(ui.ctx())));
            }
            MissionKind::Fence => {
                let (text, bad) = fence_summary(plan);
                let hint = "The vehicle only uses the fence when it is enabled (ArduPilot: FENCE_ENABLE, and FENCE_TYPE including polygon / circle; FENCE_ACTION sets what happens on a breach).";
                ui.weak("Fence").on_hover_text(hint);
                bold(ui, text).on_hover_text(hint);
                if bad > 0 {
                    ui.add_space(8.0);
                    let text = plural(bad, "polygon has fewer than 3 corners", "polygons have fewer than 3 corners");
                    ui.colored_label(t.warn, text);
                }
            }
            MissionKind::Rally => {
                ui.weak(plural(n, "rally point", "rally points"));
            }
        }
        ui.add_space(8.0);
        ui.weak("Planned for");
        bold(ui, FAMILIES.iter().find(|f| f.0 == plan.family).map_or("Plane / QuadPlane", |f| f.1).into());
        if let Some(p) = &plan.path {
            ui.add_space(8.0);
            ui.weak(name_of(p)).on_hover_text(crate::platform::shown(p));
        }
        if plan.doc(k).dirty {
            ui.add_space(8.0);
            ui.colored_label(t.warn, "Unsaved changes");
        }
    });
}

/// A field is typed in or a window is open over the app: its keys are its own.
fn keys_taken(ctx: &egui::Context) -> bool {
    ctx.egui_wants_keyboard_input() || ctx.memory(|m| m.top_modal_layer().is_some())
}

/// Undo, redo, delete, select all: wherever the pointer is, unless a field is typed in. In Overlay
/// and GCS they would act on a list that isn't shown; Survey and RWY edit the mission through its
/// surveys and runways.
pub fn shortcuts(ctx: &egui::Context, plan: &mut Plan) {
    if keys_taken(ctx) || matches!(plan.mode(), Mode::Overlay | Mode::Gcs) {
        return;
    }
    let survey = matches!(plan.mode(), Mode::Survey | Mode::Runway);
    let k = if survey { MissionKind::Mission } else { plan.active() };
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
    if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
        plan.redo(k);
    }
    if pressed(Modifiers::COMMAND, Key::Z) {
        plan.undo(k);
    }
    if survey {
        return;
    }
    if pressed(Modifiers::COMMAND, Key::A) {
        plan.select_all(k);
    }
    if pressed(Modifiers::NONE, Key::Delete) {
        plan.delete_selected();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_in_words() {
        let mut p = Plan::default();
        assert_eq!(fence_summary(&p), ("empty".into(), 0));
        for inclusion in [true, true, false] {
            let rows = p.new_polygon_rows(&[[41.0, -87.0], [41.1, -87.0], [41.0, -87.1]], inclusion);
            p.append(MissionKind::Fence, rows);
        }
        p.add_circle(41.0, -87.0, false);
        p.set_return_point(41.0, -87.0);
        let poly = p.new_polygon();
        p.add_vertex(41.0, -87.0, poly, true, None, None);
        let text = "3 inclusion polygons, 1 exclusion polygon, 1 exclusion circle, return point";
        assert_eq!(fence_summary(&p), (text.into(), 1));
    }

    #[test]
    fn the_family_is_the_vehicles() {
        let t = |sysid, firmware| Target { sysid, armed: false, firmware };
        assert_eq!(t(Some(1), Firmware::ArduCopter).family(), catalog::COPTER);
        assert_eq!(t(None, Firmware::ArduCopter).family(), plan::FAMILY.get());
    }

    /// The whole panel, as used with the mouse and no vehicle.
    #[test]
    fn the_tabs_and_buttons_work() {
        use crate::heights::FakeHeights;
        use crate::mission::overlay_ui::tests::Hand;
        let c = Commands {
            hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let target = Target {
            sysid: None,
            armed: false,
            firmware: Firmware::Unknown,
        };
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(180.0), None);
        for i in 1..=3 {
            plan.add_waypoint(41.0 + 0.01 * f64::from(i), -87.0, true);
        }
        plan.set_mode(Mode::Mission);
        let (mut panel, mut a) = (MissionPanel::default(), None);
        let mut draw = |ui: &mut Ui, plan: &mut Plan| {
            let a = a.get_or_insert_with(|| Analysis::new(Arc::new(FakeHeights), &crate::mission::waker(ui.ctx())));
            a.update(
                plan,
                None,
                crate::mission::analysis::Rally::Plan,
                &crate::mission::lengths(ui.ctx()),
                &crate::mission::waker(ui.ctx()),
            );
            panel.ui(ui, (Screen::Mission, ""), plan, &c, None, target, a, None);
        };
        let mut h = Hand::new(plan);
        h.idle(&mut draw);
        assert!(h.shows("3 items") && h.shows("3.34 km") && !h.shows("-0"));
        for (tab, mode, shows) in [
            ("Rally", Mode::Rally, "0 rally points"),
            ("Overlay", Mode::Overlay, "No overlays."),
            ("Survey", Mode::Survey, "No surveys."),
            ("RWY", Mode::Runway, "No runways."),
            ("GCS", Mode::Gcs, "Add on map"),
            ("Fence", Mode::Fence, "empty"),
            ("Command", Mode::Mission, "3 items"),
        ] {
            h.click(tab, &mut draw);
            assert_eq!(h.plan.mode(), mode);
            assert!(h.shows(shows), "{tab}");
        }
        let lats = |p: &Plan| p.rows().iter().map(|r| (r.item.x * 100.0).round() as i32).collect::<Vec<_>>();
        h.plan.select_all(MissionKind::Mission);
        h.idle(&mut draw);
        assert!(h.shows("3 selected"));
        h.click("Reverse", &mut draw);
        assert_eq!(lats(&h.plan), [4103, 4102, 4101]);
        h.click("↶ Undo", &mut draw);
        assert_eq!(lats(&h.plan), [4101, 4102, 4103]);
        // Asks first.
        h.click("Clear", &mut draw);
        assert_eq!(h.plan.rows().len(), 3);
        h.click("Clear?", &mut draw);
        assert!(h.plan.rows().is_empty() && h.shows("0 items"));
        // Nothing to write to: the button is off.
        h.click("⇧ Write", &mut draw);
        assert!(!panel.is_busy());
    }

    /// What a vehicle that appears has goes into an empty plan, never over one being worked on.
    /// Exporting a list, or all for Mission Planner, saves it: those files can be opened again.
    #[test]
    fn what_was_exported_is_saved() {
        let c = Commands {
            hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let dirty = |plan: &Plan| KINDS.map(|k| plan.doc(k).dirty);
        let done = |what, change_since: bool| {
            let mut plan = Plan::default();
            plan.add_waypoint(41.01, -87.0, true);
            plan.add_circle(41.0, -87.0, false);
            assert_eq!(dirty(&plan), [true, true, false]);
            let at = plan.revisions();
            if change_since {
                plan.add_waypoint(41.02, -87.0, true);
            }
            MissionPanel::default().take(Done::Saved(what, "a.waypoints".into(), at, Ok(Vec::new())), &mut plan, &c, None);
            assert_eq!(plan.path.is_some(), what == Save::Plan, "the plan's own file");
            dirty(&plan)
        };
        assert_eq!(done(Save::List(MissionKind::Mission), false), [false, true, false]);
        assert_eq!(done(Save::List(MissionKind::Fence), false), [true, false, false]);
        assert_eq!(done(Save::Set, false), [false; 3]);
        assert_eq!(done(Save::Set, true), [true, false, false], "changed since");
        assert_eq!(done(Save::Plan, false), [false; 3]);
        assert_eq!(done(Save::Qgc, false), [true, true, false]);
        assert_eq!(done(Save::Kml, false), [true, true, false]);
    }

    /// PX4's mission has no home, and ArduPilot's is 0, 0 before it has a position.
    #[test]
    fn a_vehicles_mission_is_shown_with_a_home() {
        let (own, reported, plans) = ((41.0, -87.0, 180.0), (42.0, -88.0, 200.0), (43.0, -89.0, 300.0));
        let mission = |home: Option<Place>, items| {
            let mut p = Plan::default();
            (0..items).for_each(|_| _ = p.add_waypoint(41.01, -87.0, true));
            Mission {
                home: home.map(|(lat, lon, alt)| mcs_mission::MissionItem::home(lat, lon, alt)),
                ..p.to_mission(MissionKind::Mission)
            }
        };
        let of = |m: &Mission, r| shown_home(Some(m), r, Some(plans));
        assert_eq!(of(&mission(Some(own), 1), Some(reported)), (Some(own), false));
        assert_eq!(of(&mission(None, 1), Some(reported)), (Some(reported), false));
        assert_eq!(of(&mission(Some((0.0, 0.0, 0.0)), 1), Some(reported)), (Some(reported), false));
        assert_eq!(of(&mission(None, 1), None), (Some(plans), true));
        assert_eq!(of(&mission(None, 0), None), (None, false));
        // Not the vehicle's that was shown before.
        let mut shown = Plan::default();
        shown.replace(MissionKind::Mission, mission(Some(own), 1));
        shown.replace(MissionKind::Mission, mission(None, 1));
        shown.show_home(Some(reported));
        assert_eq!(shown.alt_msl(&shown.rows()[0].item, |_, _| None), Some(200.0 + shown.rows()[0].item.z));
        shown.show_home(None);
        assert!(shown.home().is_none());
    }

    /// "Read the mission" of a logic function: a plan the vehicle holds stays as it is.
    #[test]
    fn a_logic_functions_read_and_write_are_as_the_panels() {
        let c = Commands {
            hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let k = MissionKind::Mission;
        let passed = |mission: &Mission, read, for_plan| Passed {
            sysid: 1,
            mission: mission.clone(),
            read,
            for_plan,
        };
        let mut panel = MissionPanel::default();
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(180.0), None);
        plan.add_waypoint(41.01, -87.0, true);
        plan.set_lock(&[plan.uid(0)].into(), mcs_mission::missionfile::LockAttr::Pos, true);
        let list = plan.to_mission(k);
        panel.take_passed(passed(&list, true, true), &mut plan, &c, None);
        assert!(!plan.rows()[0].locks.is_empty() && !plan.doc(k).dirty, "the same: kept, and saved");

        let mut other = list.clone();
        other.items[0].z += 10.0;
        other.home = Some(mcs_mission::MissionItem::home(0.0, 0.0, 0.0));
        panel.take_passed(passed(&other, true, false), &mut plan, &c, None);
        assert!(!plan.rows()[0].locks.is_empty() && panel.on_vehicle(1, k) == Some(&other), "a plugin's");
        panel.take_passed(passed(&other, true, true), &mut plan, &c, None);
        assert_eq!((plan.rows()[0].item.z, plan.home().map(|h| h.z)), (other.items[0].z, Some(180.0)));

        plan.add_waypoint(41.02, -87.0, true);
        let sent = plan.to_mission(k);
        plan.add_waypoint(41.03, -87.0, true);
        panel.take_passed(passed(&sent, false, true), &mut plan, &c, None);
        assert!(plan.doc(k).dirty, "changed since it was sent");
        panel.take_passed(passed(&plan.to_mission(k), false, true), &mut plan, &c, None);
        assert!(!plan.doc(k).dirty);
    }

    #[test]
    fn a_vehicles_list_never_replaces_the_users() {
        let c = Commands {
            hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let mut theirs = Plan::default();
        theirs.set_home(41.0, -87.0, Some(180.0), None);
        theirs.add_waypoint(41.01, -87.0, true);
        let k = MissionKind::Mission;
        let list = theirs.to_mission(k);
        let from = |unasked| Whose {
            link: 0,
            sysid: 1,
            kind: k,
            unasked,
        };
        let mut panel = MissionPanel::default();
        let mut plan = Plan::default();
        panel.take_read(from(true), Ok(list.clone()), &mut plan, &c, None);
        assert_eq!((plan.rows().len(), plan.is_dirty()), (1, false));
        assert!(panel.on_vehicle(1, k).is_some() && panel.on_vehicle(1, MissionKind::Fence).is_none());

        let mut own = Plan::default();
        own.add_waypoint(42.0, -88.0, true);
        own.add_waypoint(42.1, -88.0, true);
        panel.take_read(from(true), Ok(list.clone()), &mut own, &c, None);
        assert_eq!((own.rows().len(), own.is_dirty()), (2, true));
        // Asked for: it replaces it, and Undo brings the user's back.
        panel.take_read(from(false), Ok(list.clone()), &mut own, &c, None);
        assert_eq!(own.rows().len(), 1);
        own.undo(k);
        assert_eq!(own.rows().len(), 2);

        // The same list: the plan keeps its selection, and counts as saved.
        let uid = theirs.uid(0);
        theirs.select_only(k, uid);
        panel.messages.clear();
        panel.take_read(from(false), Ok(list.clone()), &mut theirs, &c, None);
        assert!(theirs.selected().contains(&uid) && !theirs.doc(k).dirty);
        assert!(matches!(&panel.messages[..], [Message::Fine(t)] if t.contains("identical") && t.contains("Home matches")));

        // A vehicle without a position: the plan's home stays.
        let mut nowhere = list;
        nowhere.home = Some(mcs_mission::MissionItem::home(0.0, 0.0, 0.0));
        nowhere.items[0].z += 10.0;
        panel.take_read(from(false), Ok(nowhere), &mut theirs, &c, None);
        assert_eq!(theirs.home().map(place), Some((41.0, -87.0, 180.0)));
    }
}
