//! Fly To Here (src/panels/map/FlyTo.tsx): send the vehicle to a point in Guided.

use mcs_ui::i18n::Msg;
use mcs_ui::tr;
use std::time::Instant;

use eframe::egui::{self, Ui};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::readouts::Quantity;
use mcs_vehicle::vehicle::VehicleState;

use super::guided::{Target, Targets};
use super::{MapCx, MapUi};
use crate::actions::{Commands, FRAMES, WATCHES};
use crate::button_color::Look;
use crate::confirm::{Confirm, How, Risky};
use crate::plan::RELATIVE;
use crate::settings::Key;
use crate::theme;
use crate::units;

/// The altitude frame the window starts with, as the Waypoints panel's.
const DEFAULT_FRAME: Key<u8> = Key::new("plan.defaultFrame", || RELATIVE);

fn frame_name(frame: u8) -> Msg {
    FRAMES.iter().find(|f| f.0 == frame).map_or(Msg::as_is("?"), |f| f.1)
}

/// Why the vehicle can't be sent somewhere now.
pub fn blocked(v: Option<&VehicleState>) -> Option<&'static str> {
    match v {
        _ if mcs_vehicle::page_link::only_watches() => Some(WATCHES.tr()),
        None => Some(tr!("No vehicle selected")),
        Some(v) if !v.connected => Some(tr!("The vehicle isn't connected")),
        Some(v) if matches!(v.firmware, Firmware::Px4 | Firmware::Unknown) => Some(tr!("Fly To Here works with ArduPilot vehicles only for now")),
        _ => None,
    }
}

/// `alt`: meters in `frame`.
pub fn fly_to(ctx: &egui::Context, c: &Commands, targets: &Targets, sysid: u8, (lat, lon): (f64, f64), alt: f32, frame: u8) {
    let u = units::of(ctx);
    let what = format!(
        "Fly to {} at {} ({}), Guided",
        u.position(lat, lon, 6),
        u.format(Quantity::Alt, alt, 0),
        frame_name(frame).english()
    );
    let (transfer, targets, ctx) = (c.transfer.clone(), targets.clone(), ctx.clone());
    c.run_async(what, move |hub| async move {
        // Now or not at all: a point sent minutes later would be a surprise.
        let _one = transfer.try_lock().map_err(|_| "a mission is being read or written")?;
        let mode = mcs_vehicle::mission::fly_to_async(&hub, sysid, lat, lon, alt, frame).await?;
        let t = Target {
            lat,
            lon,
            alt,
            frame,
            mode,
            sent: Instant::now(),
            seen: false,
        };
        targets.set(sysid, t);
        ctx.request_repaint();
        Ok(())
    });
}

impl MapUi {
    pub fn fly_items(&mut self, ui: &mut Ui, cx: &MapCx<'_>, targets: &Targets, at: (f64, f64)) {
        let why = blocked(cx.vehicle);
        let t = theme::of(ui.ctx());
        ui.add_enabled_ui(why.is_none(), |ui| {
            let sysid = cx.vehicle.map_or(0, |v| v.sysid);
            let go = Confirm {
                // For this vehicle and this point only.
                id: egui::Id::unique(("fly to here", sysid, at.0.to_bits(), at.1.to_bits())),
                label: tr!("Fly To Here"),
                question: tr!("Fly here? Click again"),
                how: How::As("flyToHere"),
                fill: t.accent_dim,
                border: t.accent,
                size: egui::vec2(ui.available_width(), 26.0),
            };
            let hint = why.unwrap_or(tr!("Switch to Guided and fly here at the current altitude, then hold here"));
            if go.ui(ui, hint)
                && let Some(v) = cx.vehicle
            {
                fly_to(ui.ctx(), cx.commands, targets, v.sysid, at, v.alt_rel, RELATIVE);
                ui.close();
            }
            let hint = why.unwrap_or(tr!("Switch to Guided and fly here at an altitude you choose, then hold here"));
            if ui.button(tr!("Fly To Here Alt…")).on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
                self.ask_alt = Some(AskAlt::new(at));
                ui.close();
            }
        });
    }
}

/// The window that asks for the altitude.
pub struct AskAlt {
    at: (f64, f64),
    frame: u8,
    /// Meters; None: nothing readable typed.
    alt: Option<f64>,
    /// The user typed: another frame no longer changes the number.
    typed: bool,
    opened: bool,
    focused: bool,
}

/// The vehicle's altitude in that frame, where MCS knows it.
fn altitude(v: Option<&VehicleState>, frame: u8) -> Option<f64> {
    match frame {
        RELATIVE => v.map(|v| f64::from(v.alt_rel)),
        crate::plan::ABSOLUTE => v.map(|v| f64::from(v.alt_msl)),
        _ => None,
    }
}

impl AskAlt {
    fn new(at: (f64, f64)) -> Self {
        let frame = DEFAULT_FRAME.get();
        Self {
            at,
            frame: if FRAMES.iter().any(|f| f.0 == frame) { frame } else { RELATIVE },
            alt: None,
            typed: false,
            opened: false,
            focused: false,
        }
    }

    /// False: closed.
    pub fn ui(&mut self, ctx: &egui::Context, cx: &MapCx<'_>, targets: &Targets) -> bool {
        let u = units::of(ctx);
        let whole = |a: Option<f64>| a.map(|a| u.to_si(Quantity::Alt, u.convert(Quantity::Alt, a).round()));
        if !self.opened {
            self.alt = whole(altitude(cx.vehicle, self.frame));
        }
        let why = blocked(cx.vehicle);
        let answer = egui::Modal::new(egui::Id::unique("fly to here alt")).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.label(egui::RichText::new(tr!("Fly To Here")).font(theme::bold(14.0)));
            ui.weak(u.position(self.at.0, self.at.1, 6));
            ui.add_space(4.0);
            let mut typing = false;
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                ui.label(tr!("Altitude"));
                let input = units::Input::new(Quantity::Alt).width(80.0);
                let r = input.ui_or_empty(ui, "fly alt", &mut self.alt);
                self.typed |= r.changed();
                // Counted once it is left, by the press on Fly.
                typing = r.has_focus();
                self.opened = true;
                if !self.focused {
                    r.request_focus();
                    crate::units::select_all(ctx, r.id);
                    self.focused = r.has_focus();
                }
                egui::ComboBox::from_id_salt("fly frame")
                    .selected_text(frame_name(self.frame).tr())
                    .show_ui(ui, |ui| {
                        for (id, name, _) in FRAMES {
                            if ui.selectable_value(&mut self.frame, id, name.tr()).changed() && !self.typed {
                                self.alt = whole(altitude(cx.vehicle, id));
                            }
                        }
                    });
            });
            let now = altitude(cx.vehicle, self.frame)
                .map(|a| {
                    tr!(
                        "Now: {alt} ({frame}).",
                        alt = u.format(Quantity::Alt, a, 0),
                        frame = frame_name(self.frame).tr()
                    ) + " "
                })
                .unwrap_or_default();
            ui.weak(format!("{now}{}", tr!("The vehicle switches to Guided, flies here and holds here.")));
            if let Some(why) = why {
                ui.colored_label(theme::of(ui.ctx()).warn, why);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = (self.alt.is_some() || typing) && why.is_none();
                let of = cx.vehicle.map(|v| v.sysid);
                let fly = Risky::new("flyToHereAlt", ("fly to here alt", of), tr!("button: fly to the point" => "Fly"))
                    .look(Look::primary(theme::of(ui.ctx())))
                    .size(egui::vec2(96.0, 26.0))
                    .pressed(enter);
                let hint = why.unwrap_or(if ready { "" } else { tr!("Type an altitude") });
                if ui.add_enabled_ui(ready, |ui| fly.ui(ui, hint)).inner
                    && let (Some(alt), Some(v)) = (self.alt, cx.vehicle)
                {
                    fly_to(ctx, cx.commands, targets, v.sysid, self.at, alt as f32, self.frame);
                    return true;
                }
                ui.add(egui::Button::new(tr!("Cancel")).min_size(egui::vec2(80.0, 26.0))).clicked()
            })
            .inner
        });
        !(answer.inner || answer.should_close())
    }
}
