//! SETTINGS > General > Telemetry logs (src/system/TlogSetting.tsx).

use mcs_ui::tr;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use eframe::egui::{Button, Key as K, TextEdit, TextStyle, Ui};
use mcs_vehicle::hub::Hub;

use crate::connection::away;
use crate::platform::reveal;
use crate::setup_screen::{Level, check, note, section, status};
use crate::tlog::{self, DIR, RECORD};

#[derive(Default)]
pub struct Logs {
    /// What is typed of the folder.
    draft: Option<String>,
    picking: Option<Receiver<Option<PathBuf>>>,
    showing: Option<Receiver<bool>>,
    /// The folder couldn't be shown.
    missing: bool,
}

impl Logs {
    pub fn ui(&mut self, ui: &mut Ui, hub: &Hub) {
        section(ui, tr!("Telemetry logs"), |ui| {
            let mut on = RECORD.get();
            let about = tr!(
                "Every MAVLink message to and from the vehicle, as Mission Planner records them (either program plays the other's logs). Each connection gets its own file, named by the time it started, filed under the vehicle type and system id (e.g. QUADROTOR\\1\\) when the connection closes; a connection that heard no vehicle leaves no file. Play them back on REVIEW > Log Playback. Applies from the next connection."
            );
            if check(ui, &mut on, tr!("Record a telemetry log (.tlog) while connected"), about) {
                RECORD.set(&on);
                tlog::apply(hub);
            }
            let recording = hub.recording();
            self.folder(ui, hub, recording.clone());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                if self.missing {
                    status(ui, Level::Warn, tr!("The folder doesn't exist yet (it is made with the first log)"));
                } else if let Some(path) = recording {
                    status(ui, Level::Ok, &tr!("Recording now: {recording}", recording = path.display()));
                } else if on {
                    note(ui, &tr!("Logs go to {folder}", folder = tlog::folder().display()));
                } else {
                    note(ui, tr!("Not recording."));
                }
            });
        });
    }

    fn choose(&mut self, hub: &Hub, dir: &str) {
        (self.draft, self.missing) = (None, false);
        DIR.set(&dir.trim().into());
        tlog::apply(hub);
    }

    fn folder(&mut self, ui: &mut Ui, hub: &Hub, recording: Option<PathBuf>) {
        if let Some(Ok(dir)) = self.picking.as_ref().map(Receiver::try_recv) {
            self.picking = None;
            if let Some(dir) = dir {
                self.choose(hub, &dir.display().to_string());
            }
        }
        if let Some(Ok(shown)) = self.showing.as_ref().map(Receiver::try_recv) {
            (self.showing, self.missing) = (None, !shown);
        }
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            let saved = DIR.get();
            let mut text = self.draft.clone().unwrap_or_else(|| saved.clone());
            let r = ui.add(
                TextEdit::singleline(&mut text)
                    .font(TextStyle::Monospace)
                    .desired_width(400.0)
                    .hint_text(tlog::default_dir().display().to_string()),
            );
            let r = r.on_hover_text(tr!("Folder for telemetry logs (empty: the default, Documents\\MCS\\logs)"));
            if r.changed() {
                self.draft = Some(text);
            }
            if r.lost_focus()
                && let Some(typed) = self.draft.take()
                && typed.trim() != saved.trim()
                && !ui.input(|i| i.key_pressed(K::Escape))
            {
                self.choose(hub, &typed);
            }
            if ui.add_enabled(self.picking.is_none(), Button::new(tr!("Browse…"))).clicked() {
                let at = tlog::folder();
                self.picking = Some(away(ui.ctx(), move || crate::platform::FileDialog::new().set_directory(at).pick_folder()));
            }
            let default = ui.add_enabled(!saved.is_empty(), Button::new(tr!("button: back to the default" => "Default")));
            if default.on_hover_text(tr!("Back to Documents\\MCS\\logs")).clicked() {
                self.choose(hub, "");
            }
            if ui.add_enabled(self.showing.is_none(), Button::new(tr!("Show"))).clicked() {
                let target = recording.unwrap_or_else(tlog::folder);
                self.showing = Some(away(ui.ctx(), move || reveal(&target).is_ok()));
            }
        });
    }
}
