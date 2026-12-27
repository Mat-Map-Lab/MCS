//! VEHICLE > Battery Monitor (src/vehicle/BatteryMonitor.tsx, battery.ts): every monitor the
//! vehicle has with its live reading, its calibration from a measurement, and its failsafe (also
//! on Failsafes).

use mcs_ui::tr;
use std::collections::{BTreeMap, BTreeSet};

use egui::{self, Color32, ComboBox, RichText, Sense, Stroke, Ui, vec2};
use mcs_vehicle::calibration::Battery;
use mcs_vehicle::vehicle::VehicleState;

use super::kit::{self, Field, Runner};
use super::status::{self, Get};
use mcs_pages::params::{Params, View, number, parse_number, same_value};
use mcs_pages::setup_screen::{Body, Cx, Level};
use mcs_platform::settings::Key;
use mcs_ui::theme;

/// Cell counts the user typed, by monitor.
const CELLS: Key<BTreeMap<String, u32>> = Key::new("setup.battery.cells.v1", BTreeMap::new);
/// A LiPo / Li-ion cell, volts.
const CELL_FULL: f64 = 4.35;
const CELL_EMPTY: f64 = 3.0;
/// The smallest readings worth calibrating from (scaling a tiny one magnifies its noise).
const MIN_VOLTS: f64 = 1.0;
const MIN_AMPS: f64 = 0.5;
const MIN_MAH: f64 = 50.0;
pub const LABEL: f32 = 128.0;

pub struct Monitor {
    /// From 0 (BATTERY_STATUS id).
    pub index: u8,
    /// BATT, BATT2 to BATT9, BATTA to BATTG.
    pub prefix: String,
    /// 0: off.
    pub kind: f64,
}

impl Monitor {
    pub fn name(&self) -> String {
        tr!("Battery {n} ({prefix}_)", n = self.index + 1, prefix = self.prefix)
    }
}

/// The monitors this vehicle has parameters for.
pub fn monitors(get: Get) -> Vec<Monitor> {
    let one = |(i, c): (usize, char)| {
        let prefix = if i == 0 { "BATT".into() } else { format!("BATT{c}") };
        Some(Monitor {
            index: i as u8,
            kind: get(&format!("{prefix}_MONITOR"))?,
            prefix,
        })
    };
    "123456789ABCDEFG".chars().enumerate().filter_map(one).collect()
}

/// A monitor's reading: its BATTERY_STATUS, else (the first) SYS_STATUS's battery.
pub fn reading(v: Option<&VehicleState>, index: u8) -> Option<Battery> {
    let v = v.filter(|v| v.connected)?;
    if let Some(b) = v.batteries.iter().find(|b| b.id == index) {
        return Some(b.clone());
    }
    (index == 0 && v.battery_voltage > 0.0).then(|| Battery {
        id: 0,
        voltage: v.battery_voltage,
        cells: Vec::new(),
        current: Some(v.battery_current).filter(|a| *a >= 0.0),
        consumed: None,
        remaining: u8::try_from(v.battery_remaining).ok(),
        temperature: None,
    })
}

/// From coulombs.
pub fn mah(coulombs: f32) -> f64 {
    f64::from(coulombs) / 3.6
}

/// A scale factor put right by a measurement: the autopilot says `reported` with `factor`, a meter
/// (or the charger) `measured`. Both are linear in the reading.
fn corrected(factor: f64, reported: f64, measured: f64, least: f64) -> Option<f64> {
    let new = factor * (measured / reported);
    (reported >= least && measured > 0.0 && new.is_finite()).then(|| format!("{new:.5e}").parse().unwrap_or(new))
}

/// The cells of a pack at this voltage: a count whose cells are plausible, rather a charged pack.
fn guess_cells(volts: f64) -> Option<u32> {
    let first = (volts / CELL_FULL).ceil().max(1.0) as u32;
    (volts > CELL_EMPTY * 0.9).then(|| (first..=24).find(|n| (CELL_EMPTY..=CELL_FULL).contains(&(volts / f64::from(*n)))))?
}

/// The count typed, else the cells it measures, else a guess (true).
pub fn cells(prefix: &str, b: Option<&Battery>) -> Option<(u32, bool)> {
    if let Some(n) = CELLS.get().get(prefix).filter(|n| **n > 0) {
        return Some((*n, false));
    }
    let b = b?;
    match b.cells.len() {
        0 => guess_cells(f64::from(b.voltage)).map(|n| (n, true)),
        n => Some((n as u32, false)),
    }
}

/// What is typed on a monitor's card.
#[derive(Default)]
struct Typed {
    volts: Measured,
    amps: Measured,
    charged: Measured,
    used: String,
}

#[derive(Default)]
struct Measured {
    text: String,
    /// Written: forgotten once the vehicle has it.
    sent: Option<f64>,
}

#[derive(Default)]
pub struct BatteryPage {
    /// Monitors that are off, to be set up.
    shown: BTreeSet<u8>,
    typed: BTreeMap<u8, Typed>,
    reboot: Runner,
}

impl Body for BatteryPage {
    fn status(&self, cx: &Cx<'_>) -> Option<(Level, String)> {
        kit::mark(cx, status::battery)
    }

    fn scrolls(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Battery monitor setup")) {
            return;
        }
        let p = cx.p;
        let all = monitors(&|n| p.param(n).and_then(|_| p.value(n)));
        let hidden: Vec<_> = all.iter().filter(|m| m.kind == 0.0 && m.index != 0 && !self.shown.contains(&m.index)).collect();
        let mut pick = None;
        let tools = |ui: &mut Ui| {
            if hidden.is_empty() {
                return;
            }
            let list = ComboBox::from_id_salt("another").selected_text(tr!("+ Another battery monitor…")).width(190.0);
            let r = list.show_ui(ui, |ui| {
                for m in &hidden {
                    if ui.selectable_label(false, m.name()).clicked() {
                        pick = Some(m.index);
                    }
                }
            });
            r.response.on_hover_text(tr!("Monitors that are off: pick one to set it up"));
        };
        kit::bar(ui, cx, tr!("battery monitors"), kit::Writes::AtOnce, tools);
        self.shown.extend(pick);
        kit::scroll(ui, |ui| {
            self.reboot.banner(ui, cx);
            if all.is_empty() {
                ui.weak(if p.list.params.is_empty() {
                    tr!("Read the parameters to see the battery monitors.")
                } else {
                    tr!("No battery monitor parameters (BATT_MONITOR).")
                });
            }
            for m in all.iter().filter(|m| m.kind != 0.0 || m.index == 0 || self.shown.contains(&m.index)) {
                let typed = self.typed.entry(m.index).or_default();
                card(ui, cx, m, typed);
            }
        });
    }
}

fn card(ui: &mut Ui, cx: &Cx<'_>, m: &Monitor, typed: &mut Typed) {
    let (p, params) = (cx.p, cx.params);
    let pre = &m.prefix;
    let has = |what: &str| p.param(&format!("{pre}_{what}")).is_some();
    let monitor = format!("{pre}_MONITOR");
    let kind = |ui: &mut Ui| Field::new(&monitor).label(tr!("battery monitor type field" => "Monitor")).ui(ui, params, p);
    kit::section_with(ui, &m.name(), kind, |ui| {
        if m.kind == 0.0 {
            ui.weak(tr!(
                "Off. Pick the kind of monitor to set it up; its settings appear after a reboot and Refresh Params."
            ));
            return;
        }
        let b = reading(cx.vehicle, m.index);
        let cells = cells(pre, b.as_ref());
        live(ui, p, pre, b.as_ref(), cells);
        if !["VOLT_PIN", "VOLT_MULT", "CAPACITY"].into_iter().any(has) {
            let t = theme::of(ui.ctx());
            let text = tr!("This monitor's settings aren't in the parameter list yet: reboot the autopilot, then Refresh Params.");
            ui.colored_label(t.warn, text);
        }
        let amps = per_volt(p, pre);
        kit::columns(ui, 330.0, 3, |ui, i| match i {
            0 => {
                kit::heading(ui, tr!("Sensor"));
                let fields = [
                    (format!("{pre}_VOLT_PIN"), tr!("Voltage pin")),
                    (format!("{pre}_CURR_PIN"), tr!("Current pin")),
                    (format!("{pre}_VOLT_MULT"), tr!("Voltage multiplier")),
                    (amps.clone(), tr!("Amps per volt")),
                    (format!("{pre}_AMP_OFFSET"), tr!("Current offset")),
                    (format!("{pre}_CAPACITY"), tr!("battery capacity field" => "Capacity")),
                ];
                for (name, label) in &fields {
                    Field::new(name).label(label).label_width(LABEL).ui(ui, params, p);
                }
            }
            1 => calibrate(ui, cx, pre, &amps, b.as_ref(), typed),
            _ => failsafe(ui, params, p, pre, b.as_ref(), cells.map(|c| c.0)),
        });
    });
}

/// BATT_AMP_PERVLT; before ArduPilot 4.0 BATT_AMP_PERVOLT.
fn per_volt(p: &View, pre: &str) -> String {
    let [new, old] = ["PERVLT", "PERVOLT"].map(|n| format!("{pre}_AMP_{n}"));
    if p.param(&old).is_some() && p.param(&new).is_none() { old } else { new }
}

fn live(ui: &mut Ui, p: &View, pre: &str, b: Option<&Battery>, cells: Option<(u32, bool)>) {
    let t = theme::of(ui.ctx());
    let frame = egui::Frame::new()
        .fill(t.bg_input)
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 6));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let Some(b) = b else {
            ui.weak(tr!("No reading from this monitor (connected, and rebooted since it was set up?)."));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let big = |ui: &mut Ui, text: String| ui.label(RichText::new(text).font(theme::bold(18.0)));
            big(ui, format!("{:.2} V", b.voltage));
            if let Some((n, _)) = cells {
                ui.weak(tr!("{perCell} V / cell", perCell = format!("{:.2}", b.voltage / n as f32)));
            }
            big(ui, b.current.map_or("– A".into(), |a| format!("{a:.1} A")));
            if let Some(used) = b.consumed {
                let of = p.value(&format!("{pre}_CAPACITY")).filter(|c| *c > 0.0);
                let mah = format!("{:.0}", mah(used));
                ui.label(match of {
                    Some(c) => tr!("{mah} mAh used of {capacity}", mah, capacity = number(c, false)),
                    None => tr!("{mah} mAh used", mah),
                });
            }
            if let Some(left) = b.remaining {
                ui.label(tr!("{remaining} % left", remaining = left));
            }
            if let Some(k) = b.temperature {
                ui.label(format!("{:.0} °C", k - 273.15));
            }
            crate::setup::kit::wrap(ui, 150.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.weak(tr!("battery cell count" => "Cells"));
                let guess = cells.map_or("?".into(), |(n, _)| tr!("{cells}S (guess)", cells = n));
                let typed = CELLS.get().get(pre).copied();
                let shown = match cells {
                    Some((n, false)) => format!("{n}S"),
                    _ => guess.clone(),
                };
                let list = ComboBox::from_id_salt("cells").selected_text(shown).width(96.0);
                let r = list.show_ui(ui, |ui| {
                    let measured = b.cells.len();
                    let none = if measured > 0 { tr!("{cells}S (measured)", cells = measured) } else { guess };
                    if ui.selectable_label(typed.is_none(), none).clicked() {
                        let mut all = CELLS.get();
                        all.remove(pre);
                        CELLS.set(&all);
                    }
                    for n in 1..=14 {
                        if ui.selectable_label(typed == Some(n), format!("{n}S")).clicked() {
                            let mut all = CELLS.get();
                            all.insert(pre.into(), n);
                            CELLS.set(&all);
                        }
                    }
                });
                r.response.on_hover_text(if cells.is_some_and(|c| !c.1) {
                    tr!("Cell count (for the per-cell voltages)")
                } else {
                    tr!("Guessed from the voltage: type the real count")
                });
            });
            let best = b.cells.iter().copied().fold(0.0, f32::max);
            ui.spacing_mut().item_spacing.x = 6.0;
            for c in &b.cells {
                let low = best - c > 0.1;
                let r = kit::chip(ui, &format!("{c:.2}"), low.then_some(t.warn));
                r.on_hover_text(tr!("Each cell (the monitor measures them)"));
            }
        });
    });
    ui.add_space(8.0);
}

/// The scaling, from what a meter or the charger says.
fn calibrate(ui: &mut Ui, cx: &Cx<'_>, pre: &str, amps_name: &str, b: Option<&Battery>, typed: &mut Typed) {
    kit::heading(ui, tr!("Calibrate from a measurement"));
    let p = cx.p;
    if b.is_none() {
        ui.weak(tr!("Needs a live reading."));
    }
    let volts_name = format!("{pre}_VOLT_MULT");
    let row = |ui: &mut Ui, label: &str, unit: &str, m: &mut Measured, name: &str, reported: Option<f64>, least: f64, hint: &str| {
        let Some(factor) = p.value(name) else { return };
        if m.sent
            .is_some_and(|s| p.being_written(name).is_none() && p.get(name).is_some_and(|v| same_value(v, s)))
        {
            *m = Measured::default();
        }
        let next = parse_number(&m.text).and_then(|x| corrected(factor, reported?, x, least));
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(28.0);
            ui.add_enabled_ui(p.editable() && b.is_some(), |ui| {
                kit::typed(ui, label, unit, &mut m.text, "", hint);
            });
            let t = theme::of(ui.ctx());
            if let Some(next) = next {
                let what = name.strip_prefix(pre).unwrap_or(name).trim_start_matches('_');
                let text = tr!("Set {param} = {value}", param = what, value = number(next, false));
                let b = theme::colored(&text, t.accent_dim, t.accent);
                if ui.add_enabled(p.editable(), b).clicked() {
                    cx.params.write(name, next);
                    m.sent = Some(next);
                }
            } else if !m.text.trim().is_empty() && reported.is_none_or(|r| r < least) {
                ui.weak(tr!("reading too small to calibrate from"));
            }
        });
    };
    let (volts, amps) = (b.map(|b| f64::from(b.voltage)), b.and_then(|b| b.current).map(f64::from));
    let said = |v: Option<f64>| v.map_or("–".into(), |v| format!("{v:.2}"));
    let hint = tr!(
        "What a voltmeter reads across the battery now (the monitor says {monitorVolts} V)",
        monitorVolts = said(volts)
    );
    row(ui, tr!("Measured voltage"), "V", &mut typed.volts, &volts_name, volts, MIN_VOLTS, &hint);
    if amps.is_some() {
        let hint = tr!(
            "What a clamp meter / power meter reads now, with a load drawing at least {MIN_AMPS} A (the monitor says {monitorAmps} A)",
            MIN_AMPS,
            monitorAmps = said(amps)
        );
        row(ui, tr!("Measured current"), "A", &mut typed.amps, amps_name, amps, MIN_AMPS, &hint);
    }
    let counted = b.and_then(|b| b.consumed).map(mah);
    let used = if typed.used.trim().is_empty() { counted } else { parse_number(&typed.used) };
    let hint = tr!("After a flight: the mAh the charger put back into this battery, against the mAh the vehicle counted");
    row(ui, tr!("Charger put back"), "mAh", &mut typed.charged, amps_name, used, MIN_MAH, hint);
    if p.value(amps_name).is_some() {
        let hint = tr!("The mAh the vehicle counted for that flight (from its reading now, or type it from the log / OSD)");
        let now = counted.map_or(String::new(), |c| format!("{c:.0}"));
        ui.add_enabled_ui(p.editable(), |ui| {
            kit::typed(ui, tr!("…the vehicle counted"), "mAh", &mut typed.used, &now, hint);
        });
    }
}

/// Low and critical levels, what the vehicle does at each, and the voltage now against them. The
/// one editor of a monitor's failsafe: here and on Failsafes.
pub fn failsafe(ui: &mut Ui, params: &Params, p: &View, pre: &str, b: Option<&Battery>, cells: Option<u32>) {
    let t = theme::of(ui.ctx());
    kit::heading(ui, tr!("battery failsafe settings heading" => "Failsafe"));
    let value = |what: &str| p.value(&format!("{pre}_{what}")).filter(|v| *v > 0.0);
    let (low, crit) = (value("LOW_VOLT"), value("CRT_VOLT"));
    let cells = cells.map(f64::from);
    for (what, label) in [
        ("LOW_VOLT", tr!("Low voltage")),
        ("CRT_VOLT", tr!("Critical voltage")),
        ("LOW_MAH", tr!("Low remaining")),
        ("CRT_MAH", tr!("Critical remaining")),
        ("FS_LOW_ACT", tr!("Low action")),
        ("FS_CRT_ACT", tr!("Critical action")),
        ("FS_VOLTSRC", tr!("Voltage used")),
        ("ARM_VOLT", tr!("Arm only above")),
    ] {
        ui.horizontal(|ui| {
            Field::new(&format!("{pre}_{what}")).label(label).label_width(LABEL).ui(ui, params, p);
            if let (Some(v), Some(n), true) = (value(what), cells, matches!(what, "LOW_VOLT" | "CRT_VOLT")) {
                ui.label(
                    RichText::new(tr!("{volts} V/cell", volts = format!("{:.2}", v / n)))
                        .size(11.0)
                        .color(t.text_muted),
                );
            }
        });
    }
    let now = b.map(|b| f64::from(b.voltage)).filter(|v| *v > 0.0);
    let marks: Vec<f64> = [crit, low, now].into_iter().flatten().collect();
    if marks.is_empty() {
        return;
    }
    let top = cells.map_or(marks.iter().copied().fold(1.0, f64::max) * 1.15, |n| n * CELL_FULL);
    let bottom = cells.map_or(marks.iter().copied().fold(top, f64::min) * 0.85, |n| n * CELL_EMPTY);
    ui.add_space(8.0);
    let (r, gauge) = ui.allocate_exact_size(vec2(ui.available_width().min(330.0), 14.0), Sense::hover());
    let at = |v: f64| r.left() + r.width() * ((v - bottom) / (top - bottom)).clamp(0.0, 1.0) as f32;
    let over = |c: Color32, part: f32| t.bg_input.lerp_to_gamma(c, part);
    let paint = ui.painter().with_clip_rect(r);
    paint.rect_filled(r, 3.0, over(t.accent, 0.25));
    let crit_at = crit.map_or(r.left(), at);
    if let Some(v) = low {
        let zone = egui::Rect::from_x_y_ranges(crit_at..=at(v).max(crit_at), r.y_range());
        paint.rect_filled(zone, 0.0, over(t.warn, 0.5));
    }
    paint.rect_filled(r.with_max_x(crit_at), 0.0, over(t.danger, 0.6));
    if let Some(v) = now {
        paint.vline(at(v), r.y_range(), Stroke::new(3.0, t.text));
    }
    paint.rect_stroke(r, 3.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let scale = cells.map(|n| {
        tr!(
            "{cells}S: {lowest} V (3.0 V/cell) to {highest} V (4.35 V/cell)",
            cells = n,
            lowest = format!("{:.1}", bottom),
            highest = format!("{:.1}", top)
        )
    });
    let now = now.map(|v| tr!("{volts} V now", volts = format!("{:.2}", v)));
    gauge.on_hover_text(scale.into_iter().chain(now).collect::<Vec<_>>().join("\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_factor_put_right_by_a_meter() {
        assert_eq!(corrected(10.1, 12.0, 12.6, MIN_VOLTS), Some(10.605));
        assert_eq!(corrected(10.1, 0.4, 12.6, MIN_VOLTS), None);
        assert_eq!(corrected(10.1, 12.0, 0.0, MIN_VOLTS), None);
        assert_eq!(corrected(17.0, f64::NAN, 3000.0, MIN_MAH), None);
    }

    #[test]
    fn cells_guessed_from_a_charged_pack() {
        assert_eq!(
            [2.0, 4.2, 12.6, 16.8, 25.2, 22.2].map(guess_cells),
            [None, Some(1), Some(3), Some(4), Some(6), Some(6)]
        );
    }

    #[test]
    fn monitors_past_the_ninth_have_letters() {
        let all = monitors(&|n| ["BATT_MONITOR", "BATT2_MONITOR", "BATTA_MONITOR"].contains(&n).then_some(4.0));
        let names: Vec<_> = all.iter().map(|m| (m.index, m.prefix.as_str())).collect();
        assert_eq!(names, [(0, "BATT"), (1, "BATT2"), (9, "BATTA")]);
    }
}
