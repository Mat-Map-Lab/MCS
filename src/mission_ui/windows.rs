//! The File menu's work, and the windows it asks in: opening and importing, unsaved changes, and
//! which lists to read or write.

use mcs_ui::tr;
use std::path::{Path, PathBuf};

use eframe::egui::{self, ComboBox, Grid, RichText, Ui, vec2};
use mcs_mission::MissionKind;
use mcs_mission::kml::Shape;

use super::{Done, Message, MissionPanel, Target, by_kind, capital, count, name_of, open_dialog, start_asking};
use crate::actions::Commands;
use crate::confirm::{Confirm, How};
use crate::mission::files::{self, Contents, Save};
use crate::plan::{KINDS, Parts, Plan, ShapeAs, Take};
use crate::platform::{Ask, FileDialog};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileAct {
    New,
    Open,
    Save,
    SaveAs,
    Import,
    /// The same, for a KML file.
    ImportKml,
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
    Import(Box<Importing>),
    Move(Moving),
}

const TAKES: [(Take, &str); 3] = [(Take::Add, "Add"), (Take::Replace, "Replace"), (Take::Leave, "Leave out")];
const SHAPES: [(ShapeAs, &str); 4] = [
    (ShapeAs::Inclusion, "Inclusion zones"),
    (ShapeAs::Exclusion, "Exclusion zones"),
    (ShapeAs::Overlay, "Overlay"),
    (ShapeAs::Leave, "Leave out"),
];

impl MissionPanel {
    pub fn act(&mut self, what: FileAct, plan: &mut Plan, target: Target, ctx: &egui::Context) {
        let leaves = matches!(what, FileAct::New | FileAct::Open);
        if leaves && plan.is_unsaved() && !plan.is_empty() {
            self.question = Some(Question::Leave(what));
            return;
        }
        self.act_now(what, plan, target, ctx);
    }

    fn act_now(&mut self, what: FileAct, plan: &mut Plan, target: Target, ctx: &egui::Context) {
        if self.file.is_some() && !matches!(what, FileAct::New | FileAct::Read | FileAct::Write) {
            return;
        }
        match what {
            FileAct::New => plan.start_new(),
            FileAct::Open => {
                let dialog = FileDialog::new().set_title("Open mission").add_filter("MCS mission", &["mission"]).open();
                self.pick(dialog, tr!("Open"), ctx, |p| {
                    let r = files::read_mission(&p);
                    Done::Opened(p, r.map(Box::new))
                });
            }
            FileAct::Import | FileAct::ImportKml => {
                let dialog = if what == FileAct::Import {
                    open_dialog()
                } else {
                    let d = FileDialog::new().set_title("Overlay from a file");
                    d.add_filter(tr!("Google Earth (KML / KMZ)"), &["kml", "kmz"]).open()
                };
                self.pick(dialog, tr!("Import"), ctx, |p| {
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
                Question::Leave(_) => leave(ui, plan),
                Question::Import(i) => importing(ui, plan, i),
                Question::Move(m) => moving(ui, plan, target, m, self.transfer.is_some()),
            };
            egui::Frame::new().inner_margin(8.0).show(ui, form).inner
        });
        match r.inner {
            None if !r.should_close() => self.question = Some(q),
            None | Some(false) => {}
            Some(true) => match q {
                Question::Leave(what) => self.act_now(what, plan, target, ctx),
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
        let (what, warnings) = match i.contents {
            Contents::Parts { file, warnings } => {
                let n = files::counts(&file);
                let parts = KINDS.into_iter().zip(n).zip(i.parts.lists).filter(|(_, t)| *t != Take::Leave);
                let mut what: Vec<String> = parts.map(|((k, n), _)| format!("{} ({})", capital(k).to_lowercase(), count(k, n))).collect();
                if i.parts.elements != Take::Leave {
                    what.push("elements".into());
                }
                plan.import(*file, i.parts, &name);
                (what.join(", "), warnings)
            }
            Contents::Shapes(shapes) => {
                let stem = i.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let made = plan.import_shapes(shapes, i.shapes, &stem, &i.path.to_string_lossy());
                (files::taken(&made), Vec::new())
            }
        };
        c.inbox.say(6, tr!("Imported {path}: {what}", path = name, what));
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
                .push(Message::Problem("The vehicle changed: the rest was not read or written".into()));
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
    let name = plan.path.as_deref().map_or("This mission".into(), name_of);
    ui.label(format!("{name} has unsaved changes."));
    buttons(ui, |ui| {
        let t = theme::of(ui.ctx());
        ui.add(theme::colored("Discard changes", t.danger_dim, t.danger)).clicked()
    })
}

fn choose<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: &mut T, all: &[(T, &str)]) {
    let text = all.iter().find(|a| a.0 == *now).map_or("", |a| a.1);
    ComboBox::from_id_salt(id).width(130.0).selected_text(text).show_ui(ui, |ui| {
        for (v, name) in all {
            ui.selectable_value(now, *v, *name);
        }
    });
}

fn importing(ui: &mut Ui, plan: &Plan, i: &mut Importing) -> Option<bool> {
    title(ui, "Import into the mission");
    ui.weak(format!("{} · {}", name_of(&i.path), files::format_name(&i.path)));
    ui.add_space(4.0);
    let mut some = false;
    Grid::new("import").num_columns(3).spacing(vec2(14.0, 8.0)).show(ui, |ui| match &i.contents {
        Contents::Parts { file, .. } => {
            let mine = KINDS.map(|k| plan.doc(k).rows().len());
            for (((k, n), have), take) in KINDS.into_iter().zip(files::counts(file)).zip(mine).zip(&mut i.parts.lists) {
                if n == 0 {
                    continue;
                }
                ui.label(by_kind(k, ["Commands", "Fence", tr!("Rally points")]));
                ui.weak(format!("{} in the file · {have} in the mission", count(k, n)));
                let mut takes = TAKES;
                if k == MissionKind::Mission {
                    takes[0].1 = "Add at the end";
                }
                choose(ui, capital(k), take, &takes);
                some |= *take != Take::Leave;
                ui.end_row();
            }
            let n = files::elements(file);
            if n > 0 {
                let have = plan.runways().len() + plan.gcs().points.len() + plan.overlays().len();
                ui.label("Runways, ground\nstations, overlays");
                ui.weak(format!("{n} in the file · {have} in the mission"));
                choose(ui, "elements", &mut i.parts.elements, &TAKES);
                some |= i.parts.elements != Take::Leave;
                ui.end_row();
            }
        }
        Contents::Shapes(shapes) => {
            let kind = |s: &Shape| match s {
                Shape::Polygon { .. } => "Polygons",
                Shape::Line { .. } => tr!("survey pattern" => "Lines"),
                Shape::Point { .. } => "Points",
            };
            for (name, how) in ["Polygons", tr!("survey pattern" => "Lines"), "Points"].into_iter().zip(&mut i.shapes) {
                let names: Vec<&str> = shapes.iter().filter(|s| kind(s) == name).map(files::shape_name).collect();
                if names.is_empty() {
                    continue;
                }
                ui.label(format!("{} {}", names.len(), name.to_lowercase()));
                let mut text = names.iter().filter(|n| !n.is_empty()).take(4).copied().collect::<Vec<_>>().join(", ");
                if names.len() > 4 {
                    text += "…";
                }
                ui.add_sized(vec2(170.0, 18.0), egui::Label::new(RichText::new(text).weak()).truncate());
                choose(ui, name, how, if name == "Polygons" { &SHAPES } else { &SHAPES[2..] });
                some |= *how != ShapeAs::Leave;
                ui.end_row();
            }
        }
    });
    buttons(ui, |ui| green(ui, tr!("Import"), some))
}

fn moving(ui: &mut Ui, plan: &Plan, target: Target, m: &mut Moving, busy: bool) -> Option<bool> {
    title(ui, if m.write { "Write to vehicle" } else { "Read from vehicle" });
    ui.weak(if m.write {
        "Replaces what is on the vehicle."
    } else {
        "Replaces these lists of the mission (Undo brings them back)."
    });
    ui.add_space(4.0);
    Grid::new("lists").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
        for (k, on) in KINDS.into_iter().zip(&mut m.lists) {
            ui.checkbox(on, by_kind(k, ["Commands", "Fence", tr!("Rally points")]));
            let n = plan.doc(k).rows().len();
            ui.weak(match (n, m.write) {
                (0, true) => "None in the mission: writing clears the vehicle's".into(),
                (0, false) => "None in the mission".into(),
                (_, true) if plan.doc(k).dirty => format!("{}, changed", count(k, n)),
                (_, true) => count(k, n),
                (_, false) => format!("Replaces the {} in the mission", count(k, n)),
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
            return green(ui, if m.write { tr!("button: write to the vehicle" => "Write") } else { "Read" }, can);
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
            ask.ui(ui, "Write the ticked lists to the vehicle")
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
