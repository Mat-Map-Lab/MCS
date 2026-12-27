//! SETTINGS > General (src/system/SystemSettings.tsx): what holds for the whole program.

use eframe::egui::{Button, ComboBox, RichText, Ui};
use mcs_ui::tr;
use mcs_vehicle::readouts::Quantity;

use super::link;
use super::logs::Logs;
use super::map_data::MapData;
use super::spoken;
use super::theme_page::ThemeSection;
use super::{Cx, Lent};
use crate::coords::{self, Format};
use crate::mission::analysis::CLEARANCE;
use crate::mission::terrain_legs::{CLEARANCE_M, CLEARANCE_MAX_M, clearance_of};
use crate::motion;
use crate::platform;
use crate::setup_screen::{Body, check, note, rule, section, section_with};
use crate::units::Input;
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

impl Body<Lent> for General {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        units_section(ui);
        planning(ui);
        if platform::edition() != platform::Edition::Planner {
            smoothing(ui);
        }
        if platform::DESKTOP {
            frame_rate(ui);
            link::connection(ui, &cx.commands.hub);
        }
        // The MCS that serves a page gives it its id.
        if !matches!(platform::edition(), platform::Edition::Planner | platform::Edition::Remote) {
            link::gcs_id(ui, cx);
        }
        if platform::DESKTOP {
            link::sleep(ui, cx);
            spoken::ui(ui);
            self.logs.ui(ui, &cx.commands.hub);
        }
        self.map.ui(ui);
        self.theme.ui(ui);
    }
}

/// How close to the ground a leg may come before the mission table and the graph mark it.
fn planning(ui: &mut Ui) {
    let u = units::of(ui.ctx());
    let shown = |m| u.format(Quantity::Alt, m, 0);
    section(ui, tr!("Mission planning"), |ui| {
        rule(ui);
        let control = |ui: &mut Ui| {
            let now = clearance_of(CLEARANCE.get());
            let mut m = now;
            Input::new(Quantity::Alt)
                .decimals(0)
                .range(0.0, CLEARANCE_MAX_M)
                .ui(ui, "terrain caution", &mut m);
            ui.label(u.label(Quantity::Alt));
            if m != now {
                CLEARANCE.set(&Some(m));
            }
            let b = Button::new(tr!("Default ({fallback})", fallback = shown(CLEARANCE_M)));
            if ui
                .add_enabled(now != CLEARANCE_M, b)
                .on_hover_text(tr!("Back to the default caution distance"))
                .clicked()
            {
                CLEARANCE.reset();
            }
        };
        let about = format!(
            "A leg closer to the terrain than this is marked yellow in the mission table, one into it red; the Mission Graph's clearance line. Terrain \
             has no towers or wires. 0: only legs into it. Up to {}.",
            shown(CLEARANCE_MAX_M)
        );
        row(ui, tr!("Terrain caution distance"), &about, control, "");
    });
}

fn smoothing(ui: &mut Ui) {
    section(ui, tr!("Motion smoothing"), |ui| {
        rule(ui);
        let mut on = motion::SMOOTHING.get();
        let about = "Vehicles on the maps (2D and 3D) and the HUD's flight path marker glide, with the position between messages estimated from \
                     the last speed and turn rate. Untick to see each value as reported, in steps.";
        if check(ui, &mut on, tr!("Smooth vehicle motion between telemetry messages"), about) {
            motion::SMOOTHING.set(&on);
        }
    });
}

/// Not in a browser: it sets the pace there.
fn frame_rate(ui: &mut Ui) {
    section(ui, "Frame rate", |ui| {
        rule(ui);
        let mut on = crate::LIMIT_FRAME_RATE.get();
        let about = "MCS draws no more frames per second than the display shows (vsync). Untick to draw as fast as the PC can while something \
                     moves: less delay, but more GPU load, heat and battery use, and the picture may tear.";
        if check(ui, &mut on, "Limit the frame rate to the display's refresh rate", about) {
            crate::LIMIT_FRAME_RATE.set(&on);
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
        if ui
            .button(tr!("Reset to metric"))
            .on_hover_text(tr!("Meters and meters per second everywhere"))
            .clicked()
        {
            units::reset();
        }
    };
    section_with(ui, tr!("Units"), reset, |ui| {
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
        let about = format!("Maps, mission table, Fly To Here, SIMULATE start (e.g. {example})");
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
        row(ui, tr!("Position"), &about, control, "");
    });
}
