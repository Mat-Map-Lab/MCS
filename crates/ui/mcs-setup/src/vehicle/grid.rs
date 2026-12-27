//! A list of parameters to edit, and the chosen one in detail (FullParamTree.tsx ParamGrid,
//! ParamDetail): in the Full Parameter Tree and in Param Groups. Edits wait for Write Params.

use egui::text::{LayoutJob, TextWrapping};
use egui::{self, Align, Align2, Color32, ComboBox, FontId, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use mcs_ui::tr;

use super::value::{Look, ValueBox};
use super::warnings;
use mcs_pages::params::{FAVORITES, GROUPS, Param, ParamMeta, Params, View, groups, number, same_value, with_bit};
use mcs_ui::theme::{self, Theme};

pub const ROW: f32 = 28.0;
const PAD: f32 = 6.0;

pub struct Grid<'a> {
    pub params: &'a Params,
    pub p: &'a View,
    pub rows: &'a [String],
    pub selected: &'a mut Option<String>,
    /// Said when there are no rows.
    pub empty: &'a str,
    /// The list is another one: back to its top.
    pub top: bool,
}

/// Where each column starts and ends, from the left of a row.
struct Columns([(f32, f32); 7]);

impl Columns {
    fn new(width: f32, defaults: bool) -> Self {
        let [name, value, default, units] = [170.0, 110.0, if defaults { 80.0 } else { 0.0 }, 70.0];
        let left = name + value + default + units;
        let star = 30.0;
        // Options take what a narrow panel leaves them, the description the rest.
        let rest = (width - left - star).max(0.0);
        let options = (rest * 0.4).clamp(120.0, 260.0).min(rest);
        let mut x = 0.0;
        Self([name, value, default, units, options, rest - options, star].map(|w| {
            let from = x;
            x += w;
            (from, x)
        }))
    }

    fn cells(&self, row: Rect) -> [Rect; 7] {
        let x = row.left();
        self.0
            .map(|(from, to)| Rect::from_x_y_ranges(x + from..=x + to, row.y_range()).shrink2(vec2(PAD, 0.0)))
    }
}

fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Text cut at the cell's end; whether it was.
fn cut(ui: &Ui, cell: Rect, text: &str, font: FontId, color: Color32) -> bool {
    if cell.width() <= 0.0 {
        return false;
    }
    // Nothing is seen of what is beyond this: long descriptions aren't laid out.
    let most = (cell.width() / 3.0) as usize + 8;
    let short = text.char_indices().nth(most).and_then(|(i, _)| text.get(..i)).unwrap_or(text);
    let mut job = LayoutJob::simple_singleline(short.replace('\n', " "), font, color);
    job.wrap = TextWrapping::truncate_at_width(cell.width());
    let g = ui.painter().layout_job(job);
    let elided = g.elided || short.len() < text.len();
    ui.painter().galley(pos2(cell.left(), cell.center().y - g.size().y / 2.0), g, color);
    elided
}

fn inside<R>(ui: &mut Ui, cell: Rect, tag: &str, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let b = UiBuilder::new().id_salt(tag).max_rect(cell).layout(Layout::left_to_right(Align::Center));
    ui.scope_builder(b, draw).inner
}

impl Grid<'_> {
    pub fn ui(self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        ui.spacing_mut().item_spacing.y = 0.0;
        let bar = ui.spacing().scroll.allocated_width();
        let width = ui.available_width() - bar;
        let c = Columns::new(width, self.p.list.has_defaults);
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        ui.painter().rect_filled(head, 0.0, t.bg_panel);
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, t.border));
        let names = [
            tr!("Name"),
            tr!("Value"),
            tr!("default value" => "Default"),
            tr!("Units"),
            tr!("Options"),
            tr!("Description"),
            "★",
        ];
        for (cell, name) in c.cells(head).into_iter().zip(names) {
            cut(ui, cell, name, theme::bold(12.0), t.text_muted);
        }
        if self.rows.is_empty() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.weak(self.empty);
            });
            return;
        }
        let favorites = FAVORITES.get();
        let Self {
            params,
            p,
            rows,
            selected,
            top,
            ..
        } = self;
        let mut area = ScrollArea::vertical().id_salt("rows").auto_shrink(false);
        if top {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show_rows(ui, ROW, rows.len(), |ui, seen| {
            for name in rows.get(seen).unwrap_or_default() {
                let (rect, r) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
                let Some(param) = p.list.param(name) else { continue };
                if r.clicked() || r.secondary_clicked() || ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.primary_pressed()) {
                    *selected = Some(name.clone());
                }
                r.context_menu(|ui| menu(ui, name, favorites.contains(name)));
                let on = selected.as_deref() == Some(name.as_str());
                ui.push_id(name, |ui| row(ui, &t, &c, rect, params, p, param, on, r.hovered(), favorites.contains(name)));
            }
        });
    }
}

#[expect(clippy::too_many_arguments)]
fn row(ui: &mut Ui, t: &Theme, c: &Columns, rect: Rect, params: &Params, p: &View, param: &Param, on: bool, hovered: bool, favorite: bool) {
    let name = param.name.as_str();
    let meta = p.meta(name);
    let pending = p.pending.get(name).copied();
    let value = pending.unwrap_or(param.value);
    let integer = p.is_integer(param);
    let outside = meta.and_then(|m| m.range).filter(|(lo, hi)| !(*lo..=*hi).contains(&value));
    let danger = warnings::of(p, name, Some(value)).is_some();
    let paint = ui.painter();
    if hovered {
        paint.rect_filled(rect, 0.0, t.hover());
    }
    if danger {
        paint.rect_filled(rect, 0.0, t.danger.gamma_multiply(0.18));
    } else if pending.is_some() {
        paint.rect_filled(rect, 0.0, t.warn.gamma_multiply(0.16));
    } else if on {
        paint.rect_filled(rect, 0.0, t.accent.gamma_multiply(0.12));
    }
    paint.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, if danger { t.danger } else { t.row_line }),
    );
    let cells = c.cells(rect);
    let hint = |ui: &Ui, i: usize, cell: Rect, text: &str| {
        let r = ui.interact(cell, ui.scope_id().with(("hint", i)), Sense::hover());
        r.on_hover_ui(|ui| {
            ui.set_max_width(480.0);
            ui.label(text);
        });
    };

    cut(ui, cells[0], name, mono(12.0), if danger { t.danger_text } else { t.text });
    let title = meta.map_or(name, |m| if m.display_name.is_empty() { name } else { &m.display_name });
    hint(ui, 0, cells[0], title);

    inside(ui, cells[1], "value", |ui| {
        ui.spacing_mut().interact_size.y = 22.0;
        let look = if danger || outside.is_some() {
            Look::Bad
        } else if pending.is_some() {
            Look::Pending
        } else {
            Look::Plain
        };
        let id = ui.scope_id().with("box");
        let b = ValueBox::new(id, value, integer).look(look).width(ui.available_width());
        let (r, new) = b.read_only(meta.is_some_and(|m| m.read_only)).ui(ui);
        if let Some(v) = new {
            params.set_pending(name, v);
        }
        if let Some((lo, hi)) = outside {
            r.on_hover_text(tr!("Outside {min} … {max}", min = lo, max = hi));
        }
    });

    if let Some(d) = param.default {
        let same = (param.value - d).abs() < 1e-6;
        let color = match same {
            true => t.text_muted,
            false if t.light => t.accent,
            false => Color32::from_rgb(0x8f, 0xc7, 0xff),
        };
        cut(ui, cells[2], &number(d, integer), FontId::proportional(12.0), color);
    }
    let small = FontId::proportional(12.0);
    if let Some(m) = meta {
        if cut(ui, cells[3], &m.units, small.clone(), t.text) {
            hint(ui, 3, cells[3], &m.units);
        }
        inside(ui, cells[4], "options", |ui| options(ui, t, params, name, m, value));
        let about = if m.display_name.is_empty() {
            m.description.clone()
        } else {
            format!("{}: {}", m.display_name, m.description)
        };
        cut(ui, cells[5], &about, small, t.text_muted);
        if !m.description.is_empty() {
            hint(ui, 5, cells[5], &m.description);
        }
    } else if let Some(d) = p.docs() {
        cut(
            ui,
            cells[5],
            &tr!("Not in the {dictionary} dictionary", dictionary = d.name()),
            small,
            t.text_muted,
        );
        hint(ui, 5, cells[5], &undocumented(&d.name()));
    }

    let star = cells[6].expand2(vec2(PAD, 0.0));
    let r = ui.interact(star, ui.scope_id().with("star"), Sense::click());
    let color = if favorite { Color32::from_rgb(0xff, 0xd0, 0x40) } else { t.text_muted };
    let mark = if favorite { "★" } else { "☆" };
    ui.painter().text(star.center(), Align2::CENTER_CENTER, mark, FontId::proportional(14.0), color);
    let r = r.on_hover_text(if favorite { tr!("Remove from favorites") } else { tr!("Add to favorites") });
    if r.clicked() {
        groups::toggle_favorite(name);
    }
}

fn options(ui: &mut Ui, t: &Theme, params: &Params, name: &str, m: &ParamMeta, value: f64) {
    ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
    if !m.values.is_empty() {
        ui.spacing_mut().interact_size.y = 22.0;
        ui.add_enabled_ui(!m.read_only, |ui| {
            if let Some(v) = choose(ui, "choice", m, value, ui.available_width(), |v, l| format!("{}: {l}", number(v, false))) {
                params.set_pending(name, v);
            }
        });
    } else if !m.bitmask.is_empty() {
        let on: Vec<&str> = m.bitmask.iter().filter(|(b, _)| has_bit(value, *b)).map(|(_, l)| l.as_str()).collect();
        let all = if on.is_empty() { tr!("no bits set" => "none").into() } else { on.join(", ") };
        let mut job = LayoutJob::default();
        let format = |c| egui::TextFormat::simple(FontId::proportional(11.0), c);
        job.append(&all, 0.0, format(t.text));
        job.append(&format!(" {}", tr!("(edit below)")), 0.0, format(t.text_muted));
        ui.add(egui::Label::new(job).truncate().selectable(false)).on_hover_text(all);
    } else if let Some((lo, hi)) = m.range {
        let (min, max) = (number(lo, false), number(hi, false));
        let text = match m.increment {
            Some(i) => tr!("{min} … {max}, step {step}", min, max, step = number(i, false)),
            None => format!("{min} … {max}"),
        };
        ui.add(egui::Label::new(RichText::new(text).color(t.text_muted)).truncate().selectable(false));
    }
}

/// A drop-down of the documented values; the one chosen.
pub fn choose(ui: &mut Ui, tag: impl egui::AsIdSalt, m: &ParamMeta, value: f64, width: f32, name: impl Fn(f64, &str) -> String) -> Option<f64> {
    let known = m.values.iter().find(|(v, _)| same_value(value, *v));
    let shown = match known {
        Some((v, l)) => name(*v, l),
        None => tr!("{shown} (not a listed option)", shown = number(value, false)),
    };
    let mut new = None;
    let list = ComboBox::from_id_salt(tag).selected_text(shown).width(width).height(420.0).truncate();
    let r = list.show_ui(ui, |ui| {
        ui.set_min_width(width.max(220.0));
        for (v, l) in &m.values {
            let on = known.is_some_and(|k| k.0 == *v);
            let r = ui.selectable_label(on, name(*v, l));
            if on && ui.input(|i| i.pointer.any_released()) {
                r.scroll_to_me(Some(Align::Center));
            }
            if r.clicked() && !on {
                new = Some(*v);
            }
        }
    });
    if let Some((_, l)) = known {
        r.response.on_hover_text(l);
    }
    new
}

pub fn has_bit(value: f64, bit: u32) -> bool {
    1_u32.checked_shl(bit).is_some_and(|m| value.round() as i64 as u32 & m != 0)
}

pub fn undocumented(docs: &str) -> String {
    tr!(
        "Not in the {docs} parameter dictionary: the parameter may come from a newer or older firmware, a board-specific driver, or a Lua script.",
        docs
    )
}

/// Right-click: favorite, and the user's groups.
fn menu(ui: &mut Ui, name: &str, favorite: bool) {
    ui.set_min_width(220.0);
    ui.weak(name);
    if ui
        .button(if favorite {
            tr!("★ Remove from favorites")
        } else {
            tr!("☆ Add to favorites")
        })
        .clicked()
    {
        groups::toggle_favorite(name);
    }
    ui.separator();
    let all = GROUPS.get();
    if all.is_empty() {
        ui.weak(tr!("No groups (Param Groups → + New group)"));
    }
    for (i, g) in all.iter().enumerate() {
        let r = if g.params.iter().any(|n| n == name) {
            let r = ui.button(tr!("✓ In {group}: remove", group = g.name));
            r.on_hover_text(tr!("Take {param} out of {group}", param = name, group = g.name))
        } else {
            ui.button(tr!("Add to {group}", group = g.name))
        };
        if r.clicked() {
            groups::toggle_in(i, name);
        }
    }
    ui.separator();
    if ui.button(tr!("Copy name")).clicked() {
        ui.ctx().copy_text(name.into());
    }
}

/// The list's room, and under it the chosen parameter's: what [`detail`] needed in the last frame,
/// at most 40 %.
pub fn with_detail(ui: &Ui) -> (Rect, Rect) {
    let all = ui.available_rect_before_wrap();
    let height: f32 = ui.data(|d| d.get_temp(ui.scope_id().with("detail height"))).unwrap_or(34.0);
    all.split_top_bottom_at_y(all.bottom() - height.min(all.height() * 0.4))
}

/// The chosen parameter: its description, facts, and a bitmask's boxes.
pub fn detail(ui: &mut Ui, rect: Rect, params: &Params, p: &View, selected: Option<&str>) {
    let t = theme::of(ui.ctx());
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8));
    let mut inner = ui.new_child(UiBuilder::new().id_salt("detail").max_rect(rect));
    inner.painter().rect_filled(rect, 0.0, t.bg_panel);
    inner.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, t.border));
    let out = ScrollArea::vertical().auto_shrink(false).show(&mut inner, |ui| {
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
            match selected.and_then(|n| p.list.param(n)) {
                Some(param) => about(ui, params, p, param),
                None => drop(ui.weak(tr!("Select a parameter to see its description and options."))),
            }
        })
    });
    let id = ui.scope_id().with("detail height");
    let now = out.content_size.y;
    if ui.data(|d| d.get_temp::<f32>(id)).is_none_or(|h| (now - h).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint();
    }
}

fn about(ui: &mut Ui, params: &Params, p: &View, param: &Param) {
    let name = param.name.as_str();
    let meta = p.meta(name);
    let pending = p.pending.get(name).copied();
    let value = pending.unwrap_or(param.value);
    let integer = p.is_integer(param);
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(mono(13.0)).strong());
        if let Some(m) = meta {
            ui.weak(&m.display_name);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Its room is kept, so the box stays where it is.
            let undo = egui::Button::new(tr!("Undo")).min_size(vec2(48.0, 24.0));
            let undo = ui.add_visible(pending.is_some(), undo);
            if undo
                .on_hover_text(tr!("Back to the vehicle's value ({vehicleValue})", vehicleValue = number(param.value, integer)))
                .clicked()
            {
                params.discard([name]);
            }
            let look = if pending.is_some() { Look::Pending } else { Look::Plain };
            let b = ValueBox::new(ui.scope_id().with(name), value, integer).look(look).width(120.0);
            if let Some(v) = b.read_only(meta.is_some_and(|m| m.read_only)).ui(ui).1 {
                params.set_pending(name, v);
            }
            ui.weak(tr!("Value"));
        });
    });
    ui.add_space(4.0);
    match (meta.filter(|m| !m.description.is_empty()), p.docs()) {
        (Some(m), _) => drop(ui.label(&m.description)),
        (None, Some(d)) if meta.is_none() => drop(ui.weak(undocumented(&d.name()))),
        _ => drop(ui.weak(tr!("No description available."))),
    }
    if let Some(w) = warnings::of(p, name, Some(value)) {
        warnings::ui(ui, &w);
    }
    let mut facts = Vec::new();
    if let Some(m) = meta {
        if !m.units.is_empty() {
            facts.push(tr!("Units: {units}", units = m.units));
        }
        if let Some((lo, hi)) = m.range {
            facts.push(tr!("Range: {min} … {max}", min = number(lo, false), max = number(hi, false)));
        }
        if let Some(i) = m.increment {
            facts.push(tr!("Increment: {increment}", increment = number(i, false)));
        }
    }
    if let Some(d) = param.default {
        facts.push(tr!("Default: {defaultValue}", defaultValue = number(d, integer)));
    }
    if let Some(m) = meta {
        if !m.user.is_empty() {
            facts.push(m.user.clone());
        }
        if m.reboot_required {
            facts.push(tr!("Reboot required").into());
        }
        if m.read_only {
            facts.push(tr!("Read-only").into());
        }
    }
    if !facts.is_empty() {
        ui.weak(facts.join(" · "));
    }
    if let Some(m) = meta.filter(|m| !m.bitmask.is_empty()) {
        ui.add_space(4.0);
        ui.add_enabled_ui(!m.read_only, |ui| {
            if let Some((bit, on)) = bits(ui, m, value) {
                params.set_pending(name, with_bit(value, bit, on));
            }
        });
    }
}

/// A box per documented bit, in columns as wide as the longest name; the one changed.
pub fn bits(ui: &mut Ui, m: &ParamMeta, value: f64) -> Option<(u32, bool)> {
    let font = ui.style().override_font_id.clone();
    let font = font.unwrap_or_else(|| egui::TextStyle::Button.resolve(ui.style()));
    let wide = |l: &str| ui.painter().layout_no_wrap(l.into(), font.clone(), Color32::WHITE).size().x;
    let room = ui.available_width();
    let width = m.bitmask.iter().map(|b| wide(&b.1)).fold(0.0, f32::max) + 36.0;
    let width = width.max(200.0).min(room);
    let columns = ((room / width) as usize).max(1);
    let mut changed = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().interact_size.y = 20.0;
    for line in m.bitmask.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (bit, label) in line {
                let mut on = has_bit(value, *bit);
                let left = Layout::left_to_right(Align::Center);
                ui.allocate_ui_with_layout(vec2(width, 20.0), left, |ui| {
                    ui.set_min_width(width);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let r = ui.add(egui::Checkbox::new(&mut on, label.as_str()));
                    if r.on_hover_text(tr!("bit {bit} ({value})", bit, value = 1_u64 << bit.min(&63))).clicked() {
                        changed = Some((*bit, on));
                    }
                });
            }
        });
    }
    changed
}
