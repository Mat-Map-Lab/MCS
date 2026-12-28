//! The Data Graph panel (src/panels/tuning/TuningPanel.tsx): any of the vehicle's numbers as live
//! graphs. Values of one unit share a graph, the others get their own on the same time.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::HashSet;
use std::sync::Arc;

use egui::{self, Rect, RichText, Sense, Ui, vec2};
use mcs_vehicle::hub::{Hub, Snapshot};
use mcs_vehicle::vehicle::VehicleState;
use serde::{Deserialize, Serialize};

use super::picker::{self, Picker};
use super::{Feed, Line, View, controls, key, line_color, note, plot, time_label};
use mcs_pages::params::Params;
use mcs_platform::settings::Key;
use mcs_setup::vehicle::pid_loops;
use mcs_ui::theme;
use mcs_ui::units;

/// As many as there are colors told apart.
const MOST: usize = 8;
const LANE: f32 = 96.0;

/// A value on the graph; `color`: its line color's number, kept while others come and go.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chosen {
    id: String,
    color: usize,
}

const SERIES: Key<Vec<Chosen>> = Key::new("tuning.series.v1", || lines_of(&["pitch", "navPitch"]));
const WINDOW: Key<u32> = Key::new("tuning.window", || 30);
const RATE: Key<u16> = Key::new("tuning.rate", || 0);

/// What each copy of the panel keeps.
struct Kept {
    lines: Vec<Chosen>,
    seconds: u32,
    rate: u16,
}

const SETS: [(Msg, &[&str]); 8] = [
    (msg!("Pitch and demanded pitch"), &["pitch", "navPitch"]),
    (msg!("Roll and demanded roll"), &["roll", "navRoll"]),
    (msg!("Roll, pitch and yaw rates"), &["rollRate", "pitchRate", "yawRate"]),
    (msg!("Altitude and target"), &["altRel", "targetAlt"]),
    (msg!("Airspeed, target and throttle"), &["airspeed", "targetAirspeed", "throttle"]),
    (msg!("Servo / motor outputs 1-4"), &["servo1", "servo2", "servo3", "servo4"]),
    (
        msg!("Battery sag: voltage, current, throttle"),
        &["batteryVoltage", "batteryCurrent", "throttle"],
    ),
    (msg!("Vibration"), &["vibeX", "vibeY", "vibeZ"]),
];
/// Axis 4 is Copter's / Sub's vertical acceleration and Rover's throttle (speed) loop.
const PIDS: [(u8, Msg, Msg); 7] = [
    (1, msg!("Roll PID: desired and achieved"), msg!("Roll PID: terms")),
    (2, msg!("Pitch PID: desired and achieved"), msg!("Pitch PID: terms")),
    (3, msg!("Yaw PID: desired and achieved"), msg!("Yaw PID: terms")),
    (
        4,
        msg!("Vertical accel / speed PID: desired and achieved"),
        msg!("Vertical accel / speed PID: terms"),
    ),
    (5, msg!("Steering PID: desired and achieved"), msg!("Steering PID: terms")),
    (10, msg!("Velocity north PID: desired and achieved"), msg!("Velocity north PID: terms")),
    (11, msg!("Velocity east PID: desired and achieved"), msg!("Velocity east PID: terms")),
];

/// Every set to start from: its name and its values.
fn sets() -> impl Iterator<Item = (&'static str, Vec<String>)> {
    let fixed = SETS.iter().map(|(name, ids)| (name.tr(), ids.iter().map(|s| s.to_string()).collect()));
    let pids = PIDS.iter().flat_map(|(axis, desired, terms)| {
        let ids = |what: &[&str]| what.iter().map(|w| format!("pid{axis}{w}")).collect();
        [(desired.tr(), ids(&["desired", "achieved"])), (terms.tr(), ids(&["P", "I", "D", "FF"]))]
    });
    fixed.chain(pids)
}

fn lines_of(ids: &[impl ToString]) -> Vec<Chosen> {
    let line = |(color, id): (usize, &_)| Chosen {
        id: ToString::to_string(id),
        color,
    };
    ids.iter().take(MOST).enumerate().map(line).collect()
}

/// With `id` too, in the first color not in use.
fn add(lines: &mut Vec<Chosen>, id: String) {
    if lines.len() < MOST && lines.iter().all(|l| l.id != id) {
        let color = (0..MOST).find(|c| lines.iter().all(|l| l.color != *c)).unwrap_or(0);
        lines.push(Chosen { id, color });
    }
}

/// What a file edited by hand may hold is put right or left out.
fn clean(lines: &mut Vec<Chosen>) {
    let fine = |i: usize, l: &Chosen| !l.id.is_empty() && l.color < MOST && lines.iter().take(i).all(|o| o.id != l.id && o.color != l.color);
    if lines.len() <= MOST && lines.iter().enumerate().all(|(i, l)| fine(i, l)) {
        return;
    }
    for l in std::mem::take(lines) {
        if l.id.is_empty() {
            continue;
        }
        if l.color < MOST && lines.len() < MOST && lines.iter().all(|o| o.id != l.id && o.color != l.color) {
            lines.push(l);
        } else {
            add(lines, l.id);
        }
    }
}

fn is_pid(id: &str) -> bool {
    id.strip_prefix("pid").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
}

/// Read the parameters the shown values are worked out with, once per vehicle and connection.
#[derive(Default)]
struct Extra {
    tried: HashSet<&'static str>,
    of: (u64, u8, u32),
}

impl Extra {
    fn read(&mut self, hub: &Arc<Hub>, link: u64, sysid: u8, lines: &[Chosen]) {
        // Another moment of a played log may have other parameters.
        let of = (link, sysid, hub.playback().map_or(0, |p| p.status().generation));
        if of != self.of {
            (self.of, self.tried) = (of, HashSet::new());
        }
        let names = lines.iter().filter_map(|l| picker::find(&l.id)).flat_map(|s| s.params).copied();
        let names: Vec<_> = names.filter(|n| self.tried.insert(n)).collect();
        if names.is_empty() {
            return;
        }
        let hub = hub.clone();
        let spawned = mcs_platform::go("graph-params", move || async move {
            for n in names {
                // The Hub notes the value; one the vehicle doesn't have just isn't known.
                let _ = mcs_vehicle::params::read_one_async(&hub, sysid, n).await;
            }
        });
        if let Err(e) = spawned {
            log::error!("graph-params thread could not start: {e}");
        }
    }
}

#[derive(Default)]
pub struct Tuning {
    feed: Feed,
    view: View,
    picking: bool,
    picker: Picker,
    read: Extra,
}

impl Tuning {
    pub fn close(&mut self) {
        self.feed.close();
    }

    pub fn ui(&mut self, ui: &mut Ui, params: &Params, snapshot: Option<&Snapshot>, v: Option<&VehicleState>, copy: &str) {
        let (series, window, rate) = (SERIES.at(copy), WINDOW.at(copy), RATE.at(copy));
        let mut kept = Kept {
            lines: SERIES.get_at(copy),
            seconds: WINDOW.get_at(copy),
            rate: RATE.get_at(copy),
        };
        clean(&mut kept.lines);
        let was = (kept.lines.clone(), kept.seconds, kept.rate);
        self.draw(ui, params, snapshot, v, &mut kept);
        if kept.lines != was.0 {
            series.set(&kept.lines);
        }
        if kept.seconds != was.1 {
            window.set(&kept.seconds);
        }
        if kept.rate != was.2 {
            rate.set(&kept.rate);
        }
    }

    fn draw(&mut self, ui: &mut Ui, params: &Params, snapshot: Option<&Snapshot>, v: Option<&VehicleState>, kept: &mut Kept) {
        let (hub, sysid) = (params.hub(), v.map(|v| v.sysid));
        ui.horizontal_wrapped(|ui| self.toolbar(ui, kept, hub.playback().is_some()));
        if kept.lines.iter().any(|l| is_pid(&l.id)) {
            let p = params.view();
            ui.horizontal_wrapped(|ui| pid_loops::stream(ui, params, &p, &pid_loops::of(&p)));
        }
        ui.separator();

        let ids: Vec<String> = kept.lines.iter().map(|l| l.id.clone()).collect();
        self.feed.read(ui.ctx(), hub, sysid, &ids, kept.rate);
        if let (Some(v), Some(s)) = (v.filter(|v| v.connected), snapshot) {
            self.read.read(hub, s.link, v.sysid, &kept.lines);
        }
        self.view.begin(&self.feed, kept.seconds);
        let rest = ui.available_rect_before_wrap();
        let (body, foot) = rest.split_top_bottom_at_y(rest.bottom() - 20.0);
        let mut remove = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            if kept.lines.is_empty() {
                let text = RichText::new(tr!("Pick the values to graph with + Values, or a set.")).weak();
                ui.centered_and_justified(|ui| ui.label(text));
            } else {
                remove = self.graphs(ui, &kept.lines);
            }
        });
        if let Some(id) = remove {
            kept.lines.retain(|l| l.id != id);
        }
        note(ui, foot, &self.note(&ids, hub));
        if self.picking {
            self.pick(ui, body, hub, sysid, kept, &ids);
        }
        self.view.end(ui.ctx());
    }

    fn toolbar(&mut self, ui: &mut Ui, kept: &mut Kept, playback: bool) {
        let t = theme::of(ui.ctx());
        let mut b = egui::Button::new(format!("+ {}", tr!("add values to the graph" => "Values")));
        if self.picking {
            b = b.fill(t.accent_dim).stroke(egui::Stroke::new(1.0, t.accent));
        }
        if ui.add(b).on_hover_text(tr!("Choose the values to graph")).clicked() {
            self.picking = !self.picking;
        }
        let list = egui::ComboBox::from_id_salt("sets")
            .width(72.0)
            .height(420.0)
            .selected_text(tr!("sets of graph values" => "Sets…"));
        let r = list.show_ui(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for (name, ids) in sets() {
                if ui.selectable_label(false, name).clicked() {
                    kept.lines = lines_of(&ids);
                }
            }
        });
        r.response.on_hover_text(tr!("Show one of these sets instead of the values now on the graph"));
        let clear = ui.add_enabled(!kept.lines.is_empty(), egui::Button::new(tr!("remove every value from the graph" => "Clear")));
        if clear.on_hover_text(tr!("Remove every value from the graph")).clicked() {
            kept.lines.clear();
        }
        controls(ui, &mut kept.seconds, &mut kept.rate, playback, &mut self.view);
    }

    /// One graph per unit, in the order their first value was added. The value to take off.
    fn graphs(&mut self, ui: &mut Ui, lines: &[Chosen]) -> Option<String> {
        let t = theme::of(ui.ctx());
        let u = units::of(ui.ctx());
        let mut lanes: Vec<(&str, Vec<&Chosen>)> = Vec::new();
        for l in lines {
            let unit = picker::find(&l.id).map_or("", |s| s.unit(&u));
            match lanes.iter_mut().find(|(u, _)| *u == unit) {
                Some((_, list)) => list.push(l),
                None => lanes.push((unit, vec![l])),
            }
        }
        let decimals = |id: &str| picker::find(id).map_or(2, |s| s.decimals(&u));
        let factor = |id: &str| picker::find(id).map_or(1.0, |s| s.factor(&u));
        let size = ui.available_size();
        let height = (size.y / lanes.len() as f32).max(LANE);
        let mut remove = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (i, (unit, list)) in lanes.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(unit), |ui| {
                    let at = self.view.moment();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for l in list {
                            let v = self.feed.get(&l.id).and_then(|b| b.at(at));
                            let v = v.map_or("--".into(), |v| units::fixed(v * factor(&l.id), decimals(&l.id)));
                            key(ui, line_color(t, l.color), picker::label(&l.id), &v, unit);
                            let x = egui::Button::new(RichText::new("✕").size(11.0).color(t.text_muted)).frame(false);
                            if ui.add(x).on_hover_text(tr!("Remove from the graph")).clicked() {
                                remove = Some(l.id.clone());
                            }
                            ui.add_space(6.0);
                        }
                    });
                    let drawn: Vec<Line> = list
                        .iter()
                        .map(|l| Line {
                            samples: self.feed.get(&l.id),
                            color: line_color(t, l.color),
                            factor: factor(&l.id),
                        })
                        .collect();
                    let fewest = list.iter().map(|l| decimals(&l.id)).min().unwrap_or(0);
                    let least = 4.0 * 10f64.powi(-(fewest as i32));
                    plot(ui, &mut self.view, &drawn, least, i + 1 == lanes.len());
                });
            }
        });
        remove
    }

    /// Over the graphs, inside the panel.
    fn pick(&mut self, ui: &mut Ui, body: Rect, hub: &Hub, sysid: Option<u8>, kept: &mut Kept, ids: &[String]) {
        let t = theme::of(ui.ctx());
        let body = body.shrink(4.0);
        let rect = Rect::from_min_size(body.min, vec2(body.width().min(300.0), body.height().max(180.0)));
        // Nothing under it is pointed at.
        ui.interact(rect, ui.scope_id().with("picker"), Sense::click_and_drag());
        ui.painter()
            .rect(rect, 4.0, t.bg_raised, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(8.0)), |ui| {
            let text = if ids.len() >= MOST {
                tr!("{n} values at most: remove one first.", n = MOST)
            } else {
                tr!("Click a value to add it, again to remove it.").into()
            };
            ui.label(RichText::new(text).small().weak());
            if let Some(id) = self.picker.ui(ui, hub, sysid, ids, true, 32.0) {
                if ids.contains(&id) {
                    kept.lines.retain(|l| l.id != id);
                } else {
                    add(&mut kept.lines, id);
                }
            }
            if ui.button(tr!("Done")).clicked() {
                self.picking = false;
            }
        });
    }

    /// The moment pointed at, else why a value has no line.
    fn note(&self, ids: &[String], hub: &Hub) -> String {
        if let Some(at) = self.view.cursor {
            let back = ((1.0 - at) * self.view.seconds * 10.0).round() / 10.0;
            return tr!("Values at {time}", time = time_label(back));
        }
        if !hub.is_connected() {
            return tr!("Not connected.").into();
        }
        let missing: Vec<&str> = ids.iter().filter(|id| self.feed.get(id).is_none()).map(String::as_str).collect();
        if missing.iter().any(|id| is_pid(id)) {
            tr!("ArduPilot sends PID values only for the loops ticked under Stream (GCS_PID_MASK).").into()
        } else if missing.is_empty() {
            String::new()
        } else {
            let names: Vec<&str> = missing.into_iter().map(picker::label).collect();
            tr!("Not received from the vehicle yet: {names}.", names = names.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_of_the_sets_can_be_graphed() {
        for (name, ids) in sets() {
            for id in ids {
                let s = picker::find(&id).unwrap_or_else(|| panic!("{name}: {id}"));
                assert!(!s.text, "{id}");
            }
        }
        assert_eq!(sets().count(), 22);
    }

    #[test]
    fn lines_keep_their_colors_and_bad_ones_are_put_right() {
        let mut l = lines_of(&["a", "b", "c"]);
        l.remove(1);
        add(&mut l, "d".into());
        add(&mut l, "a".into());
        let shown = |l: &[Chosen]| l.iter().map(|c| format!("{}{}", c.id, c.color)).collect::<Vec<_>>().join(" ");
        assert_eq!(shown(&l), "a0 c2 d1");
        let line = |id: &str, color| Chosen { id: id.into(), color };
        let mut l = vec![line("a", 3), line("", 1), line("b", 3), line("a", 0), line("c", 99)];
        clean(&mut l);
        assert_eq!(shown(&l), "a3 b0 c1");
    }

    #[test]
    fn pid_values_are_told_from_others() {
        assert!(is_pid("pid10P") && !is_pid("pidgin"));
    }
}
