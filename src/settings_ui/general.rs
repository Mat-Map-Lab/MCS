//! SETTINGS > General (src/system/SystemSettings.tsx): what holds for the whole program.

use eframe::egui::{ComboBox, RichText, Ui};
use mcs_vehicle::readouts::Quantity;

use super::link;
use super::logs::Logs;
use super::map_data::MapData;
use super::spoken;
use super::theme_page::ThemeSection;
use crate::coords::{self, Format};
use crate::motion;
use crate::platform;
use crate::setup_screen::{Body, Cx, check, note, rule, section, section_with};
use crate::{theme, units};

/// Name, where it is used, an example (SI) and its decimals.
const UNITS: [(Quantity, &str, &str, f64, usize); 5] = [
    (Quantity::Speed, "Speed", "Air and ground speed, wind, mission speed changes", 25.0, 1),
    (
        Quantity::Alt,
        "Altitude",
        "Altitudes on the HUD, readouts, mission / rally altitudes, SITL ground",
        120.0,
        0,
    ),
    (
        Quantity::Dist,
        "Distance",
        "Distance to waypoint / home, mission legs and length, map measuring",
        2500.0,
        0,
    ),
    (
        Quantity::Short,
        "Radius / short distance",
        "Loiter, acceptance and fence radii, crosstrack error, WP Radius",
        60.0,
        0,
    ),
    (Quantity::Vspeed, "Vertical speed", "Climb / descent rate", 2.5, 1),
];

#[derive(Default)]
pub struct General {
    logs: Logs,
    map: MapData,
    theme: ThemeSection,
}

impl Body for General {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        units_section(ui);
        if platform::edition() != platform::Edition::Planner {
            smoothing(ui);
        }
        if platform::DESKTOP {
            link::connection(ui, &cx.commands.hub);
            link::gcs_id(ui, cx);
            link::sleep(ui, cx);
            spoken::ui(ui);
            self.logs.ui(ui, &cx.commands.hub);
        }
        self.map.ui(ui);
        self.theme.ui(ui);
    }
}

fn smoothing(ui: &mut Ui) {
    section(ui, "Motion smoothing", |ui| {
        rule(ui);
        let mut on = motion::SMOOTHING.get();
        let about = "Vehicles on the maps (2D and 3D) and the HUD's flight path marker glide, with the position between messages estimated from \
                     the last speed and turn rate. Untick to see each value as reported, in steps.";
        if check(ui, &mut on, "Smooth vehicle motion between telemetry messages", about) {
            motion::SMOOTHING.set(&on);
        }
    });
}

/// A named row with its control and a remark at the right (the app's units table).
pub(super) fn row(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui), remark: &str) {
    let t = theme::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        let width = ui.available_width();
        ui.allocate_ui(eframe::egui::vec2(width - 380.0, 40.0), |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(width - 380.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(name).font(theme::semibold(t.font_size)));
                ui.label(RichText::new(about).size(12.0).color(t.text_muted));
            });
        });
        control(ui);
        ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| ui.weak(remark));
    });
    rule(ui);
}

fn units_section(ui: &mut Ui) {
    let u = units::of(ui.ctx());
    let reset = |ui: &mut Ui| {
        if ui.button("Reset to metric").on_hover_text("Meters and meters per second everywhere").clicked() {
            units::reset();
        }
    };
    section_with(ui, "Units", reset, |ui| {
        note(
            ui,
            "Used everywhere MCS shows or takes a value: FLIGHT, MISSION, the HUD and the maps. What is sent to the vehicle (missions, fences, rally \
             points, commands) is always in the vehicle's own units, meters and m/s, and parameters are never converted.",
        );
        ui.add_space(6.0);
        rule(ui);
        for (q, name, about, example, decimals) in UNITS {
            let chosen = u.unit(q);
            let control = |ui: &mut Ui| {
                ComboBox::from_id_salt(name).width(260.0).selected_text(chosen.name).show_ui(ui, |ui| {
                    for c in units::choices(q) {
                        if ui.selectable_label(c == chosen, c.name).clicked() {
                            units::choose(q, c);
                        }
                    }
                });
            };
            row(ui, name, about, control, &u.format(q, example, decimals));
        }
        let example = u.position(41.8594, -87.6085, 4);
        let about = format!("Maps, mission table, Fly To Here, SIM start (e.g. {example})");
        let control = |ui: &mut Ui| {
            ComboBox::from_id_salt("position")
                .width(260.0)
                .truncate()
                .selected_text(u.format.name())
                .show_ui(ui, |ui| {
                    for f in Format::ALL {
                        if ui.selectable_label(f == u.format, f.name()).clicked() {
                            coords::FORMAT.set(&f);
                        }
                    }
                });
        };
        row(ui, "Position", &about, control, "");
    });
}
