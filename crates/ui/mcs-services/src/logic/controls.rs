//! SETTINGS > Buttons & Switches (src/system/ButtonsSwitches.tsx): the user's own buttons and
//! switches and what they do. A button runs its actions when pressed; a switch has some for
//! turning on and some for turning off. Kept with the logic functions, which can watch them.

use egui::{self, RichText, Stroke, TextEdit, Ui, vec2};
use mcs_logic::model::{Action, ControlType, LogicControl, PressConfirm};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::button;
use super::functions::sign;
use super::link::Link;
use super::model::{TEMPLATES, new_id};
use super::parts::{self, Around, push_right, select, small};
use crate::{Page, open_page, widgets};
use mcs_platform::settings::Key;
use mcs_ui::theme;

const SELECTED: Key<Option<String>> = Key::new("controls.selected", || None);

/// The colors MCS's own buttons have (src/shell/buttonColor.ts).
const COLORS: [(&str, Msg); 12] = [
    ("#5d8a26", msg!("Green (Execute, Disarm)")),
    ("#1d6b30", msg!("Dark green (Servos Active)")),
    ("#6a2020", msg!("Dark red (Arm)")),
    ("#b42318", msg!("Red (Servos Safed)")),
    ("#e04040", msg!("Bright red (asking to confirm)")),
    ("#6b3a0c", msg!("Brown (fence tools)")),
    ("#ffe14d", msg!("Yellow (Mission)")),
    ("#3ddc84", msg!("Light green (Fence)")),
    ("#c084fc", msg!("Purple (Reboot Vehicle, Rally)")),
    ("#00e5ff", msg!("Cyan (Overlay)")),
    ("#30343a", msg!("Gray (ordinary buttons)")),
    ("#1a1c1e", msg!("Black (input boxes)")),
];

const HOLDS: [u32; 10] = [500, 1000, 1500, 2000, 3000, 4000, 5000, 6000, 8000, 10_000];

#[derive(Default)]
pub struct Controls {
    examples: bool,
}

/// ▣ or ◉ and the name, in a list.
pub fn mark(ui: &mut Ui, kind: ControlType, on: bool, name: &str) {
    let t = theme::of(ui.ctx());
    let color = if on { egui::Color32::from_rgb(0x30, 0xd1, 0x58) } else { t.text_muted };
    let hint = match (kind, on) {
        (ControlType::Button, _) => tr!("Button"),
        (_, true) => tr!("Switch: on"),
        _ => tr!("Switch: off"),
    };
    ui.label(RichText::new(sign(kind, on)).color(color)).on_hover_text(hint);
    ui.add(egui::Label::new(name).truncate());
}

fn add(link: &Link, c: LogicControl) {
    SELECTED.set(&Some(c.id.clone()));
    link.set_controls(link.controls().iter().cloned().chain([c]).collect());
}

impl Controls {
    pub fn ui(&mut self, ui: &mut Ui, link: &Link, around: &Around<'_>) {
        let controls = around.controls;
        let chosen = SELECTED.get();
        let selected = controls.iter().find(|c| Some(&c.id) == chosen.as_ref()).or_else(|| controls.first());
        let examples = &mut self.examples;
        let mut show = false;
        parts::page(
            ui,
            |ui| list(ui, link, around, selected, examples),
            |ui| match selected {
                Some(c) => {
                    ui.push_id(&c.id, |ui| edit(ui, link, c, around));
                }
                None => show = intro(ui),
            },
        );
        self.examples |= show;
    }
}

fn list(ui: &mut Ui, link: &Link, around: &Around<'_>, selected: Option<&LogicControl>, examples: &mut bool) {
    let t = theme::of(ui.ctx());
    for c in around.controls {
        let on = selected.is_some_and(|s| s.id == c.id);
        let mark = |ui: &mut Ui| {
            let hint = if c.kind == ControlType::Button { tr!("Button") } else { tr!("Switch") };
            ui.label(RichText::new(sign(c.kind, true)).color(t.text_muted)).on_hover_text(hint);
        };
        if parts::item(ui, on, &c.name, false, mark) {
            SELECTED.set(&Some(c.id.clone()));
        }
    }
    ui.add_space(7.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let new = |kind, name: &str| {
            let n = around.controls.iter().filter(|c| c.kind == kind).count() + 1;
            add(link, LogicControl::new(new_id(), format!("{name} {n}"), kind));
        };
        if widgets::primary(ui, tr!("+ Button"))
            .on_hover_text(tr!("Runs its actions each time it is pressed"))
            .clicked()
        {
            new(ControlType::Button, "Button");
        }
        let hint = tr!("Stays on or off: actions for turning on, and for turning off");
        if ui.button(tr!("+ Switch")).on_hover_text(hint).clicked() {
            new(ControlType::Switch, "Switch");
        }
        if ui.selectable_label(*examples, tr!("Examples…")).clicked() {
            *examples = !*examples;
        }
    });
    if *examples {
        ui.add_space(6.0);
        for (title, make) in TEMPLATES {
            if parts::example(ui, title.tr(), "") {
                add(link, make());
                *examples = false;
            }
        }
    }
}

/// True: show the examples.
fn intro(ui: &mut Ui) -> bool {
    ui.set_max_width(620.0);
    ui.label(RichText::new(tr!("Your own buttons and switches")).font(theme::bold(16.0)));
    ui.add_space(6.0);
    widgets::muted(
        ui,
        tr!(
            "A button can change the flight mode, go to a waypoint, set a servo or relay, change a parameter, reboot the autopilot or send any MAVLink command. A switch does one thing when turned on and another when turned off. Press them in the Logic Controls tab, or put them on the Actions tab (SETTINGS › Actions tab, button bank)."
        ),
    );
    ui.add_space(8.0);
    widgets::primary(ui, tr!("Start from an example…")).clicked()
}

fn edit(ui: &mut Ui, link: &Link, control: &LogicControl, around: &Around<'_>) {
    let mut c = control.clone();
    if editor(ui, link, &mut c, around) {
        let rest: Vec<_> = around.controls.iter().filter(|x| x.id != c.id).cloned().collect();
        SELECTED.set(&rest.first().map(|c| c.id.clone()));
        link.set_controls(rest);
        crate::actions::grid::remove_control(&c.id);
        // Conditions on it could never be true again.
        let gone = format!("ctrl:{}", c.id);
        if around.rules.iter().any(|r| r.conditions.iter().any(|x| x.input == gone)) {
            let mut rules = around.rules.to_vec();
            rules.iter_mut().for_each(|r| r.conditions.retain(|x| x.input != gone));
            link.set_rules(rules);
        }
    } else if c != *control {
        link.set_controls(around.controls.iter().map(|x| if x.id == c.id { &c } else { x }).cloned().collect());
    }
}

/// True: delete it.
fn editor(ui: &mut Ui, link: &Link, c: &mut LogicControl, around: &Around<'_>) -> bool {
    let t = theme::of(ui.ctx());
    let is_switch = c.kind == ControlType::Switch;
    let mut delete = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(sign(c.kind, true)).size(16.0).color(t.text_muted));
        let name = TextEdit::singleline(&mut c.name).font(theme::semibold(16.0)).desired_width(300.0);
        ui.add(name.hint_text(tr!("Name")).char_limit(40));
        ui.label(RichText::new(if is_switch { tr!("Switch") } else { tr!("Button") }).color(t.text_muted));
        push_right(ui, 90.0);
        delete = parts::delete(ui, &c.id, if is_switch { tr!("Delete this switch") } else { tr!("Delete this button") });
    });
    ui.add_space(8.0);
    asks(ui, c);
    ui.add_space(10.0);
    color(ui, c);

    let (on, none) = if is_switch {
        (tr!("When turned on"), tr!("Nothing yet: add an action below."))
    } else {
        (
            tr!("When pressed"),
            tr!("Nothing yet (a logic function can still watch it): add an action below."),
        )
    };
    actions(ui, on, &mut c.actions, around, none);
    if is_switch {
        actions(ui, tr!("When turned off"), &mut c.off_actions, around, none);
        ui.add_space(10.0);
        mcs_pages::setup_screen::check(
            ui,
            &mut c.revert_on_refusal,
            tr!("Go back if the vehicle refuses"),
            tr!(
                "When enabled, this switch reverts to off if the flight controller refuses (or doesn't answer) what turning it on sends, and back to on if it refuses turning off. When disabled, it stays where you put it; the refusal still shows on it."
            ),
        );
    }
    ui.add_space(8.0);
    widgets::muted(
        ui,
        if is_switch {
            tr!(
                "Actions run in order, each waiting up to 1.5 s for the vehicle's answer (shown on the switch and in the Messages tab), sent to the vehicle selected in the connection bar."
            )
        } else {
            tr!(
                "Actions run in order, each waiting up to 1.5 s for the vehicle's answer (shown on the button and in the Messages tab), sent to the vehicle selected in the connection bar."
            )
        },
    );

    heading(ui, tr!("Use it"));
    ui.horizontal(|ui| {
        button::ui(ui, link, c, vec2(180.0, 46.0), around.v);
        ui.add_space(6.0);
        let real = if is_switch {
            tr!("This is the real switch: it sends to the vehicle.")
        } else {
            tr!("This is the real button: it sends to the vehicle.")
        };
        small(ui, real);
    });

    heading(ui, tr!("Where it is"));
    let item = |text: &str| format!("•  {text}");
    small(ui, &item(tr!("The Logic Controls tab (right-click a tab bar, Settings column).")));
    let presets = crate::actions::grid::presets_with(&c.id);
    small(
        ui,
        &if presets.is_empty() {
            item(tr!("Not on the Actions tab: add it from the button bank on SETTINGS › Actions tab."))
        } else {
            item(&tr!("The Actions tab: {presetList}.", presetList = presets.join(", ")))
        },
    );
    let watched = format!("ctrl:{}", c.id);
    let watchers = around.rules.iter().filter(|r| r.conditions.iter().any(|x| x.input == watched));
    let watchers: Vec<_> = watchers.map(|r| format!("\"{}\"", r.name)).collect();
    ui.horizontal(|ui| {
        small(
            ui,
            &if watchers.is_empty() {
                item(&tr!(
                    "No logic function watches it (a function can: \"{name}\" is one of its conditions).",
                    name = c.name
                ))
            } else {
                item(&tr!("Watched by {watcherList}.", watcherList = watchers.join(", ")))
            },
        );
        if ui.link(RichText::new(tr!("Logic Functions…")).size(12.0)).clicked() {
            open_page(ui.ctx(), Page::Logic);
        }
    });
    delete
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(text).font(theme::bold(14.0)));
    ui.add_space(4.0);
}

fn actions(ui: &mut Ui, title: &str, list: &mut Vec<Action>, around: &Around<'_>, none: &str) {
    heading(ui, title);
    ui.push_id(title, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        parts::action_list(ui, list, around, None, none);
    });
}

/// How it asks before it sends (the styles of the app's Confirmations).
fn asks(ui: &mut Ui, c: &mut LogicControl) {
    let t = theme::of(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Ask first"));
        let modes = [
            (PressConfirm::Double, tr!("Click twice")),
            (PressConfirm::Hold, tr!("Click, then hold")),
            (PressConfirm::Dialog, tr!("Confirm window")),
            (PressConfirm::None, tr!("No confirmation")),
        ];
        let about = match c.confirm {
            PressConfirm::Double => tr!("Click, then click again within 3 s"),
            PressConfirm::Hold => tr!("Click, then press and hold for the set time (letting go cancels); a double click can't trigger it"),
            PressConfirm::Dialog => tr!("A window asks: Confirm or Cancel"),
            PressConfirm::None => tr!("Runs on the first click"),
        };
        ui.scope(|ui| select(ui, "confirm", &mut c.confirm, &modes)).response.on_hover_text(about);
        // The same room for each: what follows stays.
        ui.allocate_ui_with_layout(vec2(100.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(100.0);
            if c.confirm == PressConfirm::Hold {
                // A time from a file that isn't on the list still shows.
                let mut all = HOLDS.to_vec();
                all.push(c.hold_ms);
                all.sort_unstable();
                all.dedup();
                let names: Vec<_> = all.iter().map(|ms| (*ms, format!("{} s", f64::from(*ms) / 1000.0))).collect();
                let options: Vec<_> = names.iter().map(|(ms, n)| (*ms, n.as_str())).collect();
                ui.scope(|ui| select(ui, "hold", &mut c.hold_ms, &options))
                    .response
                    .on_hover_text(tr!("How long to hold"));
            } else if c.confirm == PressConfirm::None {
                ui.label(RichText::new(tr!("No safety check")).size(12.0).color(t.warn));
            }
        });
        ui.checkbox(&mut c.allow_armed, tr!("Allow while armed"))
            .on_hover_text(tr!("Allow while armed: unchecked, the button works only while the vehicle is disarmed"));
        small(ui, tr!("Asks only when it sends something to the vehicle."));
    });
}

fn color(ui: &mut Ui, c: &mut LogicControl) {
    let t = theme::of(ui.ctx());
    let now = c.color.as_deref().and_then(theme::from_hex);
    ui.horizontal(|ui| {
        ui.label(tr!("Button color"));
        if now.is_none() {
            ui.label(RichText::new(tr!("color" => "(default)")).color(t.text_muted));
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (hex, name) in COLORS {
            let color = theme::from_hex(hex).unwrap_or(t.bg_raised);
            let (rect, r) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::click());
            let line = match (now == Some(color), r.hovered()) {
                (true, _) => Stroke::new(2.0, t.text),
                (_, true) => Stroke::new(1.0, t.text_muted),
                _ => Stroke::new(1.0, t.border),
            };
            ui.painter().rect(rect, 3.0, color, line, egui::StrokeKind::Inside);
            if r.on_hover_text(name.tr()).clicked() {
                c.color = Some(hex.into());
            }
        }
        ui.add_space(8.0);
        ui.label(tr!("color" => "Custom"));
        let picked = now.unwrap_or(t.bg_raised);
        let mut rgb = [picked.r(), picked.g(), picked.b()];
        if ui.color_edit_button_srgb(&mut rgb).on_hover_text(tr!("Any color")).changed() {
            c.color = Some(theme::to_hex(egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])));
        }
        if ui.add_enabled(now.is_some(), egui::Button::new(tr!("color" => "Default"))).clicked() {
            c.color = None;
        }
    });
}
