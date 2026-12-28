//! The right-click menu of a text field: Cut, Copy, Paste, Select all (src/shell/editMenu.ts), in
//! every window. egui has none, so it is added to any field that opens no menu of its own.
//!
//! The field must not notice the menu: clicking a menu of egui's takes the focus from the field,
//! which ends an edit half typed. So the menu takes its clicks and keys before egui sees them.

use eframe::egui::text::CCursorRange;
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, Align2, Area, Context, Event, FontId, Id, Key, Modifiers, Order, PointerButton, Pos2, RawInput, Rect, Sense, Stroke, StrokeKind, ViewportCommand,
    ViewportId, vec2,
};
use mcs_ui::i18n::Msg;
use mcs_ui::msg;

use crate::platform::DESKTOP;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

const ITEMS: [(Item, Msg); 4] = [
    (Item::Cut, msg!("edit menu" => "Cut")),
    (Item::Copy, msg!("edit menu" => "Copy")),
    (Item::Paste, msg!("edit menu" => "Paste")),
    (Item::SelectAll, msg!("edit menu" => "Select all")),
];
const ROW: f32 = 24.0;
const PAD: f32 = 4.0;

#[derive(Debug, Clone)]
struct Menu {
    window: ViewportId,
    field: Id,
    at: Pos2,
    /// The field has something selected.
    selected: bool,
    active: Option<usize>,
    /// As last drawn.
    rect: Rect,
}

impl Menu {
    fn can(&self, i: usize) -> bool {
        matches!(ITEMS.get(i), Some((item, _)) if self.selected || matches!(item, Item::Paste | Item::SelectAll))
    }

    fn row(&self, i: usize) -> Rect {
        // The line above Select all.
        let line = if ITEMS.get(i).is_some_and(|x| x.0 == Item::SelectAll) {
            2.0 * PAD
        } else {
            0.0
        };
        let top = self.rect.top() + PAD + i as f32 * ROW + line;
        Rect::from_min_size(egui::pos2(self.rect.left() + PAD, top), vec2(self.rect.width() - 2.0 * PAD, ROW))
    }

    fn row_at(&self, p: Pos2) -> Option<usize> {
        (0..ITEMS.len()).find(|i| self.can(*i) && self.row(*i).contains(p))
    }

    fn step(&mut self, by: isize) {
        let all: Vec<usize> = (0..ITEMS.len()).filter(|i| self.can(*i)).collect();
        let n = all.len() as isize;
        let now = self.active.and_then(|a| all.iter().position(|i| *i == a)).map(|i| i as isize);
        let next = now.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i + by).rem_euclid(n));
        self.active = all.get(next as usize).copied();
    }
}

fn open_id() -> Id {
    Id::unique("edit menu")
}

/// What was selected in the field with the focus when the right button went down: egui drops it.
fn before_id() -> Id {
    Id::unique("edit menu selection")
}

/// A popup was open then: the field may be in it.
fn popup_id() -> Id {
    Id::unique("edit menu popup")
}

fn focused_selection(ctx: &Context) -> Option<(Id, CCursorRange)> {
    let id = ctx.memory(egui::Memory::focused)?;
    Some((id, TextEditState::load(ctx, id)?.cursor.char_range()?))
}

/// Before a window sees its input: takes what is the open menu's.
pub fn feed(ctx: &Context, input: &mut RawInput) {
    let down = |e: &Event| {
        matches!(
            e,
            Event::PointerButton {
                button: PointerButton::Secondary,
                pressed: true,
                ..
            }
        )
    };
    if input.events.iter().any(down) {
        let now = focused_selection(ctx);
        let popup = egui::Popup::is_any_open(ctx);
        ctx.data_mut(|d| d.insert_temp(popup_id(), popup));
        ctx.data_mut(|d| match now {
            Some(s) => _ = d.insert_temp(before_id(), s),
            None => d.remove::<(Id, CCursorRange)>(before_id()),
        });
    }
    let Some(mut menu) = ctx.data(|d| d.get_temp::<Menu>(open_id())) else {
        return;
    };
    if menu.window != input.viewport_id {
        return;
    }
    let (mut open, mut picked) = (true, None);
    let mut rest = Vec::new();
    for e in std::mem::take(&mut input.events) {
        if !open {
            rest.push(e);
            continue;
        }
        match &e {
            Event::PointerButton { pos, button, pressed, .. } if menu.rect.contains(*pos) => {
                if *button == PointerButton::Primary && !pressed {
                    picked = menu.row_at(*pos);
                    open = picked.is_none();
                }
                continue;
            }
            Event::PointerMoved(p) if menu.rect.contains(*p) => menu.active = menu.row_at(*p),
            Event::PointerButton { pressed: true, .. } | Event::MouseWheel { .. } | Event::WindowFocused(false) => open = false,
            Event::Key { key, pressed: true, .. } => match key {
                Key::Escape => {
                    open = false;
                    continue;
                }
                Key::ArrowDown | Key::ArrowUp => {
                    menu.step(if *key == Key::ArrowDown { 1 } else { -1 });
                    continue;
                }
                Key::Enter if menu.active.is_some() => {
                    (picked, open) = (menu.active, false);
                    continue;
                }
                // Typing would change what the menu acts on.
                _ => open = false,
            },
            Event::Text(_) | Event::Cut | Event::Copy | Event::Paste(_) => open = false,
            _ => {}
        }
        rest.push(e);
    }
    input.events = rest;
    match picked.and_then(|i| ITEMS.get(i)).map(|x| x.0) {
        Some(Item::Cut) => input.events.push(Event::Cut),
        Some(Item::Copy) => input.events.push(Event::Copy),
        // The clipboard comes with the next frame.
        Some(Item::Paste) => ctx.send_viewport_cmd_to(menu.window, ViewportCommand::RequestPaste),
        Some(Item::SelectAll) => input.events.push(Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }),
        None => {}
    }
    ctx.data_mut(|d| {
        d.remove::<Menu>(open_id());
        if open {
            d.insert_temp(open_id(), menu);
        }
    });
    ctx.request_repaint_of(input.viewport_id);
}

/// At the end of a window's frame: opens the menu where a field was right-clicked, and draws it.
pub fn ui(ctx: &Context) {
    // A browser has its own.
    if !DESKTOP {
        return;
    }
    let window = ctx.viewport_id();
    let clicked = ctx.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten());
    if let Some(at) = clicked
        && let Some(field) = ctx.viewport(|v| v.interact_widgets.clicked)
        && let Some(mut state) = TextEditState::load(ctx, field)
        && ctx.memory(|m| m.has_focus(field))
        // The field opened a menu of its own.
        && (!egui::Popup::is_any_open(ctx) || ctx.data(|d| d.get_temp(popup_id())).unwrap_or(false))
    {
        let before = ctx.data(|d| d.get_temp::<(Id, CCursorRange)>(before_id()));
        if let Some((_, range)) = before.filter(|(id, r)| *id == field && !r.is_empty()) {
            state.cursor.set_char_range(Some(range));
            state.clone().store(ctx, field);
            ctx.request_repaint();
        }
        let menu = Menu {
            window,
            field,
            at,
            selected: state.cursor.char_range().is_some_and(|r| !r.is_empty()),
            active: None,
            rect: Rect::NOTHING,
        };
        ctx.data_mut(|d| d.insert_temp(open_id(), menu));
    }
    let Some(mut menu) = ctx.data(|d| d.get_temp::<Menu>(open_id())).filter(|m| m.window == window) else {
        return;
    };
    if !ctx.memory(|m| m.has_focus(menu.field)) {
        ctx.data_mut(|d| d.remove::<Menu>(open_id()));
        return;
    }
    let t = theme::of(ctx);
    let size = vec2(130.0, ITEMS.len() as f32 * ROW + 4.0 * PAD);
    let area = Area::new(open_id()).order(Order::Tooltip).fixed_pos(menu.at).constrain_to(ctx.content_rect());
    let r = area.show(ctx, |ui| ui.allocate_exact_size(size, Sense::hover()).0);
    menu.rect = r.inner;
    let p = ctx.layer_painter(r.response.layer_id);
    p.rect(menu.rect, 4.0, t.bg_panel, Stroke::new(1.0, t.border), StrokeKind::Inside);
    for (i, (item, name)) in ITEMS.iter().enumerate() {
        let row = menu.row(i);
        if *item == Item::SelectAll {
            p.hline(row.x_range(), row.top() - PAD, Stroke::new(1.0, t.border));
        }
        if menu.active == Some(i) {
            p.rect_filled(row, 3.0, t.button_hover());
        }
        let color = if menu.can(i) { t.text } else { t.text_muted.gamma_multiply(0.6) };
        p.text(
            row.left_center() + vec2(8.0, 0.0),
            Align2::LEFT_CENTER,
            name.tr(),
            FontId::proportional(t.font_size),
            color,
        );
    }
    ctx.data_mut(|d| d.insert_temp(open_id(), menu));
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Page {
        ctx: Context,
        text: String,
        field: Rect,
        commits: u32,
        commands: Vec<ViewportCommand>,
    }

    impl Page {
        fn new() -> Self {
            let ctx = Context::default();
            theme::apply(&ctx, theme::DEFAULT);
            let mut p = Self {
                ctx,
                text: "hello".into(),
                field: Rect::NOTHING,
                commits: 0,
                commands: Vec::new(),
            };
            p.frame(Vec::new());
            p
        }

        fn frame(&mut self, events: Vec<Event>) -> String {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            feed(&self.ctx, &mut input);
            let (text, field, commits) = (&mut self.text, &mut self.field, &mut self.commits);
            let mut out = self.ctx.run_ui(input, |ui| {
                let r = ui.text_edit_singleline(text);
                *commits += u32::from(r.lost_focus());
                *field = r.rect;
                super::ui(ui.ctx());
            });
            out.textures_delta.clear();
            for v in out.viewport_output.values_mut() {
                self.commands.append(&mut v.commands);
            }
            let copied = out.platform_output.commands.into_iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t),
                _ => None,
            });
            copied.unwrap_or_default()
        }

        fn click(&mut self, at: Pos2, button: PointerButton) -> String {
            let e = |pressed| Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![e(true)]);
            let copied = self.frame(vec![e(false)]);
            self.frame(Vec::new());
            copied
        }

        fn menu(&self) -> Option<Menu> {
            self.ctx.data(|d| d.get_temp(open_id()))
        }

        fn pick(&mut self, item: Item) -> String {
            let i = ITEMS.iter().position(|x| x.0 == item).unwrap();
            let at = self.menu().unwrap().row(i).center();
            self.click(at, PointerButton::Primary)
        }
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn selects_copies_cuts_and_pastes_without_ending_the_edit() {
        let mut p = Page::new();
        let at = p.field.left_center() + vec2(8.0, 0.0);
        p.click(at, PointerButton::Secondary);
        assert!(!p.menu().unwrap().selected, "opens on a field that hadn't the focus");
        assert_eq!(p.pick(Item::Cut), "", "nothing to cut");
        assert!(p.menu().is_some());
        p.pick(Item::SelectAll);
        assert!(p.menu().is_none());
        p.click(at, PointerButton::Secondary);
        assert!(p.menu().unwrap().selected, "what was selected stays so");
        assert_eq!(p.pick(Item::Copy), "hello");
        p.click(at, PointerButton::Secondary);
        assert_eq!(p.pick(Item::Cut), "hello");
        assert_eq!(p.text, "");
        p.click(at, PointerButton::Secondary);
        p.commands.clear();
        p.pick(Item::Paste);
        assert!(p.commands.contains(&ViewportCommand::RequestPaste));
        p.frame(vec![Event::Paste("41.5".into())]);
        assert_eq!((p.text.as_str(), p.commits), ("41.5", 0));
    }

    #[test]
    fn keys_pick_or_close_and_a_click_beside_closes() {
        let mut p = Page::new();
        let at = p.field.left_center() + vec2(8.0, 0.0);
        p.click(at, PointerButton::Secondary);
        p.frame(vec![key(Key::Escape)]);
        assert!(p.menu().is_none() && p.commits == 0, "only the menu closes");
        p.click(at, PointerButton::Secondary);
        // Paste, Select all: the others have nothing to act on.
        p.frame(vec![key(Key::ArrowDown), key(Key::ArrowDown), key(Key::Enter)]);
        p.click(at, PointerButton::Secondary);
        assert!(p.menu().unwrap().selected);
        p.click(egui::pos2(390.0, 290.0), PointerButton::Primary);
        assert!(p.menu().is_none());
        p.click(egui::pos2(390.0, 290.0), PointerButton::Secondary);
        assert!(p.menu().is_none(), "not a field");
    }
}
