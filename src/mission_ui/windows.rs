//! The File menu's work, and the windows it asks in: opening and importing, unsaved changes, and
//! which lists to read or write.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::path::{Path, PathBuf};

use eframe::egui::{self, ComboBox, Grid, RichText, Ui, vec2};
use mcs_mission::MissionKind;
use mcs_mission::kml::Shape;
use mcs_mission::newer::Unknown;

use super::{Done, Message, MissionPanel, SHAPE_FILES, Target, capital, count, english, name_of, open_dialog, start_asking};
use crate::actions::Commands;
use crate::confirm::{Confirm, How};
use crate::mission::files::{self, Contents, Save};
use crate::plan::{KINDS, Parts, Plan, SaveAsks, ShapeAs, Take};
use crate::platform::{self, Ask, DESKTOP, FileDialog};
use crate::theme;
use mcs_ui::bidi::unmarked;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileAct {
    New,
    Open,
    Save,
    SaveAs,
    Import,
    /// The same, for a file with shapes.
    ImportShapes,
    Export(Save),
    Read,
    Write,
}

/// A file read, waiting for what becomes of its parts.
pub(super) struct Importing {
    path: PathBuf,
    contents: Contents,
    parts: Parts,
    shapes: [ShapeAs; 3],
}

impl Importing {
    pub fn new(path: PathBuf, contents: Contents) -> Self {
        // Nothing of the mission is lost unless asked for.
        let add = |n: usize| if n > 0 { Take::Add } else { Take::Leave };
        let parts = match &contents {
            Contents::Parts { file, .. } => Parts {
                lists: files::counts(file).map(add),
                elements: add(files::elements(file)),
            },
            Contents::Shapes(_) => Parts::default(),
        };
        Self {
            path,
            contents,
            parts,
            shapes: [ShapeAs::Overlay; 3],
        }
    }
}

/// Which lists to read or write.
pub(super) struct Moving {
    write: bool,
    lists: [bool; 3],
}

/// Asked in a window.
pub(super) enum Question {
    /// Leave the unsaved changes for this?
    Leave(FileAct),
    /// The same, for a file MCS was started with.
    LeaveFor(PathBuf),
    /// Save over the mission's file? `other`: under another name instead.
    Over {
        path: PathBuf,
        why: SaveAsks,
        other: bool,
    },
    Import(Box<Importing>),
    Move(Moving),
    /// Nothing asked: the file opened, by its name, has parts this MCS doesn't know.
    Newer(String, Unknown),
}

const TAKES: [(Take, Msg); 3] = [
    (Take::Add, msg!("import: put with what the mission has" => "Add")),
    (Take::Replace, msg!("Replace")),
    (Take::Leave, msg!("Leave out")),
];
const SHAPES: [(ShapeAs, Msg); 5] = [
    (ShapeAs::Inclusion, msg!("Inclusion zones")),
    (ShapeAs::Exclusion, msg!("Exclusion zones")),
    (ShapeAs::Survey, msg!("import: make a survey of each shape" => "Surveys")),
    (ShapeAs::Overlay, msg!("plan mode tab: map overlays" => "Overlay")),
    (ShapeAs::Leave, msg!("Leave out")),
];

impl MissionPanel {
    pub fn act(&mut self, what: FileAct, plan: &mut Plan, target: Target, ctx: &egui::Context) {
        let leaves = matches!(what, FileAct::New | FileAct::Open);
        if leaves && plan.is_unsaved() && !plan.is_empty() {
            self.question = Some(Question::Leave(what));
            return;
        }
        // Not a file opened in part, which Save never writes over, nor in a page, which only downloads.
        if what == FileAct::Save
            && DESKTOP
            && !plan.partial
            && self.file.is_none()
            && let Some((path, why)) = plan.path.clone().zip(plan.save_asks())
        {
            self.question = Some(Question::Over { path, why, other: false });
            return;
        }
        self.act_now(what, plan, target, ctx);
    }

    /// The file MCS was started with (a double click on it, the command line), which replaces the
    /// mission kept from the last run. `ask`: somebody is there to answer.
    pub fn open_given(&mut self, path: PathBuf, plan: &Plan, ask: bool, ctx: &egui::Context) {
        if ask && plan.is_unsaved() && !plan.is_empty() {
            self.question = Some(Question::LeaveFor(path));
        } else {
            self.open_path(path, ctx);
        }
    }

    fn act_now(&mut self, what: FileAct, plan: &mut Plan, target: Target, ctx: &egui::Context) {
        if self.file.is_some() && !matches!(what, FileAct::New | FileAct::Read | FileAct::Write) {
            return;
        }
        match what {
            FileAct::New => plan.start_new(),
            FileAct::Open => {
                let dialog = FileDialog::new()
                    .set_title(unmarked(tr!("Open mission")))
                    .add_filter(unmarked(tr!("MCS mission")), &["mission"])
                    .open();
                self.pick(dialog, "Open", ctx, |p| {
                    let r = files::read_mission(&p);
                    Done::Opened(p, r.map(Box::new))
                });
            }
            FileAct::Import | FileAct::ImportShapes => {
                let dialog = if what == FileAct::Import {
                    open_dialog()
                } else {
                    let d = FileDialog::new().set_title(unmarked(tr!("Overlay from a file")));
                    d.add_filter(unmarked(tr!("Areas and lines (KML, GPX, GeoJSON, shapefile)")), &SHAPE_FILES)
                        .open()
                };
                self.pick(dialog, "Import", ctx, |p| {
                    let r = files::read_parts(&p);
                    Done::Parts(p, r)
                });
            }
            FileAct::Save => self.save(Save::Plan, plan, target, false, ctx),
            FileAct::SaveAs => self.save(Save::Plan, plan, target, true, ctx),
            FileAct::Export(s) => self.save(s, plan, target, true, ctx),
            FileAct::Read | FileAct::Write => {
                let write = what == FileAct::Write;
                // An empty list is never written unless ticked: it clears the vehicle's.
                let on = |k| !write || (plan.doc(k).dirty && !plan.doc(k).rows().is_empty());
                self.question = Some(Question::Move(Moving { write, lists: KINDS.map(on) }));
            }
        }
    }

    fn pick(&mut self, dialog: Ask, name: &'static str, ctx: &egui::Context, read: impl FnOnce(PathBuf) -> Done + Send + 'static) {
        let job = start_asking(dialog, name, ctx, |picked, _| picked.map_or(Done::Canceled, read));
        self.begin(job, false);
    }

    /// The window open, if one is.
    pub fn ask(&mut self, ctx: &egui::Context, plan: &mut Plan, c: &Commands, target: Target) {
        let Some(mut q) = self.question.take() else { return };
        let r = egui::Modal::new(egui::Id::unique("mission question")).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            let form = |ui: &mut Ui| match &mut q {
                Question::Leave(_) | Question::LeaveFor(_) => leave(ui, plan),
                Question::Over { path, why, other } => over(ui, path, *why, other),
                Question::Import(i) => importing(ui, plan, i),
                Question::Move(m) => moving(ui, plan, target, m, self.transfer.is_some()),
                Question::Newer(name, unknown) => newer(ui, name, unknown),
            };
            egui::Frame::new().inner_margin(8.0).show(ui, form).inner
        });
        match r.inner {
            // A warning stays until its button is pressed: a click beside it may have been for the map.
            None if !r.should_close() || matches!(q, Question::Newer(..)) => self.question = Some(q),
            None | Some(false) => {}
            Some(true) => match q {
                Question::Newer(..) => {}
                Question::Leave(what) => self.act_now(what, plan, target, ctx),
                Question::LeaveFor(path) => self.open_path(path, ctx),
                Question::Over { other, .. } => self.act_now(if other { FileAct::SaveAs } else { FileAct::Save }, plan, target, ctx),
                Question::Import(i) => self.import(*i, plan, c),
                Question::Move(m) => {
                    let lists = KINDS.into_iter().zip(m.lists).filter(|l| l.1).map(|l| l.0);
                    if let Some(id) = target.sysid {
                        self.queue = lists.map(|k| (id, k, m.write)).collect();
                    }
                }
            },
        }
        ctx.request_repaint();
    }

    pub(super) fn import(&mut self, i: Importing, plan: &mut Plan, c: &Commands) {
        let name = name_of(&i.path);
        let (english, what, warnings) = match i.contents {
            Contents::Parts { file, warnings, unknown } => {
                // The window said it before Import was pressed.
                if let Some(w) = unknown.warning() {
                    c.inbox.say(4, format!("{name}: {w}"));
                }
                let n = files::counts(&file);
                let parts = KINDS.into_iter().zip(n).zip(i.parts.lists).filter(|(_, t)| *t != Take::Leave);
                let one = |((k, n), _)| {
                    let count = count(k, n);
                    let shown = match k {
                        MissionKind::Mission => tr!("commands ({count})", count),
                        MissionKind::Fence => tr!("fence ({count})", count),
                        MissionKind::Rally => tr!("rally points ({count})", count),
                    };
                    (format!("{} ({})", english::noun(k), english::count(k, n)), shown)
                };
                let (mut english, mut what): (Vec<String>, Vec<String>) = parts.map(one).unzip();
                if i.parts.elements != Take::Leave {
                    english.push("elements".into());
                    what.push(tr!("runways, ground stations and overlays, in a sentence" => "elements").into());
                }
                plan.import(*file, i.parts, &name);
                (english.join(", "), what.join(", "), warnings)
            }
            Contents::Shapes(shapes) => {
                let stem = i.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let made = plan.import_shapes(shapes, i.shapes, &stem, &i.path.to_string_lossy());
                (files::taken_in_english(&made), files::taken(&made), Vec::new())
            }
        };
        c.inbox.say(6, format!("Imported {name}: {english}"));
        self.with_losses(c, tr!("Imported {path}: {what}", path = name, what), &warnings);
    }

    /// The next of the lists to read or write, once the one before is done.
    pub fn go_on(&mut self, plan: &Plan, c: &Commands, target: Target, ctx: &egui::Context) {
        if self.transfer.is_some() || self.queue.is_empty() {
            return;
        }
        let (id, k, write) = self.queue.remove(0);
        if target.sysid != Some(id) {
            self.queue.clear();
            self.messages
                .push(Message::Problem(tr!("The vehicle changed: the rest was not read or written").into()));
        } else if write {
            self.write(plan, c, id, k, false, ctx);
        } else {
            self.read(c, id, k, ctx);
        }
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::bold(15.0)));
}

/// Cancel and what goes on. Some(false): canceled.
fn buttons(ui: &mut Ui, go: impl FnOnce(&mut Ui) -> bool) -> Option<bool> {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let go = go(ui);
            let cancel = ui.add(egui::Button::new(tr!("Cancel")).min_size(vec2(90.0, 0.0))).clicked();
            go.then_some(true).or(cancel.then_some(false))
        })
        .inner
    })
    .inner
}

fn green(ui: &mut Ui, text: &str, on: bool) -> bool {
    let t = theme::of(ui.ctx());
    ui.add_enabled(on, theme::colored(text, t.accent_dim, t.accent).min_size(vec2(90.0, 0.0)))
        .clicked()
}

fn leave(ui: &mut Ui, plan: &Plan) -> Option<bool> {
    title(ui, tr!("Unsaved changes"));
    ui.label(match plan.path.as_deref().map(name_of) {
        Some(name) => tr!("{name} has unsaved changes.", name),
        None => tr!("This mission has unsaved changes.").into(),
    });
    buttons(ui, |ui| {
        let t = theme::of(ui.ctx());
        ui.add(theme::colored(tr!("Discard changes"), t.danger_dim, t.danger)).clicked()
    })
}

fn over(ui: &mut Ui, path: &Path, why: SaveAsks, other: &mut bool) -> Option<bool> {
    title(ui, &tr!("Save over {name}?", name = name_of(path)));
    ui.label(match why {
        SaveAsks::Restored => tr!("MCS opened this file again from the last time it ran. Saving replaces what is in it."),
        SaveAsks::Replaced => {
            tr!("The mission was cleared or read from a vehicle since this file was opened. Saving replaces what is in the file.")
        }
    });
    ui.weak(platform::shown(path));
    buttons(ui, |ui| {
        let save = green(ui, tr!("Save"), true);
        *other = ui.add(egui::Button::new(tr!("Save as…")).min_size(vec2(90.0, 0.0))).clicked();
        save || *other
    })
}

/// What was left out of a file as it was read.
fn left_out(ui: &mut Ui, name: &str, u: &Unknown) {
    let t = theme::of(ui.ctx());
    ui.label(
        RichText::new(tr!("⚠ Not all of this mission could be read"))
            .font(theme::bold(18.0))
            .color(t.warn),
    );
    ui.label(match &u.by {
        Some(by) => tr!("{name} was written by {by}. It has parts this version of MCS doesn't know:", name, by),
        None => tr!("{name} has parts this version of MCS doesn't know:", name),
    });
    let parts = [
        (
            u.surveys,
            tr!("{n} survey: its waypoints are kept, as plain ones" | "{n} surveys: their waypoints are kept, as plain ones" % u.surveys),
        ),
        (
            u.runways,
            tr!("{n} runway: waypoints held on it are held no longer" | "{n} runways: waypoints held on them are held no longer" % u.runways),
        ),
        (u.locks, tr!("{n} lock" | "{n} locks" % u.locks)),
        (
            usize::from(u.line_of_sight),
            tr!("Antenna LOS: nothing shows as clear until you choose a criterion (select Home or a ground station in Elements)").into(),
        ),
        (u.shapes, tr!("{n} overlay shape" | "{n} overlay shapes" % u.shapes)),
        (u.fields.len(), tr!("{n} other setting" | "{n} other settings" % u.fields.len())),
    ];
    for (_, text) in parts.into_iter().filter(|p| p.0 > 0) {
        ui.label(format!("•  {text}"));
    }
    ui.add_space(4.0);
    ui.label(RichText::new(tr!("Check the mission before you fly it.")).strong());
}

/// The same for a file opened, with what it means for Save.
fn newer(ui: &mut Ui, name: &str, u: &Unknown) -> Option<bool> {
    left_out(ui, name, u);
    ui.label(tr!(
        "Save makes a copy without these parts, under another name. The file itself stays as it is. To use all of it, update MCS and open it again."
    ));
    ui.add_space(6.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        green(ui, tr!("button: a message was read" => "OK"), true).then_some(true)
    })
    .inner
}

fn choose<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: &mut T, all: &[(T, Msg)]) {
    let text = all.iter().find(|a| a.0 == *now).map_or("", |a| a.1.tr());
    ComboBox::from_id_salt(id).width(130.0).selected_text(text).show_ui(ui, |ui| {
        for (v, name) in all {
            ui.selectable_value(now, *v, name.tr());
        }
    });
}

fn importing(ui: &mut Ui, plan: &Plan, i: &mut Importing) -> Option<bool> {
    title(ui, tr!("Import into the mission"));
    ui.weak(format!("{} · {}", name_of(&i.path), files::format_name(&i.path)));
    if let Contents::Parts { unknown, .. } = &i.contents
        && !unknown.is_empty()
    {
        ui.add_space(4.0);
        left_out(ui, &name_of(&i.path), unknown);
    }
    ui.add_space(4.0);
    let mut some = false;
    Grid::new("import").num_columns(3).spacing(vec2(14.0, 8.0)).show(ui, |ui| match &i.contents {
        Contents::Parts { file, .. } => {
            let mine = KINDS.map(|k| plan.doc(k).rows().len());
            for (((k, n), have), take) in KINDS.into_iter().zip(files::counts(file)).zip(mine).zip(&mut i.parts.lists) {
                if n == 0 {
                    continue;
                }
                ui.label(capital(k));
                ui.weak(tr!("{count} in the file · {have} in the mission", count = count(k, n), have));
                let mut takes = TAKES;
                if k == MissionKind::Mission {
                    takes[0].1 = msg!("Add at the end");
                }
                choose(ui, english::capital(k), take, &takes);
                some |= *take != Take::Leave;
                ui.end_row();
            }
            let n = files::elements(file);
            if n > 0 {
                let have = plan.runways().len() + plan.gcs().points.len() + plan.overlays().len();
                ui.label(tr!("Runways, ground\nstations, overlays"));
                ui.weak(tr!("{count} in the file · {have} in the mission", count = n, have));
                choose(ui, "elements", &mut i.parts.elements, &TAKES);
                some |= i.parts.elements != Take::Leave;
                ui.end_row();
            }
        }
        Contents::Shapes(shapes) => {
            let kind = |s: &Shape| match s {
                Shape::Polygon { .. } => 0,
                Shape::Line { .. } => 1,
                Shape::Point { .. } => 2,
            };
            for (of, how) in i.shapes.iter_mut().enumerate() {
                let names: Vec<&str> = shapes.iter().filter(|s| kind(s) == of).map(files::shape_name).collect();
                let n = names.len();
                if n == 0 {
                    continue;
                }
                ui.label(match of {
                    0 => tr!("{n} polygon" | "{n} polygons" % n),
                    1 => tr!("{n} line" | "{n} lines" % n),
                    _ => tr!("{n} point" | "{n} points" % n),
                });
                let mut text = names.iter().filter(|n| !n.is_empty()).take(4).copied().collect::<Vec<_>>().join(", ");
                if names.len() > 4 {
                    text += "…";
                }
                ui.add_sized(vec2(170.0, 18.0), egui::Label::new(RichText::new(text).weak()).truncate());
                choose(
                    ui,
                    &format!("shapes {of}"),
                    how,
                    match of {
                        0 => &SHAPES[..],
                        1 => &SHAPES[2..],
                        _ => &SHAPES[3..],
                    },
                );
                some |= *how != ShapeAs::Leave;
                ui.end_row();
            }
        }
    });
    buttons(ui, |ui| green(ui, tr!("Import"), some))
}

fn moving(ui: &mut Ui, plan: &Plan, target: Target, m: &mut Moving, busy: bool) -> Option<bool> {
    title(ui, if m.write { tr!("Write to vehicle") } else { tr!("Read from vehicle") });
    ui.weak(if m.write {
        tr!("Replaces what is on the vehicle.")
    } else {
        tr!("Replaces these lists of the mission (Undo brings them back).")
    });
    ui.add_space(4.0);
    Grid::new("lists").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
        for (k, on) in KINDS.into_iter().zip(&mut m.lists) {
            ui.checkbox(on, capital(k));
            let n = plan.doc(k).rows().len();
            ui.weak(match (n, m.write) {
                (0, true) => tr!("None in the mission: writing clears the vehicle's").into(),
                (0, false) => tr!("None in the mission").into(),
                (_, true) if plan.doc(k).dirty => tr!("{count}, changed", count = count(k, n)),
                (_, true) => count(k, n),
                (_, false) => tr!("Replaces the {count} in the mission", count = count(k, n)),
            });
            ui.end_row();
        }
    });
    let watches = m.write && mcs_vehicle::page_link::only_watches();
    let can = m.lists.iter().any(|l| *l) && target.sysid.is_some() && !busy && !watches;
    if target.sysid.is_none() {
        ui.weak(tr!("No vehicle connected"));
    }
    buttons(ui, |ui| {
        if !(m.write && target.armed) {
            return green(
                ui,
                if m.write {
                    tr!("button: write to the vehicle" => "Write")
                } else {
                    tr!("button: read from the vehicle" => "Read")
                },
                can,
            );
        }
        let t = theme::of(ui.ctx());
        ui.add_enabled_ui(can, |ui| {
            let ask = Confirm {
                id: ui.scope_id().with("write lists"),
                label: tr!("button: write to the vehicle" => "Write"),
                question: tr!("ARMED: write?"),
                how: How::As("missionWriteArmed"),
                fill: t.accent_dim,
                border: t.accent,
                size: vec2(118.0, ui.spacing().interact_size.y),
            };
            ask.ui(ui, tr!("Write the ticked lists to the vehicle"))
        })
        .inner
    })
}

/// Started with a file of another kind: its lists as they are, without a question.
pub(super) fn all_of(path: &Path, contents: Contents) -> Importing {
    let mut i = Importing::new(path.to_path_buf(), contents);
    for t in i.parts.lists.iter_mut().chain([&mut i.parts.elements]).filter(|t| **t == Take::Add) {
        *t = Take::Replace;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::overlay_ui::tests::Hand;
    use std::sync::Arc;

    fn commands() -> Commands {
        Commands {
            hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        }
    }

    const NONE: Target = Target {
        sysid: None,
        armed: false,
        firmware: mcs_vehicle::modes::Firmware::Unknown,
    };

    fn vehicle(armed: bool) -> Target {
        Target { sysid: Some(1), armed, ..NONE }
    }

    #[test]
    fn unsaved_changes_are_asked_about_first() {
        let c = commands();
        let mut panel = MissionPanel::default();
        let mut plan = Plan::default();
        plan.add_waypoint(41.0, -87.0, true);
        let mut h = Hand::new(plan);
        let ctx = egui::Context::default();
        for (button, left) in [("Cancel", 1), ("Discard changes", 0)] {
            panel.act(FileAct::New, &mut h.plan, NONE, &ctx);
            assert_eq!(h.plan.rows().len(), 1, "asks first");
            let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
            h.idle(draw);
            h.click(button, draw);
            assert_eq!(h.plan.rows().len(), left, "{button}");
            assert!(panel.question.is_none());
        }
        // One step brings it back.
        h.plan.undo();
        assert_eq!(h.plan.rows().len(), 1);
    }

    #[test]
    fn save_asks_once_before_it_writes_over_a_file_of_the_last_run_and_keeps_what_was_in_it() {
        let c = commands();
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("mcs-over-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (path, versions) = (dir.join("field.mission"), dir.join("versions"));
        let old = mcs_mission::missionfile::write(&Plan::default().file(), "MCS").unwrap();
        std::fs::write(&path, &old).unwrap();
        let mut panel = MissionPanel {
            versions: Some(versions.clone()),
            ..Default::default()
        };
        let mut h = Hand::new(Plan::default());
        h.plan.restore(Plan::default().file(), Some(path.clone()), false);
        h.plan.add_waypoint(41.0, -87.0, true);
        for (button, saves) in [("Cancel", false), ("Save", true)] {
            panel.act(FileAct::Save, &mut h.plan, NONE, &ctx);
            assert!(panel.file.is_none(), "asks first");
            let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
            h.idle(draw);
            assert!(h.shows("Save over field.mission?") && h.shows("Save as…"));
            h.click(button, draw);
            assert_eq!((panel.question.is_none(), panel.file.is_some()), (true, saves), "{button}");
        }
        let done = panel.file.take().unwrap().done.recv().unwrap();
        panel.take(done, &mut h.plan, &c, None);
        assert!(!h.plan.is_unsaved() && files::read_mission(&path).unwrap().0.mission.len() == 1);
        let kept: Vec<_> = std::fs::read_dir(&versions).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), old);

        h.plan.add_waypoint(41.1, -87.0, true);
        panel.act(FileAct::Save, &mut h.plan, NONE, &ctx);
        assert!(panel.question.is_none() && panel.file.is_some(), "once");
        let done = panel.file.take().unwrap().done.recv().unwrap();
        panel.take(done, &mut h.plan, &c, None);
        h.plan.clear(MissionKind::Mission);
        panel.act(FileAct::Save, &mut h.plan, NONE, &ctx);
        assert!(matches!(panel.question, Some(Question::Over { why: SaveAsks::Replaced, .. })));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Started by a double click on another file, with changes kept from the last run.
    #[test]
    fn the_file_given_at_start_asks_before_it_replaces_changes() {
        let c = commands();
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("mcs-given-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("other.mission");
        std::fs::write(&path, mcs_mission::missionfile::write(&Plan::default().file(), "MCS").unwrap()).unwrap();
        let mut panel = MissionPanel::default();
        let mut plan = Plan::default();
        plan.add_waypoint(41.0, -87.0, true);
        let mut h = Hand::new(plan);
        for (button, opens) in [("Cancel", false), ("Discard changes", true)] {
            panel.open_given(path.clone(), &h.plan, true, &ctx);
            assert!(panel.file.is_none(), "asks first");
            let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
            h.idle(draw);
            h.click(button, draw);
            assert_eq!((h.plan.rows().len(), panel.file.is_some()), (1, opens), "{button}");
        }
        let given = |plan: &Plan, ask| {
            let mut panel = MissionPanel::default();
            panel.open_given(path.clone(), plan, ask, &ctx);
            let done = panel.file.take().unwrap().done.recv().unwrap();
            panel.question.is_none() && matches!(done, Done::Opened(_, Ok(_)))
        };
        assert!(given(&h.plan, false), "a script isn't asked");
        assert!(given(&Plan::default(), true), "nothing to lose");
        h.plan.saved(h.plan.edits(), "mine.mission".into());
        assert!(given(&h.plan, true), "saved");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_with_unknown_parts_warns_until_ok_and_is_never_saved_over() {
        let c = commands();
        let dir = std::env::temp_dir().join(format!("mcs-newer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("field.mission");
        let mut made = Plan::default();
        made.add_waypoint(41.0, -87.0, true);
        let whole = mcs_mission::missionfile::write(&made.file(), "MCS 9.0.0").unwrap();
        let whole = whole.replacen('{', "{\"weather\":{\"wind\":5},", 1);
        std::fs::write(&path, &whole).unwrap();
        let mut panel = MissionPanel::default();
        let mut h = Hand::new(Plan::default());
        panel.take(Done::Opened(path.clone(), files::read_mission(&path).map(Box::new)), &mut h.plan, &c, None);
        assert!(h.plan.partial && h.plan.rows().len() == 1);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
        h.idle(draw);
        assert!(h.shows("field.mission was written by MCS 9.0.0. It has parts this version of MCS doesn't know:"));
        assert!(h.shows("•  1 other setting"));
        h.click("OK", draw);
        assert!(panel.question.is_none());

        // Also when it wasn't known: a newer MCS saved the file meanwhile.
        h.plan.partial = false;
        panel.save(Save::Plan, &h.plan, NONE, false, &egui::Context::default());
        let done = panel.file.take().unwrap().done.recv().unwrap();
        assert!(matches!(&done, Done::Saved(.., Err(e)) if e.contains("another name")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), whole);
        // Nor with a byte order mark before it.
        let marked = format!("\u{feff}{whole}");
        std::fs::write(&path, &marked).unwrap();
        panel.save(Save::Plan, &h.plan, NONE, false, &egui::Context::default());
        let done = panel.file.take().unwrap().done.recv().unwrap();
        assert!(matches!(&done, Done::Saved(.., Err(e)) if e.contains("another name")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), marked);
        std::fs::write(&path, &whole).unwrap();
        assert_eq!(files::copy_name(&path), dir.join("field copy.mission"));

        // Imported: said before it is chosen what to take, and the mission stays in its own file.
        let mut h = Hand::new(Plan::default());
        h.plan.path = Some(path.clone());
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        panel.save(Save::Plan, &h.plan, NONE, false, &egui::Context::default());
        let done = panel.file.take().unwrap().done.recv().unwrap();
        assert!(matches!(&done, Done::Saved(.., Err(_))) && path.is_dir(), "can't be read: not replaced");
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, &whole).unwrap();
        h.plan.path = Some("mine.mission".into());
        panel.take(Done::Parts(path.clone(), files::read_parts(&path)), &mut h.plan, &c, None);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
        h.idle(draw);
        assert!(h.shows("⚠ Not all of this mission could be read") && h.shows("•  1 other setting"));
        h.click("Import", draw);
        assert!(h.plan.rows().len() == 1 && !h.plan.partial && panel.question.is_none());
        assert_eq!(h.plan.path, Some("mine.mission".into()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), whole);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_import_says_what_is_in_the_file_and_is_one_step() {
        let c = commands();
        let mut other = Plan::default();
        other.add_waypoint(42.0, -87.0, true);
        other.add_waypoint(42.1, -87.0, true);
        other.add_station(42.0, -87.1);
        let mut plan = Plan::default();
        plan.add_waypoint(41.0, -87.0, true);
        let steps = plan.steps().1;
        let contents = Contents::Parts {
            file: Box::new(other.file()),
            warnings: Vec::new(),
            unknown: Unknown::default(),
        };
        let mut panel = MissionPanel {
            question: Some(Question::Import(Box::new(Importing::new("other.mission".into(), contents)))),
            ..Default::default()
        };
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
        h.idle(draw);
        for text in ["other.mission · MCS mission", "2 items in the file · 1 in the mission", "Add at the end"] {
            assert!(h.shows(text), "{text}");
        }
        assert!(!h.shows("Fence") && !h.shows("Rally"), "what isn't in it has no row");
        h.click("Import", draw);
        assert_eq!((h.plan.rows().len(), h.plan.gcs().points.len(), h.plan.steps().1), (3, 1, steps + 1));
        h.plan.undo();
        assert_eq!((h.plan.rows().len(), h.plan.gcs().points.len()), (1, 0));
    }

    #[test]
    fn areas_of_a_gis_file_become_surveys() {
        let c = commands();
        let text = br#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"name":"North"},"geometry":{"type":"Polygon","coordinates":[[[-87,41],[-86.99,41],[-86.99,41.01],[-87,41]]]}}]}"#;
        let shapes = mcs_mission::gis::read(mcs_mission::convert::Format::GeoJson, text, &Default::default()).unwrap();
        let mut panel = MissionPanel::default();
        let mut h = Hand::new(Plan::default());
        panel.take(Done::Parts("land.geojson".into(), Ok(Contents::Shapes(shapes))), &mut h.plan, &c, None);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, NONE);
        h.idle(draw);
        assert!(h.shows("land.geojson · GeoJSON") && h.shows("1 polygon"));
        h.click("Overlay", draw);
        h.click("Surveys", draw);
        h.click("Import", draw);
        assert_eq!((h.plan.surveys()[0].name.as_str(), h.plan.overlays().len()), ("North", 0));
        assert!(!h.plan.rows().is_empty());
    }

    #[test]
    fn only_changed_lists_are_ticked_and_armed_asks() {
        let c = commands();
        let mut plan = Plan::default();
        plan.add_waypoint(41.0, -87.0, true);
        let mut panel = MissionPanel::default();
        let ctx = egui::Context::default();
        panel.act(FileAct::Write, &mut plan, vehicle(true), &ctx);
        assert!(matches!(&panel.question, Some(Question::Move(m)) if m.lists == [true, false, false]));
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| panel.ask(ui.ctx(), p, &c, vehicle(true));
        h.idle(draw);
        assert!(h.shows("None in the mission: writing clears the vehicle's"));
        h.click("Write", draw);
        h.click("ARMED: write?", draw);
        assert_eq!(panel.queue, [(1, MissionKind::Mission, true)]);
        panel.act(FileAct::Read, &mut h.plan, vehicle(false), &ctx);
        assert!(matches!(&panel.question, Some(Question::Move(m)) if m.lists == [true; 3]));
    }
}
