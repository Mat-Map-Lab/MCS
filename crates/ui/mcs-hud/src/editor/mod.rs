//! SETTINGS > AHRS / HUD (src/layout/HudLayoutEditor.tsx): the HUD's elements dragged on a live
//! preview, resized, shown or hidden. What changes is saved at once, and every HUD follows.

mod fields;
mod item;
pub(crate) mod presets;
mod sample;
mod snap;

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::LazyLock;
use std::time::Instant;

use egui::{
    self, Align, Align2, Color32, ComboBox, CursorIcon, Event, EventFilter, Id, Key as K, Layout as Lay, Pos2, Rect, Response, RichText, ScrollArea, Sense,
    Slider, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use mcs_vehicle::vehicle::VehicleState;

use super::layout::{self, LAYOUT, Layout, MAX_SCALE, MAX_WIDTH_SCALE, MIN_SCALE, Placement, Widget};
use super::{Behind, Hud, MESSAGE, draw, tapes};
use mcs_pages::setup_screen::Cx;
use mcs_platform::settings::Key;
use mcs_ui::confirm::Risky;
use mcs_ui::theme;
use mcs_ui::units;

const PREVIEW: Key<String> = Key::new("layout.hud.preview", || "demo".into());
const SHAPE: Key<String> = Key::new("layout.hud.shape", || MATCH.into());
const SNAP: Key<bool> = Key::new("layout.hud.snap", || true);
const GRID: Key<u32> = Key::new("layout.hud.grid", || 0);

/// As large as the HUD on FLIGHT, zoomed to fit.
const MATCH: &str = "match";
const SHAPES: [(&str, Option<Msg>, f32); 4] = [
    ("4:3", None, 4.0 / 3.0),
    ("16:9", None, 16.0 / 9.0),
    ("1:1", Some(msg!("HUD preview shape" => "Square")), 1.0),
    ("3:4", Some(msg!("HUD preview shape" => "Tall")), 0.75),
];
const GRIDS: [u32; 6] = [0, 4, 8, 12, 16, 24];

/// A side column.
const COLUMN: f32 = 266.0;
/// Below this the columns go under the HUD.
const WIDE: f32 = 1000.0;
/// How near (px on screen) an edge must come to a line to snap to it.
const REACH: f32 = 6.0;
const LOCKED: Msg = msg!("Screens and panels are locked (🔓 in the top bar unlocks them)");

fn muted(ui: &Ui, text: &str) -> RichText {
    RichText::new(text).size(12.0).color(theme::of(ui.ctx()).text_muted)
}

/// A section's heading, with something at its right.
fn head(ui: &mut Ui, title: &str, beside: impl FnOnce(&mut Ui)) {
    let size = theme::of(ui.ctx()).font_size;
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        ui.label(RichText::new(title).font(theme::bold(size)));
        ui.with_layout(Lay::right_to_left(Align::Center), beside);
    });
}

/// By where an element's middle is: its settings are on that side, the middle third's under the
/// HUD.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Center,
    Right,
}

fn side_of(x: f64) -> Side {
    match x {
        x if x < 0.4 => Side::Left,
        x if x > 0.6 => Side::Right,
        _ => Side::Center,
    }
}

struct Drag {
    id: String,
    /// The pointer and the element's middle where it began.
    from: Pos2,
    middle: Vec2,
    /// What it can snap to: the others don't move meanwhile.
    x: Vec<snap::Line>,
    y: Vec<snap::Line>,
}

#[derive(Default)]
pub struct Editor {
    selected: Option<String>,
    /// The column the chosen element's settings are in: they don't jump while it is dragged over.
    detail: Option<Side>,
    /// Bring the chosen element's row into view.
    show_row: bool,
    drag: Option<Drag>,
    /// What the dragged element is lined up with, across and down.
    met: [Vec<snap::Line>; 2],
    loading: presets::Loading,
    item: item::ItemEditor,
    angles: fields::Angles,
    horizon: fields::Horizons,
    /// The live preview's.
    hud: Hud,
    seen: Option<(u8, u64)>,
    locked: bool,
}

impl Editor {
    pub fn new(texts: super::Texts) -> Self {
        Self {
            hud: Hud::new(texts),
            ..Self::default()
        }
    }

    /// `locked`: screens and panels are, and so is the HUD.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, locked: bool) {
        self.locked = locked;
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        let t = theme::of(ui.ctx());
        let (left, main, right) = if all.width() >= WIDE {
            let (left, rest) = all.split_left_right_at_x(all.left() + COLUMN);
            let (main, right) = rest.split_left_right_at_x(all.right() - COLUMN);
            (left, main, right)
        } else {
            let (main, under) = all.split_top_bottom_at_fraction(0.58);
            let (left, right) = under.split_left_right_at_fraction(0.5);
            (left, main, right)
        };
        self.column(ui, cx, left, Side::Left);
        self.column(ui, cx, right, Side::Right);
        self.main(ui, cx, main);
        let line = Stroke::new(1.0, t.border);
        for r in [left, right] {
            ui.painter().rect_stroke(r, 0.0, line, StrokeKind::Inside);
        }
    }
}

/// A row of a list of elements: shown or hidden, a click on its name chooses it.
fn row(ui: &mut Ui, w: &Widget, p: &Placement, chosen: bool) -> (Response, bool) {
    let t = theme::of(ui.ctx());
    let fill = if chosen { t.accent.gamma_multiply(0.14) } else { Color32::TRANSPARENT };
    let r = egui::Frame::new()
        .fill(fill)
        .corner_radius(3.0)
        .inner_margin(egui::Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                let mut on = p.visible;
                if ui.checkbox(&mut on, "").changed() {
                    layout::change(&w.id, |p| p.visible = on);
                }
                ui.add(egui::Label::new(w.label.as_ref()).selectable(false).truncate().sense(Sense::click()))
                    .on_hover_text(w.hint)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
            })
            .inner
        });
    (r.response, r.inner)
}

fn scale_row(ui: &mut Ui, name: &str, value: f64, most: f64) -> Option<f64> {
    let mut v = value;
    ui.horizontal(|ui| {
        fields::named(ui, 52.0, name);
        ui.spacing_mut().slider_width = 130.0;
        let slider = Slider::new(&mut v, MIN_SCALE..=most).step_by(0.05).show_value(false);
        let r = ui.add(slider.clamping(egui::SliderClamping::Never));
        ui.label(format!("{:.0}%", value * 100.0));
        r.changed().then_some(v)
    })
    .inner
}

impl Editor {
    fn choose(&mut self, id: Option<String>) {
        if let Some(id) = &id {
            let left = side_of(LAYOUT.get().place(id).x) == Side::Left;
            self.detail = Some(if left { Side::Left } else { Side::Right });
            self.show_row = true;
        }
        self.selected = id;
    }

    fn column(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, area: Rect, side: Side) {
        ui.painter().rect_filled(area, 0.0, theme::of(ui.ctx()).bg_panel);
        let at = UiBuilder::new().id_salt(("hud column", side == Side::Left)).max_rect(area.shrink(1.0));
        let mut ui = ui.new_child(at);
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if side == Side::Left {
                section(ui, 0, |ui| {
                    if self.loading.ui(ui) {
                        self.selected = None;
                    }
                });
                section(ui, 1, |ui| self.elements(ui, cx, side));
                fold(ui, 2, tr!("Speed tape"), |ui| fields::speed_tape(ui, cx.p));
            } else {
                section(ui, 0, |ui| self.elements(ui, cx, side));
                fold(ui, 1, tr!("Altitude tape"), fields::altitude_tape);
                fold(ui, 2, tr!("Angle of attack gauge"), |ui| self.angles.ui(ui));
                fold(ui, 3, tr!("Horizon (AHI)"), |ui| self.horizon.ui(ui));
            }
        });
    }

    /// One side's elements, and the settings of the one chosen.
    fn elements(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, side: Side) {
        let (title, about) = match side {
            Side::Left => (tr!("Left side"), tr!("left third of the HUD")),
            _ => (tr!("Right side"), tr!("right third of the HUD")),
        };
        head(ui, title, |ui| {
            ui.label(muted(ui, about));
        });
        let (now, widgets) = (LAYOUT.get(), layout::widgets());
        ui.spacing_mut().item_spacing.y = 1.0;
        if !self.rows(ui, &now, &widgets, side) {
            ui.label(muted(ui, tr!("Nothing here: drag an element over.")));
        }
        ui.spacing_mut().item_spacing.y = 5.0;
        let chosen = widgets.iter().find(|w| self.selected.as_deref() == Some(&w.id));
        if let Some(w) = chosen.filter(|_| self.detail == Some(side)) {
            ui.separator();
            ui.push_id(&w.id, |ui| self.details(ui, cx, w, now.place(&w.id)));
        }
    }

    /// False: there is none.
    fn rows(&mut self, ui: &mut Ui, now: &Layout, widgets: &[Widget], side: Side) -> bool {
        let mut any = false;
        for w in widgets {
            let p = now.place(&w.id);
            if side_of(p.x) != side {
                continue;
            }
            any = true;
            let chosen = self.selected.as_deref() == Some(&w.id);
            let (r, clicked) = if side == Side::Center {
                // As wide as its name, so the next one goes beside it.
                let font = egui::TextStyle::Body.resolve(ui.style());
                let name = ui.painter().layout_no_wrap(w.label.to_string(), font, Color32::WHITE).size().x;
                let (at, _) = ui.allocate_exact_size(vec2(name + 44.0, 24.0), Sense::hover());
                let mut ui = ui.new_child(UiBuilder::new().id_salt(&w.id).max_rect(at));
                row(&mut ui, w, &p, chosen)
            } else {
                ui.push_id(&w.id, |ui| row(ui, w, &p, chosen)).inner
            };
            if chosen && std::mem::take(&mut self.show_row) {
                r.scroll_to_me(None);
            }
            if clicked {
                self.choose(Some(w.id.to_string()));
            }
        }
        any
    }

    fn details(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, w: &Widget, p: Placement) {
        let id = w.id.as_ref();
        ui.label(RichText::new(w.label.as_ref()).font(theme::semibold(13.0)));
        ui.label(muted(ui, w.hint));
        if w.is_item() {
            self.item.ui(ui, id, &cx.commands.hub, cx.vehicle.map(|v| v.sysid));
        }
        let own = w.own_width();
        if let Some(n) = scale_row(ui, if own { tr!("Height") } else { tr!("Size") }, p.scale, MAX_SCALE) {
            // A width that still follows the height is kept, so only the height changes.
            let width = own.then(|| p.width());
            layout::change(id, |p| (p.scale, p.width_scale) = (n, width.or(p.width_scale)));
        }
        if own && let Some(n) = scale_row(ui, tr!("Width"), p.width(), MAX_WIDTH_SCALE) {
            layout::change(id, |p| p.width_scale = Some(n));
        }
        ui.horizontal(|ui| {
            ui.label(tr!("Position"));
            for (name, hint, share, across) in [
                ("X", tr!("Center left-right, as % of the HUD (50 = center)"), p.x, true),
                ("Y", tr!("Center up-down, as % of the HUD (50 = center)"), p.y, false),
            ] {
                ui.label(name);
                let mut n = share * 100.0;
                let r = units::Input::plain().width(44.0).range(0.0, 100.0).ui(ui, (id, name), &mut n);
                if r.on_hover_text(hint).changed() {
                    layout::change(id, |p| *(if across { &mut p.x } else { &mut p.y }) = n / 100.0);
                }
                ui.label("%");
            }
        });
        ui.horizontal(|ui| {
            let center = tr!("button: center an element" => "Center");
            let hint = tr!("Center on the HUD's vertical center line (left-right)");
            if ui.button(format!("{center} ↔")).on_hover_text(hint).clicked() {
                layout::change(id, |p| p.x = 0.5);
            }
            if ui
                .button(format!("{center} ↕"))
                .on_hover_text(tr!("Center on the horizon line (up-down)"))
                .clicked()
            {
                layout::change(id, |p| p.y = 0.5);
            }
        });
        ui.horizontal(|ui| {
            let text = egui::Button::new(if p.visible { tr!("Hide") } else { tr!("Show") }).min_size(vec2(48.0, 0.0));
            if ui.add(text).clicked() {
                layout::change(id, |p| p.visible = !p.visible);
            }
            if !w.is_item() {
                if ui.button(tr!("Reset element")).clicked() {
                    let mut l = LAYOUT.get();
                    l.reset(id);
                    LAYOUT.set(&l);
                }
                return;
            }
            let locked = self.locked;
            let hint = if locked {
                LOCKED.tr()
            } else {
                tr!("Delete this item (Hide keeps it for later)")
            };
            let deleted = ui.add_enabled_ui(!locked, |ui| {
                let b = Risky::new("delete", ("hud item", id), tr!("Delete item")).question(tr!("Delete it?"));
                b.ui(ui, hint)
            });
            if deleted.inner {
                item::delete(id);
                let mut l = LAYOUT.get();
                l.reset(id);
                LAYOUT.set(&l);
                self.selected = None;
            }
        });
    }

    /// The preview with its tools above and the middle's elements under it.
    fn main(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, area: Rect) {
        let t = theme::of(ui.ctx());
        let mut ui = ui.new_child(UiBuilder::new().id_salt("hud main").max_rect(area));
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing.y = 0.0;
        let match_size = Hud::main_size(ui.ctx());
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(&mut ui, |ui| tools(ui, match_size));
        let top = ui.min_rect().bottom();
        ui.painter().hline(area.x_range(), top, Stroke::new(1.0, t.border));

        const BAR: f32 = 82.0;
        let (stage, bar) = area.with_min_y(top + 1.0).split_top_bottom_at_y(area.bottom() - BAR);
        ui.painter().rect_filled(bar, 0.0, t.bg_panel);
        ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0, t.border));
        let mut under = ui.new_child(UiBuilder::new().id_salt("hud middle").max_rect(bar.shrink2(vec2(10.0, 6.0))));
        self.middle(&mut under);
        if stage.height() > 40.0 && stage.width() > 40.0 {
            self.stage(&mut ui, cx, stage, match_size);
        }
    }

    fn middle(&mut self, ui: &mut Ui) {
        ui.horizontal_top(|ui| {
            let title = RichText::new(tr!("the middle of the HUD" => "Center")).font(theme::bold(theme::of(ui.ctx()).font_size));
            let hint = tr!("Elements in the middle third of the HUD; their settings show in the right column");
            ui.label(title).on_hover_text(hint);
            const ADD: f32 = 120.0;
            let list = vec2(ui.available_width() - ADD, ui.available_height());
            ui.allocate_ui_with_layout(list, Lay::top_down(Align::Min), |ui| {
                ScrollArea::vertical().id_salt("center").auto_shrink(false).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                        self.rows(ui, &LAYOUT.get(), &layout::widgets(), Side::Center);
                    });
                });
            });
            let locked = self.locked;
            let hint = if locked {
                LOCKED.tr()
            } else {
                tr!("Add a line of your own text with a live value in it: any of the vehicle's readouts, sensors, batteries, servos…")
            };
            let r = ui.add_enabled(!locked, egui::Button::new(tr!("Add user item")));
            if r.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
                // In the middle under the horizon, each a line lower than the last.
                let line = layout::widgets().iter().filter(|w| w.is_item()).count() % 6;
                let id = item::add();
                layout::change(&id, |p| (p.x, p.y, p.visible) = (0.5, 0.6 + line as f64 * 0.05, true));
                self.choose(Some(id));
            }
        });
    }

    fn stage(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, area: Rect, match_size: Option<Vec2>) {
        ui.painter().rect_filled(area, 0.0, Color32::from_rgb(0x15, 0x17, 0x1a));
        let back = ui.interact(area, Id::unique("hud stage"), Sense::click());
        if back.clicked() {
            self.selected = None;
            back.request_focus();
        }
        let room = area.size() - Vec2::splat(24.0);
        let shape = SHAPE.get();
        // Its own size, and how much larger it is shown.
        let (size, zoom) = match match_size.filter(|_| shape == MATCH) {
            Some(s) => (s, (room.x / s.x).min(room.y / s.y)),
            None => {
                let ratio = SHAPES.iter().find(|s| s.0 == shape).map_or(4.0 / 3.0, |s| s.2);
                let w = room.x.min(room.y * ratio).floor();
                (vec2(w, (w / ratio).floor()), 1.0)
            }
        };
        let hud = Rect::from_center_size(area.center(), size * zoom);
        let u = layout::unit(size) * zoom;
        self.preview(ui, cx, hud, u);
        let grid = GRID.get();
        self.lines(ui, hud, grid);
        self.boxes(ui, hud, u, grid);
        self.keys(ui, &back, hud, u, zoom);
        ui.painter()
            .rect_stroke(hud, 0.0, Stroke::new(1.0, theme::of(ui.ctx()).border), StrokeKind::Outside);
    }

    fn preview(&mut self, ui: &mut Ui, cx: &Cx<'_>, hud: Rect, u: f32) {
        static SAMPLE: LazyLock<VehicleState> = LazyLock::new(sample::vehicle);
        let sample = PREVIEW.get() != "live";
        let v = if sample { Some(&*SAMPLE) } else { cx.vehicle };
        let now = Instant::now();
        let seen = v.map(|v| (v.sysid, v.packets_received));
        if self.seen != seen || seen.is_none() {
            self.hud.update(v, now);
            self.seen = seen;
        }
        let playing = cx.commands.hub.playback().filter(|_| !sample).map(|p| p.status());
        self.hud.want();
        self.hud.follow(ui.ctx(), v.filter(|_| !sample), cx.params, &cx.commands.hub, playing.as_ref());
        let look = draw::Look::saved();
        let message = v.filter(|_| !sample).and_then(|v| cx.messages.latest_of(v.sysid, MESSAGE));
        let (mut scene, moving) = self.hud.scene(ui.ctx(), v, message, Behind::Horizon, &look);
        scene.editing = true;
        if sample {
            scene.sample = true;
            scene.logic.clear();
            // As it is: its limits are made up where the vehicle's aren't known.
            scene.angles = [12.0, 4.0, 35.0];
            scene.limits = tapes::limit_speeds(&look.bands, cx.p, true);
        }
        draw::draw(&ui.painter_at(hud), hud, u, &look, &scene);
        if moving {
            mcs_pages::motion::draw_on(ui.ctx());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }

    /// The grid, and what the element being dragged is lined up with.
    fn lines(&self, ui: &Ui, hud: Rect, grid: u32) {
        let p = ui.painter_at(hud);
        let draw = |across: bool, at: f32, color: Color32, dashed: bool| {
            let [a, b] = if across {
                [pos2(hud.left() + at, hud.top()), pos2(hud.left() + at, hud.bottom())]
            } else {
                [pos2(hud.left(), hud.top() + at), pos2(hud.right(), hud.top() + at)]
            };
            let line = Stroke::new(1.0, color);
            if dashed {
                p.extend(egui::Shape::dashed_line(&[a, b], line, 4.0, 4.0));
            } else {
                p.line_segment([a, b], line);
            }
        };
        for (across, span, met) in [(true, hud.width(), &self.met[0]), (false, hud.height(), &self.met[1])] {
            for i in 1..grid {
                let alpha = if i * 2 == grid { 82 } else { 36 };
                draw(across, span * i as f32 / grid as f32, Color32::from_white_alpha(alpha), false);
            }
            for l in met {
                let color = match l.kind {
                    snap::Kind::Center => Color32::from_rgb(0xff, 0x4f, 0xd8),
                    snap::Kind::Edge | snap::Kind::Element => Color32::from_rgb(0x33, 0xd6, 0xff),
                    snap::Kind::Mirror(_) => Color32::from_rgb(0xff, 0xb0, 0x20),
                    snap::Kind::Grid => Color32::from_white_alpha(230),
                };
                draw(across, l.at, color, false);
                if let snap::Kind::Mirror(of) = l.kind {
                    // The other element's line, and the middle between them.
                    draw(across, of, color, true);
                    draw(across, span / 2.0, color.gamma_multiply(0.6), true);
                }
            }
        }
    }

    /// Every element's box, to grab.
    fn boxes(&mut self, ui: &mut Ui, hud: Rect, u: f32, grid: u32) {
        let t = theme::of(ui.ctx());
        let (now, widgets) = (LAYOUT.get(), layout::widgets());
        let shown: Vec<(&Widget, Rect)> = widgets
            .iter()
            .filter(|w| now.place(&w.id).visible)
            .map(|w| (w, w.rect(hud, u, &now.place(&w.id))))
            .collect();
        for (w, r) in &shown {
            let id = w.id.as_ref();
            let a = ui.interact(*r, Id::unique(("hud box", id)), Sense::click_and_drag());
            let a = a.on_hover_cursor(CursorIcon::Move);
            if a.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) || a.clicked() {
                self.choose(Some(id.to_string()));
                ui.memory_mut(|m| m.request_focus(Id::unique("hud stage")));
            }
            if a.drag_started() {
                let others = shown.iter().filter(|o| o.0.id != w.id).map(|o| o.1.translate(-hud.min.to_vec2()));
                let (across, down): (Vec<_>, Vec<_>) = others.map(|r| ((r.left(), r.width()), (r.top(), r.height()))).unzip();
                self.drag = Some(Drag {
                    id: id.to_string(),
                    from: ui.input(|i| i.pointer.press_origin()).or(a.interact_pointer_pos()).unwrap_or(r.center()),
                    middle: r.center() - hud.min,
                    x: snap::lines(hud.width(), &across, grid),
                    y: snap::lines(hud.height(), &down, grid),
                });
            }
            if a.dragged()
                && let Some(to) = a.interact_pointer_pos()
            {
                self.pull(ui, w, hud, u, to);
            }
            if a.drag_stopped() {
                self.drag = None;
                self.met = Default::default();
            }
            if a.hovered() {
                for (up, _) in units::wheel_ticks(ui) {
                    let by = if up { 1.06 } else { 1.0 / 1.06 };
                    let step = |n: f64, most: f64| ((n * by * 1000.0).round() / 1000.0).clamp(MIN_SCALE, most);
                    layout::change(id, |p| {
                        // One with a width of its own keeps its shape.
                        p.width_scale = w.own_width().then(|| step(p.width(), MAX_WIDTH_SCALE)).or(p.width_scale);
                        p.scale = step(p.scale, MAX_SCALE);
                    });
                }
            }
            let chosen = self.selected.as_deref() == Some(id);
            let p = ui.painter();
            if chosen {
                p.rect(*r, 0.0, t.accent.gamma_multiply(0.12), Stroke::new(2.0, t.accent), StrokeKind::Inside);
                let g = p.layout_no_wrap(w.label.to_string(), theme::bold(11.0), Color32::BLACK);
                let tag = Rect::from_min_size(r.left_top() - vec2(0.0, g.size().y + 4.0), g.size() + vec2(12.0, 2.0));
                p.rect_filled(tag, 3.0, t.accent);
                p.text(tag.center(), Align2::CENTER_CENTER, w.label.as_ref(), theme::bold(11.0), Color32::BLACK);
            } else if a.hovered() {
                p.rect(*r, 0.0, Color32::from_white_alpha(15), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
            } else {
                let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                p.extend(egui::Shape::dashed_line(&c, Stroke::new(1.0, Color32::from_white_alpha(115)), 3.0, 3.0));
            }
            a.on_hover_text(w.label.as_ref());
        }
    }

    /// Move the element dragged to where the pointer has it.
    fn pull(&mut self, ui: &Ui, w: &Widget, hud: Rect, u: f32, to: Pos2) {
        let Some(d) = self.drag.as_ref().filter(|d| d.id == w.id) else { return };
        let middle = d.middle + (to - d.from);
        let share = |at: f32, span: f32| f64::from((at / span).clamp(0.0, 1.0));
        let (mut x, mut y) = (share(middle.x, hud.width()), share(middle.y, hud.height()));
        self.met = Default::default();
        if SNAP.get() && !ui.input(|i| i.modifiers.alt) {
            // As it will be drawn: it may be pushed in from an edge.
            let p = Placement {
                x,
                y,
                ..LAYOUT.get().place(&w.id)
            };
            let r = w.rect(hud, u, &p).translate(-hud.min.to_vec2());
            let (dx, across) = snap::snap(r.left(), r.width(), &d.x, REACH);
            let (dy, down) = snap::snap(r.top(), r.height(), &d.y, REACH);
            (x, y) = (share(r.center().x + dx, hud.width()), share(r.center().y + dy, hud.height()));
            self.met = [across, down];
        }
        layout::change(&w.id, |p| (p.x, p.y) = (x, y));
    }

    /// The arrows move the chosen element, by a pixel of the HUD or ten.
    fn keys(&mut self, ui: &Ui, stage: &Response, hud: Rect, u: f32, zoom: f32) {
        if !stage.has_focus() {
            return;
        }
        let ours = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(stage.id, ours));
        let Some(id) = self.selected.clone() else { return };
        let mut by = Vec2::ZERO;
        let mut leave = false;
        ui.input(|i| {
            for e in &i.events {
                let Event::Key {
                    key, pressed: true, modifiers, ..
                } = e
                else {
                    continue;
                };
                let step = if modifiers.shift { 10.0 } else { 1.0 };
                match key {
                    K::ArrowLeft => by.x -= step,
                    K::ArrowRight => by.x += step,
                    K::ArrowUp => by.y -= step,
                    K::ArrowDown => by.y += step,
                    K::Escape => leave = true,
                    _ => {}
                }
            }
        });
        if leave {
            self.selected = None;
        } else if by != Vec2::ZERO
            && let Some(w) = layout::widgets().iter().find(|w| w.id == id)
        {
            // From where it is drawn: it may be pushed in from an edge.
            let at = w.rect(hud, u, &LAYOUT.get().place(&id)).center() - hud.min + by * zoom;
            let share = |at: f32, span: f32| f64::from((at / span).clamp(0.0, 1.0));
            layout::change(&id, |p| (p.x, p.y) = (share(at.x, hud.width()), share(at.y, hud.height())));
        }
    }
}

/// Every other one darker, so it shows where each ends.
fn section(ui: &mut Ui, n: usize, body: impl FnOnce(&mut Ui)) {
    let t = theme::of(ui.ctx());
    let fill = if n.is_multiple_of(2) {
        t.bg
    } else {
        t.bg_panel.lerp_to_gamma(t.bg_raised, 0.6)
    };
    egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        body(ui);
    });
}

fn fold(ui: &mut Ui, n: usize, title: &str, body: impl FnOnce(&mut Ui)) {
    section(ui, n, |ui| {
        let title = RichText::new(title).font(theme::bold(theme::of(ui.ctx()).font_size));
        egui::CollapsingHeader::new(title).default_open(true).show_unindented(ui, body);
    });
}

fn shape_name((id, name, _): &(&'static str, Option<Msg>, f32)) -> &'static str {
    name.map_or(id, Msg::tr)
}

fn tools(ui: &mut Ui, match_size: Option<Vec2>) {
    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(muted(ui, tr!("Preview")));
        let live = PREVIEW.get() == "live";
        for (on, id, name) in [(!live, "demo", tr!("Sample data")), (live, "live", tr!("Live vehicle"))] {
            if ui.radio(on, name).clicked() {
                PREVIEW.set(&id.into());
            }
        }
        ui.separator();
        ui.label(muted(ui, tr!("Shape")));
        let mut shape = SHAPE.get();
        let match_name = match_size.map_or_else(
            || tr!("Match FLIGHT HUD (open FLIGHT once)").into(),
            |s| tr!("Match FLIGHT HUD ({hudW}×{hudH})", hudW = format!("{:.0}", s.x), hudH = format!("{:.0}", s.y)),
        );
        let name = SHAPES.iter().find(|s| s.0 == shape).map_or(match_name.as_str(), |s| shape_name(s));
        let r = ComboBox::from_id_salt("hud shape").selected_text(name).width(220.0).show_ui(ui, |ui| {
            let mut changed = ui.selectable_value(&mut shape, MATCH.into(), &match_name).changed();
            for s in &SHAPES {
                changed |= ui.selectable_value(&mut shape, s.0.into(), shape_name(s)).changed();
            }
            if changed {
                SHAPE.set(&shape);
            }
        });
        r.response.on_hover_text(
            tr!("Match FLIGHT HUD previews at the exact size of the HUD on the FLIGHT screen (what you see is what you get); the other shapes check how the layout adapts"),
        );
        ui.separator();
        let mut snap = SNAP.get();
        let hint = tr!("While dragging, line elements up with the HUD center (horizon), the edges, other elements, and the mirror image of other elements. Hold Alt to drag freely.");
        if ui.checkbox(&mut snap, tr!("Snap")).on_hover_text(hint).changed() {
            SNAP.set(&snap);
        }
        ui.label(muted(ui, tr!("Grid")));
        let mut grid = GRID.get();
        let name = |n: u32| if n == 0 { tr!("no grid" => "Off").into() } else { format!("{n} × {n}") };
        let r = ComboBox::from_id_salt("hud grid").selected_text(name(grid)).width(80.0).show_ui(ui, |ui| {
            for n in GRIDS {
                if ui.selectable_value(&mut grid, n, name(n)).changed() {
                    GRID.set(&grid);
                }
            }
        });
        r.response
            .on_hover_text(tr!("Show a grid that divides the HUD into equal parts (the center lines are always on it). With Snap on, elements also snap to it."));
        ui.separator();
        let text = muted(ui, tr!("Drag to move (Alt: no snap) · scroll to resize · arrows nudge (Shift ×10)"));
        ui.add(egui::Label::new(text).extend());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_is_listed_on_its_side() {
        assert_eq!([0.055, 0.4, 0.6, 0.945].map(side_of), [Side::Left, Side::Center, Side::Center, Side::Right]);
    }

    /// The sample shows every element.
    #[test]
    fn the_sample_has_a_value_for_everything() {
        let v = sample::vehicle();
        assert!(v.aoa.is_some() && v.ekf.is_some() && v.vibration.is_some() && v.flight_path.is_some() && v.prearm_ok == Some(false));
        let t = tapes::altitude(Some(&v), tapes::AltSource::Terrain);
        assert_eq!((t.value, t.stale), (Some(120.0), false));
        assert!(!tapes::speed(Some(&v), tapes::SpeedSource::Autopilot).dim);
    }
}
