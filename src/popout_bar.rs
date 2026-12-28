//! The title bar and the edges of MCS's windows, in place of the system's: what the window shows,
//! minimize, maximize and close; in a panel's window also 📌 and ⇲, in the main one the menus.

use eframe::egui::{
    self, Button, Color32, CursorIcon, PointerButton, Pos2, Rect, ResizeDirection, Response, Sense, Stroke, Ui, ViewportCommand, WidgetInfo, pos2, vec2,
};
use mcs_ui::tr;

use crate::platform::DESKTOP;
use crate::theme;
use crate::tiling::Act;

pub const HEIGHT: f32 = 32.0;
/// Of minimize, maximize and close.
const WIDE: f32 = 46.0;
/// How far inside its edge a window is resized by it, and along the edge from a corner.
const EDGE: f32 = 5.0;
const CORNER: f32 = 12.0;

pub struct Bar<'a> {
    pub title: &'a str,
    pub on_top: bool,
    /// ⇲ is here: not when each group has its own, nor while the layout is locked.
    pub returns: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Bar<'_> {
    /// The bar itself, for a menu, and ⇲.
    pub fn ui(self, ui: &mut Ui, rect: Rect, acts: &mut Vec<Act>) -> (Response, Option<Response>) {
        let t = theme::of(ui.ctx());
        ui.painter().rect_filled(rect, 0.0, t.bg);
        let bar = moves(ui, rect);
        let mut right = rect.right();
        if controls(ui, rect, &mut right, tr!("Close (returns the panels to MCS)")) {
            acts.push(Act::Return);
        }
        let mut place = |wide: f32| {
            right -= wide;
            Rect::from_min_size(pos2(right, rect.top()), vec2(wide, HEIGHT))
        };
        place(4.0);
        let flat = |s: &str| Button::new(s.to_string()).frame_when_inactive(false);
        let back = self.returns.then(|| {
            let b = flat("⇲").sense(Sense::click_and_drag());
            ui.put(place(28.0).shrink2(vec2(2.0, 5.0)), b)
        });
        let (pin, hint) = if self.on_top {
            (
                flat("📌").fill(t.accent_dim).frame_when_inactive(true),
                tr!("Kept on top of MCS: click to let it go behind"),
            )
        } else {
            (flat("📌"), tr!("Keep this window on top of MCS (the newest window kept on top is the top one)"))
        };
        if ui.put(place(28.0).shrink2(vec2(2.0, 5.0)), pin).on_hover_text(hint).clicked() {
            acts.push(Act::Pin);
        }

        let from = icon(ui, rect);
        title(ui, Rect::from_min_max(pos2(from, rect.top()), pos2(right - 4.0, rect.bottom())), self.title);
        (bar, back)
    }
}

/// The main window's: `menus` draws them in the place given, and returns where they end. True: close.
pub fn main(ui: &mut Ui, rect: Rect, text: &str, menus: impl FnOnce(&mut Ui, Rect) -> f32) -> bool {
    let t = theme::of(ui.ctx());
    ui.painter().rect_filled(rect, 0.0, t.bg);
    let (mut right, mut close) = (rect.right(), false);
    if DESKTOP {
        moves(ui, rect);
        close = controls(ui, rect, &mut right, tr!("Close"));
    }
    let from = icon(ui, rect);
    let end = menus(ui, Rect::from_min_max(pos2(from, rect.top()), pos2(right, rect.bottom())));
    title(ui, Rect::from_min_max(pos2(end + 12.0, rect.top()), pos2(right - 4.0, rect.bottom())), text);
    close
}

/// Where the X of a window with these bounds is.
pub fn close_button(window: Rect) -> Rect {
    Rect::from_min_max(pos2(window.right() - WIDE, window.top()), pos2(window.right(), window.top() + HEIGHT))
}

/// Dragging the bar moves the window, a double click maximizes it.
fn moves(ui: &mut Ui, rect: Rect) -> Response {
    let bar = ui.interact(rect, ui.scope_id().with("title bar"), Sense::click_and_drag());
    if bar.double_clicked() {
        command(ui, ViewportCommand::Maximized(!is_maximized(ui)));
    } else if bar.drag_started_by(PointerButton::Primary) {
        command(ui, ViewportCommand::StartDrag);
    }
    bar
}

/// Minimize, maximize and close, from the right. True: close.
fn controls(ui: &mut Ui, rect: Rect, right: &mut f32, close: &str) -> bool {
    let mut place = || {
        *right -= WIDE;
        Rect::from_min_size(pos2(*right, rect.top()), vec2(WIDE, HEIGHT))
    };
    let maximized = is_maximized(ui);
    let size = if maximized { Control::Restore } else { Control::Maximize };
    let closed = control(ui, place(), Control::Close, close);
    if control(ui, place(), size, if maximized { tr!("Restore") } else { tr!("Maximize") }) {
        command(ui, ViewportCommand::Maximized(!maximized));
    }
    if control(ui, place(), Control::Minimize, tr!("Minimize")) {
        command(ui, ViewportCommand::Minimized(true));
    }
    closed
}

/// MCS's, and where what follows it begins.
fn icon(ui: &Ui, rect: Rect) -> f32 {
    let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    if let Some(texture) = app_icon(ui.ctx()) {
        egui::Image::new((texture.id(), icon.size())).paint_at(ui, icon);
    }
    icon.right() + 8.0
}

fn title(ui: &mut Ui, at: Rect, text: &str) {
    if at.width() > 0.0 {
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at).layout(layout), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(text).size(12.0)).truncate().selectable(false));
        });
    }
}

fn is_maximized(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// To this window; in a picture all windows are drawn in the main one, which isn't meant.
fn command(ui: &Ui, c: ViewportCommand) {
    if ui.ctx().viewport_id() != egui::ViewportId::ROOT || !ui.ctx().embed_viewports() {
        ui.ctx().send_viewport_cmd(c);
    }
}

fn control(ui: &mut Ui, rect: Rect, what: Control, hint: &str) -> bool {
    let t = theme::of(ui.ctx());
    let name = match what {
        Control::Minimize => tr!("Minimize"),
        Control::Maximize => tr!("Maximize"),
        Control::Restore => tr!("Restore"),
        Control::Close => tr!("Close"),
    };
    let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    let (mut fill, mut line) = (Color32::TRANSPARENT, t.text);
    if r.hovered() {
        (fill, line) = if what == Control::Close {
            (t.danger, Color32::WHITE)
        } else {
            (t.bg_raised, t.text)
        };
    }
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    let stroke = Stroke::new(1.0, line);
    let square = |at: Pos2, size: f32| Rect::from_center_size(at, vec2(size, size));
    let r10 = square(rect.center(), 10.0);
    match what {
        Control::Minimize => _ = p.hline(r10.x_range(), rect.center().y, stroke),
        Control::Maximize => _ = p.rect_stroke(r10, 0.0, stroke, egui::StrokeKind::Inside),
        Control::Restore => {
            let back = square(rect.center() + vec2(1.5, -1.5), 8.0);
            p.line(vec![back.left_top(), back.right_top(), back.right_bottom()], stroke);
            p.rect_stroke(square(rect.center() + vec2(-1.0, 1.0), 8.0), 0.0, stroke, egui::StrokeKind::Inside);
        }
        Control::Close => {
            p.line_segment([r10.left_top(), r10.right_bottom()], stroke);
            p.line_segment([r10.right_top(), r10.left_bottom()], stroke);
        }
    }
    r.on_hover_text(hint).clicked()
}

/// MCS's, kept while MCS runs.
fn app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("window icon");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let png = image::load_from_memory(include_bytes!("../packaging/icons/32x32.png")).ok()?.into_rgba8();
    let size = [png.width() as usize, png.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, png.as_raw());
    let t = ctx.load_texture("window icon", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// The window's edges, which resize it: after all else in it, to be above it.
pub fn edges(ui: &mut Ui, rect: Rect) {
    if is_maximized(ui) {
        return;
    }
    for (i, (at, to)) in grips(rect).into_iter().enumerate() {
        let r = ui.interact(at, ui.scope_id().with(("edge", i)), Sense::drag());
        if r.hovered() || r.dragged() {
            ui.set_cursor_icon(cursor(to));
        }
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            command(ui, ViewportCommand::BeginResize(to));
        }
    }
    // Windows 11 draws a frame of its own.
    if !cfg!(windows) {
        let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
        ui.painter().rect_stroke(rect, 0.0, line, egui::StrokeKind::Inside);
    }
}

/// The corners last: they are on top of the sides.
fn grips(r: Rect) -> [(Rect, ResizeDirection); 8] {
    use ResizeDirection::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    let corner = |at: Pos2, to| {
        let inside = Rect::from_center_size(at, vec2(CORNER, CORNER) * 2.0).intersect(r);
        (inside, to)
    };
    [
        (r.with_max_y(r.top() + EDGE), North),
        (r.with_min_y(r.bottom() - EDGE), South),
        (r.with_max_x(r.left() + EDGE), West),
        (r.with_min_x(r.right() - EDGE), East),
        corner(r.left_top(), NorthWest),
        // Close is there: only its very corner.
        (Rect::from_min_max(pos2(r.right() - EDGE, r.top()), pos2(r.right(), r.top() + EDGE)), NorthEast),
        corner(r.left_bottom(), SouthWest),
        corner(r.right_bottom(), SouthEast),
    ]
}

fn cursor(to: ResizeDirection) -> CursorIcon {
    use ResizeDirection::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    match to {
        North | South => CursorIcon::ResizeVertical,
        East | West => CursorIcon::ResizeHorizontal,
        NorthWest | SouthEast => CursorIcon::ResizeNwSe,
        NorthEast | SouthWest => CursorIcon::ResizeNeSw,
    }
}
