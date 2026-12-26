//! How VEHICLE > DroneCAN looks (droneCan.css, vehicleFiles.css): its tables, status lines and
//! the few widgets of its own.

use egui::{self, Align, Color32, Layout, Margin, RichText, Sense, Stroke, TextStyle, Ui, WidgetText, vec2};
use egui_extras::{Column, TableBuilder, TableRow};

use super::kit::Look;
use mcs_ui::theme::{self, Theme};

pub const OK: Color32 = Color32::from_rgb(0x6f, 0xdc, 0x6f);
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
pub const WARN: Color32 = Color32::from_rgb(0xff, 0x8a, 0x80);
/// Text of the tables and lists.
pub const SMALL: f32 = 12.0;
pub const ROW: f32 = 26.0;

pub fn hover_fill(t: Theme) -> Color32 {
    if t.light {
        Color32::from_black_alpha(15)
    } else {
        Color32::from_white_alpha(13)
    }
}

/// The page's texts for this app's light theme: these three are made for a dark one.
pub fn tone(t: Theme, dark: Color32) -> Color32 {
    match dark {
        _ if !t.light => dark,
        OK => t.accent,
        _ => t.danger_text,
    }
}

fn width_of(ui: &Ui, text: &str, font: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x
}

/// A button as wide as `widest` would make it, so that it never changes size. Disabled ones keep
/// their hint, as the app's do.
pub fn sized(ui: &mut Ui, text: &str, widest: &str, look: Look, on: bool, hint: &str) -> bool {
    let size = ui.style().text_styles.get(&TextStyle::Button).map_or(theme::of(ui.ctx()).font_size, |f| f.size);
    let w = [text, widest].map(|s| width_of(ui, s, theme::bold(size)));
    let size = vec2(w[0].max(w[1]).ceil() + 2.0 * ui.spacing().button_padding.x + 2.0, ui.spacing().interact_size.y);
    let (fill, border) = look.colors(theme::of(ui.ctx()));
    let b = match look {
        Look::Plain => egui::Button::new(text),
        _ => theme::colored(text, fill, border),
    };
    ui.add_enabled_ui(on, |ui| ui.add_sized(size, b).on_hover_text(hint).on_disabled_hover_text(hint).clicked())
        .inner
}

pub fn button(ui: &mut Ui, text: &str, look: Look, on: bool, hint: &str) -> bool {
    super::kit::button(ui, text, look, (!on).then_some(hint), hint)
}

pub fn check(ui: &mut Ui, on: &mut bool, text: &str, hint: &str) -> bool {
    ui.checkbox(on, text).on_hover_text(hint).on_disabled_hover_text(hint).changed()
}

/// What follows stands at the right end of its row, if there is room for `width`.
pub fn push_right(ui: &mut Ui, width: f32) {
    let free = ui.available_size_before_wrap().x - width - ui.spacing().item_spacing.x;
    if free > 0.0 {
        ui.add_space(free);
    }
}

pub fn text_width(ui: &Ui, text: &str) -> f32 {
    width_of(ui, text, TextStyle::Body.resolve(ui.style()))
}

/// A line of small text under the toolbar, a border below it.
pub fn status<R>(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = egui::Frame::new().fill(fill).inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        for s in [TextStyle::Body, TextStyle::Button] {
            ui.style_mut().text_styles.insert(s, egui::FontId::proportional(SMALL));
        }
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().button_padding.y = 1.0;
        ui.horizontal_wrapped(add).inner
    });
    let line = r.response.rect;
    ui.painter().hline(line.x_range(), line.bottom(), Stroke::new(1.0, theme::of(ui.ctx()).border));
    r.inner
}

pub fn progress(ui: &mut Ui, part: f32) {
    let t = theme::of(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(220.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 4.0, t.bg_input);
    let done = r.with_max_x(r.left() + r.width() * part.clamp(0.02, 1.0));
    ui.painter().rect_filled(done, 4.0, t.accent);
}

/// Why there is nothing here.
pub fn nothing(ui: &mut Ui, text: &str) {
    egui::Frame::new().inner_margin(16).show(ui, |ui| ui.weak(text));
}

pub fn cell(row: &mut TableRow, text: impl Into<WidgetText>) {
    row.col(|ui| {
        ui.add(egui::Label::new(text).selectable(false).extend());
    });
}

/// A right-aligned number.
pub fn cell_right(row: &mut TableRow, text: impl Into<WidgetText>) {
    row.col(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(text).selectable(false).extend());
        });
    });
}

pub struct Head {
    pub name: String,
    pub column: Column,
    pub right: bool,
}

pub fn head(name: impl Into<String>, column: Column) -> Head {
    Head {
        name: name.into(),
        column,
        right: false,
    }
}

pub fn head_right(name: impl Into<String>, column: Column) -> Head {
    Head {
        right: true,
        ..head(name, column)
    }
}

/// A table of rows that can be clicked; it scrolls sideways when the page is narrow, and down
/// unless it is one of several.
pub fn table(ui: &mut Ui, id: &str, heads: Vec<Head>, rows: usize, scroll: bool, mut row: impl FnMut(TableRow)) {
    let t = theme::of(ui.ctx());
    let one = |ui: &mut Ui| {
        for s in [TextStyle::Body, TextStyle::Button] {
            ui.style_mut().text_styles.insert(s, egui::FontId::proportional(SMALL));
        }
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        let v = ui.visuals_mut();
        v.selection.stroke.color = t.text;
        let s = &mut v.table;
        (s.striped, s.header_fill) = (false, t.bg_panel);
        s.hovered_row_fill = Some(hover_fill(t));
        s.selected_row_fill = Some(t.accent.gamma_multiply(0.16));
        (s.header_stroke, s.row_stroke) = (Stroke::new(1.0, t.border), Stroke::new(1.0, t.row_line));
        s.cell_margin = Margin::symmetric(8, 0);
        let mut b = TableBuilder::new(ui)
            .id_salt(id)
            .sense(Sense::click())
            .vscroll(scroll)
            .auto_shrink([true, !scroll])
            .cell_layout(Layout::left_to_right(Align::Center));
        for h in &heads {
            b = b.column(h.column);
        }
        let table = b.header(ROW, |mut r| {
            for h in &heads {
                let name = RichText::new(&h.name).font(theme::bold(SMALL)).color(t.text_muted);
                if h.right { cell_right(&mut r, name) } else { cell(&mut r, name) }
            }
        });
        table.body(|body| body.rows(ROW, rows, &mut row));
    };
    // Below the line of the toolbar.
    ui.add_space(1.0);
    egui::ScrollArea::horizontal()
        .id_salt((id, "across"))
        .auto_shrink([false, !scroll])
        .show(ui, one);
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).font(theme::bold(SMALL))
}
