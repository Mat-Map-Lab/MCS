//! The log's messages (each instance apart: GPS[0], GPS[1]) and their number fields, beside the
//! graph (src/logReview/LogFields.tsx). A click plots a field on the left axis, a right-click on
//! the right; again on the same axis: off.

use mcs_ui::tr;
use std::collections::HashSet;

use egui::{self, CursorIcon, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::search::{self, MessageHit};
use super::state::{Axis, Graph, count};
use super::{Review, line_color};
use mcs_ui::draw::{Breaker, block, empty, line, line_count, line_height, put, search_box, span};
use mcs_ui::theme::{self, Theme};

const PAD: f32 = 8.0;
const GAP: f32 = 6.0;
/// Where a message's name starts, after its caret.
const NAME: f32 = PAD + 10.0 + GAP;
/// Where a field's swatch and name start.
const SWATCH: f32 = 24.0;
const FIELD: f32 = SWATCH + 10.0 + GAP;
const AXIS: f32 = 12.0;

#[derive(Default)]
pub struct Fields {
    filter: String,
    open: HashSet<String>,
    hits: Vec<MessageHit>,
    /// The log, whether its documentation was there, and the words searched for.
    hits_of: Option<(u64, bool, String)>,
    rows: Vec<Row>,
    /// The width and text size the rows were made for.
    rows_of: Option<(f32, f32)>,
}

struct Row {
    /// Of `hits`.
    hit: usize,
    /// Of the hit's; none: the message itself.
    field: Option<usize>,
    /// What the field is, when that is why it was found; broken into lines.
    doc: String,
    top: f32,
    height: f32,
}

enum Clicked {
    Message(String),
    Field(String, Axis),
}

impl Fields {
    pub fn ui(&mut self, ui: &mut Ui, r: &Review, g: &mut Graph) {
        let t = theme::of(ui.ctx());
        egui::Frame::new().inner_margin(6.0).show(ui, |ui| {
            let width = ui.available_width();
            search_box(ui, &mut self.filter, tr!("Search (GPS.Alt, altitude, elevator…)"), width)
                .on_hover_text(tr!("Names, units and what each field is; typos and abbreviations are fine"));
        });
        let hint = tr!("Click: left axis · right-click: right axis");
        let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 19.0), Sense::hover());
        let hint = line(ui, hint, FontId::proportional(11.0), t.text_muted, at.width() - 2.0 * PAD);
        ui.painter().galley(at.min + vec2(PAD, 0.0), hint, t.text_muted);

        self.search(r);
        if self.hits.is_empty() {
            empty(ui, t, tr!("No field matches."));
            return;
        }
        let list = egui::ScrollArea::vertical().id_salt("log fields").auto_shrink(false);
        let clicked = list.show_viewport(ui, |ui, view| {
            self.lay_out(ui, t, r);
            self.draw(ui, t, r, g, view)
        });
        match clicked.inner {
            Some(Clicked::Message(name)) => {
                if !self.open.remove(&name) {
                    self.open.insert(name);
                }
                self.rows_of = None;
                ui.request_repaint();
            }
            Some(Clicked::Field(id, axis)) => g.toggle_plot(r, &id, axis),
            None => {}
        }
    }

    fn search(&mut self, r: &Review) {
        let query = self.filter.trim();
        let same = |of: &(u64, bool, String)| (of.0, of.1, of.2.as_str()) == (r.doc_id, r.field_docs.is_some(), query);
        if self.hits_of.as_ref().is_some_and(same) {
            return;
        }
        let messages = r.summary().map_or(&[][..], |s| &s.messages);
        self.hits = search::search(messages, r.field_docs.as_ref(), query);
        self.hits_of = Some((r.doc_id, r.field_docs.is_some(), query.into()));
        self.rows_of = None;
    }

    fn lay_out(&mut self, ui: &Ui, t: Theme, r: &Review) {
        let width = ui.max_rect().width();
        if self.rows_of == Some((width, t.font_size)) {
            return;
        }
        self.rows_of = Some((width, t.font_size));
        self.rows.clear();
        let Some(s) = r.summary() else { return };
        let all = !self.filter.trim().is_empty();
        let small = Breaker::new(ui, FontId::proportional(11.0));
        let normal = line_height(t.font_size) + 4.0;
        let mut top = 0.0;
        for (hit, h) in self.hits.iter().enumerate() {
            let Some(m) = s.messages.get(h.message) else { continue };
            let mut add = |field, doc: String| {
                let more = if doc.is_empty() { 0 } else { line_count(&doc) };
                let height = normal + more as f32 * line_height(11.0);
                self.rows.push(Row { hit, field, doc, top, height });
                top += height;
            };
            add(None, String::new());
            if !all && !self.open.contains(&m.name) {
                continue;
            }
            for (i, f) in h.fields.iter().enumerate() {
                let what = r.field_docs.as_ref().filter(|_| all && f.by_doc);
                let what = what.and_then(|d| d.messages.get(&m.kind)?.fields.get(&m.fields.get(f.field)?.name));
                add(Some(i), what.map_or(String::new(), |d| small.broken(d, width - FIELD - GAP - AXIS - PAD)));
            }
        }
    }

    fn draw(&self, ui: &mut Ui, t: Theme, r: &Review, graph: &Graph, view: Rect) -> Option<Clicked> {
        ui.set_min_height(self.rows.last().map_or(0.0, |r| r.top + r.height) + 8.0);
        let messages = &r.summary()?.messages;
        let (at, width) = (ui.max_rect().min, ui.max_rect().width());
        let from = self.rows.partition_point(|r| r.top + r.height < view.top());
        let mut clicked = None;
        for (i, row) in self.rows.iter().enumerate().skip(from) {
            if row.top > view.bottom() {
                break;
            }
            let hit = self.hits.get(row.hit).and_then(|h| Some((h, messages.get(h.message)?)));
            let Some((h, m)) = hit else { continue };
            let rect = span(at, width, row.top, row.height);
            let response = ui.interact(rect, ui.scope_id().with(i), Sense::click());
            let response = response.on_hover_cursor(CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, t.hover());
            }
            let doc = r.field_docs.as_ref().and_then(|d| d.messages.get(&m.kind));
            let Some(f) = row.field else {
                let open = self.rows.get(i + 1).is_some_and(|r| r.field.is_some());
                message_row(ui, t, rect, &m.name, open);
                let plotted = |p: &&super::state::Plotted| {
                    let (message, field) = p.id.rsplit_once('.').unwrap_or_default();
                    message == m.name && h.fields.iter().filter_map(|f| m.fields.get(f.field)).any(|f| f.name == field)
                };
                let plotted = graph.plotted.iter().filter(plotted).count();
                if plotted > 0 {
                    let g = line(ui, &plotted.to_string(), FontId::proportional(11.0), t.accent, 40.0);
                    put(ui, rect, rect.right() - PAD - g.size().x, g);
                }
                if response.clicked() {
                    clicked = Some(Clicked::Message(m.name.clone()));
                }
                response.on_hover_ui(|ui| {
                    if let Some(d) = doc.filter(|d| !d.description.is_empty()) {
                        ui.label(&d.description);
                    }
                    ui.label(format!("{} message{}", count(m.count), if m.count == 1 { "" } else { "s" }));
                });
                continue;
            };
            let Some(f) = h.fields.get(f).and_then(|f| m.fields.get(f.field)) else {
                continue;
            };
            let id = format!("{}.{}", m.name, f.name);
            let unit = f.unit.as_deref().unwrap_or("");
            let plotted = graph.plotted.iter().find(|p| p.id == id);
            let swatch = Rect::from_center_size(pos2(rect.left() + SWATCH + 5.0, rect.center().y.round()), vec2(10.0, 10.0));
            let color = plotted.map_or(egui::Color32::TRANSPARENT, |p| line_color(&t, p.color));
            ui.painter().rect(swatch, 2.0, color, Stroke::new(1.0, t.row_line), StrokeKind::Inside);
            let font = if plotted.is_some() {
                theme::semibold(t.font_size)
            } else {
                FontId::proportional(t.font_size)
            };
            let room = width - FIELD - GAP - AXIS - PAD;
            let first = span(rect.min, width, 2.0, line_height(t.font_size));
            let name = line(ui, &f.name, font, t.text, room);
            let x = rect.left() + FIELD;
            let after = name.size().x + GAP;
            put(ui, first, x, name);
            if !unit.is_empty() {
                put(ui, first, x + after, line(ui, unit, FontId::proportional(11.0), t.text_muted, room - after));
            }
            if !row.doc.is_empty() {
                let g = block(ui, &row.doc, FontId::proportional(11.0), t.text_muted);
                ui.painter().galley(pos2(x, first.bottom()), g, t.text_muted);
            }
            if let Some(p) = plotted {
                let tag = if p.axis == Axis::Left { "L" } else { "R" };
                put(
                    ui,
                    rect,
                    rect.right() - PAD - AXIS,
                    line(ui, tag, FontId::proportional(11.0), t.text_muted, AXIS),
                );
            }
            if response.clicked() {
                clicked = Some(Clicked::Field(id.clone(), Axis::Left));
            } else if response.secondary_clicked() {
                clicked = Some(Clicked::Field(id.clone(), Axis::Right));
            }
            response.on_hover_ui(|ui| {
                let what = doc.and_then(|d| d.fields.get(&f.name)).filter(|d| !d.is_empty());
                let unit = if unit.is_empty() { String::new() } else { format!(" ({unit})") };
                ui.label(format!("{id}{unit}{}", what.map_or(String::new(), |d| format!(": {d}"))));
                ui.label(tr!("Click for the left axis, right-click for the right"));
            });
        }
        clicked
    }
}

fn message_row(ui: &Ui, t: Theme, r: Rect, name: &str, open: bool) {
    let caret = if open { "▾" } else { "▸" };
    put(ui, r, r.left() + PAD, line(ui, caret, FontId::proportional(t.font_size), t.text_muted, 12.0));
    let room = r.width() - NAME - PAD - 20.0;
    put(ui, r, r.left() + NAME, line(ui, name, theme::semibold(t.font_size), t.text, room));
}

#[cfg(test)]
mod tests {
    use egui::PointerButton::{Primary, Secondary};

    use super::super::testing::open_log;
    use super::*;
    use mcs_ui::draw::testing::Hand;

    #[test]
    fn clicks_plot_on_the_left_or_the_right_and_take_off() {
        let mut hand = Hand::new(240.0, 700.0);
        let mut r = open_log("fields", &hand.ctx);
        let mut fields = Fields::default();
        let id = (mcs_pages::screen::Screen::Review, String::new());
        let panel = &mut |ui: &mut Ui| r.with_graph(&id, |r, g| fields.ui(ui, r, g));
        hand.frame(Vec::new(), panel);
        assert!(hand.shows("ATT") && !hand.shows("DesRoll"));
        hand.click("ATT", Primary, panel);
        assert!(hand.shows("DesRoll") && !hand.shows("L"));
        hand.click("DesRoll", Primary, panel);
        assert!(hand.shows("L") && hand.shows("1"), "its axis, and how many of ATT are plotted");
        hand.click("DesRoll", Secondary, panel);
        assert!(hand.shows("R") && !hand.shows("L"));
        hand.click("Pitch", Primary, panel);
        assert!(hand.shows("2"));
        hand.click("DesRoll", Secondary, panel);
        assert!(!hand.shows("R") && hand.shows("L"));
        hand.click("ATT", Primary, panel);
        assert!(!hand.shows("DesRoll"));
        // What is found is shown without opening its message.
        hand.click("Search (GPS.Alt, altitude, elevator…)", Primary, panel);
        hand.write("gpsalt", panel);
        assert!(hand.shows("GPS[0]") && hand.shows("Alt") && !hand.shows("ATT"));
        hand.click("✕", Primary, panel);
        assert!(hand.shows("ATT"));
        hand.write("zzzz", panel);
        assert!(hand.shows("No field matches."));
        let plotted = r.with_graph(&id, |_, g| g.plotted.iter().map(|p| (p.id.clone(), p.axis)).collect::<Vec<_>>());
        assert_eq!(plotted, [("ATT.Pitch".to_string(), Axis::Left)]);
    }
}
