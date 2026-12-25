//! The Actions panel: the app's default grid (src/panels/actions/). Every command goes out on a
//! thread of its own, so a slow link neither stops the window nor holds up the next command.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, Id, Rect, Stroke, Ui, vec2};
use mcs_mission::{Mission, mission_commands as catalog};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::{self, Firmware, ModeInfo};
use mcs_vehicle::vehicle::{VehicleClass, VehicleState};

use crate::confirm::{Confirm, How};
use crate::messages::Inbox;
use crate::services::transfer::Transfer;
use crate::theme::{self, Theme};
use crate::units::{self, Quantity};

/// Sends commands and says in Messages what was sent, or why not.
#[derive(Clone)]
pub struct Commands {
    pub hub: Arc<Hub>,
    pub inbox: Inbox,
    /// Held by whatever talks the mission protocol: one at a time.
    pub transfer: Transfer,
}

impl Commands {
    /// Send on a thread of its own, and say in Messages what came of it.
    pub(crate) fn run(&self, what: impl Into<String>, send: impl FnOnce(&Hub) -> Result<(), String> + Send + 'static) {
        let (me, what) = (self.clone(), what.into());
        let failed = (self.inbox.clone(), what.clone());
        let spawned = std::thread::Builder::new().name("command".into()).spawn(move || match send(&me.hub) {
            Ok(()) => me.inbox.say(6, format!("Sent: {what}")),
            Err(e) => me.inbox.say(3, format!("{what} failed: {e}")),
        });
        if let Err(e) = spawned {
            failed.0.say(3, format!("{} failed: {e}", failed.1));
        }
    }

    fn number(&self, what: impl Into<String>, sysid: u8, command: u16, p: [f32; 7]) {
        self.run(what, move |hub| hub.command_by_number(sysid, command, p));
    }
}

struct Action {
    label: &'static str,
    command: u16,
    params: [f32; 7],
}

const fn action(label: &'static str, command: u16, p: [f32; 7]) -> Action {
    Action { label, command, params: p }
}

const Z: f32 = 0.0;
/// src/logic/commonCommands.ts (a test compares them).
const DO_ACTIONS: [Action; 30] = [
    action("Reboot autopilot", 246, [1.0, Z, Z, Z, Z, Z, Z]),
    action("Reboot autopilot to bootloader", 246, [3.0, Z, Z, Z, Z, Z, Z]),
    action("Calibrate barometer (ground pressure)", 241, [Z, Z, 1.0, Z, Z, Z, Z]),
    action("Calibrate gyros", 241, [1.0, Z, Z, Z, Z, Z, Z]),
    action("Calibrate airspeed", 241, [Z, Z, Z, Z, Z, 2.0, Z]),
    action("Start mission", 300, [Z; 7]),
    action("Return to launch", 20, [Z; 7]),
    action("Loiter here", 17, [Z; 7]),
    action("Pause (hold position)", 193, [Z; 7]),
    action("Continue", 193, [1.0, Z, Z, Z, Z, Z, Z]),
    action("Go to the landing sequence", 189, [Z; 7]),
    action("Set home here", 179, [1.0, Z, Z, Z, Z, Z, Z]),
    action("VTOL: transition to hover", 3000, [3.0, Z, Z, Z, Z, Z, Z]),
    action("VTOL: transition to forward flight", 3000, [4.0, Z, Z, Z, Z, Z, Z]),
    action("Geofence on", 207, [1.0, Z, Z, Z, Z, Z, Z]),
    action("Geofence off", 207, [Z; 7]),
    action("Take a picture", 203, [Z, Z, Z, Z, 1.0, Z, Z]),
    action("Gripper: release", 211, [1.0, Z, Z, Z, Z, Z, Z]),
    action("Gripper: grab", 211, [1.0, 1.0, Z, Z, Z, Z, Z]),
    action("Parachute: release", 208, [2.0, Z, Z, Z, Z, Z, Z]),
    action("Engine start", 223, [1.0, Z, Z, Z, Z, Z, Z]),
    action("Engine stop", 223, [Z; 7]),
    action("Battery 1: reset to full", 42651, [1.0, 100.0, Z, Z, Z, Z, Z]),
    action("ADS-B out: ident", 10001, [Z; 7]),
    action("Scripting: stop and restart", 42701, [3.0, Z, Z, Z, Z, Z, Z]),
    action("Scripting: stop", 42701, [2.0, Z, Z, Z, Z, Z, Z]),
    action("High latency telemetry on", 2600, [1.0, Z, Z, Z, Z, Z, Z]),
    action("High latency telemetry off", 2600, [Z; 7]),
    action("Format the SD card", 526, [1.0, 1.0, Z, Z, Z, Z, Z]),
    action("Flight termination", 185, [1.0, Z, Z, Z, Z, Z, Z]),
];

fn quick_modes(fw: Firmware) -> &'static [&'static str] {
    match fw {
        Firmware::ArduPlane => &["Auto", "Loiter", "RTL", "FBWA", "Manual", "QLoiter", "QLand"],
        Firmware::ArduCopter => &["Auto", "Loiter", "RTL", "AltHold", "Stabilize", "Land", "Brake"],
        Firmware::ArduRover => &["Auto", "Hold", "RTL", "Manual", "Loiter"],
        Firmware::ArduSub => &["Manual", "Stabilize", "AltHold", "Surface"],
        Firmware::Px4 => &["Auto", "Loiter", "RTL", "Position Control", "Auto: Landing"],
        Firmware::Unknown => &[],
    }
}

pub(crate) const FRAMES: [(u8, &str); 3] = [(3, "Relative"), (0, "MSL"), (10, "Terrain")];

/// Rows of the grid: a normal button's height, never stretched.
const ROW: f32 = 30.0;
const GAP: f32 = 4.0;
const COLUMNS: usize = 4;
const ROWS: usize = 13;

#[derive(Default)]
struct Inputs {
    /// For the next Arm or Disarm only.
    force: bool,
    action: Option<usize>,
    item: Option<usize>,
    mode: Option<u32>,
    speed: String,
    alt: String,
    frame: usize,
}

/// Whose inputs these are: another vehicle starts afresh.
#[derive(Default)]
pub struct Actions {
    of: Option<(u8, Firmware)>,
    inputs: Inputs,
}

/// The vehicle's mission and where it is in it.
struct Nav<'a> {
    items: &'a [mcs_mission::MissionItem],
    first: u16,
    current: Option<usize>,
}

impl Nav<'_> {
    fn label(&self, i: usize) -> String {
        format!("{} - {}", i + 1, command_name(self.items[i].command))
    }

    fn go(&self, c: &Commands, sysid: u8, i: usize) {
        let seq = i as u16 + self.first;
        c.run(format!("Set current to {}", self.label(i)), move |hub| hub.set_mission_current(sysid, seq));
    }
}

fn command_name(id: u16) -> String {
    catalog::command(id).map_or_else(|| format!("CMD {id}"), |c| c.name.into())
}

/// The current mission item as a row of the mission; None at home or past the end.
pub fn current_row(v: &VehicleState, items: usize) -> Option<usize> {
    usize::from(v.current_wp).checked_sub(first_item(v.firmware)).filter(|i| *i < items)
}

/// Where a mission starts on the vehicle: ArduPilot's item 0 is home.
fn first_item(fw: Firmware) -> usize {
    usize::from(fw != Firmware::Px4)
}

struct Grid {
    area: Rect,
    column: f32,
}

impl Grid {
    fn cell(&self, row: usize, col: usize, wide: usize) -> Rect {
        let min = self.area.min + vec2(col as f32 * (self.column + GAP), row as f32 * (ROW + GAP));
        Rect::from_min_size(min, vec2(wide as f32 * self.column + (wide - 1) as f32 * GAP, ROW))
    }

    fn put<R>(&self, ui: &mut Ui, row: usize, col: usize, wide: usize, on: bool, draw: impl FnOnce(&mut Ui, egui::Vec2) -> R) -> R {
        let cell = self.cell(row, col, wide);
        let at = egui::UiBuilder::new()
            .id_salt((row, col))
            .max_rect(cell)
            .layout(egui::Layout::left_to_right(egui::Align::Center));
        ui.scope_builder(at, |ui| {
            ui.spacing_mut().interact_size.y = ROW;
            if !on {
                ui.disable();
            }
            draw(ui, cell.size())
        })
        .inner
    }

    fn heading(&self, ui: &Ui, t: Theme, row: usize, text: &str, now: &str) {
        let r = self.cell(row, 0, COLUMNS);
        let p = ui.painter().with_clip_rect(r);
        let at = r.left_center() + vec2(2.0, 3.0);
        let head = p.text(at, egui::Align2::LEFT_CENTER, text, theme::bold(12.0), t.text_muted);
        p.text(head.right_center() + vec2(4.0, 0.0), egui::Align2::LEFT_CENTER, now, theme::bold(12.0), t.text);
    }
}

fn button(ui: &mut Ui, size: egui::Vec2, text: &str, look: Option<(Color32, Color32)>) -> egui::Response {
    let b = match look {
        Some((fill, border)) => theme::colored(text, fill, border),
        None => egui::Button::new(text),
    };
    ui.add_sized(size, b.truncate())
}

fn combo(ui: &mut Ui, width: f32, shown: &str, list: impl FnOnce(&mut Ui)) {
    egui::ComboBox::from_id_salt("list")
        .selected_text(shown)
        .width(width - 8.0)
        .truncate()
        .height(400.0)
        .show_ui(ui, list);
}

impl Actions {
    pub fn ui(&mut self, ui: &mut Ui, v: Option<&VehicleState>, mission: Option<&Mission>, c: &Commands) {
        let Some(v) = v else {
            ui.centered_and_justified(|ui| ui.weak("No vehicle"));
            return;
        };
        if self.of != Some((v.sysid, v.firmware)) {
            self.of = Some((v.sysid, v.firmware));
            self.inputs = Inputs::default();
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let size = vec2(ui.available_width(), ROWS as f32 * (ROW + GAP));
            let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let g = Grid {
                area,
                column: (area.width() - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32,
            };
            self.arming(ui, &g, v, c);
            self.mission(ui, &g, v, mission, c);
            self.modes(ui, &g, v, c);
            self.change(ui, &g, v, c);
        });
    }

    fn arming(&mut self, ui: &mut Ui, g: &Grid, v: &VehicleState, c: &Commands) {
        let t = theme::of(ui.ctx());
        let (i, sysid) = (&mut self.inputs, v.sysid);
        let (green, red) = ((t.accent_dim, t.accent), (t.danger_dim, t.danger));
        let id = |what: &str| Id::unique("confirm").with((what, sysid));
        g.heading(ui, t, 0, "Arming", "");
        g.put(ui, 0, 1, 1, true, |ui, size| {
            let b = Confirm {
                id: id("reboot"),
                label: "Reboot Vehicle",
                question: "Reboot now?",
                how: How::Dialog,
                fill: t.bg_raised,
                border: t.border,
                size,
            };
            if b.ui(ui, "Restart the autopilot (the link drops for a few seconds). It refuses while armed.") {
                c.number("Reboot Vehicle", sysid, 246, [1.0, Z, Z, Z, Z, Z, Z]);
            }
        });

        // The color is the vehicle's state, not the action: armed is green.
        let (label, question, look) = if v.armed {
            ("Disarm", "Confirm Disarm?", green)
        } else {
            ("Arm", "Confirm Arm?", red)
        };
        g.put(ui, 1, 0, 1, true, |ui, size| {
            let b = Confirm {
                id: id(label),
                label,
                question,
                how: How::Twice,
                fill: look.0,
                border: look.1,
                size,
            };
            if b.ui(ui, "") {
                let (on, force) = (!v.armed, std::mem::take(&mut i.force));
                let what = if force { format!("Force {label}") } else { label.into() };
                c.run(what, move |hub| hub.arm(sysid, on, force));
            }
        });
        g.put(ui, 1, 1, 1, true, |ui, _| {
            ui.checkbox(&mut i.force, "Force")
                .on_hover_text("Bypass pre-arm checks / disarm in flight, for the next Arm / Disarm only. Use with care.");
        });
        let (text, fill, color) = if v.armed {
            ("ARMED", Color32::from_rgb(0x20, 0x50, 0x2a), Color32::from_rgb(0xb0, 0xff, 0xb8))
        } else {
            ("DISARMED", t.bg_raised, t.text)
        };
        let pill = g.cell(1, 2, 1).shrink2(vec2(2.0, 4.0));
        ui.painter().rect_filled(pill, 11.0, fill);
        ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, text, theme::bold(12.0), color);

        g.put(ui, 1, 3, 1, true, |ui, size| {
            let Some(live) = v.outputs_active else {
                ui.weak("No safety switch").on_hover_text("The vehicle doesn't report a safety switch");
                return;
            };
            let b = if live {
                Confirm {
                    id: id("safe"),
                    label: "Servos Active",
                    question: "Safe the servos? Press and hold; letting go cancels.",
                    how: How::Hold(Duration::from_secs(3)),
                    fill: Color32::from_rgb(0x1d, 0x6b, 0x30),
                    border: Color32::from_rgb(0x30, 0xd1, 0x58),
                    size,
                }
            } else {
                Confirm {
                    id: id("live"),
                    label: "Servos Safed",
                    question: "Make servos live?",
                    how: How::Twice,
                    fill: Color32::from_rgb(0xb4, 0x23, 0x18),
                    border: Color32::from_rgb(0xff, 0x6b, 0x5e),
                    size,
                }
            };
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            if b.ui(ui, "The hardware safety switch") {
                let (what, to) = if live {
                    ("Servos safed (safety on)", 1.0)
                } else {
                    ("Servos active (safety off)", 0.0)
                };
                c.number(what, sysid, 176, [128.0, to, Z, Z, Z, Z, Z]);
            }
        });

        let list = g.cell(2, 0, 3).width();
        g.put(ui, 2, 0, 3, true, |ui, _| {
            let shown = i.action.map_or("Choose an action…", |a| DO_ACTIONS[a].label);
            combo(ui, list, shown, |ui| {
                for (n, a) in DO_ACTIONS.iter().enumerate() {
                    ui.selectable_value(&mut i.action, Some(n), a.label);
                }
            });
        });
        g.put(ui, 2, 3, 1, i.action.is_some(), |ui, size| {
            let b = Confirm {
                id: id("do").with(i.action),
                label: "Do Action",
                question: "Confirm?",
                how: How::Twice,
                fill: t.bg_raised,
                border: t.border,
                size,
            };
            if b.ui(ui, "")
                && let Some(a) = i.action.map(|a| &DO_ACTIONS[a])
            {
                c.number(a.label, sysid, a.command, a.params);
            }
        });
    }

    fn mission(&mut self, ui: &mut Ui, g: &Grid, v: &VehicleState, mission: Option<&Mission>, c: &Commands) {
        let t = theme::of(ui.ctx());
        let items = mission.map_or(&[][..], |m| &m.items);
        let nav = Nav {
            items,
            first: first_item(v.firmware) as u16,
            current: current_row(v, items.len()),
        };
        let now = match nav.current {
            Some(i) => nav.label(i),
            None if items.is_empty() => "no mission read".into(),
            None => "–".into(),
        };
        g.heading(ui, t, 3, "Mission — current:", &now);
        let picked = &mut self.inputs.item;
        *picked = picked.filter(|p| *p < items.len());
        let shown = picked.or(nav.current).unwrap_or(0);
        g.put(ui, 4, 0, 2, !items.is_empty(), |ui, size| {
            let text = if items.is_empty() {
                "No mission on the vehicle".into()
            } else {
                nav.label(shown)
            };
            combo(ui, size.x, &text, |ui| {
                for i in 0..items.len() {
                    let current = if nav.current == Some(i) { "  (current)" } else { "" };
                    if ui.selectable_label(i == shown, nav.label(i) + current).clicked() {
                        *picked = Some(i);
                    }
                }
            });
        });
        let go = g.put(ui, 4, 2, 1, !items.is_empty(), |ui, size| {
            button(ui, size, "Execute", Some((t.accent_dim, t.accent)))
                .on_hover_text("Make the selected item the current one (the vehicle goes to it in AUTO)")
                .clicked()
        });
        if go {
            *picked = None;
            nav.go(c, v.sysid, shown);
        }
        g.put(ui, 4, 3, 1, !items.is_empty(), |ui, size| {
            let b = Confirm {
                id: Id::unique("confirm").with(("restart", v.sysid)),
                label: "Restart Mission",
                question: "Restart from 1?",
                how: How::Twice,
                fill: t.bg_raised,
                border: t.border,
                size,
            };
            if b.ui(ui, "Make the first item the current one (the vehicle goes there in AUTO)") {
                nav.go(c, v.sysid, 0);
            }
        });
        let before = nav.current.and_then(|i| i.checked_sub(1));
        let after = Some(nav.current.map_or(0, |i| i + 1)).filter(|i| *i < items.len());
        for (col, text, to) in [(0, "◀ Execute Previous WP", before), (2, "Execute Next WP ▶", after)] {
            let clicked = g.put(ui, 5, col, 2, to.is_some(), |ui, size| button(ui, size, text, None).clicked());
            if let Some(i) = to.filter(|_| clicked) {
                nav.go(c, v.sysid, i);
            }
        }
    }

    fn modes(&mut self, ui: &mut Ui, g: &Grid, v: &VehicleState, c: &Commands) {
        let t = theme::of(ui.ctx());
        let sysid = v.sysid;
        let all = modes::modes(v.firmware);
        let set = |m: &ModeInfo| {
            let number = m.number;
            c.run(format!("Set mode {}", m.name), move |hub| hub.set_mode(sysid, number));
        };
        g.heading(ui, t, 6, "Flight mode — current:", &v.mode_name);
        let picked = &mut self.inputs.mode;
        let chosen = all.iter().find(|m| m.number == picked.unwrap_or(v.mode_num));
        g.put(ui, 7, 0, 2, !all.is_empty(), |ui, size| {
            combo(ui, size.x, chosen.map_or(&v.mode_name, |m| m.name), |ui| {
                for m in all {
                    if ui.selectable_label(chosen.is_some_and(|c| c.number == m.number), m.name).clicked() {
                        *picked = Some(m.number);
                    }
                }
            });
        });
        let clicked = g.put(ui, 7, 2, 2, chosen.is_some(), |ui, size| button(ui, size, "Set Mode", None).clicked());
        if let Some(m) = chosen.filter(|_| clicked) {
            set(m);
        }
        for (i, name) in quick_modes(v.firmware).iter().enumerate() {
            let Some(m) = all.iter().find(|m| m.name.eq_ignore_ascii_case(name)) else {
                continue;
            };
            let (fill, border) = if m.number == v.mode_num {
                (t.accent_dim, t.accent)
            } else {
                (t.bg_raised, t.border)
            };
            g.put(ui, 8 + i / COLUMNS, i % COLUMNS, 1, true, |ui, size| {
                if m.name != "RTL" {
                    let b = egui::Button::new(m.name).fill(fill).stroke(Stroke::new(1.0, border)).truncate();
                    if ui.add_sized(size, b).clicked() {
                        set(m);
                    }
                    return;
                }
                let b = Confirm {
                    id: Id::unique("confirm").with(("rtl", sysid)),
                    label: "RTL",
                    question: "Confirm RTL?",
                    how: How::Twice,
                    fill,
                    border,
                    size,
                };
                if b.ui(ui, "") {
                    c.run("RTL", move |hub| hub.rtl(sysid));
                }
            });
        }
    }

    fn change(&mut self, ui: &mut Ui, g: &Grid, v: &VehicleState, c: &Commands) {
        let t = theme::of(ui.ctx());
        let (i, sysid) = (&mut self.inputs, v.sysid);
        let input = |ui: &mut Ui, text: &mut String, hint: String| {
            ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(56.0));
        };
        let u = units::of(ui.ctx());
        let number = |q, s: &str| u.parse(q, s).map(|n| n as f32);
        g.heading(ui, t, 10, "Speed & altitude", "");

        let plane = matches!(v.vehicle_class, VehicleClass::Plane | VehicleClass::Vtol);
        let refused = plane && v.firmware == Firmware::ArduPlane && !["auto", "guided"].contains(&v.mode_name.to_lowercase().as_str());
        g.put(ui, 11, 0, 3, true, |ui, _| {
            let label = if plane { "Airspeed" } else { "Speed" };
            if refused {
                ui.colored_label(t.warn, format!("{label} ⚠"))
                    .on_hover_text("ArduPlane only changes speed in Auto or Guided; in other modes it refuses");
            } else {
                ui.label(label);
            }
            input(ui, &mut i.speed, u.number(Quantity::Speed, if plane { v.airspeed } else { v.groundspeed }, 1));
            ui.weak(u.label(Quantity::Speed));
        });
        let speed = number(Quantity::Speed, &i.speed).filter(|s| *s > 0.0);
        let clicked = g.put(ui, 11, 3, 1, speed.is_some(), |ui, size| button(ui, size, "Change Speed", None).clicked());
        if let Some(s) = speed.filter(|_| clicked) {
            let (kind, name) = if plane { (0.0, "airspeed") } else { (1.0, "ground speed") };
            c.number(
                format!("Change {name} to {}", u.format(Quantity::Speed, s, 1)),
                sysid,
                178,
                [kind, s, -1.0, Z, Z, Z, Z],
            );
        }

        g.put(ui, 12, 0, 3, true, |ui, _| {
            ui.label("Altitude")
                .on_hover_text("New target altitude; where the vehicle is going stays the same");
            input(ui, &mut i.alt, u.number(Quantity::Alt, v.alt_rel, 0));
            ui.weak(u.label(Quantity::Alt));
            combo(ui, 90.0, FRAMES[i.frame].1, |ui| {
                for (n, f) in FRAMES.iter().enumerate() {
                    ui.selectable_value(&mut i.frame, n, f.1);
                }
            });
        });
        let alt = number(Quantity::Alt, &i.alt);
        let clicked = g.put(ui, 12, 3, 1, alt.is_some(), |ui, size| button(ui, size, "Change Altitude", None).clicked());
        if let Some(alt) = alt.filter(|_| clicked) {
            let ((frame, name), transfer) = (FRAMES[i.frame], c.transfer.clone());
            c.run(format!("Change altitude to {} ({name})", u.format(Quantity::Alt, alt, 1)), move |hub| {
                // Now or not at all: an altitude sent minutes later would be a surprise.
                let _one = transfer.try_lock().map_err(|_| "a mission is being read or written")?;
                mcs_vehicle::mission::change_altitude(hub, sysid, alt, frame)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quick_mode_exists() {
        for fw in [Firmware::ArduPlane, Firmware::ArduCopter, Firmware::ArduRover, Firmware::ArduSub, Firmware::Px4] {
            for name in quick_modes(fw) {
                assert!(modes::modes(fw).iter().any(|m| m.name.eq_ignore_ascii_case(name)), "{fw:?} {name}");
            }
        }
    }
}
