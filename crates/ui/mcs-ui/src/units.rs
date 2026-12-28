//! Display units, chosen per quantity (src/core/units.ts). Everything inside MCS stays SI:
//! convert only where a value is shown or typed. Parameters are never converted.
//!
//! ```ignore
//! let u = units::of(ui.ctx());
//! u.format(Quantity::Dist, 2500.0, 0)        // "2500 m", "1.35 nm": 0 = its decimals in SI
//! u.number(Quantity::Alt, v.alt_rel, 1)      // without the unit; u.label(q) is the unit
//! u.position(lat, lon, 7)                    // degrees, DMS, UTM or MGRS, as chosen
//! units::Input::new(Quantity::Alt).ui(ui, "alt", &mut meters)  // typed in the user's unit
//! ```

use std::collections::BTreeMap;

use egui::{Key as K, Ui};
pub use mcs_vehicle::readouts::Quantity;

use crate::coords::{self, Format};
use crate::i18n::Msg;
use crate::msg;
use mcs_platform::settings::Key;

#[derive(Debug, PartialEq)]
pub struct Unit {
    pub label: &'static str,
    /// In menus.
    pub name: Msg,
    /// Shown = SI × factor.
    pub factor: f64,
    /// Over a quantity's usual decimals (miles need more).
    extra: i32,
}

const fn unit(label: &'static str, name: Msg, factor: f64, extra: i32) -> Unit {
    Unit { label, name, factor, extra }
}

// Exact: a typed 300 ft is 91.44 m.
const FT: f64 = 1.0 / 0.3048;
const MI: f64 = 1609.344;
const NM: f64 = 1852.0;
const M: Unit = unit("m", msg!("Meters (m)"), 1.0, 0);
const FEET: Unit = unit("ft", msg!("Feet (ft)"), FT, 0);
const MS: Unit = unit("m/s", msg!("Meters per second (m/s)"), 1.0, 0);

static SPEEDS: [Unit; 4] = [
    MS,
    unit("kph", msg!("Kilometers per hour (kph)"), 3.6, 0),
    unit("mph", msg!("Miles per hour (mph)"), 3600.0 / MI, 0),
    unit("kts", msg!("Knots (kts)"), 3600.0 / NM, 0),
];
static LENGTHS: [Unit; 2] = [M, FEET];
static DISTANCES: [Unit; 4] = [
    M,
    FEET,
    unit("mi", msg!("Statute miles (mi, 5280 ft)"), 1.0 / MI, 2),
    unit("nm", msg!("Nautical miles (nm, 1852 m)"), 1.0 / NM, 2),
];
static CLIMBS: [Unit; 3] = [
    MS,
    unit("ft/min", msg!("Feet per minute (ft/min)"), FT * 60.0, -1),
    unit("ft/s", msg!("Feet per second (ft/s)"), FT, 0),
];

pub const ALL: [Quantity; 5] = [Quantity::Speed, Quantity::Alt, Quantity::Dist, Quantity::Short, Quantity::Vspeed];

pub fn choices(q: Quantity) -> &'static [Unit] {
    match q {
        Quantity::Speed => &SPEEDS,
        Quantity::Alt | Quantity::Short => &LENGTHS,
        Quantity::Dist => &DISTANCES,
        Quantity::Vspeed => &CLIMBS,
    }
}

/// Its name in saved settings.
pub fn key(q: Quantity) -> &'static str {
    match q {
        Quantity::Speed => "speed",
        Quantity::Alt => "alt",
        Quantity::Dist => "dist",
        Quantity::Short => "short",
        Quantity::Vspeed => "vspeed",
    }
}

/// The unit chosen for each quantity, by its label; one not in it is metric.
const CHOSEN: Key<BTreeMap<String, String>> = Key::new("units.v2", BTreeMap::new);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Units {
    /// In [`ALL`]'s order.
    units: [&'static Unit; 5],
    pub format: Format,
}

pub const METRIC: Units = Units {
    units: [&MS, &M, &M, &M, &MS],
    format: Format::Dd,
};

/// The units in use, everywhere in this frame.
pub fn of(ctx: &egui::Context) -> Units {
    ctx.data(|d| d.get_temp(egui::Id::unique("units"))).unwrap_or(METRIC)
}

/// Take the saved choice up (the app does at the start of each frame).
pub fn apply(ctx: &egui::Context) {
    let now = saved();
    if of(ctx) != now {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("units"), now));
        ctx.request_repaint();
    }
}

/// For what has no window (speech, exports); in a panel use [`of`].
pub fn saved() -> Units {
    let mut u = METRIC;
    let chosen = CHOSEN.get();
    for (to, q) in u.units.iter_mut().zip(ALL) {
        if let Some(c) = chosen.get(key(q)).and_then(|id| choices(q).iter().find(|c| c.label == id)) {
            *to = c;
        }
    }
    u.format = coords::FORMAT.get();
    u
}

pub fn choose(q: Quantity, u: &Unit) {
    let mut chosen = CHOSEN.get();
    chosen.insert(key(q).into(), u.label.into());
    CHOSEN.set(&chosen);
}

/// Metric everywhere; positions stay as they are shown.
pub fn reset() {
    CHOSEN.reset();
}

impl Units {
    #[must_use]
    pub fn with(mut self, q: Quantity, label: &str) -> Self {
        let to = self.units.iter_mut().zip(ALL).find(|(_, a)| *a == q);
        if let Some(((to, _), u)) = to.zip(choices(q).iter().find(|u| u.label == label)) {
            *to = u;
        }
        self
    }

    pub fn unit(&self, q: Quantity) -> &'static Unit {
        ALL.iter().zip(self.units).find(|(a, _)| **a == q).map_or(&M, |(_, u)| u)
    }

    pub fn label(&self, q: Quantity) -> &'static str {
        self.unit(q).label
    }

    /// SI → shown.
    pub fn convert(&self, q: Quantity, si: impl Into<f64>) -> f64 {
        si.into() * self.unit(q).factor
    }

    /// Shown → SI.
    pub fn to_si(&self, q: Quantity, shown: f64) -> f64 {
        shown / self.unit(q).factor
    }

    /// Decimals for a value that has `base` of them in SI (1.24 mi, not 1 mi).
    pub fn decimals(&self, q: Quantity, base: usize) -> usize {
        usize::try_from(i32::try_from(base).unwrap_or(0) + self.unit(q).extra).unwrap_or(0)
    }

    pub fn number(&self, q: Quantity, si: impl Into<f64>, base: usize) -> String {
        fixed(self.convert(q, si), self.decimals(q, base))
    }

    /// With its unit.
    pub fn format(&self, q: Quantity, si: impl Into<f64>, base: usize) -> String {
        format!("{} {}", self.number(q, si, base), self.label(q))
    }

    /// A typed value as SI.
    pub fn parse(&self, q: Quantity, text: &str) -> Option<f64> {
        parse_number(text).map(|n| self.to_si(q, n))
    }

    /// `decimals`: of decimal degrees; the other formats go by them.
    pub fn position(&self, lat: f64, lon: f64, decimals: usize) -> String {
        coords::format(lat, lon, decimals, self.format)
    }
}

/// `n` with these decimals, never "-0.0".
pub fn fixed(n: f64, decimals: usize) -> String {
    let s = format!("{n:.decimals$}");
    match s.strip_prefix('-') {
        Some(zero) if zero.bytes().all(|b| matches!(b, b'0' | b'.')) => zero.into(),
        _ => s,
    }
}

/// A typed number; a comma is taken for the decimal point.
pub fn parse_number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok().filter(|n: &f64| n.is_finite())
}

/// `n` with at most these decimals and no trailing zeros, as fields show it.
pub fn trimmed(n: f64, decimals: usize) -> String {
    let s = fixed(n, decimals);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        s
    }
}

/// A number typed in (src/shell/UnitInput.tsx): shown in the user's unit, kept in SI. What is
/// being typed counts on Enter or on leaving; Escape takes it back.
#[derive(Clone)]
pub struct Input {
    q: Option<Quantity>,
    decimals: usize,
    width: f32,
    range: (f64, f64),
    hint: String,
    /// Its step, and whether that grows with the number.
    wheel: Option<(f64, bool)>,
}

impl Input {
    pub fn new(q: Quantity) -> Self {
        Self { q: Some(q), ..Self::plain() }
    }

    /// A number without a unit.
    pub fn plain() -> Self {
        Self {
            q: None,
            decimals: 1,
            width: 70.0,
            range: (f64::NEG_INFINITY, f64::INFINITY),
            hint: String::new(),
            wheel: None,
        }
    }

    #[must_use]
    pub fn decimals(mut self, n: usize) -> Self {
        self.decimals = n;
        self
    }

    #[must_use]
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    /// In SI; a typed value is brought within it.
    #[must_use]
    pub fn range(mut self, least: f64, most: f64) -> Self {
        self.range = (least, most);
        self
    }

    /// The mouse wheel over the field steps it while it has the focus (shown units; see `wheeled`).
    #[must_use]
    pub fn wheel(mut self, step: f64, scaled: bool) -> Self {
        self.wheel = Some((step, scaled));
        self
    }

    /// Shown while empty.
    #[must_use]
    pub fn hint(mut self, s: impl Into<String>) -> Self {
        self.hint = s.into();
        self
    }

    /// The response is `changed` when a new value was taken.
    pub fn ui(self, ui: &mut Ui, id: impl egui::AsIdSalt, si: &mut f64) -> egui::Response {
        let mut r = self.show(ui, id, Some(*si));
        if let Some(Some(v)) = r.1 {
            *si = v;
            r.0.mark_changed();
        }
        r.0
    }

    /// One that may be left empty.
    pub fn ui_or_empty(self, ui: &mut Ui, id: impl egui::AsIdSalt, si: &mut Option<f64>) -> egui::Response {
        let mut r = self.show(ui, id, *si);
        if let Some(v) = r.1 {
            *si = v;
            r.0.mark_changed();
        }
        r.0
    }

    fn show(self, ui: &mut Ui, id: impl egui::AsIdSalt, si: Option<f64>) -> (egui::Response, Option<Option<f64>>) {
        let id = ui.scope_id().with(("number", id));
        let units = of(ui.ctx());
        let convert = |si| self.q.map_or(si, |q| units.convert(q, si));
        let shown = si.map_or_else(String::new, |v| trimmed(convert(v), self.decimals));
        let draft: Option<String> = ui.data(|d| d.get_temp(id));
        let mut text = draft.clone().unwrap_or_else(|| shown.clone());
        let field = egui::TextEdit::singleline(&mut text).id(id).desired_width(self.width).hint_text(self.hint);
        let mut r = ui.add(field);
        // Its own mark is each letter typed.
        r.flags.remove(egui::response::Flags::CHANGED);
        if r.gained_focus() {
            select_all(ui.ctx(), id);
        }
        if r.has_focus() {
            let mut new = None;
            if let Some((step, scaled)) = self.wheel.filter(|_| r.contains_pointer()) {
                for (up, modifiers) in wheel_ticks(ui) {
                    // From a number typed and not yet taken, else from the exact value.
                    let exact = new.or(si).map(convert);
                    let typed = (new.is_none() && text.trim() != shown).then(|| parse_number(&text)).flatten();
                    let Some(from) = typed.or(exact) else { continue };
                    let to = wheeled(from, step, scaled, up, modifiers);
                    let v = self.q.map_or(to, |q| units.to_si(q, to)).clamp(self.range.0, self.range.1);
                    text = trimmed(convert(v), self.decimals);
                    new = Some(v);
                    select_all(ui.ctx(), id);
                    ui.ctx().request_repaint();
                }
            }
            ui.data_mut(|d| d.insert_temp(id, text));
            return (r, new.map(Some));
        }
        if draft.is_none() {
            return (r, None);
        }
        ui.data_mut(|d| d.remove::<String>(id));
        // Unchanged: the exact value stays (what is shown is rounded).
        if text.trim() == shown || ui.input(|i| i.key_pressed(K::Escape)) {
            return (r, None);
        }
        let new = if text.trim().is_empty() {
            Some(None)
        } else {
            let n = parse_number(&text).map(|n| self.q.map_or(n, |q| units.to_si(q, n)));
            n.map(|n| Some(n.clamp(self.range.0, self.range.1)))
        };
        (r, new)
    }
}

/// All of a text field selected: typing then replaces what is there. Call it after the field was
/// drawn and has the focus; a selection made before is dropped.
pub fn select_all(ctx: &egui::Context, id: egui::Id) {
    use egui::text::{CCursor, CCursorRange};
    let mut s = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(1000))));
    s.store(ctx, id);
}

/// This frame's ticks of the mouse wheel (up?), taken from the page: it doesn't scroll.
pub fn wheel_ticks(ui: &Ui) -> Vec<(bool, egui::Modifiers)> {
    ui.input_mut(|i| {
        i.smooth_scroll_delta = egui::Vec2::ZERO;
        let tick = |e: &egui::Event| match e {
            egui::Event::MouseWheel { delta, modifiers, .. } => {
                let d = if delta.y == 0.0 { delta.x } else { delta.y };
                (d != 0.0).then_some((d > 0.0, *modifiers))
            }
            _ => None,
        };
        i.events.iter().filter_map(tick).collect()
    })
}

/// A number after a tick of the wheel: to the next whole step (133.4 → 134 → 135), Shift ×10,
/// Ctrl ×0.1. `scaled`: the step grows with the number, to its third significant figure.
pub fn wheeled(from: f64, step: f64, scaled: bool, up: bool, m: egui::Modifiers) -> f64 {
    let mut step = step;
    if scaled && from != 0.0 {
        step = step.max(10f64.powf(from.abs().log10().floor() - 2.0));
    }
    step *= if m.shift {
        10.0
    } else if m.ctrl || m.command {
        0.1
    } else {
        1.0
    };
    let v = if up {
        ((from / step + 1e-9).floor() + 1.0) * step
    } else {
        ((from / step - 1e-9).ceil() - 1.0) * step
    };
    (v * 1e10).round() / 1e10
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};

    #[test]
    fn shown_in_the_chosen_unit() {
        let u = METRIC.with(Quantity::Dist, "nm").with(Quantity::Alt, "ft").with(Quantity::Vspeed, "ft/min");
        assert_eq!(u.format(Quantity::Dist, 2500.0, 0), "1.35 nm");
        assert_eq!(u.format(Quantity::Alt, 91.44, 0), "300 ft");
        assert_eq!(u.format(Quantity::Vspeed, 2.5, 1), "492 ft/min");
        assert_eq!(u.format(Quantity::Speed, -0.01, 1), "0.0 m/s");
        assert!((u.parse(Quantity::Alt, " 300 ").unwrap() - 91.44).abs() < 1e-9);
        assert_eq!(u.parse(Quantity::Alt, "abc"), None);
        assert_eq!([trimmed(100.0, 2), trimmed(41.8594300, 7), trimmed(0.0, 0)], ["100", "41.85943", "0"]);
    }

    /// Saved choices name their unit by its label.
    #[test]
    fn labels_of_saved_units_stay() {
        let labels = |q| choices(q).iter().map(|u| u.label).collect::<Vec<_>>().join(" ");
        assert_eq!(ALL.map(labels), ["m/s kph mph kts", "m ft", "m ft mi nm", "m ft", "m/s ft/min ft/s"]);
    }

    #[test]
    fn a_typed_value_counts_on_enter_and_an_untouched_one_stays_exact() {
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("units"), METRIC.with(Quantity::Alt, "ft")));
        let mut v = 100.123;
        let mut frame = |events: Vec<Event>, focus: bool| {
            let mut changed = false;
            let input = RawInput { events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let r = Input::new(Quantity::Alt).ui(ui, "alt", &mut v);
                if focus {
                    r.request_focus();
                }
                changed |= r.changed();
            });
            out.textures_delta.clear();
            (changed, v)
        };
        let press = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(vec![], true);
        frame(vec![], false);
        assert_eq!(frame(vec![press(K::Enter)], false), (false, 100.123));
        frame(vec![], true);
        frame(vec![], false);
        let all = Event::Key {
            key: K::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        assert!(!frame(vec![all, Event::Text("300".into())], false).0, "not while typing");
        let (changed, now) = frame(vec![press(K::Enter)], false);
        assert!(changed && (now - 91.44).abs() < 1e-9, "{now}");
    }
    #[test]
    fn a_field_clicked_is_typed_over() {
        let ctx = egui::Context::default();
        let (mut v, mut at, mut time) = (100.0, egui::Pos2::ZERO, 0.0);
        let mut frame = |make: &dyn Fn(egui::Pos2) -> Vec<Event>| {
            time += 0.02;
            let input = RawInput {
                time: Some(time),
                events: make(at),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| at = Input::plain().ui(ui, "n", &mut v).rect.center());
            out.textures_delta.clear();
            v
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&|_| vec![]);
        frame(&|at| vec![Event::PointerMoved(at)]);
        frame(&|at| vec![button(at, true)]);
        frame(&|at| vec![button(at, false)]);
        frame(&|_| vec![Event::Text("7".into())]);
        let enter = Event::Key {
            key: K::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(frame(&|_| vec![enter.clone()]), 7.0);
    }
}
