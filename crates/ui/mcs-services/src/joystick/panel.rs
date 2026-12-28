//! The Joystick panel (src/panels/joystick/JoystickPanel.tsx): the profile (one of several setups for
//! this kind of vehicle) and its send rate; each axis row picks its device and
//! axis (or Detect, then move it), its job, stick or lever, reverse, expo and deadzone; each
//! button row a device's button and its job; then what the vehicle says about it, and On / Off.
//! While on, the setup can't be edited (a change would turn it off).

use mcs_ui::tr;
use std::time::{Duration, Instant};

use egui::{self, ComboBox, Id, Rect, RichText, Sense, Stroke, Ui, vec2};
use mcs_joystick::mapping::{
    AxisBinding, AxisTarget, ButtonAction, ButtonBinding, JoystickConfig, JoystickPreset, MAX_RATE, MIN_RATE, Output, OutputKind, Readings,
};
use mcs_joystick::pad::{PadInfo, device_name};
use mcs_joystick::runner::StopReason;
use mcs_vehicle::link::gcs_sysid;
use mcs_vehicle::modes;
use mcs_vehicle::vehicle::VehicleState;

use super::buttons::{Key, fixed_mode, items};
use super::checks::{Level, vehicle_checks};
use super::engine::{Handle, View, stop_text};
use super::setups::{MANUAL_AXES, PRESETS, firmware_of, manual_label, preset_label, preset_of, profile_label, with_ranges};
use crate::widgets::{choose, draft, muted, number, small};
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

/// How far (of the -1..1 range) an axis must move from where it was for Detect to take it.
const DETECT_TRAVEL: f32 = 0.5;
/// How long Detect waits for a move.
const DETECT: Duration = Duration::from_secs(15);

/// Asks as `joystickOn` does.
pub fn turn_on_button(ui: &mut Ui, sysid: u8, label: &str, hint: &str, look: (egui::Color32, egui::Color32), size: egui::Vec2) -> bool {
    let b = Confirm {
        // A confirmation started for one vehicle never turns it on for another one.
        id: Id::unique("joystick on").with((sysid, label)),
        label,
        question: tr!("Drive with the joystick?"),
        how: How::As("joystickOn"),
        fill: look.0,
        border: look.1,
        size,
    };
    b.ui(ui, hint)
}

/// What the user does with the profiles.
enum Change {
    Select(String),
    Add,
    Rename(String),
    Delete,
}

struct Detecting {
    row: usize,
    since: Instant,
    /// Where every axis was when it started.
    rest: Readings,
}

#[derive(Default)]
struct Adding {
    pick: Option<Key>,
    /// Buttons held at the last reading (None: not read yet: what is held then was all along).
    before: Option<Vec<Key>>,
}

pub struct Panel {
    /// The kind set up while no vehicle says.
    picked: JoystickPreset,
    /// The kind and profile drawn last.
    shown: (JoystickPreset, String),
    detecting: Option<Detecting>,
    adding: Option<Adding>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            picked: JoystickPreset::Rover,
            shown: (JoystickPreset::Rover, String::new()),
            detecting: None,
            adding: None,
        }
    }
}

/// The axis moved furthest from `before` (at least [`DETECT_TRAVEL`]), on any device.
fn moved_axis(before: &Readings, now: &Readings) -> Option<(String, u8)> {
    let mut best = None;
    let mut most = DETECT_TRAVEL;
    for (id, p) in now {
        let Some(was) = before.get(id) else { continue };
        for (i, (v, w)) in p.axes.iter().zip(&was.axes).enumerate() {
            if (v - w).abs() >= most {
                most = (v - w).abs();
                best = Some((id.clone(), i as u8));
            }
        }
    }
    best
}

fn held_buttons(pads: &Readings) -> Vec<Key> {
    let of = |(id, p): (&String, &mcs_joystick::pad::PadState)| {
        let down = p.buttons.iter().enumerate().filter(|b| *b.1);
        down.map(|(i, _)| (id.clone(), i as u16)).collect::<Vec<_>>()
    };
    pads.iter().flat_map(of).collect()
}

fn axis_name(d: Option<&PadInfo>, i: usize) -> String {
    d.and_then(|d| d.axes.get(i)).map_or_else(|| tr!("Axis {n}", n = i + 1), |a| a.name.clone())
}

fn button_name(d: Option<&PadInfo>, i: u16) -> String {
    d.and_then(|d| d.buttons.get(usize::from(i)))
        .cloned()
        .unwrap_or_else(|| tr!("Button {n}", n = i + 1))
}

/// A live value: a stick from the middle, a lever from its idle end.
fn bar(ui: &mut Ui, t: Theme, value: f32, lever: bool, reverse: bool) {
    let (r, response) = ui.allocate_exact_size(vec2(80.0, 8.0), Sense::hover());
    let v = value.clamp(-1.0, 1.0);
    let p = ui.painter();
    p.rect(r, 0.0, t.bg_input, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let x = |f: f32| r.left() + 1.0 + f * (r.width() - 2.0);
    let (from, to) = if lever {
        (0.0, if reverse { (1.0 - v) / 2.0 } else { f32::midpoint(v, 1.0) })
    } else {
        (0.5 + v.min(0.0) / 2.0, 0.5 + v.max(0.0) / 2.0)
    };
    p.rect_filled(Rect::from_x_y_ranges(x(from)..=x(to), r.y_range().shrink(1.0)), 0.0, t.accent);
    if !lever {
        p.vline(r.center().x, r.y_range().expand(2.0), Stroke::new(1.0, t.text_muted));
    }
    response.on_hover_text(format!("{value:.2}"));
}

fn led(ui: &mut Ui, t: Theme, on: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, if on { t.accent } else { t.border });
}

fn heading(ui: &mut Ui, t: Theme, text: &str, hint: &str) {
    let r = ui.label(RichText::new(text).color(t.text_muted));
    if !hint.is_empty() {
        r.on_hover_text(hint);
    }
}

/// A list with a width of its own: it doesn't resize with what is picked.
fn list(ui: &mut Ui, tag: impl egui::AsIdSalt, width: f32, shown: &str, add: impl FnOnce(&mut Ui)) -> egui::Response {
    let c = ComboBox::from_id_salt(tag).selected_text(shown).width(width).truncate().height(420.0);
    c.show_ui(ui, add).response
}

fn group(ui: &mut Ui, text: &str) {
    small(ui, text);
}

fn sent(out: Option<Output>, target: AxisTarget) -> String {
    use mcs_joystick::mapping::ManualAxis;
    match (out, target) {
        (Some(Output::Rc { channels }), AxisTarget::Channel { channel }) => {
            let v = channels.get(usize::from(channel).wrapping_sub(1)).filter(|v| **v != 0);
            v.map_or_else(|| "–".into(), u16::to_string)
        }
        (Some(Output::Manual { x, y, z, r, .. }), AxisTarget::Manual { axis }) => match axis {
            ManualAxis::X => x,
            ManualAxis::Y => y,
            ManualAxis::Z => z,
            ManualAxis::R => r,
        }
        .to_string(),
        _ => "–".into(),
    }
}

fn target_name(t: AxisTarget) -> String {
    match t {
        AxisTarget::Channel { channel } => tr!("Channel {channel}", channel),
        AxisTarget::Manual { axis } => manual_label(axis).into(),
    }
}

fn targets(output: OutputKind) -> Vec<AxisTarget> {
    match output {
        OutputKind::RcOverride => (1..=8).map(|channel| AxisTarget::Channel { channel }).collect(),
        OutputKind::ManualControl => MANUAL_AXES.map(|axis| AxisTarget::Manual { axis }).to_vec(),
    }
}

/// What the rows of one frame share.
struct Rows<'a> {
    t: Theme,
    view: &'a View,
    preset: JoystickPreset,
    pads: &'a Readings,
    held: &'a [Key],
    items: &'a [(String, String)],
    editable: bool,
}

impl Rows<'_> {
    fn info(&self, id: &str) -> Option<&PadInfo> {
        self.view.devices.iter().find(|d| d.id == id)
    }

    fn name(&self, id: &str) -> String {
        device_name(&self.view.devices, id)
    }

    fn button(&self, (id, i): &Key) -> String {
        format!("{} › {}", self.name(id), button_name(self.info(id), *i))
    }

    /// The devices plugged in, then any the setup uses that aren't.
    fn device_ids(&self, c: &JoystickConfig) -> Vec<String> {
        let mut ids: Vec<String> = self.view.devices.iter().map(|d| d.id.clone()).collect();
        ids.extend(c.devices().into_iter().filter(|d| self.info(d).is_none()));
        ids
    }

    fn pick_axis(&self, ui: &mut Ui, row: usize, c: &JoystickConfig, b: &mut AxisBinding) {
        let name = |id: &str, i: usize| format!("{} › {}", self.name(id), axis_name(self.info(id), i));
        let now = name(&b.device, b.input.into());
        let list = list(ui, ("axis", row), 260.0, &now, |ui| {
            for id in self.device_ids(c) {
                let info = self.info(&id);
                group(
                    ui,
                    &if info.is_some() {
                        self.name(&id)
                    } else {
                        tr!("{name} (not plugged in)", name = self.name(&id))
                    },
                );
                let used = c.axes.iter().filter(|a| a.device == id).map(|a| usize::from(a.input) + 1).max();
                for i in 0..info.map_or(0, |d| d.axes.len()).max(used.unwrap_or(0)) {
                    let on = b.device == id && usize::from(b.input) == i;
                    if ui.selectable_label(on, name(&id, i)).clicked() && !on {
                        (b.device, b.input) = (id.clone(), i as u8);
                        b.lever = info.and_then(|d| d.axes.get(i)).map_or(b.lever, |a| a.lever);
                    }
                }
            }
        });
        list.on_hover_text(now);
    }

    fn job(&self, a: Option<&ButtonAction>) -> String {
        match a {
            None => tr!("a joystick button does nothing" => "Nothing").into(),
            Some(ButtonAction::JoystickOff) => tr!("Joystick off").into(),
            Some(ButtonAction::VehicleButton { index }) => tr!("Vehicle button {n} (BTN{n}_FUNCTION)", n = index),
            Some(ButtonAction::Bank { item }) => match fixed_mode(item) {
                Some(m) => tr!("a button that sets this flight mode" => "Mode {savedModeName}", savedModeName = m),
                None => {
                    let label = self.items.iter().find(|i| i.0 == *item).map(|i| i.1.clone());
                    label.unwrap_or_else(|| tr!("Deleted button").into())
                }
            },
        }
    }

    /// What a button does; Some: picked just now (Some(None): nothing).
    fn pick_job(&self, ui: &mut Ui, tag: impl egui::AsIdSalt, now: Option<&ButtonAction>) -> (egui::Response, Option<Option<ButtonAction>>) {
        let mut picked = None;
        let bank = |item: String| Some(ButtonAction::Bank { item });
        let r = list(ui, tag, 260.0, &self.job(now), |ui| {
            let mut offer = |ui: &mut Ui, a: Option<ButtonAction>| {
                let on = a.as_ref() == now;
                if ui.selectable_label(on, self.job(a.as_ref())).clicked() && !on {
                    picked = Some(a);
                }
            };
            offer(ui, None);
            offer(ui, Some(ButtonAction::JoystickOff));
            if self.preset == JoystickPreset::Sub {
                group(ui, tr!("Sub: the vehicle's button (BTNn_FUNCTION)"));
                for index in 0..16 {
                    offer(ui, Some(ButtonAction::VehicleButton { index }));
                }
            }
            group(ui, tr!("Flight modes (set at once; RTL asks as set for it)"));
            let all = modes::modes(firmware_of(self.preset));
            for m in all {
                offer(ui, bank(format!("mode:{}", m.name)));
            }
            let item = now.and_then(|a| if let ButtonAction::Bank { item } = a { Some(item.as_str()) } else { None });
            let mode = item.and_then(fixed_mode);
            if mode.is_some_and(|n| !all.iter().any(|m| m.name == n)) {
                offer(ui, now.cloned());
            }
            group(ui, tr!("Actions tab buttons (their confirmation applies)"));
            for (id, _) in self.items {
                offer(ui, bank(id.clone()));
            }
            if mode.is_none() && item.is_some_and(|n| !self.items.iter().any(|i| i.0 == n)) {
                offer(ui, now.cloned());
            }
        });
        (r, picked)
    }
}

impl Panel {
    pub fn ui(&mut self, ui: &mut Ui, js: &Handle, v: Option<&VehicleState>) {
        let of_vehicle = v.and_then(|v| preset_of(v.firmware));
        let preset = of_vehicle.unwrap_or(self.picked);
        js.read_for_panel();
        let view = js.view(preset);
        let shown = (preset, view.profile.clone());
        if self.shown != shown {
            // What waits for a move or a button was for another setup.
            (self.shown, self.detecting, self.adding) = (shown, None, None);
        }
        // The live values are read only while the panel says it is shown.
        ui.ctx().request_repaint_after(Duration::from_millis(700));
        let width = ui.available_width() - 12.0;
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.vertical(|ui| {
                ui.set_max_width(width);
                self.head(ui, js, v, &view, preset, of_vehicle.is_some());
            });
            self.setup(ui, js, &view, preset, of_vehicle.is_some() && v.is_some_and(|v| v.connected));
            ui.vertical(|ui| {
                ui.set_max_width(width);
                muted(
                    ui,
                    tr!("Devices: Xbox-style gamepads and every other joystick, throttle, pedals or gamepad Windows lists as a game controller, read even while MCS isn't the active window. With several, the joystick turns off if any one it uses is unplugged. Actions tab buttons ask as set on SETTINGS › Confirmations: \"Click twice\" = press the button twice, \"Click, then hold\" = hold it."),
                );
            });
        });
    }

    fn head(&mut self, ui: &mut Ui, js: &Handle, v: Option<&VehicleState>, view: &View, preset: JoystickPreset, of_vehicle: bool) {
        let t = theme::of(ui.ctx());
        let v = v.filter(|v| v.connected && of_vehicle);
        let on = view.active.is_some();
        let blocked = view.snapshot.as_ref().and_then(|s| s.blocked.as_deref());
        ui.horizontal_wrapped(|ui| {
            heading(ui, t, tr!("Setup for"), "");
            if of_vehicle {
                ui.label(RichText::new(preset_label(preset)).font(theme::bold(t.font_size)))
                    .on_hover_text(tr!("The connected vehicle's kind"));
            } else {
                let kinds = PRESETS.map(|p| (p, preset_label(p)));
                if let Some(p) = choose(ui, "kind", 110.0, &preset, &kinds) {
                    self.picked = p;
                }
            }
            let message = match view.setup.output {
                OutputKind::RcOverride => "RC_CHANNELS_OVERRIDE",
                OutputKind::ManualControl => "MANUAL_CONTROL",
            };
            heading(ui, t, message, "");
            let size = vec2(190.0, 26.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if on {
                    let b = theme::colored(tr!("Joystick ON · Turn off"), t.danger_dim, t.danger);
                    let r = ui.add_sized(size, b).on_hover_text(tr!("Hand the sticks back to the RC radio (never asks)"));
                    if r.clicked() {
                        js.turn_off();
                    }
                    return;
                }
                let hint = match (v, blocked) {
                    (None, _) => tr!("Connect a vehicle of this kind"),
                    (_, Some(why)) => why,
                    _ => tr!("Start sending the sticks to the vehicle"),
                };
                let can = v.is_some() && blocked.is_none() && view.snapshot.is_some() && !view.starting;
                ui.add_enabled_ui(can, |ui| {
                    let sysid = v.map_or(0, |v| v.sysid);
                    if turn_on_button(ui, sysid, tr!("Turn joystick on"), hint, (t.accent_dim, t.accent), size) {
                        js.turn_on(sysid);
                    }
                })
                .response
                .on_disabled_hover_text(hint);
            });
        });
        self.status(ui, t, v.is_some(), view, blocked);
        let plugged: Vec<&str> = view.devices.iter().map(|d| d.name.as_str()).collect();
        let plugged = if plugged.is_empty() {
            tr!("no devices" => "none").into()
        } else {
            plugged.join(", ")
        };
        muted(
            ui,
            &tr!("Devices plugged in: {plugged}. Each axis and button below can use any of them.", plugged),
        );
        if v.is_none() {
            return;
        }
        for c in vehicle_checks(preset, &view.setup, |n| view.params.get(n).copied(), gcs_sysid()) {
            let color = match c.level {
                Level::Error => t.danger,
                Level::Warn => t.warn,
                Level::Ok => t.text_muted,
            };
            ui.horizontal_top(|ui| {
                ui.colored_label(color, "•");
                ui.add(egui::Label::new(RichText::new(c.text).color(color)).wrap());
            });
        }
    }

    fn status(&self, ui: &mut Ui, t: Theme, vehicle: bool, view: &View, blocked: Option<&str>) {
        let text = match (view.active, blocked) {
            (Some(id), _) => tr!(
                "Driving vehicle {active}. It turns off by itself if any of its devices, the link or the vehicle goes.",
                active = id
            ),
            _ if !vehicle => tr!("Off. Connect a vehicle of this kind to drive it.").into(),
            _ if view.starting => tr!("Off. Reading the vehicle's parameters to turn it on…").into(),
            (_, Some(why)) => tr!("Off: {blocked}.", blocked = why),
            _ => tr!("Off. Ready.").into(),
        };
        let on = view.active.is_some();
        let (fill, border) = if on {
            (t.bg_raised.lerp_to_gamma(t.warn, 0.18), t.warn)
        } else {
            (t.bg_raised, t.border)
        };
        let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(4.0);
        frame.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let font = if on {
                theme::semibold(t.font_size)
            } else {
                egui::FontId::proportional(t.font_size)
            };
            let mut job = egui::text::LayoutJob::default();
            job.append(&text, 0.0, egui::TextFormat::simple(font.clone(), t.text));
            if let Some((why, _)) = view.stopped.as_ref().filter(|s| !on && s.0 != StopReason::User) {
                let last = tr!("Last stop: {lastStop}.", lastStop = stop_text(*why).tr());
                job.append(&format!(" {last}"), 0.0, egui::TextFormat::simple(font, t.warn));
            }
            ui.add(egui::Label::new(job).wrap());
        });
    }

    fn setup(&mut self, ui: &mut Ui, js: &Handle, view: &View, preset: JoystickPreset, vehicle: bool) {
        let empty = Readings::new();
        let pads = view.snapshot.as_ref().map_or(&empty, |s| &s.pads);
        let held = held_buttons(pads);
        let items = items(&view.controls);
        let rows = Rows {
            t: theme::of(ui.ctx()),
            view,
            preset,
            pads,
            held: &held,
            items: &items,
            // Not between the click and the start either: that would refuse it.
            editable: view.active.is_none() && !view.starting,
        };
        if !rows.editable {
            (self.detecting, self.adding) = (None, None);
        }
        let mut c = view.setup.clone();
        let change = profile(ui, &rows, &mut c);
        self.detect(ui, &rows, &mut c);
        self.axes(ui, &rows, &mut c, vehicle);
        let mut reset = false;
        ui.horizontal(|ui| {
            self.add_axis(ui, &rows, &mut c);
            ui.add_enabled_ui(rows.editable && view.saved, |ui| {
                let b = Confirm {
                    id: Id::unique("joystick reset").with(preset_label(preset)),
                    label: tr!("Reset to MCS's default"),
                    question: tr!("Reset this setup?"),
                    how: How::As("delete"),
                    fill: rows.t.bg_raised,
                    border: rows.t.border,
                    size: vec2(180.0, 24.0),
                };
                reset = b.ui(
                    ui,
                    &tr!(
                        "Back to MCS's {presetLabel} setup for the devices plugged in",
                        presetLabel = preset_label(preset)
                    ),
                );
            });
        });
        self.buttons(ui, &rows, &mut c);
        if reset {
            // Detect would otherwise put the next move on the restored default's row.
            self.detecting = None;
            js.set_setup(preset, None);
        } else if rows.editable && c != view.setup {
            js.set_setup(preset, Some(&c));
        }
        // Last: what was edited above belongs to the profile drawn.
        let Some(change) = change.filter(|_| rows.editable) else { return };
        let done = js.change(|all| {
            match &change {
                Change::Select(name) => all.select_profile(preset, name),
                Change::Add => all.add_profile(preset),
                Change::Rename(name) => return all.rename_profile(preset, name),
                Change::Delete => all.delete_profile(preset),
            }
            true
        });
        if let (false, Change::Rename(name)) = (done, change) {
            toast::warn(ui.ctx(), tr!("There is already a profile \"{name}\"", name = name.trim()));
        }
    }

    /// The row waiting for a move takes the axis moved.
    fn detect(&mut self, ui: &Ui, rows: &Rows<'_>, c: &mut JoystickConfig) {
        let Some(d) = &mut self.detecting else { return };
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let row = c.axes.get_mut(d.row);
        let Some(b) = row.filter(|_| !escape && d.since.elapsed() < DETECT) else {
            self.detecting = None;
            return;
        };
        // A device first heard while waiting starts from where it is.
        for (id, p) in rows.pads {
            d.rest.entry(id.clone()).or_insert_with(|| p.clone());
        }
        if let Some((device, input)) = moved_axis(&d.rest, rows.pads) {
            let axis = rows.info(&device).and_then(|i| i.axes.get(usize::from(input)));
            b.lever = axis.map_or(b.lever, |a| a.lever);
            (b.device, b.input) = (device, input);
            self.detecting = None;
        }
    }

    fn start_detect(&mut self, row: usize, pads: &Readings) {
        self.detecting = Some(Detecting {
            row,
            since: Instant::now(),
            rest: pads.clone(),
        });
    }

    fn axes(&mut self, ui: &mut Ui, rows: &Rows<'_>, c: &mut JoystickConfig, vehicle: bool) {
        let (t, rc) = (rows.t, c.output == OutputKind::RcOverride);
        let on = rows.view.active.is_some();
        let ranged = with_ranges(c, |n| rows.view.params.get(n).copied());
        let out = rows.view.snapshot.as_ref().and_then(|s| s.output);
        let mut remove = None;
        egui::Grid::new("joystick axes").num_columns(9).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            heading(ui, t, tr!("Device and axis"), "");
            heading(ui, t, tr!("live value" => "Live"), "");
            heading(ui, t, tr!("what a joystick axis drives" => "Drives"), "");
            heading(
                ui,
                t,
                tr!("a joystick axis that rests at one end" => "Lever"),
                tr!("Rests at one end (trigger, throttle lever, slider, pedal): idle sends the channel's minimum. Off: a stick, centered sends trim."),
            );
            heading(ui, t, tr!("Reverse"), tr!("Stick: the other way. Lever: its idle end is the other one."));
            heading(
                ui,
                t,
                tr!("Expo"),
                tr!("-100 to 100: 0 straight, 100 gentle in the middle and fast at the edges"),
            );
            heading(ui, t, tr!("Deadzone %"), tr!("Percent of the travel near rest that counts as rest"));
            let (title, hint) = match (on, rc) {
                (true, true) => (tr!("value sent to the vehicle" => "Sent"), tr!("PWM sent (vehicle's RCn_MIN / TRIM / MAX)")),
                (true, false) => (tr!("value sent to the vehicle" => "Sent"), tr!("Value sent")),
                (false, true) => (
                    tr!("Preview"),
                    tr!("What would be sent if it were on (nothing goes out while it is off): PWM in the vehicle's RCn_MIN / TRIM / MAX"),
                ),
                (false, false) => (tr!("Preview"), tr!("What would be sent if it were on (nothing goes out while it is off)")),
            };
            heading(ui, t, title, hint);
            ui.end_row();

            let whole = c.clone();
            for (i, b) in c.axes.iter_mut().enumerate() {
                let waits = self.detecting.as_ref().is_some_and(|d| d.row == i);
                ui.horizontal(|ui| {
                    let (label, hint) = if waits {
                        (
                            tr!("Move it…"),
                            tr!("Move the stick, lever or pedal this row should use (click again or Esc to cancel)"),
                        )
                    } else {
                        (tr!("Detect"), tr!("Then move the stick, lever or pedal this row should use, on any device"))
                    };
                    let mut button = egui::Button::new(label);
                    if waits {
                        button = button.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
                    }
                    let can = rows.editable && rows.view.snapshot.is_some();
                    let clicked = ui
                        .add_enabled_ui(can, |ui| ui.add_sized([78.0, 24.0], button).on_hover_text(hint).clicked())
                        .inner;
                    if clicked && waits {
                        self.detecting = None;
                    } else if clicked {
                        self.start_detect(i, rows.pads);
                    }
                    ui.add_enabled_ui(rows.editable, |ui| rows.pick_axis(ui, i, &whole, b));
                });
                let rest = if b.lever { -1.0 } else { 0.0 };
                let live = rows.pads.get(&b.device).and_then(|p| p.axes.get(usize::from(b.input))).copied();
                bar(ui, t, live.unwrap_or(rest), b.lever, b.reverse);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(rows.editable, |ui| {
                        list(ui, ("target", i), 110.0, &target_name(b.target), |ui| {
                            for to in targets(whole.output) {
                                ui.selectable_value(&mut b.target, to, target_name(to));
                            }
                        });
                    });
                    if rc && vehicle {
                        let (text, color) = match ranged.axes.get(i).and_then(|a| a.range) {
                            Some(r) => (format!("{} / {} / {}", r.min, r.trim, r.max), t.text_muted),
                            None => (tr!("range not read").into(), t.warn),
                        };
                        ui.label(RichText::new(text).color(color).small())
                            .on_hover_text(tr!("The vehicle's RCn_MIN / TRIM / MAX"));
                    }
                });
                ui.add_enabled_ui(rows.editable, |ui| ui.checkbox(&mut b.lever, ""));
                ui.add_enabled_ui(rows.editable, |ui| ui.checkbox(&mut b.reverse, ""));
                for (what, value, min, max) in [("expo", &mut b.expo, -100.0, 100.0), ("deadzone", &mut b.deadzone, 0.0, 50.0)] {
                    ui.add_enabled_ui(rows.editable, |ui| {
                        let typed = number(ui, (what, i), f64::from(*value), 48.0);
                        if let Some(n) = typed.filter(|n| (min..=max).contains(n)) {
                            *value = n as f32;
                        }
                    })
                    .response
                    .on_hover_text(tr!("{min} to {max}", min, max));
                }
                ui.label(sent(out, b.target));
                if cross(ui, rows.editable, tr!("Remove this axis")) {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            self.detecting = None;
            c.axes.remove(i);
        }
    }

    fn add_axis(&mut self, ui: &mut Ui, rows: &Rows<'_>, c: &mut JoystickConfig) {
        let axes = rows
            .view
            .devices
            .iter()
            .flat_map(|d| d.axes.iter().enumerate().map(move |(i, a)| (d, i as u8, a.lever)));
        let free = { axes }.find(|(d, i, _)| !c.axes.iter().any(|a| a.device == d.id && a.input == *i));
        let hint = if free.is_some() {
            tr!("Then move the stick, lever or pedal it should use (or pick it in the new row)")
        } else {
            tr!("Plug a device in to see its axes")
        };
        let b = ui.add_enabled(rows.editable && free.is_some(), egui::Button::new(tr!("+ Add axis")));
        let clicked = b.on_hover_text(hint).on_disabled_hover_text(hint).clicked();
        let Some((d, input, lever)) = free.filter(|_| clicked) else { return };
        let all = targets(c.output);
        let unused = all.iter().find(|k| !c.axes.iter().any(|a| a.target == **k));
        let Some(target) = unused.or(all.first()) else { return };
        c.axes.push(AxisBinding {
            device: d.id.clone(),
            input,
            lever,
            target: *target,
            reverse: false,
            expo: 0.0,
            deadzone: 5.0,
            range: None,
        });
        // A new row waits for a move.
        self.start_detect(c.axes.len() - 1, rows.pads);
    }

    fn buttons(&mut self, ui: &mut Ui, rows: &Rows<'_>, c: &mut JoystickConfig) {
        let t = rows.t;
        let mut change: Option<(usize, Option<ButtonAction>)> = None;
        egui::Grid::new("joystick buttons").num_columns(4).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            heading(ui, t, tr!("Device and button"), "");
            ui.label("");
            heading(ui, t, tr!("Does (while the joystick is on)"), "");
            ui.end_row();
            for (i, b) in c.buttons.iter().enumerate() {
                let key = (b.device.clone(), b.button);
                ui.label(rows.button(&key));
                led(ui, t, rows.held.contains(&key));
                ui.add_enabled_ui(rows.editable, |ui| {
                    if let (_, Some(a)) = rows.pick_job(ui, ("job", i), Some(&b.action)) {
                        change = Some((i, a));
                    }
                });
                if cross(ui, rows.editable, tr!("Remove this button")) {
                    change = Some((i, None));
                }
                ui.end_row();
            }
            self.new_button(ui, rows, c);
        });
        match change {
            Some((i, Some(a))) => {
                if let Some(b) = c.buttons.get_mut(i) {
                    b.action = a;
                }
            }
            Some((i, None)) if i < c.buttons.len() => drop(c.buttons.remove(i)),
            _ => {}
        }
        let free = !free_buttons(rows, c).is_empty();
        let hint = if free {
            tr!("Then press the button on any device (or pick it in the new row) and choose what it does")
        } else {
            tr!("Plug a device with buttons in")
        };
        let b = ui.add_enabled(rows.editable && self.adding.is_none() && free, egui::Button::new(tr!("+ Add button")));
        if b.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
            self.adding = Some(Adding::default());
        }
        let held: Vec<String> = rows.held.iter().map(|k| rows.button(k)).collect();
        let held = if held.is_empty() {
            tr!("no buttons held" => "none").into()
        } else {
            held.join(", ")
        };
        muted(ui, &tr!("Held now: {heldNow}", heldNow = held));
    }

    /// The row "+ Add button" opens: the button pressed next on any device, else one picked, and
    /// its job.
    fn new_button(&mut self, ui: &mut Ui, rows: &Rows<'_>, c: &mut JoystickConfig) {
        let Some(adding) = &mut self.adding else { return };
        let free = free_buttons(rows, c);
        if rows.view.snapshot.is_some() {
            if let Some(before) = &adding.before
                && let Some(k) = rows.held.iter().find(|k| !before.contains(k) && free.contains(k))
            {
                adding.pick = Some(k.clone());
            }
            adding.before = Some(rows.held.to_vec());
        }
        let picked = adding.pick.clone().filter(|p| free.contains(p));
        let Some(mut key) = picked.or_else(|| free.first().cloned()) else {
            self.adding = None;
            return;
        };
        let r = list(ui, "new button", 260.0, &rows.button(&key), |ui| {
            for d in &rows.view.devices {
                let mut of = free.iter().filter(|k| k.0 == d.id).peekable();
                if of.peek().is_some() {
                    group(ui, &d.name);
                }
                for k in of {
                    if ui.selectable_label(*k == key, rows.button(k)).clicked() {
                        adding.pick = Some(k.clone());
                    }
                }
            }
        });
        r.on_hover_text(tr!("Press a button on any device to pick it"));
        led(ui, rows.t, rows.held.contains(&key));
        let (r, job) = rows.pick_job(ui, "new job", None);
        r.on_hover_text(tr!("Give the button a job (press a button on a device to pick it first)"));
        let cancel = cross(ui, true, tr!("Don't add a button"));
        ui.end_row();
        if let Some(Some(action)) = job {
            c.buttons.push(ButtonBinding {
                device: std::mem::take(&mut key.0),
                button: key.1,
                action,
            });
            self.adding = None;
        } else if cancel {
            self.adding = None;
        }
    }
}

/// The profile: which one, its name, new and delete; under it how often it sends.
fn profile(ui: &mut Ui, rows: &Rows<'_>, c: &mut JoystickConfig) -> Option<Change> {
    let (t, view) = (rows.t, rows.view);
    let mut change = None;
    let kind = preset_label(rows.preset);
    ui.horizontal(|ui| {
        heading(ui, t, tr!("a joystick setup with a name" => "Profile"), "");
        ui.add_enabled_ui(rows.editable, |ui| {
            let r = list(ui, "profile", 130.0, profile_label(&view.profile), |ui| {
                for name in &view.profiles {
                    let on = *name == view.profile;
                    if ui.selectable_label(on, profile_label(name)).clicked() && !on {
                        change = Some(Change::Select(name.clone()));
                    }
                }
            });
            r.on_hover_text(tr!("The setup shown below, and used when the joystick is turned on for this kind of vehicle"));
            let (r, name) = draft(ui, ("profile name", kind, &view.profile), profile_label(&view.profile), 120.0, "");
            r.on_hover_text(tr!("The profile's name"));
            if let Some(name) = name {
                change = Some(Change::Rename(name));
            }
            let new = ui.button(tr!("+ New profile"));
            if new.on_hover_text(tr!("A new profile, starting as a copy of this one")).clicked() {
                change = Some(Change::Add);
            }
            let several = view.profiles.len() > 1;
            let r = ui.add_enabled_ui(several, |ui| {
                let b = Confirm {
                    id: Id::unique("joystick profile delete").with((kind, &view.profile)),
                    label: tr!("Delete"),
                    question: tr!("Delete it?"),
                    how: How::As("delete"),
                    fill: t.bg_raised,
                    border: t.danger_dim,
                    size: vec2(84.0, 24.0),
                };
                if b.ui(ui, tr!("Delete this profile")) {
                    change = Some(Change::Delete);
                }
            });
            r.response.on_disabled_hover_text(tr!("The only profile can't be deleted"));
        });
    });
    ui.horizontal(|ui| {
        heading(ui, t, tr!("Send rate"), "");
        ui.add_enabled_ui(rows.editable, |ui| {
            let typed = number(ui, ("rate", kind, &view.profile), f64::from(c.rate_hz), 36.0);
            if let Some(n) = typed.map(f64::round).filter(|n| (f64::from(MIN_RATE)..=f64::from(MAX_RATE)).contains(n)) {
                c.rate_hz = n as u16;
            }
        })
        .response
        .on_hover_text(tr!(
            "How many times a second the sticks are sent, {min} to {max}. Lower it if a slow telemetry radio lags.",
            min = MIN_RATE,
            max = MAX_RATE
        ));
        ui.label("Hz");
    });
    change
}

fn free_buttons(rows: &Rows<'_>, c: &JoystickConfig) -> Vec<Key> {
    let all = rows.view.devices.iter().flat_map(|d| (0..d.buttons.len()).map(|i| (d.id.clone(), i as u16)));
    all.filter(|k| !c.buttons.iter().any(|b| b.device == k.0 && b.button == k.1)).collect()
}

fn cross(ui: &mut Ui, on: bool, hint: &str) -> bool {
    ui.add_enabled(on, egui::Button::new("✕")).on_hover_text(hint).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_joystick::pad::PadState;

    #[test]
    fn detect_takes_the_axis_moved_furthest_on_any_device() {
        let at = |a: [f32; 3], b: f32| {
            let pad = |axes: &[f32]| PadState {
                axes: axes.to_vec(),
                ..Default::default()
            };
            Readings::from([("a".into(), pad(&a)), ("b".into(), pad(&[b]))])
        };
        let rest = at([0.0, 0.0, -1.0], 0.0);
        assert_eq!(moved_axis(&rest, &at([0.2, -0.3, -1.0], 0.1)), None, "jitter");
        assert_eq!(moved_axis(&rest, &at([0.6, 0.0, 0.5], 0.0)), Some(("a".into(), 2)));
        assert_eq!(moved_axis(&rest, &at([0.0, 0.0, -1.0], -0.7)), Some(("b".into(), 0)));
        assert_eq!(moved_axis(&Readings::new(), &rest), None, "not there at the start");
    }
}
