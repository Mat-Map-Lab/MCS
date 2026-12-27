//! The debugging panels: what is on the link, and what MCS logged.

pub mod frame_rate;
mod inspector;
mod log_panel;
pub mod report;
pub mod syslog;

use std::sync::{Arc, Once};

use eframe::egui::{self, FontData, FontFamily, FontId, Margin, Stroke, Ui};

use mcs_pages::copies::Copies;

use crate::actions::Commands;
use crate::dock::{Panel, Place, Screen};
use crate::settings::Key;
use crate::theme::Theme;

/// The inspector shows ground stations' messages too.
const GCS_TRAFFIC: Key<bool> = Key::new("debug.inspector.gcs", || false);
/// The least serious lines the System Log shows.
const LOG_LEVEL: Key<syslog::Level> = Key::new("debug.log.level", syslog::Level::default);

#[derive(Default)]
pub struct Debug {
    inspectors: Copies<inspector::InspectorPanel>,
    logs: Copies<log_panel::LogPanel>,
    pub report: report::Report,
}

impl Debug {
    /// What the panels closed kept goes.
    pub fn keep(&mut self, is_open: impl Fn(Panel, Screen, &str) -> bool) {
        self.inspectors.keep(|s, copy| is_open(Panel::Inspector, s, copy));
        self.logs.keep(|s, copy| is_open(Panel::SystemLog, s, copy));
    }

    pub fn inspector(&mut self, ui: &mut Ui, at: &Place, commands: &Commands) {
        let (panel, gcs) = (self.inspectors.of(at), GCS_TRAFFIC.at(&at.copy));
        whole_pane(ui, |ui| panel.ui(ui, &gcs, |open| commands.hub.inspector().snapshot(open)));
    }

    pub fn system_log(&mut self, ui: &mut Ui, at: &Place) {
        let (panel, least) = (self.logs.of(at), LOG_LEVEL.at(&at.copy));
        whole_pane(ui, |ui| panel.ui(ui, &least));
    }
}

/// These panels go up to the pane's edges: without the margin `App::panels` puts around a panel.
fn whole_pane(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let rect = ui.max_rect().expand(6.0).intersect(ui.clip_rect());
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// The app's `.panel-toolbar`: a row of controls over a line.
fn toolbar(ui: &mut Ui, t: Theme, add: impl FnOnce(&mut Ui)) {
    let r = egui::Frame::new().inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(add);
    });
    let r = r.response.rect;
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.border));
}

/// The browser's monospace font, from Windows; egui's own until it is read, or without it.
#[derive(Clone)]
struct Mono {
    normal: FontFamily,
    bold: FontFamily,
}

impl Mono {
    fn of(ctx: &egui::Context) -> Self {
        static READ: Once = Once::new();
        let names = ["consolas", "consolas-bold"].map(|n| FontFamily::Name(n.into()));
        if ctx.fonts(|f| names.iter().all(|n| f.definitions().families.contains_key(n))) {
            let [normal, bold] = names;
            return Self { normal, bold };
        }
        READ.call_once(|| {
            let ctx = ctx.clone();
            let read = move || {
                let Some(dir) = std::env::var_os("WINDIR").map(|d| std::path::PathBuf::from(d).join("Fonts")) else {
                    return;
                };
                let mut all = ctx.fonts(|f| f.definitions().clone());
                for (name, file) in [("consolas", "consola.ttf"), ("consolas-bold", "consolab.ttf")] {
                    let Ok(bytes) = std::fs::read(dir.join(file)) else { return };
                    all.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
                    let rest = all.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
                    let fonts = std::iter::once(name.to_string()).chain(rest).collect();
                    all.families.insert(FontFamily::Name(name.into()), fonts);
                }
                ctx.set_fonts(all);
                ctx.request_repaint();
            };
            if let Err(e) = crate::platform::spawn("mono-font", read) {
                log::warn!("monospace font not read: {e}");
            }
        });
        Self {
            normal: FontFamily::Monospace,
            bold: FontFamily::Monospace,
        }
    }

    fn at(&self, size: f32) -> FontId {
        FontId::new(size, self.normal.clone())
    }

    fn bold(&self, size: f32) -> FontId {
        FontId::new(size, self.bold.clone())
    }
}
