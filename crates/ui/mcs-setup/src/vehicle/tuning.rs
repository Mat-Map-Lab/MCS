//! VEHICLE > Tuning (src/vehicle/Tuning.tsx, TuningPanels.tsx, PidLiveGraph.tsx): every PID loop
//! and the navigation, speed / height, position and pilot-feel settings on one page, in the order
//! ArduPilot's tuning guides take them. PID loops are grids (a row per axis, a column per term);
//! every value is written straight away. Above the sections, one live graph of a loop as the
//! vehicle runs it. The sections and the graph are also panels for any screen.

use mcs_ui::tr;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{self, Align, FontId, Frame, Layout, Margin, OpenUrl, RichText, Sense, Stroke, Ui, UiBuilder, vec2};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;

use super::kit::{self, Field, Runner};
use super::pid_loops::{self, Loop};
use super::tuning_layout::{self as layout, Section, Term};
use mcs_pages::graph::{self, Feed, Line, line_color};
use mcs_pages::params::{Params, View};
use mcs_pages::setup_screen::{Body, Cx};
use mcs_platform::settings::Key;
use mcs_ui::theme;

const MORE_TERMS: Key<bool> = Key::new("vehicleTuning.moreTerms", || false);
const TOGETHER: Key<bool> = Key::new("vehicleTuning.rollPitchTogether", || false);
const COLLAPSED: Key<Vec<String>> = Key::new("vehicleTuning.collapsed", Vec::new);
const GRAPH_OPEN: Key<bool> = Key::new("vehicleTuning.graph.open", || true);
const GRAPH_LOOP: Key<String> = Key::new("vehicleTuning.graph.loop", String::new);
const GRAPH_WINDOW: Key<u32> = Key::new("vehicleTuning.graph.window", || 10);
/// Asked of the vehicle while the graph shows: its own rate for PID_TUNING may be slow, or none.
const GRAPH_RATE: Key<u16> = Key::new("vehicleTuning.graph.rate", || 10);
/// Of each PID Tuning panel.
const SECTION: Key<String> = Key::new("pidTuning.section", String::new);

/// The loop graphed: one choice for the page and the first panel ("").
fn graphed<'a>(loops: &'a [Loop], copy: &str) -> Option<&'a Loop> {
    let id = GRAPH_LOOP.at(copy).get();
    loops.iter().find(|l| l.id == id).or(loops.first())
}

/// The live graph of a PID loop: desired over achieved, and its terms under them on the same time.
#[derive(Default)]
pub struct PidGraph {
    feed: Feed,
    view: graph::View,
}

const HEIGHT: f32 = 300.0;

impl PidGraph {
    /// As a panel of its own.
    pub fn panel(&mut self, ui: &mut Ui, params: &Params, p: &View, copy: &str) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::of(ui.ctx()).bg_panel);
        if p.firmware() == Some(Firmware::Px4) {
            ui.weak(tr!("The PID graph is for ArduPilot vehicles."));
            return;
        }
        let loops = pid_loops::of(p);
        if loops.is_empty() {
            let text = if p.list.params.is_empty() {
                tr!("Read the parameters (VEHICLE > Tuning) to graph a PID loop.")
            } else {
                tr!("This vehicle lists no PID loops to stream (GCS_PID_MASK).")
            };
            ui.centered_and_justified(|ui| ui.weak(text));
            return;
        }
        let size = ui.available_size();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // As high as on the page at least: in a lower panel it scrolls.
            let (rect, _) = ui.allocate_exact_size(vec2(size.x, size.y.max(HEIGHT)), Sense::hover());
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| self.ui(ui, params, p, &loops, copy));
        });
    }

    /// Fills the room there is. The loop, when another was just chosen.
    fn ui<'a>(&mut self, ui: &mut Ui, params: &Params, p: &View, loops: &'a [Loop], copy: &str) -> Option<&'a Loop> {
        let (hub, t) = (params.hub(), theme::of(ui.ctx()));
        let mut picked = None;
        let current = graphed(loops, copy)?;
        let (window, every) = (GRAPH_WINDOW.at(copy), GRAPH_RATE.at(copy));
        let (mut seconds, mut rate) = (window.get(), every.get());
        let saved = (seconds, rate);
        let bar = Frame::new().inner_margin(Margin::symmetric(8, 4));
        bar.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                let list = egui::ComboBox::from_id_salt("loop").width(170.0).selected_text(current.label);
                let r = list.show_ui(ui, |ui| {
                    for l in loops {
                        if ui.selectable_label(l == current, l.label).clicked() {
                            GRAPH_LOOP.at(copy).set(&l.id.to_string());
                            picked = Some(l);
                        }
                    }
                });
                r.response.on_hover_text(tr!("The PID loop graphed"));
                graph::controls(ui, &mut seconds, &mut rate, hub.playback().is_some(), &mut self.view);
                super::tree::separator(ui);
                pid_loops::stream(ui, params, p, loops);
            });
        });
        if seconds != saved.0 {
            window.set(&seconds);
        }
        if rate != saved.1 {
            every.set(&rate);
        }
        let now = picked.unwrap_or(current);
        let ids = now.sources();
        let sysid = p.shown.as_ref().map(|v| v.sysid);
        self.feed.read(ui.ctx(), hub, sysid, &ids, rate);
        self.view.begin(&self.feed, seconds);
        let (rest, foot) = {
            let r = ui.available_rect_before_wrap();
            r.split_top_bottom_at_y((r.bottom() - 20.0).max(r.top()))
        };
        let (top, bottom) = rest.split_top_bottom_at_y(rest.center().y);
        let (unit, factor) = now.unit.unwrap_or_default();
        let factor = if now.unit.is_some() { factor } else { 1.0 };
        let names = [tr!("PID graph line" => "Desired"), tr!("PID graph line" => "Achieved"), "P", "I", "D", "FF"];
        for (rect, lines, unit, factor) in [(top, 0..2, unit, factor), (bottom, 2..6, "", 1.0)] {
            ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(lines.start), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let moment = self.view.moment();
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.x = 10.0;
                    for (i, (id, name)) in ids.iter().zip(names).enumerate().take(lines.end).skip(lines.start) {
                        let v = self.feed.get(id).and_then(|b| b.at(moment));
                        let digits = if unit.is_empty() { 3 } else { 1 };
                        let v = v.map_or("--".into(), |v| format!("{:.digits$}", v * factor));
                        graph::key(ui, line_color(t, i), name, &v, unit);
                    }
                });
                let drawn: Vec<Line> = ids
                    .iter()
                    .enumerate()
                    .take(lines.end)
                    .skip(lines.start)
                    .map(|(i, id)| Line {
                        samples: self.feed.get(id),
                        color: line_color(t, i),
                        factor,
                    })
                    .collect();
                let least = if unit.is_empty() { 0.02 } else { 1.0 };
                graph::plot(ui, &mut self.view, &drawn, least, lines.start > 0);
            });
        }
        graph::note(ui, foot, &self.note(hub, p, now));
        ui.advance_cursor_after_rect(rest.union(foot));
        self.view.end(ui.ctx());
        picked
    }

    /// The moment pointed at, else why there are no lines.
    fn note(&self, hub: &Arc<Hub>, p: &View, l: &Loop) -> String {
        if let Some(at) = self.view.cursor {
            return tr!("Values at −{seconds} s", seconds = format!("{:.1}", (1.0 - at) * self.view.seconds));
        }
        let none = l.sources().iter().take(2).all(|id| self.feed.get(id).is_none());
        if !hub.is_connected() {
            tr!("Not connected.").into()
        } else if none && !pid_loops::is_streamed(p, l) {
            tr!("Tick {name} under Stream to have the vehicle send it.", name = l.label)
        } else if none {
            tr!("Nothing received yet for {name}. {when}", name = l.label, when = l.when)
        } else if let Some((unit, _)) = l.unit {
            tr!("Desired and achieved in {unit}; P, I, D and FF as the vehicle sends them (PID_TUNING).", unit)
        } else {
            tr!("Values as the vehicle sends them (PID_TUNING).").into()
        }
    }
}

/// "More PID terms" and "Roll and pitch together", where the vehicle has any.
fn toggles(ui: &mut Ui, sections: &[Section]) {
    let grids = || sections.iter().filter_map(|s| s.grid.as_ref());
    let toggle = |ui: &mut Ui, key: Key<bool>, text: &str, hint: &str| {
        let mut on = key.get();
        if ui.checkbox(&mut on, text).on_hover_text(hint).changed() {
            key.set(&on);
        }
    };
    if grids().any(|g| g.columns.iter().any(|c| c.more)) {
        let hint = tr!("Also show D_FF, PDMX, the notch filter indexes and ILMI in the PID grids");
        toggle(ui, MORE_TERMS, tr!("More PID terms"), hint);
    }
    if grids().any(|g| g.linked) {
        let hint = tr!(
            "On a symmetrical multirotor, a roll gain written also writes the same pitch gain (and back). ArduPilot tunes roll and pitch together only when the frame is symmetrical."
        );
        toggle(ui, TOGETHER, tr!("Roll and pitch together"), hint);
    }
}

fn sections(p: &View) -> Vec<Section> {
    layout::sections(p.list.params.iter().map(|x| x.name.as_str()))
}

/// Is a number to type, not a drop-down: its listed values are suggestions when it has a range
/// (ATC_INPUT_TC "Crisp" … "Soft") or a fractional one (MOT_SPIN_ARM). A tuned value is rarely one
/// of them.
fn is_number(p: &View, name: &str) -> bool {
    p.meta(name).is_some_and(|m| m.range.is_some() || m.values.iter().any(|v| v.0.fract() != 0.0))
}

/// What the row's names have in common ("ATC_RAT_RLL_…"), to find them in the tree.
fn common(cells: &[Option<String>]) -> String {
    let mut names = cells.iter().flatten();
    let Some(first) = names.next() else { return String::new() };
    let mut start = first.as_str();
    let mut one = true;
    for n in names {
        one = false;
        while !n.starts_with(start) {
            let mut shorter = start.chars();
            shorter.next_back();
            start = shorter.as_str();
        }
    }
    if one { first.clone() } else { format!("{start}…") }
}

/// A section's blurb, grid and fields.
fn contents(ui: &mut Ui, params: &Params, p: &View, s: &Section, all: &[Section]) {
    let t = theme::of(ui.ctx());
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(900.0));
        kit::help(ui, s.blurb);
    });
    let together = TOGETHER.get();
    let twins = if together { layout::twins(all) } else { Default::default() };
    if let Some(g) = &s.grid {
        let more = MORE_TERMS.get();
        let shown = |c: &Term| more || !c.more;
        let grid = egui::Grid::new("grid").spacing(vec2(8.0, 4.0));
        egui::ScrollArea::horizontal().id_salt("wide").show(ui, |ui| {
            grid.show(ui, |ui| {
                ui.label("");
                for c in g.columns.iter().filter(|c| shown(c)) {
                    let title = RichText::new(c.title()).font(theme::semibold(12.0)).color(t.text_muted);
                    ui.vertical_centered(|ui| ui.label(title).on_hover_text(c.about.tr()));
                }
                ui.end_row();
                for (i, (title, cells)) in g.rows.iter().enumerate() {
                    let r = ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new(*title).font(theme::semibold(t.font_size)));
                    });
                    if together && g.linked && i < 2 {
                        let r = r.response.rect;
                        ui.painter().vline(r.left() + 1.5, r.y_range(), Stroke::new(3.0, t.accent));
                    }
                    r.response.on_hover_text(common(cells));
                    for (name, _) in cells.iter().zip(&g.columns).filter(|(_, c)| shown(c)) {
                        let Some(name) = name.as_deref() else {
                            ui.label("");
                            continue;
                        };
                        let f = Field::new(name).unit("").width(68.0).twin(twins.get(name).copied());
                        let f = if is_number(p, name) { f.number() } else { f };
                        ui.vertical(|ui| f.ui(ui, params, p));
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
    }
    // Bitmasks take the width; what is between them, columns.
    for run in s.fields.chunk_by(|a, b| kit::is_bitmask(p, &a.1) == kit::is_bitmask(p, &b.1)) {
        if run.first().is_some_and(|f| kit::is_bitmask(p, &f.1)) {
            for f in run {
                field(ui, params, p, f);
            }
        } else {
            kit::columns(ui, 340.0, run.len(), |ui, i| {
                if let Some(f) = run.get(i) {
                    field(ui, params, p, f);
                }
            });
        }
    }
}

/// Its label over its name, then the value.
fn field(ui: &mut Ui, params: &Params, p: &View, (label, name): &(&str, String)) {
    let t = theme::of(ui.ctx());
    let documented = p.meta(name).map_or("", |m| m.display_name.as_str());
    let label = if label.is_empty() { documented } else { label };
    ui.horizontal_top(|ui| {
        let r = ui.allocate_ui_with_layout(vec2(170.0, 30.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(170.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if !label.is_empty() {
                ui.add(egui::Label::new(RichText::new(label).color(t.text_muted)).truncate());
            }
            let small = RichText::new(name).font(FontId::monospace(10.0)).color(t.text_muted.gamma_multiply(0.8));
            ui.add(egui::Label::new(small).truncate());
        });
        r.response.on_hover_text(p.meta(name).map_or(name.as_str(), |m| m.description.as_str()));
        let mut f = Field::new(name);
        if kit::is_bitmask(p, name) {
            f = f.bits();
        } else if is_number(p, name) {
            f = f.number();
        }
        ui.vertical(|ui| f.ui(ui, params, p));
    });
}

fn guide(ui: &mut Ui, s: &Section) {
    if ui
        .button(tr!("ArduPilot docs ↗"))
        .on_hover_text(tr!("ArduPilot's guide: {doc}", doc = s.doc))
        .clicked()
    {
        ui.ctx().open_url(OpenUrl::new_tab(&s.doc));
    }
}

/// The page.
pub struct TuningPage {
    graph: Rc<RefCell<PidGraph>>,
    runner: Runner,
    /// The section to show, and until when it is marked.
    jump: Option<(String, Instant)>,
    scroll: bool,
}

impl TuningPage {
    pub fn new(graph: Rc<RefCell<PidGraph>>) -> Self {
        Self {
            graph,
            runner: Runner::default(),
            jump: None,
            scroll: false,
        }
    }

    fn graph(&mut self, ui: &mut Ui, cx: &Cx<'_>, loops: &[Loop], folded: &mut Vec<String>) {
        let t = theme::of(ui.ctx());
        let open = GRAPH_OPEN.get();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        ui.painter().rect_filled(rect, 0.0, if r.hovered() { t.hover() } else { t.bg_panel });
        let text = graphed(loops, "").map_or_else(|| tr!("Live response").to_string(), |l| tr!("Live response: {loop_name}", loop_name = l.label));
        let text = format!("{} {text}", if open { "▾" } else { "▸" });
        let at = rect.left_center() + vec2(12.0, 0.0);
        ui.painter().text(at, egui::Align2::LEFT_CENTER, text, theme::semibold(t.font_size), t.text);
        if r.on_hover_text(if open { tr!("Hide the live graph") } else { tr!("Show the live graph") })
            .clicked()
        {
            GRAPH_OPEN.set(&!open);
        }
        if open {
            // The page stays usable in a low window.
            let height = HEIGHT.min(ui.available_height() * 0.6);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            ui.painter().rect_filled(rect, 0.0, t.bg_panel);
            let child = UiBuilder::new().max_rect(rect).id_salt("graph");
            ui.scope_builder(child, |ui| {
                if let Some(l) = self.graph.borrow_mut().ui(ui, cx.params, cx.p, loops, "") {
                    // Its gains are to be seen: both, on a QuadPlane.
                    folded.retain(|s| !l.is_in(s));
                }
            });
        }
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() - 0.5, Stroke::new(1.0, t.border));
    }

    fn section(&mut self, ui: &mut Ui, cx: &Cx<'_>, s: &Section, all: &[Section], graphed: bool, folded: &mut Vec<String>) {
        let t = theme::of(ui.ctx());
        let open = !folded.contains(&s.id);
        let mut fold = false;
        let r = ui.scope(|ui| {
            let head = |ui: &mut Ui| {
                let caret = if open { "▾" } else { "▸" };
                let title = RichText::new(format!("{caret} {}", s.title)).font(theme::bold(13.0));
                let r = ui.add(egui::Label::new(title).selectable(false).sense(Sense::click()));
                let hint = if open {
                    tr!("Fold this section to its title")
                } else {
                    tr!("Open this section")
                };
                fold = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked();
                on_graph(ui, graphed);
                guide(ui, s);
            };
            kit::framed(ui, &s.id, head, |ui| {
                if open {
                    ui.add_space(4.0);
                    contents(ui, cx.params, cx.p, s, all);
                }
            });
        });
        if fold {
            if open {
                folded.push(s.id.clone());
            } else {
                folded.retain(|x| *x != s.id);
            }
        }
        let Some((_, until)) = self.jump.as_ref().filter(|j| j.0 == s.id) else {
            return;
        };
        let mut rect = r.response.rect;
        rect.max.y -= 10.0;
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
        if std::mem::take(&mut self.scroll) {
            ui.scroll_to_rect(rect.expand(8.0), Some(Align::Min));
        }
        match until.checked_duration_since(Instant::now()) {
            Some(left) => ui.ctx().request_repaint_after(left),
            None => self.jump = None,
        }
    }
}

fn on_graph(ui: &mut Ui, yes: bool) {
    if yes {
        let color = theme::of(ui.ctx()).accent;
        ui.label(RichText::new(tr!("● on the graph")).size(11.0).color(color));
    }
}

impl Body for TuningPage {
    fn scrolls(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Tuning")) {
            return;
        }
        let all = sections(cx.p);
        let saved = COLLAPSED.get();
        let mut folded = saved.clone();
        kit::bar(ui, cx, tr!("tuning"), kit::Writes::AtOnce, |ui| {
            toggles(ui, &all);
            if all.is_empty() {
                return;
            }
            let hint = tr!("Fold every section to its title: open the ones you are tuning");
            if ui.button(tr!("Collapse all")).on_hover_text(hint).clicked() {
                folded = all.iter().map(|s| s.id.clone()).collect();
            }
            if ui.button(tr!("Expand all")).on_hover_text(tr!("Open every section")).clicked() {
                folded.clear();
            }
        });
        let loops = pid_loops::of(cx.p);
        if !loops.is_empty() {
            self.graph(ui, cx, &loops, &mut folded);
        }
        let shown = graphed(&loops, "");
        kit::scroll(ui, |ui| {
            self.runner.banner(ui, cx);
            if all.is_empty() {
                ui.weak(if cx.p.list.params.is_empty() {
                    tr!("Read the parameters to see the tuning.")
                } else {
                    tr!("No tuning parameters in this vehicle's list.")
                });
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for s in &all {
                    if ui.button(RichText::new(&s.title).size(11.0)).clicked() {
                        folded.retain(|x| *x != s.id);
                        self.jump = Some((s.id.clone(), Instant::now() + Duration::from_millis(1200)));
                        self.scroll = true;
                    }
                }
            });
            ui.add_space(8.0);
            for s in &all {
                let on = shown.is_some_and(|l| l.is_in(&s.id));
                self.section(ui, cx, s, &all, on, &mut folded);
            }
        });
        if folded != saved {
            COLLAPSED.set(&folded);
        }
    }
}

/// The PID Tuning panel: one of the page's sections, each copy its own.
pub fn panel(ui: &mut Ui, params: &Params, p: &View, copy: &str) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, theme::of(ui.ctx()).bg_panel);
    if p.firmware() == Some(Firmware::Px4) {
        ui.weak(tr!("Tuning is for ArduPilot vehicles."));
        return;
    }
    let (all, loops, key) = (sections(p), pid_loops::of(p), SECTION.at(copy));
    let on = |s: &Section| graphed(&loops, "").is_some_and(|l| l.is_in(&s.id));
    let saved = key.get();
    let now = all.iter().find(|s| s.id == saved).or(all.first());
    Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let title = |s: &Section| if on(s) { format!("{} ●", s.title) } else { s.title.clone() };
            ui.add_enabled_ui(now.is_some(), |ui| {
                let text = now.map_or(tr!("No tuning sections").into(), title);
                let list = egui::ComboBox::from_id_salt("section").width(220.0).height(400.0).selected_text(text);
                list.show_ui(ui, |ui| {
                    for s in &all {
                        if ui.selectable_label(now.is_some_and(|n| n.id == s.id), title(s)).clicked() {
                            key.set(&s.id);
                        }
                    }
                });
            });
            toggles(ui, &all);
        });
    });
    kit::scroll(ui, |ui| {
        let waits = p.reboot_needed();
        if !waits.is_empty() {
            kit::banner(ui, |ui| {
                ui.label(tr!("Reboot needed: {names} (VEHICLE > Tuning).", names = waits.join(", ")));
            });
        }
        let Some(s) = now else {
            ui.weak(if p.list.params.is_empty() {
                tr!("Read the parameters (VEHICLE > Tuning) to see the tuning.")
            } else {
                tr!("No tuning parameters in this vehicle's list.")
            });
            return;
        };
        let beside = |ui: &mut Ui| {
            on_graph(ui, on(s));
            guide(ui, s);
        };
        kit::section_with(ui, &s.title, beside, |ui| contents(ui, params, p, s, &all));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rows_names_have_a_start_in_common() {
        let row = |names: &[&str]| names.iter().map(|n| Some(n.to_string())).collect::<Vec<_>>();
        assert_eq!(common(&row(&["ATC_RAT_RLL_P", "ATC_RAT_RLL_IMAX"])), "ATC_RAT_RLL_…");
        assert_eq!(common(&row(&["PSC_POSXY_P"])), "PSC_POSXY_P");
        assert_eq!(common(&[None]), "");
    }
}
