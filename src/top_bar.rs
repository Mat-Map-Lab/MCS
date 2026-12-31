//! The top bar: the screens and what can be done with them (src/shell/ScreenMenu.tsx), the ⚙ menu,
//! the layout lock, the vehicle shown and the connection. Also the window's title.

use eframe::egui::containers::menu::{self, MenuButton, MenuConfig};
use eframe::egui::{
    self, Align, Align2, Button, Color32, FontId, Id, Layout, Popup, PopupCloseBehavior, Rect, RichText, ScrollArea, Sense, SetOpenCommand, Stroke, TextEdit,
    Ui, pos2, vec2,
};
use mcs_pages::params::Component;
use mcs_ui::tr;
use mcs_vehicle::hub::LinkComponent;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::VehicleState;

use crate::confirm::{Confirm, How};
use crate::dock::{Dock, Screen};
use crate::platform::{DESKTOP, Edition, edition};
use crate::screens::{ICONS, NAME, Start};
use crate::theme::{self, Theme};
use crate::{App, about, connection, selected, units};

pub(crate) const HEIGHT: f32 = 62.0;
/// The network status and what is under it.
const TOOL: egui::Vec2 = vec2(132.0, 25.0);
const RESET: f32 = 118.0;
/// Between the tools and the vehicle.
const GAP: f32 = 24.0;

/// A screen to show in view, with its menu open to name it.
fn new_screen() -> Id {
    Id::unique("new-screen")
}

impl App<'_> {
    pub(crate) fn top_bar(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        gradient(ui.painter(), rect, t.topbar_top, t.topbar_bottom);
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, Color32::BLACK));
        let inside = egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0)));
        ui.scope_builder(inside.layout(Layout::right_to_left(Align::Center)), |ui| {
            match edition() {
                Edition::Desktop => {
                    self.connection.button(ui, &self.commands.hub, &self.dock.kept.link);
                    self.link_and_vehicle(ui, t);
                }
                Edition::Remote => remote_link(ui, t),
                e => about_page(ui, t, e),
            }
            // On the desktop it is in the grid with the link.
            if !matches!(edition(), Edition::Desktop | Edition::Planner) {
                self.vehicle_select(ui);
            }
            ui.add_space(GAP);
            self.tools(ui, t);
            let rest = ui.available_rect_before_wrap().with_min_x(rect.left()).with_max_x(ui.min_rect().left() - 8.0);
            let rest = egui::UiBuilder::new().max_rect(rest.with_min_y(rect.top()).with_max_y(rect.bottom() - 1.0));
            ui.scope_builder(rest.layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                self.screens(ui, t);
            });
        });
        self.title(ui.ctx());
    }

    /// Two by two: the link over the vehicle heard on it and whether its parameters are read. As wide
    /// for every kind of link, so that nothing beside it moves.
    fn link_and_vehicle(&mut self, ui: &mut Ui, t: Theme) {
        let right = connection::pull_width(ui).max(92.0);
        let width = connection::LEFT + connection::SPACE + right;
        let at = ui.available_rect_before_wrap();
        let at = Rect::from_min_max(pos2(at.right() - width, at.top()), at.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing = vec2(connection::SPACE, 3.0);
            ui.spacing_mut().interact_size.y = TOOL.y;
            self.connection.fields(ui, &self.commands.hub, &mut self.dock.kept.link, right);
            ui.horizontal(|ui| {
                self.vehicle_select(ui);
                connection::pull(ui, t);
            });
        });
    }

    /// Two by two, as in the app: the network status and ⚙ over the log open and the lock.
    fn tools(&mut self, ui: &mut Ui, t: Theme) {
        if !DESKTOP {
            self.settings_menu(ui, t);
            self.lock_button(ui, t);
            return;
        }
        let size = vec2(TOOL.x + 34.0, TOOL.y * 2.0 + 3.0);
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            ui.horizontal(|ui| {
                if crate::net_ui::indicator(ui, TOOL) {
                    self.dock.screen = Screen::Settings;
                    self.settings.open("net");
                }
                self.settings_menu(ui, t);
            });
            ui.horizontal(|ui| {
                self.review.chip(ui);
                self.lock_button(ui, t);
            });
        });
    }

    /// The strip of screens scrolls when there are more than fit; what follows it stays in view.
    fn screens(&mut self, ui: &mut Ui, t: Theme) {
        let locked = self.dock.locked;
        let shown: Vec<Screen> = self.dock.screens.iter().filter(|e| !e.hidden).map(|e| e.screen).collect();
        let widths: Vec<f32> = shown.iter().map(|s| button_width(ui, self.dock.label(*s))).collect();
        let all: f32 = widths.iter().sum();
        // In a narrow window RESET SCREENS moves into the menu of all screens.
        let beside = ui.available_width() - 40.0 - RESET;
        let reset_beside = all <= beside || beside >= 200.0;
        let after = match (locked, reset_beside) {
            (true, _) => 0.0,
            (false, true) => 40.0 + RESET,
            (false, false) => 40.0,
        };
        let room = (ui.available_width() - after).max(90.0);
        let overflow = all > room;
        let strip = if overflow { room - 32.0 } else { all };
        let (rect, _) = ui.allocate_exact_size(vec2(strip, ui.available_height()), Sense::hover());
        let builder = egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(builder, |ui| {
            ui.style_mut().always_scroll_the_only_direction = true;
            // Dragging moves a screen, not the strip.
            let source = egui::scroll_area::ScrollSource {
                drag: Default::default(),
                ..egui::scroll_area::ScrollSource::MOUSE_WHEEL
            };
            let strip = ScrollArea::horizontal()
                .id_salt("screens")
                .scroll_source(source)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            // The current one in view once it changes.
            let last = Id::unique("screen last shown");
            let now = self.dock.screen;
            let changed = ui.data(|d| d.get_temp::<Screen>(last)) != Some(now);
            if changed {
                ui.data_mut(|d| d.insert_temp(last, now));
            }
            // An arrow was clicked.
            let go = Id::unique("screens scroll to");
            let strip = match ui.data_mut(|d| d.remove_temp::<f32>(go)) {
                Some(x) => strip.horizontal_scroll_offset(x),
                None => strip,
            };
            let out = strip.show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (s, w) in shown.iter().zip(&widths) {
                    if changed && *s == now {
                        let at = Rect::from_min_size(ui.cursor().min, vec2(*w, 1.0));
                        ui.scroll_to_rect(at, None);
                    }
                    self.screen_button(ui, t, *s, *w);
                }
                // Dragged to an edge: on to the screens out of view.
                if overflow
                    && egui::DragAndDrop::has_payload_of_type::<Screen>(ui.ctx())
                    && let Some(p) = ui.ctx().pointer_interact_pos().filter(|p| rect.contains(*p))
                {
                    let by = if p.x < rect.left() + 40.0 {
                        12.0
                    } else if p.x > rect.right() - 40.0 {
                        -12.0
                    } else {
                        0.0
                    };
                    ui.scroll_with_delta(vec2(by, 0.0));
                    ui.ctx().request_repaint();
                }
            });
            // More out of view at an edge: a page of them at a time.
            let end = (out.content_size.x - rect.width()).max(0.0);
            let was = out.state.clamped_offset().x;
            for (more, left, arrow, by) in [(was > 1.0, rect.left(), "‹", -1.0), (was < end - 1.0, rect.right() - 18.0, "›", 1.0)] {
                let at = Rect::from_min_size(pos2(left, rect.top()), vec2(18.0, rect.height()));
                if more {
                    let b = Button::new(RichText::new(arrow).size(18.0)).fill(t.topbar_top).corner_radius(0.0);
                    if ui.put(at, b).on_hover_text(tr!("More screens")).clicked() {
                        let to = (was + by * (rect.width() * 0.8).max(80.0)).clamp(0.0, end);
                        ui.data_mut(|d| d.insert_temp(go, to));
                        ui.ctx().request_repaint();
                    }
                }
            }
        });
        let small = |s: &str| Button::new(RichText::new(s.to_string()).size(17.0)).min_size(vec2(28.0, 28.0));
        if overflow {
            ui.add_space(4.0);
            // Two clicks for RESET SCREENS.
            let config = menu::MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
            let (r, _) = MenuButton::from_button(small("▾")).config(config).ui(ui, |ui| {
                heading(ui, t, tr!("Screens"));
                ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.7).show(ui, |ui| {
                    for s in &shown {
                        let text = format!("{}  {}", self.dock.entry(*s).map_or("", |e| &e.icon), self.dock.label(*s));
                        if ui.selectable_label(self.dock.screen == *s, text).clicked() {
                            self.dock.screen = *s;
                            ui.close();
                        }
                    }
                });
                if !locked && !reset_beside {
                    ui.separator();
                    self.reset_screens_button(ui, t);
                }
            });
            r.on_hover_text(tr!("All screens"));
        }
        if locked {
            return;
        }
        ui.add_space(4.0);
        let (r, _) = MenuButton::from_button(small("+")).ui(ui, |ui| add_menu(ui, t, &mut self.dock));
        r.on_hover_text(tr!("Add a screen"));
        if reset_beside {
            ui.add_space(8.0);
            self.reset_screens_button(ui, t);
        }
    }

    fn reset_screens_button(&mut self, ui: &mut Ui, t: Theme) {
        let reset = Confirm {
            id: Id::unique("reset-screens"),
            label: tr!("RESET SCREENS"),
            question: tr!("CONFIRM"),
            how: How::As("resetScreens"),
            fill: Color32::TRANSPARENT,
            border: t.border,
            size: vec2(RESET - 8.0, 28.0),
        };
        ui.scope(|ui| {
            ui.style_mut().text_styles.insert(egui::TextStyle::Button, FontId::proportional(11.0));
            ui.visuals_mut().override_text_color = Some(t.text_muted);
            let hint = tr!("Built-in screens back to default: all shown, in their usual order, with their default names and layouts (pop-outs closed). Your own screens are not changed. (Click twice)");
            if reset.ui(ui, hint) {
                self.dock.reset_screens();
                self.failed.clear();
                self.guards.layouts_reset();
            }
        });
    }

    /// An icon over its name, the current one underlined. Dragged to another place in the strip.
    fn screen_button(&mut self, ui: &mut Ui, t: Theme, s: Screen, width: f32) {
        let Some(e) = self.dock.entry(s).cloned() else { return };
        let on = self.dock.screen == s;
        let locked = self.dock.locked;
        let sense = if locked { Sense::click() } else { Sense::click_and_drag() };
        let (_, rect) = ui.allocate_space(vec2(width, ui.available_height()));
        let r = ui.interact(rect, Id::unique(("screen", s)), sense);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, e.shown()));
        r.dnd_set_drag_payload(s);
        let p = ui.painter();
        // The accent of the pages about MCS itself.
        let accent = if s == Screen::Settings { t.mcs_accent } else { t.accent };
        if on {
            p.rect_filled(rect, 0.0, accent.gamma_multiply(0.08));
            p.rect_filled(rect.with_min_y(rect.bottom() - 3.0), 0.0, accent);
        } else if r.hovered() {
            p.rect_filled(rect, 0.0, t.hover());
        }
        let mut color = if on { accent } else { t.text_muted };
        if r.dragged() {
            color = color.gamma_multiply(0.4);
        }
        let center = Align2::CENTER_CENTER;
        p.text(rect.center() - vec2(0.0, 9.0), center, &e.icon, FontId::proportional(22.0), color);
        let mut name = egui::text::LayoutJob::simple_singleline(e.shown().into(), theme::bold(11.0), color);
        name.wrap = egui::text::TextWrapping::truncate_at_width(width - 12.0);
        let name = p.layout_job(name);
        p.galley(rect.center() + vec2(-name.size().x / 2.0, 15.0 - name.size().y / 2.0), name, color);
        if !s.is_tiled() {
            p.text(
                rect.right_top() + vec2(-5.0, 3.0),
                Align2::RIGHT_TOP,
                "🔒",
                FontId::proportional(8.0),
                color.gamma_multiply(0.6),
            );
        }
        if let (Some(_), Some(at)) = (r.dnd_hover_payload::<Screen>(), ui.ctx().pointer_interact_pos()) {
            let after = at.x > rect.center().x;
            let x = if after { rect.right() - 3.0 } else { rect.left() };
            p.rect_filled(Rect::from_min_size(pos2(x, rect.top()), vec2(3.0, rect.height())), 0.0, t.accent);
            if let Some(dragged) = r.dnd_release_payload::<Screen>() {
                self.dock.move_screen(*dragged, s, after);
            }
        }
        if r.clicked() {
            self.dock.screen = s;
        }
        let new = ui.data(|d| d.get_temp::<Screen>(new_screen())) == Some(s);
        if new {
            ui.data_mut(|d| d.remove::<Screen>(new_screen()));
            r.scroll_to_me(None);
        }
        let open = (new || (r.secondary_clicked() && !locked)).then_some(SetOpenCommand::Bool(true));
        Popup::from_response(&r)
            .open_memory(open)
            .kind(egui::PopupKind::Menu)
            .align(egui::RectAlign::BOTTOM_START)
            .layout(Layout::top_down_justified(Align::Min))
            .style(menu::menu_style)
            .gap(0.0)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.screen_menu(ui, t, s, new));
    }

    fn screen_menu(&mut self, ui: &mut Ui, t: Theme, s: Screen, name_it: bool) {
        ui.set_width(236.0);
        let muted = |s: &str| RichText::new(s.to_string()).size(11.0).color(t.text_muted);
        let Some(mut e) = self.dock.entry(s).cloned() else { return };
        let label = e.shown().to_string();
        if s.is_tiled() {
            heading(ui, t, tr!("Name"));
            // Typed here: a name can be empty meanwhile.
            let id = Id::unique(("screen-name", s));
            let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| label.clone());
            let edit = ui.add(TextEdit::singleline(&mut text).char_limit(NAME).desired_width(f32::INFINITY));
            if name_it {
                edit.request_focus();
                if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), edit.id) {
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                    state.cursor.set_char_range(Some(all));
                    state.store(ui.ctx(), edit.id);
                }
            }
            if edit.changed() && !text.trim().is_empty() {
                // Back to the name it came with: kept in English, as it was.
                let own = e.is_built_in() && text.trim() == s.shown();
                e.label = if own { s.title().into() } else { text.trim().into() };
            }
            if edit.has_focus() || edit.changed() {
                ui.data_mut(|d| d.insert_temp(id, text));
            } else {
                ui.data_mut(|d| d.remove::<String>(id));
            }
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                ui.close();
            }
            heading(ui, t, tr!("Icon"));
            egui::Grid::new("icons").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                for (i, icon) in ICONS.into_iter().enumerate() {
                    let b = Button::new(RichText::new(icon).size(16.0)).min_size(vec2(34.0, 28.0)).selected(e.icon == icon);
                    if ui.add(b).clicked() {
                        e.icon = icon.into();
                    }
                    if i % 6 == 5 {
                        ui.end_row();
                    }
                }
            });
            if let Some(now) = self.dock.entry_mut(s) {
                *now = e.clone();
            }
            ui.separator();
            if ui.button(tr!("Duplicate")).clicked() {
                add(ui, &mut self.dock, Start::CopyOf(s));
            }
        } else {
            ui.label(RichText::new(format!("{label} 🔒")).strong());
            ui.label(muted(tr!("A built-in page: it can't be renamed, changed or deleted yet.")));
        }
        if !e.is_built_in() {
            let delete = Confirm {
                id: Id::unique(("delete-screen", s)),
                label: tr!("Delete screen"),
                question: tr!("Click again to delete"),
                how: How::As("deleteScreen"),
                fill: Color32::TRANSPARENT,
                border: t.danger_dim,
                size: vec2(ui.available_width(), 24.0),
            };
            if delete.ui(ui, tr!("Delete this screen and its layout")) {
                self.dock.delete_screen(s);
                ui.close();
            }
            return;
        }
        if s.is_tiled() {
            let hint = tr!("Put this screen's panels back in their default places");
            if ui.button(tr!("Reset {screenName} layout", screenName = label)).on_hover_text(hint).clicked() {
                self.dock.reset_layout(s);
                self.failed.clear();
                self.guards.layouts_reset();
                ui.close();
            }
        }
        ui.separator();
        let hide = ui.add_enabled(self.dock.can_hide(), Button::new(tr!("Hide {shownName}", shownName = label)));
        if hide.on_hover_text(tr!("Take it off the top menu; + shows it again")).clicked() {
            self.dock.hide(s, true);
            ui.close();
        }
        ui.label(muted(tr!("Built-in: can be hidden, not deleted.")));
    }

    fn vehicle_select(&mut self, ui: &mut Ui) {
        let parts = self.snapshot.as_ref().map_or(&[][..], |s| &s.components);
        let label = |c: &LinkComponent| format!("{}-{}", c.sysid, c.name);
        let picked = self.params.view().picked;
        let is_shown = |c: &LinkComponent| match &picked {
            Some((p, _)) => (p.sysid, p.compid) == (c.sysid, c.compid),
            None => c.autopilot && self.selected == Some(c.sysid),
        };
        let shown = match (parts.iter().find(|c| is_shown(c)), self.selected) {
            (Some(c), _) => label(c),
            (None, Some(id)) => id.to_string(),
            (None, None) if parts.is_empty() => tr!("No vehicle").into(),
            (None, None) => tr!("Pick a vehicle").into(),
        };
        let mut pick = None;
        ui.add_enabled_ui(!parts.is_empty(), |ui| {
            let list = egui::ComboBox::from_id_salt("vehicle").selected_text(shown).width(connection::LEFT).truncate().show_ui(ui, |ui| {
                for c in parts {
                    let hint = tr!("System {sysid}, component {compid}", sysid = c.sysid, compid = c.compid);
                    if ui.selectable_label(is_shown(c), label(c)).on_hover_text(hint).clicked() {
                        pick = Some(c);
                    }
                }
            });
            list.response.on_hover_text(tr!(
                "Vehicle / component on this link (system id - type). Picking one shows its vehicle on the HUD and panels, and VEHICLE reads and writes its parameters (an ADS-B receiver, a MAVLink radio such as mLRS…). Flight commands always go to the vehicle's autopilot."
            ));
        });
        let Some(c) = pick else { return };
        let of = Component {
            sysid: c.sysid,
            compid: c.compid,
        };
        self.params.pick((!c.autopilot).then(|| (of, label(c))));
        // A radio with a system id of its own is no vehicle: the one shown stays.
        if self.snapshot.as_ref().is_some_and(|s| s.vehicles.iter().any(|v| v.sysid == of.sysid)) {
            self.selected = Some(of.sysid);
            self.maps.world.selected = self.selected;
        }
    }

    fn lock_button(&mut self, ui: &mut Ui, t: Theme) {
        let on = self.dock.locked;
        let mut b = Button::new(RichText::new(if on { "🔒" } else { "🔓" }).size(15.0));
        if on {
            b = b.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
        }
        let hint = if on {
            tr!("Screens and panels are locked. Click to unlock.")
        } else {
            tr!(
                "Lock screens and panels: no moving, closing, popping out or adding panels, and no changes to the screens (switching screens and tabs still works)"
            )
        };
        if ui.add_sized([30.0, TOOL.y], b).on_hover_text(hint).clicked() {
            self.dock.locked = !on;
        }
    }

    fn settings_menu(&mut self, ui: &mut Ui, t: Theme) {
        let b = Button::new(RichText::new("⚙").size(15.0)).min_size(vec2(30.0, TOOL.y));
        // Asks again in place: stays open.
        let stay = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let (r, _) = MenuButton::from_button(b).config(stay).ui(ui, |ui| {
            ui.set_min_width(230.0);
            let muted = |s: String| RichText::new(s).size(11.0).color(t.text_muted);
            let u = units::of(ui.ctx());
            let now = [units::Quantity::Speed, units::Quantity::Alt, units::Quantity::Dist].map(|q| u.label(q)).join(" · ");
            if ui.add(Button::new(tr!("Units…")).right_text(muted(now))).on_hover_text(tr!("SETTINGS › General")).clicked() {
                self.dock.screen = Screen::Settings;
                self.settings.open("settings");
                ui.close();
            }
            let s = self.dock.screen;
            if self.dock.locked {
                ui.label(muted(tr!("Screens are locked (🔒): unlock to reset layouts.").into()));
            } else {
                if s.is_tiled() && !matches!(s, Screen::User(_)) && ui.button(tr!("Reset {screenName} layout", screenName = self.dock.label(s))).clicked() {
                    self.dock.reset_layout(s);
                    self.failed.clear();
                self.guards.layouts_reset();
                    ui.close();
                }
                ui.separator();
                let reset = Confirm {
                    id: Id::unique("reset-all-ui"),
                    label: tr!("Reset all UI…"),
                    question: tr!("Click again: deletes your screens"),
                    how: How::As("resetAllUi"),
                    fill: Color32::TRANSPARENT,
                    border: t.danger_dim,
                    size: vec2(ui.available_width(), 24.0),
                };
                let hint = tr!("Delete every screen you made and put the built-in screens and their layouts back to default (pop-outs close). Units, HUD layout, logic functions and parameter groups are kept.");
                if reset.ui(ui, hint) {
                    self.dock.reset_all();
                    self.failed.clear();
                self.guards.layouts_reset();
                    ui.close();
                }
            }
            ui.separator();
            let mut on = crate::DEBUG_BAR.get();
            if ui.checkbox(&mut on, tr!("Debug bar")).on_hover_text(tr!("Frame rate and map numbers at the bottom")).changed() {
                crate::DEBUG_BAR.set(&on);
            }
            let hint = tr!("A bug report with MCS's version and recent log, for GitHub");
            if ui.button(tr!("Report an issue…")).on_hover_text(hint).clicked() {
                self.debug.report.open(ui.ctx());
                ui.close();
            }
            if ui.button(tr!("About MCS…")).clicked() {
                about::open(ui.ctx());
                ui.close();
            }
        });
        r.on_hover_text(tr!("Settings"));
    }

    /// The mission's file, as Save would write it, then MCS's version and the vehicle's firmware and board,
    /// as Mission Planner has them.
    fn title(&mut self, ctx: &egui::Context) {
        if !DESKTOP {
            return; // the page's own
        }
        let v = selected(self.snapshot.as_ref(), self.selected);
        let app = format!("MCS - Mission Control System V{}{}", about::VERSION, about::commit());
        let title = vehicle_ident(v).map_or(app.clone(), |i| format!("{app} - {i}"));
        let title = mission_file(&self.plan).map_or(title.clone(), |m| format!("{m} - {title}"));
        let title = mcs_ui::bidi::unmarked(&title);
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }
}

/// "field.mission", with a * for changes that aren't in it.
fn mission_file(plan: &crate::plan::Plan) -> Option<String> {
    let changed = plan.is_unsaved() && !plan.is_empty();
    let Some(name) = plan.path.as_deref().and_then(|p| p.file_name()) else {
        return changed.then(|| tr!("Not saved in a file yet").into());
    };
    Some(format!("{}{}", name.to_string_lossy(), if changed { "*" } else { "" }))
}

/// "ArduPlane V4.5.7 (0358a9c2) on CubeOrange 0035003B 34395106 35333839".
fn vehicle_ident(v: Option<&VehicleState>) -> Option<String> {
    let v = v?;
    let name = match v.firmware {
        Firmware::Unknown => String::new(),
        Firmware::Px4 => "PX4".into(),
        f => format!("{f:?}"),
    };
    let mut parts = vec![name];
    if let Some(f) = &v.firmware_version {
        let release = serde_json::to_value(f.release).ok().and_then(|r| r.as_str().map(String::from));
        let release = release.filter(|r| r != "official").map_or(String::new(), |r| format!("-{r}"));
        parts.push(format!("{}{}{release}", if v.firmware == Firmware::Px4 { "v" } else { "V" }, f.number()));
        parts.extend(f.git.as_ref().map(|g| format!("({g})")));
    }
    parts.retain(|p| !p.is_empty());
    let firmware = parts.join(" ");
    match &v.board {
        Some(b) if firmware.is_empty() => Some(tr!("Firmware on {board}", board = b)),
        Some(b) => Some(tr!("{shown} on {board}", shown = firmware, board = b)),
        None => Some(firmware).filter(|f| !f.is_empty()),
    }
}

/// How this page is connected to the MCS that serves it, and what it may do.
fn remote_link(ui: &mut Ui, t: Theme) {
    use mcs_vehicle::page_link::RelayAccess;
    use mcs_vehicle::page_link::{State, state};
    let (name, color, what) = match state() {
        State::Off | State::Connecting => (tr!("Connecting…"), t.text_muted, tr!("To MCS on the PC")),
        State::Open(RelayAccess::Monitor) => (tr!("Monitor only"), t.text, tr!("This browser watches the vehicle of MCS on the PC")),
        State::Open(RelayAccess::Control) => (tr!("Full control"), t.warn, tr!("This browser may command the vehicle of MCS on the PC")),
        State::Lost => (tr!("Connection lost"), t.danger_text, tr!("MCS on the PC doesn't answer. Trying again…")),
        State::Unpaired => (tr!("Not paired"), t.danger_text, tr!("MCS on the PC ended this browser's session")),
        State::Full => (tr!("Not connected"), t.danger_text, tr!("Too many browsers are connected to MCS on the PC")),
    };
    if matches!(state(), State::Unpaired | State::Full) && ui.button(tr!("Connect again")).clicked() {
        ui.ctx().open_url(egui::OpenUrl::same_tab("/"));
    }
    let size = vec2(300.0, TOOL.y * 2.0);
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Max), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(8.0);
        ui.label(RichText::new(name).strong().color(color));
        ui.label(RichText::new(what).size(11.0).color(t.text_muted));
    });
}

/// What a web page is, where the program has the connection, and where the program is.
fn about_page(ui: &mut Ui, t: Theme, e: Edition) {
    const SITE: &str = "https://mat-map-lab.github.io/MCS/";
    const DOWNLOAD: &str = "https://mat-map-lab.github.io/MCS/download";
    let planner = e == Edition::Planner;
    let link = |ui: &mut Ui, text: &str, url: &str, hint: &str| {
        let r = ui.add(egui::Hyperlink::from_label_and_url(text, url).open_in_new_tab(true));
        r.on_hover_text(hint);
    };
    ui.spacing_mut().item_spacing.x = 10.0;
    link(ui, tr!("MCS site"), SITE, tr!("The MCS website"));
    let (get, hint, name, what, more) = if planner {
        (
            tr!("Get MCS to fly it"),
            tr!("Download MCS for Windows to fly the mission"),
            tr!("Web planner"),
            tr!("Plan, open and save missions in your browser"),
            tr!("The mission is kept in this browser and saved to files. Reading from and writing to a vehicle needs the MCS desktop app."),
        )
    } else {
        (
            tr!("Get MCS"),
            tr!("Download MCS for Windows to fly a real vehicle"),
            tr!("Web demo"),
            tr!("Simulated plane, made-up data, not every feature"),
            tr!(
                "Everything here runs in your browser. The vehicle is simulated: nothing is sent anywhere. Real vehicles, ArduPilot's simulator, \
             calibrations, telemetry logs, logic functions, plugins, Google / Bing maps and weather radar need the desktop app."
            ),
        )
    };
    link(ui, get, DOWNLOAD, hint);
    // What there is room for: the screens come first.
    if ui.available_width() > if planner { 760.0 } else { 1000.0 } {
        let size = vec2(270.0, TOOL.y * 2.0);
        let text = ui.allocate_ui_with_layout(size, Layout::top_down(Align::Max), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(8.0);
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(what).size(11.0).color(t.text_muted));
        });
        text.response.on_hover_text(more);
    }
}

fn heading(ui: &mut Ui, t: Theme, s: &str) {
    ui.label(RichText::new(s.to_uppercase()).font(theme::bold(11.0)).color(t.text_muted));
}

fn button_width(ui: &Ui, label: &str) -> f32 {
    let g = ui.painter().layout_no_wrap(label.into(), theme::bold(11.0), Color32::WHITE);
    (g.size().x + 18.0).clamp(82.0, 150.0)
}

fn add(ui: &mut Ui, dock: &mut Dock, start: Start) {
    let s = dock.add_screen(start);
    ui.data_mut(|d| d.insert_temp(new_screen(), s));
    ui.close();
    ui.ctx().request_repaint();
}

fn add_menu(ui: &mut Ui, t: Theme, dock: &mut Dock) {
    heading(ui, t, tr!("New screen"));
    let now = dock.screen;
    if now.is_tiled() && ui.button(tr!("Copy of {currentName}", currentName = dock.label(now))).clicked() {
        add(ui, dock, Start::CopyOf(now));
    }
    for s in Screen::all().filter(|s| s.is_tiled()) {
        if ui.button(tr!("From the {screen} layout", screen = s.shown())).clicked() {
            add(ui, dock, Start::From(s));
        }
    }
    if ui.button(tr!("new screen template" => "Empty")).clicked() {
        add(ui, dock, Start::Empty);
    }
    let hidden: Vec<(Screen, String)> = dock
        .screens
        .iter()
        .filter(|e| e.hidden)
        .map(|e| (e.screen, format!("{} {}", e.icon, tr!("Show {name}", name = e.shown()))))
        .collect();
    if hidden.is_empty() {
        return;
    }
    ui.separator();
    heading(ui, t, tr!("Hidden screens"));
    for (s, text) in hidden {
        if ui.button(text).clicked() {
            dock.hide(s, false);
            dock.screen = s;
            ui.close();
        }
    }
}

fn gradient(painter: &egui::Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = egui::Mesh::default();
    for (p, c) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), bottom), (r.left_bottom(), bottom)] {
        m.colored_vertex(p, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    painter.add(m);
}
