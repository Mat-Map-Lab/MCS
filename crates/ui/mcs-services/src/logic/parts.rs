//! What the two editors share: rows that read like a sentence and wrap, drop-downs with headings,
//! an action's row (src/system/LogicFunctions.tsx).

use egui::{self, Color32, FontId, Rect, Response, RichText, Stroke, TextEdit, Ui, vec2};
use mcs_logic::catalog::{self, ActionDef, ActionGroup, ParamDef, ParamType};
use mcs_logic::model::{Action, ActionKind, ControlType, LogicControl, LogicRule, Scalar, When};
use mcs_logic::runner::LogicState;
use mcs_ui::tr;
use mcs_vehicle::vehicle::VehicleState;

use super::common;
use super::model::{self, Choice, Input, named};
use mcs_ui::theme;
use mcs_ui::units::{self, Units};

/// What an editor sees of everything else.
pub struct Around<'a> {
    pub rules: &'a [LogicRule],
    pub controls: &'a [LogicControl],
    pub state: &'a LogicState,
    pub inputs: &'a [Input],
    pub modes: &'a [Choice],
    pub units: Units,
    pub v: Option<&'a VehicleState>,
    /// The system ids connected.
    pub vehicles: &'a [u8],
}

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.into(), font, Color32::WHITE).size().x
}

fn body(ui: &Ui) -> FontId {
    egui::TextStyle::Body.resolve(ui.style())
}

/// On the next line when `width` doesn't fit on this one.
pub fn room(ui: &mut Ui, width: f32) {
    if ui.available_size_before_wrap().x < width.min(ui.max_rect().width()) {
        ui.end_row();
    }
}

/// So far to the right that `width` ends at the edge.
pub fn push_right(ui: &mut Ui, width: f32) {
    room(ui, width);
    let left = ui.available_size_before_wrap().x - width - ui.spacing().item_spacing.x;
    if left > 0.0 {
        ui.add_space(left);
    }
}

/// A condition or an action: a box across the page; `mark`: the color of its left edge.
pub fn row(ui: &mut Ui, border: Option<Color32>, mark: Option<Color32>, add: impl FnOnce(&mut Ui)) {
    let t = theme::of(ui.ctx());
    let line = Stroke::new(1.0, border.unwrap_or(t.border));
    let frame = egui::Frame::new().fill(t.bg_panel).stroke(line).corner_radius(4.0);
    let r = frame.inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            add(ui);
        });
    });
    if let Some(c) = mark {
        let r = r.response.rect;
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 2.0, c);
    }
}

pub fn remove(ui: &mut Ui, hint: &str) -> bool {
    let t = theme::of(ui.ctx());
    let b = egui::Button::new(RichText::new("✕").color(t.text_muted)).frame(false);
    ui.add_sized([REMOVE, 20.0], b).on_hover_text(hint).clicked()
}
pub const REMOVE: f32 = 22.0;

/// Stands for a control inside a sentence: `tr!("Wait {field} seconds", field = FIELD)`.
pub const FIELD: &str = "\u{0}";

/// What is before and after the control in such a sentence.
pub fn around_field(text: &str) -> (&str, &str) {
    let (before, after) = text.split_once(FIELD).unwrap_or((text, ""));
    (before.trim(), after.trim())
}

/// A drop-down of one width, whatever is chosen.
pub fn menu<R>(ui: &mut Ui, tag: impl egui::AsIdSalt, width: f32, shown: &str, add: impl FnOnce(&mut Ui) -> Option<R>) -> (Response, Option<R>) {
    room(ui, width);
    let r = egui::ComboBox::from_id_salt(tag)
        .selected_text(shown)
        .width(width)
        .truncate()
        .height(420.0)
        .show_ui(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            add(ui)
        });
    (r.response, r.inner.flatten())
}

pub fn group(ui: &mut Ui, label: &str) {
    let t = theme::of(ui.ctx());
    ui.add_space(4.0);
    ui.label(RichText::new(label).font(theme::bold(12.0)).color(t.text_muted));
}

/// One of `options`, in a drop-down as wide as the widest.
pub fn select<T: PartialEq + Clone>(ui: &mut Ui, tag: impl egui::AsIdSalt, now: &mut T, options: &[(T, &str)]) -> bool {
    let font = body(ui);
    let widest = options.iter().map(|o| text_width(ui, o.1, font.clone())).fold(0.0, f32::max);
    let shown = options.iter().find(|o| o.0 == *now).map_or("", |o| o.1);
    let (_, picked) = menu(ui, tag, widest + 34.0, shown, |ui| {
        let mut picked = None;
        for (value, label) in options {
            if ui.selectable_label(value == now, *label).clicked() {
                picked = Some(value.clone());
            }
        }
        picked
    });
    let changed = picked.as_ref().is_some_and(|p| p != now);
    if let Some(p) = picked {
        *now = p;
    }
    changed
}

/// One of a list with headings; a value not in it still shows.
pub fn choose(ui: &mut Ui, tag: impl egui::AsIdSalt, width: f32, now: &mut Scalar, choices: &[Choice]) {
    let shown = model::label_of(now, choices);
    let (_, picked) = menu(ui, tag, width, &shown, |ui| {
        let (mut picked, mut last) = (None, "");
        for c in choices {
            if c.group != last {
                group(ui, c.group);
                last = c.group;
            }
            if ui.selectable_label(model::same(&c.value, now), &c.label).clicked() {
                picked = Some(c.value.clone());
            }
        }
        picked
    });
    if let Some(p) = picked {
        *now = p;
    }
}

pub fn number(ui: &mut Ui, tag: impl egui::AsIdSalt, width: f32, v: &mut f64) -> bool {
    room(ui, width + 8.0);
    units::Input::plain().decimals(6).width(width).ui(ui, tag, v).changed()
}

pub fn small(ui: &mut Ui, text: &str) -> Response {
    let color = theme::of(ui.ctx()).text_muted;
    let text = RichText::new(text).size(12.0).color(color);
    ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend))
}

const ACTIONS: [ActionGroup; 4] = [ActionGroup::Show, ActionGroup::Sound, ActionGroup::Vehicle, ActionGroup::Mcs];

/// The actions on offer; a button's own: not those that last while a function is active.
fn actions(ui: &mut Ui, now: Option<ActionKind>, of_control: bool) -> Option<ActionKind> {
    let mut picked = None;
    for g in ACTIONS {
        group(
            ui,
            match g {
                ActionGroup::Show => tr!("group of actions: show text" => "Show"),
                ActionGroup::Sound => tr!("group of actions" => "Sound"),
                ActionGroup::Vehicle if of_control => tr!("group of actions" => "Vehicle"),
                ActionGroup::Vehicle => tr!("Vehicle (sent once each time it becomes active)"),
                ActionGroup::Mcs => "MCS",
            },
        );
        for a in catalog::actions().iter().filter(|a| a.group == g && !(of_control && a.while_active)) {
            if ui.selectable_label(now == Some(a.kind), a.label.as_str()).clicked() {
                picked = Some(a.kind);
            }
        }
    }
    picked
}

const KIND: f32 = 230.0;

/// A list of actions, and adding to it.
pub fn action_list(ui: &mut Ui, list: &mut Vec<Action>, around: &Around<'_>, rule: Option<bool>, empty: &str) {
    let mut gone = None;
    for (i, a) in list.iter_mut().enumerate() {
        let id = a.id.clone();
        ui.push_id(id, |ui| {
            if action(ui, a, around, rule) {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        list.remove(i);
    }
    if list.is_empty() {
        small(ui, empty);
    }
    let (_, new) = menu(ui, "add an action", KIND, tr!("+ Add an action…"), |ui| actions(ui, None, rule.is_none()));
    list.extend(new.map(model::new_action));
}

/// True: remove it. `rule`: a function's, and whether it asks; `None`: a button's own.
fn action(ui: &mut Ui, a: &mut Action, around: &Around<'_>, rule: Option<bool>) -> bool {
    let t = theme::of(ui.ctx());
    let def = catalog::action(a.kind);
    let mut gone = false;
    row(ui, None, def.vehicle.then_some(t.warn), |ui| {
        let (_, kind) = menu(ui, "kind", KIND, def.label.as_str(), |ui| actions(ui, Some(a.kind), rule.is_none()));
        if let Some(k) = kind.filter(|k| *k != a.kind) {
            *a = Action {
                id: a.id.clone(),
                when: a.when,
                ..model::new_action(k)
            };
            return;
        }
        if a.kind == ActionKind::Command {
            ready_made(ui, a);
        }
        for p in &def.params {
            param(ui, a, p, around);
        }
        gone = ending(ui, a, def, rule);
    });
    gone
}

fn ending(ui: &mut Ui, a: &mut Action, def: &ActionDef, rule: Option<bool>) -> bool {
    let t = theme::of(ui.ctx());
    let font = FontId::proportional(12.0);
    let asks = rule
        .filter(|_| def.vehicle && !def.never_ask)
        .map(|confirm| catalog::asks_first(confirm, a.kind));
    let note = asks.map(|asks| if asks { tr!("asks first") } else { tr!("sent without asking") });
    let mut width = REMOVE + note.map_or(0.0, |n| text_width(ui, n, font.clone()) + 6.0);
    const WHEN: f32 = 180.0;
    match rule {
        None => {}
        Some(_) if def.while_active => width += text_width(ui, tr!("while active"), font) + 6.0,
        Some(_) => width += WHEN + 6.0,
    }
    push_right(ui, width);
    if rule.is_some() {
        if def.while_active {
            small(ui, tr!("while active"));
        } else {
            let options = [(When::Start, tr!("when it becomes active")), (When::End, tr!("when it stops"))];
            select(ui, "when", &mut a.when, &options);
        }
    }
    if let Some((asks, note)) = asks.zip(note) {
        let hint = match (asks, def.always_ask) {
            (true, true) => tr!("Arming and disarming always ask first"),
            (true, _) => tr!("Asks Send / Don't send first (Prompt for confirmation is on)"),
            _ => tr!("Sent straight away (Prompt for confirmation is off for this function)"),
        };
        let text = RichText::new(note).size(12.0).color(if asks { t.text_muted } else { t.warn });
        ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend)).on_hover_text(hint);
    }
    remove(ui, tr!("Remove this action"))
}

const P: [&str; 7] = ["p1", "p2", "p3", "p4", "p5", "p6", "p7"];

/// "Send a MAVLink command": a ready-made one fills in the number and P1-P7.
fn ready_made(ui: &mut Ui, a: &mut Action) {
    let known = common::known(a.number("command"), P.map(|p| a.number(p)));
    let shown = match known {
        Some(k) => k.label.tr(),
        None if a.number("command") == 0.0 => tr!("Common command…"),
        None => tr!("Custom command"),
    };
    let (r, picked) = menu(ui, "common", 260.0, shown, |ui| {
        let mut picked = None;
        for c in &common::COMMON {
            let on = known.is_some_and(|k| std::ptr::eq(k, c));
            if ui.selectable_label(on, c.label.tr()).on_hover_text(c.hint.tr()).clicked() {
                picked = Some(c);
            }
        }
        picked
    });
    r.on_hover_text(known.map_or(tr!("Pick a common command to fill in the number and parameters"), |k| k.hint.tr()));
    if let Some(c) = picked {
        a.params.insert("command".into(), Scalar::Number(c.command.into()));
        for (key, v) in P.into_iter().zip(c.params) {
            a.params.insert(key.into(), Scalar::Number(v));
        }
    }
}

fn param(ui: &mut Ui, a: &mut Action, p: &'static ParamDef, around: &Around<'_>) {
    let width = f32::from(p.width.unwrap_or(60));
    let name = p.label.as_str();
    let now = a.params.get(&p.key).cloned();
    let mut set = |v: Scalar| drop(a.params.insert(p.key.clone(), v));
    let text = now.as_ref().map(Scalar::text).unwrap_or_default();
    match p.kind {
        ParamType::Text => {
            let mut text = text;
            room(ui, width + 8.0);
            let edit = TextEdit::singleline(&mut text).desired_width(width);
            if ui
                .add(edit.hint_text(p.placeholder.as_deref().unwrap_or_default()))
                .on_hover_text(name)
                .changed()
            {
                set(Scalar::Text(text));
            }
        }
        ParamType::Number => {
            let label = text_width(ui, name, FontId::proportional(12.0));
            room(ui, label + width + 14.0);
            small(ui, name);
            let mut n = now.map_or(0.0, |v| v.number());
            if number(ui, &p.key, width, &mut n) {
                set(Scalar::Number(n));
            }
        }
        ParamType::Bool => {
            let mut on = now == Some(Scalar::Bool(true));
            room(ui, 80.0);
            if ui.checkbox(&mut on, name).changed() {
                set(Scalar::Bool(on));
            }
        }
        ParamType::Mode => {
            let mut mode = Scalar::Text(text);
            choose(ui, &p.key, 150.0, &mut mode, around.modes);
            if now.as_ref() != Some(&mode) {
                set(mode);
            }
        }
        ParamType::Select => {
            let options: Vec<_> = p.options.iter().flatten().map(|o| (o.value.clone(), o.label.as_str())).collect();
            let mut text = text;
            if select(ui, &p.key, &mut text, &options) {
                set(Scalar::Text(text));
            }
        }
        ParamType::Screen => {
            let options = model::SCREENS.map(|(id, s)| (Some(s), id, s.shown()));
            let shown = model::screen_of(&text);
            let (_, picked) = menu(ui, &p.key, 130.0, shown.map_or(text.as_str(), |s| s.shown()), |ui| {
                let picked = options.iter().filter(|o| ui.selectable_label(o.0 == shown, o.2).clicked());
                picked.last().map(|o| o.1)
            });
            if let Some(id) = picked {
                set(Scalar::Text(id.into()));
            }
        }
        ParamType::Switch => {
            let switches: Vec<_> = around.controls.iter().filter(|c| c.kind == ControlType::Switch).collect();
            if switches.is_empty() {
                small(ui, tr!("Add a switch first (SETTINGS › Buttons & Switches)"));
                return;
            }
            let shown = switches.iter().find(|c| c.id == text).map_or(tr!("Choose a switch…"), |c| named(&c.name));
            let (_, picked) = menu(ui, &p.key, 160.0, shown, |ui| {
                let picked = switches.iter().filter(|c| ui.selectable_label(c.id == text, named(&c.name)).clicked());
                picked.last().map(|c| c.id.clone())
            });
            if let Some(id) = picked {
                set(Scalar::Text(id));
            }
        }
    }
}

/// The page: a list on the left, the chosen one on the right.
pub fn page(ui: &mut Ui, list: impl FnOnce(&mut Ui), editor: impl FnOnce(&mut Ui)) {
    const LIST: f32 = 250.0;
    let t = theme::of(ui.ctx());
    let all = ui.available_rect_before_wrap();
    let (left, right) = all.split_left_right_at_x(all.left() + LIST);
    ui.painter().vline(left.right() - 0.5, left.y_range(), Stroke::new(1.0, t.border));
    let mut part = |rect: Rect, id: &str, add: &mut dyn FnMut(&mut Ui)| {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(id), |ui| {
            egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, add);
        });
    };
    let (mut list, mut editor) = (Some(list), Some(editor));
    part(left.shrink2(vec2(10.0, 0.0)), "list", &mut |ui| {
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.set_max_width(LIST - 24.0);
        if let Some(f) = list.take() {
            f(ui);
        }
    });
    part(right.with_min_x(right.left() + 20.0).with_max_x(right.right() - 8.0), "editor", &mut |ui| {
        ui.add_space(12.0);
        ui.set_max_width(ui.available_width().min(1100.0));
        if let Some(f) = editor.take() {
            f(ui);
        }
        ui.add_space(40.0);
    });
}

/// A line of the list: what `mark` draws, the name. True when clicked.
pub fn item(ui: &mut Ui, on: bool, name: &str, off: bool, mark: impl FnOnce(&mut Ui)) -> bool {
    let t = theme::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
    let line = Stroke::new(1.0, t.accent);
    if on {
        ui.painter().rect(rect, 4.0, t.bg_raised, line, egui::StrokeKind::Inside);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover());
    }
    let inner = egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 0.0)));
    ui.scope_builder(inner.layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        mark(ui);
        if off {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                small(ui, tr!("logic function turned off" => "off"));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let name = RichText::new(named(name)).color(t.text_muted).strikethrough();
                    ui.add(egui::Label::new(name).truncate().selectable(false));
                });
            });
        } else {
            ui.add(egui::Label::new(RichText::new(named(name)).color(t.text)).truncate().selectable(false));
        }
    });
    r.clicked()
}

/// "FILE", "BUTTONS & SWITCHES": a part of the list under the names.
pub fn part_title(ui: &mut Ui, text: &str) {
    let t = theme::of(ui.ctx());
    ui.add_space(14.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, t.border));
    ui.add_space(8.0);
    ui.label(RichText::new(text.to_uppercase()).font(theme::bold(11.0)).color(t.text_muted));
}

/// Something ready-made to start from: its name, and what it does.
pub fn example(ui: &mut Ui, title: &str, about: &str) -> bool {
    let t = theme::of(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    job.append(title, 0.0, egui::TextFormat::simple(theme::bold(13.0), t.text));
    if !about.is_empty() {
        job.append(&format!("\n{about}"), 0.0, egui::TextFormat::simple(FontId::proportional(12.0), t.text_muted));
    }
    let b = egui::Button::new(job).wrap().min_size(vec2(ui.available_width(), 28.0));
    ui.scope(|ui| {
        ui.style_mut().visuals.button_frame = true;
        ui.spacing_mut().button_padding = vec2(8.0, 6.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| ui.add(b))
            .inner
            .clicked()
    })
    .inner
}

/// Asks twice.
pub fn delete(ui: &mut Ui, id: &str, hint: &str) -> bool {
    let t = theme::of(ui.ctx());
    let c = mcs_ui::confirm::Confirm {
        id: egui::Id::unique(("delete logic", id)),
        label: tr!("Delete"),
        question: tr!("Delete it?"),
        how: mcs_ui::confirm::How::As("delete"),
        fill: t.bg_raised,
        border: t.border,
        size: vec2(90.0, 24.0),
    };
    c.ui(ui, hint)
}
