//! The parameters the log recorded (src/logReview/LogParams.tsx), grouped by prefix
//! (src/vehicle/paramTree.ts), with the firmware's documentation when there is some. Read only:
//! the vehicle's values when it flew, not now; never converted.

use mcs_ui::tr;
use std::collections::{HashMap, HashSet};

use egui::{self, Color32, CursorIcon, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use mcs_dataflash::log::ReviewParam;
use mcs_param_docs::param_meta::MetaSet;

use super::Review;
use super::state::fmt_value;
use mcs_pages::params::natural;
use mcs_ui::draw::{Breaker, block, empty, line, line_count, line_height, put, search_box, span};
use mcs_ui::theme::{self, Theme};

const TREE: f32 = 200.0;
/// After each cell.
const GAP: f32 = 10.0;
const PAD: f32 = 8.0;
/// The description's least width.
const DESCRIPTION: f32 = 300.0;

/// Parameters sharing a prefix that ends in "_".
struct Group {
    /// "" for all.
    prefix: String,
    count: usize,
    children: Vec<Group>,
}

/// The groups under `prefix`: where at least two parameters share a longer one.
fn groups(names: &[&str], prefix: &str) -> Vec<Group> {
    let mut found: HashMap<&str, Vec<&str>> = HashMap::new();
    for n in names {
        let end = n.strip_prefix(prefix).and_then(|rest| rest.find('_'));
        if let Some(longer) = end.and_then(|i| n.get(..=prefix.len() + i)) {
            found.entry(longer).or_default().push(n);
        }
    }
    let mut out: Vec<Group> = found
        .into_iter()
        .filter(|(_, members)| members.len() >= 2)
        .map(|(p, members)| Group {
            prefix: p.into(),
            count: members.len(),
            children: groups(&members, p),
        })
        .collect();
    out.sort_by(|a, b| natural(&a.prefix, &b.prefix));
    out
}

/// A value with its documented meaning: "1 (Enabled)".
fn described(v: f64, values: &[(f64, String)]) -> String {
    let label = values.iter().find(|(n, _)| *n == v).map(|x| x.1.as_str());
    let shown = fmt_value(Some(v));
    label.filter(|l| !l.is_empty()).map_or(shown.clone(), |l| format!("{shown} ({l})"))
}

fn not_default(p: &ReviewParam) -> bool {
    p.default.is_some_and(|d| d != p.value)
}

/// What the rows depend on, besides the width.
#[derive(Clone, Default, PartialEq)]
struct Asked {
    log: u64,
    docs: bool,
    prefix: String,
    /// In capitals.
    filter: String,
    changed_only: bool,
}

struct Row {
    /// Of the log's parameters.
    param: usize,
    value: String,
    /// " (was 5)": it changed during the log.
    was: String,
    default: String,
    /// Broken into lines.
    description: String,
    top: f32,
    height: f32,
}

#[derive(Default)]
pub struct ParamsPanel {
    prefix: String,
    filter: String,
    changed_only: bool,
    all: Option<Group>,
    /// The log `all` is of.
    all_of: u64,
    /// Groups unfolded, besides All.
    open: HashSet<String>,
    all_folded: bool,
    rows: Vec<Row>,
    rows_of: Option<(Asked, f32, f32)>,
    /// Name, value, default and units.
    widths: [f32; 4],
}

impl ParamsPanel {
    pub fn ui(&mut self, ui: &mut Ui, r: &mut Review) {
        let t = theme::of(ui.ctx());
        let Some(s) = r.summary() else { return };
        if s.params.is_empty() {
            empty(ui, t, tr!("This log recorded no parameters."));
            return;
        }
        if self.all.is_none() || self.all_of != r.doc_id {
            let names: Vec<&str> = s.params.iter().map(|p| p.name.as_str()).collect();
            self.all_of = r.doc_id;
            self.all = Some(Group {
                prefix: String::new(),
                count: names.len(),
                children: groups(&names, ""),
            });
        }
        let whole = ui.available_rect_before_wrap();
        let (left, right) = whole.split_left_right_at_x(whole.left() + TREE.min(whole.width() / 2.0));
        ui.painter().vline(left.right() - 0.5, left.y_range(), Stroke::new(1.0, t.border));
        let part = |r: Rect| egui::UiBuilder::new().max_rect(r);
        ui.scope_builder(part(left.with_max_x(left.right() - 1.0)), |ui| self.tree(ui, t));
        ui.scope_builder(part(right), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(right));
            self.table(ui, t, r.doc_id, &s.params, r.docs.as_ref());
        });
    }

    fn tree(&mut self, ui: &mut Ui, t: Theme) {
        fn list<'a>(g: &'a Group, depth: usize, open: &dyn Fn(&str) -> bool, out: &mut Vec<(&'a Group, usize)>) {
            out.push((g, depth));
            if open(&g.prefix) {
                g.children.iter().for_each(|c| list(c, depth + 1, open, out));
            }
        }
        let Some(all) = &self.all else { return };
        let is_open = |p: &str| if p.is_empty() { !self.all_folded } else { self.open.contains(p) };
        let mut shown = Vec::new();
        list(all, 0, &is_open, &mut shown);
        let row = line_height(t.font_size) + 4.0;
        let (mut chosen, mut folded) = (None, None);
        let scroll = egui::ScrollArea::vertical().id_salt("groups").auto_shrink(false);
        scroll.show_rows(ui, row, shown.len(), |ui, range| {
            for (g, depth) in shown.get(range).unwrap_or_default() {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if g.prefix == self.prefix {
                    ui.painter().rect_filled(rect, 0.0, t.accent_dim);
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 0.0, t.hover());
                }
                let x = rect.left() + 6.0 + *depth as f32 * 12.0;
                if !g.children.is_empty() {
                    let at = Rect::from_min_max(pos2(x - 4.0, rect.top()), pos2(x + 13.0, rect.bottom()));
                    let caret = ui.interact(at, response.id.with("caret"), Sense::click());
                    let text = if is_open(&g.prefix) { "▾" } else { "▸" };
                    put(ui, rect, x, line(ui, text, FontId::proportional(t.font_size), t.text_muted, 12.0));
                    if caret.clicked() {
                        folded = Some(g.prefix.clone());
                    }
                }
                let name = if g.prefix.is_empty() {
                    tr!("all parameters" => "All")
                } else {
                    g.prefix.trim_end_matches('_')
                };
                let x = x + 16.0;
                let name = line(ui, name, FontId::proportional(t.font_size), t.text, rect.right() - x);
                let after = x + name.size().x + 6.0;
                put(ui, rect, x, name);
                let count = line(ui, &g.count.to_string(), FontId::proportional(11.0), t.text_muted, rect.right() - after);
                put(ui, rect, after, count);
                if response.clicked() {
                    chosen = Some(g.prefix.clone());
                }
            }
        });
        if let Some(p) = folded {
            if p.is_empty() {
                self.all_folded = !self.all_folded;
            } else if !self.open.remove(&p) {
                self.open.insert(p);
            }
        }
        if let Some(p) = chosen {
            self.prefix = p;
        }
    }

    fn table(&mut self, ui: &mut Ui, t: Theme, log: u64, params: &[ReviewParam], docs: Option<&MetaSet>) {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let width = (ui.available_width() - 300.0).clamp(60.0, 170.0);
                search_box(ui, &mut self.filter, tr!("placeholder: filter parameters by name" => "Filter"), width);
                ui.checkbox(&mut self.changed_only, tr!("Not default or changed in flight"));
                let asked = Asked {
                    log,
                    docs: docs.is_some(),
                    prefix: self.prefix.clone(),
                    filter: self.filter.trim().to_uppercase(),
                    changed_only: self.changed_only,
                };
                // The scroll bar lies over the table, so its width is known here.
                let width = ui.max_rect().width();
                if self.rows_of.as_ref().is_none_or(|of| (&of.0, of.1, of.2) != (&asked, width, t.font_size)) {
                    self.lay_out(ui, t, params, docs, &asked, width);
                    self.rows_of = Some((asked, width, t.font_size));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let count = tr!("{shownCount} of {totalCount}", shownCount = self.rows.len(), totalCount = params.len());
                    ui.add(egui::Label::new(RichText::new(count).color(t.text_muted)).truncate());
                });
            });
        });
        let scroll = egui::ScrollArea::both().id_salt("log parameters").auto_shrink(false);
        scroll.show_viewport(ui, |ui, view| self.draw_table(ui, t, params, docs, view));
    }

    fn lay_out(&mut self, ui: &Ui, t: Theme, params: &[ReviewParam], docs: Option<&MetaSet>, asked: &Asked, width: f32) {
        let passes = |p: &ReviewParam| {
            p.name.starts_with(&asked.prefix) && p.name.contains(&asked.filter) && (!asked.changed_only || p.first.is_some() || not_default(p))
        };
        let mut shown: Vec<_> = params.iter().enumerate().filter(|(_, p)| passes(p)).collect();
        shown.sort_by(|a, b| natural(&a.1.name, &b.1.name));
        let b = Breaker::new(ui, FontId::proportional(t.font_size));
        self.widths = [
            tr!("table column: parameter name" => "Name"),
            tr!("table column" => "Value"),
            tr!("table column: default value" => "Default"),
            tr!("table column" => "Units"),
        ]
        .map(|s| b.width(s));
        self.rows.clear();
        for (param, p) in shown {
            let meta = docs.and_then(|d| d.params.get(&p.name));
            let row = Row {
                param,
                value: described(p.value, meta.map_or(&[], |m| &m.values)),
                was: p
                    .first
                    .map_or(String::new(), |v| format!(" {}", tr!("(was {first})", first = fmt_value(Some(v))))),
                default: p.default.map_or(String::new(), |v| fmt_value(Some(v))),
                description: String::new(),
                top: 0.0,
                height: 0.0,
            };
            let units = meta.map_or("", |m| &m.units);
            let cells = [b.width(&p.name), b.width(&row.value) + b.width(&row.was), b.width(&row.default), b.width(units)];
            for (w, cell) in self.widths.iter_mut().zip(cells) {
                *w = w.max(cell);
            }
            self.rows.push(row);
        }
        self.widths = self.widths.map(|w| w.ceil() + GAP);
        let room = (width - self.widths.iter().sum::<f32>() - GAP).max(DESCRIPTION);
        let mut top = self.head(t);
        for row in &mut self.rows {
            let meta = docs.and_then(|d| d.params.get(&params.get(row.param)?.name));
            row.description = b.broken(meta.map_or("", |m| &m.description), room);
            row.top = top;
            row.height = line_count(&row.description) as f32 * line_height(t.font_size) + 5.0;
            top += row.height;
        }
    }

    /// The height of the column names, with the space over them.
    fn head(&self, t: Theme) -> f32 {
        line_height(t.font_size) + 9.0
    }

    fn draw_table(&self, ui: &mut Ui, t: Theme, params: &[ReviewParam], docs: Option<&MetaSet>, view: Rect) {
        let fixed: f32 = self.widths.iter().sum();
        let width = (fixed + DESCRIPTION + GAP + 2.0 * PAD).max(ui.max_rect().width());
        ui.set_min_size(vec2(width, self.rows.last().map_or(self.head(t), |r| r.top + r.height)));
        let at = ui.min_rect().min;
        let left = at.x + PAD;
        let font = FontId::proportional(t.font_size);
        let [name, value, default, units] = self.widths;
        let mut x = [left, name, value, default, units];
        let mut end = 0.0;
        for x in &mut x {
            end += *x;
            *x = end;
        }
        let cell = |r: Rect, x: f32, text: &str, color: Color32| {
            let g = line(ui, text, font.clone(), color, f32::INFINITY);
            let end = x + g.size().x;
            put(ui, r.translate(vec2(0.0, -0.5)), x, g);
            end
        };
        let rule = |r: Rect| {
            let across = egui::Rangef::new(left, at.x + width - PAD);
            ui.painter().hline(across, r.bottom() - 0.5, Stroke::new(1.0, t.row_line));
        };
        let head = span(at, width, 4.0, self.head(t) - 4.0);
        rule(head);
        for (x, name) in x.into_iter().zip([
            tr!("table column: parameter name" => "Name"),
            tr!("table column" => "Value"),
            tr!("table column: default value" => "Default"),
            tr!("table column" => "Units"),
            tr!("table column" => "Description"),
        ]) {
            cell(head, x, name, t.text_muted);
        }
        let from = self.rows.partition_point(|r| r.top + r.height < view.top());
        for row in self.rows.iter().skip(from).take_while(|r| r.top <= view.bottom()) {
            let Some(p) = params.get(row.param) else { continue };
            let meta = docs.and_then(|d| d.params.get(&p.name));
            let r = span(at, width, row.top, row.height);
            rule(r);
            let end = cell(r, x[0], &p.name, if not_default(p) { t.accent } else { t.text });
            if let Some(m) = meta.filter(|m| !m.display_name.is_empty()) {
                let name = r.with_min_x(x[0]).with_max_x(end);
                ui.interact(name, ui.scope_id().with((row.param, "name")), Sense::hover())
                    .on_hover_text(&m.display_name);
            }
            let end = cell(r, x[1], &row.value, t.text);
            if !row.was.is_empty() {
                let g = line(ui, &row.was, font.clone(), t.warn, f32::INFINITY);
                let was = r.with_min_x(end).with_max_x(end + g.size().x);
                put(ui, r.translate(vec2(0.0, -0.5)), end, g);
                ui.interact(was, ui.scope_id().with((row.param, "was")), Sense::hover())
                    .on_hover_text(tr!("Changed during the log"));
            }
            cell(r, x[2], &row.default, t.text);
            cell(r, x[3], meta.map_or("", |m| &m.units), t.text);
            if !row.description.is_empty() {
                let g = block(ui, &row.description, font.clone(), t.text_muted);
                ui.painter().galley(pos2(x[4], r.top() + 2.0), g, t.text_muted);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::PointerButton::Primary;

    use super::super::testing::open_log;
    use super::*;
    use mcs_ui::draw::testing::Hand;

    #[test]
    fn grouped_by_prefix_where_two_share_it() {
        let names = [
            "SERVO1_MIN",
            "SERVO1_MAX",
            "SERVO10_MIN",
            "SERVO10_MAX",
            "SERVO2_MIN",
            "SERVO_RATE",
            "WP_RADIUS",
            "ARMING",
        ];
        let g = groups(&names, "");
        let shown: Vec<_> = g.iter().map(|g| (g.prefix.as_str(), g.count)).collect();
        assert_eq!(shown, [("SERVO1_", 2), ("SERVO10_", 2)]);
        let deep = groups(&["A_B_C", "A_B_D", "A_E"], "");
        assert_eq!((deep[0].count, deep[0].children[0].prefix.as_str(), deep[0].children[0].count), (3, "A_B_", 2));
    }

    #[test]
    fn values_as_recorded() {
        let values = [(0.0, "Disabled".to_string()), (1.0, "Enabled".into())];
        assert_eq!(
            [described(1.0, &values), described(2.0, &values), described(0.25, &[])],
            ["1 (Enabled)", "2", "0.25"]
        );
    }

    #[test]
    fn a_group_a_filter_and_only_what_was_changed() {
        let mut hand = Hand::new(1000.0, 600.0);
        let mut r = open_log("params", &hand.ctx);
        if let Some(d) = &mut r.doc {
            d.summary.params.iter_mut().find(|p| p.name == "SERVO1_MIN").unwrap().first = Some(1000.0);
        }
        let mut params = ParamsPanel::default();
        let panel = &mut |ui: &mut Ui| params.ui(ui, &mut r);
        hand.frame(Vec::new(), panel);
        assert!(hand.shows("10 of 10") && hand.shows("SERVO1_MIN") && hand.shows(" (was 1000)"));
        hand.click("SERVO1", Primary, panel);
        assert!(hand.shows("3 of 10") && !hand.shows("WP_RADIUS"));
        hand.click("Not default or changed in flight", Primary, panel);
        assert!(hand.shows("1 of 10") && hand.shows("SERVO1_MIN"));
        hand.click("All", Primary, panel);
        assert!(hand.shows("6 of 10") && !hand.shows("ARMING_REQUIRE"));
        hand.click("Filter", Primary, panel);
        hand.write("speed_m", panel);
        assert!(hand.shows("2 of 10") && hand.shows("AIRSPEED_MAX"));
        // The caret folds; it doesn't choose.
        hand.click("▾", Primary, panel);
        assert!(!hand.shows("SERVO1") && hand.shows("2 of 10"));
    }
}
