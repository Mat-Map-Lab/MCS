//! What VEHICLE's setup pages are made of (src/vehicle/setupKit.tsx). A page is usually:
//!
//! ```ignore
//! fn scrolls(&self) -> bool { false }                      // the page has its own bar
//! fn status(&self, cx) -> .. { kit::mark(cx, status::compass) }
//! fn ui(&mut self, ui, cx) {
//!     if kit::px4_note(ui, cx, "Compass setup") { return; }
//!     kit::bar(ui, cx, "compasses", Writes::AtOnce, |ui| {});  // Refresh Params, where the values are from
//!     kit::scroll(ui, |ui| {
//!         self.runner.banner(ui, cx);                      // "Reboot needed: …", when something waits
//!         kit::section(ui, "Failsafe", |ui| {
//!             kit::help(ui, "What this is for.");
//!             Field::new("BATT_LOW_VOLT").label("Low voltage").ui(ui, cx.params, cx.p); // written at once
//!         });
//!     });
//! }
//! ```
//!
//! [`Runner`] sends a calibration command and shows the answer; [`messages`] shows what the
//! vehicle says meanwhile.

use mcs_ui::tr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use egui::{self, Color32, FontId, Frame, Margin, RichText, Stroke, Ui, vec2};
use mcs_vehicle::calibration::SetupCommand;

use super::grid;
use super::status::{Get, Status};
use super::value::{Look, ValueBox};
use super::warnings;
use mcs_pages::params::{Params, View, number, with_bit};
use mcs_pages::setup_screen::Cx;
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::theme;

/// What the page does with the parameters.
#[derive(Clone, Copy, Default)]
pub enum Writes<'a> {
    #[default]
    AtOnce,
    Never,
    /// As this says.
    Else(&'a str),
}

pub fn toolbar(ui: &mut Ui, cx: &Cx<'_>, what: &str, tools: impl FnOnce(&mut Ui)) {
    toolbar_with(ui, cx, what, Writes::AtOnce, tools);
}

/// Refresh Params, the page's own `tools`, and what can be done with the parameters there are.
pub fn toolbar_with(ui: &mut Ui, cx: &Cx<'_>, what: &str, writes: Writes, tools: impl FnOnce(&mut Ui)) {
    let (t, p) = (theme::of(ui.ctx()), cx.p);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        ui.spacing_mut().interact_size.y = 26.0;
        if p.loading.is_some() {
            let b = egui::Button::new(tr!("Cancel")).min_size(vec2(126.0, 26.0));
            if ui.add(b).on_hover_text(tr!("Stop reading; the parameters shown stay as they are")).clicked() {
                cx.params.cancel_reading();
            }
        } else {
            let b = theme::colored(tr!("⟳ Refresh Params"), t.danger_dim, t.danger).min_size(vec2(126.0, 26.0));
            let b = ui.add_enabled(p.connected() && p.writing.is_none(), b);
            if b.on_hover_text(tr!("Read all parameters from the vehicle")).clicked() {
                cx.params.ask_refresh_autopilot();
            }
        }
        super::tree::separator(ui);
        let before = ui.cursor().left();
        tools(ui);
        if ui.cursor().left() != before {
            super::tree::separator(ui);
        }
        let source = &p.list.source;
        let (text, color) = if let Some((done, of)) = p.loading {
            let progress = if of > 0 { format!("{done} / {of}") } else { String::new() };
            (tr!("Reading parameters… {progress}", progress), t.text_muted)
        } else if p.list.params.is_empty() {
            let text = if p.connected() {
                tr!("No parameters read yet: Refresh Params.").into()
            } else {
                tr!("Connect a vehicle to see its {what}.", what)
            };
            (text, t.text_muted)
        } else {
            match writes {
                Writes::Never => (tr!("Read-only, from the parameters ({source}).", source), t.text_muted),
                _ if !p.editable() => {
                    let text = tr!(
                        "These parameters weren't read from the connected vehicle on this connection ({source}): shown only, not written. Refresh Params reads them.",
                        source
                    );
                    (text, t.warn)
                }
                Writes::Else(note) => (note.into(), t.text_muted),
                Writes::AtOnce => (tr!("Changes are written to the vehicle straight away.").into(), t.text_muted),
            }
        };
        ui.colored_label(color, text);
    });
    ui.add_space(8.0);
}

/// [`toolbar_with`] over the page's own room, with a line under it.
pub fn bar(ui: &mut Ui, cx: &Cx<'_>, what: &str, writes: Writes, tools: impl FnOnce(&mut Ui)) {
    ui.spacing_mut().item_spacing.y = 0.0;
    Frame::new()
        .inner_margin(Margin {
            left: 8,
            right: 8,
            top: 6,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            toolbar_with(ui, cx, what, writes, tools);
        });
    let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() - 0.5, line);
}

/// The rest of the page, scrolling.
pub fn scroll(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        Frame::new()
            .inner_margin(Margin {
                left: 12,
                right: 12,
                top: 8,
                bottom: 16,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                body(ui);
            });
    });
}

/// The parameters are the shown autopilot's, or a file's while nothing is connected: they say how
/// it is set up.
pub fn are_its_own(p: &View) -> bool {
    p.editable() || (!p.connected() && p.list.component.is_none() && !p.list.params.is_empty())
}

/// `of` from the autopilot's full list: the mark beside the page's name.
pub fn mark(cx: &Cx<'_>, of: fn(Get) -> Status) -> Status {
    if !are_its_own(cx.p) {
        return None;
    }
    of(&|n| cx.p.param(n).map(|p| p.value))
}

/// `n` parts side by side, in as many equal columns of at least `min` as fit.
pub fn columns(ui: &mut Ui, min: f32, n: usize, part: impl FnMut(&mut Ui, usize)) {
    columns_of(ui, min, 24.0, n, part);
}

/// With `gap` between them; no more columns than parts.
pub fn columns_of(ui: &mut Ui, min: f32, gap: f32, n: usize, mut part: impl FnMut(&mut Ui, usize)) {
    let room = ui.available_width();
    let fit = (((room + gap) / (min + gap)) as usize).max(1);
    // Sections fill the width; fields keep the columns of the ones under each other.
    let columns = if gap < 24.0 { fit.min(n) } else { fit };
    let width = (room + gap) / columns as f32 - gap;
    for first in (0..n).step_by(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in first..(first + columns).min(n) {
                ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.push_id(i, |ui| part(ui, i));
                });
            }
        });
    }
}

/// Over a part of a section.
pub fn heading(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    ui.add_space(4.0);
    ui.label(RichText::new(text.to_uppercase()).font(theme::bold(12.0)).color(color));
    ui.add_space(2.0);
}

/// A number to type that is no parameter.
pub fn typed(ui: &mut Ui, label: &str, unit: &str, text: &mut String, empty: &str, hint: &str) {
    let t = theme::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        label_ui(ui, label, super::battery::LABEL).on_hover_text(hint);
        let field = egui::TextEdit::singleline(text).hint_text(empty).margin(vec2(5.0, 2.0));
        ui.add_sized([80.0, 22.0], field.align(egui::Align2::RIGHT_CENTER)).on_hover_text(hint);
        ui.label(RichText::new(unit).size(11.0).color(t.text_muted));
    });
}

fn label_ui(ui: &mut Ui, label: &str, width: f32) -> egui::Response {
    let text = egui::Label::new(RichText::new(label).color(theme::of(ui.ctx()).text_muted));
    if width == 0.0 {
        return ui.add(text);
    }
    let left = egui::Layout::left_to_right(egui::Align::Center);
    let r = ui.allocate_ui_with_layout(vec2(width, 24.0), left, |ui| {
        ui.set_min_width(width);
        ui.add(text.truncate())
    });
    r.inner
}

/// A bordered part of a page.
pub fn section<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    section_with(ui, title, |_| {}, body)
}

/// With something beside its title.
pub fn section_with<R>(ui: &mut Ui, title: &str, beside: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui) -> R) -> R {
    let head = |ui: &mut Ui| {
        ui.label(RichText::new(title).font(theme::bold(13.0)));
        beside(ui);
    };
    framed(ui, title, head, |ui| {
        ui.add_space(4.0);
        body(ui)
    })
}

/// A section with a title line of its own making.
pub fn framed<R>(ui: &mut Ui, id: &str, head: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui) -> R) -> R {
    let t = theme::of(ui.ctx());
    let frame = Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
    let r = ui.push_id(id, |ui| {
        frame.inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                head(ui);
            });
            body(ui)
        })
    });
    ui.add_space(10.0);
    r.inner.inner
}

/// A muted explanation in a section.
pub fn help(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    ui.label(RichText::new(text).size(12.0).color(color));
    ui.add_space(4.0);
}

/// A rounded mark: "IMU 1 ✓".
pub fn chip(ui: &mut Ui, text: &str, color: Option<Color32>) -> egui::Response {
    let t = theme::of(ui.ctx());
    let frame = Frame::new().fill(t.chip).corner_radius(10.0).inner_margin(Margin::symmetric(8, 1));
    let frame = frame.stroke(Stroke::new(1.0, color.unwrap_or(t.border)));
    let text = RichText::new(text).size(12.0).color(color.unwrap_or(t.text));
    frame.show(ui, |ui| ui.label(text)).response
}

/// One parameter, written as soon as it is changed: a drop-down of its documented values, else a
/// number box. "–" when the vehicle doesn't have it.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    name: &'a str,
    label: Option<&'a str>,
    unit: Option<&'a str>,
    label_width: f32,
    width: f32,
    number: bool,
    bits: bool,
    show_value: bool,
    enabled: bool,
    twin: Option<&'a str>,
}

impl<'a> Field<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            label: None,
            unit: None,
            label_width: 0.0,
            width: 80.0,
            number: false,
            bits: false,
            show_value: false,
            enabled: true,
            twin: None,
        }
    }

    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// The label at least this wide, so that fields under each other line up.
    #[must_use]
    pub fn label_width(mut self, width: f32) -> Self {
        self.label_width = width;
        self
    }

    /// Of the number box.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Instead of the documented unit.
    #[must_use]
    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = Some(unit);
        self
    }

    /// A number box even where the values have names (a pin).
    #[must_use]
    pub fn number(mut self) -> Self {
        self.number = true;
        self
    }

    /// A bitmask: a check box per documented bit.
    #[must_use]
    pub fn bits(mut self) -> Self {
        self.bits = true;
        self
    }

    /// Names with their numbers: "Loiter - 5".
    #[must_use]
    pub fn show_value(mut self) -> Self {
        self.show_value = true;
        self
    }

    #[must_use]
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    /// Another parameter that gets the same value whenever this one is written.
    #[must_use]
    pub fn twin(mut self, name: Option<&'a str>) -> Self {
        self.twin = name;
        self
    }

    fn write(&self, params: &Params, v: f64) {
        match self.twin {
            None => params.write(self.name, v),
            Some(twin) => params.write_together(vec![(self.name.into(), v), (twin.into(), v)]),
        }
    }

    pub fn ui(self, ui: &mut Ui, params: &Params, p: &View) {
        let name = self.name;
        let t = theme::of(ui.ctx());
        let (param, meta) = (p.param(name), p.meta(name));
        let hint = meta.map_or(name.to_string(), |m| match (m.display_name.as_str(), m.description.as_str()) {
            ("", "") => name.to_string(),
            (a, "") => format!("{a} ({name})"),
            (a, b) => format!("{a} ({name}): {b}"),
        });
        let row = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().interact_size.y = 24.0;
            if let Some(label) = self.label {
                label_ui(ui, label, self.label_width).on_hover_text(&hint);
            }
            let (Some(param), Some(value)) = (param, p.value(name)) else {
                ui.weak("–").on_hover_text(tr!("{name} isn't in this vehicle's parameter list", name));
                return;
            };
            let on = p.editable() && self.enabled && !meta.is_some_and(|m| m.read_only);
            let look = if p.being_written(name).is_some() { Look::Pending } else { Look::Plain };
            match meta {
                Some(m) if self.bits && !m.bitmask.is_empty() => {
                    ui.add_enabled_ui(on, |ui| {
                        if look == Look::Pending {
                            ui.visuals_mut().override_text_color = Some(t.warn);
                        }
                        ui.push_id(name, |ui| {
                            if let Some((bit, set)) = grid::bits(ui, m, value) {
                                params.write_bit(name, bit, set);
                            }
                        });
                    });
                }
                Some(m) if !m.values.is_empty() && !self.number => {
                    ui.add_enabled_ui(on, |ui| {
                        if look == Look::Pending {
                            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, t.warn);
                        }
                        let named = |v: f64, l: &str| if self.show_value { format!("{l} - {v}") } else { l.to_string() };
                        if let Some(v) = grid::choose(ui, name, m, value, 180.0, named) {
                            self.write(params, v);
                        }
                    });
                }
                _ => {
                    let (step, range) = (meta.and_then(|m| m.increment), meta.and_then(|m| m.range));
                    let b = ValueBox::new(ui.scope_id().with(name), value, p.is_integer(param)).right().width(self.width);
                    let b = b.step(step, range).settle(std::time::Duration::from_millis(600));
                    let (r, new) = b.look(look).read_only(!on).ui(ui);
                    r.on_hover_text(&hint);
                    if let Some(v) = new {
                        self.write(params, v);
                    }
                }
            }
            let unit = self.unit.or(meta.map(|m| m.units.as_str())).unwrap_or_default();
            if !unit.is_empty() {
                ui.label(RichText::new(unit).size(11.0).color(t.text_muted));
            }
        };
        if self.bits && meta.is_some_and(|m| !m.bitmask.is_empty()) {
            ui.vertical(row);
        } else {
            ui.horizontal(row);
        }
        if let Some(w) = warnings::of(p, name, p.value(name)) {
            warnings::ui(ui, &w);
        }
    }
}

/// Is it documented as several bits?
pub fn is_bitmask(p: &View, name: &str) -> bool {
    p.meta(name).is_some_and(|m| !m.bitmask.is_empty())
}

/// `v` as the vehicle shows it.
pub fn shown(p: &View, name: &str) -> String {
    let integer = p.param(name).is_some_and(|x| p.is_integer(x));
    p.value(name).map_or("–".into(), |v| number(v, integer))
}

/// `value` with one bit set or cleared (the parameter isn't written).
pub fn bit(value: f64, n: u32, on: bool) -> f64 {
    with_bit(value, n, on)
}

#[derive(Default)]
struct Ran {
    busy: Option<String>,
    /// Accepted or not, and the words.
    result: Option<(bool, String)>,
}

/// Sends one command at a time and shows the answer.
#[derive(Clone, Default)]
pub struct Runner(Arc<Mutex<Ran>>);

impl Runner {
    fn ran(&self) -> std::sync::MutexGuard<'_, Ran> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_busy(&self) -> bool {
        self.ran().busy.is_some()
    }

    /// The last answer: accepted or not, and its words.
    pub fn result(&self) -> Option<(bool, String)> {
        self.ran().result.clone()
    }

    pub fn clear(&self) {
        self.ran().result = None;
    }

    /// Send it and wait, on a thread; `then` gets the vehicle's answer there.
    pub fn run(&self, params: &Params, sysid: u8, command: SetupCommand, label: &str, then: impl FnOnce(Result<&str, &str>) + Send + 'static) {
        let mut ran = self.ran();
        if ran.busy.is_some() {
            return;
        }
        *ran = Ran {
            busy: Some(label.into()),
            result: None,
        };
        drop(ran);
        let (me, label) = (self.clone(), label.to_string());
        params.away_async("setup command", move |params| async move {
            let result = match command {
                SetupCommand::Reboot => params.reboot_async(sysid).await,
                other => params.hub().setup_command_async(sysid, other).await,
            };
            then(result.as_deref().map_err(String::as_str));
            let (ok, words) = match result {
                Ok(w) => (true, w),
                Err(w) => (false, w),
            };
            *me.ran() = Ran {
                busy: None,
                result: Some((ok, format!("{label}: {words}"))),
            };
        });
    }

    /// "Level: waiting for the vehicle…", then the answer.
    pub fn ui(&self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let ran = self.ran();
        if let Some(busy) = &ran.busy {
            ui.weak(tr!("{busy}: waiting for the vehicle…", busy));
        } else if let Some((ok, text)) = &ran.result {
            ui.colored_label(if *ok { t.accent } else { t.danger_text }, text);
        }
    }

    /// ⟳ Reboot autopilot.
    pub fn reboot_button(&self, ui: &mut Ui, cx: &Cx<'_>) {
        let t = theme::of(ui.ctx());
        let v = cx.vehicle.filter(|v| v.connected);
        let armed = v.is_some_and(|v| v.armed);
        let watches = mcs_vehicle::page_link::only_watches();
        let hint = if watches {
            mcs_pages::WATCHES.tr()
        } else if armed {
            tr!("Disarm first: the autopilot refuses to reboot while armed")
        } else {
            tr!("Restart the autopilot (the link drops for a few seconds)")
        };
        ui.add_enabled_ui(v.is_some() && !armed && !watches && !self.is_busy(), |ui| {
            let ask = Confirm {
                id: ui.scope_id().with(("reboot", v.map(|v| v.sysid))),
                label: tr!("⟳ Reboot autopilot"),
                question: tr!("Reboot now?"),
                how: How::As("reboot"),
                fill: t.danger_dim,
                border: t.danger,
                size: vec2(150.0, 26.0),
            };
            if ask.ui(ui, hint)
                && let Some(v) = v
            {
                self.run(
                    cx.params,
                    v.sysid,
                    SetupCommand::Reboot,
                    tr!("command being sent: reboot the autopilot" => "Reboot"),
                    |_| {},
                );
            }
        });
    }

    /// What waits for a restart, and the button for it.
    pub fn banner(&self, ui: &mut Ui, cx: &Cx<'_>) {
        let waits = cx.p.reboot_needed();
        if waits.is_empty() {
            return;
        }
        banner(ui, |ui| {
            let t = theme::of(ui.ctx());
            ui.label(RichText::new(tr!("Reboot needed:")).font(theme::bold(t.font_size)));
            ui.label(if let [name] = waits {
                tr!("{name} takes effect after the autopilot restarts.", name)
            } else {
                tr!("{names} take effect after the autopilot restarts.", names = waits.join(", "))
            });
            self.reboot_button(ui, cx);
            self.ui(ui);
        });
    }
}

/// Something to act on, across the page.
pub fn banner(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let t = theme::of(ui.ctx());
    let frame = Frame::new()
        .fill(t.warn.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, t.warn))
        .corner_radius(4.0);
    frame.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            body(ui);
        });
    });
    ui.add_space(10.0);
}

/// What the vehicle says since `since` (a calibration's progress and result), oldest first.
pub fn messages(ui: &mut Ui, cx: &Cx<'_>, since: Instant) {
    let t = theme::of(ui.ctx());
    let frame = Frame::new().fill(t.bg_input).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
    frame.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(tr!("Messages from the vehicle")).font(theme::bold(12.0)).color(t.text_muted));
        let of = cx.vehicle.map(|v| v.sysid);
        let mut last: Vec<_> = cx.messages.since(of, since).take(8).collect();
        last.reverse();
        if last.is_empty() {
            ui.weak(tr!("None yet."));
        }
        for m in last {
            let color = match m.severity {
                0..=3 => t.danger_text,
                4 => t.warn,
                _ => t.text,
            };
            ui.label(RichText::new(&m.text).font(FontId::monospace(12.0)).color(color));
        }
    });
}

/// Why a calibration can't start now.
pub fn blocked(cx: &Cx<'_>) -> Option<&'static str> {
    match cx.vehicle {
        None => Some(tr!("Connect a vehicle first")),
        Some(v) if !v.connected => Some(tr!("The vehicle isn't connected (no heartbeat)")),
        Some(v) if v.armed => Some(tr!("Disarm first: the autopilot calibrates only while disarmed")),
        _ => None,
    }
}

/// These pages are for ArduPilot. True: this was shown, and nothing else is to be.
pub fn px4_note(ui: &mut Ui, cx: &Cx<'_>, what: &str) -> bool {
    let px4 = cx.p.firmware() == Some(mcs_vehicle::modes::Firmware::Px4);
    if px4 {
        ui.weak(tr!(
            "{what} is for ArduPilot vehicles. On PX4 use QGroundControl's Sensors / Radio / Power pages, or VEHICLE › Full Parameter Tree.",
            what
        ));
    }
    px4
}
