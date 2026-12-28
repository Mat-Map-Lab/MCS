//! The MAVLink system id MCS sends with (src/system/GcsSysidSetting.tsx): one editor for
//! SETTINGS and VEHICLE > Failsafes.

use egui::{self, RichText, Ui, vec2};
use mcs_ui::tr;
use mcs_vehicle::link::{gcs_sysid, set_gcs_sysid};

use mcs_pages::params::{View, number};
use mcs_platform::settings::Key;
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::theme;

const DEFAULT: u8 = 255;
const ID: Key<u8> = Key::new("conn.gcsSysid", || DEFAULT);

/// At start, before connecting.
pub fn apply_saved() {
    let id = Some(ID.get()).filter(|id| *id != 0).unwrap_or(DEFAULT);
    if let Err(e) = set_gcs_sysid(id) {
        log::warn!("ground station system id: {e}");
    }
}

/// The saved one isn't the one in use.
pub fn is_pending() -> bool {
    let id = ID.get();
    id != 0 && id != gcs_sysid()
}

/// Under a heading of its page. `live`: a link is open, so a change is confirmed first: a vehicle that counts the old id stops
/// counting MCS's heartbeats, and its GCS failsafe trips.
pub fn ui(ui: &mut Ui, p: &View, live: bool) {
    let t = theme::of(ui.ctx());
    let id = gcs_sysid();
    let at = ui.scope_id().with("gcs id");
    let mut text = ui.data(|d| d.get_temp::<String>(at)).unwrap_or_else(|| id.to_string());
    let new = ui
        .horizontal_wrapped(|ui| {
            let field = egui::TextEdit::singleline(&mut text).margin(vec2(5.0, 2.0));
            ui.add_sized([60.0, 22.0], field).on_hover_text(tr!("A whole number from 1 to 255"));
            let typed: Option<u8> = text.trim().parse().ok().filter(|n| *n != 0);
            let hint = if live {
                tr!("Send with this id from now on: the open link switches at once")
            } else {
                tr!("Send with this id from now on")
            };
            let mut new = None;
            for (label, to, hint) in [
                (tr!("Apply"), typed, hint),
                (tr!("button: back to the default value" => "Default"), Some(DEFAULT), tr!("Back to 255")),
            ] {
                let ask = Confirm {
                    id: at.with((label, to)),
                    label,
                    question: tr!("Change id?"),
                    how: How::As("gcsSysid"),
                    fill: t.bg_raised,
                    border: t.border,
                    size: vec2(90.0, 24.0),
                };
                let clicked = ui.add_enabled_ui(to.is_some_and(|n| n != id), |ui| {
                    if live {
                        return ask.ui(ui, hint);
                    }
                    ui.add(egui::Button::new(label).min_size(vec2(90.0, 24.0))).on_hover_text(hint).clicked()
                });
                new = new.or(to.filter(|_| clicked.inner));
            }
            ui.label(tr!("MAVLink system id MCS sends with"));
            new
        })
        .inner;
    let about = tr!(
        "255 by default, as Mission Planner. Give each ground station on the same vehicle its own id. ArduPilot only takes joystick / RC \
                 overrides and counts GCS failsafe heartbeats from the id in its SYSID_MYGCS parameter (MAV_GCS_SYSID in newer firmware): change \
                 that to match. A change applies to an open link straight away."
    );
    ui.label(RichText::new(about).size(12.0).color(t.text_muted));
    if let Some(n) = new
        && set_gcs_sysid(n).is_ok()
    {
        ID.set(&n);
        text = n.to_string();
    }
    let id = gcs_sysid();
    ui.data_mut(|d| {
        if text == id.to_string() {
            d.remove::<String>(at);
        } else {
            d.insert_temp(at, text);
        }
    });

    let Some((of, theirs)) = p.list.of.zip(p.first(&["MAV_GCS_SYSID", "SYSID_MYGCS"])) else {
        return;
    };
    let (vehicle, name, value) = (of.sysid, &theirs.name, number(theirs.value, true));
    if theirs.value == f64::from(id) {
        ui.colored_label(t.accent, tr!("Vehicle {vehicle}: {param} is {value}, the same.", vehicle, param = name, value));
        return;
    }
    if let Some(high) = highest(p).filter(|h| (theirs.value..=*h).contains(&f64::from(id))) {
        let high = number(high, true);
        ui.colored_label(
            t.accent,
            tr!("Vehicle {vehicle}: it takes the GCS ids {value} to {high}, this one too.", vehicle, value, high),
        );
        return;
    }
    let mut text = tr!(
        "Vehicle {vehicle}: {param} is {value}, not {id}. It ignores this GCS's RC overrides, and its GCS failsafe doesn't count this GCS's heartbeats.",
        vehicle,
        param = name,
        value,
        id
    );
    if let Some(param) = enforced_by(p) {
        text.push(' ');
        text += &tr!(
            "Because of {param} it ignores everything this GCS sends, parameter writes too: set this id back to {value} to change them.",
            param,
            value
        );
    }
    ui.colored_label(t.warn, text);
}

/// ArduPilot 4.7 and newer takes a range of ids when MAV_GCS_SYSID_HI is above MAV_GCS_SYSID
/// (libraries/GCS_MAVLink/GCS.cpp, `sysid_is_gcs`).
fn highest(p: &View) -> Option<f64> {
    p.param("MAV_GCS_SYSID_HI").map(|h| h.value)
}

/// The parameter that makes the vehicle take MAVLink from its own GCS id only: SYSID_ENFORCE, in ArduPilot
/// 4.7 and newer bit 0 of MAV_OPTIONS (GCS.h, `Option::GCS_SYSID_ENFORCE`).
fn enforced_by(p: &View) -> Option<&'static str> {
    let is = |name: &str, on: fn(f64) -> bool| p.param(name).is_some_and(|e| on(e.value));
    if is("SYSID_ENFORCE", |v| v != 0.0) {
        return Some("SYSID_ENFORCE");
    }
    is("MAV_OPTIONS", |v| v as i64 & 1 != 0).then_some("MAV_OPTIONS")
}

#[cfg(test)]
mod tests {
    use crate::setup::bench::Bench;

    /// Whether the page says exactly this of a vehicle with these parameters.
    fn says(params: &str, text: &str) -> bool {
        let b = Bench::new(true, params);
        let p = b.params.view();
        let mut hand = mcs_ui::draw::testing::Hand::new(3000.0, 400.0);
        hand.frame(Vec::new(), &mut |ui| super::ui(ui, &p, false));
        hand.shows(text)
    }

    #[test]
    fn warns_when_the_vehicle_ignores_this_gcs() {
        let not = |param: &str| {
            format!("Vehicle 1: {param} is 200, not 255. It ignores this GCS's RC overrides, and its GCS failsafe doesn't count this GCS's heartbeats.")
        };
        let all =
            |param: &str| format!(" Because of {param} it ignores everything this GCS sends, parameter writes too: set this id back to 200 to change them.");
        let old = "SYSID_MYGCS 200\nSYSID_ENFORCE 1\n";
        assert!(says(old, &(not("SYSID_MYGCS") + &all("SYSID_ENFORCE"))));
        let new = "MAV_GCS_SYSID 200\nMAV_GCS_SYSID_HI 0\nMAV_OPTIONS 1\n";
        assert!(says(new, &(not("MAV_GCS_SYSID") + &all("MAV_OPTIONS"))));
        assert!(says("MAV_GCS_SYSID 200\nMAV_OPTIONS 2\n", &not("MAV_GCS_SYSID")), "another option");
        let range = "MAV_GCS_SYSID 200\nMAV_GCS_SYSID_HI 255\nMAV_OPTIONS 1\n";
        assert!(says(range, "Vehicle 1: it takes the GCS ids 200 to 255, this one too."));
    }
}
