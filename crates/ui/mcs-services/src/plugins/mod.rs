//! SETTINGS > Plugins (src/system/PluginsSettings.tsx): programs outside MCS, in any language, that
//! MCS starts and talks to. The list, manifests and processes are `mcs-plugin`'s; here are their
//! inputs, permissions and commands, and how each is seen: in a panel, its own window or the browser.

pub mod command;
pub mod drawings;
pub mod host;
pub mod pages;
pub mod panel;
mod params;
pub mod run;
pub mod service;
#[cfg(test)]
mod tests;
mod view_ui;

use mcs_ui::shown::Shown;
use mcs_ui::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{self, Align2, Button, Color32, FontId, Frame, Label, Margin, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, vec2};
use mcs_logic::runner::Logic;
use mcs_plugin::manifest::{PluginInput, PluginManifest, PluginPermission, PluginUi};
use mcs_plugin::registry::PluginInfo;
use mcs_util::sync::lock;

use super::{Env, Planned, widgets};
use drawings::Drawings;
use host::{Act, Host, Outside};
use mcs_pages::Commands;
use mcs_ui::job::Job;
use mcs_ui::theme::{self, Theme};
use params::Editor;
use run::By;
use service::State;

const NAV_WIDTH: f32 = 210.0;
const BODY_WIDTH: f32 = 860.0;
const LOG_HEIGHT: f32 = 220.0;

pub struct Plugins {
    host: Arc<OnceLock<Arc<Host>>>,
    acts: Option<Sender<Act>>,
    drawings: Arc<Drawings>,
    /// The folder of the one shown.
    selected: Option<String>,
    /// Typed wrong, so not saved.
    problem: Option<String>,
    picking: Job<Option<PathBuf>>,
    editor: Editor,
    /// In the panels, by plugin.
    pending: HashMap<String, view_ui::Pending>,
    /// When the page was last drawn: opened again, it reads the manifests again.
    shown: Option<Instant>,
}

impl Plugins {
    /// Another window: its clock starts anew, so values waiting for a plugin's answer would wait for long.
    pub(crate) fn open_in(&mut self) {
        self.pending.clear();
    }

    pub fn start(c: &Commands, logic: Arc<Logic>, planned: Planned, shown: &Shown) -> Self {
        let host = Arc::new(OnceLock::new());
        let drawings = Arc::new(Drawings::default());
        let wake = shown.clone();
        let outside = Outside {
            hub: c.hub.clone(),
            logic,
            planned,
            drawings: drawings.clone(),
            wake: Box::new(move || wake.request_repaint()),
        };
        let ready = host.clone();
        let acts = host::start(mcs_plugin::paths::home(), outside, move |h| drop(ready.set(h)));
        // For the panels: their names and what they are.
        let _ = acts.send(Box::new(|_| Ok(())));
        Self {
            host,
            acts: Some(acts),
            drawings,
            selected: None,
            problem: None,
            picking: Job::default(),
            editor: Editor::default(),
            pending: HashMap::new(),
            shown: None,
        }
    }

    /// What plugins draw on the maps, for the maps.
    pub fn drawings(&self) -> Arc<Drawings> {
        self.drawings.clone()
    }

    /// Every frame, whichever screen shows.
    pub fn poll(&mut self, _env: Env<'_>, ctx: &egui::Context) {
        if let Some(h) = self.host.get() {
            for url in std::mem::take(&mut *lock(&h.to_open)) {
                // On this PC: not an outside link (mcs_pages::links).
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
        if let Some(Ok(Some(dir))) = self.picking.take() {
            self.act(move |h| {
                let info = h.registry.add(&dir)?;
                h.show_added(&info.dir);
                Ok(())
            });
        }
    }

    /// The window closes.
    pub fn stop(&mut self) {
        self.acts = None;
        if let Some(h) = self.host.get() {
            h.stop();
        }
    }

    fn act(&mut self, f: impl FnOnce(&Arc<Host>) -> Result<(), String> + Send + 'static) {
        self.problem = None;
        if let Some(a) = &self.acts {
            let _ = a.send(Box::new(f));
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, _env: Env<'_>) {
        let now = Instant::now();
        if self.shown.replace(now).is_none_or(|t| now - t > Duration::from_secs(2)) {
            self.act(|_| Ok(()));
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        let Some(host) = self.host.get().cloned() else { return };
        if let Some(dir) = host.take_added() {
            self.selected = Some(dir);
        }
        let listed = host.listed();
        let plugins = listed.plugins.clone();
        let current = plugins.iter().find(|p| Some(&p.dir) == self.selected.as_ref()).or(plugins.first());

        let all = ui.available_rect_before_wrap();
        let (nav, body) = all.split_left_right_at_x(all.left() + NAV_WIDTH);
        let t = theme::of(ui.ctx());
        ui.painter().rect_filled(nav, 0.0, t.bg_panel);
        ui.painter().vline(nav.right(), nav.y_range(), Stroke::new(1.0, t.border));
        ui.scope_builder(UiBuilder::new().id_salt("nav").max_rect(nav.shrink2(vec2(8.0, 10.0))), |ui| {
            self.nav(ui, t, &host, &plugins, current, listed.loaded);
        });
        ui.scope_builder(UiBuilder::new().id_salt("body").max_rect(body), |ui| {
            // Each plugin's page scrolls by itself.
            let tag = current.map(|p| p.dir.clone());
            ScrollArea::vertical().id_salt(tag).auto_shrink(false).show(ui, |ui| {
                Frame::new().inner_margin(Margin::symmetric(20, 14)).show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(BODY_WIDTH - 40.0));
                    if let Some(p) = self.problem.as_ref().or(listed.problem.as_ref()) {
                        ui.add(Label::new(RichText::new(p).color(t.danger_text)).wrap());
                        ui.add_space(6.0);
                    }
                    match current {
                        Some(p) => self.detail(ui, t, &host, p),
                        None if listed.loaded => about(ui, &host),
                        None => {}
                    }
                });
            });
        });
    }

    fn nav(&mut self, ui: &mut Ui, t: Theme, host: &Host, plugins: &[PluginInfo], current: Option<&PluginInfo>, loaded: bool) {
        ui.label(RichText::new(tr!("PLUGINS")).font(theme::bold(11.0)).color(t.text_muted));
        let wide = vec2(ui.available_width(), 26.0);
        let hint = tr!("A plugin you add is turned on: only add programs you trust");
        let add = ui.add_enabled(!self.picking.busy(), Button::new(tr!("Add plugin folder…")).min_size(wide));
        if add.on_hover_text(hint).clicked() {
            self.picking.start(ui.ctx(), "plugin folder", || {
                Ok(mcs_platform::FileDialog::new()
                    .set_title(mcs_ui::bidi::unmarked(tr!("The plugin's folder (with its mcs-plugin.json)")))
                    .pick_folder())
            });
        }
        ui.add_space(4.0);
        let room = (ui.available_height() - 34.0).max(40.0);
        ScrollArea::vertical().max_height(room).auto_shrink([false, false]).show(ui, |ui| {
            for p in plugins {
                let on = current.is_some_and(|c| c.dir == p.dir);
                let id = p.manifest.as_ref().map_or("", |m| &m.id);
                let running = lock(&host.shown).get(id).is_some_and(|s| s.state == State::Running);
                if nav_item(ui, t, p, on, running) {
                    self.selected = Some(p.dir.clone());
                }
            }
            if loaded && plugins.is_empty() {
                widgets::small(ui, tr!("No plugins yet."));
            }
        });
        let refresh = ui.add(Button::new(tr!("Refresh")).min_size(wide));
        if refresh.on_hover_text(tr!("Read every plugin's mcs-plugin.json again")).clicked() {
            self.act(|_| Ok(()));
        }
    }

    fn detail(&mut self, ui: &mut Ui, t: Theme, host: &Arc<Host>, p: &PluginInfo) {
        let m = p.manifest.as_ref();
        ui.horizontal(|ui| {
            ui.label(RichText::new(m.map_or(p.dir.as_str(), |m| &m.name)).font(theme::bold(14.0)));
            if let Some(m) = m.filter(|m| !m.version.is_empty()) {
                ui.label(RichText::new(&m.version).color(t.text_muted));
            }
            let mut on = p.enabled;
            let b = ui.checkbox(&mut on, tr!("Turned on"));
            if b.on_hover_text(tr!("A plugin that is off can't run")).clicked() {
                let dir = p.dir.clone();
                self.act(move |h| {
                    if !on {
                        h.close_in(&dir);
                    }
                    h.registry.set_enabled(Path::new(&dir), on)
                });
            }
            let hint = tr!("Take it off the list (its folder stays as it is)");
            if !p.installed && ui.button(tr!("Remove from list")).on_hover_text(hint).clicked() {
                let dir = p.dir.clone();
                self.act(move |h| {
                    h.close_in(&dir);
                    h.registry.remove(Path::new(&dir))
                });
            }
        });
        if let Some(e) = &p.error {
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(e).color(t.danger_text)).wrap());
        }
        let Some(m) = m else { return };
        if !m.description.is_empty() {
            ui.add_space(4.0);
            ui.add(Label::new(&m.description).wrap());
        }
        ui.add_space(8.0);
        facts(ui, t, p, m);
        if matches!(m.ui, Some(PluginUi::Window {} | PluginUi::Browser { .. })) {
            ui.add_space(6.0);
            ui.horizontal(|ui| self.open_buttons(ui, t, host, p, m));
        }
        if !m.params.is_empty() {
            section(ui, tr!("Settings"));
            match self.editor.ui(ui, &p.dir, &m.params, &p.values) {
                Some(Ok(values)) => {
                    let dir = p.dir.clone();
                    self.act(move |h| h.registry.set_values(Path::new(&dir), values));
                }
                Some(Err(e)) => self.problem = Some(e),
                None => {}
            }
        }
        if !m.permissions.is_empty() {
            self.permissions(ui, p, &m.permissions);
        }
        if m.service.is_some() {
            self.service(ui, t, host, p, &m.id);
        }
        if m.has_run() {
            self.run(ui, t, host, p, &m.id);
        }
    }

    /// What it asks for, each granted by the user; it is refused the rest.
    fn permissions(&mut self, ui: &mut Ui, p: &PluginInfo, asked: &[PluginPermission]) {
        section(ui, tr!("Permissions"));
        small_wrapped(
            ui,
            tr!("What it asks for. Its service is refused what isn't ticked; a change stops its service."),
        );
        for &perm in asked {
            let (label, hint) = permission(perm);
            let has = p.granted.contains(&perm);
            if tick(ui, 0.0, has, label, hint, "") {
                let granted = asked
                    .iter()
                    .copied()
                    .filter(|a| if *a == perm { !has } else { p.granted.contains(a) })
                    .collect();
                let dir = p.dir.clone();
                self.act(move |h| {
                    h.stop_service_in(&dir);
                    h.registry.set_granted(Path::new(&dir), granted)
                });
            }
        }
        if !p.granted.contains(&PluginPermission::Command) {
            return;
        }
        let on = p.send_without_asking;
        let clicked = tick(
            ui,
            32.0,
            on,
            tr!("Send without asking"),
            tr!("its commands go straight to the vehicle while it is disarmed (arm and disarm still ask)"),
            tr!("Only for a plugin you trust: its commands reach the vehicle without a question"),
        );
        if clicked {
            let dir = p.dir.clone();
            self.act(move |h| h.registry.set_send_without_asking(Path::new(&dir), !on));
        }
        if !on {
            return;
        }
        let armed = p.send_without_asking_armed;
        let clicked = tick(
            ui,
            64.0,
            armed,
            tr!("…also while armed"),
            tr!("in flight too; unticked, each command asks you while the vehicle is armed"),
            tr!("Only for a plugin you trust in flight: its commands reach the armed vehicle without a question"),
        );
        if clicked {
            let dir = p.dir.clone();
            self.act(move |h| h.registry.set_send_without_asking_armed(Path::new(&dir), !armed));
        }
    }

    /// Start, Stop and how it is: the same on the page and in a panel.
    fn service_buttons(&mut self, ui: &mut Ui, t: Theme, host: &Host, p: &PluginInfo, id: &str) {
        let now = lock(&host.shown).get(id).cloned();
        let running = now.as_ref().is_some_and(|s| s.state == State::Running);
        let usable = p.enabled && p.error.is_none();
        if ui.add_enabled(usable && !running, Button::new(tr!("start the service" => "Start"))).clicked() {
            let id = id.to_string();
            self.act(move |h| service::start(h, &id));
        }
        if ui.add_enabled(running, Button::new(tr!("stop the service" => "Stop"))).clicked() {
            let id = id.to_string();
            self.act(move |h| {
                service::stop(h, &id);
                Ok(())
            });
        }
        let text = match &now {
            None => tr!("service state" => "Not started"),
            Some(s) if !s.status.is_empty() => &s.status,
            Some(_) if running => tr!("service state" => "Running"),
            Some(_) => tr!("service state" => "Stopped"),
        };
        status(ui, t, text, now.as_ref().is_some_and(|s| s.state == State::Failed));
    }

    fn service(&mut self, ui: &mut Ui, t: Theme, host: &Host, p: &PluginInfo, id: &str) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("a plugin's background service" => "Service")).font(theme::bold(14.0)));
            self.service_buttons(ui, t, host, p, id);
        });
        let hint = tr!("Started a few seconds after MCS opens, while the plugin is turned on");
        if tick(
            ui,
            0.0,
            p.autostart,
            tr!("Start with MCS"),
            tr!("runs beside MCS from when it opens until it closes"),
            hint,
        ) {
            let (dir, on) = (p.dir.clone(), !p.autostart);
            self.act(move |h| h.registry.set_autostart(Path::new(&dir), on));
        }
    }

    /// Run now, Cancel and how it went: the same on the page and in a panel.
    fn run_buttons(&mut self, ui: &mut Ui, t: Theme, host: &Host, p: &PluginInfo, id: &str) {
        let run = lock(&host.runs).get(id).cloned().unwrap_or_default();
        let can = p.enabled && p.error.is_none() && !run.running;
        if ui.add_enabled(can, Button::new(tr!("Run now"))).clicked() {
            let id = id.to_string();
            self.act(move |h| run::start(h, &id));
        }
        if ui.add_enabled(run.running, Button::new(tr!("Cancel"))).clicked() {
            run::cancel(host, id);
        }
        status(ui, t, &run.status, run.failed);
    }

    fn run(&mut self, ui: &mut Ui, t: Theme, host: &Host, p: &PluginInfo, id: &str) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("heading: running the plugin" => "Run")).font(theme::bold(14.0)));
            self.run_buttons(ui, t, host, p, id);
        });
        let run = lock(&host.runs).get(id).cloned().unwrap_or_default();
        ui.add_space(4.0);
        let frame = Frame::new()
            .fill(t.bg_input)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(3.0)
            .inner_margin(6.0);
        frame.show(ui, |ui| {
            let log = ScrollArea::vertical().id_salt("log").max_height(LOG_HEIGHT).min_scrolled_height(LOG_HEIGHT);
            log.auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if run.log.is_empty() {
                    widgets::muted(ui, tr!("The last run's output shows here."));
                }
                for l in run.log.iter() {
                    log_line(ui, t, l);
                }
            });
        });
    }
}

fn log_line(ui: &mut Ui, t: Theme, l: &run::Line) {
    let color = match l.by {
        By::Out => t.text,
        By::Err => t.warn,
        By::Mcs => t.accent,
    };
    let font = FontId::monospace(11.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(&l.at, 0.0, egui::TextFormat::simple(font.clone(), t.text_muted));
    job.append(&l.text, 8.0, egui::TextFormat::simple(font, color));
    ui.add(Label::new(job).wrap());
}

/// The latest word on the rest of the line, cut to it.
fn status(ui: &mut Ui, t: Theme, text: &str, failed: bool) {
    let color = if failed { t.danger_text } else { t.text_muted };
    let line = text.lines().next().unwrap_or_default();
    ui.add(Label::new(RichText::new(line).color(color)).truncate()).on_hover_text(text);
}

pub(super) fn small_wrapped(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    ui.add(Label::new(RichText::new(text).color(color).small()).selectable(false).wrap());
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.separator();
    ui.label(RichText::new(title).font(theme::bold(13.0)));
    ui.add_space(2.0);
}

/// A checkbox, its name and what it means, as one row to click.
fn tick(ui: &mut Ui, indent: f32, mut on: bool, label: &str, hint: &str, tooltip: &str) -> bool {
    ui.horizontal(|ui| {
        ui.add_space(indent);
        let mut clicked = ui.checkbox(&mut on, "").clicked();
        let (r, response) = ui.allocate_exact_size(vec2(200.0, ui.spacing().interact_size.y), Sense::click());
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, font, theme::of(ui.ctx()).text);
        clicked |= response.clicked();
        if !tooltip.is_empty() {
            response.on_hover_text(tooltip);
        }
        small_wrapped(ui, hint);
        clicked
    })
    .inner
}

fn nav_item(ui: &mut Ui, t: Theme, p: &PluginInfo, on: bool, running: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let painter = ui.painter().with_clip_rect(r.shrink2(vec2(1.0, 0.0)));
    if on {
        ui.painter()
            .rect(r, 4.0, t.accent.gamma_multiply(0.1), Stroke::new(1.0, t.accent_dim), egui::StrokeKind::Inside);
    } else if response.hovered() {
        ui.painter().rect_filled(r, 4.0, t.text.gamma_multiply(0.06));
    }
    let line = |y: f32, text: &str, font: FontId, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 20.0);
        let g = painter.layout_job(job);
        painter.galley(r.min + vec2(10.0, y), g, color);
    };
    let m = p.manifest.as_ref();
    line(6.0, m.map_or(tr!("(no manifest)"), |m| &m.name), theme::bold(t.font_size), t.text);
    let state = match (&p.error, p.enabled) {
        (Some(_), _) => tr!("plugin state" => "Problem"),
        (None, true) => tr!("plugin state" => "On"),
        (None, false) => tr!("plugin state" => "Off"),
    };
    let parts = [
        m.map_or("", |m| &m.version),
        state,
        if running { tr!("plugin state" => "running") } else { "" },
        if p.installed { tr!("plugin state" => "installed") } else { "" },
    ];
    let parts: Vec<_> = parts.into_iter().filter(|s| !s.is_empty()).collect();
    let color = if p.error.is_some() { t.danger_text } else { t.text_muted };
    line(24.0, &parts.join(" · "), FontId::proportional(11.0), color);
    response.on_hover_text(&p.dir).clicked()
}

fn facts(ui: &mut Ui, t: Theme, p: &PluginInfo, m: &PluginManifest) {
    let mono = |s: String| RichText::new(s).monospace();
    let row = |ui: &mut Ui, name: &str, text: RichText| {
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(110.0, 17.0), Sense::hover());
            let font = egui::TextStyle::Body.resolve(ui.style());
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, font, t.text_muted);
            ui.add(Label::new(text).wrap());
        });
    };
    row(
        ui,
        tr!("Folder"),
        mono(if p.installed { tr!("{dir} (installed)", dir = p.dir) } else { p.dir.clone() }),
    );
    row(ui, tr!("Program"), mono(p.exe.clone().unwrap_or_else(|| m.exe.clone())));
    let gets: Vec<_> = m.inputs.iter().map(|i| input(*i)).collect();
    row(
        ui,
        tr!("Gets"),
        if gets.is_empty() {
            tr!("nothing from MCS").into()
        } else {
            gets.join("; ").into()
        },
    );
    let shown = match &m.ui {
        Some(PluginUi::Panel {}) => tr!("a Plugin panel: add one to any screen, under Mission in a tab bar's menu (▾)"),
        Some(PluginUi::Window {}) => tr!("a window of its own, outside MCS"),
        Some(PluginUi::Browser { .. }) => tr!("your browser, from this PC only"),
        None => tr!("here, and what it draws on the maps"),
    };
    row(ui, tr!("where a plugin is seen" => "Shown in"), shown.into());
    row(
        ui,
        tr!("Time limit"),
        if m.service.is_some() {
            tr!("{timeout} s a run (its service has none)", timeout = m.timeout_s)
        } else {
            format!("{} s", m.timeout_s)
        }
        .into(),
    );
}

/// What a plugin gets, in words.
fn input(i: PluginInput) -> &'static str {
    match i {
        PluginInput::Mission => tr!("the mission (MISSION screen, unsaved edits included)"),
        PluginInput::Terrain => tr!("SRTM terrain around the mission (downloaded first while the maps are online)"),
    }
}

fn permission(p: PluginPermission) -> (&'static str, &'static str) {
    match p {
        PluginPermission::Telemetry => (
            tr!("Vehicle telemetry"),
            tr!("every vehicle's position, attitude, speeds and state, up to 10 times a second"),
        ),
        PluginPermission::Mission => (
            tr!("Mission (MISSION screen)"),
            tr!("the mission on the MISSION screen as you edit it (unsaved edits included)"),
        ),
        PluginPermission::Map => (
            tr!("Draw on the maps"),
            tr!("shapes and markers on the MISSION and FLIGHT maps, markers you can drag"),
        ),
        PluginPermission::Command => (
            tr!("Send vehicle commands"),
            tr!("mode, RTL, waypoint, servo / relay, parameters, arm / disarm, the mission; asks you first unless ticked below"),
        ),
    }
}

fn about(ui: &mut Ui, host: &Host) {
    small_wrapped(
        ui,
        &tr!(
            "A plugin is a program outside MCS, in any language, described by an mcs-plugin.json in its folder. MCS runs it in its own process (no console window, low priority, stopped if it takes too long or when MCS closes). It is seen in a Plugin panel, a window of its own or your browser, as its author chose. A plugin you add is turned on: only add programs you trust. Plugins in {folder} are listed too, turned off until you turn them on.",
            folder = host.plugins_dir.display()
        ),
    );
}
