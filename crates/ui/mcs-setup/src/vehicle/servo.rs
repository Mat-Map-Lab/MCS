//! VEHICLE > Servo Output (src/vehicle/ServoOutput.tsx, servoParams.ts): each output's live
//! position, reverse, function, min, trim and max, written as they are changed. [`ServoTable`] is
//! for any page that shows some outputs (ESC Calibration).

use mcs_ui::tr;
use std::time::{Duration, Instant};

use egui::{self, Align, Align2, Button, FontId, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use mcs_vehicle::vehicle::VehicleState;

use super::grid;
use super::kit::{self, Writes};
use super::value::{Look, ValueBox};
use mcs_pages::params::{Params, View, number};
use mcs_pages::setup_screen::{Body, Cx};
use mcs_platform::settings::Key;
use mcs_ui::theme::{self, Theme};

const OUTPUTS: u8 = 32;
/// The position bar's scale, µs.
const LOW: f64 = 800.0;
const HIGH: f64 = 2200.0;
const DEFAULT_STEPS: [u32; 4] = [1, 5, 10, 100];
/// A step of 10000 µs is already past any servo's range.
const MOST: u32 = 10_000;
const STEPS: Key<Vec<u32>> = Key::new("setup.servoSteps.v1", || DEFAULT_STEPS.into());
const STEP: Key<usize> = Key::new("setup.servoStepIdx", || 0);
/// Dragging the trim keeps Min and Max the same distance from it.
const EQUIDISTANT: Key<bool> = Key::new("setup.servoEquidistant", || false);
/// Many clicks on an arrow are written once, this long after the last.
const SETTLE: Duration = Duration::from_millis(500);

fn steps() -> [u32; 4] {
    let saved: Option<[u32; 4]> = STEPS.get().try_into().ok();
    saved.filter(|s| s.iter().all(|n| (1..=MOST).contains(n))).unwrap_or(DEFAULT_STEPS)
}

/// The outputs this vehicle has, from 1.
pub fn outputs(p: &View) -> Vec<u8> {
    (1..=OUTPUTS).filter(|n| p.param(&format!("SERVO{n}_FUNCTION")).is_some()).collect()
}

/// Min and Max the same distance either side of `trim`: half of what they are apart now, less
/// where a documented range ends.
fn equidistant(trim: f64, min: f64, max: f64, lowest: Option<f64>, highest: Option<f64>) -> (f64, f64) {
    let mut d = ((max - min) / 2.0).floor();
    d = lowest.map_or(d, |l| d.min(trim - l));
    d = highest.map_or(d, |h| d.min(h - trim)).max(0.0);
    (trim - d, trim + d)
}

#[derive(Default)]
pub struct ServoPage {
    tools: StepTools,
    table: ServoTable,
}

impl Body for ServoPage {
    fn scrolls(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let p = cx.p;
        if p.firmware() == Some(mcs_vehicle::modes::Firmware::Px4) {
            ui.weak(
                tr!("Servo Output is for ArduPilot vehicles. PX4 assigns its outputs with its own actuator parameters (PWM_MAIN_…, PWM_AUX_…): see VEHICLE › Full Parameter Tree."),
            );
            return;
        }
        kit::bar(ui, cx, tr!("servo outputs"), Writes::AtOnce, |ui| self.tools.ui(ui));
        let rows = outputs(p);
        if !rows.is_empty() {
            self.table.ui(ui, cx.params, p, cx.vehicle, &rows);
        } else if !p.list.params.is_empty() {
            ui.add_space(12.0);
            ui.weak(format!("  {}", tr!("This parameter list has no servo outputs (SERVO1_FUNCTION …).")));
        }
    }
}

/// How far an arrow goes, and Equidistant: for every page with a [`ServoTable`].
#[derive(Default)]
pub struct StepTools {
    /// The amounts being typed.
    typing: Option<[String; 4]>,
}

impl StepTools {
    pub fn ui(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let (all, now) = (steps(), STEP.get().min(3));
        ui.weak(tr!("Arrow step"));
        ui.spacing_mut().item_spacing.x = 0.0;
        let parse = |s: &String| s.trim().parse().ok().filter(|n| (1..=MOST).contains(n));
        let mut save = false;
        if let Some(typing) = &mut self.typing {
            for text in typing.iter_mut() {
                let bad = parse(text).is_none();
                let field = egui::TextEdit::singleline(text).margin(vec2(4.0, 2.0)).align(Align2::CENTER_CENTER);
                let field = if bad { field.text_color(t.danger_text) } else { field };
                let r = ui
                    .add_sized([46.0, 26.0], field)
                    .on_hover_text(tr!("A whole number, 1 … {MAX_STEP}", MAX_STEP = MOST));
                save |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
        } else {
            for (i, m) in all.iter().enumerate() {
                let hint = tr!("Each ▲ ▼ click, wheel notch or Up / Down key changes the value by {m} µs", m);
                if toggle(ui, &t, &format!("{m}×"), i == now, 46.0).on_hover_text(hint).clicked() {
                    STEP.set(&i);
                }
            }
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(6.0);
        let small = |text| Button::new(text).min_size(vec2(28.0, 26.0));
        let Some(typing) = &self.typing else {
            if ui.add(small("✎")).on_hover_text(tr!("Edit the four amounts")).clicked() {
                self.typing = Some(all.map(|n| n.to_string()));
            }
            super::tree::separator(ui);
            let on = EQUIDISTANT.get();
            let hint = if on {
                tr!("On: dragging a trim slider also sets Min and Max the same distance either side of the trim (half the present Min … Max span)")
            } else {
                tr!("Off: a trim slider moves only the trim. Turn on to keep Min and Max the same distance either side of it")
            };
            if toggle(ui, &t, tr!("Equidistant"), on, 96.0).on_hover_text(hint).clicked() {
                EQUIDISTANT.set(&!on);
            }
            return;
        };
        let good: Vec<u32> = typing.iter().filter_map(parse).collect();
        let all_good = good.len() == 4;
        save |= ui.add_enabled(all_good, small("✓")).on_hover_text(tr!("Save these amounts (Enter)")).clicked();
        if ui.button(tr!("Defaults")).on_hover_text(tr!("Back to 1 / 5 / 10 / 100")).clicked() {
            self.typing = Some(DEFAULT_STEPS.map(|n| n.to_string()));
        }
        let cancel = ui.button(tr!("Cancel")).on_hover_text(tr!("Keep the amounts as they were (Esc)")).clicked();
        if save && all_good {
            STEPS.set(&good);
        }
        if cancel || (save && all_good) || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.typing = None;
        }
    }
}

fn toggle(ui: &mut Ui, t: &Theme, text: &str, on: bool, width: f32) -> egui::Response {
    let b = if on {
        theme::colored(text, t.accent_dim, t.accent)
    } else {
        Button::new(text)
    };
    ui.add_sized([width, 26.0], b)
}

/// #, Position, Drag trim, Reverse, Function, Min, Trim, Max.
const WIDTHS: [f32; 8] = [36.0, 256.0, 256.0, 66.0, 236.0, 102.0, 102.0, 102.0];

/// The columns' names and hints.
fn heads() -> [(&'static str, &'static str); 8] {
    [
        ("#", ""),
        (tr!("servo output table column: live position" => "Position"), ""),
        (
            tr!("Drag trim"),
            tr!("Drag to set the trim (800 … 2200 µs, the Position bar's scale); written when let go"),
        ),
        (tr!("servo output table column: reversed" => "Reverse"), ""),
        (tr!("servo output table column: SERVOn_FUNCTION" => "Function"), ""),
        (tr!("servo output table column: SERVOn_MIN" => "Min"), tr!("Lowest PWM the output sends (µs)")),
        (
            tr!("servo output table column: SERVOn_TRIM" => "Trim"),
            tr!("PWM at the center / neutral position (µs)"),
        ),
        (tr!("servo output table column: SERVOn_MAX" => "Max"), tr!("Highest PWM the output sends (µs)")),
    ]
}
const ROW: f32 = 28.0;

fn columns(row: Rect) -> [Rect; 8] {
    let mut x = row.left();
    WIDTHS.map(|w| {
        let cell = Rect::from_min_size(pos2(x, row.top()), vec2(w, row.height()));
        x += w;
        cell.shrink2(vec2(8.0, 0.0))
    })
}

#[derive(Default)]
pub struct ServoTable {
    /// The trim slider being dragged: its output, and where it is.
    drag: Option<(u8, f64)>,
}

impl ServoTable {
    pub fn ui(&mut self, ui: &mut Ui, params: &Params, p: &View, v: Option<&VehicleState>, rows: &[u8]) {
        let t = theme::of(ui.ctx());
        let width: f32 = WIDTHS.iter().sum();
        ScrollArea::horizontal().id_salt("servos").auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (head, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
            ui.painter().rect_filled(head, 0.0, t.bg_panel);
            ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, t.border));
            for (cell, (name, hint)) in columns(head).into_iter().zip(heads()) {
                let (align, at) = match name {
                    "#" => (Align2::RIGHT_CENTER, cell.right_center()),
                    _ => (Align2::LEFT_CENTER, cell.left_center()),
                };
                ui.painter().text(at, align, name, theme::bold(12.0), t.text_muted);
                if !hint.is_empty() {
                    ui.interact(cell, ui.scope_id().with(name), Sense::hover()).on_hover_text(hint);
                }
            }
            ScrollArea::vertical().auto_shrink([true, true]).show(ui, |ui| {
                for n in rows {
                    let (r, hover) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
                    if hover.contains_pointer() {
                        ui.painter().rect_filled(r, 0.0, t.hover());
                    }
                    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.row_line));
                    let row = Row {
                        t: &t,
                        params,
                        p,
                        n: *n,
                        pwm: v.filter(|v| v.connected).and_then(|v| v.servo_outputs.get(usize::from(*n) - 1)).copied(),
                    };
                    ui.push_id(n, |ui| row.ui(ui, columns(r), &mut self.drag));
                }
            });
        });
    }
}

struct Row<'a> {
    t: &'a Theme,
    params: &'a Params,
    p: &'a View,
    n: u8,
    pwm: Option<u16>,
}

fn inside<R>(ui: &mut Ui, cell: Rect, tag: &str, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let row = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().id_salt(tag).max_rect(cell).layout(row), draw).inner
}

impl Row<'_> {
    fn name(&self, what: &str) -> String {
        format!("SERVO{}_{what}", self.n)
    }

    fn range(&self, what: &str) -> Option<(f64, f64)> {
        self.p.meta(&self.name(what)).and_then(|m| m.range)
    }

    /// What a drag to `to` writes: the trim, and with Equidistant Min and Max. The end it widens
    /// first, so the vehicle's trim stays between them.
    fn dragged(&self, to: f64) -> Vec<(String, f64)> {
        let value = |what: &str| self.p.value(&self.name(what));
        let Some(now) = value("TRIM") else { return Vec::new() };
        let trim = self.range("TRIM").map_or(to.round(), |(lo, hi)| to.round().min(hi).max(lo));
        let new = (self.name("TRIM"), trim);
        let (Some(min), Some(max), true) = (value("MIN"), value("MAX"), EQUIDISTANT.get()) else {
            return vec![new];
        };
        let ends = equidistant(trim, min, max, self.range("MIN").map(|r| r.0), self.range("MAX").map(|r| r.1));
        let ends = [(self.name("MIN"), ends.0), (self.name("MAX"), ends.1)];
        let [min, max] = ends;
        if trim >= now { vec![max, new, min] } else { vec![min, new, max] }
    }

    fn ui(&self, ui: &mut Ui, cells: [Rect; 8], drag: &mut Option<(u8, f64)>) {
        let (t, p) = (self.t, self.p);
        let preview = drag.filter(|d| d.0 == self.n).map_or(Vec::new(), |d| self.dragged(d.1));
        let value = |what: &str| {
            let name = self.name(what);
            preview.iter().find(|x| x.0 == name).map(|x| x.1).or_else(|| p.value(&name))
        };
        let [min, trim, max] = ["MIN", "TRIM", "MAX"].map(value);
        let function = value("FUNCTION").unwrap_or(0.0);
        let on = p.editable();
        let number_color = if function == 0.0 { t.text_muted } else { t.text };
        ui.painter()
            .text(cells[0].right_center(), Align2::RIGHT_CENTER, self.n, theme::bold(12.0), number_color);
        self.bar(ui, cells[1], [min, trim, max]);
        if function == 0.0 {
            ui.multiply_opacity(0.65);
        }
        self.slider(ui, cells[2], drag, on);

        let missing = |ui: &mut Ui| drop(ui.weak("–"));
        inside(ui, cells[3].translate(vec2(14.0, 0.0)), "reverse", |ui| {
            let Some(r) = value("REVERSED") else { return missing(ui) };
            let mut reversed = r != 0.0;
            if ui.add_enabled(on, egui::Checkbox::without_text(&mut reversed)).clicked() {
                self.params.write(&self.name("REVERSED"), f64::from(u8::from(reversed)));
            }
        });
        inside(ui, cells[4], "function", |ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
            let name = self.name("FUNCTION");
            let new = match p.meta(&name).filter(|m| !m.values.is_empty()) {
                Some(m) => {
                    ui.add_enabled_ui(on, |ui| grid::choose(ui, "function", m, function, 218.0, |v, l| format!("{l} - {v}")))
                        .inner
                }
                // No docs: the number itself.
                None => {
                    ValueBox::new(ui.scope_id().with(&name), function, true)
                        .right()
                        .width(70.0)
                        .read_only(!on)
                        .ui(ui)
                        .1
                }
            };
            if let Some(v) = new {
                self.params.write(&name, v);
            }
        });
        let upside_down = matches!((min, max), (Some(a), Some(b)) if a >= b);
        let outside = trim.is_some_and(|x| min.is_some_and(|m| x < m) || max.is_some_and(|m| x > m));
        for (cell, what, value, bad) in [
            (cells[5], "MIN", min, upside_down),
            (cells[6], "TRIM", trim, outside),
            (cells[7], "MAX", max, upside_down),
        ] {
            inside(ui, cell, what, |ui| match value {
                Some(v) => self.number(ui, what, v, bad, on),
                None => missing(ui),
            });
        }
    }

    /// The box with ▲ ▼ beside it: a click is the documented increment times the arrow step.
    fn number(&self, ui: &mut Ui, what: &str, value: f64, bad: bool, on: bool) {
        ui.spacing_mut().item_spacing.x = 0.0;
        let name = self.name(what);
        let increment = self.p.meta(&name).and_then(|m| m.increment).filter(|i| *i > 0.0).unwrap_or(1.0);
        let steps = steps();
        let step = increment * f64::from(*steps.get(STEP.get()).unwrap_or(&steps[3]));
        let id = ui.scope_id().with("box");
        let look = match (bad, self.p.being_written(&name)) {
            (true, _) => Look::Bad,
            (_, Some(_)) => Look::Pending,
            _ => Look::Plain,
        };
        let arrows = Rect::from_min_size(pos2(ui.max_rect().left() + 70.0, ui.max_rect().center().y - 11.0), vec2(16.0, 22.0));
        let nudge = if on { arrows_ui(ui, arrows, step) } else { 0.0 };
        let b = ValueBox::new(id, value, true).right().width(70.0).look(look).read_only(!on);
        let (r, new) = b.step(Some(step), self.range(what)).settle(SETTLE).nudge(nudge).ui(ui);
        if bad {
            r.on_hover_text(if what == "TRIM" {
                tr!("Trim must be between Min and Max")
            } else {
                tr!("Min must be below Max")
            });
        }
        if let Some(v) = new {
            self.params.write(&name, v);
        }
    }

    /// The output now, with marks at its min, trim and max.
    fn bar(&self, ui: &mut Ui, cell: Rect, marks: [Option<f64>; 3]) {
        let t = self.t;
        let r = Rect::from_center_size(cell.center(), vec2(cell.width(), 18.0));
        let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        paint.rect_filled(r, 3.0, t.bg_input);
        let pwm = self.pwm.filter(|x| *x > 0);
        if let Some(x) = pwm {
            paint.rect_filled(r.with_max_x(along(r, f64::from(x))), 3.0, t.accent_dim);
        }
        let colors = [t.text_muted.gamma_multiply(0.7), t.warn, t.text_muted.gamma_multiply(0.7)];
        for (x, color) in marks.into_iter().zip(colors) {
            if let Some(x) = x.filter(|x| *x > 0.0) {
                paint.vline(along(r, x), r.y_range(), Stroke::new(1.0, color));
            }
        }
        paint.rect_stroke(r, 3.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
        let text = pwm.map_or("–".into(), |x| x.to_string());
        paint.text(r.center(), Align2::CENTER_CENTER, text, theme::semibold(12.0), t.text);
        let hint = pwm.map_or(tr!("No output reported").into(), |x| format!("{x} µs"));
        ui.interact(r, ui.scope_id().with("position"), Sense::hover()).on_hover_text(hint);
    }

    /// The trim on the bar's scale, so its thumb is under the bar's mark. Written when let go.
    fn slider(&self, ui: &mut Ui, cell: Rect, drag: &mut Option<(u8, f64)>, on: bool) {
        let t = self.t;
        let Some(trim) = self.p.value(&self.name("TRIM")) else {
            return drop(inside(ui, cell, "trim", |ui| ui.weak("–")));
        };
        let sense = if on { Sense::click_and_drag() } else { Sense::hover() };
        let r = ui.interact(cell.shrink2(vec2(0.0, 4.0)), ui.scope_id().with("drag"), sense);
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
            let part = f64::from(((at.x - cell.left()) / cell.width()).clamp(0.0, 1.0));
            *drag = Some((self.n, (LOW + part * (HIGH - LOW)).round()));
        }
        let held = drag.filter(|d| d.0 == self.n).map(|d| d.1);
        if let Some(to) = held.filter(|_| !r.is_pointer_button_down_on()) {
            *drag = None;
            self.params.write_together(self.dragged(to));
        }
        let shown = held.unwrap_or(trim);
        let y = cell.center().y;
        ui.painter().hline(cell.x_range(), y, Stroke::new(4.0, t.bg_raised));
        let color = if !on {
            t.text_muted
        } else if r.hovered() || held.is_some() {
            t.text
        } else {
            t.warn
        };
        ui.painter().circle_filled(pos2(along(cell, shown), y), 7.0, color);
        let trim = number(shown, true);
        r.on_hover_text(if EQUIDISTANT.get() {
            tr!("{trim} µs: Min and Max move with it (Equidistant)", trim)
        } else {
            format!("{trim} µs")
        });
    }
}

/// Where a PWM is on the bar.
fn along(r: Rect, pwm: f64) -> f32 {
    r.left() + r.width() * ((pwm - LOW) / (HIGH - LOW)).clamp(0.0, 1.0) as f32
}

/// ▲ over ▼; held down they repeat. How many steps, up or down.
fn arrows_ui(ui: &mut Ui, r: Rect, step: f64) -> f64 {
    const HOLD: Duration = Duration::from_millis(400);
    const REPEAT: Duration = Duration::from_millis(60);
    let t = theme::of(ui.ctx());
    let (up, down) = r.split_top_bottom_at_y(r.center().y);
    let mut by = 0.0;
    for (r, mark, sign) in [(up, "▲", 1.0), (down, "▼", -1.0)] {
        let id = ui.scope_id().with(mark);
        let b = ui.interact(r, id, Sense::drag());
        let now = Instant::now();
        let next: Option<Instant> = ui.data(|d| d.get_temp(id));
        if b.is_pointer_button_down_on() {
            if next.is_none_or(|n| now >= n) {
                by += sign;
                let wait = if next.is_none() { HOLD } else { REPEAT };
                ui.data_mut(|d| d.insert_temp(id, now + wait));
            }
            ui.ctx().request_repaint();
        } else if next.is_some() {
            ui.data_mut(|d| d.remove::<Instant>(id));
        }
        let fill = match (b.is_pointer_button_down_on(), b.hovered()) {
            (true, _) => t.accent_dim,
            (_, true) => t.button_hover(),
            _ => t.bg_raised,
        };
        ui.painter().rect(r, 0.0, fill, Stroke::new(1.0, t.border), StrokeKind::Inside);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, mark, FontId::proportional(7.0), t.text);
        let word = if sign > 0.0 { "+" } else { "−" };
        b.on_hover_text(format!("{word}{}", number(step, false)));
    }
    by
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_the_same_distance_from_the_trim() {
        assert_eq!(equidistant(1500.0, 1100.0, 1900.0, None, None), (1100.0, 1900.0));
        assert_eq!(equidistant(1600.0, 1100.0, 1901.0, None, None), (1200.0, 2000.0));
        assert_eq!(equidistant(900.0, 1100.0, 1900.0, Some(800.0), Some(2200.0)), (800.0, 1000.0));
        assert_eq!(equidistant(1500.0, 1900.0, 1100.0, None, None), (1500.0, 1500.0));
    }
}
