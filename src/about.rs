//! About MCS (src/shell/AboutDialog.tsx).

use eframe::egui::{self, Context, Id, OpenUrl, RichText};
use mcs_ui::tr;

use crate::job::Job;
use crate::platform::DESKTOP;
use crate::{sim, theme};

pub const REPO: &str = "https://github.com/Mat-Map-Lab/MCS";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const AUTHORS: [&str; 2] = ["f16v1per", "Mike111177"];

/// " (669ebe4)", when the build was told its commit.
pub fn commit() -> String {
    option_env!("MCS_COMMIT").map_or(String::new(), |c| format!(" ({})", c.get(..7).unwrap_or(c)))
}

fn id() -> Id {
    Id::unique("about")
}

pub fn open(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(id(), true));
}

fn link(ui: &mut egui::Ui, text: &str, url: &str) {
    if ui.link(text).on_hover_text(url).clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(url));
    }
}

/// Where the source of the Cygwin DLLs that come with this version is attached (scripts/fetch-sitl.mjs):
/// what its release is called, and its tag.
fn release(version: &str) -> (String, String) {
    if version.contains("-nightly.") {
        (tr!("MCS nightly release").into(), "nightly".into())
    } else {
        (tr!("MCS v{version} release", version), format!("v{version}"))
    }
}

#[derive(Default)]
pub struct About {
    /// The ArduPilot commits of the simulators that come with MCS. None: not looked up yet.
    simulators: Option<Vec<String>>,
    looking: Job<Vec<String>>,
}

impl About {
    pub fn ui(&mut self, ctx: &Context) {
        if !ctx.data(|d| d.get_temp(id())).unwrap_or(false) {
            return;
        }
        if let Some(found) = self.looking.take() {
            self.simulators = Some(found.unwrap_or_default());
        }
        if DESKTOP && self.simulators.is_none() && !self.looking.busy() {
            self.looking.start(ctx, "about", || Ok(sim::bundled_commits()));
        }
        let simulators = self.simulators.as_deref().unwrap_or_default();
        let shown = egui::Modal::new(id().with("dialog")).show(ctx, |ui| {
            ui.set_width(420.0);
            let t = theme::of(ui.ctx());
            ui.label(RichText::new("MCS - Mission Control System").font(theme::bold(18.0)));
            ui.label(RichText::new(tr!("Ground control station for ArduPilot and PX4 vehicles.")).color(t.text_muted));
            ui.add_space(8.0);
            egui::Grid::new("about").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                let head = |s: &str| RichText::new(s.to_string()).color(t.text_muted);
                ui.label(head(tr!("Version")));
                ui.horizontal(|ui| {
                    ui.label(VERSION);
                    match option_env!("MCS_COMMIT") {
                        Some(c) => {
                            link(ui, &tr!("commit {commit}", commit = c.get(..7).unwrap_or(c)), &format!("{REPO}/commit/{c}"));
                            if let Some(date) = option_env!("MCS_COMMIT_DATE") {
                                ui.label(head(&format!("({date})")));
                            }
                            if option_env!("MCS_LOCAL_CHANGES").is_some() {
                                ui.label(head(tr!("+ local changes")))
                                    .on_hover_text(tr!("Built with changes that weren't committed yet"));
                            }
                        }
                        None => {
                            ui.label(head(tr!("· commit unknown")));
                        }
                    }
                });
                ui.end_row();
                ui.label(head("GitHub"));
                link(ui, REPO.trim_start_matches("https://"), REPO);
                ui.end_row();
                // How MCS offers the source of the GPL and LGPL programs it comes with.
                if !simulators.is_empty() {
                    ui.label(head(tr!("Bundled simulators")));
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr!("ArduPilot source:"));
                            for c in simulators {
                                let url = format!("https://github.com/ArduPilot/ardupilot/tree/{c}");
                                link(ui, &tr!("commit {commit}", commit = c.get(..8).unwrap_or(c)), &url);
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr!("Cygwin runtime source:"));
                            let (name, tag) = release(VERSION);
                            link(ui, &name, &format!("{REPO}/releases/tag/{tag}"));
                        });
                        ui.label(head(tr!("Licenses: sitl\\NOTICE.txt in the program folder")));
                    });
                    ui.end_row();
                }
                ui.label(head(tr!("Created by")));
                ui.horizontal(|ui| AUTHORS.iter().for_each(|a| link(ui, a, &format!("https://github.com/{a}"))));
                ui.end_row();
                ui.label(head(tr!("License")));
                link(ui, "GPL-3.0-or-later", &format!("{REPO}/blob/main/LICENSE"));
                ui.end_row();
            });
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.button(tr!("Close")).clicked()).inner
        });
        if shown.inner || shown.should_close() {
            ctx.data_mut(|d| d.remove::<bool>(id()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As scripts/fetch-sitl.mjs names it in sitl\NOTICE.txt.
    #[test]
    fn the_cygwin_source_is_on_this_versions_release_or_the_nightly() {
        assert_eq!(release("0.11.0").1, "v0.11.0");
        assert_eq!(release("0.11.1-nightly.20261226").1, "nightly");
    }
}
