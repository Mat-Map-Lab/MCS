//! About MCS (src/shell/AboutDialog.tsx).

use eframe::egui::{self, Context, Id, OpenUrl, RichText};

use crate::theme;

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

pub fn ui(ctx: &Context) {
    if !ctx.data(|d| d.get_temp(id())).unwrap_or(false) {
        return;
    }
    let shown = egui::Modal::new(id().with("dialog")).show(ctx, |ui| {
        ui.set_width(420.0);
        let t = theme::of(ui.ctx());
        ui.label(RichText::new("MCS - Mission Control System").font(theme::bold(18.0)));
        ui.label(RichText::new("Ground control station for ArduPilot and PX4 vehicles.").color(t.text_muted));
        ui.add_space(8.0);
        egui::Grid::new("about").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            let head = |s: &str| RichText::new(s.to_string()).color(t.text_muted);
            ui.label(head("Version"));
            ui.horizontal(|ui| {
                ui.label(format!("{VERSION} (native)"));
                match option_env!("MCS_COMMIT") {
                    Some(c) => link(ui, &format!("commit {}", c.get(..7).unwrap_or(c)), &format!("{REPO}/commit/{c}")),
                    None => {
                        ui.label(head("· commit unknown"));
                    }
                }
            });
            ui.end_row();
            ui.label(head("GitHub"));
            link(ui, REPO.trim_start_matches("https://"), REPO);
            ui.end_row();
            ui.label(head("Created by"));
            ui.horizontal(|ui| AUTHORS.iter().for_each(|a| link(ui, a, &format!("https://github.com/{a}"))));
            ui.end_row();
            ui.label(head("License"));
            link(ui, "GPL-3.0-or-later", &format!("{REPO}/blob/main/LICENSE"));
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.vertical_centered(|ui| ui.button("Close").clicked()).inner
    });
    if shown.inner || shown.should_close() {
        ctx.data_mut(|d| d.remove::<bool>(id()));
    }
}
