//! Overlay mode of the Mission panel (src/panels/plan/OverlayListPanel.tsx): the KML overlays drawn
//! on the maps, with show / hide, line color, name, zoom to and remove. They are lines for
//! reference: nothing here touches the mission, fence or rally points. Its table and cells are the
//! ground stations' (`gcs_ui`) too.

use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, Sense, Stroke, TextFormat, Ui, vec2};
use egui_extras::{Column, TableBuilder};
use mcs_mission::kml::Shape;

use crate::confirm::{Confirm, How};
use crate::plan::{Plan, shape_points};
use crate::theme;

/// The panel's text (13 is the rest of the app's).
pub(super) const FONT: f32 = 12.0;
const ROW: f32 = 26.0;
/// Between the columns.
const GAP: f32 = 8.0;

pub fn plural(n: usize, one: &str, other: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { other })
}

/// Text with bold parts (`true`).
pub(super) fn rich(ui: &Ui, parts: &[(&str, bool)]) -> egui::text::LayoutJob {
    let t = theme::of(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    for (text, bold) in parts {
        let format = if *bold {
            TextFormat::simple(theme::semibold(FONT), t.text)
        } else {
            TextFormat::simple(FontId::proportional(FONT), t.text_muted)
        };
        job.append(text, 0.0, format);
    }
    job
}

/// What a mode without anything in it says.
pub(super) fn empty(ui: &mut Ui, parts: &[(&str, bool)]) {
    egui::Frame::new().inner_margin(16.0).show(ui, |ui| {
        let job = rich(ui, parts);
        ui.add(egui::Label::new(job).wrap());
    });
}

/// A column: its name, width and tooltip.
pub(super) type Head<'a> = (&'a str, f32, &'a str);

/// A table with fixed columns, not scrolled by itself. `dim`: rows shown faint.
pub(super) fn table(ui: &mut Ui, id: &str, heads: &[Head], dim: &[bool], mut cell: impl FnMut(&mut Ui, usize, usize)) {
    let t = theme::of(ui.ctx());
    let line = |ui: &Ui, last: bool, color: Color32, fill: Option<Color32>| {
        let r = ui.max_rect().expand2(vec2(GAP / 2.0, 0.0));
        if let Some(fill) = fill {
            ui.painter().with_clip_rect(ui.clip_rect().expand2(vec2(GAP, 0.0))).rect_filled(r, 0.0, fill);
        }
        let p = ui.painter().with_clip_rect(ui.clip_rect().expand2(vec2(GAP, 1.0)));
        p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, color));
        if !last {
            p.vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, t.row_line));
        }
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
        ui.style_mut().override_font_id = Some(FontId::proportional(FONT));
        let mut table = TableBuilder::new(ui)
            .id_salt(id)
            .striped(false)
            .vscroll(false)
            .sense(Sense::hover())
            .cell_layout(Layout::left_to_right(Align::Center));
        for h in heads {
            table = table.column(Column::exact(h.1).clip(true));
        }
        let last = heads.len().saturating_sub(1);
        table
            .header(ROW, |mut row| {
                for (i, (name, _, hint)) in heads.iter().enumerate() {
                    row.col(|ui| {
                        line(ui, i == last, t.border, Some(t.bg_bar));
                        let r = ui.label(RichText::new(*name).font(theme::semibold(FONT)).color(t.text_muted));
                        if !hint.is_empty() {
                            r.on_hover_text(*hint);
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(ROW, dim.len(), |mut row| {
                    let i = row.index();
                    for col in 0..heads.len() {
                        row.col(|ui| {
                            line(ui, col == last, t.row_line, None);
                            if dim.get(i) == Some(&true) {
                                ui.multiply_opacity(0.55);
                            }
                            ui.spacing_mut().item_spacing.x = 4.0;
                            cell(ui, i, col);
                        });
                    }
                });
            });
    });
}

/// A name, edited in place: the new one on Enter or leaving; Escape and an empty one keep the old.
pub(super) fn name_cell(ui: &mut Ui, id: impl egui::AsIdSalt, value: &str, width: f32) -> Option<String> {
    let id = ui.scope_id().with(("name", id));
    let draft: Option<String> = ui.data(|d| d.get_temp(id));
    let mut text = draft.clone().unwrap_or_else(|| value.to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(width));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    draft?;
    ui.data_mut(|d| d.remove::<String>(id));
    let new = text.trim();
    (!new.is_empty() && new != value && !ui.input(|i| i.key_pressed(egui::Key::Escape))).then(|| new.to_string())
}

/// A swatch that opens a picker for a color kept as CSS text. Whether it changed.
pub(super) fn color_cell(ui: &mut Ui, css: &mut String, hint: &str) -> bool {
    ui.spacing_mut().interact_size = vec2(34.0, 20.0);
    let mut c = theme::from_hex(css).unwrap_or(theme::of(ui.ctx()).text_muted);
    let r = egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque);
    let changed = r.changed();
    if changed {
        *css = theme::to_hex(c);
    }
    r.on_hover_text(hint);
    changed
}

/// The ✕ of a row; true once confirmed.
pub(super) fn remove_button(ui: &mut Ui, id: egui::Id, hint: &str) -> bool {
    let t = theme::of(ui.ctx());
    // Else it is taller than its place, and sits low.
    ui.spacing_mut().interact_size.y = 20.0;
    ui.spacing_mut().button_padding.y = 0.0;
    let confirm = Confirm {
        id,
        label: "✕",
        question: "Remove?",
        how: How::As("delete"),
        fill: t.bg_raised,
        border: t.border,
        size: vec2(68.0, 20.0),
    };
    confirm.ui(ui, hint)
}

/// "2 polygons, 1 line, 3 points".
fn describe(shapes: &[Shape]) -> String {
    let mut n = [0; 3];
    for s in shapes {
        *match s {
            Shape::Polygon { .. } => &mut n[0],
            Shape::Line { .. } => &mut n[1],
            Shape::Point { .. } => &mut n[2],
        } += 1;
    }
    let names = [("polygon", "polygons"), ("line", "lines"), ("point", "points")];
    let all: Vec<String> = n
        .into_iter()
        .zip(names)
        .filter(|(n, _)| *n > 0)
        .map(|(n, (one, other))| plural(n, one, other))
        .collect();
    if all.is_empty() { "nothing".into() } else { all.join(", ") }
}

/// What the toolbar says beside Load KML.
pub fn toolbar(ui: &mut Ui, plan: &Plan) {
    let shown = plan.overlays.iter().filter(|o| o.visible).count();
    let n = plural(plan.overlays.len(), "overlay", "overlays");
    ui.weak(format!("{n}, {shown} shown · lines for reference only, never sent to the vehicle"));
}

/// Everything below the toolbar.
pub fn ui(ui: &mut Ui, plan: &mut Plan) {
    if plan.overlays.is_empty() {
        let rest = " to draw a Google Earth file on the maps as fixed lines (airspace, boundaries, roads…).";
        let text = [
            ("No overlays. ", false),
            ("Load KML", true),
            (" and choose ", false),
            ("Load as overlay", true),
            (rest, false),
        ];
        return empty(ui, &text);
    }
    const HEADS: [Head; 6] = [
        ("Show", 36.0, "Show on the maps"),
        ("Color", 38.0, ""),
        ("Name", 200.0, ""),
        ("Contents", 190.0, ""),
        ("File", 220.0, ""),
        ("", 122.0, ""),
    ];
    let dim: Vec<bool> = plan.overlays.iter().map(|o| !o.visible).collect();
    let (mut changed, mut fit, mut gone) = (false, None, None);
    egui::ScrollArea::both().id_salt("overlays").auto_shrink(false).show(ui, |ui| {
        table(ui, "overlays", &HEADS, &dim, |ui, i, col| {
            let Some(o) = plan.overlays.get_mut(i) else { return };
            match col {
                0 => {
                    ui.vertical_centered(|ui| changed |= ui.checkbox(&mut o.visible, "").on_hover_text("Show on the maps").changed());
                }
                1 => changed |= color_cell(ui, &mut o.color, "Line color"),
                2 => {
                    if let Some(name) = name_cell(ui, o.id, &o.name, f32::INFINITY) {
                        o.name = name;
                        changed = true;
                    }
                }
                3 => {
                    ui.weak(describe(&o.shapes));
                }
                4 => {
                    let name = o.file.rsplit(['/', '\\']).next().unwrap_or_default();
                    let text = RichText::new(name).color(theme::of(ui.ctx()).text_muted);
                    ui.add(egui::Label::new(text).truncate()).on_hover_text(&o.file);
                }
                _ => {
                    if ui.button("Zoom").on_hover_text("Zoom the maps to this overlay").clicked() {
                        fit = Some(shape_points(&o.shapes));
                    }
                    let id = ui.scope_id().with(("remove overlay", o.id));
                    if remove_button(ui, id, "Remove this overlay from the maps") {
                        gone = Some(o.id);
                    }
                }
            }
        });
    });
    // No points would show the whole plan.
    if let Some(points) = fit.filter(|p| !p.is_empty()) {
        plan.fit = Some(points);
    }
    if let Some(id) = gone {
        plan.overlays.retain(|o| o.id != id);
        changed = true;
    }
    if changed {
        plan.touch();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

    /// A panel driven as by a user: finds what it shows by its text.
    pub struct Hand {
        ctx: egui::Context,
        time: f64,
        texts: Vec<(String, egui::Rect)>,
        pub plan: Plan,
    }

    impl Hand {
        pub fn new(plan: Plan) -> Self {
            let ctx = egui::Context::default();
            theme::set_fonts(&ctx);
            theme::apply(&ctx, theme::DEFAULT);
            Self {
                ctx,
                time: 0.0,
                texts: Vec::new(),
                plan,
            }
        }

        pub fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            self.time += 0.05;
            let mut events = events;
            events.insert(0, Event::ModifiersChanged(modifiers));
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 900.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.clone().run_ui(input, |ui| draw(ui, &mut self.plan));
            out.textures_delta.clear();
            self.texts.clear();
            fn collect(s: &egui::Shape, to: &mut Vec<(String, egui::Rect)>) {
                match s {
                    egui::Shape::Text(t) => to.push((t.galley.text().to_string(), t.visual_bounding_rect())),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, to)),
                    _ => {}
                }
            }
            out.shapes.iter().for_each(|s| collect(&s.shape, &mut self.texts));
        }

        pub fn idle(&mut self, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            for _ in 0..3 {
                self.frame(Vec::new(), Modifiers::NONE, draw);
            }
        }

        pub fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|t| t.0.contains(text))
        }

        /// Where this exact text is (the last one drawn: popups are over the rest).
        pub fn find(&self, text: &str) -> Pos2 {
            let found = self.texts.iter().rev().find(|t| t.0 == text);
            found.unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts)).1.center()
        }

        pub fn click_at(&mut self, pos: Pos2, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(pos)], Modifiers::NONE, draw);
            self.frame(vec![button(true)], Modifiers::NONE, draw);
            self.frame(vec![button(false)], Modifiers::NONE, draw);
            self.idle(draw);
        }

        pub fn click(&mut self, text: &str, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            self.click_at(self.find(text), draw);
        }

        /// Click the field that shows `old`, and type `new` in its place.
        pub fn retype(&mut self, old: &str, new: &str, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            self.click(old, draw);
            let key = |key, modifiers| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            self.frame(vec![key(egui::Key::A, Modifiers::COMMAND)], Modifiers::COMMAND, draw);
            self.frame(vec![Event::Text(new.into())], Modifiers::NONE, draw);
        }

        pub fn enter(&mut self, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            let enter = Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![enter], Modifiers::NONE, draw);
            self.idle(draw);
        }

        pub fn wheel(&mut self, at: Pos2, up: bool, modifiers: Modifiers, draw: &mut dyn FnMut(&mut Ui, &mut Plan)) {
            let wheel = Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, if up { 1.0 } else { -1.0 }),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers,
            };
            self.frame(vec![Event::PointerMoved(at), wheel], modifiers, draw);
        }

        pub fn wait(&mut self, seconds: f64) {
            self.time += seconds;
        }
    }

    #[test]
    fn overlays_are_renamed_zoomed_to_and_removed_only_when_confirmed() {
        let mut plan = Plan::default();
        let points = vec![[41.0, -87.0], [41.1, -87.1]];
        let line = Shape::Line {
            name: "road".into(),
            points,
            alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        plan.add_overlay("Roads".into(), "C:\\maps/roads.kml".into(), vec![line]);
        plan.add_overlay("Void".into(), "void.kml".into(), Vec::new());
        let mut h = Hand::new(plan);
        let draw = &mut |ui: &mut Ui, p: &mut Plan| super::ui(ui, p);
        h.idle(draw);
        assert!(h.shows("1 line") && h.shows("nothing") && h.shows("roads.kml") && !h.shows("C:\\maps"));
        h.retype("Roads", "Main roads", draw);
        assert_eq!(h.plan.overlays[0].name, "Roads", "not while typing");
        h.enter(draw);
        assert_eq!(h.plan.overlays[0].name, "Main roads");
        let mut zooms: Vec<Pos2> = h.texts.iter().filter(|t| t.0 == "Zoom").map(|t| t.1.center()).collect();
        zooms.sort_by(|a, b| a.y.total_cmp(&b.y));
        h.click_at(zooms[1], draw);
        assert_eq!(h.plan.fit, None, "an empty overlay is nowhere");
        h.click_at(zooms[0], draw);
        assert_eq!(h.plan.fit.as_ref().map(Vec::len), Some(2));
        h.click("✕", draw);
        assert_eq!(h.plan.overlays.len(), 2);
        h.click("Remove?", draw);
        assert_eq!(h.plan.overlays.len(), 1);
    }
}
