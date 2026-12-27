//! The questions of logic functions and plugins before they send something to the vehicle: over
//! every screen, oldest first, answered here or "don't send" when their time is up.

use egui::{self, Align, Align2, Color32, Id, Layout, RichText, Stroke, vec2};
use mcs_logic::runner::{Ask, AskFrom};
use mcs_ui::tr;

use mcs_ui::theme;

const WIDTH: f32 = 340.0;

/// The question answered just now.
pub fn ui(ctx: &egui::Context, asks: &[Ask]) -> Option<(u64, bool)> {
    if asks.is_empty() {
        return None;
    }
    let area = egui::Area::new(Id::unique("logic asks")).order(egui::Order::Foreground);
    area.anchor(Align2::RIGHT_BOTTOM, [-16.0, -40.0])
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            asks.iter().filter_map(|a| ui.push_id(a.id, |ui| one(ui, a)).inner).last()
        })
        .inner
}

fn one(ui: &mut egui::Ui, a: &Ask) -> Option<(u64, bool)> {
    let t = theme::of(ui.ctx());
    // Its own dark box: light text in any theme.
    let frame = egui::Frame::new().fill(Color32::from_rgb(0x2b, 0x2a, 0x20)).stroke(Stroke::new(1.0, t.warn));
    let shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    let frame = frame.corner_radius(6.0).shadow(shadow).inner_margin(egui::Margin::symmetric(14, 12));
    frame
        .show(ui, |ui| {
            ui.set_width(WIDTH - 28.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            let who = match a.from {
                AskFrom::Function => "Logic function",
                AskFrom::Plugin => tr!("panel name" => "Plugin"),
            };
            let title = format!("{who} \"{}\" wants to:", a.rule);
            ui.label(RichText::new(title).size(12.0).color(Color32::from_gray(0xb8)));
            let what = capitalized(&a.what);
            ui.label(RichText::new(what).font(theme::semibold(15.0)).color(Color32::from_gray(0xf0)));
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dont = egui::Button::new(tr!("Don't send ({left})", left = a.seconds_left)).min_size(vec2(118.0, 0.0));
                let dont = ui.add(dont).clicked();
                let send = ui
                    .add(theme::colored(
                        tr!("logic function question: send the command to the vehicle" => "Send"),
                        t.accent_dim,
                        t.accent,
                    ))
                    .clicked();
                (dont || send).then_some((a.id, send))
            })
            .inner
        })
        .inner
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}
