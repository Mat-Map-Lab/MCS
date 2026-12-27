//! What plugins draw on the 2D maps (src/panels/map/pluginOverlay.ts): lines, areas and points from
//! their GeoJSON, and markers, which the user may drag where the plugin allows it.

use std::borrow::Cow;
use std::sync::Arc;

use eframe::egui::{Color32, CursorIcon, Mesh, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, pos2, vec2};
use mcs_ui::tr;

use super::{guided, seen, vehicles};
use crate::camera::world;
use crate::gpu::MapGpu;
use crate::map_world::Track;
use crate::mission::draw::triangles;
use crate::services::plugins::drawings::{Drawings, Form};
use crate::theme;
use crate::tiles::Part;

const PIN: Vec2 = vec2(22.0, 30.0);
/// An area with more corners is only outlined: cutting it up would take too long.
const MOST_CORNERS: usize = 2000;

struct Area {
    color: Color32,
    triangles: Vec<[[f64; 2]; 3]>,
}

struct Pin {
    plugin: String,
    key: String,
    at: (f64, f64),
    label: String,
    hint: String,
    draggable: bool,
}

/// The same on all maps, made again when a plugin changes something.
#[derive(Default)]
pub struct Layer {
    /// None: no plugins here (a benchmark, a test).
    pub drawings: Option<Arc<Drawings>>,
    of: Option<(u64, Color32)>,
    pub lines: Vec<Track>,
    areas: Vec<Area>,
    dots: Vec<([f64; 2], Color32)>,
    pins: Vec<Pin>,
    /// "Plugin: …" of each that draws more than markers.
    pub credits: Vec<Vec<Part>>,
}

/// A marker held: its plugin, its id, from the pointer to its point, and where it is.
pub type Held = (String, String, Vec2, Pos2);

/// The outside and its holes as one outline: each hole joined to it where they are nearest.
fn joined(rings: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let area = |r: &[[f64; 2]]| -> f64 {
        let next = r.iter().cycle().skip(1);
        r.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum()
    };
    let Some((outside, holes)) = rings.split_first() else { return Vec::new() };
    let mut all = outside.clone();
    let turn = area(outside) > 0.0;
    for h in holes {
        let mut h = h.clone();
        if (area(&h) > 0.0) == turn {
            h.reverse();
        }
        let far = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let pairs = all
            .iter()
            .enumerate()
            .flat_map(|(i, a)| h.iter().enumerate().map(move |(k, b)| (i, k, far(a, b))));
        let Some((i, k, _)) = pairs.min_by(|a, b| a.2.total_cmp(&b.2)) else {
            continue;
        };
        h.rotate_left(k);
        let (Some(first), Some(from)) = (h.first(), all.get(i)) else { continue };
        let back = [*first, *from];
        all.splice(i + 1..i + 1, h.into_iter().chain(back));
    }
    all
}

/// Without the point that closes it.
fn ring(points: &[(f64, f64)]) -> Vec<[f64; 2]> {
    let mut r: Vec<[f64; 2]> = points.iter().map(|p| world(p.0, p.1)).collect();
    if r.len() > 1 && r.first() == r.last() {
        r.pop();
    }
    r
}

impl Layer {
    /// Before the maps of a frame are drawn.
    pub fn renew(&mut self, gpu: &MapGpu, accent: Color32) {
        let Some(drawings) = &self.drawings else { return };
        let of = (drawings.revision(), accent);
        // Nothing was ever drawn: the usual case.
        if of.0 == 0 || self.of.replace(of) == Some(of) {
            return;
        }
        (self.lines, self.areas, self.dots, self.pins, self.credits) = Default::default();
        for (id, d) in drawings.all() {
            if !d.overlays.is_empty() {
                self.credits.push(vec![(Cow::Owned(format!("Plugin: {}", d.name)), "")]);
            }
            for s in d.overlays.values().flat_map(|o| o.iter()) {
                let mut line = |points: &[(f64, f64)]| {
                    let color = s.stroke.unwrap_or(accent).gamma_multiply(s.stroke_opacity);
                    let mut t = Track::new(color, s.stroke_width);
                    t.append(gpu, &points.iter().map(|p| (world(p.0, p.1), 0.0)).collect::<Vec<_>>());
                    if s.stroke_width > 0.0 && s.stroke_opacity > 0.0 {
                        self.lines.push(t);
                    }
                };
                match &s.form {
                    Form::Point(p) => self.dots.push((world(p.0, p.1), s.marker_color.unwrap_or(accent))),
                    Form::Line(p) => line(p),
                    Form::Polygon(rings) => {
                        for r in rings {
                            let mut closed = r.clone();
                            closed.extend(r.first().filter(|f| Some(*f) != r.last()));
                            line(&closed);
                        }
                        if s.fill_opacity > 0.0 && rings.iter().map(Vec::len).sum::<usize>() <= MOST_CORNERS {
                            self.areas.push(Area {
                                color: s.fill.unwrap_or(accent).gamma_multiply(s.fill_opacity),
                                triangles: triangles(&joined(&rings.iter().map(|r| ring(r)).collect::<Vec<_>>())),
                            });
                        }
                    }
                }
            }
            for (key, m) in d.markers {
                let name = if m.label.is_empty() { &key } else { &m.label };
                let hint = if m.draggable {
                    tr!("{name} ({pluginTitle}): drag to move", name, pluginTitle = d.name)
                } else {
                    format!("{name} ({})", d.name)
                };
                self.pins.push(Pin {
                    plugin: id.clone(),
                    at: (m.lat, m.lon),
                    label: m.label,
                    hint,
                    draggable: m.draggable,
                    key,
                });
            }
        }
    }

    fn pin_at(&self, p: Pos2, place: impl Fn(f64, f64) -> Option<Pos2>) -> Option<(&Pin, Pos2)> {
        let pins = self.pins.iter().rev().filter_map(|pin| Some((pin, place(pin.at.0, pin.at.1)?)));
        pins.into_iter().find(|(_, at)| area(*at).contains(p))
    }

    /// Whether a drag from there moves a marker.
    pub fn grabs(&self, response: &Response, place: impl Fn(f64, f64) -> Option<Pos2>) -> bool {
        let at = response.hover_pos().filter(|_| !self.pins.is_empty());
        at.is_some_and(|p| self.pin_at(p, place).is_some_and(|(pin, _)| pin.draggable))
    }

    /// Drag a marker. True while one is held.
    pub fn input(
        &self,
        ui: &Ui,
        response: &Response,
        held: &mut Option<Held>,
        place: impl Fn(f64, f64) -> Option<Pos2>,
        ground: impl Fn(Pos2) -> Option<(f64, f64)>,
    ) -> bool {
        if self.pins.is_empty() {
            *held = None;
            return false;
        }
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && let Some((pin, at)) = self.pin_at(from, &place).filter(|p| p.0.draggable)
        {
            *held = Some((pin.plugin.clone(), pin.key.clone(), at - from, at));
        }
        if let Some(h) = held {
            if let Some(p) = response.interact_pointer_pos() {
                h.3 = p + h.2;
            }
            if response.drag_stopped() {
                if let (Some(d), Some((lat, lon))) = (&self.drawings, ground(h.3)) {
                    d.marker_moved(&h.0, &h.1, lat, lon);
                }
                *held = None;
                ui.ctx().request_repaint();
                return true;
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            return true;
        }
        if let Some((pin, _)) = response.hover_pos().and_then(|p| self.pin_at(p, &place)) {
            response.clone().on_hover_text_at_pointer(&pin.hint);
            if pin.draggable {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        false
    }

    /// The areas: under the lines. `flat`: not on a globe.
    pub fn under(&self, painter: &Painter, flat: bool, screen: impl Fn([f64; 2]) -> Option<Pos2>) {
        for a in &self.areas {
            let Some(first) = a.triangles.first().map(|t| t[0]) else { continue };
            let mut mesh = Mesh::default();
            if !flat {
                for t in a.triangles.iter().filter_map(|t| Some([screen(t[0])?, screen(t[1])?, screen(t[2])?])) {
                    let i = mesh.vertices.len() as u32;
                    t.into_iter().for_each(|p| mesh.colored_vertex(p, a.color));
                    mesh.add_triangle(i, i + 1, i + 2);
                }
                painter.add(Shape::mesh(mesh));
                continue;
            }
            // From one corner: each on its own would go the short way round the world.
            let (Some(from), Some(below)) = (screen(first), screen([first[0], first[1] + 0.01])) else {
                continue;
            };
            let scale = f64::from(below.y - from.y) / 0.01;
            for (i, t) in a.triangles.iter().enumerate() {
                for q in t {
                    let d = [q[0] - first[0], q[1] - first[1]].map(|d| (d * scale) as f32);
                    mesh.colored_vertex(from + Vec2::from(d), a.color);
                }
                let i = i as u32 * 3;
                mesh.add_triangle(i, i + 1, i + 2);
            }
            painter.add(Shape::mesh(mesh));
        }
    }

    /// Points and markers: over the lines.
    pub fn over(&self, painter: &Painter, rect: Rect, held: Option<&Held>, screen: impl Fn([f64; 2]) -> Option<Pos2>) {
        let black = Color32::from_black_alpha(153);
        for (at, color) in &self.dots {
            if let Some(p) = screen(*at).filter(|p| seen(rect, *p, 6.0)) {
                painter.circle(p, 5.0, *color, Stroke::new(1.0, black));
            }
        }
        let accent = theme::of(painter.ctx()).accent;
        for pin in &self.pins {
            let own = held.filter(|h| (&h.0, &h.1) == (&pin.plugin, &pin.key));
            let p = own.map_or_else(|| screen(world(pin.at.0, pin.at.1)), |h| Some(h.3));
            if let Some(p) = p.filter(|p| seen(rect, *p, 60.0)) {
                guided::pin(painter, p, PIN.x, accent, black);
                if !pin.label.is_empty() {
                    vehicles::label(painter, p + vec2(0.0, 2.0), &pin.label, 11.0);
                }
            }
        }
    }
}

fn area(point: Pos2) -> Rect {
    Rect::from_min_size(pos2(point.x - PIN.x / 2.0, point.y - PIN.y), PIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_stays_open() {
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        let covered = |rings: &[Vec<[f64; 2]>]| -> f64 {
            let one = |t: &[[f64; 2]; 3]| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0])).abs() / 2.0;
            triangles(&joined(rings)).iter().map(one).sum()
        };
        assert!((covered(&[square(0.0, 4.0)]) - 16.0).abs() < 1e-9);
        assert!((covered(&[square(0.0, 4.0), square(1.0, 2.0)]) - 15.0).abs() < 1e-9);
        assert!((covered(&[square(0.0, 9.0), square(1.0, 2.0), square(4.0, 7.0)]) - 71.0).abs() < 1e-9);
        assert!(joined(&[]).is_empty());
    }
}
