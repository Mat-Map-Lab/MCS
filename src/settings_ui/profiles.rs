//! SETTINGS > Profiles (src/layout/ProfilesEditor.tsx): the whole setup, or chosen parts of it,
//! kept as a preset on this PC or as a file, and brought back. The parts are chosen in one window
//! whichever way it goes; before something is loaded it lists what this version can't take in.

use mcs_ui::tr;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, Align, Button, Context, Id, Layout, RichText, TextEdit, Ui, vec2};
use mcs_param_docs::param_meta;
use mcs_util::local_time::from_unix_local;

use crate::confirm::{Confirm, How};
use crate::connection::away_asking;
use crate::params::docs_folder;
use crate::platform::{Ask, FileDialog, shown};
use crate::profile::apply::{self, Note};
use crate::profile::parts::{DOCS, Group};
use crate::profile::{self, Choice, EXTENSION, Here, MAX_NAME, MAX_PRESETS, Plan, Preset, Profile};
use crate::services::logic;
use crate::settings_ui::{Cx, Lent};
use crate::setup_screen::Body;
use crate::theme::{self, Theme};
use crate::toast;

const USUAL_NAME: &str = "My MCS setup";

#[derive(Default)]
pub struct Profiles {
    choosing: Option<Choosing>,
    /// A preset being renamed: its id, the name being typed.
    renaming: Option<(String, String)>,
    /// A file being chosen, and read or written.
    work: Option<Receiver<Done>>,
}

enum Done {
    Nothing,
    Said(String),
    Failed(String),
    Read(Box<Profile>, String),
}

enum What {
    Export,
    /// As a preset; over this one.
    Save(Option<Preset>),
    Load(Box<Profile>, String),
}

/// The window where the parts are chosen.
struct Choosing {
    what: What,
    here: Here,
    /// Of a file: the names of what this version doesn't have.
    parts: Vec<Choice>,
    unknown: Vec<String>,
    chosen: BTreeSet<String>,
    name: String,
    /// What loading the chosen parts would do.
    plan: Option<Plan>,
}

impl Choosing {
    fn new(what: What, here: Here) -> Self {
        let (mut parts, mut unknown) = (Vec::new(), Vec::new());
        match &what {
            What::Load(p, _) => {
                for part in profile::offered(p, &here) {
                    match part {
                        Ok(c) => parts.push(c),
                        Err(name) => unknown.push(name),
                    }
                }
            }
            w => parts = profile::choices(&here, matches!(w, What::Export)),
        }
        let had = match &what {
            // From the parts it had.
            What::Save(Some(over)) => Some(over.profile.parts.iter().map(|p| p.id.clone()).collect::<BTreeSet<_>>()),
            _ => None,
        };
        let is_on = |c: &&Choice| had.as_ref().map_or(c.on, |h| h.contains(&c.id));
        let name = match &what {
            What::Load(p, _) => p.name.clone(),
            What::Save(Some(over)) => over.name.clone(),
            _ => USUAL_NAME.into(),
        };
        Self {
            chosen: parts.iter().filter(is_on).map(|c| c.id.clone()).collect(),
            what,
            here,
            parts,
            unknown,
            name,
            plan: None,
        }
    }

    fn title(&self) -> String {
        match &self.what {
            What::Export => tr!("Export current setup").into(),
            What::Save(None) => tr!("Save as preset").into(),
            What::Save(Some(p)) => tr!("Save over \"{overName}\"", overName = p.name),
            What::Load(_, from) => tr!("Load profile from {source}", source = from),
        }
    }

    fn action(&self) -> &'static str {
        match self.what {
            What::Export => tr!("Export…"),
            What::Save(_) => tr!("Save preset"),
            What::Load(..) => tr!("Apply"),
        }
    }

    /// Some(true): do it; Some(false): closed.
    fn ui(&mut self, ctx: &Context) -> Option<bool> {
        if let What::Load(p, _) = &self.what
            && self.plan.is_none()
        {
            self.plan = Some(profile::plan(p, &self.chosen, &self.here));
        }
        let t = theme::of(ctx);
        let before = self.chosen.clone();
        let screen = ctx.content_rect().size();
        let r = egui::Modal::new(Id::unique("profile parts")).show(ctx, |ui| {
            ui.set_width((screen.x * 0.92).min(620.0));
            ui.label(RichText::new(self.title()).font(theme::bold(t.font_size + 1.0)));
            ui.add_space(6.0);
            if let What::Load(p, _) = &self.what {
                if let Some(v) = p.made_by() {
                    ui.label(small(t, &made_by(v, &p.created_at)));
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label(tr!("Name"));
                    ui.add(TextEdit::singleline(&mut self.name).char_limit(MAX_NAME).desired_width(f32::INFINITY));
                });
            }
            ui.horizontal(|ui| {
                let loads = matches!(self.what, What::Load(..));
                ui.label(small(t, if loads { tr!("Apply these parts:") } else { tr!("Save these parts:") }));
                if ui.small_button(tr!("select all parts" => "All")).clicked() {
                    self.chosen = self.parts.iter().map(|c| c.id.clone()).collect();
                }
                if ui.small_button(tr!("select no parts" => "None")).clicked() {
                    self.chosen.clear();
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height((screen.y - 220.0).max(120.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.list(ui, t);
            });
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let go = theme::colored(self.action(), t.accent_dim, t.accent).min_size(vec2(90.0, 26.0));
                let go = ui.add_enabled(!self.chosen.is_empty(), go).clicked();
                (go, ui.button(tr!("Cancel")).clicked())
            })
            .inner
        });
        if self.chosen != before {
            self.plan = None;
        }
        let (go, cancel) = r.inner;
        (go || cancel || r.should_close()).then_some(go)
    }

    fn list(&mut self, ui: &mut Ui, t: Theme) {
        for g in Group::ALL {
            let parts: Vec<&Choice> = self.parts.iter().filter(|c| c.group == g).collect();
            if parts.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(g.title()).font(theme::bold(12.0)));
                if g == Group::Computer {
                    ui.label(small(t, tr!("(off unless you tick them: they may not suit another PC)")));
                }
            });
            for c in parts {
                let mut on = self.chosen.contains(&c.id);
                if row(ui, t, &mut on, true, &c.label, &c.hint) {
                    if on {
                        self.chosen.insert(c.id.clone());
                    } else {
                        self.chosen.remove(&c.id);
                    }
                }
            }
        }
        if !self.unknown.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(tr!("Not in this version of MCS")).font(theme::bold(12.0)));
            for name in &self.unknown {
                row(ui, t, &mut false, false, name, tr!("can't be imported"));
            }
        }
        if let Some(w) = self.plan.as_ref().map(|p| &p.warnings).filter(|w| !w.is_empty()) {
            ui.add_space(6.0);
            framed(ui, t, true, |ui| warnings(ui, w));
        }
        if matches!(self.what, What::Load(..)) {
            ui.add_space(6.0);
            let text = tr!(
                "The profile applies at once; a connected vehicle stays connected. Parts you don't tick are left as they are; screens that aren't in the profile are kept. Settings newer than the profile (made by an older MCS) keep their values here."
            );
            ui.label(small(t, text));
        }
    }
}

fn small(t: Theme, s: &str) -> RichText {
    RichText::new(s).size(12.0).color(t.text_muted)
}

/// A part: its box, its name, and what it is or what happens to it. True: ticked or unticked.
fn row(ui: &mut Ui, t: Theme, on: &mut bool, enabled: bool, name: &str, about: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            let changed = ui
                .allocate_ui_with_layout(vec2(220.0, 20.0), Layout::left_to_right(Align::Min), |ui| {
                    ui.set_width(220.0);
                    ui.checkbox(on, name).changed()
                })
                .inner;
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.add(egui::Label::new(small(t, about)).wrap());
            });
            changed
        })
        .inner
    })
    .inner
}

fn framed(ui: &mut Ui, t: Theme, warn: bool, body: impl FnOnce(&mut Ui)) {
    let color = if warn { t.warn } else { t.accent };
    let edge = if warn { t.warn } else { t.accent_dim };
    egui::Frame::new()
        .fill(t.bg_panel.lerp_to_gamma(color, 0.1))
        .stroke(egui::Stroke::new(1.0, edge))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn warnings(ui: &mut Ui, all: &[String]) {
    let text = tr!("{n} thing could not be imported:" | "{n} things could not be imported:" % all.len());
    ui.label(RichText::new(text).font(theme::bold(12.0)));
    for w in all {
        ui.add(egui::Label::new(RichText::new(format!("•  {w}")).size(12.0)).wrap());
    }
}

fn made_by(version: &str, at: &str) -> String {
    if at.is_empty() {
        return tr!("Made by MCS {version}.", version);
    }
    // ISO 8601, UTC.
    let when = at.get(..16).unwrap_or(at).replace('T', ", ");
    tr!("Made by MCS {version} on {when}.", version, when = format!("{when} UTC"))
}

fn when(ms: u64) -> String {
    let t = from_unix_local(ms / 1000);
    format!("{}/{}/{}, {:02}:{:02}", t.month, t.day, t.year, t.hour, t.minute)
}

/// A file's name from the user's.
fn safe(name: &str) -> String {
    let s: String = name.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c) && !c.is_control()).collect();
    if s.trim().is_empty() { "profile".into() } else { s.trim().into() }
}

fn dialog() -> FileDialog {
    FileDialog::new().add_filter(mcs_ui::bidi::unmarked(tr!("MCS UI profile")), &[EXTENSION])
}

fn ask_where(name: &str) -> Ask {
    dialog().set_file_name(format!("{}.{EXTENSION}", safe(name))).save()
}

fn write(p: &Profile, path: &Path) -> Result<(), String> {
    mcs_util::file::write_whole(path, p.text().as_bytes()).map_err(|e| tr!("Export failed: {why}", why = e))
}

fn now_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |d| d.as_millis() as u64)
}

impl Profiles {
    fn work(&mut self, ctx: &Context, ask: Ask, work: impl FnOnce(PathBuf) -> Done + Send + 'static) {
        if self.work.is_none() {
            self.work = Some(away_asking(ask, ctx, |path| path.map_or(Done::Nothing, work)));
        }
    }

    fn poll(&mut self, ctx: &Context, here: impl FnOnce() -> Here) {
        let Some(rx) = &self.work else { return };
        let done = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(d) => d,
            Err(TryRecvError::Disconnected) => Done::Nothing,
        };
        self.work = None;
        match done {
            Done::Nothing => {}
            Done::Said(s) => toast::info(ctx, s),
            Done::Failed(e) => toast::bad(ctx, e),
            Done::Read(p, name) => self.choosing = Some(Choosing::new(What::Load(p, name), here())),
        }
    }

    fn import(&mut self, ctx: &Context) {
        self.work(ctx, dialog().open(), |path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
            match read.and_then(|t| Profile::parse(&t)) {
                Ok(p) => Done::Read(Box::new(p), name),
                Err(e) => Done::Failed(tr!("Import failed: {why}", why = e)),
            }
        });
    }

    /// The parts were chosen.
    fn finish(&mut self, ctx: &Context, c: Choosing) {
        if let What::Load(p, _) = &c.what {
            let plan = c.plan.unwrap_or_else(|| profile::plan(p, &c.chosen, &c.here));
            apply::ask(ctx, p.name.clone(), plan);
            return;
        }
        let name = if c.name.trim().is_empty() { USUAL_NAME } else { c.name.trim() }.to_string();
        let mut p = profile::build(&c.here, &name, &c.chosen, profile::iso(now_ms()), profile::this_app());
        if let What::Save(over) = &c.what {
            let saved = profile::save_preset(&name, p, now_ms(), over.as_ref().map(|o| o.id.as_str()));
            match saved {
                Ok(()) => toast::info(ctx, tr!("Preset \"{saved}\" saved", saved = name)),
                Err(e) => toast::bad(ctx, tr!("Saving failed: {why}", why = e)),
            }
            return;
        }
        let docs = c.chosen.contains(DOCS.id);
        self.work(ctx, ask_where(&name), move |path| {
            if docs {
                p.parts.push(profile::docs_part(&param_meta::export(&docs_folder())));
            }
            match write(&p, &path) {
                Ok(()) => Done::Said(tr!(
                    "Exported {n} part to {path}" | "Exported {n} parts to {path}" % p.parts.len(),
                    path = shown(&path)
                )),
                Err(e) => Done::Failed(e),
            }
        });
    }

    fn preset(&mut self, ui: &mut Ui, t: Theme, p: &Preset) -> Option<What> {
        let mut what = None;
        let parts: Vec<String> = p.profile.parts.iter().map(profile::shown_label).collect();
        let about = format!("{} · {}", when(p.saved_at), tr!("{n} part" | "{n} parts" % parts.len()));
        let name = |ui: &mut Ui| {
            let Some((_, text)) = self.renaming.as_mut().filter(|r| r.0 == p.id) else {
                let l = egui::Label::new(RichText::new(&p.name).font(theme::semibold(t.font_size))).truncate();
                let r = ui.add(l.sense(egui::Sense::click())).on_hover_text(tr!("Double-click to rename"));
                if r.double_clicked() {
                    self.renaming = Some((p.id.clone(), p.name.clone()));
                }
                return;
            };
            let r = ui.add(TextEdit::singleline(text).id_salt("rename").char_limit(MAX_NAME).desired_width(f32::INFINITY));
            let begun = Id::unique("preset rename begun");
            if !r.lost_focus() {
                if ui.data(|d| d.get_temp::<String>(begun)).as_ref() != Some(&p.id) {
                    ui.data_mut(|d| d.insert_temp(begun, p.id.clone()));
                    r.request_focus();
                }
                return;
            }
            let new = text.trim().to_string();
            ui.data_mut(|d| d.remove::<String>(begun));
            self.renaming = None;
            if !new.is_empty() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                let mut all = profile::presets();
                all.iter_mut().filter(|q| q.id == p.id).for_each(|q| {
                    q.name.clone_from(&new);
                    q.profile.name.clone_from(&new);
                });
                profile::keep(&all);
            }
        };
        let (mut rename, mut export) = (false, false);
        listed(ui, t, name, &about, &parts.join(", "), |ui| {
            if ui
                .add(theme::colored(tr!("Load…"), t.accent_dim, t.accent))
                .on_hover_text(tr!("Apply this preset (you choose which parts)"))
                .clicked()
            {
                what = Some(What::Load(Box::new(p.profile.clone()), tr!("preset \"{name}\"", name = p.name)));
            }
            if ui
                .button(tr!("Save over…"))
                .on_hover_text(tr!("Replace this preset with the current setup"))
                .clicked()
            {
                what = Some(What::Save(Some(p.clone())));
            }
            export = ui.button(tr!("Export…")).on_hover_text(tr!("Save this preset to a file")).clicked();
            rename = ui.button(tr!("Rename")).clicked();
            let delete = Confirm {
                id: Id::unique(("delete preset", &p.id)),
                label: tr!("Delete"),
                question: tr!("Delete it?"),
                how: How::Twice,
                fill: t.bg_raised,
                border: t.danger_dim,
                size: vec2(84.0, 24.0),
            };
            if delete.ui(ui, "") {
                profile::keep(&profile::presets().into_iter().filter(|q| q.id != p.id).collect::<Vec<_>>());
            }
        });
        if rename {
            self.renaming = Some((p.id.clone(), p.name.clone()));
        }
        if export {
            let p = p.clone();
            self.work(ui.ctx(), ask_where(&p.name), move |path| match write(&p.profile, &path) {
                Ok(()) => Done::Said(tr!("Preset \"{name}\" exported to {path}", name = p.name, path = shown(&path))),
                Err(e) => Done::Failed(e),
            });
        }
        what
    }
}

/// A line of the list: a name, what it is, its buttons at the right.
fn listed(ui: &mut Ui, t: Theme, name: impl FnOnce(&mut Ui), about: &str, hint: &str, buttons: impl FnOnce(&mut Ui)) {
    const BUTTONS: f32 = 380.0;
    let left = Layout::left_to_right(Align::Center);
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        let room = ui.available_width() - BUTTONS - 12.0;
        let first = (room * 0.45).max(100.0);
        ui.allocate_ui_with_layout(vec2(first, 28.0), left, |ui| {
            ui.set_width(first);
            name(ui);
        });
        let second = (room - first).max(60.0);
        ui.allocate_ui_with_layout(vec2(second, 28.0), left, |ui| {
            ui.set_width(second);
            let r = ui.add(egui::Label::new(small(t, about)).truncate());
            if !hint.is_empty() {
                r.on_hover_text(hint);
            }
        });
        buttons(ui);
    });
    crate::setup_screen::rule(ui);
}

/// What the profile applied last brought, until it is closed.
fn banner(ui: &mut Ui, t: Theme, n: &Note) {
    framed(ui, t, !n.warnings.is_empty(), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("Profile \"{name}\" applied", name = n.name)).font(theme::bold(t.font_size)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("✕").on_hover_text(tr!("Close")).clicked() {
                    apply::close_note(ui.ctx());
                }
            });
        });
        let loaded = if n.applied.is_empty() {
            tr!("no profile parts loaded" => "nothing").into()
        } else {
            n.applied.join(", ")
        };
        ui.add(egui::Label::new(RichText::new(tr!("Loaded: {loaded}.", loaded)).size(12.0)).wrap());
        if !n.warnings.is_empty() {
            warnings(ui, &n.warnings);
        }
    });
    ui.add_space(8.0);
}

impl Body<Lent> for Profiles {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let t = theme::of(ui.ctx());
        let ctx = ui.ctx().clone();
        let link = logic::of(&ctx);
        let here = || cx.dock.map(|d| Here::now(d, link.as_ref())).unwrap_or_default();
        self.poll(&ctx, here);
        let text = tr!(
            "A profile is your MCS setup: screens and their panels, the HUD, the Actions tab, confirmations, theme, units, logic functions, parameter groups and more. Save it as a preset on this computer, or export it to a file to use on another one. You choose which parts to save and which to load. A profile made by a newer or older MCS loads what this version has and lists what it couldn't."
        );
        ui.label(small(t, text));
        ui.add_space(10.0);
        if let Some(n) = apply::note(&ctx) {
            banner(ui, t, &n);
        }
        let head = |s: &str| RichText::new(s).font(theme::bold(14.0));
        let mut what = None;
        ui.label(head(tr!("Files")));
        ui.add_space(4.0);
        ui.add_enabled_ui(self.work.is_none(), |ui| {
            ui.horizontal(|ui| {
                let export = theme::colored(tr!("Export current setup…"), t.accent_dim, t.accent);
                if ui
                    .add(export)
                    .on_hover_text(tr!("Save the current setup (the parts you choose) to a file"))
                    .clicked()
                {
                    what = Some(What::Export);
                }
                if ui
                    .button(tr!("Import from file…"))
                    .on_hover_text(tr!("Load a profile file (you choose which parts to apply)"))
                    .clicked()
                {
                    self.import(&ctx);
                }
            });
        });
        ui.add_space(16.0);
        let presets = profile::presets();
        ui.horizontal(|ui| {
            ui.label(head(tr!("Presets on this computer")));
            ui.label(small(t, &format!("({} / {MAX_PRESETS})", presets.len())));
        });
        ui.add_space(4.0);
        crate::setup_screen::rule(ui);
        let name = |ui: &mut Ui| {
            ui.label(RichText::new(tr!("MCS defaults")).font(theme::semibold(t.font_size)));
        };
        listed(ui, t, name, tr!("Built in · screens, layouts, HUD, theme, settings as MCS comes"), "", |ui| {
            let hint = tr!(
                "Put the parts you choose back to how MCS comes: built-in screens and their layouts, HUD, Actions tab, confirmations, theme, units, map and other settings. Your own screens, logic functions, saved presets, tile servers, parameter groups and This computer settings are not changed."
            );
            if ui.add(theme::colored(tr!("Load…"), t.accent_dim, t.accent)).on_hover_text(hint).clicked() {
                what = Some(What::Load(Box::new(profile::defaults()), tr!("MCS defaults").into()));
            }
        });
        if presets.is_empty() {
            ui.label(small(t, tr!("No presets yet.")));
        }
        for p in &presets {
            what = ui.push_id(&p.id, |ui| self.preset(ui, t, p)).inner.or(what);
        }
        ui.add_space(6.0);
        let full = presets.len() >= MAX_PRESETS;
        let save = ui.add_enabled(!full, Button::new(tr!("Save current setup as preset…")));
        let why = tr!("There are {most} presets: save over one or delete one", most = MAX_PRESETS);
        if save
            .on_hover_text(tr!("Save the current setup as a new preset"))
            .on_disabled_hover_text(why)
            .clicked()
        {
            what = Some(What::Save(None));
        }
        if let Some(w) = what {
            self.choosing = Some(Choosing::new(w, here()));
        }
        let answer = self.choosing.as_mut().and_then(|c| c.ui(&ctx));
        if let Some(go) = answer
            && let Some(c) = self.choosing.take().filter(|_| go)
        {
            self.finish(&ctx, c);
        }
    }
}
