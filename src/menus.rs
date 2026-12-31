//! MCS's title bar in the main window (in a browser at the top of the page), with the File and Edit
//! menus. File acts on the whole mission from every screen, Edit where the mission is on screen.

use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers, Rect, RichText, Ui, UiBuilder, vec2};
use mcs_mission::MissionKind;
use mcs_ui::tr;

use crate::App;
use crate::dock::{Panel, Screen};
use crate::mission::files::Save;
use crate::mission::selection::Action;
use crate::mission_ui::{FileAct, keys_taken, window_open};
use crate::platform::{DESKTOP, Edition, edition};
use crate::popout_bar;
use crate::theme;

const SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const IMPORT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::I);

/// The keys of the File menu, on every screen. Save as first: its keys hold Save's.
pub fn file_keys(ctx: &egui::Context) -> Option<FileAct> {
    if window_open(ctx) {
        return None;
    }
    let all = [
        (SAVE_AS, FileAct::SaveAs),
        (SAVE, FileAct::Save),
        (OPEN, FileAct::Open),
        (IMPORT, FileAct::Import),
    ];
    let pressed = all.into_iter().find(|(k, _)| ctx.input_mut(|i| i.consume_shortcut(k)))?.1;
    // What was being typed counts: it is taken as the field loses the focus.
    if let Some(id) = ctx.memory(egui::Memory::focused) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    Some(if pressed == FileAct::SaveAs && !DESKTOP { FileAct::Save } else { pressed })
}

fn entry(ui: &mut Ui, on: bool, name: &str, keys: &str) -> bool {
    let clicked = ui.add_enabled(on, Button::new(name).shortcut_text(keys)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

impl App<'_> {
    /// Whether the mission is seen: its keys and the Edit menu must not reach it from elsewhere.
    pub(crate) fn mission_shown(&self) -> bool {
        let panels = [Panel::PlanMap, Panel::Waypoints, Panel::MissionGraph, Panel::Elements, Panel::UndoHistory];
        let shown = panels.iter().any(|p| self.dock.shows_here(*p));
        self.dock.kind() == Screen::Mission || shown || (self.maps.planning() && self.dock.shows_here(Panel::Map))
    }

    pub(crate) fn title_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let title = if DESKTOP { self.window_title.clone() } else { String::new() };
        let room = popout_bar::main(ui, rect, &title, |ui, at| {
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.scope_builder(UiBuilder::new().max_rect(at).layout(layout), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                self.file_menu(ui);
                self.edit_menu(ui);
                ui.min_rect().right()
            })
            .inner
        });
        if room {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        let mut act = None;
        ui.menu_button(tr!("File"), |ui| {
            ui.set_min_width(230.0);
            let plan = &self.plan;
            let name = plan.path.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            let name = name.unwrap_or_else(|| tr!("Not saved in a file yet").into());
            let changed = plan.is_unsaved() && !plan.is_empty();
            let name = if changed { format!("{name} · {}", tr!("unsaved changes")) } else { name };
            ui.label(RichText::new(name).weak().small());
            let idle = !self.mission.is_filing();
            let mut item = |ui: &mut Ui, on: bool, name: &str, keys: &str, what: FileAct| {
                if entry(ui, on, name, keys) {
                    act = Some(what);
                }
            };
            item(ui, true, tr!("New mission"), "", FileAct::New);
            item(ui, idle, tr!("Open mission…"), "Ctrl+O", FileAct::Open);
            item(ui, idle, tr!("Save mission"), "Ctrl+S", FileAct::Save);
            // A page can only download: it would do the same as Save.
            if DESKTOP {
                item(ui, idle, tr!("Save mission as…"), "Ctrl+Shift+S", FileAct::SaveAs);
            }
            ui.separator();
            item(ui, idle, tr!("Import into mission…"), "Ctrl+I", FileAct::Import);
            ui.menu_button(tr!("button: export the plan" => "Export"), |ui| {
                let lists = [
                    (MissionKind::Mission, tr!("Commands")),
                    (MissionKind::Fence, tr!("plan list: the geofence" => "Fence")),
                    (MissionKind::Rally, tr!("Rally points")),
                ];
                for (k, name) in lists {
                    let some = !plan.doc(k).rows().is_empty();
                    item(
                        ui,
                        idle && some,
                        &format!("{name} (.waypoints)…"),
                        if some { "" } else { tr!("a fence with nothing in it" => "empty") },
                        FileAct::Export(Save::List(k)),
                    );
                }
                item(ui, idle, tr!("Mission Planner set (3 files)…"), "", FileAct::Export(Save::Set));
                ui.separator();
                item(ui, idle, tr!("QGroundControl plan (.plan)…"), "", FileAct::Export(Save::Qgc));
                item(ui, idle, tr!("Google Earth (.kml)…"), "", FileAct::Export(Save::Kml));
                item(ui, idle, "GeoJSON (.geojson)…", "", FileAct::Export(Save::GeoJson));
            });
            if edition() != Edition::Planner {
                ui.separator();
                let on = self.target().sysid.is_some() && !self.mission.is_moving();
                item(ui, on, tr!("Read from vehicle…"), "", FileAct::Read);
                item(ui, on, tr!("Write to vehicle…"), "", FileAct::Write);
            }
        });
        if let Some(what) = act {
            let target = self.target();
            self.mission.act(what, &mut self.plan, target, ui.ctx());
        }
    }

    fn edit_menu(&mut self, ui: &mut Ui) {
        let on = self.mission_shown();
        let plan = &mut self.plan;
        ui.add_enabled_ui(on, |ui| {
            ui.menu_button(tr!("Edit"), |ui| {
                ui.set_min_width(230.0);
                let k = plan.active();
                let [undo, redo] = plan.next_steps().map(|s| s.map(str::to_owned));
                let named = |sign: &str, what: &str, step: &Option<String>| match step {
                    Some(s) => format!("{sign} {what} {s}"),
                    None => format!("{sign} {what}"),
                };
                if entry(ui, undo.is_some(), &named("↶", tr!("Undo"), &undo), "Ctrl+Z") {
                    plan.undo();
                }
                if entry(ui, redo.is_some(), &named("↷", tr!("Redo"), &redo), "Ctrl+Y") {
                    plan.redo();
                }
                ui.separator();
                if entry(ui, !plan.doc(k).rows().is_empty(), tr!("Select all"), "Ctrl+A") {
                    plan.select_all(k);
                }
                if entry(ui, Action::Delete.applies(plan, k), Action::Delete.name(), "Del") {
                    Action::Delete.run(plan, k);
                }
                ui.separator();
                for a in Action::ALL.into_iter().filter(|a| *a != Action::Delete) {
                    if entry(ui, a.applies(plan, k), a.name(), "") {
                        a.run(plan, k);
                    }
                }
            })
            .response
            .on_disabled_hover_text(tr!("For the mission: on MISSION, or where one of its panels is"));
        });
    }

    /// Keys pressed over the main window.
    pub(crate) fn mission_keys(&mut self, ctx: &egui::Context) {
        if let Some(what) = self.file_later.take() {
            let target = self.target();
            self.mission.act(what, &mut self.plan, target, ctx);
        }
        if let Some(what) = file_keys(ctx) {
            self.file_later = Some(what);
            ctx.request_repaint();
        }
        if !keys_taken(ctx) && self.mission_shown() {
            crate::mission_ui::shortcuts(ctx, &mut self.plan);
        }
    }
}

/// The Undo History panel: every step, oldest first; a click goes to just after it.
pub fn undo_history(ui: &mut Ui, plan: &mut crate::plan::Plan) {
    const ROW: f32 = 24.0;
    let t = theme::of(ui.ctx());
    let (steps, done) = plan.steps();
    let names: Vec<String> = std::iter::once(tr!("undo history: before the first step" => "Start").to_owned())
        .chain(steps.into_iter().map(str::to_owned))
        .collect();
    let mut to = None;
    // The current one stays in view as steps are added.
    let id = ui.scope_id().with("last step");
    let moved = ui.data(|d| d.get_temp::<(usize, usize)>(id)) != Some((names.len(), done));
    ui.data_mut(|d| d.insert_temp(id, (names.len(), done)));
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, name) in names.iter().enumerate() {
            let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, i == done, name));
            let p = ui.painter_at(r);
            if i == done || response.hovered() {
                p.rect_filled(r, 0.0, t.bg_raised);
            }
            if i == done {
                p.rect_filled(r.with_max_x(r.left() + 3.0), 0.0, t.accent);
                if moved {
                    ui.scroll_to_rect(r, None);
                }
            }
            let font = if i == done {
                theme::semibold(t.font_size)
            } else {
                egui::FontId::proportional(t.font_size)
            };
            let ink = if i > done { t.text_muted.gamma_multiply(0.6) } else { t.text };
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font, ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 20.0);
            let text = p.layout_job(job);
            p.galley(egui::pos2(r.left() + 12.0, r.center().y - text.size().y / 2.0), text, ink);
            if response.clicked() && i != done {
                to = Some(i);
            }
        }
    });
    if let Some(i) = to {
        plan.go_to(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::overlay_ui::tests::Hand;
    use crate::plan::Plan;

    #[test]
    fn a_step_clicked_is_gone_back_to_and_the_later_ones_stay() {
        let mut plan = Plan::default();
        plan.add_waypoint(41.0, -87.0, true);
        plan.add_circle(41.0, -87.0, true);
        plan.add_rally(41.0, -87.0);
        let first = plan.steps().0[0].to_owned();
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| undo_history(ui, p);
        h.idle(draw);
        h.click(&first, draw);
        assert_eq!((h.plan.steps().0.len(), h.plan.steps().1), (3, 1));
        assert_eq!(h.plan.selected_counts().len(), 3);
        assert!(h.plan.rows().len() == 1 && h.plan.doc(MissionKind::Fence).rows().is_empty());
        h.click("Start", draw);
        assert!(h.plan.rows().is_empty() && h.plan.can_redo() && !h.plan.can_undo());
    }
}
