//! The page (src/system/RtkInject.tsx).

use egui::{self, Align, Color32, FontId, Id, Layout, Margin, Response, RichText, Sense, Stroke, TextEdit, Ui, UiBuilder, vec2};
use mcs_rtk::rtcm::Constellation;
use mcs_rtk::{RtkState, RtkStatus};
use mcs_ui::tr;

use super::super::widgets;
use super::settings::{BAUD_RATES, Kind, parse_ntrip_url};
use super::{RtkInject, show};
use crate::Env;
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::theme;
use mcs_ui::units;

/// The widths of the app's fields.
const PORT: f32 = 60.0;
const HOST: f32 = 158.0;

const SYSTEMS: [(Constellation, &str); 4] = [
    (Constellation::Gps, "GPS"),
    (Constellation::Glonass, "GLONASS"),
    (Constellation::Galileo, "Galileo"),
    (Constellation::Beidou, "BeiDou"),
];

/// One of a few choices beside each other.
pub fn toggle(ui: &mut Ui, text: &str, on: bool) -> Response {
    let t = theme::of(ui.ctx());
    let button = egui::Button::new(text);
    ui.add(if on {
        button.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent))
    } else {
        button
    })
}

/// A label at a row's start or before a field; short ones line up.
fn label(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    let width = ui.label(RichText::new(text).color(color)).rect.width();
    if width < 52.0 {
        ui.add_space(52.0 - width);
    }
}

fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        add(ui)
    })
    .inner
}

/// A text field taken on Enter or on leaving it; Escape puts the old value back. Known by its name:
/// rows coming and going above it don't lose what is being typed.
fn field(ui: &mut Ui, name: &str, value: &str, width: f32, hint: &str) -> Option<String> {
    let id = Id::unique(("rtk", name));
    let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| value.to_string());
    let edit = TextEdit::singleline(&mut text).id(id.with("edit")).desired_width(width).hint_text(hint);
    let r = ui.add(
        edit.font(egui::TextStyle::Monospace)
            .align(egui::Align2::LEFT_CENTER)
            .password(name == "Password"),
    );
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    let edited = ui.data_mut(|d| d.remove_temp::<String>(id)).is_some();
    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
    (edited && r.lost_focus() && !escaped && text != value).then_some(text)
}

fn port(ui: &mut Ui, name: &str, value: u16) -> Option<u16> {
    let text = field(ui, name, &value.to_string(), PORT, "")?;
    text.trim().parse().ok().filter(|p| *p > 0)
}

/// A choice with an explanation under it.
fn choice(ui: &mut Ui, on: &mut bool, text: &str, help: &str) -> bool {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let changed = ui.checkbox(on, text).changed();
        let margin = Margin { left: 22, ..Margin::ZERO };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.set_max_width(640.0);
            let color = theme::of(ui.ctx()).text_muted;
            ui.add(egui::Label::new(RichText::new(help).small().color(color)).wrap());
        });
        changed
    })
    .inner
}

/// A line of the status text.
fn line(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
}

const ROW: f32 = 28.0;

/// A table's row: its cells beside each other, a line under it.
fn cells(ui: &mut Ui, widths: &[f32], active: bool, height: f32, mut cell: impl FnMut(&mut Ui, usize)) {
    let t = theme::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), height), Sense::hover());
    if active {
        ui.painter().rect_filled(rect, 0.0, t.accent_dim);
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, t.row_line));
    let mut left = rect.left();
    for (i, w) in widths.iter().enumerate() {
        let place = egui::Rect::from_min_size(egui::pos2(left, rect.top()), vec2(*w, height)).shrink2(vec2(6.0, 0.0));
        left += w;
        let inside = UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(inside, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            cell(ui, i);
        });
    }
}

fn head(ui: &mut Ui, widths: &[f32], names: &[&str]) {
    let color = theme::of(ui.ctx()).text_muted;
    cells(ui, widths, false, 22.0, |ui, i| {
        if let Some(name) = names.get(i) {
            ui.label(RichText::new(*name).font(theme::semibold(12.0)).color(color));
        }
    });
}

fn text(ui: &mut Ui, s: impl Into<String>) -> Response {
    ui.label(RichText::new(s).size(12.0))
}

/// A button that changes the base or deletes.
fn confirm(ui: &mut Ui, key: &'static str, id: impl std::hash::Hash + std::fmt::Debug, enabled: bool, labels: [&str; 2], width: f32, hint: &str) -> bool {
    let t = theme::of(ui.ctx());
    let c = Confirm {
        id: Id::unique(("rtk confirm", id)),
        label: labels[0],
        question: labels[1],
        how: How::As(key),
        fill: t.bg_raised,
        border: t.border,
        size: vec2(width, 24.0),
    };
    let r = ui.add_enabled_ui(enabled, |ui| c.ui(ui, hint));
    if !enabled {
        r.response.on_hover_text(hint);
    }
    r.inner
}

impl RtkInject {
    pub fn ui(&mut self, ui: &mut Ui, env: Env<'_>) {
        if !self.was_drawn {
            self.list_ports(ui.ctx());
        }
        self.drawn = true;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        egui::ScrollArea::vertical().id_salt("rtk page").auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(20, 14)).show(ui, |ui| {
                ui.set_width(ui.available_width().min(820.0));
                self.contents(ui, env);
            });
        });
    }

    fn contents(&mut self, ui: &mut Ui, env: Env<'_>) {
        ui.scope(|ui| {
            ui.set_max_width(640.0);
            widgets::muted(
                ui,
                tr!("Corrections for an RTK GPS on the vehicle, sent over the vehicle link (GPS_RTCM_DATA). They come from a base GPS plugged into this PC, from an NTRIP caster on the internet, or from another program over TCP or UDP. The vehicle needs a 3D fix first; then it goes to RTK Float and RTK Fixed."),
            );
        });
        ui.add_space(12.0);
        let t = theme::of(ui.ctx());
        let frame = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
        frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            self.source(ui, env);
        });
        if self.is_connected() {
            stream(ui, &self.status);
        }
        self.vehicle_gps(ui, env);
        if self.settings.kind == Kind::Serial {
            self.survey_in(ui);
            self.saved_positions(ui);
        }
        ui.add_space(12.0);
    }

    fn source(&mut self, ui: &mut Ui, env: Env<'_>) {
        let (locked, connected) = (self.locked(), self.is_connected());
        row(ui, |ui| {
            label(ui, tr!("where RTK corrections come from" => "Source"));
            ui.spacing_mut().item_spacing.x = 4.0;
            for k in Kind::ALL {
                let r = ui.add_enabled_ui(!locked, |ui| toggle(ui, k.label(), self.settings.kind == k)).inner;
                let r = if connected {
                    r.on_disabled_hover_text(tr!("Disconnect to change the source"))
                } else {
                    r
                };
                if r.clicked() {
                    self.update(|s| s.kind = k);
                }
            }
        });
        match self.settings.kind {
            Kind::Serial => ui.add_enabled_ui(!locked, |ui| self.serial(ui)).inner,
            Kind::Ntrip => self.ntrip(ui, env, !locked),
            Kind::Tcp => ui.add_enabled_ui(!locked, |ui| self.tcp(ui)).inner,
            Kind::Udp => ui.add_enabled_ui(!locked, |ui| self.udp(ui)).inner,
        }
        row(ui, |ui| {
            let idle = !self.work.busy();
            let size = vec2(96.0, 24.0);
            let button = if connected {
                egui::Button::new(tr!("Disconnect"))
            } else {
                let t = theme::of(ui.ctx());
                theme::colored(tr!("Connect"), t.accent_dim, t.accent)
            };
            if ui.add_enabled(idle, button.min_size(size)).clicked() {
                let ctx = ui.ctx().clone();
                if connected { self.disconnect(&ctx) } else { self.connect(&ctx) }
            }
            let mut inject = self.settings.inject;
            if ui
                .add_enabled(idle, egui::Checkbox::new(&mut inject, tr!("Send corrections to the vehicle")))
                .changed()
            {
                self.set_inject(inject);
            }
            self.state(ui);
        });
    }

    fn state(&self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let source = self.status.source.as_deref().unwrap_or_default();
        let (text, color) = match self.status.state {
            RtkState::Off => (tr!("Not connected").into(), t.text_muted),
            RtkState::Connecting => (tr!("Connecting to {source}…", source), t.text_muted),
            RtkState::Connected => (tr!("Connected to {source}", source), t.accent),
            RtkState::Retrying => (
                tr!(
                    "{error}: trying again…",
                    error = self.status.error.as_deref().unwrap_or(tr!("packets lost" => "Lost"))
                ),
                t.danger_text,
            ),
        };
        line(ui, &text, color);
    }

    fn serial(&mut self, ui: &mut Ui) {
        row(ui, |ui| {
            label(ui, tr!("Port"));
            let now = self.settings.serial.port.clone();
            let mut options = vec![(String::new(), tr!("Pick a port…").to_string())];
            if !now.is_empty() && !self.ports.iter().any(|p| p.name == now) {
                options.push((now.clone(), tr!("{current} (not present)", current = now)));
            }
            for p in &self.ports {
                let about = if p.description.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", p.description)
                };
                options.push((p.name.clone(), format!("{}{about}", p.name)));
            }
            let shown = options.iter().find(|o| o.0 == now).map_or("", |o| &o.1);
            let combo = egui::ComboBox::from_id_salt("rtk port").selected_text(shown).width(240.0).truncate();
            let r = combo.show_ui(ui, |ui| {
                for (name, about) in &options {
                    if ui.selectable_label(*name == now, about).clicked() {
                        self.update(|s| s.serial.port.clone_from(name));
                    }
                }
            });
            if r.response.clicked() {
                // A base plugged in since the page opened.
                self.list_ports(ui.ctx());
            }
            label(ui, tr!("Baud"));
            let baud = self.settings.serial.baud;
            let combo = egui::ComboBox::from_id_salt("rtk baud").selected_text(baud.to_string()).width(80.0);
            combo.show_ui(ui, |ui| {
                for b in BAUD_RATES {
                    if ui.selectable_label(b == baud, b.to_string()).clicked() {
                        self.update(|s| s.serial.baud = b);
                    }
                }
            });
        });
        let mut on = self.settings.ublox_setup;
        let help = tr!(
            "It is told to send RTCM 3 corrections (base position, GPS, GLONASS, Galileo and BeiDou MSM4) and its survey-in progress, and a survey-in starts. Off: the base sends what it was set up to send."
        );
        if choice(ui, &mut on, tr!("Set up a u-blox base (M8P, F9P) when it connects"), help) {
            self.update(|s| s.ublox_setup = on);
        }
    }

    fn tcp(&mut self, ui: &mut Ui) {
        row(ui, |ui| {
            label(ui, tr!("Address"));
            if let Some(host) = field(ui, "TCP address", &self.settings.tcp.host, HOST, "192.168.1.30") {
                self.update(|s| s.tcp.host = host.trim().into());
            }
            label(ui, tr!("Port"));
            if let Some(p) = port(ui, "TCP port", self.settings.tcp.port) {
                self.update(|s| s.tcp.port = p);
            }
            widgets::small(ui, tr!("A TCP server that streams RTCM 3 (a base on the network, another program)."));
        });
    }

    fn udp(&mut self, ui: &mut Ui) {
        row(ui, |ui| {
            label(ui, tr!("Port"));
            if let Some(p) = port(ui, "UDP port", self.settings.udp.port) {
                self.update(|s| s.udp.port = p);
            }
            let mut local = self.settings.udp.local_only;
            if ui.checkbox(&mut local, tr!("This PC only (127.0.0.1)")).changed() {
                self.update(|s| s.udp.local_only = local);
            }
            widgets::small(ui, tr!("RTCM 3 sent to this port."));
        });
    }

    fn ntrip(&mut self, ui: &mut Ui, env: Env<'_>, enabled: bool) {
        ui.add_enabled_ui(enabled, |ui| self.caster(ui));
        row(ui, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                label(ui, tr!("Mount"));
                if let Some(mount) = field(ui, "Mountpoint", &self.settings.ntrip.mountpoint, HOST, tr!("MOUNTPOINT")) {
                    self.update(|s| s.ntrip.mountpoint = mount.trim().into());
                }
            });
            let asking = self.mounts.asking.busy();
            let ready = !asking && !self.settings.ntrip.caster.host.trim().is_empty();
            let button = egui::Button::new(if asking {
                tr!("waiting for the caster's answer" => "Asking…")
            } else {
                tr!("List mountpoints")
            })
            .min_size(vec2(120.0, 24.0));
            if ui
                .add_enabled(ready, button)
                .on_hover_text(tr!("Ask the caster for its source table"))
                .clicked()
            {
                self.list_mounts(ui.ctx());
            }
        });
        if !self.mounts.list.is_empty() {
            self.mount_table(ui, env, enabled);
        }
        ui.add_enabled_ui(enabled, |ui| {
            let mut send = self.settings.ntrip.send_position;
            let help = tr!("Needed by network streams (a virtual reference station, the nearest base): they send nothing without it. The caster then knows where the vehicle is. Sent every 10 s.");
            if choice(ui, &mut send, tr!("Send the vehicle's position to the caster"), help) {
                self.update(|s| s.ntrip.send_position = send);
            }
        });
    }

    fn caster(&mut self, ui: &mut Ui) {
        row(ui, |ui| {
            label(ui, tr!("Paste"));
            let hint = tr!("http://user:password@caster:2101/MOUNT (fills in the fields)");
            let width = ui.available_size_before_wrap().x - 20.0;
            if let Some((account, mount)) = field(ui, "Paste", "", width, hint).as_deref().and_then(parse_ntrip_url) {
                self.set_caster(|c| *c = account);
                if !mount.is_empty() {
                    self.update(|s| s.ntrip.mountpoint = mount);
                }
            }
        });
        let now = self.settings.ntrip.caster.clone();
        row(ui, |ui| {
            label(ui, tr!("Caster"));
            if let Some(host) = field(ui, "Caster", &now.host, HOST, "caster.example.com") {
                self.set_caster(|c| c.host = host.trim().into());
            }
            label(ui, tr!("Port"));
            if let Some(p) = port(ui, "Caster port", now.port) {
                self.set_caster(|c| c.port = p);
            }
        });
        row(ui, |ui| {
            label(ui, tr!("label: user name" => "User"));
            if let Some(user) = field(ui, "Username", &now.username, HOST, tr!("(none)")) {
                self.set_caster(|c| c.username = user);
            }
            label(ui, tr!("Password"));
            if let Some(password) = field(ui, "Password", &now.password, HOST, "") {
                self.set_caster(|c| c.password = password);
            }
        });
    }

    fn mount_table(&mut self, ui: &mut Ui, env: Env<'_>, enabled: bool) {
        let here = env.v.filter(|v| v.has_position).map(|v| (v.lat, v.lon));
        // Nearest first; sorted again once the vehicle is about a kilometer on, not in every frame.
        let about = here.map(|(lat, lon)| ((lat * 100.0) as i32, (lon * 100.0) as i32));
        if self.mounts.sorted != Some(about) {
            self.mounts.sorted = Some(about);
            let far = |m: &super::Mountpoint| distance(here, m).unwrap_or(f64::INFINITY);
            self.mounts.list.sort_by(|a, b| far(a).total_cmp(&far(b)).then_with(|| a.name.cmp(&b.name)));
        }
        const USE: f32 = 58.0;
        let width = ui.available_width() - USE - 14.0;
        let widths = [0.24 * width, 0.27 * width, 0.15 * width, 0.21 * width, 0.13 * width, USE];
        let last = if here.is_some() { tr!("Distance") } else { tr!("Country") };
        let mut picked = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            head(
                ui,
                &widths,
                &[
                    tr!("Mountpoint"),
                    tr!("Where"),
                    tr!("table column: the stream's data format" => "Format"),
                    tr!("Systems"),
                    last,
                    "",
                ],
            );
            let area = egui::ScrollArea::vertical().id_salt("rtk mounts").max_height(238.0);
            area.show_rows(ui, ROW, self.mounts.list.len(), |ui, shown| {
                for m in self.mounts.list.get(shown).unwrap_or_default() {
                    let active = m.name == self.settings.ntrip.mountpoint;
                    cells(ui, &widths, active, ROW, |ui, i| match i {
                        0 => {
                            text(ui, &m.name);
                            if m.needs_position {
                                widgets::small(ui, tr!("(network)")).on_hover_text(tr!("Needs the vehicle's position (a network stream)"));
                            }
                        }
                        1 => drop(text(ui, &m.identifier)),
                        2 => drop(text(ui, &m.format).on_hover_text(&m.format_details)),
                        3 => drop(text(ui, &m.nav_system)),
                        4 if here.is_some() => drop(text(ui, distance(here, m).map_or("–".into(), show::dist))),
                        4 => drop(text(ui, &m.country)),
                        _ => {
                            if ui
                                .add_enabled(enabled, egui::Button::new(tr!("button: use this mountpoint" => "Use")))
                                .clicked()
                            {
                                picked = Some((m.name.clone(), m.needs_position));
                            }
                        }
                    });
                }
            });
        });
        if let Some((name, needs_position)) = picked {
            self.update(|s| {
                s.ntrip.mountpoint = name;
                s.ntrip.send_position |= needs_position;
            });
            self.mounts = super::Mounts::default();
        }
    }

    fn survey_in(&mut self, ui: &mut Ui) {
        widgets::heading(ui, tr!("Survey-in"));
        ui.scope(|ui| {
            ui.set_max_width(640.0);
            widgets::small(
                ui,
                tr!("The base averages its position until it is within the accuracy and has run the time; then corrections start. u-blox recommends 5 m or less; 2 m and 60 s are usual. Once both are met the base stops averaging and keeps that position: for a better one, lower the accuracy or lengthen the time and restart. Save the position to use it again at this spot without waiting."),
            );
        });
        ui.add_space(6.0);
        let can = self.status.can_configure;
        row(ui, |ui| {
            label(
                ui,
                &tr!("survey-in: the position's accuracy, with its unit (m, ft)" => "Accuracy ({accuracyUnit})", accuracyUnit = show::short_unit()),
            );
            let now = self.settings.survey_in.clone();
            let mut accuracy = now.accuracy_m;
            let input = units::Input::new(units::Quantity::Short).decimals(2).width(PORT).range(0.01, 1000.0);
            if input.ui(ui, "Accuracy", &mut accuracy).changed() {
                self.update(|s| s.survey_in.accuracy_m = accuracy);
            }
            label(ui, tr!("Time (s)"));
            let time = field(ui, "Survey-in time", &now.duration_s.to_string(), PORT, "");
            if let Some(s) = time.and_then(|s| s.trim().parse::<u32>().ok()).filter(|s| (1..=86400).contains(s)) {
                self.update(|set| set.survey_in.duration_s = s);
            }
            let hint = if can {
                tr!("Start the survey-in again with these limits")
            } else {
                tr!("Connect the base GPS first")
            };
            let labels = [tr!("Restart survey-in"), tr!("Restart it?")];
            if confirm(ui, "rtkBase", "survey-in", can && !self.work.busy(), labels, 136.0, hint) {
                self.restart_survey_in(ui.ctx());
            }
        });
        ui.add_space(6.0);
        let t = theme::of(ui.ctx());
        let s = &self.status;
        if let Some(e) = &s.survey_in_error {
            line(ui, &tr!("The survey-in didn't start: {error}", error = e), t.warn);
        }
        if s.survey_in_starting {
            line(ui, tr!("Starting the survey-in…"), t.text);
        } else if let Some(sv) = &s.survey_in {
            let (state, color) = match (sv.valid, sv.active) {
                (true, _) => (tr!("Position is valid"), t.accent),
                (_, true) => (tr!("Surveying in…"), t.text),
                _ => (tr!("Not surveying"), t.text),
            };
            let observations = {
                let n = u64::from(sv.observations);
                show::count(n, &tr!("{n} observation" | "{n} observations" % n))
            };
            line(
                ui,
                &tr!("{state} · {secs} s · {observations}", state, secs = sv.duration_s, observations),
                color,
            );
            if let Some(p) = &sv.position {
                line(ui, &show::position(p), t.text);
            }
        } else {
            let text = if can {
                tr!("No survey-in reported yet.")
            } else {
                tr!("Connect the base GPS to survey in.")
            };
            line(ui, text, t.text_muted);
            if let Some(p) = &s.base {
                line(ui, &tr!("Fixed base at {position}", position = show::position(p)), t.accent);
            }
        }
        self.base_plot(ui);
        // A position still being averaged isn't one to keep.
        let done = self.status.survey_in.as_ref().is_none_or(|sv| sv.valid);
        if let Some(base) = self.status.base.clone().filter(|_| done) {
            ui.add_space(6.0);
            row(ui, |ui| {
                label(ui, tr!("Save as"));
                if let Some(name) = field(ui, "Name for this position", &self.name, HOST, tr!("Field name")) {
                    self.name = name;
                }
                if ui.button(tr!("Save position")).clicked() {
                    self.save_position(base);
                }
            });
        }
    }

    fn saved_positions(&mut self, ui: &mut Ui) {
        widgets::heading(ui, tr!("Saved base positions"));
        if self.positions.is_empty() {
            widgets::small(
                ui,
                tr!("None yet: survey in, then Save position. Use one only with the base's antenna at exactly that spot."),
            );
            return;
        }
        let can = self.status.can_configure;
        let (mut chosen, mut removed) = (None, None);
        const USE: f32 = 78.0;
        const REMOVE: f32 = 104.0;
        let width = ui.available_width() - USE - REMOVE;
        let widths = [0.26 * width, 0.74 * width, USE, REMOVE];
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            head(ui, &widths, &[tr!("Name"), tr!("table column: a saved base position" => "Position"), "", ""]);
            for p in &self.positions {
                let in_use = self.status.base.as_ref().is_some_and(|b| {
                    let same = |a: f64, b: f64| a.to_bits() == b.to_bits();
                    same(b.lat, p.position.lat) && same(b.lon, p.position.lon) && same(b.height_m, p.position.height_m)
                });
                cells(ui, &widths, in_use, ROW, |ui, i| match i {
                    0 => drop(text(ui, &p.name)),
                    1 => drop(text(ui, show::position(&p.position))),
                    2 => {
                        let hint = if can {
                            tr!("Make the base a fixed station here: corrections start at once")
                        } else {
                            tr!("Connect the base GPS first")
                        };
                        if confirm(
                            ui,
                            "rtkBase",
                            ("use", &p.id),
                            can && !self.work.busy(),
                            [tr!("button: use this base position" => "Use"), tr!("Use it?")],
                            USE - 12.0,
                            hint,
                        ) {
                            chosen = Some(p.position.clone());
                        }
                    }
                    _ => {
                        if confirm(ui, "delete", ("remove", &p.id), true, [tr!("Remove"), tr!("Remove it?")], REMOVE - 12.0, "") {
                            removed = Some(p.id.clone());
                        }
                    }
                });
            }
        });
        if let Some(p) = chosen {
            self.use_position(ui.ctx(), p);
        }
        if let Some(id) = removed {
            self.remove_position(&id);
        }
    }
}

/// How far a stream's base is from the vehicle, m; None when either isn't known.
fn distance(here: Option<(f64, f64)>, m: &super::Mountpoint) -> Option<f64> {
    let at = here.filter(|_| m.lat != 0.0 || m.lon != 0.0)?;
    Some(mcs_geo::distance_m(at, (m.lat, m.lon)))
}

/// What arrives, and what went to the vehicle.
fn stream(ui: &mut Ui, s: &RtkStatus) {
    let t = theme::of(ui.ctx());
    widgets::heading(ui, tr!("Received"));
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (system, name) in SYSTEMS {
            let on = s.constellations.contains(&system);
            let (fill, border, color) = if on {
                (t.accent_dim, t.accent, t.text)
            } else {
                (Color32::TRANSPARENT, t.border, t.text_muted)
            };
            let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(10.0);
            frame.inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
                ui.label(RichText::new(name).font(FontId::proportional(12.0)).color(color));
            });
        }
    });
    ui.add_space(6.0);
    line(ui, &received(s), t.text);
    if s.inject {
        line(ui, &sent(s), t.accent);
        if let Some(e) = &s.send_error {
            line(ui, e, t.warn);
        }
    } else {
        line(ui, tr!("Not sent to the vehicle (Send corrections to the vehicle is off)"), t.text_muted);
    }
    if s.waiting_for_position {
        let text = tr!("The caster waits for the vehicle's position: none yet (connect the vehicle; it needs a GPS fix).");
        line(ui, text, t.warn);
    }
    if s.naks > 0 {
        let n = u64::from(s.naks);
        let text = show::count(
            n,
            &tr!("The base refused {n} setting: it may not have some messages (an M8P has no Galileo)."
                | "The base refused {n} settings: it may not have some messages (an M8P has no Galileo)." % n),
        );
        line(ui, &text, t.warn);
    }
    if s.messages.is_empty() {
        return;
    }
    ui.add_space(6.0);
    let width = ui.available_width();
    let widths = [0.15 * width, 0.5 * width, 0.15 * width, 0.2 * width];
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        head(
            ui,
            &widths,
            &[
                tr!("Message"),
                tr!("What"),
                tr!("table column: how many received" => "Count"),
                tr!("table column: when last received" => "Last"),
            ],
        );
        for m in &s.messages {
            cells(ui, &widths, false, 22.0, |ui, i| {
                let shown = match i {
                    0 => m.number.to_string(),
                    1 => m.name.clone(),
                    2 => m.count.to_string(),
                    _ => show::ms_ago(m.ms_ago),
                };
                text(ui, shown);
            });
        }
    });
}

/// The stream's line: rate, messages, the last one, damaged ones.
fn received(s: &RtkStatus) -> String {
    let rate = tr!("{rate} kB/s", rate = format!("{:.2}", s.bytes_per_s / 1000.0));
    let messages = show::count(s.frames, &tr!("{n} message" | "{n} messages" % s.frames));
    let mut text = format!("{rate} · {messages}");
    if let Some(ms) = s.last_frame_ms_ago {
        text += " · ";
        text += &tr!("last: {ago}", ago = show::ms_ago(ms));
    }
    if s.bad_frames > 0 {
        text += " · ";
        text += &show::count(s.bad_frames, &tr!("{n} damaged" | "{n} damaged" % s.bad_frames));
    }
    text
}

fn sent(s: &RtkStatus) -> String {
    let mut text = show::count(s.sent, &tr!("{n} sent to the vehicle" | "{n} sent to the vehicle" % s.sent));
    if s.not_sent > 0 {
        text += " · ";
        text += &show::count(s.not_sent, &tr!("{n} not sent" | "{n} not sent" % s.not_sent));
    }
    if s.too_long > 0 {
        text += " · ";
        text += &show::count(s.too_long, &tr!("{n} too long" | "{n} too long" % s.too_long));
    }
    text
}
