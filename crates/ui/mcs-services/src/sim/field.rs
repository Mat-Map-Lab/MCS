//! Numbers and positions typed in a text field, taken on Enter or when it is left (the app's
//! NumCell and PositionCells).

use mcs_ui::tr;
use std::time::{Duration, Instant};

use egui::{self, Id, Key, Stroke, Ui};

use mcs_ui::coords::{self, Format};
use mcs_ui::theme;

/// How long a refused text is marked.
const BAD: Duration = Duration::from_millis(1200);

pub struct Number<'a> {
    pub id: Id,
    pub width: f32,
    pub value: Option<f64>,
    pub decimals: usize,
    /// Shown while empty; None: it can't be left empty.
    pub empty: Option<&'a str>,
    pub valid: fn(f64) -> bool,
    /// A turn of the mouse wheel changes it by this while it has the focus.
    pub wheel: Option<f64>,
}

#[derive(Clone, Default)]
struct Draft {
    text: Option<String>,
    bad: Option<Instant>,
}

/// As few decimals as the value has, at most `decimals`.
pub fn plain(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}

/// A decimal comma too. `Ok(None)`: empty.
fn parse(text: &str, valid: fn(f64) -> bool) -> Result<Option<f64>, ()> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return Ok(None);
    }
    let v = text.parse::<f64>().map_err(|_| ())?;
    if v.is_finite() && valid(v) { Ok(Some(v)) } else { Err(()) }
}

struct Cell<'a> {
    id: Id,
    width: f32,
    /// What it shows when nobody types in it.
    shown: String,
    empty: &'a str,
}

impl Cell<'_> {
    /// What was entered, by `parse`; a text left as it was is nothing new.
    fn ui<T>(self, ui: &mut Ui, parse: impl FnOnce(&str) -> Result<T, ()>) -> (egui::Response, Option<T>) {
        let t = theme::of(ui.ctx());
        let mut d: Draft = ui.data(|m| m.get_temp(self.id)).unwrap_or_default();
        let shown = self.shown;
        let mut text = d.text.clone().unwrap_or_else(|| shown.clone());
        let bad = d.bad.filter(|b| b.elapsed() < BAD);
        if bad.is_some() {
            ui.ctx().request_repaint_after(BAD);
        }
        let r = ui
            .scope(|ui| {
                if bad.is_some() {
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, t.danger);
                }
                let mut edit = egui::TextEdit::singleline(&mut text)
                    .id(self.id)
                    .desired_width(self.width)
                    .hint_text(self.empty);
                if bad.is_some() {
                    edit = edit.background_color(t.danger_dim);
                }
                ui.add(edit)
            })
            .inner;
        let mut new = None;
        if r.changed() {
            d.text = Some(text);
        }
        if r.lost_focus() {
            let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
            if let Some(text) = d.text.take().filter(|s| !cancelled && s.trim() != shown) {
                match parse(&text) {
                    Ok(v) => new = Some(v),
                    Err(()) => d.bad = Some(Instant::now()),
                }
            }
        } else if !r.has_focus() {
            d.text = None;
        }
        ui.data_mut(|m| m.insert_temp(self.id, d));
        (r, new)
    }
}

/// Forget what was typed there: its value was set another way.
fn drop_draft(ui: &Ui, id: Id) {
    ui.data_mut(|m| m.remove::<Draft>(id));
}

impl Number<'_> {
    /// The new value, when one was entered.
    pub fn ui(self, ui: &mut Ui, hint: &str) -> Option<Option<f64>> {
        self.show(ui, hint).1
    }

    pub fn show(self, ui: &mut Ui, hint: &str) -> (egui::Response, Option<Option<f64>>) {
        let cell = Cell {
            id: self.id,
            width: self.width,
            shown: self.value.map(|v| plain(v, self.decimals)).unwrap_or_default(),
            empty: self.empty.unwrap_or_default(),
        };
        let (r, mut new) = cell.ui(ui, |text| parse(text, self.valid));
        if r.gained_focus() {
            mcs_ui::units::select_all(ui.ctx(), self.id);
        }
        if self.empty.is_none() {
            new = new.filter(Option::is_some);
        }
        let r = if hint.is_empty() { r } else { r.on_hover_text(hint) };
        if let (Some(step), Some(v), true) = (self.wheel, self.value, r.has_focus() && r.hovered()) {
            // Notches, not the smoothed scrolling: each is one step.
            let (notches, fast) = ui.input(|i| {
                let turned = |e: &egui::Event| match e {
                    egui::Event::MouseWheel { delta, .. } => Some(if delta.y != 0.0 { delta.y } else { delta.x }),
                    _ => None,
                };
                (i.events.iter().filter_map(turned).map(f32::signum).sum::<f32>(), i.modifiers.shift)
            });
            if notches != 0.0 {
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                let v = v + f64::from(notches) * step * if fast { 10.0 } else { 1.0 };
                if (self.valid)(v) {
                    drop_draft(ui, self.id);
                    new = Some(Some(v));
                }
            }
        }
        (r, new)
    }
}

/// A position in one field, in `format` (the app's PositionCells, for all but decimal degrees).
pub struct Position<'a> {
    pub id: Id,
    pub width: f32,
    pub at: (f64, f64),
    pub format: Format,
    pub hint: &'a str,
}

impl Position<'_> {
    pub fn ui(self, ui: &mut Ui) -> (egui::Response, Option<(f64, f64)>) {
        let cell = Cell {
            id: self.id,
            width: self.width,
            shown: coords::format(self.at.0, self.at.1, 7, self.format),
            empty: example(self.format),
        };
        let (r, new) = cell.ui(ui, |text| coords::parse(text, Some(self.format)).ok_or(()));
        (r.on_hover_text(self.hint), new)
    }
}

pub fn example(f: Format) -> &'static str {
    match f {
        Format::Dd => tr!("position format hint: latitude, longitude" => "lat, lon"),
        Format::Dms => "41°51'33.8\"N 87°36'30.6\"W",
        Format::Utm => "16T 449494 4634344",
        Format::Mgrs => "16T DM 49494 34344",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};

    #[test]
    fn numbers_as_typed_and_shown() {
        let lat = |v: f64| v.abs() <= 90.0;
        assert_eq!(parse(" 42,25 ", lat), Ok(Some(42.25)));
        assert_eq!(parse("", lat), Ok(None));
        assert!(parse("91", lat).is_err() && parse("nan", lat).is_err() && parse("4x", lat).is_err());
        assert_eq!(plain(-87.608687, 7), "-87.608687");
        assert_eq!((plain(100.0, 0), plain(181.0, 2), plain(-0.0001, 2)), ("100".into(), "181".into(), "0".into()));
    }

    /// Type `text` and press `key`: what was entered.
    fn enter(value: f64, text: &str, key: Key) -> Option<Option<f64>> {
        let ctx = egui::Context::default();
        let id = Id::unique("n");
        let mut got = None;
        let mut frame = |events: Vec<Event>| {
            let input = RawInput { events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let n = Number {
                    id,
                    width: 100.0,
                    value: Some(value),
                    decimals: 7,
                    empty: None,
                    valid: |v| v.abs() <= 90.0,
                    wheel: None,
                };
                got = got.or(n.ui(ui, ""));
            });
            out.textures_delta.clear();
        };
        let press = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(vec![]);
        frame(vec![press(Key::A, Modifiers::COMMAND)]);
        frame(vec![Event::Text(text.into())]);
        frame(vec![press(key, Modifiers::NONE)]);
        frame(vec![]);
        got
    }

    #[test]
    fn a_position_is_entered_in_its_format() {
        let at = (41.859, -87.608);
        let ctx = egui::Context::default();
        let id = Id::unique("p");
        let enter = |text: &str, format| {
            let mut got = None;
            let mut frame = |events: Vec<Event>| {
                let input = RawInput { events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    let p = Position {
                        id,
                        width: 200.0,
                        at,
                        format,
                        hint: "",
                    };
                    got = got.or(p.ui(ui).1);
                });
                out.textures_delta.clear();
            };
            let press = |key, modifiers| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            frame(vec![]);
            ctx.memory_mut(|m| m.request_focus(id));
            frame(vec![]);
            frame(vec![press(Key::A, Modifiers::COMMAND), Event::Text(text.into())]);
            frame(vec![press(Key::Enter, Modifiers::NONE)]);
            frame(vec![]);
            got
        };
        for f in [Format::Dms, Format::Utm, Format::Mgrs] {
            let (lat, lon) = enter(&coords::format(42.25, -87.5, 7, f), f).unwrap();
            assert!((lat - 42.25).abs() < 2e-5 && (lon + 87.5).abs() < 2e-5, "{f:?} {lat} {lon}");
            assert_eq!(enter(&coords::format(at.0, at.1, 7, f), f), None, "only visited: not rounded");
            assert_eq!(enter("nowhere", f), None);
        }
    }

    #[test]
    fn entered_on_enter_dropped_on_escape() {
        assert_eq!(enter(41.5, "42.25", Key::Enter), Some(Some(42.25)));
        assert_eq!(enter(41.5, "42.25", Key::Escape), None);
        assert_eq!(enter(41.5, "91", Key::Enter), None);
        assert_eq!(enter(41.5, "41.5", Key::Enter), None, "only visited");
    }
}
