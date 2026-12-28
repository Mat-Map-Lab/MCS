//! Geometry for the plan's drawing: points of map lines, with gaps and dashes, circles, and
//! triangles for filled areas. World coordinates (`crate::camera`), altitudes in m AMSL.

use std::collections::BTreeMap;

use eframe::egui::{Color32, Mesh, Pos2, Rect};

use crate::camera::world;
use crate::mission::geo::{LatLon, unwrap_lon};
use crate::plan::{Item, cmd, is_circle, is_inclusion, is_vertex};

pub type At = ([f64; 2], f32);

/// Between two pieces of one line: segments to and from a point that is nowhere aren't drawn.
pub const GAP: At = ([f64::NAN; 2], 0.0);

pub fn finite(p: &At) -> bool {
    p.0[0].is_finite() && p.0[1].is_finite()
}

pub fn at(p: LatLon, alt: f32) -> At {
    (world(p.0, p.1), if alt.is_finite() { alt } else { 0.0 })
}

/// How far east `x` is of `from`, the short way round.
pub fn east(from: f64, x: f64) -> f64 {
    let d = x - from;
    d - d.round()
}

/// Several lines in one, with gaps between them.
#[derive(Default)]
pub struct Pen {
    pub points: Vec<At>,
}

impl Pen {
    /// End the piece being drawn.
    pub fn lift(&mut self) {
        if self.points.last().is_some_and(finite) {
            self.points.push(GAP);
        }
    }

    pub fn to(&mut self, p: At) {
        if !finite(&p) {
            return self.lift();
        }
        // The GPU keeps points relative to the first, the short way round: a line crossing the far
        // side of the world from there would run back across all of it.
        if let (Some(first), Some(last)) = (self.points.first(), self.points.last())
            && (east(first.0[0], last.0[0]) - east(first.0[0], p.0[0])).abs() > 0.5
        {
            self.lift();
        }
        self.points.push(p);
    }

    pub fn piece(&mut self, points: impl IntoIterator<Item = At>) {
        self.lift();
        for p in points {
            self.to(p);
        }
        self.lift();
    }
}

fn length(a: &At, b: &At) -> f64 {
    let l = east(a.0[0], b.0[0]).hypot(b.0[1] - a.0[1]);
    if l.is_finite() { l } else { 0.0 }
}

/// Part of a dash pattern: drawn from `from` to `to` in every `period`, all in world units.
#[derive(Clone, Copy, Debug)]
pub struct Dash {
    pub from: f64,
    pub to: f64,
    pub period: f64,
    /// Left off at each end for the line's round ends.
    pub cap: f64,
}

/// More dashes than this in one line: drawn whole instead.
const MAX_DASHES: f64 = 120_000.0;

/// `line` (pieces between gaps, each starting the pattern anew) cut into dashes.
pub fn dashed(line: &[At], d: Dash) -> Vec<At> {
    let total: f64 = line.array_windows().map(|[a, b]| length(a, b)).sum();
    if d.period.is_nan() || d.period <= 0.0 || d.to <= d.from || total / d.period > MAX_DASHES {
        return line.to_vec();
    }
    let mut pen = Pen::default();
    // How far along the piece the segment starts.
    let mut s = 0.0;
    for [a, b] in line.array_windows() {
        if !finite(a) || !finite(b) {
            pen.lift();
            s = 0.0;
            continue;
        }
        let l = length(a, b);
        if l == 0.0 {
            continue;
        }
        let dx = east(a.0[0], b.0[0]);
        let point = |t: f64| ([a.0[0] + dx * t, a.0[1] + (b.0[1] - a.0[1]) * t], a.1 + (b.1 - a.1) * t as f32);
        let mut k = (s / d.period).floor();
        while k * d.period + d.from < s + l {
            let (from, to) = (k * d.period + d.from - s, k * d.period + d.to - s);
            k += 1.0;
            if to <= 0.0 {
                continue;
            }
            if from >= 0.0 {
                pen.lift();
                pen.to(point(from / l));
            } else if !pen.points.last().is_some_and(finite) {
                pen.to(point(0.0));
            }
            if to <= l {
                pen.to(point(to / l));
                pen.lift();
            } else {
                pen.to(point(1.0));
            }
        }
        s += l;
    }
    pen.points
}

/// `line` without the points that lie within `by` (world units, up and down too) of it: a wide see-through line
/// shows its joints, so a curve gets only those it needs.
pub fn simpler(line: &[At], by: f64) -> Vec<At> {
    let n = line.len();
    if n < 3 || by.is_nan() || by <= 0.0 {
        return line.to_vec();
    }
    let mut keep = vec![false; n];
    if let [first, .., last] = keep.as_mut_slice() {
        (*first, *last) = (true, true);
    }
    let mut todo = vec![(0, n - 1)];
    while let Some((i, j)) = todo.pop() {
        let (Some(&(a, low)), Some(&(b, high))) = (line.get(i), line.get(j)) else {
            continue;
        };
        let (dx, dy) = (east(a[0], b[0]), b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let away = |p: &At| {
            let (x, y) = (east(a[0], p.0[0]), p.0[1] - a[1]);
            let t = if l2 > 0.0 { ((x * dx + y * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let up = f64::from(p.1) - f64::from(low) - f64::from(high - low) * t;
            (x - dx * t).hypot(y - dy * t).max(up.abs() * per_meter(0.0))
        };
        let between = line.iter().enumerate().take(j).skip(i + 1);
        let far = between.map(|(k, p)| (k, away(p))).max_by(|p, q| p.1.total_cmp(&q.1));
        if let Some((k, d)) = far
            && d > by
            && let Some(kept) = keep.get_mut(k)
        {
            *kept = true;
            todo.extend([(i, k), (k, j)]);
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// World units per meter at a world point.
pub fn per_meter(lat: f64) -> f64 {
    let around = std::f64::consts::TAU * crate::mission::geo::EARTH_M;
    1.0 / (around * lat.clamp(-85.0, 85.0).to_radians().cos())
}

/// A small circle in dashes, from north. `px`: world units per screen point; `most`: how many
/// dashes it may have.
pub fn dashed_circle(pen: &mut Pen, center: At, radius: f64, px: f64, d: Dash, most: usize) {
    let around = std::f64::consts::TAU;
    let n = (around * radius / d.period).round();
    if !n.is_finite() || !finite(&center) {
        return;
    }
    let n = (n as usize).clamp(4, most.max(8));
    // The pattern stretched to go round a whole number of times.
    let angle = |along: f64| around / n as f64 * along / d.period;
    // Not so the round ends, as wide as ever: a line and its outline keep the same middle.
    let arc = (angle(d.to - d.from + 2.0 * d.cap) - 2.0 * d.cap / radius).max(0.1 * px / radius);
    // Pieces short enough to look round: within a quarter of a point of the circle.
    let step = 2.0 * (1.0 - (0.25 * px / radius).min(1.0)).acos();
    let pieces = (arc / step).ceil().clamp(1.0, 24.0) as usize;
    let turn = |a: f64| a.sin_cos();
    let ((ds, dc), (gs, gc)) = (turn(arc / pieces as f64), turn(around / n as f64 - arc));
    // Turned by adding angles, not by a sine for each point.
    let (mut s, mut c) = turn(angle(f64::midpoint(d.from, d.to)) - arc / 2.0);
    for _ in 0..n {
        pen.lift();
        for k in 0..=pieces {
            pen.to(([center.0[0] + radius * s, center.0[1] - radius * c], center.1));
            if k < pieces {
                (s, c) = (s * dc + c * ds, c * dc - s * ds);
            }
        }
        (s, c) = (s * gc + c * gs, c * gc - s * gs);
    }
    pen.lift();
}

/// The areas of a geofence.
#[derive(Default, Debug)]
pub struct FenceShapes {
    pub polygons: Vec<Polygon>,
    /// (row, inclusion, center, radius in m)
    pub circles: Vec<(usize, bool, LatLon, f64)>,
    pub return_point: Option<(usize, LatLon)>,
}

#[derive(Debug)]
pub struct Polygon {
    pub inclusion: bool,
    pub corners: Vec<(usize, LatLon)>,
}

pub fn placed((lat, lon): LatLon) -> bool {
    lat.is_finite() && lon.is_finite() && (lat != 0.0 || lon != 0.0)
}

pub fn fence_shapes(rows: &[Item]) -> FenceShapes {
    let mut out = FenceShapes::default();
    let mut index = BTreeMap::new();
    for (row, it) in rows.iter().enumerate().filter(|(_, r)| placed(r.at())) {
        let command = it.item.command;
        let inclusion = is_inclusion(command);
        if is_vertex(command) {
            let k = *index.entry(it.poly).or_insert_with(|| {
                out.polygons.push(Polygon {
                    inclusion,
                    corners: Vec::new(),
                });
                out.polygons.len() - 1
            });
            if let Some(p) = out.polygons.get_mut(k) {
                p.corners.push((row, it.at()));
            }
        } else if is_circle(command) {
            out.circles.push((row, inclusion, it.at(), it.item.param1.abs()));
        } else if command == cmd::RETURN {
            out.return_point = Some((row, it.at()));
        }
    }
    out
}

/// A closed ring, its longitudes continuous from the first corner's.
pub fn ring(corners: impl IntoIterator<Item = LatLon>) -> Vec<LatLon> {
    let mut out: Vec<LatLon> = Vec::new();
    for p in corners.into_iter().filter(|p| p.0.is_finite() && p.1.is_finite()) {
        let lon = out.first().map_or(p.1, |f| unwrap_lon(f.1, p.1));
        out.push((p.0, lon));
    }
    if let [first, _, ..] = out[..] {
        out.push(first);
    }
    out
}

fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Triangles covering a polygon (not closed), by cutting off its ears. One that crosses itself
/// comes out roughly.
pub fn triangles(polygon: &[[f64; 2]]) -> Vec<[[f64; 2]; 3]> {
    let Some(&o) = polygon.first() else { return Vec::new() };
    let mut p: Vec<[f64; 2]> = Vec::with_capacity(polygon.len());
    for q in polygon.iter().filter(|q| q[0].is_finite() && q[1].is_finite()) {
        let q = [q[0] - o[0], q[1] - o[1]];
        if p.last() != Some(&q) {
            p.push(q);
        }
    }
    while p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    if p.len() < 3 {
        return Vec::new();
    }
    let area: f64 = p.iter().zip(p.iter().cycle().skip(1)).map(|(a, b)| cross([0.0; 2], *a, *b)).sum();
    if area < 0.0 {
        p.reverse();
    }
    let mut out = Vec::with_capacity(p.len() - 2);
    let (mut i, mut tried) = (0, 0);
    while p.len() > 3 {
        let n = p.len();
        i %= n;
        let (Some(&a), Some(&b), Some(&c)) = (p.get((i + n - 1) % n), p.get(i), p.get((i + 1) % n)) else {
            break;
        };
        let inside = |q: &[f64; 2]| *q != a && *q != b && *q != c && cross(a, b, *q) >= 0.0 && cross(b, c, *q) >= 0.0 && cross(c, a, *q) >= 0.0;
        let turn = cross(a, b, c);
        let ear = turn > 0.0 && !p.iter().any(inside);
        if ear || turn == 0.0 || tried >= n {
            if turn > 0.0 {
                out.push([a, b, c]);
            }
            p.remove(i);
            tried = 0;
            // Not the next corner: ears taken from all round make better triangles.
            i += 1;
        } else {
            i += 1;
            tried += 1;
        }
    }
    if let [a, b, c] = p[..] {
        out.push([a, b, c]);
    }
    for t in &mut out {
        for q in t {
            *q = [q[0] + o[0], q[1] + o[1]];
        }
    }
    out
}

/// The triangles cut until no side is longer than `side`: sides two of them share are cut alike,
/// so the pieces can follow the ground without cracks. At most about `most`.
pub fn finer(mut todo: Vec<[[f64; 2]; 3]>, side: f64, most: usize) -> Vec<[[f64; 2]; 3]> {
    let mut out = Vec::new();
    while let Some(t) = todo.pop() {
        let [a, b, c] = t;
        let l = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        // Turned so that its longest side is from `a` to `b`.
        let turned = [(l(a, b), [a, b, c]), (l(b, c), [b, c, a]), (l(c, a), [c, a, b])];
        let longest = turned.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
        let (longest, [a, b, c]) = longest.unwrap_or(turned[0]);
        if longest.is_nan() || longest <= side || out.len() + todo.len() >= most {
            out.push(t);
            continue;
        }
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        todo.extend([[a, m, c], [m, b, c]]);
    }
    out
}

/// An area on a globe, whose straight sides on the map are curves on the screen: its triangles cut
/// until they follow them, as the lines round it do. What is on the far side or outside `clip` is
/// left out. `screen`: None on the far side.
pub fn on_globe(area: impl IntoIterator<Item = [[f64; 2]; 3]>, color: Color32, clip: Rect, screen: impl Fn([f64; 2]) -> Option<Pos2>) -> Mesh {
    /// No side is longer (world units): a longer one may curve both ways, or round the globe.
    const LONGEST: f64 = 1.0 / 32.0;
    /// One going over the globe's edge is cut down to this.
    const AT_EDGE: f64 = 1.0 / 256.0;
    /// A side may be this far (points) from its curve.
    const OFF: f32 = 0.4;
    /// Never more triangles than this.
    const MOST: usize = 20_000;

    type Corner = ([f64; 2], Option<Pos2>);
    let corner = |w: [f64; 2]| -> Corner { (w, screen(w)) };
    // Whether to cut a side, its length, and how far it is from its curve. By the side alone, so
    // the triangles on both sides of it are cut alike and no crack opens between them.
    let side = |a: &Corner, b: &Corner| -> (bool, f64, f32) {
        let d = [b.0[0] - a.0[0], b.0[1] - a.0[1]];
        let long = d[0].hypot(d[1]);
        if long > LONGEST {
            return (true, long, 0.0);
        }
        let (p, q) = match (a.1, b.1) {
            (Some(p), Some(q)) => (p, q),
            (None, None) => return (false, long, 0.0),
            _ => return (long > AT_EDGE, long, 0.0),
        };
        // Not in the middle, where a curve that bends both ways crosses its chord.
        let off = |t: f64| screen([a.0[0] + d[0] * t, a.0[1] + d[1] * t]).map(|s| s.distance(p + (q - p) * t as f32));
        match (off(0.25), off(0.75)) {
            (Some(l), Some(r)) => (l.max(r) > OFF, long, l.max(r)),
            _ => (long > AT_EDGE, long, 0.0),
        }
    };

    let mut mesh = Mesh::default();
    let mut todo: Vec<[Corner; 3]> = area.into_iter().map(|t| t.map(corner)).collect();
    while let Some([a, b, c]) = todo.pop() {
        let sides = [(side(&a, &b), [a, b, c]), (side(&b, &c), [b, c, a]), (side(&c, &a), [c, a, b])];
        let seen = [a.1, b.1, c.1].into_iter().flatten();
        if sides.iter().all(|s| s.0.1 <= LONGEST) {
            let off = sides.iter().map(|s| s.0.2).fold(0.0, f32::max);
            // None of it in view, not even where it bulges.
            if !Rect::from_points(&seen.collect::<Vec<_>>()).expand(4.0 * off + 1.0).intersects(clip) {
                continue;
            }
        }
        let cut = sides.into_iter().filter(|s| s.0.0).max_by(|s, t| s.0.1.total_cmp(&t.0.1));
        if let Some((_, [a, b, c])) = cut
            && mesh.indices.len() / 3 + todo.len() < MOST
        {
            let m = corner([f64::midpoint(a.0[0], b.0[0]), f64::midpoint(a.0[1], b.0[1])]);
            todo.extend([[a, m, c], [m, b, c]]);
        } else if let (Some(p), Some(q), Some(r)) = (a.1, b.1, c.1) {
            let i = mesh.vertices.len() as u32;
            [p, q, r].into_iter().for_each(|p| mesh.colored_vertex(p, color));
            mesh.add_triangle(i, i + 1, i + 2);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    fn area(t: &[[[f64; 2]; 3]]) -> f64 {
        t.iter().map(|t| cross(t[0], t[1], t[2]).abs() / 2.0).sum()
    }

    #[test]
    fn fills() {
        // An L, both ways round, and closed.
        let mut l = vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        assert_eq!((triangles(&l).len(), area(&triangles(&l))), (4, 3.0));
        l.reverse();
        l.push(l[0]);
        assert_eq!(area(&triangles(&l)), 3.0);
        let fine = finer(triangles(&l), 0.3, 1000);
        assert!(fine.len() > 40 && (area(&fine) - 3.0).abs() < 1e-9);
        // Nothing to fill, or odd: no panic, no endless loop.
        for odd in [
            vec![],
            vec![[0.0, 0.0], [1.0, 1.0]],
            vec![[1.0, 1.0]; 5],
            vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]],
            vec![[0.0, 0.0], [f64::NAN, 0.0], [1.0, 1.0]],
        ] {
            assert_eq!(area(&triangles(&odd)), 0.0, "{odd:?}");
        }
        assert!(!triangles(&[[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0], [0.5, 3.0]]).is_empty());
    }

    #[test]
    fn an_area_on_a_globe_keeps_to_its_outline() {
        // About the United States, its corners not on the same parallels.
        let corners = [(50.0, -128.0), (47.0, -60.0), (24.0, -77.0), (28.0, -120.0)].map(|(lat, lon)| world(lat, lon));
        let clip = Rect::from_min_max(Pos2::new(-500.0, -350.0), Pos2::new(500.0, 350.0));
        // From above it, over a corner, over a side, and with some of it on the far side.
        for (lat, lon, zoom) in [
            (38.0, -95.0, 4.5),
            (50.0, -128.0, 7.0),
            (48.5, -94.0, 10.0),
            (20.0, -10.0, 3.0),
            (20.0, 90.0, 3.0),
        ] {
            let mut c = Camera::at(lat, lon, zoom);
            c.set_globe(true);
            assert!(c.round().is_some());
            let screen = |w: [f64; 2]| {
                let [x, y] = c.to_px(w);
                c.sees(w).then(|| Pos2::new(x as f32, y as f32))
            };
            let mesh = on_globe(triangles(&corners), Color32::RED, clip, screen);
            assert!(mesh.indices.len() / 3 < 5000, "{lat} {lon} {zoom}: {}", mesh.indices.len() / 3);
            let covered = |p: Pos2| {
                mesh.vertices.chunks(3).any(|t| {
                    let turn = |a: Pos2, b: Pos2| (b - a).rot90().dot(p - a);
                    let s = [turn(t[0].pos, t[1].pos), turn(t[1].pos, t[2].pos), turn(t[2].pos, t[0].pos)];
                    s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0)
                })
            };
            let middle = corners.iter().fold([0.0; 2], |m, p| [m[0] + p[0] / 4.0, m[1] + p[1] / 4.0]);
            for (i, k) in (0..4).flat_map(|i| (1..200).map(move |k| (i, f64::from(k) / 200.0))) {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                let on = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
                let toward = |f: f64| screen([on[0] + (middle[0] - on[0]) * f, on[1] + (middle[1] - on[1]) * f]);
                let (Some(edge), Some(near)) = (screen(on), toward(1e-3)) else { continue };
                let far_side = c.round().is_some_and(|g| edge.to_vec2().length() > g.radius as f32 * 0.98);
                if far_side || !clip.shrink(5.0).contains(edge) || (near - edge).length() < 1e-3 {
                    continue;
                }
                let step = (near - edge).normalized() * 3.0;
                assert!(covered(edge + step) && !covered(edge - step), "{lat} {lon} {zoom}: side {i} at {k}");
            }
        }
    }

    #[test]
    fn dashes() {
        let mut pen = Pen::default();
        pen.piece([([0.1, 0.5], 0.0), ([0.15, 0.5], 50.0), ([0.2, 0.5], 100.0)]);
        let d = dashed(
            &pen.points,
            Dash {
                from: 0.0,
                to: 0.03,
                period: 0.04,
                cap: 0.0,
            },
        );
        let pieces: Vec<_> = d.split(|p| !finite(p)).filter(|p| !p.is_empty()).collect();
        assert_eq!(pieces.len(), 3, "{d:?}");
        assert!((pieces[1][0].0[0] - 0.14).abs() < 1e-9 && (pieces[1][0].1 - 40.0).abs() < 1e-3);
        assert_eq!(pieces[1].len(), 3, "bends where the line does");
        // Far too many: whole.
        let all = dashed(
            &pen.points,
            Dash {
                from: 0.0,
                to: 1e-9,
                period: 2e-9,
                cap: 0.0,
            },
        );
        assert_eq!(all.len(), pen.points.len());
    }

    #[test]
    fn a_line_round_the_world_has_no_streak() {
        let mut pen = Pen::default();
        pen.piece((0..=8).map(|i| at((0.0, -100.0 + 45.0 * f64::from(i)), 0.0)));
        let from = pen.points[0].0[0];
        for w in pen.points.windows(2).filter(|w| finite(&w[0]) && finite(&w[1])) {
            assert!((east(from, w[0].0[0]) - east(from, w[1].0[0])).abs() < 0.2);
        }
        assert_eq!(pen.points.iter().filter(|p| !finite(p)).count(), 2, "one gap, and the end");
    }

    #[test]
    fn circles_are_round_and_few() {
        let d = Dash {
            from: 1e-5,
            to: 5.8e-5,
            period: 8e-5,
            cap: 1e-5,
        };
        let mut pen = Pen::default();
        dashed_circle(&mut pen, ([0.5, 0.5], 7.0), 1e-3, 1e-5, d, 1000);
        let off = |p: &&At| ((p.0[0] - 0.5).hypot(p.0[1] - 0.5) - 1e-3).abs() > 1e-9;
        assert_eq!(pen.points.iter().filter(|p| finite(p)).filter(off).count(), 0);
        assert_eq!(pen.points.iter().filter(|p| !finite(p)).count(), 79);
        for r in [0.0, f64::NAN, f64::INFINITY] {
            dashed_circle(&mut pen, ([0.5, 0.5], 7.0), r, 1e-5, d, 1000);
        }
    }

    #[test]
    fn stretched_dashes_stay_on_their_outline() {
        let px = 1e-5;
        let first = |cap: f64| {
            let d = Dash {
                from: cap,
                to: 10.0 * px - cap,
                period: 15.0 * px,
                cap,
            };
            let mut pen = Pen::default();
            // Room for far fewer dashes than would go round.
            dashed_circle(&mut pen, ([0.5, 0.5], 0.0), 5000.0 * px, px, d, 100);
            let dash: Vec<At> = pen.points.iter().take_while(|p| finite(p)).copied().collect();
            let along = |p: &At| (p.0[0] - 0.5).atan2(0.5 - p.0[1]) * 5000.0;
            (along(&dash[0]), along(&dash[dash.len() - 1]))
        };
        // The round ends of both reach as far.
        let (line, outline) = (first(1.25 * px), first(2.0 * px));
        assert!(
            (outline.0 - line.0 - 0.75).abs() < 1e-3 && (line.1 - outline.1 - 0.75).abs() < 1e-3,
            "{line:?} {outline:?}"
        );
    }

    #[test]
    fn simpler_curves() {
        let line: Vec<At> = (0..=100).map(|i| ([f64::from(i) / 1000.0, if i == 50 { 0.01 } else { 0.0 }], 0.0)).collect();
        assert_eq!(simpler(&line, 0.001).len(), 5);
        assert_eq!(simpler(&line, 0.1).len(), 2);
        let hill = [([0.1, 0.5], 0.0), ([0.2, 0.5], 300.0), ([0.3, 0.5], 0.0)];
        assert_eq!(simpler(&hill, 1e-6).len(), 3);
    }
}
