//! What a map draws of its own, each shown or hidden in the Layers panel (src/panels/map/
//! dataLayers.ts). The setting lists the hidden ones, so a layer added later starts shown; one
//! that starts hidden is listed as "+id" once switched on.

use eframe::egui::{self, Color32, Response, Sense, Stroke, Ui, pos2, vec2};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::{guided, vehicles};
use crate::settings::Key;
use crate::theme;

/// Of a Flight Map, and of a Mission Map.
pub const HIDDEN: [Key<Vec<String>>; 2] = [Key::new("omniMap.flightHidden", Vec::new), Key::new("omniMap.planHidden", Vec::new)];
/// How many points of a vehicle's track are kept.
pub const TRACK_LENGTH: Key<usize> = Key::new("map.trackLength", || 500);
const LENGTHS: [usize; 8] = [50, 200, 500, 1000, 2000, 5000, 10_000, 20_000];

/// The 3D view's own settings (src/panels/map3d/Map3dPanel.tsx).
pub const HIDDEN_3D: Key<Vec<String>> = Key::new("map3d.hidden", Vec::new);
pub const EXAGGERATION: Key<f64> = Key::new("map3d.exaggeration", || 3.0);
pub const EXAGGERATIONS: [f64; 5] = [1.0, 1.5, 2.0, 3.0, 5.0];
/// What covers the terrain: "elevation" (colors by height) or "map".
pub const GROUND: Key<String> = Key::new("map3d.ground", || "elevation".into());
pub const EXPECTED: Key<bool> = Key::new("map3d.expectedPath", || false);
/// In 2D too, as the expected path.
pub const ANTENNA_LOS: Key<bool> = Key::new("map3d.antennaLos", || false);
pub const WAYPOINTS: Key<bool> = Key::new("map3d.waypoints", || true);

pub struct Layer {
    pub id: &'static str,
    pub label: Msg,
    pub color: Option<Color32>,
    pub hint: Msg,
    /// Hidden until switched on.
    pub off: bool,
}

const fn layer(id: &'static str, label: Msg, color: Option<Color32>, hint: Msg) -> Layer {
    Layer {
        id,
        label,
        color,
        hint,
        off: false,
    }
}

pub const TRACK: Layer = layer(
    "track",
    msg!("map layer: the flight track" => "Track"),
    Some(vehicles::TRACK),
    msg!("Where the vehicle has flown"),
);
pub const HEADING: Layer = layer(
    "heading",
    msg!("map layer: heading line" => "Heading"),
    Some(vehicles::HEADING),
    msg!("A line ahead of the vehicle's nose"),
);
pub const BEARING: Layer = layer(
    "bearing",
    msg!("Target bearing"),
    Some(vehicles::BEARING),
    msg!("A line toward the waypoint or point the vehicle is flying to (while armed)"),
);
pub const GUIDED: Layer = layer(
    "guided",
    msg!("Fly To Here point"),
    Some(guided::GREEN),
    msg!("Where the vehicle was sent with Fly To Here, while it is in Guided"),
);

pub const GRID: Layer = layer(
    "grid",
    msg!("map layer: lines on the ground" => "Grid"),
    Some(Color32::WHITE),
    msg!("Lines on the ground every 200 m (each 1 km one bolder), to show its height and slope where it is featureless"),
);
/// Its label has the interval.
pub const CONTOURS: Layer = layer(
    "contours",
    msg!("Contours"),
    Some(Color32::from_rgb(48, 32, 18)),
    msg!("Lines of equal ground height, each 5th one bolder; the interval follows the ground around the vehicle"),
);
/// The 3D view's track, as it saves it.
pub const TRAIL: Layer = Layer { id: "trail", ..TRACK };

impl Layer {
    /// `list`: the map's setting.
    pub fn shown(&self, list: &[String]) -> bool {
        if self.off {
            list.iter().any(|x| x.strip_prefix('+') == Some(self.id))
        } else {
            list.iter().all(|x| x != self.id)
        }
    }

    pub fn show(&self, list: &mut Vec<String>, show: bool) {
        list.retain(|x| x.strip_prefix('+').unwrap_or(x) != self.id);
        match (self.off, show) {
            (true, true) => list.push(format!("+{}", self.id)),
            (false, false) => list.push(self.id.into()),
            _ => {}
        }
    }

    /// Its switch, with the color it is drawn in.
    pub fn ui(&self, ui: &mut Ui, list: &mut Vec<String>) {
        self.ui_as(ui, list, self.label.tr());
    }

    pub fn ui_as(&self, ui: &mut Ui, list: &mut Vec<String>, label: &str) {
        let mut on = self.shown(list);
        if switch(ui, &mut on, label, Swatch::of(self.color), self.hint.tr()).changed() {
            self.show(list, on);
        }
    }
}

/// Everything in the panel smaller, for a map too low to show it whole.
pub fn shrink(ui: &mut Ui, scale: f32) {
    if scale >= 1.0 {
        return;
    }
    let style = ui.style_mut();
    for font in style.text_styles.values_mut() {
        font.size *= scale;
    }
    let s = &mut style.spacing;
    s.item_spacing.y *= scale;
    s.interact_size.y *= scale;
    s.button_padding.y *= scale;
}

/// As `shrink` left it.
fn scale(ui: &Ui) -> f32 {
    (ui.spacing().interact_size.y / 24.0).min(1.0)
}

/// Between a switch and its label.
#[derive(Clone, Copy)]
pub enum Swatch {
    /// The color the layer is drawn in.
    Color(Color32),
    /// A scale of them.
    Scale([Color32; 4]),
    /// Its section's other layers have one: the labels stay in line.
    Blank,
    /// No layer of its section has one.
    None,
}

impl Swatch {
    pub fn of(color: Option<Color32>) -> Self {
        color.map_or(Self::Blank, Self::Color)
    }
}

/// A row of the panel: the box, the layer's color, its name (styles.css, .layer-toggle).
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, swatch: Swatch, hint: &str) -> Response {
    const BOX: f32 = 13.0;
    const SWATCH: egui::Vec2 = vec2(14.0, 3.0);
    const GAP: f32 = 6.0;
    let t = theme::of(ui.ctx());
    let text = if ui.is_enabled() { t.text } else { t.text_muted };
    let galley = ui.painter().layout_no_wrap(label.into(), egui::TextStyle::Body.resolve(ui.style()), text);
    let from = BOX + GAP + if matches!(swatch, Swatch::None) { 0.0 } else { SWATCH.x + GAP };
    let (r, mut response) = ui.allocate_exact_size(vec2(from + galley.size().x, galley.size().y.max(18.0 * scale(ui))), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, label));
    let p = ui.painter();
    let square = egui::Rect::from_center_size(pos2(r.left() + BOX / 2.0, r.center().y), vec2(BOX, BOX));
    let (back, edge) = match (*on, response.hovered() || response.has_focus()) {
        (true, _) => (t.accent, t.accent),
        (false, true) => (t.bg_input, t.accent),
        (false, false) => (t.bg_input, t.text_muted),
    };
    let fade = if ui.is_enabled() { 1.0 } else { 0.5 };
    p.rect(
        square,
        2.5,
        back.gamma_multiply(fade),
        Stroke::new(1.0, edge.gamma_multiply(fade)),
        egui::StrokeKind::Inside,
    );
    if *on {
        let at = |x: f32, y: f32| square.min + vec2(x, y);
        p.add(egui::Shape::line(vec![at(3.0, 6.8), at(5.5, 9.3), at(10.0, 3.8)], Stroke::new(2.0, t.bg)));
    }
    let bar = egui::Rect::from_center_size(pos2(square.right() + GAP + SWATCH.x / 2.0, r.center().y), SWATCH);
    match swatch {
        Swatch::Color(c) => {
            p.rect_filled(bar, 1.0, c);
        }
        Swatch::Scale(all) => {
            let one = SWATCH.x / all.len() as f32;
            for (i, c) in all.into_iter().enumerate() {
                p.rect_filled(egui::Rect::from_min_size(bar.min + vec2(i as f32 * one, 0.0), vec2(one, SWATCH.y)), 0.0, c);
            }
        }
        Swatch::Blank | Swatch::None => {}
    }
    p.galley(pos2(r.left() + from, r.center().y - galley.size().y / 2.0), galley, text);
    response.on_hover_text(hint)
}

/// The heading of a section, under a line when another is above it.
pub fn section(ui: &mut Ui, text: &str) {
    let t = theme::of(ui.ctx());
    if ui.min_rect().height() > 0.0 {
        ui.add_space(5.0 * scale(ui));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.border));
        ui.add_space(3.0 * scale(ui));
    }
    ui.label(egui::RichText::new(text.to_uppercase()).font(theme::bold(11.0 * scale(ui))).color(t.text_muted));
}

/// A setting with its name at the left; `control` fills the rest of the row.
pub fn field<R>(ui: &mut Ui, name: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    const NAME: f32 = 82.0;
    let muted = theme::of(ui.ctx()).text_muted;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(NAME, ui.spacing().interact_size.y), Sense::hover());
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, name, font, muted);
        control(ui)
    })
    .inner
}

/// A drop-down filling its row; true when another was chosen.
pub fn choose<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: &mut T, all: &[T], name: impl Fn(T) -> String, hint: &str) -> bool {
    let before = *now;
    egui::ComboBox::from_id_salt(id)
        .selected_text(name(*now))
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, |ui| {
            for v in all {
                ui.selectable_value(now, *v, name(*v));
            }
        })
        .response
        .on_hover_text(hint);
    *now != before
}

/// The track's switch, its length at the right of the row.
pub fn track(ui: &mut Ui, layer: &Layer, list: &mut Vec<String>) {
    ui.horizontal(|ui| {
        layer.ui(ui, list);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), track_length);
    });
}

fn track_length(ui: &mut Ui) {
    let mut n = TRACK_LENGTH.get();
    let size = 11.0 * scale(ui);
    let small = |text: String| egui::RichText::new(text).size(size);
    egui::ComboBox::from_id_salt("track length")
        .selected_text(small(tr!("{count} pts", count = n)))
        .width(80.0)
        .show_ui(ui, |ui| {
            for l in LENGTHS {
                if ui.selectable_value(&mut n, l, tr!("{count} pts", count = l)).clicked() {
                    TRACK_LENGTH.set(&l);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_and_hidden_as_the_app_saves_it() {
        let off = Layer {
            off: true,
            ..layer("x", Msg::as_is("X"), None, Msg::as_is(""))
        };
        let on = layer("y", Msg::as_is("Y"), None, Msg::as_is(""));
        let mut list = Vec::new();
        assert!(on.shown(&list) && !off.shown(&list));
        off.show(&mut list, true);
        on.show(&mut list, false);
        assert_eq!(list, ["+x", "y"]);
        assert!(!on.shown(&list) && off.shown(&list));
        off.show(&mut list, false);
        on.show(&mut list, true);
        assert_eq!(list, [""; 0]);
    }
}
