//! Drawing the view a plugin describes (`mcs_plugin::view`, checked there), and what the user does
//! in it. Numbers with a quantity are in the user's units on the screen and SI to the plugin.

use std::collections::HashMap;

use egui::{self, Align2, Button, FontId, Label, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use egui_extras::{Column as Width, TableBuilder};
use mcs_plugin::manifest::PluginQuantity;
use mcs_plugin::view::{Action, Axis, Cell, Column, Item, MAX_TEXT, Series, TextStyle, View};
use serde_json::Value;

use super::params::quantity;
use crate::widgets;
use mcs_pages::graph::{line_color, nice_ticks};
use mcs_ui::theme;
use mcs_ui::tr;
use mcs_ui::units::{self, Input};

/// A control shows what the user chose until the plugin's view has it, this long at most, s.
const PENDING: f64 = 1.5;
const LABEL: f32 = 150.0;
const FIELD: f32 = 160.0;
const TABLE_HEIGHT: f32 = 300.0;
const CHART_HEIGHT: f32 = 180.0;

/// What the user chose and the plugin may not know yet: by control, with when.
pub type Pending = HashMap<String, (Value, f64)>;

/// Draws it; what the user did.
pub fn show(ui: &mut Ui, view: &View, pending: &mut Pending) -> Vec<Action> {
    let now = ui.input(|i| i.time);
    pending.retain(|_, p| now - p.1 < PENDING);
    if !pending.is_empty() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let mut d = Draw {
        pending,
        now,
        done: Vec::new(),
    };
    d.items(ui, &view.items);
    d.done
}

struct Draw<'a> {
    pending: &'a mut Pending,
    now: f64,
    done: Vec<Action>,
}

/// A number as shown, with its unit.
fn number(ui: &Ui, v: f64, q: Option<PluginQuantity>, unit: &str, decimals: u8) -> String {
    let decimals = usize::from(decimals);
    match q {
        Some(q) => units::of(ui.ctx()).format(quantity(q), v, decimals),
        None if unit.is_empty() => units::fixed(v, decimals),
        None => format!("{} {unit}", units::fixed(v, decimals)),
    }
}

/// A title with the unit its numbers are in.
fn titled(ui: &Ui, title: &str, q: Option<PluginQuantity>) -> String {
    match q {
        Some(q) => format!("{title} ({})", units::of(ui.ctx()).label(quantity(q))).trim_start().into(),
        None => title.into(),
    }
}

impl Draw<'_> {
    fn items(&mut self, ui: &mut Ui, items: &[Item]) {
        for (i, item) in items.iter().enumerate() {
            self.item(ui, i, item);
        }
    }

    /// The control's value as the user last left it.
    fn now(&mut self, id: &str, of_view: Value) -> Value {
        match self.pending.get(id) {
            Some(p) if p.0 == of_view => {
                self.pending.remove(id);
                of_view
            }
            Some(p) => p.0.clone(),
            None => of_view,
        }
    }

    fn set(&mut self, id: &str, value: Value) {
        self.pending.insert(id.into(), (value.clone(), self.now));
        self.done.push(Action {
            id: id.into(),
            value: Some(value),
        });
    }

    fn item(&mut self, ui: &mut Ui, i: usize, item: &Item) {
        let t = theme::of(ui.ctx());
        match item {
            Item::Text { text, style } => {
                let text = RichText::new(text);
                let text = match style {
                    TextStyle::Normal => text,
                    TextStyle::Heading => text.font(theme::bold(14.0)),
                    TextStyle::Big => text.size(28.0),
                    TextStyle::Muted => text.color(t.text_muted),
                    TextStyle::Warning => text.color(t.warn),
                    TextStyle::Error => text.color(t.danger_text),
                };
                ui.add(Label::new(text).wrap());
            }
            Item::Value {
                label,
                value,
                quantity,
                unit,
                decimals,
            } => {
                let text = value.map_or("-".into(), |v| number(ui, v, *quantity, unit, *decimals));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).color(t.text_muted));
                    ui.label(RichText::new(text).font(theme::semibold(t.font_size)));
                });
            }
            Item::Progress { label, value } => {
                let width = ui.available_width().min(400.0);
                ui.add(egui::ProgressBar::new(value.clamp(0.0, 1.0) as f32).desired_width(width).text(label.as_str()));
            }
            Item::Separator {} => drop(ui.separator()),
            Item::Section { title, items } => {
                ui.push_id(("section", i), |ui| {
                    let head = RichText::new(title).font(theme::bold(13.0));
                    egui::CollapsingHeader::new(head)
                        .id_salt("open")
                        .default_open(true)
                        .show(ui, |ui| self.items(ui, items));
                });
            }
            Item::Row { items } => drop(ui.horizontal_wrapped(|ui| self.items(ui, items))),
            Item::Button { id, label, primary, enabled } => self.button(ui, id, label, *primary, *enabled),
            Item::Checkbox { id, label, value, enabled } => {
                let mut on = self.now(id, (*value).into()) == Value::Bool(true);
                if ui.add_enabled(*enabled, egui::Checkbox::new(&mut on, label)).changed() {
                    self.set(id, on.into());
                }
            }
            Item::Choice {
                id,
                label,
                value,
                choices,
                enabled,
            } => {
                let now = self.now(id, value.as_str().into());
                let now = now.as_str().unwrap_or_default().to_string();
                let options: Vec<_> = choices.iter().map(|c| (c.value.clone(), c.label.as_str())).collect();
                let picked = field(ui, label, *enabled, |ui| widgets::choose(ui, ("choice", id), FIELD, &now, &options));
                if let Some(v) = picked {
                    self.set(id, v.into());
                }
            }
            Item::Number {
                id,
                label,
                value,
                quantity: q,
                unit,
                min,
                max,
                decimals,
                enabled,
            } => {
                let mut v = self.now(id, (*value).into()).as_f64().unwrap_or(*value);
                let input = q.map_or_else(Input::plain, |q| Input::new(quantity(q)));
                let range = (min.unwrap_or(f64::NEG_INFINITY), max.unwrap_or(f64::INFINITY));
                let input = input.decimals((*decimals).into()).range(range.0, range.1);
                let unit = q.map_or(unit.as_str(), |q| units::of(ui.ctx()).label(quantity(q)));
                let changed = field(ui, label, *enabled, |ui| {
                    let r = input.ui(ui, id, &mut v);
                    if !unit.is_empty() {
                        widgets::small(ui, unit);
                    }
                    r.changed()
                });
                if changed && v.is_finite() {
                    self.set(id, v.into());
                }
            }
            Item::Input {
                id,
                label,
                value,
                hint,
                enabled,
            } => {
                let now = self.now(id, value.as_str().into());
                let now = now.as_str().unwrap_or_default().to_string();
                let typed = field(ui, label, *enabled, |ui| widgets::draft(ui, ("input", id), &now, FIELD, hint).1);
                if let Some(text) = typed {
                    self.set(id, text.chars().take(MAX_TEXT).collect::<String>().into());
                }
            }
            Item::Table { columns, rows } => {
                ui.push_id(("table", i), |ui| table(ui, columns, rows));
            }
            Item::Chart { title, x, y, series } => {
                ui.vertical(|ui| chart(ui, title, x, y, series));
            }
        }
    }

    fn button(&mut self, ui: &mut Ui, id: &str, label: &str, primary: bool, enabled: bool) {
        let t = theme::of(ui.ctx());
        let b = if primary {
            theme::colored(label, t.accent_dim, t.accent)
        } else {
            Button::new(label)
        };
        let r = ui.add_enabled(enabled, b);
        // A new view can come between press and release: the click counts only on what was pressed.
        let pressed = r.id.with("pressed");
        let this = (id.to_string(), label.to_string());
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            ui.data_mut(|d| d.insert_temp(pressed, this.clone()));
        }
        if r.clicked() {
            let was = ui.data_mut(|d| d.remove_temp::<(String, String)>(pressed));
            if was.is_none_or(|w| w == this) {
                self.done.push(Action { id: id.into(), value: None });
            }
        }
    }
}

/// A control with its name before it.
fn field<R>(ui: &mut Ui, label: &str, enabled: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        let left = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(LABEL, height), left, |ui| {
            ui.set_min_width(LABEL);
            ui.add(Label::new(label).truncate());
        });
        ui.add_enabled_ui(enabled, add).inner
    })
    .inner
}

fn table(ui: &mut Ui, columns: &[Column], rows: &[Vec<Cell>]) {
    if columns.is_empty() {
        return;
    }
    let height = ui.spacing().interact_size.y;
    let titles: Vec<String> = columns.iter().map(|c| titled(ui, &c.title, c.quantity)).collect();
    let units = units::of(ui.ctx());
    let text = |cell: &Cell, c: &Column| match cell {
        Cell::Number(n) => match c.quantity {
            Some(q) => units.number(quantity(q), *n, c.decimals.into()),
            None => units::fixed(*n, c.decimals.into()),
        },
        Cell::Text(s) => s.clone(),
        Cell::Empty(()) => String::new(),
    };
    egui::ScrollArea::horizontal().show(ui, |ui| {
        let mut b = TableBuilder::new(ui).striped(true).max_scroll_height(TABLE_HEIGHT).auto_shrink([false, true]);
        for _ in columns {
            b = b.column(Width::auto().at_least(60.0).resizable(true));
        }
        let head = |mut row: egui_extras::TableRow<'_, '_>| {
            for title in &titles {
                row.col(|ui| drop(ui.add(Label::new(RichText::new(title).font(theme::bold(12.0))).extend())));
            }
        };
        b.header(height, head).body(|body| {
            // Only the rows in view are drawn.
            body.rows(height, rows.len(), |mut row| {
                let Some(cells) = rows.get(row.index()) else { return };
                for (cell, c) in cells.iter().zip(columns) {
                    row.col(|ui| drop(ui.add(Label::new(text(cell, c)).extend())));
                }
            });
        });
    });
}

/// The lowest and highest, a little apart if they are one.
fn span(all: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    match hi - lo {
        d if d < 0.0 => None,
        d if d < 1e-9 * hi.abs().max(1.0) => Some((lo - 0.5 * hi.abs().max(1.0), hi + 0.5 * hi.abs().max(1.0))),
        _ => Some((lo, hi)),
    }
}

fn chart(ui: &mut Ui, title: &str, x: &Axis, y: &Axis, series: &[Series]) {
    let t = theme::of(ui.ctx());
    if !title.is_empty() {
        ui.label(RichText::new(title).font(theme::semibold(t.font_size)));
    }
    ui.horizontal_wrapped(|ui| {
        for (i, s) in series.iter().enumerate() {
            ui.label(RichText::new("—").color(line_color(t, i)).strong());
            widgets::small(ui, &s.name);
        }
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), CHART_HEIGHT), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let units = units::of(ui.ctx());
    let shown = |v: f64, a: &Axis| a.quantity.map_or(v, |q| units.convert(quantity(q), v));
    let points = || series.iter().flat_map(|s| &s.points);
    let p = ui.painter_at(rect);
    let font = FontId::proportional(11.0);
    let inner = Rect::from_min_max(rect.min + vec2(50.0, 16.0), rect.max - vec2(10.0, 32.0));
    p.rect_stroke(inner, 0.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    p.text(rect.left_top(), Align2::LEFT_TOP, titled(ui, &y.label, y.quantity), font.clone(), t.text_muted);
    let below = pos2(inner.center().x, rect.bottom());
    p.text(below, Align2::CENTER_BOTTOM, titled(ui, &x.label, x.quantity), font.clone(), t.text_muted);
    let (Some(xs), Some(ys)) = (span(points().map(|q| shown(q[0], x))), span(points().map(|q| shown(q[1], y)))) else {
        p.text(inner.center(), Align2::CENTER_CENTER, tr!("No data"), font, t.text_muted);
        return;
    };
    let to_x = |v: f64| inner.left() + ((v - xs.0) / (xs.1 - xs.0)) as f32 * inner.width();
    let to_y = |v: f64| inner.bottom() - ((v - ys.0) / (ys.1 - ys.0)) as f32 * inner.height();
    let places = |ticks: &[f64]| match ticks {
        [a, b, ..] => (-((b - a).log10() + 1e-9).floor()).clamp(0.0, 6.0) as usize,
        _ => 1,
    };
    let grid = Stroke::new(1.0, t.row_line);
    let ticks = nice_ticks(xs.0, xs.1, (inner.width() / 80.0).max(2.0) as usize);
    for v in &ticks {
        p.vline(to_x(*v), inner.y_range(), grid);
        let text = units::fixed(*v, places(&ticks));
        p.text(pos2(to_x(*v), inner.bottom() + 2.0), Align2::CENTER_TOP, text, font.clone(), t.text_muted);
    }
    let ticks = nice_ticks(ys.0, ys.1, 4);
    for v in &ticks {
        p.hline(inner.x_range(), to_y(*v), grid);
        let text = units::fixed(*v, places(&ticks));
        p.text(pos2(inner.left() - 5.0, to_y(*v)), Align2::RIGHT_CENTER, text, font.clone(), t.text_muted);
    }
    for (i, s) in series.iter().enumerate() {
        let line: Vec<_> = s.points.iter().map(|q| pos2(to_x(shown(q[0], x)), to_y(shown(q[1], y)))).collect();
        let stroke = Stroke::new(2.0, line_color(t, i));
        match line[..] {
            [] => {}
            [one] => drop(p.circle_filled(one, 3.0, stroke.color)),
            _ => drop(p.add(Shape::line(line, stroke))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};
    use mcs_ui::draw::testing::Hand;
    use serde_json::json;

    fn view(items: Value) -> View {
        mcs_plugin::view::read(json!({ "revision": 1, "items": items })).unwrap()
    }

    #[test]
    fn every_widget_draws_and_controls_say_what_was_done() {
        let mut hand = Hand::new(600.0, 1200.0);
        let v = view(json!([
            { "type": "text", "text": "12 m", "style": "big" },
            { "type": "value", "label": "Distance", "value": 12.34, "quantity": "dist", "decimals": 1 },
            { "type": "value", "label": "Wind", "value": null },
            { "type": "progress", "label": "Half", "value": 0.5 },
            { "type": "separator" },
            { "type": "section", "title": "Controls", "items": [
                { "type": "row", "items": [
                    { "type": "button", "id": "rtl", "label": "Return to launch" },
                    { "type": "button", "id": "off", "label": "Not now", "enabled": false },
                    { "type": "checkbox", "id": "on", "label": "Follow", "value": false }
                ] },
                { "type": "choice", "id": "c", "label": "Which", "value": "a", "choices": [{ "value": "a", "label": "First" }, { "value": "b", "label": "Second" }] },
                { "type": "input", "id": "name", "label": "Name", "value": "Base" }
            ] },
            { "type": "table", "columns": [{ "title": "Leg" }, { "title": "Length", "decimals": 1 }], "rows": [["A to B", 200], ["B to C", null]] },
            { "type": "chart", "title": "Ground", "series": [{ "name": "SRTM", "points": [[0, 1], [5, 2.5]] }, { "name": "One", "points": [[1, 1]] }, { "name": "None", "points": [] }] },
            { "type": "chart", "series": [] }
        ]));
        let (mut pending, mut done) = (Pending::new(), Vec::new());
        let mut panel = |ui: &mut Ui| done.extend(show(ui, &v, &mut pending));
        hand.frame(Vec::new(), &mut panel);
        hand.frame(Vec::new(), &mut panel);
        for text in [
            "12 m", "Distance", "-", "Half", "Controls", "First", "A to B", "200.0", "Ground", "SRTM", "No data",
        ] {
            assert!(hand.shows(text), "{text}");
        }
        hand.click("Return to launch", PointerButton::Primary, &mut panel);
        hand.click("Not now", PointerButton::Primary, &mut panel);
        hand.click("Follow", PointerButton::Primary, &mut panel);
        hand.click("First", PointerButton::Primary, &mut panel);
        hand.click("Second", PointerButton::Primary, &mut panel);
        hand.click("Base", PointerButton::Primary, &mut panel);
        hand.write("!", &mut panel);
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        hand.frame(vec![enter], &mut panel);
        hand.frame(Vec::new(), &mut panel);
        let done: Vec<_> = done.into_iter().map(|a| (a.id, a.value)).collect();
        assert_eq!(
            done[..3],
            [("rtl".into(), None), ("on".into(), Some(json!(true))), ("c".into(), Some(json!("b")))]
        );
        assert_eq!(done[3].0, "name");
        assert_ne!(done[3].1, Some(json!("Base")));
        assert_eq!(done.len(), 4, "{done:?}");
    }

    #[test]
    fn a_click_isnt_taken_for_a_button_that_changed_under_it() {
        let mut hand = Hand::new(300.0, 100.0);
        let button = |id: &str, label: &str| view(json!([{ "type": "button", "id": id, "label": label }]));
        let (safe, other) = (button("hold", "Hold"), button("land", "Land"));
        let (mut pending, mut done) = (Pending::new(), Vec::new());
        hand.frame(Vec::new(), &mut |ui| drop(show(ui, &safe, &mut pending)));
        hand.point("Hold", &mut |ui| drop(show(ui, &safe, &mut pending)));
        let at = hand.ctx.input(|i| i.pointer.latest_pos()).unwrap();
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        hand.frame(vec![press(true)], &mut |ui| done.extend(show(ui, &safe, &mut pending)));
        hand.frame(vec![press(false)], &mut |ui| done.extend(show(ui, &other, &mut pending)));
        assert!(done.is_empty(), "{done:?}");
        hand.click("Land", PointerButton::Primary, &mut |ui| done.extend(show(ui, &other, &mut pending)));
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].id, "land");
    }

    /// The plugin's next view may still have the old value: the control doesn't jump back and forth.
    #[test]
    fn a_choice_stays_until_the_plugin_has_it() {
        let mut pending = Pending::from([("on".to_string(), (json!(true), 10.0))]);
        let mut d = Draw {
            pending: &mut pending,
            now: 10.1,
            done: Vec::new(),
        };
        assert_eq!(d.now("on", json!(false)), json!(true));
        assert_eq!(d.now("on", json!(true)), json!(true));
        assert_eq!(d.now("on", json!(false)), json!(false), "the plugin's own change afterwards");
    }
}
