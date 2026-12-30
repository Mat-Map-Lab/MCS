//! An overlay's settings in the Elements panel, and its shapes: from a file or drawn on a map, for
//! reference until a survey or a fence is made from one. Also the text and field helpers its neighbors use.

use eframe::egui::{self, FontId, Grid, TextFormat, Ui, vec2};
use mcs_mission::kml::Shape;
use mcs_mission::missionfile::MapOverlay;
use mcs_ui::tr;

use super::elements_ui::shapes;
use super::runway_ui::step;
use super::simplify_ui;
use super::survey_rows::overlay_areas;
use super::survey_ui::corners_button;
use super::tools::add_survey;
use crate::map_edit::MOST_HANDLES;
use crate::plan::drawn::{corners, kind_of, name_of, rings};
use crate::plan::{Drawing, Plan, ShapeKey, ShapeKind, shape_points};
use crate::theme;

/// The panel's text (13 is the rest of the app's).
pub(super) const FONT: f32 = 12.0;

/// In English: for the Messages panel. On screen: `tr!`.
pub fn plural(n: usize, one: &str, other: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { other })
}

const BOLD: char = '\u{1}';

/// A part that [`rich`] makes bold.
pub(super) fn bold(part: &str) -> String {
    format!("{BOLD}{part}{BOLD}")
}

/// Text with [`bold`] parts.
pub(super) fn rich(ui: &Ui, text: &str) -> egui::text::LayoutJob {
    let t = theme::of(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    for (i, part) in text.split(BOLD).enumerate().filter(|(_, part)| !part.is_empty()) {
        let format = if i % 2 == 1 {
            TextFormat::simple(theme::semibold(FONT), t.text)
        } else {
            TextFormat::simple(FontId::proportional(FONT), t.text_muted)
        };
        job.append(part, 0.0, format);
    }
    job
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

/// "2 polygons, 1 line, 3 points".
pub(super) fn describe(shapes: &[Shape]) -> String {
    let mut n = [0; 3];
    for s in shapes {
        *match s {
            Shape::Polygon { .. } => &mut n[0],
            Shape::Line { .. } => &mut n[1],
            Shape::Point { .. } => &mut n[2],
        } += 1;
    }
    let [polygons, lines, points] = n;
    let all = [
        (polygons, tr!("{n} polygon" | "{n} polygons" % polygons)),
        (lines, tr!("{n} line" | "{n} lines" % lines)),
        (points, tr!("{n} point" | "{n} points" % points)),
    ];
    let all: Vec<String> = all.into_iter().filter(|a| a.0 > 0).map(|a| a.1).collect();
    if all.is_empty() {
        tr!("a file with no shapes in it" => "nothing").into()
    } else {
        all.join(", ")
    }
}

pub(super) fn ui(ui: &mut Ui, plan: &mut Plan, id: u32) {
    let Some(o) = plan.overlay(id).cloned() else { return };
    let mut new = o.clone();
    Grid::new("overlay").num_columns(2).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
        ui.weak(tr!("Name"));
        if let Some(name) = name_cell(ui, id, &o.name, 200.0) {
            new.name = name;
        }
        ui.end_row();
        ui.weak(tr!("Color"));
        ui.scope(|ui| color_cell(ui, &mut new.color, tr!("Line color")));
        ui.end_row();
        ui.weak(tr!("Contents"));
        ui.label(describe(&o.shapes));
        ui.end_row();
        if !o.file.is_empty() {
            ui.weak(tr!("File"));
            let name = o.file.rsplit(['/', '\\']).next().unwrap_or_default();
            ui.label(name).on_hover_text(&o.file);
            ui.end_row();
        }
    });
    if new != o {
        let live = step(ui, plan, ui.scope_id().with("overlay changed"));
        plan.edit_overlay(id, live, |x| *x = new);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        // No points would show the whole mission.
        let points = shape_points(&o.shapes);
        let zoom = ui.add_enabled(!points.is_empty(), egui::Button::new(tr!("button: zoom the maps to it" => "Zoom")));
        if zoom.on_hover_text(tr!("Zoom the maps to this overlay")).clicked() {
            plan.fit = Some(points);
        }
        let from = overlay_areas(std::slice::from_ref(&o));
        ui.add_enabled_ui(!from.is_empty(), |ui| {
            ui.menu_button(tr!("New survey from it…"), |ui| shapes(ui, plan, from))
                .response
                .on_hover_text(tr!("Start a survey from one of its polygons or lines (it is copied)"))
                .on_disabled_hover_text(tr!("It has no polygons or lines to start from"));
        });
    });
    let clicked = if o.shapes.is_empty() { None } else { list(ui, plan, &o) };
    if let Some(k) = plan.shape() {
        shape(ui, plan, k);
    }
    // After the one selected so far: a name being typed is that one's.
    if let Some(k) = clicked {
        plan.select_shape(k);
        ui.ctx().request_repaint();
    }
    ui.add_space(4.0);
    ui.weak(tr!("Lines for reference: never sent to the vehicle"));
}

/// What a shape is called: its name, else its kind and place in the overlay.
pub(super) fn title(s: &Shape, i: usize) -> String {
    let n = i + 1;
    match (name_of(s), kind_of(s)) {
        ("", ShapeKind::Polygon) => tr!("Area {n}", n),
        ("", ShapeKind::Line) => tr!("Line {n}", n),
        ("", ShapeKind::Point) => tr!("Point {n}", n),
        (name, _) => name.into(),
    }
}

/// Its shapes. The one clicked, to select.
fn list(ui: &mut Ui, plan: &Plan, o: &MapOverlay) -> Option<ShapeKey> {
    let mut clicked = None;
    ui.add_space(6.0);
    let high = ui.spacing().interact_size.y;
    // Files have thousands: only those seen are drawn.
    let area = egui::ScrollArea::vertical().id_salt("shapes").max_height(140.0).auto_shrink([false, true]);
    area.show_rows(ui, high, o.shapes.len(), |ui, seen| {
        for i in seen {
            let Some(s) = o.shapes.get(i) else { continue };
            let k = ShapeKey { overlay: o.id, shape: i };
            let n = corners(s);
            let text = match kind_of(s) {
                ShapeKind::Point => title(s, i),
                ShapeKind::Line => format!("{} · {}", title(s, i), tr!("{n} point" | "{n} points" % n)),
                ShapeKind::Polygon => format!("{} · {}", title(s, i), tr!("{n} corner" | "{n} corners" % n)),
            };
            if ui.selectable_label(plan.shape() == Some(k), text).clicked() {
                clicked = Some(k);
            }
        }
    });
    clicked
}

/// The shape selected.
fn shape(ui: &mut Ui, plan: &mut Plan, k: ShapeKey) {
    let Some(s) = plan.shape_of(k).cloned() else { return };
    let kind = kind_of(&s);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.weak(tr!("Name"));
        let salt = (k.overlay, k.shape);
        if let Some(new) = name_cell(ui, salt, name_of(&s), 160.0) {
            plan.edit_shape(k, None, |s| {
                let (Shape::Polygon { name, .. } | Shape::Line { name, .. } | Shape::Point { name, .. }) = s;
                *name = new;
            });
        }
        if kind != ShapeKind::Point {
            let on = plan.drawing() == Some(Drawing::Shape(k));
            let r = corners_button(ui, on, kind == ShapeKind::Line);
            if on && r.is_pointer_button_down_on() {
                plan.keep_tool();
            }
            if r.clicked() {
                if on {
                    plan.put_down();
                } else {
                    plan.draw(Drawing::Shape(k));
                }
            }
        }
    });
    if corners(&s) > MOST_HANDLES {
        ui.weak(tr!("Over {n} corners: simplify it to move them on the map", n = MOST_HANDLES));
    }
    if kind != ShapeKind::Point && plan.drawing().is_none() {
        simplify_ui::ui(ui, plan, simplify_ui::Target::Shape(k), kind.least());
    }
    ui.horizontal_wrapped(|ui| uses(ui, plan, k, true));
}

/// What can be made of a shape, and deleting it: in the panel and in a map's menu
/// (where that of a locked overlay isn't deleted).
pub(super) fn uses(ui: &mut Ui, plan: &mut Plan, k: ShapeKey, can_delete: bool) {
    let Some(s) = plan.shape_of(k) else { return };
    let kind = kind_of(s);
    let whole = corners(s) >= kind.least();
    if kind != ShapeKind::Point {
        let hint = tr!("Start a survey from it (it is copied)");
        if ui.add_enabled(whole, egui::Button::new(tr!("New survey"))).on_hover_text(hint).clicked()
            && let Some(points) = rings(s).into_iter().next()
        {
            add_survey(plan, points, kind == ShapeKind::Line);
            return;
        }
    }
    if kind == ShapeKind::Polygon {
        let zones = [
            (tr!("Inclusion fence"), tr!("Make a fence polygon to stay inside from it (it is copied)"), true),
            (tr!("Exclusion fence"), tr!("Make a fence polygon to stay out of from it (it is copied)"), false),
        ];
        for (text, hint, inclusion) in zones {
            if ui.add_enabled(whole, egui::Button::new(text)).on_hover_text(hint).clicked() {
                plan.fence_from_shape(k, inclusion);
                return;
            }
        }
    }
    let delete = ui.add_enabled(can_delete, egui::Button::new(tr!("Delete shape")));
    if delete.on_disabled_hover_text(super::map_menu::LOCKED.tr()).clicked() {
        plan.remove_shape(k);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mission::elements_ui::{self, ElementsPanel};
    use crate::plan::Element;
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
    fn an_overlay_is_renamed_zoomed_to_and_made_a_survey() {
        let mut plan = Plan::default();
        let points = vec![[41.0, -87.0], [41.1, -87.1]];
        let line = Shape::Line {
            name: "road".into(),
            points,
            alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        plan.add_overlay("Void".into(), "void.kml".into(), Vec::new());
        plan.add_overlay("Roads".into(), "C:\\maps/roads.kml".into(), vec![line]);
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
        h.idle(draw);
        assert!(h.shows("1 line") && h.shows("nothing") && h.shows("roads.kml") && !h.shows("C:\\maps"));
        // The field, below the list's row.
        h.retype("Roads", "Main roads", draw);
        assert_eq!(h.plan.overlays()[1].name, "Roads", "not while typing");
        h.enter(draw);
        assert_eq!(h.plan.overlays()[1].name, "Main roads");
        h.click("Zoom", draw);
        assert_eq!(h.plan.fit.take().map(|f| f.len()), Some(2));
        h.click("New survey from it…", draw);
        h.click("Main roads: road", draw);
        assert!(h.plan.surveys()[0].line.is_some() && h.plan.element() == Some(Element::Survey(1)));
        h.click("Void", draw);
        h.click("Zoom", draw);
        assert_eq!(h.plan.fit, Some(Vec::new()), "an empty overlay is nowhere: still the survey's");
    }

    #[test]
    fn a_shape_is_picked_named_made_a_fence_and_deleted() {
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, None, None);
        let area = |name: &str, west: f64| Shape::Polygon {
            name: name.into(),
            outer: vec![[41.0, west], [41.0, west + 0.01], [41.01, west]],
            holes: Vec::new(),
            outer_alts: Vec::new(),
            hole_alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        plan.add_overlay("Farm".into(), "farm.kml".into(), vec![area("North", -87.0), area("", -87.1)]);
        let mut h = Hand::new(plan);
        let draw = &mut |u: &mut Ui, p: &mut Plan| ui(u, p, 1);
        h.idle(draw);
        assert!(h.shows("North · 3 corners") && !h.shows("Inclusion fence"));
        h.click("Area 2 · 3 corners", draw);
        assert_eq!(h.plan.shape(), Some(ShapeKey { overlay: 1, shape: 1 }));
        h.click("Exclusion fence", draw);
        assert_eq!(h.plan.doc(mcs_mission::MissionKind::Fence).rows().len(), 3);
        h.click("North · 3 corners", draw);
        h.click("Delete shape", draw);
        assert!(h.plan.overlay(1).unwrap().shapes == [area("", -87.1)] && h.plan.shape().is_none());
    }
}
