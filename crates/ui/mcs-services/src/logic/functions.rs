//! SETTINGS > Logic Functions (src/system/LogicFunctions.tsx): the user's "when … then …" rules.
//! They read like sentences, with every condition showing its live value and ✓ / ✗, so it is
//! clear why a function is active or isn't.

use mcs_ui::tr;
use std::path::{Path, PathBuf};

use egui::{self, Color32, RichText, Stroke, TextEdit, Ui, vec2};
use mcs_logic::catalog::{self, InputType};
use mcs_logic::engine::ConditionLive;
use mcs_logic::model::{Condition, ControlType, LogicRule, Match, Op, Scalar, VehicleTarget};
use mcs_logic::store::to_text;

use super::link::Link;
use super::model::{self, Choice, EXAMPLES, Input, named};
use super::parts::{self, Around, FIELD, around_field, menu, push_right, room, row, select, small};
use super::{import, panel};
use crate::{Page, open_page, widgets};
use mcs_platform::settings::Key;
use mcs_ui::bidi;
use mcs_ui::job::Job;
use mcs_ui::theme;
use mcs_ui::toast::{self, Severity};
use mcs_ui::units;
use mcs_util::file::write_whole;

const SELECTED: Key<Option<String>> = Key::new("logic.selected", || None);

/// Read or written off the UI thread; `None`: the dialog was closed.
enum Filed {
    Saved(Option<Result<String, String>>),
    Read(Option<Result<import::Imported, String>>),
}

#[derive(Default)]
pub struct Functions {
    examples: bool,
    file: Job<Filed>,
}

fn dialog() -> mcs_platform::FileDialog {
    mcs_platform::FileDialog::new().add_filter(bidi::unmarked(tr!("MCS logic functions")), &["mcslogic", "json"])
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// What an import added, and what this version couldn't take.
fn added(i: &import::Imported) -> (Severity, String) {
    let functions = tr!("{n} function" | "{n} functions" % i.rules.len());
    let text = if i.controls.is_empty() {
        tr!("Added {functions}", functions)
    } else {
        let buttons = tr!("{n} button / switch" | "{n} buttons / switches" % i.controls.len());
        tr!("Added {functions} and {buttons}", functions, buttons)
    };
    if i.lost.is_empty() {
        return (Severity::Info, text);
    }
    let lost: Vec<_> = i.lost.iter().map(|(name, what)| format!("{name} ({})", what.join(", "))).collect();
    (
        Severity::Warn,
        tr!(
            "{added}. Made by a newer MCS, switched off or without a part: {parts}",
            added = text,
            parts = lost.join("; ")
        ),
    )
}

impl Functions {
    pub fn ui(&mut self, ui: &mut Ui, link: &Link, around: &Around<'_>) {
        self.filed(ui.ctx(), link);
        let rules = around.rules;
        let chosen = SELECTED.get();
        let selected = rules.iter().find(|r| Some(&r.id) == chosen.as_ref()).or_else(|| rules.first());
        parts::page(
            ui,
            |ui| self.list(ui, link, around, selected),
            |ui| match selected {
                Some(r) => {
                    ui.push_id(&r.id, |ui| edit(ui, link, r, around));
                }
                None => intro(ui, link),
            },
        );
    }

    fn list(&mut self, ui: &mut Ui, link: &Link, around: &Around<'_>, selected: Option<&LogicRule>) {
        for r in around.rules {
            let on = around.state.active.get(&r.id).copied().unwrap_or(false);
            let here = selected.is_some_and(|s| s.id == r.id);
            if parts::item(ui, here, &r.name, !r.enabled, |ui| panel::light(ui, on)) {
                SELECTED.set(&Some(r.id.clone()));
            }
        }
        ui.add_space(7.0);
        ui.horizontal(|ui| {
            if widgets::primary(ui, tr!("+ New")).clicked() {
                add(link, model::new_rule(model::NEW), vec![]);
            }
            if ui.selectable_label(self.examples, tr!("Examples…")).clicked() {
                self.examples = !self.examples;
            }
        });
        if self.examples {
            ui.add_space(6.0);
            if examples(ui, link) {
                self.examples = false;
            }
        }
        parts::part_title(ui, tr!("import / export" => "File"));
        ui.add_enabled_ui(!self.file.busy(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let hint = tr!("Add logic functions (and their buttons / switches) from a file, e.g. from another PC");
                if ui.button(tr!("Import…")).on_hover_text(hint).clicked() {
                    self.file.asking(ui.ctx(), "logic file", dialog().open(), |path| Ok(read_file(path)));
                }
                let hint = tr!("Save every logic function and button / switch to a file");
                if ui.button(tr!("Export all…")).on_hover_text(hint).clicked() {
                    self.save(ui, "logic-functions", to_text(around.rules, around.controls));
                }
                let Some(r) = selected else { return };
                let hint = tr!("Save only \"{ruleName}\" (and the buttons / switches it uses)", ruleName = r.name);
                if ui.button(tr!("Export this…")).on_hover_text(hint).clicked() {
                    let name: String = r.name.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c)).collect();
                    let name = if name.trim().is_empty() { "logic-function" } else { name.trim() };
                    self.save(ui, name, import::export_one(r, around.controls));
                }
            });
        });
        parts::part_title(ui, tr!("Buttons & switches"));
        for c in around.controls {
            let on = around.state.switches.get(&c.id).copied().unwrap_or(false);
            ui.horizontal(|ui| super::controls::mark(ui, c.kind, on, named(&c.name)));
        }
        let hint = tr!("Make buttons and switches, and what they do (a function can watch them too)");
        if ui.button(tr!("Edit on Buttons & Switches…")).on_hover_text(hint).clicked() {
            open_page(ui.ctx(), Page::Controls);
        }
        ui.add_space(12.0);
    }

    fn save(&mut self, ui: &Ui, name: &str, text: Result<String, String>) {
        let text = match text {
            Ok(text) => text,
            Err(e) => return toast::bad(ui.ctx(), tr!("Export failed: {why}", why = e)),
        };
        let name = format!("{name}.mcslogic");
        self.file.asking(ui.ctx(), "logic file", dialog().set_file_name(name).save(), move |path| {
            Ok(Filed::Saved(
                path.map(|p| write_whole(&p, text.as_bytes()).map(|()| file_name(&p)).map_err(|e| e.to_string())),
            ))
        });
    }

    fn filed(&mut self, ctx: &egui::Context, link: &Link) {
        match self.file.take().and_then(Result::ok) {
            Some(Filed::Saved(Some(Ok(name)))) => toast::info(ctx, tr!("Saved to {file}", file = name)),
            Some(Filed::Saved(Some(Err(e)))) => toast::bad(ctx, tr!("Export failed: {why}", why = e)),
            Some(Filed::Read(Some(Err(e)))) => toast::bad(ctx, tr!("Import failed: {why}", why = e)),
            Some(Filed::Read(Some(Ok(i)))) => {
                let (severity, text) = added(&i);
                toast::say(ctx, severity, text);
                if !i.controls.is_empty() {
                    link.set_controls(link.controls().iter().cloned().chain(i.controls).collect());
                }
                if let Some(first) = i.rules.first() {
                    SELECTED.set(&Some(first.id.clone()));
                    link.set_rules(link.rules().iter().cloned().chain(i.rules).collect());
                }
            }
            _ => {}
        }
    }
}

fn read_file(picked: Option<PathBuf>) -> Filed {
    // A file of functions is small: a wrong pick isn't read whole into memory.
    const MOST: u64 = 16 << 20;
    let read = |p: PathBuf| {
        let size = std::fs::metadata(&p).map_err(|e| e.to_string())?.len();
        if size > MOST {
            return Err(tr!("this isn't an MCS logic functions file").into());
        }
        import::import(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?)
    };
    Filed::Read(picked.map(read))
}

fn add(link: &Link, r: LogicRule, controls: Vec<mcs_logic::model::LogicControl>) {
    if !controls.is_empty() {
        link.set_controls(link.controls().iter().cloned().chain(controls).collect());
    }
    SELECTED.set(&Some(r.id.clone()));
    link.set_rules(link.rules().iter().cloned().chain([r]).collect());
}

fn examples(ui: &mut Ui, link: &Link) -> bool {
    let mut used = false;
    for e in &EXAMPLES {
        if parts::example(ui, e.title.tr(), e.description.tr()) {
            let (r, controls) = (e.make)();
            add(link, r, controls);
            used = true;
        }
    }
    used
}

fn intro(ui: &mut Ui, link: &Link) {
    ui.set_max_width(620.0);
    ui.label(RichText::new(tr!("Make MCS react to what the vehicle is doing")).font(theme::bold(16.0)));
    ui.add_space(6.0);
    widgets::muted(
        ui,
        tr!(
            "A logic function watches things like the flight mode, the mission command being flown or the battery, and when its conditions are true it shows text on the HUD, speaks, plays a sound or sends a command to the vehicle. Start from an example and change it, or make a new one."
        ),
    );
    ui.add_space(8.0);
    examples(ui, link);
    ui.add_space(8.0);
    if widgets::primary(ui, tr!("+ New logic function")).clicked() {
        add(link, model::new_rule(model::NEW), vec![]);
    }
}

// ---- One function ----

fn edit(ui: &mut Ui, link: &Link, rule: &LogicRule, around: &Around<'_>) {
    let mut r = rule.clone();
    match editor(ui, &mut r, around) {
        Some(Do::Duplicate) => {
            let copy = LogicRule {
                id: model::new_id(),
                name: format!("{} (copy)", r.name),
                ..r
            };
            add(link, copy, vec![]);
        }
        Some(Do::Delete) => {
            let mut rest: Vec<_> = around.rules.iter().filter(|x| x.id != r.id).cloned().collect();
            // Conditions on it would never be true again.
            let gone = format!("rule:{}", r.id);
            rest.iter_mut().for_each(|x| x.conditions.retain(|c| c.input != gone));
            SELECTED.set(&rest.first().map(|r| r.id.clone()));
            link.set_rules(rest);
        }
        None if r != *rule => link.set_rules(around.rules.iter().map(|x| if x.id == r.id { &r } else { x }).cloned().collect()),
        None => {}
    }
}

enum Do {
    Duplicate,
    Delete,
}

fn editor(ui: &mut Ui, r: &mut LogicRule, around: &Around<'_>) -> Option<Do> {
    let t = theme::of(ui.ctx());
    let live = around.state.live.get(&r.id);
    let watching = around.state.watching.get(&r.id).copied();
    let todo = head(ui, r, around, watching);
    ui.add_space(6.0);
    vehicle(ui, r, around, watching);
    if !r.conditions.is_empty() || !r.actions.is_empty() {
        ui.add_space(6.0);
        let mut text = egui::text::LayoutJob::default();
        let format = |color| egui::TextFormat::simple(egui::FontId::proportional(13.0), color);
        let words = model::summary(r, around.inputs, around.controls, around.modes, &around.units);
        text.append(&words, 0.0, format(t.text));
        if !r.confirm && r.actions.iter().any(|a| catalog::action(a.kind).vehicle) {
            let note = tr!("Vehicle commands are sent without asking.");
            text.append(&format!(" {note}"), 0.0, format(t.warn));
        }
        let shown = egui::Frame::new()
            .fill(t.bg_panel)
            .corner_radius(3.0)
            .inner_margin(egui::Margin::symmetric(12, 8));
        let shown = shown.show(ui, |ui| {
            ui.set_width(ui.available_width().min(876.0));
            ui.label(text);
        });
        let edge = shown.response.rect;
        ui.painter().rect_filled(edge.with_max_x(edge.left() + 3.0), 1.0, t.accent);
    }

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        let text = tr!("When {matchSelect} of these are true", matchSelect = FIELD);
        let (before, after) = around_field(&text);
        title(ui, before);
        let options = [
            (Match::All, tr!("when all of these are true" => "all")),
            (Match::Any, tr!("when any of these are true" => "any")),
        ];
        select(ui, "match", &mut r.match_, &options);
        title(ui, after);
    });
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    let (join, own) = (model::joiner(r), format!("rule:{}", r.id));
    let mut gone = None;
    for (i, c) in r.conditions.iter_mut().enumerate() {
        if i > 0 {
            let (at, _) = ui.allocate_exact_size(vec2(60.0, 12.0), egui::Sense::hover());
            let font = egui::FontId::proportional(11.0);
            ui.painter().text(
                at.left_center() + vec2(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                join.to_uppercase(),
                font,
                t.text_muted,
            );
        }
        let now = live.and_then(|l| l.get(&c.id));
        ui.push_id(c.id.clone(), |ui| {
            if condition(ui, c, now, &own, around) {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        r.conditions.remove(i);
    }
    if r.conditions.is_empty() {
        small(ui, tr!("No conditions yet: add one below."));
    }
    let (_, new) = inputs(ui, "add a condition", tr!("+ Add a condition…"), "", &own, around);
    r.conditions.extend(new.map(|i| i.condition(around.modes)));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let text = tr!("Wait {field} seconds before it becomes active", field = FIELD);
        let (before, after) = around_field(&text);
        ui.label(before);
        if parts::number(ui, "hold", 52.0, &mut r.hold_sec) {
            r.hold_sec = r.hold_sec.max(0.0);
        }
        ui.label(after);
        small(ui, tr!("(the conditions must stay true that long; 0 = at once)"));
    });

    ui.add_space(14.0);
    title(ui, tr!("when … then …" => "Then"));
    let confirm = r.confirm;
    parts::action_list(ui, &mut r.actions, around, Some(confirm), tr!("Nothing happens yet: add an action below."));
    todo
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::bold(14.0)));
}

fn head(ui: &mut Ui, r: &mut LogicRule, around: &Around<'_>, watching: Option<u8>) -> Option<Do> {
    let t = theme::of(ui.ctx());
    let mut todo = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
        ui.add(
            TextEdit::singleline(&mut r.name)
                .font(theme::semibold(16.0))
                .desired_width(300.0)
                .hint_text(tr!("Name")),
        );
        status(ui, r, around, watching);
        ui.checkbox(&mut r.enabled, tr!("logic function turned on" => "On")).on_hover_text(tr!("Turn this logic function on or off"));
        let ask = RichText::new(tr!("Prompt for confirmation")).color(if r.confirm { t.text } else { t.warn });
        room(ui, 180.0);
        ui.checkbox(&mut r.confirm, ask).on_hover_text(
            tr!(
                "Ticked: vehicle commands from this function ask Send / Don't send first (recommended).\nUnticked: they are sent straight away. Arm and disarm always ask."
            ),
        );
        push_right(ui, 186.0);
        if ui.add_sized([86.0, 24.0], egui::Button::new(tr!("Duplicate"))).clicked() {
            todo = Some(Do::Duplicate);
        }
        if parts::delete(ui, &r.id, tr!("Delete this logic function")) {
            todo = Some(Do::Delete);
        }
    });
    todo
}

/// As wide for every state: what is beside it stays.
fn status(ui: &mut Ui, r: &LogicRule, around: &Around<'_>, watching: Option<u8>) {
    let t = theme::of(ui.ctx());
    let met = || model::is_met(r, |c| around.state.live.get(&r.id).and_then(|l| l.get(c)).cloned());
    let hex = Color32::from_rgb;
    let (text, fill, color) = if !r.enabled {
        (tr!("Turned off").into(), t.bg, t.text_muted)
    } else if watching.is_none() && !model::is_default_vehicle(r) {
        (tr!("Doesn't apply now").into(), t.bg, t.text_muted)
    } else if around.state.active.get(&r.id) == Some(&true) {
        (tr!("Active now").into(), hex(0x1f, 0x5a, 0x2c), hex(0xb8, 0xf5, 0xc4))
    } else if r.hold_sec > 0.0 && met() {
        let wait = units::trimmed(r.hold_sec, 3);
        (
            tr!("Conditions met, waiting {hold} s", hold = wait),
            hex(0x5a, 0x4a, 0x1a),
            hex(0xff, 0xe3, 0x9a),
        )
    } else {
        (tr!("Not active").into(), t.chip, t.text_muted)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(210.0, 24.0), egui::Sense::hover());
    let g = ui.painter().layout_no_wrap(text, egui::FontId::proportional(12.0), color);
    let chip = egui::Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(g.size().x + 20.0, 20.0));
    let line = Stroke::new(1.0, if fill == t.bg { t.border } else { fill });
    ui.painter().rect(chip, 10.0, fill, line, egui::StrokeKind::Inside);
    ui.painter().galley(chip.center() - g.size() / 2.0, g, color);
}

fn vehicle(ui: &mut Ui, r: &mut LogicRule, around: &Around<'_>, watching: Option<u8>) {
    let t = theme::of(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Vehicle"))
            .on_hover_text(tr!("Which vehicle this function watches, and sends its commands to"));
        let mut ids = around.vehicles.to_vec();
        if let VehicleTarget::Sysid { sysid } = r.vehicle {
            ids.push(sysid);
        }
        ids.sort_unstable();
        ids.dedup();
        let names: Vec<_> = ids.iter().map(|id| (*id, tr!("Vehicle {vehicleSelect}", vehicleSelect = id))).collect();
        let named = names.iter().map(|(id, n)| (VehicleTarget::Sysid { sysid: *id }, n.as_str()));
        let options: Vec<_> = std::iter::once((VehicleTarget::Selected, tr!("Selected vehicle"))).chain(named).collect();
        select(ui, "vehicle", &mut r.vehicle, &options);
        ui.add_space(8.0);
        let hint = tr!(
            "Which kind of vehicle this function is for. With none of that kind connected it doesn't apply:\nit stays off, as if turned off, so one set of functions serves a plane and a copter."
        );
        let text = tr!("for which kind of vehicle" => "For {kindSelect}", kindSelect = FIELD);
        let (before, after) = around_field(&text);
        ui.label(before).on_hover_text(hint);
        select(ui, "kind", &mut r.vehicle_kind, &model::kinds());
        // An empty label puts what follows back at the start of the row.
        if !after.is_empty() {
            ui.label(after);
        }
        ui.add_space(8.0);
        if let Some((note, idle)) = model::watching_note(r, watching, around.vehicles.len()) {
            let color = if idle { t.warn } else { t.text_muted };
            ui.label(RichText::new(note).size(12.0).color(color));
        }
    });
}

// ---- Conditions ----

/// What a condition can look at; `own`: this function itself, which it can't.
fn inputs<'a>(ui: &mut Ui, tag: &str, shown: &str, now: &str, own: &str, around: &Around<'a>) -> (egui::Response, Option<&'a Input>) {
    menu(ui, tag, 230.0, shown, |ui| {
        let mut picked = None;
        for (g, label) in model::GROUPS {
            let of = || around.inputs.iter().filter(|i| i.group == g && i.id != own);
            if of().next().is_some() {
                parts::group(ui, label.tr());
            }
            for i in of() {
                let r = ui.push_id(&i.id, |ui| ui.selectable_label(i.id == now, &i.label)).inner;
                let r = if let Some(h) = &i.hint { r.on_hover_text(h) } else { r };
                if r.clicked() {
                    picked = Some(i);
                }
            }
        }
        picked
    })
}

/// True: remove it.
fn condition(ui: &mut Ui, c: &mut Condition, live: Option<&ConditionLive>, own: &str, around: &Around<'_>) -> bool {
    let ok = live.is_some_and(|l| l.ok);
    let mut gone = false;
    let border = ok.then_some(Color32::from_rgb(0x2f, 0x7a, 0x3e));
    row(ui, border, None, |ui| {
        let input = around.inputs.iter().find(|i| i.id == c.input);
        let shown = input.map_or("", |i| i.label.as_str());
        let (_, new) = inputs(ui, "input", shown, &c.input, own, around);
        if let Some(i) = new.filter(|i| i.id != c.input) {
            *c = Condition {
                id: c.id.clone(),
                ..i.condition(around.modes)
            };
            return;
        }
        let now = match input {
            Some(i) => {
                if i.point {
                    point(ui, c, around);
                }
                compared(ui, c, i);
                values(ui, c, i, around);
                i.live(live.and_then(|l| l.value.as_ref()), around.modes, &around.units)
            }
            None => {
                small(ui, tr!("This input no longer exists"));
                "—".into()
            }
        };
        let t = theme::of(ui.ctx());
        let text = format!("{} {}", tr!("the live value" => "now: {nowValue}", nowValue = now), if ok { "✓" } else { "✗" });
        let color = match (ok, t.light) {
            (true, false) => Color32::from_rgb(0x6b, 0xe0, 0x7f),
            (true, true) => t.accent,
            _ => t.text_muted,
        };
        push_right(ui, parts::text_width(ui, &text, egui::FontId::proportional(12.0)) + 6.0 + parts::REMOVE);
        let text = egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap_mode(egui::TextWrapMode::Extend);
        ui.add(text).on_hover_text(if ok { tr!("True now") } else { tr!("Not true now") });
        gone = parts::remove(ui, tr!("Remove this condition"));
    });
    gone
}

fn compared(ui: &mut Ui, c: &mut Condition, i: &Input) {
    let ops = i.ops();
    if ops.len() < 2 {
        let word = if i.kind == InputType::Text {
            tr!("logic condition operator" => "contains")
        } else {
            tr!("condition: input is value" => "is")
        };
        small(ui, word);
        return;
    }
    let options: Vec<_> = ops.iter().map(|o| (*o, model::op_option(*o))).collect();
    if select(ui, "op", &mut c.op, &options) {
        let first = c.values.first().cloned().unwrap_or(Scalar::Number(0.0));
        match c.op {
            Op::Between => {
                let second = c.values.get(1).cloned().unwrap_or_else(|| first.clone());
                c.values = vec![first, second];
            }
            Op::Is | Op::IsNot => {}
            _ => c.values = vec![first],
        }
    }
}

/// "lat, lon", with a button to take the vehicle's position.
fn point(ui: &mut Ui, c: &mut Condition, around: &Around<'_>) {
    let now = c.arg.clone().unwrap_or_default();
    room(ui, 300.0);
    let (r, typed) = widgets::draft(ui, "point", &now, 190.0, tr!("lat, lon (degrees)"));
    if !r.has_focus() && !now.trim().is_empty() && catalog::parse_point(Some(&now)).is_none() {
        let danger = theme::of(ui.ctx()).danger;
        ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.0, danger), egui::StrokeKind::Outside);
    }
    r.on_hover_text(tr!("The position, as latitude, longitude in degrees (e.g. 41.8594, -87.6085)"));
    if let Some(s) = typed {
        c.arg = Some(s.trim().into());
    }
    let v = around.v.filter(|v| v.has_position);
    let hint = if v.is_some() {
        tr!("Use the vehicle's position now")
    } else {
        tr!("No vehicle position")
    };
    let b = ui.add_enabled(v.is_some(), egui::Button::new(tr!("Vehicle here")));
    if let Some(v) = v.filter(|_| b.on_hover_text(hint).on_disabled_hover_text(hint).clicked()) {
        c.arg = Some(format!("{:.7}, {:.7}", v.lat, v.lon));
    }
}

fn values(ui: &mut Ui, c: &mut Condition, i: &Input, around: &Around<'_>) {
    if i.kind == InputType::Bool {
        let mut yes = c.values.first() != Some(&Scalar::Bool(false));
        if select(ui, "yes", &mut yes, &[(true, i.word(true)), (false, i.word(false))]) {
            c.values = vec![Scalar::Bool(yes)];
        }
        return;
    }
    if i.kind == InputType::Number {
        let two = c.op == Op::Between;
        c.values.resize(if two { 2 } else { 1 }, Scalar::Number(0.0));
        for (n, v) in c.values.iter_mut().enumerate() {
            if n > 0 {
                small(ui, tr!("between two values" => "and"));
            }
            let mut x = v.number();
            let field = i
                .quantity
                .map_or_else(|| units::Input::plain().decimals(6), |q| units::Input::new(q).decimals(2));
            room(ui, 78.0);
            if field.width(70.0).ui(ui, ("value", n), &mut x).changed() {
                *v = Scalar::Number(x);
            }
        }
        let unit = i.unit_label(&around.units);
        if !unit.is_empty() {
            small(ui, unit);
        }
        return;
    }
    let choices: &[Choice] = i.choices(around.modes);
    let text = i.kind == InputType::Text;
    let several = text || matches!(c.op, Op::Is | Op::IsNot);
    let mut gone = None;
    let shown = if several { c.values.len() } else { 1 };
    for (n, v) in c.values.iter_mut().take(shown).enumerate() {
        if n > 0 {
            small(ui, tr!("either value" => "or"));
        }
        if text {
            let mut s = v.text();
            room(ui, 218.0);
            if ui
                .add(TextEdit::singleline(&mut s).desired_width(210.0).hint_text(tr!("words in the message")))
                .changed()
            {
                *v = Scalar::Text(s);
            }
        } else {
            let width = if choices.len() > 40 { 200.0 } else { 160.0 };
            parts::choose(ui, ("choice", n), width, v, choices);
        }
        let hint = if text { tr!("Remove this phrase") } else { tr!("Remove this choice") };
        if shown > 1 && ui.push_id(n, |ui| parts::remove(ui, hint)).inner {
            gone = Some(n);
        }
    }
    if let Some(n) = gone {
        c.values.remove(n);
    }
    let hint = if text {
        tr!("Also match another phrase")
    } else {
        tr!("Also accept another value")
    };
    if several {
        room(ui, 44.0);
        if ui.small_button(format!("+ {}", tr!("either value" => "or"))).on_hover_text(hint).clicked() {
            c.values.push(choices.first().map_or(Scalar::Text(String::new()), |c| c.value.clone()));
        }
    }
}

/// Which mark a control has: ▣ a button, ◉ / ○ a switch.
pub fn sign(kind: ControlType, on: bool) -> &'static str {
    match (kind, on) {
        (ControlType::Button, _) => "▣",
        (_, true) => "◉",
        _ => "○",
    }
}
