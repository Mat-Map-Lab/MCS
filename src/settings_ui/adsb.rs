//! SETTINGS > ADS-B traffic (src/layout/AdsbEditor.tsx): whether the Flight Maps show the aircraft
//! the vehicle's ADS-B receiver hears, how they look and which ones.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::time::Duration;

use eframe::egui::{self, Color32, ComboBox, RichText, Slider, Ui, vec2};
use mcs_vehicle::adsb::AdsbCategory as C;
use mcs_vehicle::readouts::Quantity;

use super::Cx;
use crate::map_ui::adsb::{self, AltFilter, DISPLAY, Display, GROUPS, Icon, Label, SIZES};
use crate::setup_screen::{check, note, section};
use crate::theme;
use crate::units::{self, Input};

const KEY: f32 = 92.0;
const HIDE_AFTER: [f32; 6] = [5.0, 10.0, 20.0, 30.0, 45.0, 60.0];
const ICONS: [(Icon, Msg); 4] = [
    (Icon::Type, msg!("By aircraft type")),
    (Icon::Plane, msg!("ADS-B icon style" => "Airplane")),
    (Icon::Arrow, msg!("ADS-B icon style" => "Arrow")),
    (Icon::Dot, msg!("ADS-B icon style" => "Dot")),
];
const LABELS: [(Label, Msg); 3] = [
    (Label::None, msg!("ADS-B label: no label" => "None")),
    (Label::Callsign, msg!("Callsign")),
    (Label::CallsignAlt, msg!("Callsign and altitude")),
];

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    let mut d = DISPLAY.get();
    let was = d.clone();
    let heard = cx.commands.hub.traffic();
    ui.ctx().request_repaint_after(Duration::from_secs(1));

    ui.horizontal(|ui| {
        check(ui, &mut d.show, tr!("Display on Flight Map"), tr!("Show ADS-B aircraft on every Flight Map"));
        let changed = d != Display::default();
        let hint = tr!("Every choice on this page back to its default");
        if ui.add_enabled(changed, egui::Button::new(tr!("All to defaults"))).on_hover_text(hint).clicked() {
            d = Display::default();
        }
    });
    // The rate parameters: https://ardupilot.org/copter/docs/common-ads-b-receiver.html
    note(
        ui,
        tr!(
            "Aircraft heard by the vehicle's ADS-B receiver (ArduPilot: ADSB_TYPE set, sent at the MAVn_ADSB rate, or SRn_ADSB in firmware 4.6 and earlier), drawn on the Flight Map and turned to their heading. Hover over one for its details."
        ),
    );
    let shown = if d.show { adsb::filter(&heard, cx.vehicle, &d).len() } else { 0 };
    let now = match heard.len() {
        0 => tr!("No aircraft heard now.").into(),
        n => tr!(
            "{n} aircraft heard now, {shownNow} shown with these choices." | "{n} aircraft heard now, {shownNow} shown with these choices." % n,
            shownNow = shown
        ),
    };
    ui.label(RichText::new(now).font(theme::bold(12.0)));
    ui.add_space(12.0);

    ui.add_enabled_ui(d.show, |ui| {
        section(ui, tr!("Icons"), |ui| icons(ui, &mut d));
        section(ui, tr!("Alerts"), |ui| alerts(ui, &mut d));
        section(ui, tr!("Which aircraft"), |ui| {
            if !cx.vehicle.is_some_and(|v| v.has_position) && (d.max_range.is_some() || d.alt_filter == AltFilter::Relative) {
                warn(
                    ui,
                    tr!("The selected vehicle has no position: distance and relative altitude don't filter until it has."),
                );
            }
            which(ui, &mut d);
            row(ui, tr!("Types"), |ui| {
                egui::Grid::new("types").num_columns(2).spacing(vec2(18.0, 4.0)).show(ui, |ui| {
                    for (i, g) in GROUPS.iter().enumerate() {
                        let mut on = d.shows(g.id);
                        let text = match heard.iter().filter(|a| adsb::group_of(a.category) == g.id).count() {
                            0 => g.label.tr().to_string(),
                            n => format!("{} {}", g.label.tr(), tr!("({n} now)", n)),
                        };
                        if ui.checkbox(&mut on, text).on_hover_text(g.hint.tr()).changed() {
                            d.groups.insert(g.id.into(), on);
                        }
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            });
            row(ui, tr!("Hide after"), |ui| {
                let list = ComboBox::from_id_salt("hide after").width(70.0).selected_text(format!("{} s", d.hide_after));
                let list = list.show_ui(ui, |ui| {
                    for n in HIDE_AFTER {
                        ui.selectable_value(&mut d.hide_after, n, format!("{n} s"));
                    }
                });
                list.response
                    .on_hover_text(tr!("A receiver stops reporting an aircraft it no longer hears; it is drawn faded after 10 s"));
                ui.weak(tr!("not heard"));
            });
        });
    });
    if d != was {
        DISPLAY.set(&d);
    }
}

fn row(ui: &mut Ui, name: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(KEY, 24.0), egui::Sense::hover());
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter()
            .text(r.left_center(), egui::Align2::LEFT_CENTER, name, font, ui.visuals().text_color());
        content(ui);
    });
    ui.add_space(4.0);
}

fn warn(ui: &mut Ui, text: &str) {
    ui.colored_label(theme::of(ui.ctx()).warn, text);
}

fn color(ui: &mut Ui, saved: &mut String, shown: Color32) {
    let mut c = shown;
    if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
        *saved = theme::to_hex(c);
    }
}

fn of<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: &mut T, all: &[(T, Msg)]) {
    let name = all.iter().find(|a| a.0 == *now).map_or("", |a| a.1.tr());
    ComboBox::from_id_salt(id).width(190.0).selected_text(name).show_ui(ui, |ui| {
        for (v, name) in all {
            ui.selectable_value(now, *v, name.tr());
        }
    });
}

fn icons(ui: &mut Ui, d: &mut Display) {
    let colors = d.colors();
    row(ui, tr!("Icon"), |ui| of(ui, "icon", &mut d.icon, &ICONS));
    row(ui, tr!("Size"), |ui| {
        ui.add(Slider::new(&mut d.size, SIZES).step_by(0.1).show_value(false))
            .on_hover_text(tr!("1 = about the size of the vehicle's own icon"));
        ui.label(format!("{:.1}×", d.size));
    });
    row(ui, tr!("Color"), |ui| color(ui, &mut d.color, colors[0]));
    row(ui, tr!("the text next to an aircraft" => "Label"), |ui| of(ui, "label", &mut d.label, &LABELS));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let all = [
            (C::Large, tr!("Airliner"), colors[0]),
            (C::Light, tr!("ADS-B aircraft type" => "Light"), colors[0]),
            (C::Rotorcraft, tr!("Helicopter"), colors[0]),
            (C::Glider, tr!("Glider"), colors[0]),
            (C::LighterThanAir, tr!("Balloon"), colors[0]),
            (C::Uav, tr!("Drone"), colors[0]),
            (C::Light, tr!("Alert"), colors[1]),
        ];
        let muted = theme::of(ui.ctx()).text_muted;
        for (category, name, color) in all {
            let (r, _) = ui.allocate_exact_size(vec2(68.0, 84.0), egui::Sense::hover());
            // Turned a little, as on the map.
            adsb::icon(ui.painter(), r.center_top() + vec2(0.0, 34.0), d, category, 45.0, color);
            let at = r.center_bottom();
            ui.painter()
                .text(at, egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(12.0), muted);
        }
    });
}

fn alerts(ui: &mut Ui, d: &mut Display) {
    note(
        ui,
        tr!("Drawn in the alert color: aircraft within both distances of the selected vehicle, and any aircraft squawking 7500, 7600 or 7700."),
    );
    let alert = d.colors()[1];
    row(ui, tr!("Alert color"), |ui| color(ui, &mut d.alert_color, alert));
    row(ui, tr!("Closer than"), |ui| {
        let r = Input::new(Quantity::Dist).decimals(2).range(0.0, 1e6);
        r.ui(ui, "alert distance", &mut d.alert_dist);
        unit(ui, Quantity::Dist, tr!("horizontally"));
    });
    row(ui, tr!("and within ±"), |ui| {
        let r = Input::new(Quantity::Alt).decimals(0).range(0.0, 1e5);
        r.ui(ui, "alert height", &mut d.alert_height);
        unit(ui, Quantity::Alt, tr!("of its altitude"));
    });
}

fn unit(ui: &mut Ui, q: Quantity, after: &str) {
    ui.label(units::of(ui.ctx()).label(q));
    ui.weak(after);
}

fn which(ui: &mut Ui, d: &mut Display) {
    let alt = || Input::new(Quantity::Alt).decimals(0);
    ui.horizontal(|ui| {
        let mut on = d.max_range.is_some();
        let r = ui
            .checkbox(&mut on, tr!("Only within"))
            .on_hover_text(tr!("Measured from the selected vehicle"));
        if r.changed() {
            d.max_range = on.then_some(18_520.0);
        }
        ui.add_enabled_ui(d.max_range.is_some(), |ui| {
            let field = Input::new(Quantity::Dist).decimals(2).range(0.0, 1e7).hint(tr!("no distance limit" => "off"));
            field.ui_or_empty(ui, "range", &mut d.max_range);
            d.max_range = d.max_range.filter(|m| *m > 0.0);
        });
        unit(ui, Quantity::Dist, tr!("of the vehicle"));
    });
    ui.add_space(4.0);
    row(ui, tr!("Altitude"), |ui| {
        ui.radio_value(&mut d.alt_filter, AltFilter::Any, tr!("any altitude" => "Any"));
        ui.radio_value(&mut d.alt_filter, AltFilter::Band, tr!("altitude between two values" => "Between"));
        ui.radio_value(&mut d.alt_filter, AltFilter::Relative, tr!("Within ± of the vehicle"));
    });
    match d.alt_filter {
        AltFilter::Any => {}
        AltFilter::Band => row(ui, "", |ui| {
            alt().range(-1000.0, 1e5).ui(ui, "from", &mut d.alt_min);
            ui.label(tr!("between one altitude and another" => "and"));
            alt().range(-1000.0, 1e5).ui(ui, "to", &mut d.alt_max);
            unit(ui, Quantity::Alt, tr!("above sea level"));
            if d.alt_min > d.alt_max {
                warn(ui, tr!("the lower one is higher: nothing is shown"));
            }
        }),
        AltFilter::Relative => row(ui, "", |ui| {
            ui.label("±");
            alt().range(0.0, 1e5).ui(ui, "relative", &mut d.alt_rel);
            unit(ui, Quantity::Alt, tr!("of the selected vehicle's altitude"));
        }),
    }
    note(ui, tr!("Aircraft that don't report an altitude are always shown."));
}
