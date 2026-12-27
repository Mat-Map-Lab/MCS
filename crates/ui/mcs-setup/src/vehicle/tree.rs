//! VEHICLE > Full Parameter Tree, and the Parameters panel (src/vehicle/FullParamTree.tsx): the
//! prefixes at the left, the parameters of the chosen one at the right. Edits wait for Write.

use mcs_ui::tr;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use egui::{self, Align, Button, FontId, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use mcs_vehicle::modes::Firmware;

use super::grid::{self, Grid};
use super::names::{self, Node};
use mcs_pages::params::{CompareRow, FAVORITES, GROUPS, Params, View, groups, number};
use mcs_platform::settings::Key;
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

/// As the user dragged it; None: as wide as its names.
const TREE_WIDTH: Key<Option<f32>> = Key::new("params.treeWidth", || None);
const TREE_ROW: f32 = 20.0;

/// What the list shows.
#[derive(Clone, PartialEq, Debug)]
enum Pick {
    /// "" is everything.
    Prefix(String),
    Favorites,
    Group(usize),
}

#[derive(Clone, PartialEq)]
struct Filter {
    search: String,
    modified: bool,
    non_default: bool,
    favorites: bool,
    pick: Pick,
}

/// Kept while other screens are shown; the first panel's is the page's.
pub struct ParamTree {
    filter: Filter,
    /// Of this list.
    names: Option<(u64, Node)>,
    open: BTreeSet<String>,
    rows: Vec<String>,
    /// What the rows were chosen by.
    rows_of: Option<(u64, Filter, Vec<String>, Vec<String>)>,
    selected: Option<String>,
    renaming: Option<Rename>,
    found: Arc<Mutex<Option<Compare>>>,
    compare: Option<Compare>,
    /// How wide the prefixes are: this copy's setting.
    width: Key<Option<f32>>,
}

/// A name being typed.
pub struct Rename {
    pub group: usize,
    pub text: String,
    started: bool,
}

impl Rename {
    pub fn new(group: usize) -> Self {
        let text = GROUPS.get().get(group).map(|g| g.name.clone()).unwrap_or_default();
        Self { group, text, started: false }
    }

    /// True when it is over (Enter or leaving it keeps the name, Esc doesn't).
    pub fn ui(&mut self, ui: &mut Ui, width: f32) -> bool {
        let r = ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(width).char_limit(40));
        if !std::mem::replace(&mut self.started, true) {
            r.request_focus();
        }
        if r.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            groups::rename(self.group, &self.text);
        }
        r.lost_focus()
    }
}

struct Compare {
    rows: Vec<CompareRow>,
    /// The list compared with: another vehicle's, or read again, it no longer counts.
    of: u64,
    take: BTreeSet<usize>,
}

impl Default for ParamTree {
    fn default() -> Self {
        Self {
            filter: Filter {
                search: String::new(),
                modified: false,
                non_default: false,
                favorites: false,
                pick: Pick::Prefix(String::new()),
            },
            names: None,
            open: BTreeSet::from([String::new()]),
            rows: Vec::new(),
            rows_of: None,
            selected: None,
            renaming: None,
            found: Arc::default(),
            compare: None,
            width: TREE_WIDTH,
        }
    }
}

pub fn separator(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(5.0, 20.0), Sense::hover());
    let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
    ui.painter().vline(r.center().x, r.y_range(), line);
}

/// ⇪ Write Params (n), as wide with any count.
pub fn write_button(ui: &mut Ui, params: &Params, p: &View, hint: &str) {
    let t = theme::of(ui.ctx());
    let text = match p.pending.len() {
        0 => tr!("⇪ Write Params").to_string(),
        n => tr!("⇪ Write Params ({pendingCount})", pendingCount = n),
    };
    let watches = mcs_vehicle::page_link::only_watches();
    let hint = if watches { mcs_pages::WATCHES.tr() } else { hint };
    let on = p.from_link() && !p.pending.is_empty() && p.writing.is_none() && !watches;
    let b = theme::colored(&text, t.accent_dim, t.accent).min_size(vec2(156.0, 26.0));
    if ui.add_enabled(on, b).on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
        params.ask_write_pending();
    }
}

fn line_under(ui: &Ui) {
    let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
    ui.painter().hline(ui.max_rect().x_range(), ui.min_rect().bottom() + 0.5, line);
}

impl ParamTree {
    /// `copy`: of the panel; the page is the first.
    pub fn ui(&mut self, ui: &mut Ui, params: &Params, p: &View, copy: &str) {
        self.width = TREE_WIDTH.at(copy);
        if let Some(found) = self.found.lock().unwrap_or_else(PoisonError::into_inner).take() {
            self.compare = Some(found);
        }
        if self.compare.take_if(|c| c.of != p.list.generation).is_some() {
            toast::warn(ui.ctx(), tr!("The parameter list changed: compare the file again."));
        }
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| self.toolbar(ui, params, p));
        });
        line_under(ui);
        egui::Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
            ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
            status(ui, params, p);
        });
        line_under(ui);
        ui.add_space(1.0);
        self.sort(p);
        let top = self.choose(p);
        let t = theme::of(ui.ctx());
        let all = ui.available_rect_before_wrap();
        let width = self.tree(ui, &t, all);
        let right = all.with_min_x(all.left() + width + 5.0);
        ui.scope_builder(UiBuilder::new().id_salt("right").max_rect(right), |ui| {
            let (list, below) = grid::with_detail(ui);
            ui.scope_builder(UiBuilder::new().id_salt("list").max_rect(list), |ui| {
                let g = Grid {
                    params,
                    p,
                    rows: &self.rows,
                    selected: &mut self.selected,
                    empty: tr!("No parameters match."),
                    top,
                };
                g.ui(ui);
            });
            grid::detail(ui, below, params, p, self.selected.as_deref());
        });
        self.compare(ui, params);
    }

    fn toolbar(&mut self, ui: &mut Ui, params: &Params, p: &View) {
        let t = theme::of(ui.ctx());
        let size = vec2(0.0, 26.0);
        let busy = p.writing.is_some();
        ui.spacing_mut().interact_size.y = 26.0;
        if p.loading.is_some() {
            let b = Button::new(tr!("Cancel")).min_size(vec2(126.0, 26.0));
            if ui.add(b).on_hover_text(tr!("Stop reading; the parameters shown stay as they are")).clicked() {
                params.cancel_reading();
            }
        } else {
            let hint = match &p.picked {
                Some((_, name)) => tr!(
                    "Read all parameters from {pickedName} (picked in the vehicle list, top right)",
                    pickedName = name
                ),
                None => tr!("Read all parameters from the vehicle").into(),
            };
            let b = theme::colored(tr!("⟳ Refresh Params"), t.danger_dim, t.danger).min_size(vec2(126.0, 26.0));
            if ui.add_enabled(p.can_read() && !busy, b).on_hover_text(hint).clicked() {
                params.ask_refresh();
            }
        }
        write_button(ui, params, p, tr!("Write the highlighted changes to the vehicle"));
        let button = |ui: &mut Ui, on: bool, name: &str, hint: &str| ui.add_enabled(on, Button::new(name).min_size(size)).on_hover_text(hint).clicked();
        if button(
            ui,
            !p.pending.is_empty() && !busy,
            tr!("discard parameter changes" => "Discard"),
            tr!("Forget all unwritten changes"),
        ) {
            params.discard_all();
        }
        separator(ui);
        let any = !p.list.params.is_empty();
        if button(ui, !busy, tr!("Load from file"), tr!("Load a .param file (its values become changes to write)")) {
            params.ask_load();
        }
        if button(ui, any && !busy, tr!("Save to file"), tr!("Save the shown values to a .param file")) {
            params.ask_save();
        }
        if button(
            ui,
            any && !busy,
            tr!("Compare Params"),
            tr!("Compare with a .param file and pick values to take"),
        ) {
            let found = self.found.clone();
            params.ask_compare(move |rows, of| {
                let take = known(&rows);
                *found.lock().unwrap_or_else(PoisonError::into_inner) = Some(Compare { rows, of, take });
            });
        }
        let hint = tr!("Save to the autopilot's permanent storage (ArduPilot already does this on every write)");
        if button(ui, p.from_link() && !busy, tr!("Commit Params"), hint) {
            params.commit();
        }
        separator(ui);
        let f = &mut self.filter;
        let search = egui::TextEdit::singleline(&mut f.search)
            .hint_text(tr!("Search name or description…"))
            .desired_width(230.0);
        ui.add(search.align(egui::Align2::LEFT_CENTER).min_size(vec2(0.0, 26.0)));
        ui.checkbox(&mut f.modified, tr!("Modified"))
            .on_hover_text(tr!("Only parameters with unwritten changes"));
        let hint = if p.list.has_defaults {
            tr!("Only parameters that differ from the firmware default")
        } else {
            f.non_default = false;
            tr!("Defaults are only known when read over MAVFTP (ArduPilot)")
        };
        let r = ui.add_enabled(p.list.has_defaults, egui::Checkbox::new(&mut f.non_default, tr!("Non-default")));
        r.on_hover_text(hint).on_disabled_hover_text(hint);
        ui.checkbox(&mut f.favorites, "★").on_hover_text(tr!("Only favorites (★)"));
    }

    /// The tree's names, of a new list.
    fn sort(&mut self, p: &View) {
        let of = p.list.generation;
        if self.names.as_ref().is_none_or(|n| n.0 != of) {
            let names: Vec<&str> = p.list.params.iter().map(|p| p.name.as_str()).collect();
            self.names = Some((of, names::tree(&names)));
        }
    }

    /// The rows, when something they depend on changed. True: another list, shown from its top.
    fn choose(&mut self, p: &View) -> bool {
        let favorites = FAVORITES.get();
        let group = match self.filter.pick {
            Pick::Group(i) => match GROUPS.get().get(i) {
                Some(g) => g.params.clone(),
                // It was deleted.
                None => {
                    self.filter.pick = Pick::Prefix(String::new());
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };
        let of = (p.revision, self.filter.clone(), favorites, group);
        if self.rows_of.as_ref() == Some(&of) {
            return false;
        }
        let (_, f, favorites, group) = &of;
        let q = f.search.trim().to_uppercase();
        let wanted = |x: &&mcs_pages::params::Param| {
            let favorite = || favorites.contains(&x.name);
            (match &f.pick {
                Pick::Prefix(prefix) => x.name.starts_with(prefix.as_str()),
                Pick::Favorites => favorite(),
                Pick::Group(_) => group.contains(&x.name),
            }) && (!f.modified || p.pending.contains_key(&x.name))
                && (!f.favorites || favorite())
                && (!f.non_default || x.default.is_some_and(|d| (x.value - d).abs() >= 1e-6))
                && (q.is_empty()
                    || x.name.contains(&q)
                    || p.meta(&x.name)
                        .is_some_and(|m| m.display_name.to_uppercase().contains(&q) || m.description.to_uppercase().contains(&q)))
        };
        let mut rows: Vec<String> = p.list.params.iter().filter(wanted).map(|x| x.name.clone()).collect();
        if matches!(f.pick, Pick::Group(_)) {
            rows.sort_by_key(|n| group.iter().position(|g| g == n));
        } else {
            rows.sort_by_key(|n| !favorites.contains(n));
        }
        let another = self.rows_of.as_ref().is_none_or(|o| o.1 != of.1) || rows.len() != self.rows.len();
        self.rows = rows;
        self.rows_of = Some(of);
        another
    }

    /// The prefixes; how wide they are.
    fn tree(&mut self, ui: &mut Ui, t: &Theme, all: Rect) -> f32 {
        let Some((_, root)) = &self.names else { return 0.0 };
        let groups = GROUPS.get();
        let favorites = FAVORITES.get().len();
        let mut rows = Vec::new();
        flatten(root, 0, &self.open, &mut rows);
        let font = FontId::proportional(12.0);
        let bar = ui.spacing().scroll.allocated_width();
        let set = self.width.get();
        let width = set.unwrap_or_else(|| {
            let wide = |text: &str| ui.painter().layout_no_wrap(text.into(), font.clone(), t.text).size().x;
            let named = groups.iter().map(|g| 6.0 + wide(&g.name));
            let deep = rows.iter().map(|(n, depth)| 6.0 + 14.0 * *depth as f32 + wide(n.label()));
            named.chain(deep).fold(60.0, f32::max) + 16.0 + 44.0 + bar
        });
        let width = width.clamp(80.0, (all.width() * 0.5).max(80.0));
        let nav = all.with_max_x(all.left() + width);
        ui.painter().rect_filled(nav.with_max_x(nav.right() + 5.0), 0.0, t.bg_panel);
        let (mut pick, mut toggle, mut rename) = (None, None, None);
        ui.scope_builder(UiBuilder::new().id_salt("tree").max_rect(nav), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            let on = self.filter.pick == Pick::Favorites;
            let r = tree_row(ui, t, 0, "★", tr!("Favorites"), favorites, on);
            if r.on_hover_text(tr!("Your favorite parameters (★)")).clicked() {
                pick = Some(Pick::Favorites);
            }
            let mut done = false;
            for (i, g) in groups.iter().enumerate() {
                if let Some(x) = self.renaming.as_mut().filter(|r| r.group == i) {
                    ui.horizontal(|ui| {
                        ui.add_space(22.0);
                        done = x.ui(ui, width - 60.0);
                    });
                    continue;
                }
                let on = self.filter.pick == Pick::Group(i);
                let r = tree_row(ui, t, 0, "▣", &g.name, g.params.len(), on);
                let r = r.on_hover_text(tr!("Your parameter group (right-click a parameter to add it). Double-click to rename."));
                if r.double_clicked() {
                    rename = Some(i);
                } else if r.clicked() {
                    pick = Some(Pick::Group(i));
                }
            }
            if done {
                self.renaming = None;
            }
            ui.add_space(4.0);
            let y = ui.cursor().top() - 0.5;
            ui.painter().hline(nav.x_range(), y, Stroke::new(1.0, t.border));
            ScrollArea::vertical()
                .id_salt("prefixes")
                .auto_shrink(false)
                .show_rows(ui, TREE_ROW, rows.len(), |ui, seen| {
                    for (n, depth) in rows.get(seen).unwrap_or_default() {
                        let mark = match (n.children.is_empty(), self.open.contains(&n.prefix)) {
                            (true, _) => "",
                            (_, true) => "▾",
                            _ => "▸",
                        };
                        let on = matches!(&self.filter.pick, Pick::Prefix(p) if *p == n.prefix);
                        let r = tree_row(ui, t, *depth, mark, n.label(), n.count, on);
                        if r.clicked() {
                            let at = r.interact_pointer_pos().map_or(f32::MAX, |p| p.x - r.rect.left());
                            if !n.children.is_empty() && at < 22.0 + 14.0 * *depth as f32 {
                                toggle = Some(n.prefix.clone());
                            } else {
                                pick = Some(Pick::Prefix(n.prefix.clone()));
                            }
                        }
                    }
                });
        });
        if let Some(i) = rename {
            self.renaming = Some(Rename::new(i));
        }
        if let Some(prefix) = toggle
            && !self.open.remove(&prefix)
        {
            self.open.insert(prefix);
        }
        if let Some(p) = pick {
            if let Pick::Prefix(prefix) = &p {
                self.open.insert(prefix.clone());
            }
            self.filter.pick = p;
        }

        let edge = Rect::from_min_max(pos2(nav.right(), all.top()), pos2(nav.right() + 5.0, all.bottom()));
        let r = ui.interact(edge, ui.scope_id().with("tree edge"), Sense::click_and_drag());
        if r.hovered() || r.dragged() {
            ui.painter().rect_filled(edge, 0.0, t.accent);
        } else {
            ui.painter().vline(edge.left() + 0.5, edge.y_range(), Stroke::new(1.0, t.border));
        }
        if r.double_clicked() {
            self.width.reset();
        } else if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            self.width.set(&Some((at.x - all.left()).round().clamp(80.0, 800.0)));
        }
        r.on_hover_cursor(egui::CursorIcon::ResizeColumn)
            .on_hover_text(tr!("Drag to resize · double-click to fit the names"));
        width
    }

    /// How a file differs; the ticked values become edits.
    fn compare(&mut self, ui: &Ui, params: &Params) {
        let Some(c) = &mut self.compare else { return };
        let t = theme::of(ui.ctx());
        let r = egui::Modal::new(ui.scope_id().with("compare")).show(ui.ctx(), |ui| {
            ui.set_width(540.0);
            let n = c.rows.len();
            let title = tr!("Compare Params: {n} difference" | "Compare Params: {n} differences" % n);
            ui.label(RichText::new(title).font(theme::bold(t.font_size)));
            ui.separator();
            if n == 0 {
                ui.weak(tr!("The file matches the shown values."));
            }
            let columns = [28.0, 250.0, 120.0, 120.0];
            let row = |ui: &mut Ui, cells: [&str; 3], font: &FontId, color| {
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                let mut x = r.left() + columns[0];
                for (text, w) in cells.into_iter().zip(&columns[1..]) {
                    ui.painter().text(pos2(x, r.center().y), egui::Align2::LEFT_CENTER, text, font.clone(), color);
                    x += w;
                }
                ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.row_line));
                response
            };
            ui.spacing_mut().item_spacing.y = 0.0;
            row(
                ui,
                [tr!("Name"), tr!("current value" => "Current"), tr!("value in the file" => "File")],
                &theme::bold(12.0),
                t.text_muted,
            );
            let most = ui.ctx().content_rect().height() * 0.6;
            ScrollArea::vertical().max_height(most).show_rows(ui, 24.0, n, |ui, seen| {
                for i in seen {
                    let Some(x) = c.rows.get(i) else { break };
                    let has = x.current.is_some();
                    let current = x.current.map_or(tr!("not on vehicle").into(), |v| number(v, false));
                    let color = if has { t.text } else { t.text_muted };
                    let r = row(ui, [&x.name, &current, &number(x.file, false)], &FontId::proportional(12.0), color);
                    let mut on = c.take.contains(&i);
                    let at = Rect::from_center_size(pos2(r.rect.left() + 12.0, r.rect.center().y), vec2(18.0, 18.0));
                    ui.add_enabled_ui(has, |ui| ui.put(at, egui::Checkbox::without_text(&mut on)));
                    if r.clicked() {
                        on = !on;
                    }
                    if has && on {
                        c.take.insert(i);
                    } else {
                        c.take.remove(&i);
                    }
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(tr!("select all" => "All")).clicked() {
                    c.take = known(&c.rows);
                }
                if ui.button(tr!("select none" => "None")).clicked() {
                    c.take.clear();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let k = c.take.len();
                    let text = tr!("Take {n} value from file" | "Take {n} values from file" % k);
                    let take = theme::colored(&text, t.accent_dim, t.accent).min_size(vec2(180.0, 26.0));
                    let take = ui.add_enabled(k > 0, take).clicked();
                    (take, ui.button(tr!("Cancel")).clicked())
                })
                .inner
            })
            .inner
        });
        if r.inner.0 {
            for x in c.take.iter().filter_map(|i| c.rows.get(*i)) {
                params.set_pending(&x.name, x.file);
            }
        }
        if r.inner.0 || r.inner.1 || r.should_close() {
            self.compare = None;
        }
    }
}

/// The places of the rows that this vehicle has.
fn known(rows: &[CompareRow]) -> BTreeSet<usize> {
    rows.iter().enumerate().filter(|(_, r)| r.current.is_some()).map(|(i, _)| i).collect()
}

fn flatten<'a>(n: &'a Node, depth: usize, open: &BTreeSet<String>, out: &mut Vec<(&'a Node, usize)>) {
    out.push((n, depth));
    if open.contains(&n.prefix) {
        for c in &n.children {
            flatten(c, depth + 1, open, out);
        }
    }
}

fn tree_row(ui: &mut Ui, t: &Theme, depth: usize, mark: &str, name: &str, count: usize, on: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), TREE_ROW), Sense::click());
    let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if on {
        paint.rect_filled(r, 0.0, t.accent.gamma_multiply(0.16));
    } else if response.hovered() {
        paint.rect_filled(r, 0.0, t.bg_raised);
    }
    let (left, y) = (r.left() + 6.0 + 14.0 * depth as f32, r.center().y);
    let font = FontId::proportional(12.0);
    paint.text(pos2(left + 6.0, y), egui::Align2::CENTER_CENTER, mark, font.clone(), t.text_muted);
    paint.text(pos2(left + 16.0, y), egui::Align2::LEFT_CENTER, name, font, t.text);
    let count = paint.layout_no_wrap(count.to_string(), FontId::proportional(11.0), t.text_muted);
    let at = pos2(r.right() - 8.0 - count.size().x, y - count.size().y / 2.0);
    if at.x > left + 16.0 {
        paint.galley(at, count, t.text_muted);
    }
    response
}

fn bar(ui: &mut Ui, done: usize, of: usize) {
    let t = theme::of(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(220.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 4.0, t.bg_input);
    let part = if of == 0 { 0.05 } else { (done as f32 / of as f32).min(1.0) };
    ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * part), 4.0, t.accent);
}

/// Where the list is from, what goes on, and which docs are shown.
fn status(ui: &mut Ui, params: &Params, p: &View) {
    let t = theme::of(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        let n = p.list.params.len();
        if let Some((done, of)) = p.loading {
            match of {
                0 => ui.label(tr!("Reading parameters…")),
                _ => ui.label(tr!("Reading parameters… {loadPercent}%", loadPercent = 100 * done / of)),
            };
            bar(ui, done, of);
        } else if let Some((done, of)) = p.writing {
            ui.label(tr!("Writing {writtenSoFar} / {writeTotal}", writtenSoFar = done, writeTotal = of));
            bar(ui, done, of);
        } else if n > 0 {
            let source = &p.list.source;
            let from = match (&p.list.component, p.list.of) {
                (Some(c), _) => tr!("{component} via {source}", component = c, source),
                (None, Some(c)) => tr!("vehicle {sysid} via {source}", sysid = c.sysid, source),
                (None, None) => source.clone(),
            };
            let all = tr!("{n} parameter" | "{n} parameters" % n).replace(&n.to_string(), &thousands(n));
            ui.label(format!("{all} · {from}"));
            if p.list.of.is_some() && !p.from_link() {
                let text = if p.on_this_link() {
                    tr!("not connected (values may be stale)")
                } else {
                    tr!("read on an earlier connection: Refresh Params (values may be stale)")
                };
                ui.colored_label(t.danger_text, format!("· {text}"));
            }
        } else if p.waiting_for_disarm.is_none() {
            ui.weak(if p.can_read() {
                tr!("No parameters read yet: Refresh Params.")
            } else {
                tr!("Connect a vehicle to read its parameters, or Load from file to view one offline.")
            });
        }
        if let Some(sysid) = p.waiting_for_disarm.filter(|_| p.loading.is_none()) {
            let text = tr!(
                "Vehicle {waitingFor} is armed: its parameters will be read when it disarms (Refresh Params reads them now)",
                waitingFor = sysid
            );
            ui.colored_label(t.warn, text);
        }
        if let Some(e) = &p.error {
            ui.colored_label(t.danger_text, format!("· {e}"));
        }
        let of = p.list.of.filter(|_| p.loading.is_none() && n > 0);
        let picked = p
            .picked
            .as_ref()
            .map(|(c, name)| (*c, tr!("{name} is picked: Refresh Params reads its parameters", name)));
        let picked = picked.or_else(|| {
            let v = p.shown.as_ref()?;
            let c = mcs_pages::params::Component {
                sysid: v.sysid,
                compid: v.compid,
            };
            Some((c, tr!("Vehicle {sysid} is picked: Refresh Params reads its parameters", sysid = v.sysid)))
        });
        if let (Some(of), Some((c, text))) = (of, picked)
            && of != c
        {
            ui.colored_label(t.warn, format!("· {text}"));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if p.list.of.is_none() && n > 0 {
                let kinds = [
                    (Firmware::ArduPlane, tr!("vehicle type" => "Plane")),
                    (Firmware::ArduCopter, tr!("vehicle type" => "Copter")),
                    (Firmware::ArduRover, tr!("vehicle type" => "Rover")),
                    (Firmware::ArduSub, tr!("vehicle type" => "Sub")),
                ];
                let now = p.docs().map(|d| d.firmware);
                let shown = kinds.iter().find(|k| Some(k.0) == now).map_or(tr!("Vehicle type…"), |k| k.1);
                let list = egui::ComboBox::from_id_salt("docs of").selected_text(shown).width(100.0);
                let r = list.show_ui(ui, |ui| {
                    for (fw, name) in kinds {
                        if ui.selectable_label(Some(fw) == now, name).clicked() {
                            params.load_docs(None, fw, None);
                        }
                    }
                });
                r.response.on_hover_text(tr!("Vehicle type for the parameter dictionary of this file"));
            }
            let docs = p.docs().map(mcs_pages::params::Docs::fit);
            let (text, hint, warn) = match (docs, &p.list.component, p.firmware()) {
                (_, Some(_), _) => (tr!("none for this component").into(), String::new(), false),
                (Some(f), ..) => (f.text, f.hint, f.warn),
                (None, _, Some(Firmware::Px4)) => (tr!("not available for PX4").into(), String::new(), false),
                _ => (tr!("loading / not available").into(), String::new(), false),
            };
            let color = if warn { t.warn } else { t.text_muted };
            let label = egui::Label::new(RichText::new(tr!("Parameter dictionary: {error}", error = text)).color(color)).truncate();
            let r = ui.add(label);
            if !hint.is_empty() {
                r.on_hover_text(hint);
            }
        });
    });
}

fn thousands(n: usize) -> String {
    if n < 1000 {
        return n.to_string();
    }
    format!("{},{:03}", n / 1000, n % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};
    use std::sync::Arc;

    struct Bench {
        ctx: Context,
        params: Params,
        tree: ParamTree,
        drawn: Vec<egui::epaint::ClippedShape>,
    }

    impl Bench {
        fn new(file: &str) -> Self {
            let ctx = Context::default();
            theme::set_fonts(&ctx);
            let hub = Arc::new(mcs_vehicle::hub::Hub::new(|_| {}));
            let params = Params::new(hub, mcs_pages::messages::Inbox::default(), &ctx);
            let path = std::env::temp_dir().join(format!("mcs-tree-{}.param", std::process::id()));
            std::fs::write(&path, file).unwrap();
            params.load_file(&path).unwrap();
            std::fs::remove_file(path).unwrap();
            Self {
                ctx,
                params,
                tree: ParamTree::default(),
                drawn: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 800.0))),
                events,
                ..Default::default()
            };
            let view = self.params.view();
            let mut out = self.ctx.clone().run_ui(input, |ui| self.tree.ui(ui, &self.params, &view, ""));
            out.textures_delta.clear();
            self.drawn = out.shapes;
        }

        /// Where this text is drawn in the last frame.
        fn at(&self, text: &str) -> egui::Pos2 {
            let found = self.drawn.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() / 2.0),
                _ => None,
            });
            found.unwrap_or_else(|| panic!("{text} isn't shown"))
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let button = PointerButton::Primary;
                let modifiers = Modifiers::NONE;
                self.frame(vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }]);
            }
            self.frame(vec![]);
        }
    }

    #[test]
    fn a_value_typed_waits_to_be_written() {
        let mut b = Bench::new("RTL_ALTITUDE,100\nRTL_RADIUS,0\nSERVO1_MIN,1100\n");
        b.frame(vec![]);
        b.frame(vec![]);
        assert_eq!(b.tree.rows.len(), 3);
        let row = b.at("RTL_ALTITUDE");
        b.click(row);
        assert_eq!(b.tree.selected.as_deref(), Some("RTL_ALTITUDE"));
        b.click(pos2(b.at("Value").x + 5.0, row.y));
        b.frame(vec![Event::Text("120".into())]);
        b.frame(vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        b.frame(vec![]);
        assert_eq!(b.params.view().pending.get("RTL_ALTITUDE"), Some(&120.0));

        b.tree.filter.modified = true;
        b.frame(vec![]);
        assert_eq!(b.tree.rows, ["RTL_ALTITUDE"]);
        b.tree.filter.modified = false;
        b.tree.filter.pick = Pick::Prefix("RTL_".into());
        b.tree.filter.search = "rad".into();
        b.frame(vec![]);
        assert_eq!(b.tree.rows, ["RTL_RADIUS"]);
    }
}
