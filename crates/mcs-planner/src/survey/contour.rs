//! A contour search: round a mountain at one height, then lower by a step, from the top down (Land
//! SAR Addendum to COMDTINST 16130.2G, table 4-4-6). Why it is made as it is: docs/search-patterns.md.
//!
//! The contours are of the terrain MCS has, sampled on a grid. Each circuit is level: it follows the
//! contour of the ground that is the survey's altitude below it.

use std::collections::BTreeMap;

use mcs_mission::missionfile::SurveyContour;

use super::*;

/// What a contour search is worked out from; when any of it changes, it is worked out again.
#[derive(Clone, Debug, PartialEq)]
pub struct ContourOf {
    pub area: Vec<Point>,
    /// How much lower each circuit is, m.
    pub spacing: f64,
    pub margin: f64,
    /// Above the ground, m.
    pub alt: f64,
    pub turn: RingTurn,
}

/// None: not a contour search, or nothing to work out (no area, a step no path is made for).
pub fn contour_of(v: &Survey) -> Option<ContourOf> {
    let s = &v.settings;
    let of = || ContourOf {
        area: v.area.clone(),
        spacing: s.spacing,
        margin: s.margin.max(0.0),
        alt: s.alt,
        turn: s.turn,
    };
    let ok = s.pattern == SurveyPattern::Contour && v.line.is_none() && spacing_ok(s) && s.alt.is_finite() && clean_area(&v.area).len() >= 3;
    ok.then(of)
}

/// Whether the path it has is for what the survey says now.
pub fn is_worked_out(c: &SurveyContour, of: &ContourOf) -> bool {
    c.area == of.area && c.spacing == of.spacing && c.margin == of.margin && c.alt == of.alt && c.turn == of.turn
}

/// Heights are asked for this many times across the longer side of the area.
const CELLS: f64 = 140.0;
/// No finer than this (m): the terrain itself has a height every 30 m or so.
const LEAST_CELL: f64 = 10.0;
/// The waypoints may leave the contour by this much, m, and the ground may come this much of the
/// survey's altitude nearer than that.
const OFF: f64 = 10.0;
const NEARER: f64 = 0.2;
/// Nothing is climbed over that is lower than this, m.
const LEAST_CLIMB: f64 = 0.1;

/// The heights at the corners of the grid's cells.
struct Heights {
    low: Xy,
    cell: f64,
    nx: usize,
    ny: usize,
    z: Vec<f64>,
}

impl Heights {
    fn corner(&self, i: usize, j: usize) -> Xy {
        add(self.low, [i as f64 * self.cell, j as f64 * self.cell])
    }

    fn get(&self, i: usize, j: usize) -> f64 {
        self.z.get(j.min(self.ny - 1) * self.nx + i.min(self.nx - 1)).copied().unwrap_or(f64::NAN)
    }

    /// The ground between the corners.
    fn at(&self, p: Xy) -> f64 {
        let [x, y] = mul(sub(p, self.low), 1.0 / self.cell).map(|v| v.max(0.0));
        let (i, j) = (x.floor().min((self.nx - 2) as f64), y.floor().min((self.ny - 2) as f64));
        let (fx, fy) = ((x - i).min(1.0), (y - j).min(1.0));
        let (i, j) = (i as usize, j as usize);
        let low = self.get(i, j) * (1.0 - fx) + self.get(i + 1, j) * fx;
        let high = self.get(i, j + 1) * (1.0 - fx) + self.get(i + 1, j + 1) * fx;
        low * (1.0 - fy) + high * fy
    }

    /// The highest ground between two places above a straight line from height `za` to `zb`: how far
    /// along (0 to 1), and by how much. Exact for these heights: within a cell the ground along a line
    /// is a parabola, so its top is known; looked at only here and there, a ridge could be missed.
    fn worst(&self, a: Xy, b: Xy, za: f64, zb: f64) -> (f64, f64) {
        let by = |t: f64| self.at(add(a, mul(sub(b, a), t))) - (za + (zb - za) * t);
        // Where the line goes from one cell to the next.
        let [from, to] = [a, b].map(|p| mul(sub(p, self.low), 1.0 / self.cell));
        let mut cuts = vec![0.0, 1.0];
        for (p, q) in from.into_iter().zip(to) {
            let (first, last) = (p.min(q).ceil() as i64, p.max(q).floor() as i64);
            cuts.extend((first..=last).map(|k| (k as f64 - p) / (q - p)).filter(|t| *t > 0.0 && *t < 1.0));
        }
        cuts.sort_by(f64::total_cmp);
        let mut worst = (0.5, f64::NEG_INFINITY);
        let mut look = |t: f64| {
            let over = by(t);
            if t > 1e-9 && t < 1.0 - 1e-9 && over > worst.1 {
                worst = (t, over);
            }
            over
        };
        for [s, e] in cuts.array_windows() {
            let (start, middle, end) = (look(*s), look((s + e) / 2.0), look(*e));
            // The parabola through the three.
            let (slope, bend) = (4.0 * middle - 3.0 * start - end, 2.0 * (start + end - 2.0 * middle));
            let top = -slope / (2.0 * bend);
            if bend < 0.0 && top > 0.0 && top < 1.0 {
                look(s + (e - s) * top);
            }
        }
        worst
    }

    /// The lines at height `level`; one that closes ends where it starts.
    fn lines(&self, level: f64) -> Vec<Vec<Xy>> {
        /// An edge of the grid: from corner (i, j) to the east, or to the north.
        type Edge = (usize, usize, bool);
        let above = |i, j| self.get(i, j) >= level;
        let mut next: BTreeMap<Edge, Vec<Edge>> = BTreeMap::new();
        let mut join = |a: Edge, b: Edge| {
            next.entry(a).or_default().push(b);
            next.entry(b).or_default().push(a);
        };
        for j in 0..self.ny - 1 {
            for i in 0..self.nx - 1 {
                let c = [above(i, j), above(i + 1, j), above(i + 1, j + 1), above(i, j + 1)];
                let e: [Edge; 4] = [(i, j, true), (i + 1, j, false), (i, j + 1, true), (i, j, false)];
                let crossed: Vec<Edge> = (0..4).filter(|&k| c.get(k) != c.get((k + 1) % 4)).filter_map(|k| e.get(k).copied()).collect();
                match crossed.as_slice() {
                    [a, b] => join(*a, *b),
                    // Two corners across are high: joined over the middle, or apart.
                    [south, east, north, west] => {
                        let middle = (self.get(i, j) + self.get(i + 1, j) + self.get(i, j + 1) + self.get(i + 1, j + 1)) / 4.0;
                        if (middle >= level) == above(i, j) {
                            join(*south, *east);
                            join(*north, *west);
                        } else {
                            join(*south, *west);
                            join(*north, *east);
                        }
                    }
                    _ => {}
                }
            }
        }
        let place = |(i, j, east): Edge| {
            let (a, b) = (self.corner(i, j), if east { self.corner(i + 1, j) } else { self.corner(i, j + 1) });
            let (za, zb) = (self.get(i, j), if east { self.get(i + 1, j) } else { self.get(i, j + 1) });
            add(a, mul(sub(b, a), ((level - za) / (zb - za)).clamp(0.0, 1.0)))
        };
        let ends: Vec<Edge> = next.iter().filter(|(_, to)| to.len() == 1).map(|(e, _)| *e).collect();
        let all: Vec<Edge> = next.keys().copied().collect();
        let mut out = Vec::new();
        for start in ends.into_iter().chain(all) {
            let Some(mut to) = next.remove(&start) else { continue };
            let closed = to.len() > 1;
            let mut line = vec![place(start)];
            while let Some(e) = to.iter().copied().find(|e| next.contains_key(e)) {
                line.push(place(e));
                to = next.remove(&e).unwrap_or_default();
            }
            if closed && let Some(first) = line.first().copied() {
                line.push(first);
            }
            out.push(line);
        }
        out
    }
}

fn closes(line: &[Xy]) -> bool {
    matches!(line, [a, .., b] if a == b)
}

/// The parts of a line that `keep` keeps.
fn parts(mut line: Vec<Xy>, keep: impl Fn(Xy) -> bool) -> Vec<Vec<Xy>> {
    if closes(&line)
        && let Some(out) = line.iter().position(|p| !keep(*p))
    {
        line.pop();
        line.rotate_left(out);
    }
    line.split(|p| !keep(*p)).map(<[Xy]>::to_vec).filter(|l| l.len() > 1).collect()
}

/// `line` with as few points as keep it within `OFF` of where it was and clear of the ground, which
/// may be up to `most` between them. Its first point is left out.
fn fewer(line: &[Xy], ground: &Heights, most: f64, out: &mut Vec<Xy>) {
    let [a, between @ .., b] = line else { return };
    let off = between.iter().map(|p| to_segment(*p, *a, *b)).enumerate().max_by(|x, y| x.1.total_cmp(&y.1));
    let split = match off {
        None => None,
        Some((k, d)) if d > OFF => Some(k + 1),
        Some(_) => (ground.worst(*a, *b, most, most).1 > 0.0).then_some(line.len() / 2),
    };
    let Some(k) = split else { return out.push(*b) };
    fewer(line.get(..=k).unwrap_or_default(), ground, most, out);
    fewer(line.get(k..).unwrap_or_default(), ground, most, out);
}

/// Where a straight leg has to climb over the ground between its ends: from one line to the next, and
/// on a circuit where the ground is high between two places next to each other on it.
fn over(ground: &Heights, a: (Xy, f64), b: (Xy, f64), most: f64, out: &mut Vec<(Xy, f64)>) {
    let (t, by) = ground.worst(a.0, b.0, a.1, b.1);
    if by <= most.max(LEAST_CLIMB) || out.len() > MAX_POINTS {
        return;
    }
    let p = add(a.0, mul(sub(b.0, a.0), t));
    let p = (p, ground.at(p));
    over(ground, a, p, most, out);
    out.push(p);
    over(ground, p, b, most, out);
}

/// Work it out. `ground`: the terrain's height, m above mean sea level; None: not known there. It is
/// asked for up to 20,000 places: not for the UI thread. Err: why there is no path.
pub fn work_out(of: &ContourOf, mut ground: impl FnMut(Point) -> Option<f64>) -> Result<SurveyContour, &'static str> {
    let area = clean_area(&of.area);
    let f = Frame::at(&area);
    let poly = f.all_xy(&area);
    let across = |k: usize| {
        let all = || poly.iter().filter_map(|p| p.get(k).copied());
        (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max))
    };
    let ((x0, x1), (y0, y1)) = (across(0), across(1));
    let cell = ((x1 - x0).max(y1 - y0) / CELLS).max(LEAST_CELL);
    if !cell.is_finite() {
        return Err("The area has no size");
    }
    let count = |d: f64| (d / cell).ceil() as usize + 2;
    let mut g = Heights {
        low: [x0, y0],
        cell,
        nx: count(x1 - x0),
        ny: count(y1 - y0),
        z: Vec::new(),
    };
    for j in 0..g.ny {
        for i in 0..g.nx {
            let z = ground(f.lat_lon(g.corner(i, j))).filter(|z| z.is_finite());
            g.z.push(z.ok_or("There is no terrain data for all of the area")?);
        }
    }

    let inside = |p: Xy| inside_by(&poly, &[p], of.margin);
    let corners = (0..g.ny).flat_map(|j| (0..g.nx).map(move |i| (i, j)));
    let (mut lowest, mut top) = (f64::INFINITY, f64::NEG_INFINITY);
    for (i, j) in corners.filter(|(i, j)| inside(g.corner(*i, *j))) {
        (lowest, top) = (lowest.min(g.get(i, j)), top.max(g.get(i, j)));
    }
    if top == f64::NEG_INFINITY {
        return Err("Nothing fits inside the area: lower the edge margin");
    }
    let nearer = NEARER * of.alt.max(0.0);
    let (mut path, mut circuits): (Vec<(Xy, f64)>, u32) = (Vec::new(), 0);
    let hand = if of.turn == RingTurn::Ccw { 1.0 } else { -1.0 };
    // The first one half a step under the top, where there is something to go round.
    let mut level = top - of.spacing / 2.0;
    while level > lowest {
        let mut left: Vec<Vec<Xy>> = g.lines(level).into_iter().flat_map(|l| parts(l, inside)).collect();
        left.retain(|l| l.array_windows().map(|[a, b]| dist(*a, *b)).sum::<f64>() > 3.0 * cell);
        while !left.is_empty() {
            // The nearest one, from its nearest end, or from anywhere on one that closes.
            let from = path.last().map(|p| p.0);
            let far = |l: &Vec<Xy>| {
                let Some(from) = from else { return 0.0 };
                let to = |p: &Xy| dist(*p, from);
                if closes(l) {
                    l.iter().map(to).fold(f64::INFINITY, f64::min)
                } else {
                    l.first().map_or(0.0, to).min(l.last().map_or(0.0, to))
                }
            };
            let nearest_line = left.iter().map(far).enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
            let mut line = left.swap_remove(nearest_line.map_or(0, |(i, _)| i));
            let ring = closes(&line);
            if ring {
                line.pop();
                if signed_area2(&line) * hand < 0.0 {
                    line.reverse();
                }
                let start = from.and_then(|from| nearest(&line, from, |p| *p)).unwrap_or(0);
                line.rotate_left(start);
                line.extend(line.first().copied());
            } else if let (Some(from), [a, .., b]) = (from, line.as_slice())
                && dist(*b, from) < dist(*a, from)
            {
                line.reverse();
            }
            let Some(first) = line.first().copied() else { continue };
            if let Some(last) = path.last().copied() {
                over(&g, last, (first, level), nearer, &mut path);
            }
            let mut pts = vec![first];
            // A ring in halves: its two ends are one place.
            let half = if ring { line.len() / 2 } else { line.len() - 1 };
            fewer(line.get(..=half).unwrap_or_default(), &g, level + nearer, &mut pts);
            fewer(line.get(half..).unwrap_or_default(), &g, level + nearer, &mut pts);
            let mut before = None;
            for p in pts.into_iter().map(|p| (p, level)) {
                if let Some(a) = before.replace(p) {
                    over(&g, a, p, nearer, &mut path);
                }
                path.push(p);
            }
            circuits += 1;
            if path.len() > MAX_POINTS {
                return Err("Over 2000 waypoints: raise the height step or draw a smaller area");
            }
        }
        level -= of.spacing;
    }
    if path.is_empty() {
        return Err("The ground is too flat here for this height step");
    }
    let points = path.into_iter().map(|(p, z)| {
        let [lat, lon] = f.lat_lon(p);
        [lat, lon, z]
    });
    Ok(SurveyContour {
        points: points.collect(),
        circuits,
        area: of.area.clone(),
        spacing: of.spacing,
        margin: of.margin,
        alt: of.alt,
        turn: of.turn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: Point = [46.0, 8.0];

    /// Meters east and north of the top.
    fn from_top(p: Point) -> Xy {
        Frame::at(&[TOP]).xy(p)
    }

    /// 1500 m high, falling 1 m in 2.
    fn cone(p: Point) -> Option<f64> {
        let [x, y] = from_top(p);
        Some(1500.0 - x.hypot(y) / 2.0)
    }

    fn of(half: f64, spacing: f64) -> ContourOf {
        let f = Frame::at(&[TOP]);
        ContourOf {
            area: [[-half, -half], [half, -half], [half, half], [-half, half]].map(|p| f.lat_lon(p)).to_vec(),
            spacing,
            margin: 0.0,
            alt: 50.0,
            turn: RingTurn::Cw,
        }
    }

    /// The heights flown at, but for the climbs from one piece to the next.
    fn levels(c: &SurveyContour) -> Vec<f64> {
        let top = c.points[0][2];
        let mut all: Vec<f64> = c.points.iter().map(|p| p[2]).collect();
        all.retain(|z| ((top - z) / c.spacing).fract() < 1e-9);
        all.dedup();
        all
    }

    /// The least the ground is under the path as flown, straight between its waypoints.
    fn clearance(c: &SurveyContour, alt: f64, ground: impl Fn(Point) -> Option<f64>) -> f64 {
        let legs = c.points.array_windows().flat_map(|[a, b]| (0..=50).map(move |k| (a, b, k as f64 / 50.0)));
        let at = |(a, b, t): (&[f64; 3], &[f64; 3], f64)| {
            let [lat, lon, z] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
            z + alt - ground([lat, lon]).unwrap()
        };
        legs.map(at).fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn it_goes_round_the_mountain_from_the_top_down() {
        let of = of(500.0, 40.0);
        let c = work_out(&of, cone).unwrap();
        let l = levels(&c);
        assert!((l[0] - 1480.0).abs() < 3.0, "{l:?}");
        assert!(l.array_windows().all(|[a, b]| (a - b - 40.0).abs() < 1e-6), "{l:?}");
        // Each point is over the ground at its level, inside the area.
        for p in &c.points {
            let [x, y] = from_top([p[0], p[1]]);
            assert!((cone([p[0], p[1]]).unwrap() - p[2]).abs() < 6.0 && x.abs() < 501.0 && y.abs() < 501.0, "{p:?}");
        }
        // The rings, and the four corners of the area below them.
        assert!(c.circuits > 6 && c.points.len() < 400, "{} {}", c.circuits, c.points.len());
        assert!(clearance(&c, of.alt, cone) > 0.75 * of.alt);
        assert!(is_worked_out(&c, &of));
    }

    #[test]
    fn it_turns_the_way_it_is_told() {
        for (turn, hand) in [(RingTurn::Cw, -1.0), (RingTurn::Ccw, 1.0)] {
            let c = work_out(&ContourOf { turn, ..of(500.0, 100.0) }, cone).unwrap();
            let ring: Vec<Xy> = c.points.iter().take_while(|p| p[2] == c.points[0][2]).map(|p| from_top([p[0], p[1]])).collect();
            assert!(signed_area2(&ring) * hand > 0.0, "{turn:?}");
        }
    }

    /// Two peaks with a ridge across the way between them: it is flown over, not through.
    #[test]
    fn it_climbs_over_what_is_between() {
        let ground = |p: Point| {
            let [x, y] = from_top(p);
            let peak = |at: f64| 300.0 - (x - at).hypot(y);
            let wall = 250.0 - 2.0 * x.abs();
            Some(peak(-350.0).max(peak(350.0)).max(wall).max(0.0))
        };
        let of = of(700.0, 80.0);
        let c = work_out(&of, ground).unwrap();
        assert!(clearance(&c, of.alt, ground) > 0.5 * of.alt, "{}", clearance(&c, of.alt, ground));
    }

    /// Ground known every `cell` m from the area's south-west corner, as the terrain is: straight
    /// along the edges between, so a corner can stand far above the line between two crossings.
    fn between_corners(half: f64, cell: f64, z: impl Fn(f64, f64) -> f64) -> impl Fn(Point) -> Option<f64> {
        move |p| {
            let [x, y] = from_top(p).map(|v| (v + half) / cell);
            let (i, j) = (x.floor(), y.floor());
            let z = |di: f64, dj: f64| z((i + di) * cell - half, (j + dj) * cell - half);
            let row = |dj: f64| z(0.0, dj) * (1.0 - (x - i)) + z(1.0, dj) * (x - i);
            Some(row(0.0) * (1.0 - (y - j)) + row(1.0) * (y - j))
        }
    }

    #[test]
    fn it_clears_a_single_high_point() {
        let peak = |x: f64, y: f64| if x.hypot(y) < 1.0 { 150.0 } else { 0.0 };
        let ground = between_corners(2100.0, 30.0, peak);
        let of = ContourOf {
            alt: 10.0,
            ..of(2100.0, 180.0)
        };
        let c = work_out(&of, &ground).unwrap();
        let least = clearance(&c, of.alt, &ground);
        assert!(least > 7.9, "{least}");
    }

    #[test]
    fn it_clears_rough_ground_on_short_ways_between_pieces() {
        for seed in 0..40_u32 {
            let rough = |x: f64, y: f64| {
                let n = (x.round() as i32).wrapping_mul(73_856_093) ^ (y.round() as i32).wrapping_mul(19_349_663);
                let n = (n as u32 ^ seed.wrapping_mul(83_492_791)).wrapping_mul(2_654_435_761);
                f64::from(n >> 16) / 65_536.0 * 60.0 + 100.0 - x.hypot(y) / 2.0
            };
            let ground = between_corners(100.0, 10.0, rough);
            let of = ContourOf { alt: 10.0, ..of(100.0, 40.0) };
            let c = work_out(&of, &ground).unwrap();
            let least = clearance(&c, of.alt, &ground);
            assert!(least > 7.9, "seed {seed}: {least}");
        }
    }

    #[test]
    fn it_says_why_there_is_none() {
        assert!(work_out(&of(500.0, 40.0), |_| Some(12.0)).unwrap_err().contains("flat"));
        assert!(
            work_out(&of(500.0, 40.0), |p| cone(p).filter(|_| p[0] < 46.0))
                .unwrap_err()
                .contains("terrain data")
        );
        assert!(work_out(&of(3000.0, 0.5), cone).unwrap_err().contains("waypoints"));
        let narrow = ContourOf {
            margin: 600.0,
            ..of(500.0, 40.0)
        };
        assert!(work_out(&narrow, cone).unwrap_err().contains("margin"));
    }
}
