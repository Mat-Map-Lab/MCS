//! SETTINGS > General > Spoken alerts (src/system/SpokenAlertsSetting.tsx): what is read out, and in
//! which voice. Edited nowhere else.

use eframe::egui::{ComboBox, RichText, Slider, Ui};
use mcs_ui::tr;
use mcs_vehicle::readouts::Quantity;

use super::general::row;
use crate::setup_screen::{check, section_with};
use crate::speech::{self, Source};
use crate::spoken::{self, ALERTS, Alerts, VOICE};
use crate::theme;
use crate::units::{self, Input};

/// MAV_SEVERITY; -1: none.
const SEVERITIES: [(i8, &str); 6] = [
    (-1, "None"),
    (2, "Critical and worse"),
    (3, "Error and worse"),
    (4, "Warning and worse"),
    (5, "Notice and worse"),
    (6, "Info and worse"),
];

type Flag = (fn(&mut Alerts) -> &mut bool, &'static str, &'static str);

const FLAGS: [Flag; 7] = [
    (|s| &mut s.armed, "Armed / disarmed", "\"Armed\", \"Disarmed\""),
    (|s| &mut s.mode, "Flight mode changes", "\"Mode Loiter\""),
    (
        |s| &mut s.failsafe,
        "Failsafes",
        "The autopilot going into a failsafe (critical or emergency state), a fence breach, and any vehicle message about a failsafe",
    ),
    (
        |s| &mut s.battery,
        "Low battery",
        "When it falls to the levels below; again every minute while armed",
    ),
    (|s| &mut s.waypoint, "Waypoint reached", "\"Waypoint 3\""),
    (|s| &mut s.link, "Link lost / regained", "Heartbeats from a vehicle stop or come back"),
    (
        |s| &mut s.joystick,
        "Joystick off by itself",
        "The joystick was unplugged, the link was lost or one of its buttons turned it off (Joystick panel)",
    ),
];

pub fn ui(ui: &mut Ui) {
    let test = |ui: &mut Ui| {
        if ui
            .button(tr!("Test voice"))
            .on_hover_text(tr!("Say a sample line in the chosen voice"))
            .clicked()
        {
            speech::say(tr!("Mode Loiter. Battery low, 20 percent"), Source::Other);
        }
    };
    section_with(ui, tr!("Spoken alerts"), test, |ui| {
        let old = ALERTS.get();
        let mut s = old.clone();
        let about = tr!(
            "Said as they happen, for every connected vehicle (\"Vehicle 2, Armed\" when there is more than one). Not while a telemetry log is played back. Logic functions' \"Speak\" action is spoken either way."
        );
        check(ui, &mut s.enabled, tr!("Read out vehicle alerts"), about);
        ui.add_enabled_ui(s.enabled, |ui| {
            ui.indent("spoken", |ui| {
                for (of, name, about) in FLAGS {
                    check(ui, of(&mut s), name, about);
                }
            });
            numbers(ui, &mut s);
        });
        if s != old {
            ALERTS.set(&s);
        }
        voice(ui);
    });
}

fn numbers(ui: &mut Ui, s: &mut Alerts) {
    let severity = |ui: &mut Ui| {
        let now = SEVERITIES.iter().find(|c| c.0 == s.messages).map_or("", |c| c.1);
        ComboBox::from_id_salt("severity").width(260.0).selected_text(now).show_ui(ui, |ui| {
            for (n, name) in SEVERITIES {
                ui.selectable_value(&mut s.messages, n, name);
            }
        });
    };
    let about = tr!("Messages from the autopilot (as on the Messages tab) this severe or more; the same one at most once a minute");
    row(ui, tr!("Vehicle messages"), about, severity, "");
    let battery = |ui: &mut Ui| {
        ui.add_enabled_ui(s.battery, |ui| {
            ui.horizontal(|ui| {
                Input::plain()
                    .decimals(0)
                    .width(52.0)
                    .range(0.0, 100.0)
                    .ui(ui, "percent", &mut s.battery_percent);
                ui.weak("%");
                Input::plain().decimals(2).width(52.0).range(0.0, 100.0).ui(ui, "volts", &mut s.battery_voltage);
                ui.weak("V");
            });
        });
    };
    row(ui, tr!("Low battery at"), tr!("Percent left and / or volts; 0 turns that one off"), battery, "");
    let u = units::of(ui.ctx());
    let mut callout = |name, about, q, decimals, step: &mut f64| {
        let control = |ui: &mut Ui| {
            let mut m = Some(*step).filter(|s| *s > 0.0);
            let field = Input::new(q).decimals(decimals).width(72.0).range(0.0, 1e6).hint("Off");
            if field.ui_or_empty(ui, name, &mut m).changed() {
                *step = m.unwrap_or(0.0);
            }
            ui.weak(u.label(q));
        };
        row(ui, name, about, control, "");
    };
    let about = tr!("Altitude above home while armed (\"Altitude 400 feet\"); empty or 0: off");
    callout(tr!("Altitude callout every"), about, Quantity::Alt, 0, &mut s.alt_step);
    let about = tr!("Distance from home while armed (\"Distance 500 meters\"); empty or 0: off");
    callout(tr!("Distance callout every"), about, Quantity::Dist, 2, &mut s.dist_step);
}

fn voice(ui: &mut Ui) {
    let old = VOICE.get();
    let mut v = old.clone();
    let voices = |ui: &mut Ui| {
        let name = |n: &str| if n.is_empty() { "Default".to_string() } else { n.into() };
        ComboBox::from_id_salt("voice")
            .width(260.0)
            .truncate()
            .selected_text(name(&v.voice))
            .show_ui(ui, |ui| {
                for n in std::iter::once(String::new()).chain(speech::voices()) {
                    let text = name(&n);
                    ui.selectable_value(&mut v.voice, n, text);
                }
            });
    };
    row(ui, tr!("Voice"), "The voices installed in Windows", voices, "");
    let mut rate = f64::from(v.rate);
    let slider = |ui: &mut Ui| {
        ui.add(Slider::new(&mut rate, 0.5..=2.0).step_by(0.1).show_value(false));
        ui.label(RichText::new(format!("{rate:.1}×")).color(theme::of(ui.ctx()).text_muted));
    };
    row(ui, tr!("Speaking rate"), tr!("1 is normal"), slider, "");
    v.rate = rate as f32;
    if v != old {
        VOICE.set(&v);
        spoken::use_voice();
    }
}
