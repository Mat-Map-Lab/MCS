//! The Quick and Status panels: the vehicle's readouts (`mcs_vehicle::readouts`), big or as a list.

use egui::{self, Align2, Color32, FontId, Popup, PopupCloseBehavior, Sense, Stroke, Vec2, pos2, vec2};
use mcs_ui::tr;
use mcs_vehicle::readouts::{READOUTS, ReadoutDef, ReadoutValue};
use mcs_vehicle::vehicle::VehicleState;

use mcs_platform::settings::Key;
use mcs_ui::theme::{self, Theme};
use mcs_ui::units::{self, Units};

/// The app's Quick colors.
const COLORS: [u32; 6] = [0xe8e05a, 0x6fd3ff, 0xff9a5a, 0x9cff6f, 0xff7ad9, 0xc9a6ff];
/// Offered by "Change color…" after those.
const MORE_COLORS: [u32; 6] = [0xffffff, 0xff5a5a, 0x5aff9c, 0x5a8cff, 0xffd700, 0xa0a0a0];
const FIELDS: [&str; 6] = ["altRel", "groundspeed", "wpDist", "yaw", "climb", "distHome"];
const MAX_COLUMNS: usize = 6;
const MAX_ROWS: usize = 12;
/// A row is never lower: the grid scrolls instead.
const MIN_ROW: f32 = 44.0;
const GAP: f32 = 4.0;
/// Sized as if at least this long, so "0" isn't huge and "9.5" → "10.5" doesn't jump.
const MIN_VALUE_CHARS: usize = 4;
const MIN_LABEL_CHARS: usize = 12;
const UNKNOWN: &str = "--";

/// Can be more than the grid shows: a smaller grid keeps what its hidden boxes had.
const FIELD_IDS: Key<Vec<String>> = Key::new("quick.fields", || FIELDS.map(String::from).to_vec());
const COLUMNS: Key<usize> = Key::new("quick.columns", || 2);
const ROWS: Key<usize> = Key::new("quick.rows", || 0);
/// "#rrggbb" by box; null: the box's default.
const FIELD_COLORS: Key<Vec<Option<String>>> = Key::new("quick.colors", Vec::new);
/// Percent of the size that fits.
const SCALE: Key<usize> = Key::new("quick.textScale", || 100);

#[derive(Clone, PartialEq)]
struct Field {
    id: String,
    /// 0xRRGGBB; none: the box's default.
    color: Option<u32>,
}

/// What a copy of Quick shows.
#[derive(Clone, PartialEq)]
struct Quick {
    fields: Vec<Field>,
    columns: usize,
    rows: usize,
    /// Percent.
    scale: usize,
    editing: bool,
}

/// The Quick panel.
pub fn quick(ui: &mut egui::Ui, v: Option<&VehicleState>, copy: &str) {
    let id = ui.scope_id().with("editing");
    let mut q = Quick::load(copy);
    q.editing = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let was = q.clone();
    q.ui(ui, v);
    ui.data_mut(|d| d.insert_temp(id, q.editing));
    q.save(copy, &was);
}

/// The default Quick, whatever the user made of theirs, and nothing to set (the recovery page).
pub fn usual(ui: &mut egui::Ui, v: Option<&VehicleState>) {
    let mut q = Quick {
        fields: FIELDS.iter().map(|id| field(id)).collect(),
        columns: 2,
        rows: 3,
        scale: 100,
        editing: false,
    };
    q.grid(ui, v, theme::of(ui.ctx()));
}

/// One readout in the user's units, with its unit: "104.2 m"; "--" while it isn't known.
pub fn text(id: &str, v: Option<&VehicleState>, u: &Units) -> String {
    let d = def(id);
    let value = shown(d, v, u);
    match unit(d, u) {
        _ if value == UNKNOWN => value,
        "" => value,
        unit @ ("°" | "%") => format!("{value}{unit}"),
        unit => format!("{value} {unit}"),
    }
}

fn field(id: &str) -> Field {
    Field { id: id.into(), color: None }
}

fn def(id: &str) -> &'static ReadoutDef {
    READOUTS.iter().find(|d| d.id == id).or(READOUTS.first()).unwrap_or(&NO_READOUT)
}

/// Were there no readouts at all: a box without a value.
const NO_READOUT: ReadoutDef = ReadoutDef {
    id: "",
    label: "",
    quantity: None,
    unit: None,
    decimals: 0,
    text: true,
};

fn unit(d: &ReadoutDef, u: &Units) -> &'static str {
    d.quantity.map_or(d.unit.unwrap_or(""), |q| u.label(q))
}

fn shown(d: &ReadoutDef, v: Option<&VehicleState>, u: &Units) -> String {
    match v.and_then(|v| v.readouts.get(d.id)) {
        Some(ReadoutValue::Number(n)) if n.is_finite() => match d.quantity {
            Some(q) => u.number(q, *n, d.decimals.into()),
            None => units::fixed(*n, d.decimals.into()),
        },
        Some(ReadoutValue::Text(s)) => s.clone(),
        _ => UNKNOWN.into(),
    }
}

/// A Quick color that can be read on a light theme too.
fn readable(rgb: u32, light: bool) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    let by = if light { 0.45 } else { 1.0 };
    let dim = |c: u8| (f32::from(c) * by) as u8;
    Color32::from_rgb(dim(r), dim(g), dim(b))
}

/// The right-click menu's pages: its items, or the small editor one of them opens in its place.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Items,
    Color,
    AnyColor,
    Count,
    Size,
}

impl Quick {
    fn load(copy: &str) -> Self {
        let color = |c: &Option<String>| u32::from_str_radix(c.as_ref()?.strip_prefix('#')?, 16).ok().filter(|c| *c <= 0xff_ffff);
        let colors: Vec<_> = FIELD_COLORS.get_at(copy).iter().map(color).collect();
        let ids = FIELD_IDS.get_at(copy).into_iter().take(MAX_COLUMNS * MAX_ROWS).enumerate();
        let fields: Vec<_> = ids
            .map(|(i, id)| Field {
                id,
                color: colors.get(i).copied().flatten(),
            })
            .collect();
        let columns = COLUMNS.get_at(copy).clamp(1, MAX_COLUMNS);
        // Not saved: as many as the readouts need.
        let rows = match ROWS.get_at(copy) {
            0 => fields.len().div_ceil(columns),
            n => n,
        };
        let mut q = Self {
            fields,
            columns,
            rows: rows.clamp(1, MAX_ROWS),
            scale: SCALE.get_at(copy).clamp(50, 200),
            editing: false,
        };
        q.fill_to(q.columns * q.rows);
        q
    }

    fn save(&self, copy: &str, was: &Self) {
        if self.fields != was.fields {
            FIELD_IDS.at(copy).set(&self.fields.iter().map(|f| f.id.clone()).collect());
            let text = |f: &Field| f.color.map(|c| format!("#{c:06x}"));
            FIELD_COLORS.at(copy).set(&self.fields.iter().map(text).collect());
        }
        for (key, now, was) in [
            (COLUMNS, self.columns, was.columns),
            (ROWS, self.rows, was.rows),
            (SCALE, self.scale, was.scale),
        ] {
            if now != was {
                key.at(copy).set(&now);
            }
        }
    }

    /// Grow the list to `count`, new boxes taking readouts not in it yet.
    fn fill_to(&mut self, count: usize) {
        while self.fields.len() < count {
            let unused = READOUTS.iter().find(|d| self.fields.iter().all(|f| f.id != d.id));
            let again = FIELDS.get(self.fields.len() % FIELDS.len()).unwrap_or(&FIELDS[0]);
            self.fields.push(field(unused.map_or(again, |d| d.id)));
        }
    }

    fn reset_readouts(&mut self) {
        let colors: Vec<_> = self.fields.iter().map(|f| f.color).collect();
        self.fields = FIELDS.iter().map(|id| field(id)).collect();
        self.fill_to(self.columns * self.rows);
        for (f, c) in self.fields.iter_mut().zip(colors) {
            f.color = c;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, v: Option<&VehicleState>) {
        let t = theme::of(ui.ctx());
        // Under everything: a right-click between the boxes counts too.
        let panel = ui.interact(ui.max_rect(), ui.scope_id().with("quick"), Sense::click());
        ui.horizontal(|ui| {
            let mut pencil = egui::Button::new("✎").min_size(vec2(28.0, 24.0));
            if self.editing {
                pencil = pencil.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
            }
            if ui.add(pencil).on_hover_text(tr!("Choose readouts")).clicked() {
                self.editing = !self.editing;
            }
            if self.editing && ui.button(tr!("Reset readouts")).clicked() {
                self.reset_readouts();
            }
        });
        let boxes = self.grid(ui, v, t);
        self.menu(ui, &panel, &boxes);
    }

    /// The boxes, and where each is.
    fn grid(&mut self, ui: &mut egui::Ui, v: Option<&VehicleState>, t: Theme) -> Vec<egui::Rect> {
        let u = units::of(ui.ctx());
        let label = |d: &ReadoutDef| match unit(d, &u) {
            "" => d.label.chars().count(),
            u => d.label.chars().count() + u.chars().count() + 3,
        };
        let count = self.columns * self.rows;
        // Every label is sized for the longest one, so labels side by side match.
        let longest = self
            .fields
            .iter()
            .take(count)
            .map(|f| label(def(&f.id)))
            .max()
            .unwrap_or(0)
            .max(MIN_LABEL_CHARS);
        let mut boxes = Vec::with_capacity(count);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (columns, rows) = (self.columns as f32, self.rows as f32);
            let high = (ui.available_height() - GAP * (rows - 1.0)) / rows;
            let cell = vec2((ui.available_width() - GAP * (columns - 1.0)) / columns, high.floor().max(MIN_ROW));
            let all = vec2(ui.available_width(), (cell.y + GAP) * rows - GAP);
            let (area, _) = ui.allocate_exact_size(all, Sense::hover());
            for i in 0..count {
                let at = vec2((i % self.columns) as f32, (i / self.columns) as f32) * (cell + Vec2::splat(GAP));
                let rect = egui::Rect::from_min_size(area.min + at, cell);
                boxes.push(rect);
                if ui.is_rect_visible(rect) {
                    self.draw(ui, rect, i, longest, v, t);
                }
            }
        });
        boxes
    }

    fn color(&self, i: usize) -> u32 {
        let own = self.fields.get(i).and_then(|f| f.color);
        own.unwrap_or(*COLORS.get(i % COLORS.len()).unwrap_or(&COLORS[0]))
    }

    /// One box: label over number, as large as its height allows and its text's length fits.
    fn draw(&mut self, ui: &mut egui::Ui, rect: egui::Rect, i: usize, label_chars: usize, v: Option<&VehicleState>, t: Theme) {
        let Some(d) = self.fields.get(i).map(|f| def(&f.id)) else { return };
        let u = units::of(ui.ctx());
        let line = if t.light { t.row_line } else { Color32::from_rgb(0x33, 0x37, 0x3c) };
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, line));
        let inside = rect.shrink2(vec2(4.0, 2.0));
        let (w, h, scale) = (inside.width(), inside.height(), self.scale as f32 / 100.0);
        let value = shown(d, v, &u);
        let fits = |per: f32, chars: usize| per * w / chars as f32 * scale.min(1.0);
        // Whole sizes: each one is a set of glyphs of its own on the GPU.
        let small = (0.14 * h * scale).min(0.28 * h).min(fits(1.65, label_chars)).max(10.0).round();
        let chars = value.chars().count().max(MIN_VALUE_CHARS);
        let big = (0.56 * h * scale).min(0.72 * h).min(fits(1.48, chars)).max(14.0).round();
        let p = ui.painter_at(rect);
        let value = p.layout_no_wrap(value, theme::bold(big), readable(self.color(i), t.light));
        let (label_high, value_high) = (if self.editing { 24.0 } else { 1.2 * small }, 1.1 * big);
        let top = inside.center().y - (label_high + value_high) / 2.0;
        let x = rect.center().x;
        if self.editing {
            let size = vec2(w.min(150.0), label_high);
            let at = egui::Rect::from_center_size(pos2(x, top + label_high / 2.0), size);
            ui.scope_builder(egui::UiBuilder::new().max_rect(at).id_salt(("choose", i)), |ui| {
                if let Some(f) = self.fields.get_mut(i) {
                    choose(ui, &mut f.id, at.width());
                }
            });
        } else {
            let mut job = egui::text::LayoutJob::simple_singleline(d.label.into(), FontId::proportional(small), t.text);
            if !unit(d, &u).is_empty() {
                let format = egui::TextFormat::simple(FontId::proportional((0.9 * small).round()), t.text);
                job.append(&format!("({})", unit(d, &u)), 0.25 * small, format);
            }
            let label = p.layout_job(job);
            p.galley(pos2(x - label.size().x / 2.0, top + (label_high - label.size().y) / 2.0), label, t.text);
        }
        let y = top + label_high + (value_high - value.size().y) / 2.0;
        p.galley(pos2(x - value.size().x / 2.0, y), value, t.text);
    }

    fn menu(&mut self, ui: &mut egui::Ui, panel: &egui::Response, boxes: &[egui::Rect]) {
        let id = panel.id.with("menu");
        // The boxes only hover, so the panel under them gets the click.
        if panel.secondary_clicked() {
            let at = panel.interact_pointer_pos().unwrap_or_default();
            let cell = boxes.iter().position(|r| r.contains(at));
            ui.data_mut(|d| d.insert_temp(id, (Page::Items, cell)));
        }
        let (mut page, cell) = ui.data(|d| d.get_temp::<(Page, Option<usize>)>(id)).unwrap_or((Page::Items, None));
        let cell = cell.filter(|i| *i < self.fields.len());
        Popup::context_menu(panel)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| match (page, cell) {
                (Page::Color | Page::AnyColor, Some(i)) => {
                    let now = self.color(i);
                    let picked = pick_color(ui, now, &mut page);
                    if let (Some(picked), Some(f)) = (picked, self.fields.get_mut(i)) {
                        f.color = match picked {
                            Picked::Color(c) => Some(c),
                            Picked::Default => None,
                        };
                    }
                }
                (Page::Count, _) => {
                    let (mut columns, mut rows) = (self.columns, self.rows);
                    stepper(
                        ui,
                        tr!("Columns"),
                        &mut columns,
                        1,
                        1..=MAX_COLUMNS,
                        [tr!("Fewer columns"), tr!("More columns")],
                    );
                    stepper(ui, tr!("Rows"), &mut rows, 1, 1..=MAX_ROWS, [tr!("Fewer rows"), tr!("More rows")]);
                    (self.columns, self.rows) = (columns, rows);
                    self.fill_to(columns * rows);
                }
                (Page::Size, _) => {
                    stepper(ui, tr!("Text size %"), &mut self.scale, 10, 50..=200, [tr!("Smaller text"), tr!("Larger text")]);
                }
                _ => {
                    let items = [
                        (tr!("Change color…"), Page::Color),
                        (tr!("Set view count…"), Page::Count),
                        (tr!("Text size…"), Page::Size),
                    ];
                    for (text, to) in items.into_iter().skip(usize::from(cell.is_none())) {
                        if ui.button(text).clicked() {
                            page = to;
                        }
                    }
                }
            });
        ui.data_mut(|d| d.insert_temp(id, (page, cell)));
    }
}

/// The readout a box shows, with a search box over the list.
fn choose(ui: &mut egui::Ui, id: &mut String, width: f32) {
    let search = ui.scope_id().with("search");
    let r = egui::ComboBox::from_id_salt("readout")
        .selected_text(def(id).label)
        .width(width)
        .truncate()
        .height(360.0)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(180.0);
            let mut text: String = ui.data(|d| d.get_temp(search)).unwrap_or_default();
            let edit = ui.add(egui::TextEdit::singleline(&mut text).hint_text(tr!("Search")).desired_width(f32::INFINITY));
            if ui.memory(|m| m.focused().is_none()) {
                edit.request_focus();
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            for (i, d) in found(&text).enumerate() {
                if ui.selectable_label(d.id == id, d.label).clicked() || (enter && i == 0 && !text.is_empty()) {
                    *id = d.id.into();
                    ui.close();
                }
            }
            ui.data_mut(|d| d.insert_temp(search, text));
        });
    if r.inner.is_none() {
        ui.data_mut(|d| d.remove::<String>(search));
    }
}

/// The readouts whose name has this text in it.
fn found(text: &str) -> impl Iterator<Item = &'static ReadoutDef> {
    let text = text.trim().to_lowercase();
    READOUTS.iter().filter(move |d| d.label.to_lowercase().contains(&text))
}

enum Picked {
    Color(u32),
    Default,
}

/// Ready-made swatches, any color, or back to the default.
fn pick_color(ui: &mut egui::Ui, now: u32, page: &mut Page) -> Option<Picked> {
    let mut picked = None;
    ui.set_max_width(180.0);
    ui.spacing_mut().item_spacing = Vec2::splat(6.0);
    for row in [COLORS, MORE_COLORS] {
        ui.horizontal(|ui| {
            for c in row {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                let edge = match () {
                    () if c == now => ui.visuals().text_color(),
                    () if r.hovered() => Color32::from_gray(0x88),
                    () => Color32::TRANSPARENT,
                };
                let line = Stroke::new(2.0, edge);
                ui.painter().rect(rect, 4.0, readable(c, false), line, egui::StrokeKind::Inside);
                if r.on_hover_text(format!("#{c:06x}")).clicked() {
                    picked = Some(Picked::Color(c));
                }
            }
        });
    }
    ui.horizontal(|ui| {
        let any = *page == Page::AnyColor;
        if ui
            .add(framed(ui, tr!("color" => "Custom")).selected(any))
            .on_hover_text(tr!("Any color"))
            .clicked()
        {
            *page = if any { Page::Color } else { Page::AnyColor };
        }
        if ui.add(framed(ui, tr!("color" => "Default"))).clicked() {
            picked = Some(Picked::Default);
        }
    });
    if *page == Page::AnyColor {
        let mut c = readable(now, false);
        // In place, not in a popup of its own: a click in that one would close the menu.
        if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
            picked = Some(Picked::Color(u32::from_be_bytes([0, c.r(), c.g(), c.b()])));
        }
    }
    picked
}

/// A button that looks like one in a menu too.
fn framed<'a>(ui: &egui::Ui, text: &'a str) -> egui::Button<'a> {
    let t = theme::of(ui.ctx());
    egui::Button::new(text).fill(t.bg_raised).stroke(Stroke::new(1.0, t.border))
}

fn stepper(ui: &mut egui::Ui, label: &str, n: &mut usize, step: usize, range: std::ops::RangeInclusive<usize>, hints: [&str; 2]) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(80.0, 24.0), Sense::hover());
        let at = rect.left_center() + vec2(4.0, 0.0);
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().text(at, Align2::LEFT_CENTER, label, font, ui.visuals().text_color());
        let button = framed(ui, "−").min_size(vec2(26.0, 24.0));
        if ui.add_enabled(*n > *range.start(), button).on_hover_text(hints[0]).clicked() {
            *n = n.saturating_sub(step).max(*range.start());
        }
        ui.add_sized([52.0, 24.0], egui::DragValue::new(n).range(range.clone()));
        let button = framed(ui, "+").min_size(vec2(26.0, 24.0));
        if ui.add_enabled(*n < *range.end(), button).on_hover_text(hints[1]).clicked() {
            *n = (*n + step).min(*range.end());
        }
    });
}

/// The Status panel: every readout.
pub fn status(ui: &mut egui::Ui, v: Option<&VehicleState>) {
    const ROW: f32 = 22.0;
    const BETWEEN: f32 = 18.0;
    let t = theme::of(ui.ctx());
    let Some(v) = v else {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(egui::RichText::new(tr!("No vehicle connected.")).color(t.text_muted));
        });
        return;
    };
    let u = units::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;
    let columns = if ui.available_width() >= 2.0 * 220.0 + BETWEEN { 2 } else { 1 };
    let rows = READOUTS.len().div_ceil(columns);
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, rows, |ui, visible| {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * visible.len() as f32), Sense::hover());
        let width = (area.width() - BETWEEN * (columns - 1) as f32) / columns as f32;
        let p = ui.painter();
        for (n, row) in visible.enumerate() {
            for c in 0..columns {
                let Some(d) = READOUTS.get(c * rows + row) else { continue };
                let at = area.min + vec2((width + BETWEEN) * c as f32, ROW * n as f32);
                let r = egui::Rect::from_min_size(at, vec2(width, ROW));
                p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.row_line));
                let font = FontId::proportional(t.font_size);
                let y = r.center().y;
                p.text(pos2(r.left(), y), Align2::LEFT_CENTER, d.label, font.clone(), t.text_muted);
                p.text(
                    pos2(r.right() - 50.0, y),
                    Align2::RIGHT_CENTER,
                    shown(d, Some(v), &u),
                    theme::semibold(t.font_size),
                    t.text,
                );
                p.text(pos2(r.right() - 44.0, y), Align2::LEFT_CENTER, unit(d, &u), font, t.text_muted);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_readouts_exist() {
        let q = Quick::load("a copy nobody has");
        assert!(q.fields.iter().zip(FIELDS).all(|(f, id)| f.id == id && READOUTS.iter().any(|d| d.id == id)));
        assert_eq!((q.fields.len(), q.columns, q.rows, q.scale), (6, 2, 3, 100));
        assert_eq!(shown(def("altRel"), None, &units::METRIC), "--");
    }

    /// The keys and values the React app wrote.
    #[test]
    fn saved_boxes_load_and_are_saved() {
        let copy = "quick-test";
        FIELD_IDS.at(copy).set(&["yaw", "climb", "altRel"].map(String::from).to_vec());
        FIELD_COLORS.at(copy).set(&vec![Some("#00000a".into()), None]);
        let mut q = Quick::load(copy);
        assert_eq!((q.rows, q.fields.len()), (2, 4));
        assert_eq!((q.fields[0].id.as_str(), q.fields[0].color, q.fields[1].color), ("yaw", Some(10), None));
        let was = q.clone();
        q.fields[1].color = Some(0xff_ffff);
        (q.columns, q.scale) = (1, 150);
        q.save(copy, &was);
        assert!(!ROWS.at(copy).is_saved(), "only what was changed");
        let again = Quick::load(copy);
        assert_eq!((again.columns, again.rows, again.scale, again.fields[1].color), (1, 4, 150, Some(0xff_ffff)));
        mcs_platform::settings::forget_panel(copy);
    }

    #[test]
    fn a_smaller_grid_keeps_what_its_hidden_boxes_had() {
        let mut q = Quick::load("a copy nobody has");
        q.fields[5] = Field {
            id: "yaw".into(),
            color: Some(7),
        };
        (q.columns, q.rows) = (4, 2);
        q.fill_to(8);
        assert_eq!((q.fields.len(), q.fields[5].id.as_str(), q.fields[5].color), (8, "yaw", Some(7)));
        assert!(q.fields[6].id != q.fields[7].id);
        q.reset_readouts();
        assert_eq!((q.fields.len(), q.fields[5].id.as_str(), q.fields[5].color), (8, "distHome", Some(7)));
    }
}
