//! The Quick and Status panels: the vehicle's readouts (`mcs_vehicle::readouts`), big or as a list.

use eframe::egui::{self, Align2, Color32, FontId, Sense, Stroke, Vec2, pos2, vec2};
use mcs_vehicle::readouts::{READOUTS, ReadoutDef, ReadoutValue};
use mcs_vehicle::vehicle::VehicleState;
use serde::{Deserialize, Serialize};

use crate::theme;
use crate::units::{self, Units};

/// The app's Quick colors.
const COLORS: [u32; 6] = [0xe8e05a, 0x6fd3ff, 0xff9a5a, 0x9cff6f, 0xff7ad9, 0xc9a6ff];
const FIELDS: [&str; 6] = ["altRel", "groundspeed", "wpDist", "yaw", "climb", "distHome"];
const MOST: usize = 24;

#[derive(Clone, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    /// 0xRRGGBB
    pub color: u32,
}

/// What Quick shows; kept with the layout.
#[derive(Clone, Serialize, Deserialize)]
pub struct Quick {
    pub fields: Vec<Field>,
    pub columns: usize,
    pub text_size: f32,
}

impl Default for Quick {
    fn default() -> Self {
        let fields = FIELDS.iter().zip(COLORS).map(|(id, color)| Field { id: (*id).into(), color });
        Self {
            fields: fields.collect(),
            columns: 2,
            text_size: 1.0,
        }
    }
}

fn def(id: &str) -> Option<&'static ReadoutDef> {
    READOUTS.iter().find(|d| d.id == id)
}

fn unit(d: &ReadoutDef, u: &Units) -> &'static str {
    d.quantity.map_or(d.unit.unwrap_or(""), |q| u.label(q))
}

/// The value as shown; "–" while unknown.
fn shown(d: &ReadoutDef, v: Option<&VehicleState>, u: &Units) -> String {
    match v.and_then(|v| v.readouts.get(d.id)) {
        Some(ReadoutValue::Number(n)) => match d.quantity {
            Some(q) => u.number(q, *n, d.decimals.into()),
            None => units::fixed(*n, d.decimals.into()),
        },
        Some(ReadoutValue::Text(s)) => s.clone(),
        None => "–".into(),
    }
}

/// A Quick color that can be read on a light theme too.
fn readable(rgb: u32, light: bool) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    let by = if light { 0.45 } else { 1.0 };
    let dim = |c: u8| (f32::from(c) * by) as u8;
    Color32::from_rgb(dim(r), dim(g), dim(b))
}

impl Quick {
    pub fn is_usable(&self) -> bool {
        (1..=MOST).contains(&self.fields.len()) && (1..=6).contains(&self.columns) && (0.5..=2.0).contains(&self.text_size)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, v: Option<&VehicleState>) {
        let t = theme::of(ui.ctx());
        let u = units::of(ui.ctx());
        let rows = self.fields.len().div_ceil(self.columns);
        let area = ui.available_rect_before_wrap();
        let cell = vec2(area.width() / self.columns as f32, area.height() / rows as f32);
        for i in 0..self.fields.len() {
            let at = area.min + vec2((i % self.columns) as f32 * cell.x, (i / self.columns) as f32 * cell.y);
            let rect = egui::Rect::from_min_size(at, cell);
            let r = ui.interact(rect, ui.scope_id().with(("quick", i)), Sense::click());
            let f = &self.fields[i];
            let (label, value) = match def(&f.id) {
                Some(d) if unit(d, &u).is_empty() => (d.label.to_string(), shown(d, v, &u)),
                Some(d) => (format!("{} ({})", d.label, unit(d, &u)), shown(d, v, &u)),
                None => (f.id.clone(), "–".into()),
            };
            draw(ui, rect.shrink(2.0), &label, &value, readable(f.color, t.light), self.text_size, t.text_muted);
            r.context_menu(|ui| self.menu(ui, i));
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(f) = self.fields.get_mut(i) else { return };
        ui.menu_button("Readout", |ui| {
            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                for d in READOUTS {
                    if ui.selectable_label(d.id == f.id, d.label).clicked() {
                        f.id = d.id.into();
                        ui.close();
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Color");
            for c in COLORS {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                let edge = if c == f.color { Color32::WHITE } else { Color32::BLACK };
                ui.painter()
                    .rect(rect, 3.0, readable(c, false), Stroke::new(1.5, edge), egui::StrokeKind::Inside);
                if r.clicked() {
                    f.color = c;
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Readouts");
            let mut n = self.fields.len();
            if ui.add(egui::DragValue::new(&mut n).range(1..=MOST)).changed() {
                let unused: Vec<_> = READOUTS.iter().filter(|d| self.fields.iter().all(|f| f.id != d.id)).collect();
                let mut unused = unused.into_iter();
                while self.fields.len() < n {
                    let Some(d) = unused.next() else { break };
                    let color = COLORS[self.fields.len() % COLORS.len()];
                    self.fields.push(Field { id: d.id.into(), color });
                }
                self.fields.truncate(n);
            }
            ui.label("Columns");
            ui.add(egui::DragValue::new(&mut self.columns).range(1..=6));
        });
        ui.add(egui::Slider::new(&mut self.text_size, 0.5..=2.0).text("Text size"));
        if ui.button("Reset").clicked() {
            *self = Self::default();
            ui.close();
        }
    }
}

fn draw(ui: &egui::Ui, rect: egui::Rect, label: &str, value: &str, color: Color32, scale: f32, muted: Color32) {
    let p = ui.painter_at(rect);
    let (w, h) = (rect.width(), rect.height());
    let chars = |s: &str, least: usize| s.chars().count().max(least) as f32;
    // Whole sizes: each one is a set of glyphs of its own on the GPU.
    let small = (0.14 * h).min(1.65 * w / chars(label, 12)).max(10.0).round();
    let big = ((0.56 * h).min(1.48 * w / chars(value, 4)) * scale).max(14.0).round();
    let label = p.layout_no_wrap(label.into(), FontId::proportional(small), muted);
    let value = p.layout_no_wrap(value.into(), theme::bold(big), color);
    let top = rect.center().y - (label.size().y + value.size().y) / 2.0;
    let x = |g: &egui::Galley| rect.center().x - g.size().x / 2.0;
    let below = top + label.size().y;
    p.galley(pos2(x(&label), top), label, muted);
    p.galley(pos2(x(&value), below), value, color);
}

/// The Status panel: every readout.
pub fn status(ui: &mut egui::Ui, v: Option<&VehicleState>) {
    const ROW: f32 = 22.0;
    let t = theme::of(ui.ctx());
    let u = units::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, READOUTS.len(), |ui, rows| {
        for d in &READOUTS[rows] {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let p = ui.painter_at(rect);
            p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, t.row_line));
            let font = FontId::proportional(t.font_size);
            let at = |f: f32| pos2(rect.left() + 4.0 + rect.width() * f, rect.center().y);
            p.text(at(0.0), Align2::LEFT_CENTER, d.label, font.clone(), t.text_muted);
            p.text(at(0.8), Align2::RIGHT_CENTER, shown(d, v, &u), theme::bold(t.font_size), t.text);
            p.text(at(0.82), Align2::LEFT_CENTER, unit(d, &u), font, t.text_muted);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_readouts_exist() {
        let q = Quick::default();
        assert!(q.is_usable() && q.fields.iter().all(|f| def(&f.id).is_some()));
        assert_eq!(shown(def("altRel").unwrap(), None, &units::METRIC), "–");
    }
}
