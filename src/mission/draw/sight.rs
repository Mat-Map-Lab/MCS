//! Antenna LOS on a map in 3D: the path in its colors, a line from each ground station to the
//! vehicle and to the point of the path under the mouse, the stations' tags and how long each
//! obstructed stretch and handover window is.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Response, Stroke, StrokeKind, vec2};
use mcs_map::antenna_los::LosStatus;

use super::paint::{DARK, Project};
use super::shapes::{At, Pen, at};
use super::{CASING, Now, casing, track};
use crate::camera::world;
use crate::map_world::Track;
use crate::mission::flown_path::Point;
use crate::mission::gcs_ui::{Station, short_time, status_label};
use crate::mission::los::{self, Found, KINDS, Kind, Los, Spot, Stretch};
use crate::mission::spline::continuous;
use crate::theme::{self, Theme};
use crate::units::{self, Quantity, Units};

/// Wider than the mission's line.
const WIDTH: f32 = 5.0;
/// How near (points) the mouse must be to the path.
const NEAR: f32 = 12.0;

/// A world point, and its altitude.
type Top = ([f64; 2], f64);

/// The path under the mouse, as this frame draws it.
pub struct Sight {
    /// Lines from the stations: from, to (world points, m AMSL).
    pub rays: Vec<(Top, Top, Color32)>,
    spot: Option<Spot>,
    pointer: Option<Pos2>,
}

fn color(k: Kind, t: &Theme) -> Color32 {
    match k {
        Kind::Of(s) => los::color(s),
        Kind::Overlap => t.los_overlap,
    }
}

pub(super) fn tracks(f: &Found, now: &Now) -> Vec<Track> {
    let points = |line: &[Point]| -> Vec<At> {
        let places: Vec<_> = line.iter().map(|p| p.0).collect();
        continuous(&places).into_iter().zip(line).map(|(p, (_, z))| at(p, *z as f32)).collect()
    };
    let mut all = Pen::default();
    f.lines.iter().for_each(|(_, l)| all.piece(points(l)));
    let of = |k: Kind| {
        let mut pen = Pen::default();
        f.lines.iter().filter(|l| l.0 == k).for_each(|(_, l)| pen.piece(points(l)));
        track(now.gpu, color(k, &now.theme).gamma_multiply(0.95), WIDTH, &pen.points)
    };
    let outline = track(now.gpu, casing(1.0), WIDTH + CASING, &all.points);
    outline.into_iter().chain(KINDS.into_iter().filter_map(of)).collect()
}

fn place(project: Project, (at, alt): &Point) -> Option<Pos2> {
    project(world(at.0, at.1), *alt).filter(|p| p.is_finite())
}

impl Sight {
    /// `vehicle`: where it is drawn; `pointer`: on nothing else of the map.
    pub fn new(los: &Los, project: Project, vehicle: Option<Top>, pointer: Option<Pos2>) -> Self {
        let mut rays = Vec::new();
        let Some(f) = los.found() else { return Self { rays, spot: None, pointer } };
        let spot = pointer.and_then(|p| f.spot(p, NEAR, |p| place(project, p)));
        let live = los.report().map_or(&[][..], |r| &r.live);
        let on_map = |p: &Point| (world(p.0.0, p.0.1), p.1);
        for (i, top) in f.checked.tops.iter().enumerate() {
            let Some(top) = top.as_ref().map(on_map) else { continue };
            let now = live.get(i).copied().flatten().map(|l| l.status);
            // Not known: none, rather than one that says something.
            if let Some((to, s)) = vehicle.zip(now).filter(|(_, s)| *s != LosStatus::Unknown) {
                rays.push((top, to, los::color(s)));
            }
            if let Some((spot, s)) = spot.as_ref().and_then(|p| Some((p, p.status.get(i)?))) {
                rays.push((top, on_map(&spot.at), los::color(*s)));
            }
        }
        Self { rays, spot, pointer }
    }

    /// `tags`: the stations have none of their own there.
    pub fn labels(self, painter: &Painter, response: &Response, los: &Los, project: Project, tags: bool) {
        let Some(f) = los.found() else { return };
        let units = units::of(painter.ctx());
        let t = theme::of(painter.ctx());
        let clip = painter.clip_rect().expand(100.0);
        let mut titles: Vec<(Rect, String)> = Vec::new();
        let tag = |bottom: Pos2, text: &str, edge: Color32, paint: bool| {
            let text = painter.layout_no_wrap(text.into(), theme::bold(11.0), Color32::WHITE);
            let size = text.size() + vec2(12.0, 6.0);
            let r = Rect::from_min_size(bottom - vec2(size.x / 2.0, size.y), size);
            if paint {
                painter.rect(r, 4.0, DARK, Stroke::new(2.0, edge), StrokeKind::Inside);
                painter.galley(r.center() - text.size() / 2.0, text, Color32::WHITE);
            }
            r
        };
        // Home's is home's own marker.
        let mut stations: Vec<Rect> = Vec::new();
        for (site, top) in los.sites().iter().zip(&f.checked.tops).filter(|(s, _)| s.station != Station::Home) {
            if let Some(p) = top.as_ref().and_then(|p| place(project, p)).filter(|p| clip.contains(*p)) {
                let r = tag(p, &site.name, site.color, tags);
                stations.push(r);
                if tags {
                    titles.push((r, format!("{}: a ground station's antenna (Antenna LOS; MISSION > GCS)", site.name)));
                }
            }
        }
        for s in f.obstructed.iter().chain(&f.overlapped) {
            let Some(mut p) = place(project, &s.mid).filter(|p| clip.contains(*p)) else {
                continue;
            };
            p.y -= 15.0; // over a marker
            let (text, title) = said(s, f.cruise, los.sites().len() > 1, &units);
            // Over a station's tag it would cover.
            for r in &stations {
                if tag(p, &text, Color32::WHITE, false).intersects(*r) {
                    p.y = r.top() - 3.0;
                }
            }
            titles.push((tag(p, &text, color(s.kind, &t), true), title));
        }
        let Some(pointer) = self.pointer else { return };
        if let Some((_, title)) = titles.iter().rev().find(|(r, _)| r.contains(pointer)) {
            response.clone().on_hover_text_at_pointer(title);
        } else if let Some(spot) = &self.spot {
            tip(painter, pointer, los, spot, &t);
        }
    }
}

/// A stretch's label, and its hover text.
fn said(s: &Stretch, cruise: Option<f64>, several: bool, units: &Units) -> (String, String) {
    let length = units.format(Quantity::Dist, s.length, 0);
    let time = cruise.map(|v| (short_time(s.length / v), units.format(Quantity::Speed, v, 0)));
    let amount = time.as_ref().map_or_else(|| length.clone(), |(t, _)| format!("~{t}"));
    let (name, what) = match s.kind {
        Kind::Overlap => ("Overlap", "Two or more ground stations see the vehicle clearly"),
        Kind::Of(LosStatus::Blocked) => ("Blocked", "Terrain blocks the line of sight"),
        Kind::Of(_) => ("Fresnel", "The Fresnel zone is obstructed"),
    };
    let none = if several && s.kind != Kind::Overlap {
        "No ground station sees the vehicle clearly: "
    } else {
        ""
    };
    let time = match time {
        Some((t, v)) => {
            let hand = if s.kind == Kind::Overlap { " to hand the link over" } else { "" };
            format!(": about {t} at {v}{hand}")
        }
        None => " (no cruise speed known for a time)".into(),
    };
    (format!("{name} {amount}"), format!("{none}{what} for {length} of the path{time}"))
}

/// Each station's line of sight at a point of the path.
fn tip(painter: &Painter, pointer: Pos2, los: &Los, spot: &Spot, t: &Theme) {
    const ROW: f32 = 17.0;
    const PAD: f32 = 8.0;
    let rows: Vec<_> = los.sites().iter().zip(&spot.status).collect();
    let seen: Vec<&str> = rows.iter().filter(|r| *r.1 == LosStatus::Clear).map(|r| r.0.name.as_str()).collect();
    let title = if !seen.is_empty() {
        format!("In line of sight: {}", seen.join(", "))
    } else if spot.status.contains(&LosStatus::Unknown) {
        "Line of sight not known here".into()
    } else {
        "No ground station in clear line of sight".into()
    };
    let title = painter.layout_no_wrap(title, theme::bold(12.0), t.text);
    let text = |s: &str| painter.layout_no_wrap(s.into(), eframe::egui::FontId::proportional(12.0), t.text);
    let rows: Vec<_> = rows.into_iter().map(|(s, l)| (s.color, *l, text(&s.name), text(status_label(*l)))).collect();
    let names = rows.iter().map(|r| r.2.size().x).fold(60.0, f32::max);
    let wide = rows.iter().map(|r| 7.0 + names + 20.0 + r.3.size().x).fold(title.size().x, f32::max);
    let size = vec2(wide, 20.0 + ROW * rows.len() as f32) + vec2(2.0, 1.5) * PAD;
    let clip = painter.clip_rect();
    let mut min = pointer + vec2(14.0, 14.0);
    // Never over the pointer: on its other side where there is no room.
    if min.x + size.x > clip.right() {
        min.x = (pointer.x - 14.0 - size.x).max(clip.left());
    }
    if min.y + size.y > clip.bottom() {
        min.y = (pointer.y - 14.0 - size.y).max(clip.top());
    }
    let r = Rect::from_min_size(min, size);
    painter.rect(r, 4.0, t.bg_panel, Stroke::new(1.0, t.border), StrokeKind::Inside);
    let from = r.min + vec2(PAD, 6.0);
    painter.galley(from, title, t.text);
    for (i, (edge, status, name, label)) in rows.into_iter().enumerate() {
        let y = from.y + 20.0 + ROW * (i as f32 + 0.5);
        painter.rect_filled(Rect::from_center_size(Pos2::new(from.x + 1.5, y), vec2(3.0, 14.0)), 0.0, edge);
        let left = |x: f32, h: f32| Align2::LEFT_CENTER.anchor_size(Pos2::new(from.x + x, y), vec2(0.0, h)).min;
        painter.galley(left(7.0, name.size().y), name, t.text);
        painter.circle_filled(Pos2::new(from.x + 7.0 + names + 10.0, y), 4.0, los::color(status));
        painter.galley(left(7.0 + names + 20.0, label.size().y), label, t.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_is_said_as_in_the_app() {
        let s = |kind| Stretch {
            kind,
            length: 472.0,
            mid: ((0.0, 0.0), 0.0),
        };
        let (text, title) = said(&s(Kind::Of(LosStatus::Blocked)), Some(2.0), true, &units::METRIC);
        assert_eq!(text, "Blocked ~3m56s");
        assert!(title.starts_with("No ground station sees the vehicle clearly: Terrain blocks the line of sight for 472 m of the path: about 3m56s at"));
        let (text, title) = said(&s(Kind::Overlap), None, true, &units::METRIC);
        assert_eq!(text, "Overlap 472 m");
        assert_eq!(
            title,
            "Two or more ground stations see the vehicle clearly for 472 m of the path (no cruise speed known for a time)"
        );
    }
}
