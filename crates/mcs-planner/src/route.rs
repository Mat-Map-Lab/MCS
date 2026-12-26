//! Shortest order to fly through a set of stops (an open traveling-salesman path), from a fixed
//! point before them to a fixed point after them; either end may be free. As the app's
//! src/mission/route.ts. Long runs take a while: not for the UI thread.

use super::geo::{LatLon, distance_m};

/// Up to this many stops the order (and their ways) is exact; past it, a heuristic.
pub const EXACT_MAX: usize = 12;

/// One way to fly a stop: where it is entered and left, and the length flown inside it (m). A
/// waypoint has one (left where entered, length 0); a survey one per corner it can start at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub entry: LatLon,
    pub exit: LatLon,
    pub length: f64,
}

/// A stop as its ways (at least one).
pub type Stop = Vec<Way>;

/// The order the stops are flown in, and each stop's way (by stop, not by place in the order).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub order: Vec<usize>,
    pub way: Vec<usize>,
}

/// A path longer or shorter by less than this (m) is the same.
const GAIN: f64 = 1e-6;
const MAX_PASSES: usize = 1000;

/// A free end is 0 from everything.
fn between(a: Option<LatLon>, b: Option<LatLon>) -> f64 {
    a.zip(b).map_or(0.0, |(a, b)| distance_m(a, b))
}

/// The order of `points` with the shortest path start → points… → end: exact up to EXACT_MAX, else
/// nearest neighbor, then 2-opt and Or-opt until nothing improves.
pub fn shortest_order(points: &[LatLon], start: Option<LatLon>, end: Option<LatLon>) -> Vec<usize> {
    let stops: Vec<Stop> = points
        .iter()
        .map(|p| {
            vec![Way {
                entry: *p,
                exit: *p,
                length: 0.0,
            }]
        })
        .collect();
    shortest_stops(&stops, start, end).order
}

/// The order and ways with the shortest path start → each stop's entry, inside it, exit → … → end.
/// Exact up to EXACT_MAX stops; past it nearest neighbor, then moves of runs and reversals, with
/// the ways picked best for each order tried.
pub fn shortest_stops(stops: &[Stop], start: Option<LatLon>, end: Option<LatLon>) -> Route {
    let n = stops.len();
    if n == 0 || stops.iter().any(Vec::is_empty) {
        return Route {
            order: (0..n).collect(),
            way: vec![0; n],
        };
    }
    if n <= EXACT_MAX
        && let Some(route) = held_karp(stops, start, end)
    {
        return route;
    }
    let mut order = nearest(stops, start);
    // Waypoints only: the same both ways around, so a moved run may also be turned.
    if stops.iter().all(|s| matches!(s[..], [w] if w.entry == w.exit && w.length == 0.0)) {
        let way = vec![0; n];
        improve(&mut order, stops, &way, start, end, true);
        return Route { order, way };
    }
    // Reorder with each stop's way fixed (moves checked in constant time), then pick the best ways
    // for the new order; again until neither helps.
    let Some((mut length, mut way)) = ways_for(stops, &order, start, end) else {
        return Route { order, way: vec![0; n] };
    };
    for _ in 0..20 {
        improve(&mut order, stops, &way, start, end, false);
        let Some(next) = ways_for(stops, &order, start, end) else { break };
        let gain = length - next.0;
        (length, way) = next;
        if gain < GAIN {
            break;
        }
    }
    Route { order, way }
}

/// Total length of start → the stops in `route`'s order, each flown its way → end. Infinite for a
/// route that isn't one of these stops.
pub fn stops_length(stops: &[Stop], route: &Route, start: Option<LatLon>, end: Option<LatLon>) -> f64 {
    let (mut total, mut at) = (0.0, start);
    for &k in &route.order {
        let way = stops.get(k).zip(route.way.get(k)).and_then(|(s, w)| s.get(*w));
        let Some(w) = way else { return f64::INFINITY };
        total += between(at, Some(w.entry)) + w.length;
        at = Some(w.exit);
    }
    total + between(at, end)
}

/// Total length of start → order… → end. Infinite for an order that isn't one of these points.
pub fn path_length(points: &[LatLon], order: &[usize], start: Option<LatLon>, end: Option<LatLon>) -> f64 {
    let order: Option<Vec<LatLon>> = order.iter().map(|i| points.get(*i).copied()).collect();
    let Some(order) = order else { return f64::INFINITY };
    let seq: Vec<LatLon> = start.into_iter().chain(order).chain(end).collect();
    seq.array_windows().map(|[a, b]| distance_m(*a, *b)).sum()
}

/// Exact: the shortest way to have flown each set of stops, by the last one and its way.
fn held_karp(stops: &[Stop], start: Option<LatLon>, end: Option<LatLon>) -> Option<Route> {
    // Every (stop, way), numbered; own[k] are stop k's.
    let mut own = Vec::new();
    let mut ways = Vec::new();
    for (k, s) in stops.iter().enumerate() {
        own.push(ways.len()..ways.len() + s.len());
        ways.extend(s.iter().map(|w| (k, w)));
    }
    let v = ways.len();
    let d: Vec<f64> = ways
        .iter()
        .flat_map(|(_, a)| ways.iter().map(|(_, b)| between(Some(a.exit), Some(b.entry)) + b.length))
        .collect();
    const NONE: usize = usize::MAX;
    let full = 1 << stops.len();
    let mut cost = vec![f64::INFINITY; full * v];
    let mut from = vec![NONE; full * v];
    for (b, (k, w)) in ways.iter().enumerate() {
        *cost.get_mut((1 << k) * v + b)? = between(start, Some(w.entry)) + w.length;
    }
    for mask in 1..full {
        // A set with one stop more comes after this one.
        let (done, later) = cost.split_at_mut_checked((mask + 1) * v)?;
        for (a, (c, d)) in done.get(mask * v..)?.iter().zip(d.chunks_exact(v)).enumerate() {
            if *c == f64::INFINITY {
                continue;
            }
            for (k, own) in own.iter().enumerate().filter(|(k, _)| mask & (1 << k) == 0) {
                let next = (mask | (1 << k)) * v;
                let costs = later.get_mut(next - done.len() + own.start..)?;
                let froms = from.get_mut(next + own.start..)?;
                for ((cost, from), d) in costs.iter_mut().zip(froms).zip(d.get(own.clone())?) {
                    let nc = c + d;
                    if nc < *cost {
                        (*cost, *from) = (nc, a);
                    }
                }
            }
        }
    }
    let whole = cost.get((full - 1) * v..)?.iter().zip(&ways);
    let totals = whole.map(|(c, (_, w))| c + between(Some(w.exit), end));
    let (mut a, _) = totals
        .enumerate()
        .fold((0, f64::INFINITY), |best, (a, total)| if total < best.1 { (a, total) } else { best });
    let mut route = Route {
        order: Vec::new(),
        way: vec![0; stops.len()],
    };
    let mut mask = full - 1;
    while a != NONE {
        let k = ways.get(a)?.0;
        route.order.push(k);
        *route.way.get_mut(k)? = a.checked_sub(own.get(k)?.start)?;
        a = *from.get(mask * v + a)?;
        mask &= !(1 << k);
    }
    route.order.reverse();
    Some(route)
}

/// Always on to the nearest stop left.
fn nearest(stops: &[Stop], start: Option<LatLon>) -> Vec<usize> {
    let mut left: Vec<usize> = (0..stops.len()).collect();
    let mut order = Vec::with_capacity(left.len());
    let mut at = start;
    while let Some(first) = left.first() {
        let first = stops.get(*first).and_then(|s| s.first());
        let (mut best, mut best_d) = ((0, first), f64::INFINITY);
        for (i, k) in left.iter().enumerate() {
            for w in stops.get(*k).into_iter().flatten() {
                let d = between(at, Some(w.entry)) + w.length;
                if d < best_d {
                    (best, best_d) = ((i, Some(w)), d);
                }
            }
        }
        order.push(left.remove(best.0));
        at = best.1.map(|w| w.exit);
    }
    order
}

/// 2-opt and Or-opt (moving runs of 1-3 stops) on start → order → end with each stop flown its
/// `way`. The distance between two stops may not be the same both ways around, so a reversed run is
/// costed by prefix sums of both directions. `turn`: also try moved runs turned around.
fn improve(order: &mut Vec<usize>, stops: &[Stop], way: &[usize], start: Option<LatLon>, end: Option<LatLon>, turn: bool) {
    if let Some(better) = improved(order, stops, way, start, end, turn) {
        *order = better;
    }
}

/// None: `order` and `way` aren't these stops'.
fn improved(order: &[usize], stops: &[Stop], way: &[usize], start: Option<LatLon>, end: Option<LatLon>, turn: bool) -> Option<Vec<usize>> {
    // Nodes 0..n are the stops, n the start, n + 1 the end.
    let n = stops.len();
    let size = n + 2;
    if order.len() != n || way.len() != n {
        return None;
    }
    let ways: Vec<Way> = stops.iter().zip(way).map(|(s, w)| s.get(*w).copied()).collect::<Option<_>>()?;
    let node = |k: usize| ways.get(k);
    let exit = |k: usize| if k == n { start } else { node(k).map(|w| w.exit) };
    let entry = |k: usize| if k == n + 1 { end } else { node(k).map(|w| w.entry) };
    let table: Vec<f64> = (0..size * size).map(|i| between(exit(i / size), entry(i % size))).collect();
    // From the i-th to the j-th of an order.
    let d = |r: &[usize], i: usize, j: usize| table.get(r.get(i)? * size + r.get(j)?).copied();
    let mut r = Vec::with_capacity(size);
    r.push(n);
    r.extend(order);
    r.push(n + 1);
    // sums[i]: the legs up to r[i] flown forward, and the same flown backward.
    let mut sums = vec![(0.0, 0.0); size];
    let sum_up = |sums: &mut [(f64, f64)], r: &[usize]| {
        let (mut forward, mut backward) = (0.0, 0.0);
        for (i, sum) in sums.iter_mut().enumerate().skip(1) {
            forward += d(r, i - 1, i)?;
            backward += d(r, i, i - 1)?;
            *sum = (forward, backward);
        }
        Some(())
    };
    sum_up(&mut sums, &r)?;
    for _ in 0..MAX_PASSES {
        let mut better = false;
        for i in 1..size - 2 {
            for k in i + 1..size - 1 {
                // Reverse r[i..=k].
                let (from, to) = (sums.get(i)?, sums.get(k)?);
                let inside = to.1 - from.1 - (to.0 - from.0);
                let ends = d(&r, i - 1, k)? + d(&r, i, k + 1)? - d(&r, i - 1, i)? - d(&r, k, k + 1)?;
                if ends + inside < -GAIN {
                    r.get_mut(i..=k)?.reverse();
                    sum_up(&mut sums, &r)?;
                    better = true;
                }
            }
        }
        for len in 1..=3 {
            for i in 1..size - len {
                let j = i + len - 1; // the run r[i..=j]
                let cut = d(&r, i - 1, j + 1)? - d(&r, i - 1, i)? - d(&r, j, j + 1)?;
                // Put it between r[p] and r[p + 1].
                for p in (0..i - 1).chain(j + 1..size - 1) {
                    let gap = d(&r, p, p + 1)?;
                    let as_is = d(&r, p, i)? + d(&r, j, p + 1)? - gap;
                    let turned = if turn { d(&r, p, j)? + d(&r, i, p + 1)? - gap } else { f64::INFINITY };
                    if cut + as_is.min(turned) >= -GAIN {
                        continue;
                    }
                    if turned < as_is {
                        r.get_mut(i..=j)?.reverse();
                    }
                    // Both hold the run itself, `len` long.
                    if p < i {
                        r.get_mut(p + 1..=j)?.rotate_right(len);
                    } else {
                        r.get_mut(i..=p)?.rotate_left(len);
                    }
                    sum_up(&mut sums, &r)?;
                    better = true;
                    break;
                }
            }
        }
        if !better {
            break;
        }
    }
    r.get(1..=n).map(<[usize]>::to_vec)
}

/// The best way for each stop with the stops in this order, and the length then. None: it isn't an
/// order of these stops.
fn ways_for(stops: &[Stop], order: &[usize], start: Option<LatLon>, end: Option<LatLon>) -> Option<(f64, Vec<usize>)> {
    let least = |costs: &mut dyn Iterator<Item = f64>| {
        costs
            .enumerate()
            .fold((f64::INFINITY, 0), |best, (i, c)| if c < best.0 { (c, i) } else { best })
    };
    let mut cost: Vec<f64> = stops.get(*order.first()?)?.iter().map(|w| between(start, Some(w.entry)) + w.length).collect();
    // For each later stop, by its way: the best way of the one before it.
    let mut back: Vec<Vec<usize>> = Vec::new();
    for [before, k] in order.array_windows() {
        let before = stops.get(*before)?;
        let to = |w: &Way| least(&mut before.iter().zip(&cost).map(|(p, c)| c + between(Some(p.exit), Some(w.entry)) + w.length));
        let (next, from) = stops.get(*k)?.iter().map(to).unzip();
        cost = next;
        back.push(from);
    }
    let last = stops.get(*order.last()?)?;
    let (length, mut b) = least(&mut last.iter().zip(&cost).map(|(w, c)| c + between(Some(w.exit), end)));
    let mut way = vec![0; stops.len()];
    for (i, k) in order.iter().enumerate().rev() {
        *way.get_mut(*k)? = b;
        if i > 0 {
            b = *back.get(i - 1)?.get(b)?;
        }
    }
    Some((length, way))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pseudo-random points within ~2 km.
    fn points(n: usize, seed: u32) -> Vec<LatLon> {
        let mut x = f64::from(seed);
        let mut rnd = || {
            x = (x * 1103515245.0 + 12345.0) % 2147483648.0;
            x / 2147483648.0
        };
        (0..n).map(|_| (40.0 + rnd() * 0.02, -87.0 + rnd() * 0.02)).collect()
    }

    /// Every third point a "survey": 4 ways, corner to opposite corner of a ~300 m box, 1 km inside.
    fn stops(n: usize, seed: u32) -> Vec<Stop> {
        let stop = |(i, p): (usize, LatLon)| match i % 3 {
            0 => {
                let c = [(0.0, 0.0), (0.003, 0.0), (0.0, 0.004), (0.003, 0.004)].map(|d| (p.0 + d.0, p.1 + d.1));
                (0..4)
                    .map(|k| Way {
                        entry: c[k],
                        exit: c[3 - k],
                        length: 1000.0 + k as f64 * 10.0,
                    })
                    .collect()
            }
            _ => vec![Way {
                entry: p,
                exit: p,
                length: 0.0,
            }],
        };
        points(n, seed).into_iter().enumerate().map(stop).collect()
    }

    fn permutations(n: usize) -> Vec<Vec<usize>> {
        if n == 0 {
            return vec![vec![]];
        }
        let put = |p: Vec<usize>| {
            (0..n).map(move |i| {
                let mut q = p.clone();
                q.insert(i, n - 1);
                q
            })
        };
        permutations(n - 1).into_iter().flat_map(put).collect()
    }

    fn is_order(order: &[usize], n: usize) -> bool {
        let mut o = order.to_vec();
        o.sort_unstable();
        o.into_iter().eq(0..n)
    }

    #[test]
    fn matches_brute_force() {
        let all = permutations(6);
        for seed in 1..=6 {
            let p = points(8, seed);
            let pts = &p[2..];
            for (s, e) in [(Some(p[0]), Some(p[1])), (Some(p[0]), None), (None, Some(p[1])), (None, None)] {
                let best = all.iter().map(|o| path_length(pts, o, s, e)).fold(f64::INFINITY, f64::min);
                let got = shortest_order(pts, s, e);
                assert!(is_order(&got, 6) && (path_length(pts, &got, s, e) - best).abs() < 1e-3);
            }
        }
        let (all, st, ends) = (permutations(5), stops(5, 4), points(2, 104));
        let (s, e) = (Some(ends[0]), Some(ends[1]));
        let ways = (0..16).map(|m| vec![m % 4, 0, 0, m / 4, 0]);
        let tries = ways.flat_map(|way| {
            all.iter().map(move |o| Route {
                order: o.clone(),
                way: way.clone(),
            })
        });
        let best = tries.map(|r| stops_length(&st, &r, s, e)).fold(f64::INFINITY, f64::min);
        let got = shortest_stops(&st, s, e);
        assert!(is_order(&got.order, 5) && (stops_length(&st, &got, s, e) - best).abs() < 1e-3);
    }

    #[test]
    fn small_ones() {
        assert!(shortest_order(&[], None, None).is_empty());
        assert_eq!(shortest_order(&[(1.0, 1.0)], None, None), [0]);
        let zigzag = [0.0, 4.0, 1.0, 3.0, 2.0].map(|k| (40.0, -87.0 + k * 0.001));
        assert_eq!(shortest_order(&zigzag, Some((40.0, -87.001)), Some((40.0, -86.99))), [0, 2, 4, 3, 1]);
        // Left somewhere else than entered: not a point. Start 0, end 10, a survey flown 1 to 10,
        // waypoints 2 and 3: best is the survey last (2 + 1 + 2).
        let at = |k: f64| (0.0, k * 0.001);
        let way = |a, b| {
            vec![Way {
                entry: at(a),
                exit: at(b),
                length: 0.0,
            }]
        };
        let st = [way(1.0, 10.0), way(2.0, 2.0), way(3.0, 3.0)];
        let (s, e) = (Some(at(0.0)), Some(at(10.0)));
        let got = stops_length(&st, &shortest_stops(&st, s, e), s, e);
        assert!((got / distance_m(at(0.0), at(1.0)) - 5.0).abs() < 1e-3);
    }

    #[test]
    fn past_the_exact_size() {
        // A 6 x 6 grid, 100 m apart: the best path is 35 legs.
        let mut grid: Vec<LatLon> = (0..36)
            .map(|i| (40.0 + f64::from(i / 6) * 0.0009, -87.0 + f64::from(i % 6) * 0.00117))
            .collect();
        let leg = distance_m(grid[0], grid[1]);
        grid.sort_by(|a, b| (a.0 * 1e5 + a.1 * 3e5).sin().total_cmp(&(b.0 * 1e5 + b.1 * 3e5).sin()));
        let got = shortest_order(&grid, None, None);
        assert!(is_order(&got, 36) && path_length(&grid, &got, None, None) < 35.0 * leg * 1.08);
        let many = points(300, 7);
        assert!(is_order(&shortest_order(&many, Some(many[0]), None), 300));
        // Never longer than the order given.
        let (st, s) = (stops(40, 5), Some(points(1, 9)[0]));
        let got = shortest_stops(&st, s, None);
        let given = Route {
            order: (0..40).collect(),
            way: vec![0; 40],
        };
        assert!(is_order(&got.order, 40) && stops_length(&st, &got, s, None) < stops_length(&st, &given, s, None));
    }
}
