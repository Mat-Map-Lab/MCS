//! VEHICLE > OSD (src/vehicle/OsdSetup.tsx), ArduPilot: the text the autopilot overlays on the FPV
//! video. Each of its four screens is shown as a grid of characters to drag the items on, with the
//! list of every item the vehicle has beside it, then the settings all screens share. The samples
//! in the preview are MCS's own, not the OSD's font: right place, rough look.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use egui::{
    self, Align, Align2, Color32, ComboBox, EventFilter, FontId, Id, Key, Layout, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};

use super::kit::{Look, ask_as, param_check};
use super::osd_items::{
    Grid, Item, NTSC_ROWS, SCREENS, SHARED, copy_writes, drawable, grid_of, items, overlaps, param, reset_writes, same_type_twice, sample, telemetry_note,
};
use super::write_all;
use crate::vehicle::kit::{self, Field, Runner, Writes};
use mcs_pages::params::Params;
use mcs_pages::setup_screen::Cx;
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

/// The preview's width; an OSD character is 12 × 18.
const STAGE: f32 = 660.0;
const CHAR_RATIO: f32 = 1.5;
/// The list beside it, at least this wide.
const LIST: f32 = 380.0;
const LABEL: f32 = 170.0;
const ANOTHER: Msg = msg!("Another vehicle or parameter list is shown now: not written");

const ARROWS: [(Key, i32, i32); 4] = [(Key::ArrowLeft, -1, 0), (Key::ArrowRight, 1, 0), (Key::ArrowUp, 0, -1), (Key::ArrowDown, 0, 1)];

#[derive(Default)]
pub struct Osd {
    reboot: Runner,
    /// The screen edited; 0: the first there is.
    screen: u8,
    selected: Option<String>,
    filter: String,
    moving: Option<Move>,
    writer: Arc<Writer>,
    layout: Option<LayoutWrite>,
    /// Where Copy goes.
    copy_to: u8,
    drawn: bool,
}

/// An item being moved (not written yet), or being written.
struct Move {
    screen: u8,
    id: String,
    x: i32,
    y: i32,
    /// The parameter list it was started on: never written to another vehicle's.
    list: u64,
    how: How,
}

enum How {
    /// Where the pointer took it, and where it was.
    Drag { from: egui::Pos2, x: i32, y: i32, moved: bool },
    /// With the arrow keys, not let go yet.
    Keys,
    /// Dropped; over when nobody holds this any more.
    Written(Weak<()>),
    /// That over: this frame's values may be from just before, the next one's have it.
    Settled,
}

/// Drops are written one after another, and a newer one takes over from an older.
#[derive(Default)]
struct Writer {
    newest: AtomicU64,
    turn: Mutex<()>,
}

/// The copy or reset running: only one at a time, whatever page shows.
struct LayoutWrite {
    done: Arc<AtomicUsize>,
    total: usize,
    running: Weak<()>,
}

fn is_over(w: &Weak<()>) -> bool {
    w.strong_count() == 0
}

impl Osd {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, ctx: &egui::Context, cx: &Cx<'_>) {
        if self.layout.as_ref().is_some_and(|l| is_over(&l.running)) {
            self.layout = None;
        }
        if let Some(m) = &mut self.moving
            && let How::Written(w) = &m.how
            && is_over(w)
        {
            m.how = How::Settled;
            ctx.request_repaint();
        } else if self.moving.as_ref().is_some_and(|m| matches!(m.how, How::Settled)) {
            self.moving = None;
        }
        match self.moving.as_ref().map(|m| &m.how) {
            // The page closed: what the keys did stands, a drag was never let go.
            Some(How::Keys) if !self.drawn => self.drop_it(cx),
            Some(How::Drag { .. }) if !self.drawn => self.moving = None,
            _ => {}
        }
        self.drawn = false;
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("OSD setup")) {
            return;
        }
        self.drawn = true;
        let p = cx.p;
        let has = |n: &str| p.param(n).is_some();
        kit::bar(ui, cx, tr!("OSD settings"), Writes::AtOnce, |_| {});
        kit::scroll(ui, |ui| {
            self.reboot.banner(ui, cx);
            let Some(kind) = p.param("OSD_TYPE").and_then(|_| p.value("OSD_TYPE")) else {
                ui.weak(if p.list.params.is_empty() {
                    tr!("Read the parameters to see the OSD settings.")
                } else {
                    tr!("No OSD parameters (OSD_TYPE) in this vehicle's list: its firmware was built without OSD support.")
                });
                return;
            };
            let screens: Vec<u8> = SCREENS.filter(|n| has(&format!("OSD{n}_ENABLE"))).collect();
            kit::section(ui, tr!("OSD type"), |ui| {
                let all = [("OSD_TYPE".into(), tr!("Type")), ("OSD_TYPE2".into(), tr!("Second OSD"))];
                fields(ui, cx, &all);
                let warn = theme::of(ui.ctx()).warn;
                if kind == 0.0 {
                    ui.colored_label(warn, tr!("The OSD is off, and the autopilot hides its other settings. To set it up: pick the type, reboot the autopilot, then Refresh Params. An OSD on a serial port also needs that port's SERIALn_PROTOCOL: MSP (32), DJI FPV (33) or DisplayPort (42)."));
                } else if screens.is_empty() {
                    ui.colored_label(
                        warn,
                        tr!("The OSD's settings aren't in the parameter list yet: reboot the autopilot, then Refresh Params."),
                    );
                }
                if same_type_twice(&|n| p.value(n)) {
                    ui.colored_label(warn, tr!("Both OSDs are of the same type: the autopilot's pre-arm check doesn't allow that."));
                }
            });
            if kind == 0.0 {
                return;
            }
            if let Some(first) = screens.first() {
                if !screens.contains(&self.screen) {
                    self.screen = *first;
                }
                self.editor(ui, cx, &screens);
            }
            for (title, all) in SHARED {
                let there: Vec<_> = all.iter().filter(|f| has(f.0)).map(|f| (f.0.to_string(), f.1.tr())).collect();
                if !there.is_empty() {
                    kit::section(ui, title.tr(), |ui| fields(ui, cx, &there));
                }
            }
        });
    }

    fn editor(&mut self, ui: &mut Ui, cx: &Cx<'_>, screens: &[u8]) {
        let p = cx.p;
        let get = |n: &str| p.value(n);
        let screen = self.screen;
        let names: Vec<&str> = p.list.params.iter().map(|x| x.name.as_str()).filter(|n| p.param(n).is_some()).collect();
        let mut all = items(screen, names.iter().copied(), &get);
        if let Some(m) = self.moving.as_ref().filter(|m| m.screen == screen && m.list == p.list.generation)
            && let Some(i) = all.iter_mut().find(|i| i.id == m.id)
        {
            (i.x, i.y) = (m.x, m.y);
        }
        let enabled = get(&format!("OSD{screen}_ENABLE")).is_some_and(|v| v != 0.0);
        let mut go = None;
        // The head and the body, drawn one after the other.
        let me = RefCell::new(&mut *self);
        let head = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for n in screens {
                let on = get(&format!("OSD{n}_ENABLE")).is_some_and(|v| v != 0.0);
                if tab(ui, *n, *n == screen, on) {
                    go = Some(*n);
                }
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            if enabled && !all.is_empty() {
                // At the right end while there is room, by the width they had when last drawn.
                let id = Id::unique("osd layout tools width");
                let width = ui.data(|d| d.get_temp::<f32>(id));
                let space = (ui.available_size_before_wrap().x - width.unwrap_or(560.0)).max(12.0);
                ui.add_space(space);
                let from = ui.cursor().min;
                me.borrow_mut().layout_tools(ui, cx, screens, &names);
                let to = ui.cursor().min;
                // Broken into rows, they need more room.
                let now = if to.y == from.y { to.x - from.x } else { width.unwrap_or(560.0) + 40.0 };
                if width != Some(now) && (to.y == from.y || space > 12.0) {
                    ui.data_mut(|d| d.insert_temp(id, now));
                    ui.ctx().request_repaint();
                }
            }
        };
        kit::framed(ui, tr!("OSD screens"), head, |ui| {
            ui.add_space(4.0);
            let own = [
                ("ENABLE", tr!("Use this screen")),
                ("CHAN_MIN", tr!("Shown from (switch PWM)")),
                ("CHAN_MAX", tr!("Shown up to (switch PWM)")),
                ("TXT_RES", tr!("Text resolution (DisplayPort)")),
                ("FONT", tr!("Font (DisplayPort)")),
                ("ESC_IDX", tr!("ESC shown")),
            ];
            fields(ui, cx, &own.map(|(n, label)| (format!("OSD{screen}_{n}"), label)));
            if all.is_empty() {
                let t = theme::of(ui.ctx());
                if enabled {
                    ui.colored_label(t.warn, tr!("This screen's items aren't in the parameter list yet: Refresh Params."));
                } else {
                    kit::help(
                        ui,
                        tr!("This screen is off, and the autopilot hides its items. Enable it, then Refresh Params."),
                    );
                }
                return;
            }
            ui.add_space(6.0);
            let grid = grid_of(screen, &get);
            let over = overlaps(&all, &get);
            let room = ui.available_width();
            let beside = room >= STAGE + 16.0 + LIST;
            let left = STAGE.min(room);
            let parts = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui_with_layout(vec2(left, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    me.borrow_mut().left(ui, cx, grid, &all, &over);
                });
                let width = if beside { room - STAGE - 16.0 } else { room };
                ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    me.borrow_mut().list(ui, cx, grid, &all, &over);
                });
            };
            if beside {
                ui.horizontal_top(parts);
            } else {
                ui.vertical(parts);
            }
        });
        if let Some(n) = go.filter(|n| *n != screen) {
            if matches!(self.moving.as_ref().map(|m| &m.how), Some(How::Keys)) {
                self.drop_it(cx);
            }
            (self.screen, self.selected) = (n, None);
            self.filter.clear();
        }
    }

    /// The preview and what is said under it.
    fn left(&mut self, ui: &mut Ui, cx: &Cx<'_>, grid: Grid, all: &[Item], over: &BTreeMap<String, Vec<String>>) {
        ScrollArea::horizontal()
            .id_salt("osd preview")
            .show(ui, |ui| self.preview(ui, cx, grid, all, over));
        ui.add_space(4.0);
        let t = theme::of(ui.ctx());
        match all.iter().find(|i| self.selected.as_deref() == Some(i.id.as_str())) {
            Some(i) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(RichText::new(&i.id).font(theme::bold(t.font_size)));
                    ui.label(format!(": {}", tr!("column {column}, row {row}", column = i.x, row = i.y)));
                });
            }
            None => _ = ui.label(tr!("Drag an item, or click it and use the arrow keys (Shift: 5 at a time).")),
        }
        let mut about = tr!("An approximate preview: positions are the OSD's own, but the text is a sample and the OSD's symbols and font look different. Dimmed items reach past the screen's edge.").to_string();
        if grid.cols == 30 {
            about.push(' ');
            about += tr!("An analog NTSC picture shows only the rows above the dashed line; PAL shows all 16.");
        }
        kit::help(ui, &about);
    }

    fn preview(&mut self, ui: &mut Ui, cx: &Cx<'_>, grid: Grid, all: &[Item], over: &BTreeMap<String, Vec<String>>) {
        let get = |n: &str| cx.p.value(n);
        let t = theme::of(ui.ctx());
        let cell = vec2(STAGE / grid.cols as f32, STAGE / grid.cols as f32 * CHAR_RATIO);
        let (stage, r) = ui.allocate_exact_size(vec2(STAGE, grid.rows as f32 * cell.y), Sense::click_and_drag());
        let paint = ui.painter_at(stage);
        // The video's own black and white, not the theme's.
        paint.rect_filled(stage, 0.0, Color32::from_rgb(0x20, 0x26, 0x2c));
        let line = Stroke::new(1.0, Color32::from_white_alpha(0x12));
        for n in 0..grid.cols {
            paint.vline(stage.left() + n as f32 * cell.x + 0.5, stage.y_range(), line);
        }
        for n in 0..grid.rows {
            paint.hline(stage.x_range(), stage.top() + n as f32 * cell.y + 0.5, line);
        }
        if grid.cols == 30 {
            let y = stage.top() + NTSC_ROWS as f32 * cell.y;
            let ends = [pos2(stage.left(), y), pos2(stage.right(), y)];
            paint.extend(egui::Shape::dashed_line(&ends, Stroke::new(1.0, Color32::from_rgb(0xf0, 0xb0, 0x30)), 4.0, 3.0));
        }

        // Large items (horizon, sidebars) under the small ones, so those can still be grabbed.
        let shown = all.iter().filter(|i| i.on && drawable(&i.id, &get));
        let mut shown: Vec<_> = shown.map(|i| (i, sample(&i.id, &get))).collect();
        shown.sort_by_key(|(_, s)| -(s.size().0 * s.size().1));

        let (pressed, pointer) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.interact_pos()));
        let mut picked = None;
        for (i, s) in &shown {
            let (w, h) = s.size();
            let (x, y) = (i.x + s.dx, i.y + s.dy);
            let at = stage.min + vec2(x as f32 * cell.x, y as f32 * cell.y);
            let rect = Rect::from_min_size(at, vec2(w as f32 * cell.x, h as f32 * cell.y));
            let hit = ui.interact(rect.intersect(stage), r.id.with(&i.id), Sense::click_and_drag());
            // Pressed; or pressed and let go within one slow frame, which is only a click.
            if hit.clicked() || (hit.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed())) {
                picked = Some(*i);
            }
            // A click on an item is one beside the stage to egui, which takes the focus away.
            if hit.clicked() {
                r.request_focus();
            }
            let outside = grid.is_off(i) || x < 0 || y < 0 || x + w > grid.cols || y + h > grid.rows;
            let color = if outside { Color32::WHITE.gamma_multiply(0.55) } else { Color32::WHITE };
            for (row, text) in s.lines.iter().enumerate() {
                // Each character in its own cell, whatever the font's widths.
                for (n, c) in text.chars().enumerate().filter(|(_, c)| *c != ' ') {
                    let middle = at + vec2((n as f32 + 0.5) * cell.x, (row as f32 + 0.5) * cell.y);
                    paint.text(middle, Align2::CENTER_CENTER, c, FontId::monospace(cell.x * 1.5), color);
                }
            }
            if self.selected.as_ref() == Some(&i.id) {
                paint.rect_stroke(rect, 0.0, Stroke::new(2.0, Color32::from_rgb(0x8c, 0xc6, 0x3f)), StrokeKind::Outside);
            } else if over.contains_key(&i.id) {
                let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
                paint.extend(egui::Shape::dashed_line(&corners, Stroke::new(1.0, t.warn), 4.0, 3.0));
            } else if hit.hovered() {
                paint.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_white_alpha(0x80)), StrokeKind::Outside);
            }
            hit.on_hover_text(&i.id);
        }

        let keys = matches!(self.moving.as_ref().map(|m| &m.how), Some(How::Keys));
        let focused = r.has_focus();
        // Something else was clicked or tabbed to: what the keys did stands.
        if keys && (picked.is_some() || !focused) {
            self.drop_it(cx);
        }
        if let Some(i) = picked {
            r.request_focus();
            self.selected = Some(i.id.clone());
            if let Some(from) = pointer.filter(|_| pressed && cx.p.editable()) {
                self.moving = Some(Move {
                    screen: self.screen,
                    id: i.id.clone(),
                    x: i.x,
                    y: i.y,
                    list: cx.p.list.generation,
                    how: How::Drag {
                        from,
                        x: i.x,
                        y: i.y,
                        moved: false,
                    },
                });
            }
        } else if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) {
            r.request_focus();
            self.selected = None;
        }
        self.drag(ui, cx, grid, cell);
        if focused {
            paint.rect_stroke(stage, 0.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            let filter = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            };
            let arrow = ui.input(|i| ARROWS.iter().any(|a| i.key_pressed(a.0)));
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(r.id, filter);
                // The filter only counts from the next frame: an arrow pressed right after the click
                // would take the focus to a widget beside.
                if arrow {
                    m.move_focus(egui::FocusDirection::None);
                }
            });
            self.keys(ui, cx, grid, all);
        }
    }

    fn drag(&mut self, ui: &Ui, cx: &Cx<'_>, grid: Grid, cell: egui::Vec2) {
        let Some(m) = &mut self.moving else { return };
        let How::Drag { from, x, y, moved } = &mut m.how else { return };
        let (down, at) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
        if let Some(at) = at {
            let by = (at - *from) / cell;
            let to = grid.clamp(*x + by.x.round() as i32, *y + by.y.round() as i32);
            // One already outside the screen stays there until it is really moved.
            if *moved || by.round() != egui::Vec2::ZERO {
                *moved = true;
                (m.x, m.y) = to;
            }
        }
        if !down {
            if *moved {
                self.drop_it(cx);
            } else {
                self.moving = None;
            }
        }
    }

    fn keys(&mut self, ui: &Ui, cx: &Cx<'_>, grid: Grid, all: &[Item]) {
        let events = ui.input(|i| i.events.clone());
        for e in events {
            let egui::Event::Key { key, pressed, modifiers, .. } = e else { continue };
            let dragging = matches!(self.moving.as_ref().map(|m| &m.how), Some(How::Drag { .. }));
            if key == Key::Escape && pressed {
                match self.moving.as_ref().map(|m| &m.how) {
                    Some(How::Drag { .. } | How::Keys) => self.moving = None,
                    _ => self.selected = None,
                }
                continue;
            }
            let Some((_, dx, dy)) = ARROWS.into_iter().find(|a| a.0 == key) else {
                continue;
            };
            if !pressed {
                if matches!(self.moving.as_ref().map(|m| &m.how), Some(How::Keys)) {
                    self.drop_it(cx);
                }
                continue;
            }
            let item = all.iter().find(|i| i.on && self.selected.as_ref() == Some(&i.id));
            let Some(i) = item.filter(|_| cx.p.editable() && !dragging) else { continue };
            // On from where it is now, also when that isn't written yet.
            let mine = self.moving.as_ref().filter(|m| m.id == i.id && m.screen == self.screen);
            let (x, y, list) = mine.map_or((i.x, i.y, cx.p.list.generation), |m| (m.x, m.y, m.list));
            let step = if modifiers.shift { 5 } else { 1 };
            let (x, y) = grid.clamp(x + dx * step, y + dy * step);
            self.moving = Some(Move {
                screen: self.screen,
                id: i.id.clone(),
                x,
                y,
                list,
                how: How::Keys,
            });
        }
    }

    /// Write where the item was let go, once; it stays there on the preview meanwhile.
    fn drop_it(&mut self, cx: &Cx<'_>) {
        let Some(m) = &mut self.moving else { return };
        let list = m.list;
        if !cx.p.editable() || cx.p.list.generation != list {
            self.moving = None;
            cx.params.problem(ANOTHER.tr());
            return;
        }
        let writes = [("X", m.x), ("Y", m.y)].map(|(f, v)| (param(m.screen, &m.id, f), f64::from(v)));
        let mine = self.writer.newest.fetch_add(1, Relaxed) + 1;
        let differs: Vec<_> = writes.iter().filter(|(n, v)| cx.p.value(n) != Some(*v)).collect();
        // Back where it was, and nothing older on its way.
        if differs.is_empty() && self.writer.turn.try_lock().is_ok() {
            self.moving = None;
            return;
        }
        let running = Arc::new(());
        m.how = How::Written(Arc::downgrade(&running));
        let said: Vec<_> = differs.iter().map(|(n, v)| tr!("{name} to {value}", name = n, value = v)).collect();
        let writer = self.writer.clone();
        let work = move |params: &Params| {
            let _running = running;
            let _turn = writer.turn.lock().unwrap_or_else(PoisonError::into_inner);
            for w in writes {
                // Moved again meanwhile: that drop writes both.
                if writer.newest.load(Relaxed) != mine || write_all(params, &[w], list, false, |_| {}) > 0 {
                    break;
                }
            }
        };
        if cx.p.armed() && !said.is_empty() {
            cx.params.ask(tr!("Write Params"), super::armed_question(said), move |p| p.away("osd", work));
        } else {
            cx.params.away("osd", work);
        }
    }

    /// Every item: shown or not, where, and what keeps it from being seen.
    fn list(&mut self, ui: &mut Ui, cx: &Cx<'_>, grid: Grid, all: &[Item], over: &BTreeMap<String, Vec<String>>) {
        let t = theme::of(ui.ctx());
        let get = |n: &str| cx.p.value(n);
        let find = TextEdit::singleline(&mut self.filter).hint_text(tr!("Find an item…")).margin(vec2(6.0, 4.0));
        ui.add(find.desired_width(f32::INFINITY));
        ui.add_space(2.0);
        let problem = |i: &Item| {
            if !i.on {
                None
            } else if !drawable(&i.id, &get) {
                Some(tr!("Not drawn: only an MSP OSD shows it (not DisplayPort)").to_string())
            } else if grid.is_off(i) {
                Some(tr!("Outside the screen: not drawn").into())
            } else if let Some(note) = telemetry_note(&i.id, &get) {
                Some(note.into())
            } else {
                over.get(&i.id).map(|o| tr!("Overlaps {others}", others = o.join(", ")))
            }
        };
        let q = self.filter.trim().to_lowercase();
        let about = |i: &Item| cx.p.meta(&param(self.screen, &i.id, "EN")).map_or("", |m| m.description.as_str());
        let listed = all.iter().filter(|i| i.id.to_lowercase().contains(&q) || about(i).to_lowercase().contains(&q));
        let listed: Vec<_> = listed.collect();
        let mut selected = None;
        let frame = egui::Frame::new().stroke(Stroke::new(1.0, t.border));
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width() - ui.spacing().scroll.allocated_width();
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            ui.painter().rect_filled(head, 0.0, t.bg_raised);
            for (cell, name) in columns(head)
                .into_iter()
                .zip([tr!("Show"), tr!("OSD item column: the item's name" => "Item"), "X", "Y"])
            {
                let at = cell.left_center();
                ui.painter().text(at, Align2::LEFT_CENTER, name, theme::bold(12.0), t.text);
            }
            ScrollArea::vertical()
                .id_salt("osd items")
                .max_height(496.0)
                .min_scrolled_height(496.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for i in &listed {
                        let on = self.selected.as_ref() == Some(&i.id);
                        if row(ui, &t, cx, self.screen, i, on, width, problem(i), about(i)) {
                            selected = Some(i.id.clone());
                        }
                    }
                });
        });
        self.selected = selected.or(self.selected.take());
    }

    /// Copy a screen's whole layout to another, or reset it.
    fn layout_tools(&mut self, ui: &mut Ui, cx: &Cx<'_>, screens: &[u8], names: &[&str]) {
        let p = cx.p;
        let get = |n: &str| p.value(n);
        let (screen, busy, armed) = (self.screen, self.layout.is_some(), p.armed());
        if let Some(l) = &self.layout {
            ui.weak(format!("{} / {}", l.done.load(Relaxed), l.total));
        }
        let there = |n: &&u8| **n != screen && !items(**n, names.iter().copied(), &get).is_empty();
        let targets: Vec<u8> = screens.iter().filter(there).copied().collect();
        let to = targets.iter().find(|n| **n == self.copy_to).or(targets.first()).copied();
        let base = if armed {
            Some(tr!("Disarm first: this writes many parameters"))
        } else {
            (!p.editable() || busy).then_some("")
        };
        if let Some(to) = to {
            super::kit::wrap(ui, 260.0);
            ui.label(tr!("Copy layout to"));
            ui.add_enabled_ui(!busy, |ui| {
                let list = ComboBox::from_id_salt("copy to").width(80.0).selected_text(tr!("Screen {n}", n = to));
                list.show_ui(ui, |ui| {
                    for n in &targets {
                        ui.selectable_value(&mut self.copy_to, *n, tr!("Screen {n}", n));
                    }
                });
            });
            let hint = tr!("Give screen {to} the same items at the same positions", to);
            // The question is about these two screens of this vehicle.
            let id = (p.list.generation, screen, to);
            if ask_as(
                ui,
                "osdCopy",
                id,
                tr!("Copy"),
                tr!("Overwrite?"),
                Look::Plain,
                base.map(|b| if b.is_empty() { hint.as_str() } else { b }),
                &hint,
            ) {
                self.write_layout(ui, cx, copy_writes(screen, to, names, &get), move |done, of| {
                    if done == of {
                        Ok(tr!("Screen {from} copied to screen {to}", from = screen, to))
                    } else {
                        Err(tr!("Copying to screen {to} stopped: {done} of {total} settings written", to, done, total = of))
                    }
                });
            }
        }
        let default = |n: &str| p.param(n).and_then(|x| x.default);
        let writes = reset_writes(screen, names, &get, &default);
        let hint = tr!(
            "Show screen {screen}'s default items at their default positions; its other settings stay",
            screen
        );
        let why = if !p.list.has_defaults {
            Some(tr!("Defaults are only known when read over MAVFTP (ArduPilot)"))
        } else if armed {
            base
        } else if writes.is_empty() {
            Some(tr!("This screen already has its default layout"))
        } else {
            base.map(|_| hint.as_str())
        };
        let id = (p.list.generation, screen);
        if ask_as(ui, "osdReset", id, tr!("Reset to defaults"), tr!("Overwrite?"), Look::Plain, why, &hint) {
            self.write_layout(ui, cx, writes, move |done, of| {
                if done == of {
                    Ok(tr!("Screen {screen} reset to its default layout", screen))
                } else {
                    Err(tr!(
                        "Resetting screen {screen} stopped: {done} of {total} settings written",
                        screen,
                        done,
                        total = of
                    ))
                }
            });
        }
    }

    /// Write a layout, one parameter after another; stops at the first one not written, and when
    /// the vehicle is armed meanwhile.
    fn write_layout(&mut self, ui: &Ui, cx: &Cx<'_>, writes: Vec<(String, f64)>, say: impl FnOnce(usize, usize) -> Result<String, String> + Send + 'static) {
        if self.layout.is_some() {
            return;
        }
        let (running, done) = (Arc::new(()), Arc::new(AtomicUsize::new(0)));
        let (total, list, ctx) = (writes.len(), cx.p.list.generation, ui.ctx().clone());
        self.layout = Some(LayoutWrite {
            done: done.clone(),
            total,
            running: Arc::downgrade(&running),
        });
        cx.params.away("osd", move |params| {
            let _running = running;
            for w in writes {
                if params.view().armed() || write_all(params, &[w], list, false, |_| {}) > 0 {
                    break;
                }
                done.fetch_add(1, Relaxed);
                ctx.request_repaint();
            }
            match say(done.load(Relaxed), total) {
                Ok(text) => toast::info(&ctx, text),
                Err(text) => toast::warn(&ctx, text),
            }
        });
    }
}

/// Those the vehicle has, in as many columns as fit; bits across all of them.
fn fields(ui: &mut Ui, cx: &Cx<'_>, all: &[(String, &str)]) {
    let there = |f: &&(String, &str)| cx.p.param(&f.0).is_some();
    let is_bits = |f: &&(String, &str)| f.0 == "OSD_OPTIONS" && kit::is_bitmask(cx.p, &f.0);
    let (bits, plain): (Vec<_>, Vec<_>) = all.iter().filter(there).partition(is_bits);
    kit::columns(ui, 340.0, plain.len(), |ui, i| {
        let Some((name, label)) = plain.get(i) else { return };
        Field::new(name).label(label).label_width(LABEL).ui(ui, cx.params, cx.p);
    });
    for (name, label) in bits {
        Field::new(name).label(label).bits().ui(ui, cx.params, cx.p);
    }
}

/// "Screen 2 (off)".
fn tab(ui: &mut Ui, n: u8, active: bool, on: bool) -> bool {
    let t = theme::of(ui.ctx());
    let mut text = egui::text::LayoutJob::default();
    let part = |font, color| egui::TextFormat::simple(font, color);
    text.append(&tr!("Screen {n}", n), 0.0, part(theme::bold(t.font_size), t.text));
    if !on {
        text.append(
            &format!(" ({})", tr!("OSD screen" => "off")),
            0.0,
            part(FontId::proportional(t.font_size), t.text_muted),
        );
    }
    let (fill, line) = if active { (t.bg_raised, t.accent) } else { (Color32::TRANSPARENT, t.border) };
    let b = egui::Button::new(text).fill(fill).stroke(Stroke::new(1.0, line));
    ui.add(b.min_size(vec2(0.0, 26.0))).clicked()
}

/// Show, Item, X, Y, what it is.
fn columns(row: Rect) -> [Rect; 5] {
    let mut x = row.left();
    let left = (row.width() - 44.0 - 90.0 - 64.0 - 64.0).max(60.0);
    [44.0, 90.0, 64.0, 64.0, left].map(|w| {
        let cell = Rect::from_min_size(pos2(x, row.top()), vec2(w, row.height()));
        x += w;
        cell.shrink2(vec2(6.0, 0.0))
    })
}

/// One item's settings. True: it was clicked.
#[expect(clippy::too_many_arguments)]
fn row(ui: &mut Ui, t: &Theme, cx: &Cx<'_>, screen: u8, i: &Item, on: bool, width: f32, problem: Option<String>, about: &str) -> bool {
    let probe = columns(Rect::from_min_size(ui.cursor().min, vec2(width, 0.0)));
    let color = if problem.is_some() { t.danger_text } else { t.text_muted };
    let text = problem.as_deref().unwrap_or(about);
    let text = ui.painter().layout(text.to_owned(), FontId::proportional(11.0), color, probe[4].width());
    let (r, _) = ui.allocate_exact_size(vec2(width, (text.size().y + 4.0).max(27.0)), Sense::hover());
    if !ui.is_rect_visible(r) {
        return false;
    }
    if on {
        ui.painter().rect_filled(r, 0.0, t.accent.gamma_multiply(0.14));
    }
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.row_line));
    let cells = columns(r);
    let inside = |ui: &mut Ui, cell: Rect, tag: &str, draw: &mut dyn FnMut(&mut Ui)| {
        let b = UiBuilder::new().id_salt((&i.id, tag)).max_rect(cell);
        // Takes no room of its own: the next row would start below it, not below this one's text.
        draw(&mut ui.new_child(b.layout(Layout::left_to_right(Align::Center))));
    };
    let shown = param(screen, &i.id, "EN");
    inside(ui, cells[0], "EN", &mut |ui| {
        if cx.p.being_written(&shown).is_some() {
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, t.warn);
        }
        param_check(ui, cx, &shown, &shown);
    });
    let name = ui.painter().with_clip_rect(cells[1].intersect(ui.clip_rect()));
    name.text(cells[1].left_center(), Align2::LEFT_CENTER, &i.id, FontId::monospace(12.0), t.text);
    if !about.is_empty() {
        ui.interact(cells[1], ui.scope_id().with((&i.id, "about")), Sense::hover()).on_hover_text(about);
    }
    for (cell, field) in [(cells[2], "X"), (cells[3], "Y")] {
        inside(ui, cell, field, &mut |ui| {
            let name = param(screen, &i.id, field);
            Field::new(&name).number().unit("").width(52.0).ui(ui, cx.params, cx.p);
        });
    }
    let at = pos2(cells[4].left(), r.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, color);
    ui.rect_contains_pointer(r) && ui.input(|i| i.pointer.primary_pressed())
}

#[cfg(test)]
mod tests {
    use egui::{Event, Modifiers, PointerButton, Pos2};

    use super::super::Page;
    use super::super::bench::Bench;
    use super::*;

    const LIST: &str = "OSD_TYPE 1\nOSD_UNITS 0\nOSD1_ENABLE 1\nOSD1_CHAN_MIN 900\nOSD1_ALTITUDE_EN 1\nOSD1_ALTITUDE_X 20\nOSD1_ALTITUDE_Y 8\n\
        OSD1_SATS_EN 0\nOSD1_SATS_X 1\nOSD1_SATS_Y 3\nOSD2_ENABLE 1\nOSD2_ALTITUDE_EN 0\nOSD2_ALTITUDE_X 5\nOSD2_ALTITUDE_Y 8\nOSD3_ENABLE 0";
    const CELL: f32 = STAGE / 30.0;

    fn bench(params: &str) -> Bench {
        let mut b = Bench::new(false, params);
        b.open(Page::Osd);
        b
    }

    fn at(b: &Bench, x: &str) -> Option<f32> {
        b.world(|w| w.param(x))
    }

    fn writes(b: &Bench) -> Vec<(String, f32)> {
        b.world(|w| w.sets.clone())
    }

    /// The middle of the altitude's "m".
    fn item(b: &Bench) -> Pos2 {
        b.place("m").center()
    }

    fn press(b: &mut Bench, at: Pos2, pressed: bool) {
        b.frame(vec![
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn a_dragged_item_is_written_once_when_let_go() {
        let mut b = bench(LIST);
        let from = item(&b);
        b.frame(vec![Event::PointerMoved(from)]);
        press(&mut b, from, true);
        b.frame(vec![Event::PointerMoved(from - vec2(3.0 * CELL, 0.0))]);
        let to = from + vec2(-5.0 * CELL, 2.0 * CELL * CHAR_RATIO);
        b.frame(vec![Event::PointerMoved(to)]);
        b.wait(100);
        assert!(b.shows(": column 15, row 10") && writes(&b).is_empty());
        press(&mut b, to, false);
        b.until(|b| writes(b).len() == 2 && b.setup.osd.moving.is_none());
        assert_eq!(writes(&b), [("OSD1_ALTITUDE_X".into(), 15.0), ("OSD1_ALTITUDE_Y".into(), 10.0)]);
    }

    #[test]
    fn a_drag_is_not_written_to_a_list_read_meanwhile() {
        let mut b = bench(LIST);
        let from = item(&b);
        b.frame(vec![Event::PointerMoved(from)]);
        press(&mut b, from, true);
        let to = from - vec2(3.0 * CELL, 0.0);
        b.frame(vec![Event::PointerMoved(to)]);
        let old = b.params.view().list.generation;
        b.params.ask_refresh_autopilot();
        b.until(|b| b.params.view().list.generation != old && b.params.view().editable());
        press(&mut b, to, false);
        b.wait(200);
        assert!(b.said(ANOTHER.tr()) && writes(&b).is_empty());
    }

    #[test]
    fn arrow_keys_write_when_let_go_and_escape_takes_it_back() {
        let mut b = bench(LIST);
        let from = item(&b);
        b.frame(vec![Event::PointerMoved(from)]);
        press(&mut b, from, true);
        press(&mut b, from, false);
        b.frame(Vec::new());
        b.frame(vec![key(Key::ArrowRight, true)]);
        b.frame(Vec::new());
        assert!(b.shows(": column 21, row 8"));
        b.frame(vec![key(Key::Escape, true), key(Key::ArrowRight, false)]);
        b.frame(Vec::new());
        assert!(b.shows(": column 20, row 8"));
        for _ in 0..30 {
            b.frame(vec![key(Key::ArrowRight, true)]);
        }
        b.wait(100);
        assert!(writes(&b).is_empty());
        b.frame(vec![key(Key::ArrowRight, false)]);
        b.until(|b| b.setup.osd.moving.is_none());
        assert_eq!(writes(&b), [("OSD1_ALTITUDE_X".into(), 29.0)], "stops at the edge");
    }

    #[test]
    fn an_arrow_right_after_the_click_moves_the_item_not_the_focus() {
        let mut b = bench(LIST);
        let from = item(&b);
        let button = |pressed| Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        b.frame(vec![Event::PointerMoved(from)]);
        // A slow frame: the whole click in one, the keys in the next ones.
        b.frame(vec![button(true), button(false)]);
        b.frame(vec![key(Key::ArrowRight, true), key(Key::ArrowRight, false)]);
        b.frame(vec![key(Key::ArrowRight, true), key(Key::ArrowRight, false)]);
        b.until(|b| b.setup.osd.moving.is_none() && !writes(b).is_empty());
        assert_eq!(at(&b, "OSD1_ALTITUDE_X"), Some(22.0));
    }

    #[test]
    fn keys_let_go_with_the_page_closed_are_written() {
        let mut b = bench(LIST);
        let from = item(&b);
        b.frame(vec![Event::PointerMoved(from)]);
        press(&mut b, from, true);
        press(&mut b, from, false);
        b.frame(Vec::new());
        b.frame(vec![key(Key::ArrowLeft, true)]);
        b.close();
        b.until(|b| writes(b) == [("OSD1_ALTITUDE_X".into(), 19.0)]);
    }

    #[test]
    fn copies_a_layout_after_asking() {
        let mut b = bench(LIST);
        b.click("Copy");
        b.wait(100);
        assert!(writes(&b).is_empty());
        b.click("Overwrite?");
        b.until(|b| b.said("Screen 1 copied to screen 2"));
        assert_eq!(writes(&b), [("OSD2_ALTITUDE_X".into(), 20.0), ("OSD2_ALTITUDE_EN".into(), 1.0)]);
        // Screen 3 is off: it has no items to copy onto.
        b.click("Screen 3 (off)");
        assert!(b.shows("This screen is off") && !b.shows("Copy layout to"));
    }

    #[test]
    fn a_copy_stops_when_the_vehicle_is_armed_and_is_not_offered_then() {
        let mut b = bench(LIST);
        b.world(|w| w.armed = true);
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        b.click("Copy");
        b.click("Copy");
        b.wait(100);
        assert!(!b.shows("Overwrite?") && writes(&b).is_empty());
        assert_eq!(at(&b, "OSD2_ALTITUDE_X"), Some(5.0));
    }

    #[test]
    fn says_what_is_not_seen() {
        let stacked = "\nOSD1_RSSI_EN 1\nOSD1_RSSI_X 1\nOSD1_RSSI_Y 1\nOSD1_ARMING_EN 1\nOSD1_ARMING_X 1\nOSD1_ARMING_Y 1";
        let b = bench(&format!("{LIST}{stacked}"));
        assert!(b.shows("Not drawn: only an MSP OSD shows it") && !b.shows("Overlaps"));
        let b = bench(&format!("{LIST}{stacked}").replace("OSD_TYPE 1", "OSD_TYPE 3"));
        assert!(b.shows("Overlaps RSSI") && b.shows("Overlaps ARMING"));
    }

    #[test]
    fn off_or_not_there() {
        assert!(bench("OSD_TYPE 0").shows("The OSD is off"));
        assert!(bench("OSD_TYPE 1").shows("aren't in the parameter list yet"));
        assert!(bench("SYSID_THISMAV 1").shows("No OSD parameters"));
    }
}
