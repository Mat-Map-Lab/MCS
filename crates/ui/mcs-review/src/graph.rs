//! The Log Graph (src/logReview/LogGraph.tsx): the plotted fields over the stretch shown, read on
//! a left and a right axis, flight modes shaded behind them. Drag: select a stretch (its edges can
//! be dragged); Shift+drag: pan; wheel: zoom at the pointer; double-click: the whole log. While
//! its log plays the graph is its timeline: a click plays from there.

use mcs_ui::tr;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    self, Align2, Button, Checkbox, Color32, CursorIcon, FontId, Frame, Galley, Label, Layout, Margin, Painter, Pos2, Rect, Response, RichText, Sense, Shape,
    Stroke, Ui, pos2, vec2,
};

use super::fields::Fields;
use super::line_color;
use super::menu::MenuAt;
use super::state::{Axis, Graph, Level, Review, Span, count, event_text, fmt_time, fmt_value, level_of};
use mcs_ui::theme::{self, Theme};

const LEFT: f32 = 58.0;
const RIGHT: f32 = 58.0;
const TOP: f32 = 18.0;
const BOTTOM: f32 = 20.0;
/// How near the pointer must be to an edge of the selection to drag it.
const EDGE: f32 = 5.0;
/// How near a bookmark's line a right-click must be to be its.
const MARK: f32 = 5.0;
/// A mouse wheel's notch, in points.
const NOTCH: f32 = 40.0;
const FIELDS_WIDTH: f32 = 240.0;

/// A drag: a stretch is selected from this moment (or the edge opposite the one dragged), or the
/// graph is panned by it.
#[derive(Clone, Copy)]
struct Drag {
    t: f64,
    pan: bool,
}

/// A field's samples as last thinned, drawn again until the view or the width changes.
struct Thinned {
    of: (usize, Span, usize),
    points: Vec<(f64, f64)>,
}

pub struct GraphPanel {
    /// The field list beside the graph.
    show_fields: bool,
    drag: Option<Drag>,
    menu: MenuAt,
    thinned: Vec<Thinned>,
    /// The selection's bar as last laid out.
    bar: Option<egui::Vec2>,
}

impl Default for GraphPanel {
    fn default() -> Self {
        Self {
            show_fields: true,
            drag: None,
            menu: MenuAt::default(),
            thinned: Vec::new(),
            bar: None,
        }
    }
}

impl GraphPanel {
    pub fn ui(&mut self, ui: &mut Ui, r: &mut Review, g: &mut Graph, fields: &mut Fields) {
        let t = theme::of(ui.ctx());
        let mut rect = ui.available_rect_before_wrap();
        if self.show_fields {
            let (list, rest) = rect.split_left_right_at_x(rect.left() + FIELDS_WIDTH.min(rect.width() * 0.6));
            ui.painter().vline(list.right() - 0.5, list.y_range(), Stroke::new(1.0, t.row_line));
            let inside = list.with_max_x(list.right() - 1.0);
            ui.scope_builder(egui::UiBuilder::new().id_salt("fields").max_rect(inside), |ui| {
                ui.set_clip_rect(inside.intersect(ui.clip_rect()));
                fields.ui(ui, r, g);
            });
            rect = rest;
        }
        let kept = r.kept_moment();
        ui.scope_builder(egui::UiBuilder::new().id_salt("graph").max_rect(rect), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.y = 0.0;
            self.toolbar(ui, r, g, t);
            legend(ui, r, g, t);
            self.graph(ui, r, g, t);
        });
        // Another moment, from its menu.
        if let Some(at) = r.kept_moment().filter(|at| Some(*at) != kept) {
            g.reveal(r, at);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, r: &mut Review, g: &mut Graph, t: Theme) {
        let bar = Frame::new().inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let small = |s: String| RichText::new(s).size(12.0);
                let mut b = Button::new(tr!("button: show the log's field list" => "Fields"));
                if self.show_fields {
                    b = b.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
                }
                let hint = tr!("Show or hide the log's fields: click one to plot it (left axis), right-click for the right axis");
                if ui.add(b).on_hover_text(hint).clicked() {
                    self.show_fields = !self.show_fields;
                }
                let v = g.view;
                let shown = format!("{} – {} ({})", fmt_time(v.from, 1), fmt_time(v.to, 1), fmt_time(v.len(), 1));
                ui.label(small(shown).color(t.text_muted));
                // The ends first: what is pointed at gets the room left.
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(tr!("button: show the whole log" => "All"))
                        .on_hover_text(tr!("Show the whole log"))
                        .clicked()
                    {
                        g.show_all(r);
                    }
                    if ui.button(tr!("Zoom out")).on_hover_text(tr!("Show twice as much")).clicked() {
                        g.zoom_at(r, (v.from + v.to) / 2.0, 2.0);
                    }
                    let help = if r.playhead().is_some() {
                        tr!("Click: go there · Drag: select · Shift+drag: pan · Wheel: zoom · Double-click: all")
                    } else {
                        tr!("Drag: select · Shift+drag: pan · Wheel: zoom · Double-click: all")
                    };
                    let width = ui.painter().layout_no_wrap(help.into(), FontId::proportional(12.0), t.text).size().x;
                    if ui.available_width() > width + 480.0 {
                        ui.add(Label::new(small(help.into()).color(t.text_muted)).selectable(false));
                    }
                    ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| about_cursor(ui, r, g, t));
                });
            });
        });
        let b = bar.response.rect;
        ui.painter().hline(b.x_range(), b.bottom() - 0.5, Stroke::new(1.0, t.row_line));
    }

    fn graph(&mut self, ui: &mut Ui, r: &mut Review, g: &mut Graph, t: Theme) {
        let size = ui.available_size().max(vec2(LEFT + RIGHT + 20.0, 60.0));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let plot = Rect::from_min_max(rect.min + vec2(LEFT, TOP), rect.max - vec2(RIGHT, BOTTOM));
        self.mouse(ui, r, g, &response, plot);

        let painter = ui.painter_at(rect);
        let view = g.view;
        let scene = Scene {
            painter: &painter,
            t,
            rect,
            plot,
            view,
        };
        let ticks = ((plot.height() / 36.0) as usize).max(2);
        let axes = [Axis::Left, Axis::Right].map(|a| axis_of(g, a, ticks));
        scene.modes(r);
        scene.grid(g, &axes);
        if g.mission().get() {
            scene.mission(r);
        }
        if g.messages().get() {
            scene.messages(r, g);
        }
        if let Some(s) = g.selection() {
            scene.selection(s);
        }
        self.lines(ui, g, &scene, &axes);
        for b in r.bookmarks().iter().filter(|b| view.has(b.time)) {
            scene.tagged(b.time, &b.n.to_string(), t.warn, 2.0, true);
        }
        if let Some(head) = r.playhead().filter(|h| view.has(*h)) {
            scene.playhead(head);
        }
        if let Some(at) = r.cursor.filter(|at| view.has(*at)) {
            scene.cursor(g, &axes, at);
        }
        if g.plotted.is_empty() {
            let hint = tr!("Click a field on the left to plot it on the left axis, right-click for the right axis.");
            let galley = painter.layout(hint.into(), FontId::proportional(t.font_size), t.text_muted, plot.width());
            painter.galley(plot.center() - galley.size() / 2.0, galley, t.text_muted);
        }
        self.selection_bar(ui, r, g, t, rect, plot);
        if response.hovered() && !self.drag.is_some_and(|d| d.pan) {
            scene.tip(r, g);
        }
        response.context_menu(|ui| self.menu.ui(ui, r));
    }

    fn mouse(&mut self, ui: &Ui, r: &mut Review, g: &mut Graph, response: &Response, plot: Rect) {
        let v = g.view;
        let part_at = |p: Pos2| f64::from((p.x - plot.left()) / plot.width().max(1.0));
        let time_at = |p: Pos2| v.from + part_at(p).clamp(0.0, 1.0) * v.len();
        let x_of = |t: f64| x_of(plot, v, t);
        // The selection's other end, when the pointer is on one.
        let edge_at = |g: &Graph, x: f32| {
            let s = g.selection()?;
            let away = |t: f64| (x_of(t) - x).abs();
            let (at, other) = if away(s.from) <= away(s.to) { (s.from, s.to) } else { (s.to, s.from) };
            (away(at) <= EDGE).then_some(other)
        };
        let (scroll, pinch, shift) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers.shift));
        if let Some(p) = response.hover_pos().or_else(|| response.interact_pointer_pos().filter(|_| response.dragged())) {
            r.point_at(time_at(p));
            if response.contains_pointer() {
                // (Shift turns the wheel sideways, in egui too.)
                if scroll.x != 0.0 {
                    g.pan_by(r, -f64::from(scroll.x / NOTCH * 100.0 / plot.width().max(1.0)) * v.len());
                } else if scroll.y != 0.0 || pinch != 1.0 {
                    g.zoom_at(r, time_at(p), 1.25f64.powf(-f64::from(scroll.y / NOTCH)) / f64::from(pinch));
                }
            }
            let on_edge = self.drag.is_none() && !shift && edge_at(g, p.x).is_some();
            let icon = if on_edge { CursorIcon::ResizeHorizontal } else { CursorIcon::Crosshair };
            ui.ctx().set_cursor_icon(icon);
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            let t = edge_at(g, from.x).filter(|_| !shift).unwrap_or_else(|| time_at(from));
            self.drag = Some(Drag { t, pan: shift });
        }
        if !response.dragged_by(egui::PointerButton::Primary) {
            self.drag = None;
        }
        if let (Some(d), Some(p)) = (self.drag, response.interact_pointer_pos()) {
            if d.pan {
                // The moment pressed stays under the pointer, beside the graph too.
                g.pan_by(r, d.t - (v.from + part_at(p) * v.len()));
            } else {
                let now = time_at(p);
                g.select(Some(Span {
                    from: d.t.min(now),
                    to: d.t.max(now),
                }));
            }
        }
        if response.double_clicked() {
            g.show_all(r);
        } else if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            // Playing: there. Else it clears the selection and keeps the moment.
            let at = time_at(p);
            if !r.seek_here(at) {
                g.select(None);
                r.show_moment(at);
            }
        }
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            let away = |b: &super::state::Bookmark| (x_of(b.time) - p.x).abs();
            let near = r.bookmarks().iter().filter(|b| away(b) <= MARK);
            let bookmark = near.min_by(|a, b| away(a).total_cmp(&away(b))).copied();
            self.menu = MenuAt {
                passes: vec![bookmark.map_or_else(|| time_at(p), |b| b.time)],
                bookmark,
            };
        }
    }

    fn lines(&mut self, ui: &Ui, g: &Graph, scene: &Scene<'_>, axes: &[Option<AxisRange>; 2]) {
        let (plot, view) = (scene.plot, scene.view);
        // A column per physical pixel.
        let columns = ((plot.width() * ui.ctx().pixels_per_point()) as usize).max(10);
        let painter = scene.painter.with_clip_rect(plot.expand2(vec2(0.0, 2.0)).intersect(scene.painter.clip_rect()));
        self.thinned.resize_with(g.plotted.len(), || Thinned {
            of: (0, view, 0),
            points: Vec::new(),
        });
        for (p, thinned) in g.plotted.iter().zip(&mut self.thinned) {
            let Some((data, axis)) = p.data.as_ref().zip(range_of(axes, p.axis)) else {
                continue;
            };
            let of = (Arc::as_ptr(data) as usize, view, columns);
            if thinned.of != of {
                data.thin(view.from, view.to, columns, &mut thinned.points);
                cut(&mut thinned.points, view);
                thinned.of = of;
            }
            let color = line_color(&scene.t, p.color);
            let points: Vec<Pos2> = thinned.points.iter().map(|(t, v)| pos2(x_of(plot, view, *t), axis.y(plot, *v))).collect();
            if (points.len() as f32) < plot.width() / 6.0 {
                // Few samples: show each.
                let squares = points
                    .iter()
                    .map(|p| Shape::rect_filled(Rect::from_center_size(*p, vec2(3.0, 3.0)), 0.0, color));
                painter.extend(squares);
            }
            painter.add(Shape::line(points, Stroke::new(1.5, color)));
        }
        // Fitted lines, dashed, over the stretch they were fitted to.
        let (true, Some(span), Some(fits)) = (g.fitted, g.selection(), g.stats()) else {
            return;
        };
        for (f, p) in fits.iter().zip(&g.plotted) {
            let (Some(axis), Some(slope), Some(from)) = (range_of(axes, p.axis), f.slope, f.intercept) else {
                continue;
            };
            let ends = [
                pos2(x_of(plot, view, span.from), axis.y(plot, from)),
                pos2(x_of(plot, view, span.to), axis.y(plot, from + slope * span.len())),
            ];
            painter.extend(Shape::dashed_line(&ends, Stroke::new(2.0, line_color(&scene.t, p.color)), 6.0, 4.0));
        }
    }

    /// The stretch selected: its length and what to do with it, over the foot of its band, so the
    /// graph never changes size.
    fn selection_bar(&mut self, ui: &mut Ui, r: &mut Review, g: &mut Graph, t: Theme, rect: Rect, plot: Rect) {
        let Some(s) = g.selection() else {
            self.bar = None;
            return;
        };
        let x = |t: f64| x_of(plot, g.view, t).clamp(plot.left(), plot.right());
        let (from, to) = (x(s.from), x(s.to));
        let size = self.bar.unwrap_or(vec2(400.0, 34.0));
        // From the band's edge toward the side with more room, moved back in when it is wider.
        let left = if (from + to) / 2.0 < rect.center().x { from } else { to - size.x };
        let left = left.min(rect.right() - size.x - 8.0).max(rect.left() + 8.0);
        let foot = plot.bottom() - 4.0;
        let at = Rect::from_min_max(pos2(left, (foot - size.y).max(rect.top())), pos2(rect.right() - 8.0, foot));
        let mut builder = egui::UiBuilder::new().id_salt("selection").max_rect(at);
        if self.bar.is_none() {
            builder = builder.sizing_pass().invisible();
        }
        // It takes the mouse from the graph under it.
        ui.interact(at.with_max_x(left + size.x), ui.unique_id().with("selection back"), Sense::click_and_drag());
        let shown = ui.scope_builder(builder, |ui| {
            let frame = Frame::new()
                .inner_margin(Margin::symmetric(6, 4))
                .fill(t.bg_raised.gamma_multiply(0.92))
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(4.0);
            let drawn = frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if g.fitted {
                    let most = (plot.height() - 50.0).max(20.0);
                    egui::ScrollArea::vertical().max_height(most).show(ui, |ui| fit_table(ui, r, g, t));
                }
                ui.horizontal(|ui| {
                    ui.add(Label::new(RichText::new(fmt_time(s.len(), 2)).size(12.0)).selectable(false));
                    let ends = format!("({} – {})", fmt_time(s.from, 2), fmt_time(s.to, 2));
                    ui.add(Label::new(RichText::new(ends).size(12.0).color(t.text_muted)).selectable(false));
                    if ui
                        .button(tr!("Zoom to selection"))
                        .on_hover_text(tr!("Show only the stretch selected"))
                        .clicked()
                    {
                        g.show_span(r, s);
                    }
                    let hint = tr!("Fit a straight line to each plotted field over the selection (least squares): min, max, mean, slope");
                    let fit = ui.add_enabled(!g.plotted.is_empty() && !g.fitted, Button::new(tr!("Fit line")));
                    if fit.on_hover_text(hint).clicked() {
                        g.fitted = true;
                    }
                    if small_button(ui, "✕").on_hover_text(tr!("Clear the selection (or click the graph)")).clicked() {
                        g.select(None);
                    }
                });
            });
            drawn.response.rect
        });
        let now = shown.inner.size();
        if self.bar.is_none_or(|b| (b - now).length() > 0.5) {
            self.bar = Some(now);
            ui.ctx().request_repaint();
        }
    }
}

/// What the toolbar says of the moment pointed at, and what is marked on the graph.
fn about_cursor(ui: &mut Ui, r: &Review, g: &Graph, t: Theme) {
    let small = |s: String| RichText::new(s).size(12.0);
    let (events, texts) = r.summary().map_or((0, 0), |s| (s.mission_events.len(), s.texts.len()));
    let boxes = if events > 0 { 130.0 } else { 0.0 } + if texts > 0 { 130.0 } else { 0.0 };
    let room = (ui.available_width() - boxes).max(60.0);
    let about = r.cursor.map_or(String::new(), |at| {
        let near = g.view.len() / 150.0;
        let mode = r.mode_at(at).map(str::to_string);
        let item = r.event_near(at, near).filter(|_| g.mission().get()).map(event_text);
        let text = r.text_near(at, near, g.levels().get()).filter(|_| g.messages().get()).map(|t| t.text.clone());
        let all = [Some(fmt_time(at, 2)), mode, item, text];
        all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    });
    ui.allocate_ui_with_layout(vec2(room, 24.0), Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(room);
        ui.add(Label::new(small(about)).truncate().selectable(false));
    });
    let check = |ui: &mut Ui, key: mcs_platform::settings::Key<bool>, text: String, hint: &str| {
        let mut on = key.get();
        if ui.add(Checkbox::new(&mut on, small(text).color(t.text_muted))).on_hover_text(hint).changed() {
            key.set(&on);
        }
    };
    if events > 0 {
        let hint = tr!("The mission items as they started (.bin) or were reached (.ulg, .tlog), on this graph");
        check(ui, g.mission(), tr!("Waypoints ({eventCount})", eventCount = events), hint);
    }
    if texts > 0 {
        check(
            ui,
            g.messages(),
            tr!("log graph: show the vehicle's messages" => "Messages").into(),
            tr!("The vehicle's messages on this graph"),
        );
        let menu = ui.menu_button(small("▾".into()), |ui| {
            let mut levels = g.levels().get();
            for l in Level::ALL {
                ui.checkbox(levels.of(l), l.name());
            }
            g.levels().set(&levels);
        });
        menu.response.on_hover_text(tr!("Which messages this graph shows"));
    }
}

fn small_button(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 2.0;
        ui.add_sized([22.0, 24.0], Button::new(RichText::new(text).size(11.0)))
    })
    .inner
}

/// Each plotted field: its color, its axis (click: the other), its value at the cursor.
fn legend(ui: &mut Ui, r: &Review, g: &mut Graph, t: Theme) {
    if g.plotted.is_empty() {
        return;
    }
    let (mut toggled, mut removed) = (None, None);
    Frame::new().inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
        ui.horizontal_wrapped(|ui| {
            for (i, p) in g.plotted.iter().enumerate() {
                let font = FontId::proportional(12.0);
                let id = ui.painter().layout_no_wrap(p.id.clone(), font.clone(), t.text);
                let value = match (r.cursor, &p.data) {
                    (_, None) => "…".into(),
                    (Some(at), Some(d)) => {
                        let unit = r.unit_of(&p.id).map_or(String::new(), |u| format!(" {u}"));
                        format!("{}{unit}", fmt_value(d.at(at)))
                    }
                    _ => String::new(),
                };
                let value = ui.painter().layout_no_wrap(value, font, t.text_muted);
                let value_width = value.size().x.max(90.0);
                if i > 0 {
                    ui.add_space(9.0);
                    // An entry never breaks.
                    if ui.available_width() < id.size().x + value_width + 74.0 {
                        ui.end_row();
                    }
                }
                let (swatch, _) = ui.allocate_exact_size(vec2(10.0, 24.0), Sense::hover());
                let swatch = Rect::from_center_size(swatch.center(), vec2(10.0, 10.0));
                ui.painter().rect_filled(swatch, 2.0, line_color(&t, p.color));
                let (tag, hint) = match p.axis {
                    Axis::Left => ("L", tr!("On the left axis: click for the right")),
                    Axis::Right => ("R", tr!("On the right axis: click for the left")),
                };
                if small_button(ui, tag).on_hover_text(hint).clicked() {
                    toggled = Some(i);
                }
                for (galley, width) in [(id.clone(), id.size().x), (value, value_width)] {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
                    ui.painter().galley(rect.left_center() - vec2(0.0, galley.size().y / 2.0), galley, t.text);
                }
                if small_button(ui, "✕").on_hover_text(tr!("Take it off the graph")).clicked() {
                    removed = Some(p.id.clone());
                }
            }
        });
    });
    if let Some(p) = toggled.and_then(|i| g.plotted.get_mut(i)) {
        p.axis = if p.axis == Axis::Left { Axis::Right } else { Axis::Left };
    }
    if let Some(id) = removed {
        g.remove_plot(&id);
    }
}

fn fit_table(ui: &mut Ui, r: &Review, g: &Graph, t: Theme) {
    let Some(fits) = g.stats() else {
        ui.weak("…");
        return;
    };
    let small = |s: String| RichText::new(s).size(12.0);
    egui::Grid::new("fit").spacing(vec2(10.0, 3.0)).show(ui, |ui| {
        for h in [
            tr!("table column: a log field" => "Field"),
            tr!("table column" => "Samples"),
            tr!("table column: minimum" => "Min"),
            tr!("table column: maximum" => "Max"),
            tr!("table column: average" => "Mean"),
            tr!("table column: fitted line's slope per second" => "Slope (/s)"),
            tr!("table column: fitted line's value at the selection's start" => "At start"),
        ] {
            ui.label(small(h.into()).color(t.text_muted));
        }
        let r2 = ui.label(small("R²".into()).color(t.text_muted));
        r2.on_hover_text(tr!("How well the line fits: 1 is every sample on it"));
        ui.end_row();
        for (f, p) in fits.iter().zip(&g.plotted) {
            ui.horizontal(|ui| {
                let (s, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().rect_filled(s, 2.0, line_color(&t, p.color));
                let unit = r.unit_of(&f.id).map_or(String::new(), |u| format!(" ({u})"));
                ui.label(small(format!("{}{unit}", f.id)));
            });
            let numbers = [f.min, f.max, f.mean, f.slope, f.intercept].map(fmt_value);
            let r2 = f.r2.map_or("–".into(), |v| format!("{v:.4}"));
            for s in std::iter::once(count(f.count)).chain(numbers).chain([r2]) {
                ui.label(small(s));
            }
            ui.end_row();
        }
    });
}

// ---------------------------------------------------------------- axes

fn x_of(plot: Rect, v: Span, t: f64) -> f32 {
    plot.left() + ((t - v.from) / v.len() * f64::from(plot.width())) as f32
}

/// The line cut at the edges of the view: a sample outside can be thousands of pixels away.
fn cut(points: &mut [(f64, f64)], v: Span) {
    let between = |a: (f64, f64), b: (f64, f64), t: f64| (t, a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0));
    if let [a, b, ..] = points
        && a.0 < v.from
        && b.0 > v.from
    {
        *a = between(*a, *b, v.from);
    }
    if let [.., a, b] = points
        && b.0 > v.to
        && a.0 < v.to
    {
        *b = between(*a, *b, v.to);
    }
}

struct AxisRange {
    lo: f64,
    hi: f64,
    ticks: Vec<f64>,
}

impl AxisRange {
    fn y(&self, plot: Rect, v: f64) -> f32 {
        let size = if self.hi > self.lo { self.hi - self.lo } else { 1.0 };
        plot.bottom() - ((v - self.lo) / size * f64::from(plot.height())) as f32
    }
}

/// The left or the right axis; None: nothing is on it.
fn range_of(axes: &[Option<AxisRange>; 2], axis: Axis) -> Option<&AxisRange> {
    match axis {
        Axis::Left => axes[0].as_ref(),
        Axis::Right => axes[1].as_ref(),
    }
}

/// Round numbers across a range, about `target` of them, at least two steps.
fn nice_ticks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    if hi <= lo {
        return vec![lo];
    }
    let raw = (hi - lo) / target.max(1) as f64;
    let steps = [0.5, 1.0, 2.0, 5.0, 10.0].map(|m| m * 10f64.powf(raw.log10().floor()));
    let n = steps.iter().position(|s| *s >= raw).unwrap_or(steps.len());
    let step = steps.iter().take(n + 1).rev().find(|s| (hi - lo) / **s >= 2.0);
    every(lo, hi, *step.unwrap_or(&steps[0]))
}

/// The multiples of `step` in a range.
fn every(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let first = (lo / step).ceil();
    let count = ((hi / step - first) + 1e-9).floor();
    if !(0.0..1000.0).contains(&count) {
        return Vec::new();
    }
    (0..=count as usize).map(|i| (first + i as f64) * step).collect()
}

/// An axis round the values drawn, its ends on half steps so it doesn't creep.
fn axis_range(min: f64, max: f64, target: usize) -> AxisRange {
    let ticks = nice_ticks(min, max, target);
    let whole = match ticks[..] {
        [a, b, ..] => b - a,
        _ if max > min => max - min,
        _ => 1.0,
    };
    let half = whole / 2.0;
    let (lo, hi) = ((min / half).floor() * half, (max / half).ceil() * half);
    AxisRange {
        lo,
        hi,
        ticks: nice_ticks(lo, hi, target),
    }
}

fn axis_of(g: &Graph, axis: Axis, target: usize) -> Option<AxisRange> {
    let v = g.view;
    let on = g.plotted.iter().filter(|p| p.axis == axis);
    let ranges = on.filter_map(|p| p.data.as_ref()?.range(v.from, v.to));
    let (lo, hi) = ranges.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    (lo.is_finite() && hi.is_finite()).then(|| axis_range(lo, hi, target))
}

/// Digits after the point for numbers this far apart.
fn places(step: f64) -> usize {
    (-(step.log10() + 1e-9).floor()).clamp(0.0, 6.0) as usize
}

/// Time grid lines: round seconds, minutes or hours, and the digits they need.
fn time_ticks(v: Span, target: usize) -> (Vec<f64>, usize) {
    const STEPS: [f64; 23] = [
        0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0,
    ];
    let raw = v.len() / target as f64;
    let step = STEPS.into_iter().find(|s| *s >= raw).unwrap_or(raw);
    (every(v.from, v.to, step), if step >= 1.0 { 0 } else { places(step).min(3) })
}

// ---------------------------------------------------------------- drawing

struct Scene<'a> {
    painter: &'a Painter,
    t: Theme,
    rect: Rect,
    plot: Rect,
    view: Span,
}

impl Scene<'_> {
    fn x(&self, t: f64) -> f32 {
        self.painter.round_to_pixel_center(x_of(self.plot, self.view, t))
    }

    fn vline(&self, t: f64, width: f32, color: Color32) {
        self.painter.vline(self.x(t), self.plot.y_range(), Stroke::new(width, color));
    }

    fn text(&self, at: Pos2, align: Align2, s: String, color: Color32) {
        self.painter.text(at, align, s, FontId::proportional(11.0), color);
    }

    /// A band for each flight mode, named at the top.
    fn modes(&self, r: &Review) {
        let Some(s) = r.summary() else { return };
        for (i, m) in s.modes.iter().enumerate() {
            let from = m.time.max(self.view.from);
            let to = s.modes.get(i + 1).map_or(s.duration, |n| n.time).min(self.view.to);
            if to <= from {
                continue;
            }
            let (a, b) = (self.x(from), self.x(to));
            let band = Rect::from_x_y_ranges(a..=b, self.plot.y_range());
            self.painter.rect_filled(band, 0.0, line_color(&self.t, m.number as usize).gamma_multiply(0.09));
            let line = Stroke::new(1.0, self.t.row_line);
            self.painter.vline(a, self.rect.top() + 2.0..=self.plot.bottom(), line);
            if b - a > 30.0 {
                let room = Rect::from_x_y_ranges(a..=b - 2.0, self.rect.top()..=self.plot.top());
                let painter = self.painter.with_clip_rect(room.intersect(self.painter.clip_rect()));
                let at = pos2(a + 3.0, self.plot.top() - 2.0);
                painter.text(at, Align2::LEFT_BOTTOM, &m.name, FontId::proportional(11.0), self.t.text_muted);
            }
        }
    }

    fn grid(&self, g: &Graph, axes: &[Option<AxisRange>; 2]) {
        let line = Stroke::new(1.0, self.t.row_line);
        for (axis, a) in [Axis::Left, Axis::Right].into_iter().zip(axes) {
            let Some(a) = a else { continue };
            let digits = if let [x, y, ..] = a.ticks[..] { places(y - x) } else { 0 };
            // One line on the axis: its color.
            let mut on = g.plotted.iter().filter(|p| p.axis == axis);
            let color = match (on.next(), on.next()) {
                (Some(p), None) => line_color(&self.t, p.color),
                _ => self.t.text_muted,
            };
            for tick in &a.ticks {
                let y = self.painter.round_to_pixel_center(a.y(self.plot, *tick));
                if axis == Axis::Left || axes[0].is_none() {
                    self.painter.hline(self.plot.x_range(), y, line);
                }
                let (at, align) = match axis {
                    Axis::Left => (pos2(self.plot.left() - 5.0, y), Align2::RIGHT_CENTER),
                    Axis::Right => (pos2(self.plot.right() + 5.0, y), Align2::LEFT_CENTER),
                };
                // (Adding 0 turns -0 into 0.)
                self.text(at, align, format!("{:.digits$}", tick + 0.0), color);
            }
        }
        let (ticks, digits) = time_ticks(self.view, ((self.plot.width() / 90.0) as usize).max(2));
        for t in ticks {
            self.vline(t, 1.0, self.t.row_line);
            let at = pos2(self.x(t), self.rect.bottom() - 4.0);
            self.text(at, Align2::CENTER_BOTTOM, fmt_time(t, digits), self.t.text_muted);
        }
    }

    fn dashed(&self, t: f64, color: Color32, dash: f32) {
        let x = self.x(t);
        let ends = [pos2(x, self.plot.top()), pos2(x, self.plot.bottom())];
        self.painter.extend(Shape::dashed_line(&ends, Stroke::new(1.0, color), dash, 3.0));
    }

    /// A dashed line with its number at an end.
    fn tagged(&self, t: f64, label: &str, color: Color32, dash: f32, top: bool) {
        self.dashed(t, color, dash);
        let text = self.painter.layout_no_wrap(label.into(), FontId::proportional(11.0), self.t.bg_panel);
        let y = if top { self.plot.top() + 8.0 } else { self.plot.bottom() - 8.0 };
        let tag = Rect::from_center_size(pos2(self.x(t), y), vec2((text.size().x + 6.0).max(14.0), 14.0));
        self.painter.rect_filled(tag, 0.0, color);
        self.painter.galley(tag.center() - text.size() / 2.0, text, self.t.bg_panel);
    }

    /// Mission items as they started or were reached, numbered at the foot.
    fn mission(&self, r: &Review) {
        let Some(s) = r.summary() else { return };
        // The last line, and the last number.
        let (mut line, mut tag) = (f32::MIN, f32::MIN);
        for e in s.mission_events.iter().filter(|e| self.view.has(e.time)) {
            let x = self.x(e.time);
            if x - tag >= 24.0 {
                self.tagged(e.time, &e.seq.to_string(), self.t.accent, 3.0, false);
                (line, tag) = (x, x);
            } else if x - line >= 2.0 {
                self.dashed(e.time, self.t.accent, 3.0);
                line = x;
            }
        }
    }

    /// The vehicle's messages: a short tick each at the top, the errors over the others.
    fn messages(&self, r: &Review, g: &Graph) {
        let Some(s) = r.summary() else { return };
        let levels = g.levels().get();
        let all = [
            (Level::Info, self.t.text_muted, 6.0),
            (Level::Warn, self.t.warn, 10.0),
            (Level::Error, self.t.danger, 10.0),
        ];
        for (level, color, height) in all.into_iter().filter(|l| levels.has(l.0)) {
            let mut last = f32::MIN;
            for m in s.texts.iter().filter(|m| level_of(m.severity) == level && self.view.has(m.time)) {
                let x = self.x(m.time);
                if x != last {
                    let y = self.plot.top();
                    self.painter.vline(x, y..=y + height, Stroke::new(2.0, color));
                    last = x;
                }
            }
        }
    }

    fn selection(&self, s: Span) {
        let painter = self.painter.with_clip_rect(self.plot.expand(1.0).intersect(self.painter.clip_rect()));
        let band = Rect::from_x_y_ranges(self.x(s.from)..=self.x(s.to), self.plot.y_range());
        painter.rect_filled(band, 0.0, self.t.accent_dim.gamma_multiply(0.18));
        for x in [band.left(), band.right()] {
            painter.vline(x, band.y_range(), Stroke::new(1.0, self.t.accent));
        }
    }

    fn playhead(&self, t: f64) {
        self.vline(t, 1.5, self.t.text);
        let (x, y) = (self.x(t), self.plot.top());
        let mark = vec![pos2(x - 5.0, y - 6.0), pos2(x + 5.0, y - 6.0), pos2(x, y)];
        self.painter.add(Shape::convex_polygon(mark, self.t.text, Stroke::NONE));
    }

    /// The moment pointed at, with a dot on each line.
    fn cursor(&self, g: &Graph, axes: &[Option<AxisRange>; 2], at: f64) {
        self.vline(at, 1.0, self.t.text_muted);
        for p in &g.plotted {
            let v = p.data.as_ref().and_then(|d| d.at(at));
            let Some((axis, v)) = range_of(axes, p.axis).zip(v) else { continue };
            let c = pos2(x_of(self.plot, self.view, at), axis.y(self.plot, v));
            self.painter.circle(c, 4.0, line_color(&self.t, p.color), Stroke::new(2.0, self.t.bg_panel));
        }
    }

    /// What the graph shows at the pointer, beside it on the side with more room.
    fn tip(&self, r: &Review, g: &Graph) {
        let t = self.t;
        let Some(at) = r.cursor.filter(|at| self.view.has(*at) && !g.plotted.is_empty()) else {
            return;
        };
        type Row = (Option<Color32>, Vec<(String, bool, Color32)>);
        let plain = |s: String| -> Row { (None, vec![(s, false, t.text_muted)]) };
        let mode = r.mode_at(at).map_or(String::new(), |m| format!(" · {m}"));
        let mut rows = vec![plain(format!("{}{mode}", fmt_time(at, 2)))];
        for p in &g.plotted {
            let v = p.data.as_ref().and_then(|d| d.at(at));
            let unit = r.unit_of(&p.id).filter(|_| v.is_some()).map_or(String::new(), |u| format!(" {u}"));
            let value = v.map_or("—".into(), |v| fmt_value(Some(v)));
            let parts = vec![(format!("{}: ", p.id), false, t.text), (value, true, t.text), (unit, false, t.text)];
            rows.push((Some(line_color(&t, p.color)), parts));
        }
        let near = self.view.len() / 150.0;
        rows.extend(r.event_near(at, near).filter(|_| g.mission().get()).map(|e| plain(event_text(e))));
        rows.extend(
            r.text_near(at, near, g.levels().get())
                .filter(|_| g.messages().get())
                .map(|m| plain(m.text.clone())),
        );
        let mut rule = None;
        if let Some(s) = g.selection().filter(|s| s.has(at)) {
            rule = Some(rows.len());
            rows.push(plain(tr!("Selection ({selLength})", selLength = fmt_time(s.len(), 2))));
            match g.stats() {
                None => rows.push(plain("…".into())),
                Some(fits) => rows.extend(fits.iter().zip(&g.plotted).map(|(f, p)| {
                    let parts = [
                        (format!("{} ", tr!("lowest value" => "min")), f.min),
                        (format!(" · {} ", tr!("highest value" => "max")), f.max),
                        (format!(" · {} ", tr!("average" => "mean")), f.mean),
                    ];
                    let parts = if f.count == 0 {
                        vec![(tr!("no samples").to_string(), false, t.text_muted)]
                    } else {
                        parts
                            .into_iter()
                            .flat_map(|(n, v)| [(n, false, t.text), (fmt_value(v), true, t.text)])
                            .collect()
                    };
                    (Some(line_color(&t, p.color)), parts)
                })),
            }
        }
        let lay_out = |(swatch, parts): Row| {
            let mut job = LayoutJob::default();
            for (text, bold, color) in parts {
                let font = if bold { theme::bold(t.font_size) } else { FontId::proportional(t.font_size) };
                job.append(&text, 0.0, TextFormat::simple(font, color));
            }
            (swatch, self.painter.layout_job(job))
        };
        let galleys: Vec<(Option<Color32>, Arc<Galley>)> = rows.into_iter().map(lay_out).collect();
        let indent = |swatch: &Option<Color32>| if swatch.is_some() { 14.0 } else { 0.0 };
        let width = galleys.iter().map(|(s, g)| g.size().x + indent(s)).fold(0.0, f32::max);
        let gap = if rule.is_some() { 7.0 } else { 0.0 };
        let height = galleys.iter().map(|(_, g)| g.size().y + 1.0).sum::<f32>() + gap;
        let size = vec2(width + 16.0, height + 8.0);
        let x = x_of(self.plot, self.view, at);
        let left = if x > self.rect.center().x { x - 10.0 - size.x } else { x + 10.0 };
        let back = Rect::from_min_size(pos2(left, self.rect.top() + 20.0), size);
        let border = Stroke::new(1.0, t.border);
        self.painter.rect(back, 4.0, t.bg_raised, border, egui::StrokeKind::Inside);
        let mut at = back.min + vec2(8.0, 4.0);
        for (i, (swatch, g)) in galleys.into_iter().enumerate() {
            if rule == Some(i) {
                self.painter.hline(at.x..=back.right() - 8.0, at.y + 3.5, border);
                at.y += gap;
            }
            if let Some(c) = swatch {
                let mark = Rect::from_center_size(pos2(at.x + 5.0, at.y + g.size().y / 2.0), vec2(10.0, 3.0));
                self.painter.rect_filled(mark, 2.0, c);
            }
            let down = g.size().y + 1.0;
            self.painter.galley(at + vec2(indent(&swatch), 0.0), g, t.text);
            at.y += down;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_and_ticks_are_round() {
        let a = axis_range(-24.3, 27.1, 6);
        assert_eq!((a.lo, a.hi), (-25.0, 30.0));
        assert_eq!(a.ticks, [-20.0, -10.0, 0.0, 10.0, 20.0, 30.0]);
        let flat = axis_range(5.0, 5.0, 6);
        assert!(flat.y(Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0)), 5.0).is_finite());
        assert_eq!((places(0.5), places(10.0), places(0.01)), (1, 0, 2));
        assert_eq!(time_ticks(Span { from: 1.3, to: 68.0 }, 6), (vec![15.0, 30.0, 45.0, 60.0], 0));
        assert_eq!(time_ticks(Span { from: 0.0, to: 0.01 }, 5).1, 3);
    }

    #[test]
    fn a_far_sample_is_cut_at_the_edge() {
        let mut p = vec![(0.0, 0.0), (10.0, 10.0)];
        cut(&mut p, Span { from: 4.0, to: 6.0 });
        assert_eq!(p, [(4.0, 4.0), (6.0, 6.0)]);
    }

    /// `MCS_BIG_LOG=big.bin cargo test --release --lib big_log -- --ignored --nocapture`, with a log
    /// of `--example fake_log`.
    #[test]
    #[ignore = "measures"]
    fn how_long_a_big_log_takes() {
        use std::time::Instant;
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let started = Instant::now();
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let file = std::env::var("MCS_BIG_LOG").unwrap();
        let id = (mcs_pages::screen::Screen::Review, String::new());
        let mut r = Review::new(Arc::new(mcs_vehicle::hub::Hub::new(|_| {})), Default::default(), &ctx);
        r.open(std::path::Path::new(&file));
        while r.doc.is_none() {
            assert!(r.error.is_none(), "{:?}", r.error);
            std::thread::sleep(std::time::Duration::from_millis(5));
            r.poll();
        }
        println!("opened: {:.0} ms", ms(started));
        for field in ["ATT.Roll", "ATT.Pitch", "ATT.Yaw", "ATT.DesRoll"] {
            let started = Instant::now();
            r.with_graph(&id, |r, g| g.toggle_plot(r, field, Axis::Left));
            while r.with_graph(&id, |_, g| g.plotted.iter().any(|p| p.data.is_none())) {
                std::thread::sleep(std::time::Duration::from_millis(1));
                r.poll();
            }
            let n = r.with_graph(&id, |_, g| g.plotted.last().and_then(|p| p.data.as_ref()).map_or(0, |d| d.len()));
            println!("{field}: {n} samples read and prepared in {:.0} ms", ms(started));
        }
        let mut panel = GraphPanel {
            show_fields: false,
            ..Default::default()
        };
        let mut fields = Fields::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 800.0));
        for (name, zoom) in [("whole log", 1.0), ("1/10", 0.1), ("1/1000", 0.001)] {
            r.with_graph(&id, |r, g| {
                g.show_all(r);
                g.zoom_at(r, g.view.to / 3.0, zoom);
            });
            for (moving, how) in [(true, "panning"), (false, "at rest")] {
                let (mut worst, mut all, mut points) = (0.0f64, 0.0, 0);
                for i in 0..120 {
                    if moving {
                        r.with_graph(&id, |r, g| {
                            g.pan_by(r, g.view.len() * if zoom < 1.0 { 0.01 } else { 0.0 });
                            if zoom == 1.0 {
                                g.zoom_at(r, 0.0, if i % 2 == 0 { 0.99 } else { 1.0 / 0.99 });
                            }
                        });
                    }
                    let input = egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    };
                    let started = Instant::now();
                    let out = ctx.run_ui(input, |ui| r.with_graph(&id, |r, g| panel.ui(ui, r, g, &mut fields)));
                    let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
                    let took = ms(started);
                    points = shapes.len();
                    // The first ones make the font.
                    if i >= 5 {
                        worst = worst.max(took);
                        all += took / 115.0;
                    }
                }
                let lines: usize = panel.thinned.iter().map(|t| t.points.len()).sum();
                println!("{name}, {how}: {all:.2} ms a frame, at most {worst:.2}; {lines} points in {points} meshes");
            }
        }
    }
}
