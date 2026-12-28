//! VEHICLE > Preflight check (src/vehicle/Preflight.tsx): on one page, what stops the vehicle
//! arming and what to look at before a flight. It only shows: nothing is set here.

use egui::{Align, Layout, RichText, Ui};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::status::{self, Get, Status};
use super::{battery, failsafe_flow, kit};
use crate::health::{self, Prearm, Vibe};
use mcs_pages::setup_screen::{self, Body, Cx, Level};
use mcs_ui::theme;

type Check = fn(Get) -> Status;

/// The pages with something to check, by id.
const CHECKED: [(&str, Msg, Check); 6] = [
    ("accel", msg!("Accelerometer"), status::accel),
    ("compass", msg!("Compass"), status::compass),
    ("radio", msg!("Radio Calibration"), status::radio),
    ("esc", msg!("ESC Calibration"), status::esc),
    ("failsafes", msg!("Failsafes"), failsafe_flow::summary),
    ("battery", msg!("Battery Monitor"), status::battery),
];

#[derive(Default)]
pub struct Preflight {
    prearm: Prearm,
    vibe: Vibe,
}

impl Body for Preflight {
    fn status(&self, cx: &Cx<'_>) -> Status {
        let checks = cx.vehicle.filter(|v| v.connected && !v.armed).and_then(|v| v.prearm_ok);
        let warns = CHECKED.iter().filter(|c| matches!(kit::mark(cx, c.2), Some((Level::Warn, _)))).count();
        let n = warns + usize::from(checks == Some(false));
        if n > 0 {
            return Some((Level::Warn, tr!("{n} to check", n)));
        }
        // Checks that didn't run count as passing: no reason to say they pass.
        let ran = cx.vehicle.is_some_and(|v| v.prearm_enabled == Some(true));
        checks.map(|_| match ran {
            true => (Level::Ok, tr!("Pre-arm checks pass").into()),
            false => (Level::Off, tr!("Pre-arm checks not run").into()),
        })
    }

    fn scrolls(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        kit::bar(ui, cx, tr!("setup checks"), kit::Writes::Never, |_| {});
        kit::scroll(ui, |ui| {
            kit::section(ui, tr!("Ready to arm"), |ui| {
                let page = self.prearm.ui(ui, cx.vehicle, cx.messages, &cx.commands.hub, cx.pages);
                cx.open = page.or(cx.open);
            });
            kit::section(ui, tr!("preflight section: the setup pages' statuses" => "Setup"), |ui| setup(ui, cx));
            let v = cx.vehicle;
            kit::columns_of(ui, 300.0, 10.0, 3, |ui, i| match i {
                0 => kit::section(ui, tr!("preflight section: batteries" => "Battery"), |ui| batteries(ui, cx)),
                1 => kit::section(ui, tr!("Vibration (m/s²)"), |ui| self.vibe.ui(ui, v)),
                _ => kit::section(ui, tr!("EKF status"), |ui| health::ekf(ui, v)),
            });
        });
    }
}

fn row(ui: &mut Ui, label: &str, body: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 24.0;
        let size = theme::of(ui.ctx()).font_size;
        let left = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout([150.0, 24.0].into(), left, |ui| {
            ui.set_min_width(150.0);
            ui.label(RichText::new(label).font(theme::semibold(size)));
        });
        body(ui);
    });
}

fn setup(ui: &mut Ui, cx: &mut Cx<'_>) {
    let mut any = false;
    for (id, label, of) in CHECKED {
        let Some((level, text)) = kit::mark(cx, of) else { continue };
        any = true;
        row(ui, label.tr(), |ui| {
            setup_screen::status(ui, level, &text);
            if !cx.pages.contains(&id) {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(tr!("button: open a setup page" => "Open ›"))
                    .on_hover_text(tr!("Open {label}", label = label.tr()))
                    .clicked()
                {
                    cx.open = Some(id);
                }
            });
        });
    }
    if !any {
        ui.weak(if cx.p.list.params.is_empty() {
            tr!("Read the parameters to check the setup.")
        } else if kit::are_its_own(cx.p) {
            tr!("Nothing to check in these parameters.")
        } else if cx.p.connected() {
            tr!("Setup not checked: these parameters weren't read from the connected vehicle. Refresh Params reads them.")
        } else {
            tr!("Setup not checked: connect the vehicle these parameters are from.")
        });
    }
}

fn batteries(ui: &mut Ui, cx: &Cx<'_>) {
    let mut all = cx.vehicle.map_or(Vec::new(), |v| v.batteries.clone());
    if all.is_empty() {
        all.extend(battery::reading(cx.vehicle, 0));
    }
    if all.is_empty() {
        ui.weak(tr!("No battery data received from the vehicle yet."));
    }
    for b in all {
        let has = [
            (b.voltage > 0.0).then(|| format!("{:.2} V", b.voltage)),
            b.remaining.map(|r| format!("{r} %")),
            b.current.map(|a| format!("{a:.1} A")),
        ];
        let text = has.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        row(ui, &tr!("Battery {n}", n = b.id + 1), |ui| {
            ui.label(if text.is_empty() { "–" } else { &text });
        });
    }
}
