//! SETTINGS > Confirmations (src/layout/ConfirmationsEditor.tsx): how each risky button asks, with
//! a sample of it to try. The Actions tab's page shows its own rows of it.

use mcs_ui::{msg, tr};
use std::time::{Duration, Instant};

use egui::text::LayoutJob;
use egui::{self, Align, Align2, Button, Color32, FontId, Id, Layout, Rect, RichText, ScrollArea, TextFormat, TextStyle, Ui, UiBuilder, vec2};
use mcs_logic::catalog;
use mcs_logic::model::{ControlType, LogicControl, PressConfirm};

use crate::logic;
use mcs_ui::button_color::{self, Look, REBOOT_COLOR};
use mcs_ui::confirm::Risky;
use mcs_ui::confirm_styles;
use mcs_ui::confirm_styles::{CONFIRMABLE, Mode, Place, STYLES, Sample, Style, TWICE};
use mcs_ui::i18n::Msg;
use mcs_ui::theme::{self, Theme};

const HOLD_CHOICES: [u32; 10] = [500, 1000, 1500, 2000, 3000, 4000, 5000, 6000, 8000, 10_000];
/// "✓" after a try.
const TRIED: Duration = Duration::from_millis(1500);

const ALLOW_ARMED: Msg = msg!("Allow while armed: unchecked, the button works only while the vehicle is disarmed");
const ONLY_ARMED: Msg = msg!("Ask only while armed: checked, the button asks only while a vehicle is armed and runs on the first click while disarmed");

/// The page of every button that asks.
pub fn page(ui: &mut Ui) {
    frame(ui, "confirmations", |ui| {
        let hint = tr!("Every MCS button back to its default (your own buttons and switches keep theirs)");
        if ui.button(tr!("All to defaults")).on_hover_text(hint).clicked() {
            STYLES.reset();
        }
        intro(
            ui,
            tr!(
                "How each risky button asks before it acts. *Click twice*: click, then click again within 3 s. *Click, then hold*: click, then press and hold for the set time; letting go early cancels, so a double click or a faulty mouse button can't trigger it. *Confirm window*: a window asks Confirm or Cancel. *No confirmation*: runs on the first click. *Allow while armed*: unchecked buttons work only while the vehicle is disarmed. *Ask only while armed* (DISCONNECT): checked, it runs on the first click while disarmed. Your own buttons and switches (SETTINGS › Buttons & Switches) are at the end; theirs is saved with them."
            ),
        );
        table(ui, None, |_| true);
    });
}

/// The frame of a settings page like this one.
pub fn frame(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    ScrollArea::both().id_salt(id).auto_shrink(false).show(ui, |ui| {
        let margin = egui::Margin {
            left: 20,
            right: 20,
            top: 14,
            bottom: 40,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.set_width(ui.available_width().clamp(866.0, 940.0));
            add(ui);
        });
    });
}

/// Small muted text; what is between stars is bold.
pub fn intro(ui: &mut Ui, text: &str) {
    let t = theme::of(ui.ctx());
    let size = TextStyle::Small.resolve(ui.style()).size;
    let mut job = LayoutJob::default();
    for (i, part) in text.split('*').enumerate() {
        let font = if i % 2 == 1 { theme::bold(size) } else { FontId::proportional(size) };
        job.append(part, 0.0, TextFormat::simple(font, t.text_muted));
    }
    job.wrap.max_width = ui.available_width().min(760.0);
    ui.add_space(4.0);
    ui.label(job);
    ui.add_space(10.0);
}

/// The columns after the button's name: how it asks, hold, allow, only, try, default.
const COLUMNS: [f32; 6] = [150.0, 74.0, 76.0, 76.0, 260.0, 72.0];
const GAP: f32 = 8.0;

/// A row this high, a line under it: the name's place, then each column's.
fn row(ui: &mut Ui, height: f32, line: Color32) -> [Rect; 7] {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    ui.painter().hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, line));
    let mut right = r.right();
    let mut out = [r; 7];
    let [name, columns @ ..] = &mut out;
    for (column, w) in columns.iter_mut().zip(COLUMNS).rev() {
        *column = Rect::from_x_y_ranges(right - w..=right, r.y_range());
        right -= w + GAP;
    }
    *name = r.with_max_x(right);
    out
}

fn name_width(ui: &Ui) -> f32 {
    ui.available_width() - COLUMNS.iter().map(|w| w + GAP).sum::<f32>()
}

/// The rows of the buttons of one place, or of all; then the user's own that are `mine`.
pub fn table(ui: &mut Ui, place: Option<Place>, mine: impl Fn(&LogicControl) -> bool) {
    let t = theme::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 4.0;
    let shown = || CONFIRMABLE.iter().filter(|c| place.is_none_or(|p| c.place == p));
    let heads = row(ui, 38.0, t.border);
    let only = if shown().any(|c| c.def.only_armed) { tr!("Ask only while armed") } else { "" };
    let hints = [
        "",
        "",
        "",
        ALLOW_ARMED.tr(),
        ONLY_ARMED.tr(),
        tr!("The button as it looks in MCS: try its confirmation here (it does nothing)"),
    ];
    let texts = [
        tr!("Button"),
        tr!("Confirmation"),
        tr!("hold time" => "Hold"),
        tr!("Allow while armed"),
        only,
        tr!("Try it"),
    ];
    for (i, ((text, hint), head)) in texts.into_iter().zip(hints).zip(heads).enumerate() {
        let g = ui.painter().layout(text.into(), theme::semibold(12.0), t.text_muted, head.width());
        let at = Align2::LEFT_CENTER.align_size_within_rect(g.size(), head).min;
        ui.painter().galley(at, g, t.text_muted);
        if !text.is_empty() && !hint.is_empty() {
            ui.interact(head, ui.scope_id().with(("head", i)), egui::Sense::hover()).on_hover_text(hint);
        }
    }
    if place.is_some() {
        shown().for_each(|c| entry(ui, t, c.id));
        return own(ui, t, mine);
    }
    // In the order the places first come.
    let mut places: Vec<Place> = Vec::new();
    for c in &CONFIRMABLE {
        if places.contains(&c.place) {
            continue;
        }
        places.push(c.place);
        group(ui, t, c.place.label());
        for c in CONFIRMABLE.iter().filter(|o| o.place == c.place) {
            entry(ui, t, c.id);
        }
    }
    own(ui, t, mine);
}

fn group(ui: &mut Ui, t: Theme, name: &str) {
    ui.add_space(10.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), egui::Sense::hover());
    ui.painter()
        .text(r.left_center(), Align2::LEFT_CENTER, name, theme::semibold(t.font_size), t.text);
    ui.painter().hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, t.border));
}

/// One of MCS's buttons.
fn entry(ui: &mut Ui, t: Theme, id: &'static str) {
    let Some(c) = confirm_styles::confirmable(id) else { return };
    let row = Row {
        id: c.id,
        label: c.label.tr(),
        hint: c.hint.tr(),
        always: c.always,
        modes: confirm_styles::modes(c.id),
        def: c.def,
        sample: c.sample.map(Msg::tr),
    };
    let mut styles = STYLES.get();
    if let Some(s) = row.ui(ui, t, styles.get(id)) {
        styles.set(id, s);
        STYLES.set(&styles);
    }
}

/// The user's buttons and switches: how they ask is saved with them.
fn own(ui: &mut Ui, t: Theme, mine: impl Fn(&LogicControl) -> bool) {
    let Some(link) = logic::of(ui.ctx()) else { return };
    let controls = link.controls();
    if !controls.iter().any(&mine) {
        return;
    }
    group(ui, t, tr!("Your buttons & switches"));
    for (i, c) in controls.iter().enumerate().filter(|c| mine(c.1)) {
        let name = if c.name.trim().is_empty() { tr!("(unnamed)") } else { &c.name };
        let is_button = c.kind == ControlType::Button;
        let sends = c.actions.iter().chain(&c.off_actions).any(|a| catalog::action(a.kind).vehicle);
        let row = Row {
            id: &c.id,
            label: &if is_button { name.into() } else { tr!("{name} (switch)", name) },
            hint: if sends {
                tr!("Asks only when it sends something to the vehicle")
            } else {
                tr!("Sends nothing to the vehicle yet, so it doesn't ask")
            },
            always: false,
            modes: &Mode::ALL,
            def: TWICE,
            sample: Sample::Plain(name, &if is_button { tr!("{name}?", name) } else { tr!("Turn on?").into() }),
        };
        if let Some(s) = row.ui(ui, t, style_of(c)) {
            let mut all = controls.to_vec();
            if let Some(control) = all.get_mut(i) {
                take_style(control, s);
                link.set_controls(all);
            }
        }
    }
}

fn style_of(c: &LogicControl) -> Style {
    let mode = match c.confirm {
        PressConfirm::Double => Mode::Double,
        PressConfirm::Hold => Mode::Hold,
        PressConfirm::Dialog => Mode::Dialog,
        PressConfirm::None => Mode::None,
    };
    Style {
        mode,
        hold_ms: c.hold_ms,
        allow_armed: c.allow_armed,
        only_armed: false,
    }
}

fn take_style(c: &mut LogicControl, s: Style) {
    c.confirm = match s.mode {
        Mode::Double => PressConfirm::Double,
        Mode::Hold => PressConfirm::Hold,
        Mode::Dialog => PressConfirm::Dialog,
        Mode::None => PressConfirm::None,
    };
    (c.hold_ms, c.allow_armed) = (s.hold_ms, s.allow_armed);
}

struct Row<'a> {
    id: &'a str,
    label: &'a str,
    hint: &'a str,
    always: bool,
    modes: &'static [Mode],
    def: Style,
    sample: Sample<&'a str>,
}

impl Row<'_> {
    /// The new style, when it was changed.
    fn ui(&self, ui: &mut Ui, t: Theme, before: Style) -> Option<Style> {
        let c = self;
        let mut s = before;
        let small = TextStyle::Small.resolve(ui.style());
        let width = name_width(ui);
        let label = ui.painter().layout(c.label.into(), FontId::proportional(t.font_size), t.text, width);
        let hint = (!c.hint.is_empty()).then(|| ui.painter().layout(c.hint.into(), small.clone(), t.text_muted, width));
        let text = label.size().y + hint.as_ref().map_or(0.0, |h| h.size().y + 1.0);
        let at = row(ui, text.max(24.0) + 7.0, t.row_line);
        let top = at[0].center().y - text / 2.0;
        let below = top + label.size().y + 1.0;
        ui.painter().galley(egui::pos2(at[0].left(), top), label, t.text);
        if let Some(h) = hint {
            ui.painter().galley(egui::pos2(at[0].left(), below), h, t.text_muted);
        }
        let mut cell = |(i, place): (usize, Rect), add: &mut dyn FnMut(&mut Ui)| {
            let b = UiBuilder::new().id_salt((c.id, i)).max_rect(place).layout(Layout::left_to_right(Align::Center));
            ui.scope_builder(b, |ui| add(ui));
        };
        cell((1, at[1]), &mut |ui| {
            let list = egui::ComboBox::from_id_salt("mode").selected_text(s.mode.label()).width(at[1].width());
            let r = list.show_ui(ui, |ui| {
                for m in c.modes.iter().copied() {
                    ui.selectable_value(&mut s.mode, m, m.label()).on_hover_text(m.hint());
                }
            });
            r.response.on_hover_text(s.mode.hint());
        });
        cell((2, at[2]), &mut |ui| match s.mode {
            Mode::Hold => {
                // A time saved outside the list still shows.
                let mut times: Vec<u32> = HOLD_CHOICES.into_iter().chain([s.hold_ms]).collect();
                times.sort_unstable();
                times.dedup();
                let secs = |ms: u32| format!("{} s", f64::from(ms) / 1000.0);
                let list = egui::ComboBox::from_id_salt("hold").selected_text(secs(s.hold_ms)).width(at[2].width());
                let r = list.height(300.0).show_ui(ui, |ui| {
                    for ms in times {
                        ui.selectable_value(&mut s.hold_ms, ms, secs(ms));
                    }
                });
                r.response.on_hover_text(tr!("How long to hold"));
            }
            Mode::None => {
                ui.label(RichText::new(tr!("No safety check")).font(theme::semibold(small.size)).color(t.warn));
            }
            _ => {}
        });
        if !c.always {
            cell((3, at[3]), &mut |ui| {
                ui.checkbox(&mut s.allow_armed, "").on_hover_text(ALLOW_ARMED.tr());
            });
        }
        if c.def.only_armed {
            cell((4, at[4]), &mut |ui| {
                ui.checkbox(&mut s.only_armed, "").on_hover_text(ONLY_ARMED.tr());
            });
        }
        cell((5, at[5]), &mut |ui| c.sample(ui, t, before));
        let same = before.same(c.def);
        cell((6, at[6]), &mut |ui| {
            let hint = tr!("Back to the default: {defaultMode}", defaultMode = c.def.mode.label());
            if ui
                .add_enabled(!same, Button::new(tr!("button: back to the default" => "Default")))
                .on_hover_text(hint)
                .clicked()
            {
                s = c.def;
            }
        });
        (s != before).then_some(s)
    }

    /// The button as it looks and asks, which does nothing; "✓" beside it, so it never changes size.
    fn sample(&self, ui: &mut Ui, t: Theme, mut style: Style) {
        let c = self;
        let servos = matches!(c.sample, Sample::Active(..) | Sample::Safed(..));
        let (label, question, look) = match c.sample {
            Sample::Plain(l, q) => (l, q, Look::plain(t)),
            Sample::Primary(l, q) => (l, q, Look::primary(t)),
            Sample::Danger(l, q) => (l, q, Look::danger(t)),
            Sample::Active(l, q) => (l, q, Look::servos(t, true)),
            Sample::Safed(l, q) => (l, q, Look::servos(t, false)),
            Sample::Reboot(l, q) => (l, q, button_color::parse(REBOOT_COLOR).map_or(Look::plain(t), |c| Look::colored(c, false))),
        };
        (style.allow_armed, style.only_armed) = (true, false);
        let mut b = Risky::new("try", c.id, label).question(question).style(style).look(look);
        if servos {
            b = b.font(theme::bold(t.font_size)).size(vec2(150.0, 24.0));
        }
        let id = Id::unique("tried").with(c.id);
        if b.ui(ui, tr!("Try this confirmation (does nothing)")) {
            ui.data_mut(|d| d.insert_temp(id, Instant::now()));
        }
        let since: Option<Instant> = ui.data(|d| d.get_temp(id));
        if let Some(left) = since.and_then(|s| TRIED.checked_sub(s.elapsed())) {
            ui.label(RichText::new("✓").font(theme::bold(16.0)).color(t.accent));
            ui.ctx().request_repaint_after(left);
        }
    }
}
