//! Antenna LOS on a map: the path in its colors, a line from each ground station to the
//! vehicle and to the point of the path under the mouse, the stations' tags and how long each
//! obstructed stretch and handover window is. In 2D the turns of a loiter to an altitude lie on each
//! other: what is blocked is on top of everything else there.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Response, Stroke, StrokeKind, vec2};
use mcs_map::antenna_los::LosStatus;
use mcs_ui::tr;

use super::paint::{DARK, Project};
use super::shapes::{At, Pen, at};
use super::{CASING, Now, casing, track};
use crate::camera::world_past;
use crate::map_world::Track;
use crate::mission::flown_path::Point;
use crate::mission::gcs_ui::{los_color, short_time, site_color, status_label};
use crate::mission::los::{Found, KINDS, Kind, Los, Spot, Station, Stretch};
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
    /// Lines from the stations: from, to (world points, m MSL).
    pub rays: Vec<(Top, Top, Color32)>,
    spot: Option<Spot>,
    /// In 2D.
    flat: bool,
    pointer: Option<Pos2>,
}

fn color(k: Kind, t: &Theme) -> Color32 {
    match k {
        Kind::Of(s) => los_color(s),
        Kind::Overlap => t.los_overlap,
    }
}

/// The path in its colors, and what of it is blocked: that is drawn over all other lines.
pub(super) fn tracks(f: &Found, now: &Now) -> (Vec<Track>, Vec<Track>) {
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
    let (blocked, others): (Vec<Kind>, Vec<Kind>) = KINDS.into_iter().partition(|k| *k == Kind::Of(LosStatus::Blocked));
    (
        outline.into_iter().chain(others.into_iter().filter_map(of)).collect(),
        blocked.into_iter().filter_map(of).collect(),
    )
}

fn place(project: Project, (at, alt): &Point) -> Option<Pos2> {
    project(world_past(at.0, at.1), *alt).filter(|p| p.is_finite())
}

impl Sight {
    /// `flat`: in 2D; `vehicle`: where it is drawn; `pointer`: on nothing else of the map.
    pub fn new(los: &Los, project: Project, flat: bool, vehicle: Option<Top>, pointer: Option<Pos2>) -> Self {
        let mut rays = Vec::new();
        let Some(f) = los.found() else {
            return Self {
                rays,
                spot: None,
                flat,
                pointer,
            };
        };
        let spot = pointer.and_then(|p| f.spot(p.into(), NEAR, flat, |p| place(project, p).map(Into::into)));
        let live = los.report().map_or(&[][..], |r| &r.live);
        let on_map = |p: &Point| (world_past(p.0.0, p.0.1), p.1);
        for (i, top) in f.checked.tops.iter().enumerate() {
            let Some(top) = top.as_ref().map(on_map) else { continue };
            let now = live.get(i).copied().flatten().map(|l| l.status);
            // Not known: none, rather than one that says something.
            if let Some((to, s)) = vehicle.zip(now).filter(|(_, s)| *s != LosStatus::Unknown) {
                rays.push((top, to, los_color(s)));
            }
            if let Some((spot, s)) = spot.as_ref().and_then(|p| Some((p, p.status.get(i)?))) {
                rays.push((top, on_map(&spot.at), los_color(*s)));
            }
        }
        Self { rays, spot, flat, pointer }
    }

    /// The lines from the stations, in 2D (in 3D the terrain can hide them: the GPU draws them).
    pub fn paint_rays(&self, painter: &Painter, project: Project) {
        for (from, to, color) in &self.rays {
            if let (Some(a), Some(b)) = (project(from.0, from.1), project(to.0, to.1)) {
                painter.line_segment([a, b], Stroke::new(4.0, casing(0.6)));
                painter.line_segment([a, b], Stroke::new(2.0, *color));
            }
        }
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
                let r = tag(p, &site.name, site_color(site), tags);
                stations.push(r);
                if tags {
                    titles.push((
                        r,
                        tr!(
                            "{name}: a ground station's antenna (Antenna LOS; MISSION, the Elements panel)",
                            name = site.name
                        ),
                    ));
                }
            }
        }
        let several = los.sites().len() > 1;
        let on_screen = f.obstructed.iter().chain(&f.overlapped).filter_map(|s| {
            let p = place(project, &s.mid).filter(|p| clip.contains(*p))?;
            Some((*s, p - vec2(0.0, 15.0))) // over a marker
        });
        let mut said_at: Vec<(Stretch, Pos2, usize)> = on_screen.map(|(s, p)| (s, p, 1)).collect();
        if self.flat {
            said_at = together(said_at, |s, p, n| tag(p, &said(s, n, f.cruise, several, &units).0, Color32::WHITE, false));
        }
        for (s, mut p, n) in said_at {
            let (text, title) = said(&s, n, f.cruise, several, &units);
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

/// In 2D: labels that would cover each other (of a loiter's turns) are one, of all their stretches.
/// One that would cover a worse one's is left out.
fn together(mut all: Vec<(Stretch, Pos2, usize)>, rect: impl Fn(&Stretch, Pos2, usize) -> Rect) -> Vec<(Stretch, Pos2, usize)> {
    let worst = |k: Kind| std::cmp::Reverse(KINDS.iter().position(|x| *x == k));
    all.sort_by_key(|l| worst(l.0.kind));
    let mut out: Vec<(Stretch, Pos2, usize)> = Vec::new();
    for (s, p, n) in all {
        let r = rect(&s, p, n);
        match out.iter_mut().find(|(o, at, n)| rect(o, *at, *n).intersects(r)) {
            Some((o, _, n)) if o.kind == s.kind => {
                o.length += s.length;
                *n += 1;
            }
            Some(_) => {}
            None => out.push((s, p, n)),
        }
    }
    out
}

/// A stretch's label, and its hover text; `n`: of so many, `s.length` in all.
fn said(s: &Stretch, n: usize, cruise: Option<f64>, several: bool, units: &Units) -> (String, String) {
    let length = units.format(Quantity::Dist, s.length, 0);
    let time = cruise.map(|v| (short_time(s.length / v), units.format(Quantity::Speed, v, 0)));
    let amount = time.as_ref().map_or_else(|| length.clone(), |(t, _)| format!("~{t}"));
    let blocked = s.kind == Kind::Of(LosStatus::Blocked);
    let name = match s.kind {
        Kind::Overlap => tr!("Overlap"),
        Kind::Of(_) if blocked => tr!("line of sight" => "Blocked"),
        Kind::Of(_) => tr!("Fresnel"),
    };
    // Of the path: "250 m", or "250 m of the path in 3 stretches".
    let of = if n > 1 {
        tr!("{length} of the path in {n} stretch" | "{length} of the path in {n} stretches" % n, length)
    } else {
        tr!("{length} of the path", length)
    };
    let what = match (s.kind == Kind::Overlap, blocked, time) {
        (true, _, Some((time, speed))) => {
            tr!(
                "Two or more ground stations see the vehicle clearly for {part}: about {time} at {speed} to hand the link over",
                part = of,
                time,
                speed
            )
        }
        (true, _, None) => tr!(
            "Two or more ground stations see the vehicle clearly for {part} (no cruise speed known for a time)",
            part = of
        ),
        (_, true, Some((time, speed))) => tr!("Terrain blocks the line of sight for {part}: about {time} at {speed}", part = of, time, speed),
        (_, true, None) => tr!("Terrain blocks the line of sight for {part} (no cruise speed known for a time)", part = of),
        (_, false, Some((time, speed))) => tr!("The Fresnel zone is obstructed for {part}: about {time} at {speed}", part = of, time, speed),
        (_, false, None) => tr!("The Fresnel zone is obstructed for {part} (no cruise speed known for a time)", part = of),
    };
    let what = if several && s.kind != Kind::Overlap {
        format!("{} {what}", tr!("No ground station sees the vehicle clearly:"))
    } else {
        what
    };
    let times = if n > 1 { format!(" ({n}×)") } else { String::new() };
    (format!("{name} {amount}{times}"), what)
}

/// Each station's line of sight at a point of the path.
fn tip(painter: &Painter, pointer: Pos2, los: &Los, spot: &Spot, t: &Theme) {
    const ROW: f32 = 17.0;
    const PAD: f32 = 8.0;
    let rows: Vec<_> = los.sites().iter().zip(&spot.status).collect();
    let seen: Vec<&str> = rows.iter().filter(|r| *r.1 == LosStatus::Clear).map(|r| r.0.name.as_str()).collect();
    let title = if !seen.is_empty() {
        tr!("In line of sight: {names}", names = seen.join(", "))
    } else if spot.status.contains(&LosStatus::Unknown) {
        tr!("Line of sight not known here").into()
    } else {
        tr!("No ground station in clear line of sight").into()
    };
    let title = painter.layout_no_wrap(title, theme::bold(12.0), t.text);
    let text = |s: &str| painter.layout_no_wrap(s.into(), eframe::egui::FontId::proportional(12.0), t.text);
    let rows: Vec<_> = rows
        .into_iter()
        .map(|(s, l)| (site_color(s), *l, text(&s.name), text(status_label(*l))))
        .collect();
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
        painter.circle_filled(Pos2::new(from.x + 7.0 + names + 10.0, y), 4.0, los_color(status));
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
        let (text, title) = said(&s(Kind::Of(LosStatus::Blocked)), 1, Some(2.0), true, &units::METRIC);
        assert_eq!(text, "Blocked ~3m56s");
        assert!(title.starts_with("No ground station sees the vehicle clearly: Terrain blocks the line of sight for 472 m of the path: about 3m56s at"));
        let (text, title) = said(&s(Kind::Overlap), 1, None, true, &units::METRIC);
        assert_eq!(text, "Overlap 472 m");
        assert_eq!(
            title,
            "Two or more ground stations see the vehicle clearly for 472 m of the path (no cruise speed known for a time)"
        );
        let (text, title) = said(&s(Kind::Of(LosStatus::Blocked)), 3, None, false, &units::METRIC);
        assert_eq!(text, "Blocked 472 m (3×)");
        assert!(title.starts_with("Terrain blocks the line of sight for 472 m of the path in 3 stretches"));
    }

    #[test]
    fn a_loiters_turns_have_one_label_and_blocked_wins() {
        let s = |kind, x| {
            let mid = ((0.0, 0.0), 0.0);
            (Stretch { kind, length: 100.0, mid }, Pos2::new(x, 0.0), 1)
        };
        let blocked = Kind::Of(LosStatus::Blocked);
        let all = vec![s(Kind::Of(LosStatus::Fresnel), 0.0), s(blocked, 5.0), s(blocked, 8.0), s(Kind::Overlap, 300.0)];
        let one = together(all, |_, p, _| Rect::from_center_size(p, vec2(80.0, 20.0)));
        let got: Vec<_> = one.iter().map(|(s, _, n)| (s.kind, s.length, *n)).collect();
        assert_eq!(got, [(blocked, 200.0, 2), (Kind::Overlap, 100.0, 1)]);
    }
}
