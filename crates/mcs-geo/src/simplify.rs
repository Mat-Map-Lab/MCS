//! A line with fewer points that still goes where it did.

use super::{LatLon, M_PER_DEG, wrap180};

/// Points looked at together, at most: on a line that keeps circling, the work grows with their square.
/// The point each such run ends with is always kept.
const RUN: usize = 500;

/// The line without the points that are within `tolerance_m` of it: the first and last and the farthest off
/// are kept, and each part between two of those the same way. Points are a position and an altitude (m);
/// how far off one is counts both, so 0 for all of them compares only positions. Each run is laid flat
/// around its first point.
///
/// D. Douglas, T. Peucker, "Algorithms for the reduction of the number of points required to represent a
/// digitized line or its caricature", Cartographica 10 (2), 1973, <https://doi.org/10.3138/FM57-6770-U75U-7727>.
pub fn douglas_peucker(line: &[(LatLon, f64)], tolerance_m: f64) -> Vec<(LatLon, f64)> {
    at(line, douglas_peucker_indices(line, tolerance_m))
}

fn at(line: &[(LatLon, f64)], which: Vec<usize>) -> Vec<(LatLon, f64)> {
    which.into_iter().filter_map(|i| line.get(i).copied()).collect()
}

/// [`douglas_peucker`]: which points stay, by their places in the line.
pub fn douglas_peucker_indices(line: &[(LatLon, f64)], tolerance_m: f64) -> Vec<usize> {
    let mut out: Vec<usize> = line.first().map(|_| 0).into_iter().collect();
    let mut rest = line;
    let mut from = 0;
    while rest.len() > 1 {
        let run = rest.get(..=RUN).unwrap_or(rest);
        let keep = kept(run, tolerance_m);
        // Its first point is the last one of the run before.
        out.extend(keep.into_iter().enumerate().skip(1).filter(|(_, k)| *k).map(|(i, _)| from + i));
        from += run.len() - 1;
        rest = rest.get(run.len() - 1..).unwrap_or_default();
    }
    out
}

/// The same for a closed line, given without its first point again at the end: at least 3 points are kept,
/// if it has them. It can come to cross itself where two parts of it are closer than the tolerance.
pub fn douglas_peucker_ring(ring: &[(LatLon, f64)], tolerance_m: f64) -> Vec<(LatLon, f64)> {
    at(ring, douglas_peucker_ring_indices(ring, tolerance_m))
}

/// [`douglas_peucker_ring`]: which points stay, by their places in the ring.
pub fn douglas_peucker_ring_indices(ring: &[(LatLon, f64)], tolerance_m: f64) -> Vec<usize> {
    let Some(&first) = ring.first().filter(|_| ring.len() > 3) else {
        return (0..ring.len()).collect();
    };
    // Between points far from each other: the first, the farthest from it, the farthest from both.
    let far = |from: &[LatLon]| {
        let off = |p: LatLon| from.iter().map(|f| super::distance_m(*f, p)).fold(f64::INFINITY, f64::min);
        let all = ring.iter().enumerate().map(|(i, p)| (i, off(p.0)));
        all.max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |m| m.0)
    };
    let a = far(&[first.0]);
    let b = far(&[first.0, ring.get(a).map_or(first.0, |p| p.0)]);
    let closed: Vec<_> = ring.iter().copied().chain([first]).collect();
    let (one, two) = (a.min(b), a.max(b));
    let parts = [(0, closed.get(..=one)), (one, closed.get(one..=two)), (two, closed.get(two..))];
    let mut out = Vec::new();
    for (from, part) in parts {
        let kept = douglas_peucker_indices(part.unwrap_or_default(), tolerance_m);
        out.extend(kept.into_iter().map(|i| from + i));
        // The next part begins with it.
        out.pop();
    }
    out
}

/// Which points of a run stay.
fn kept(run: &[(LatLon, f64)], tolerance_m: f64) -> Vec<bool> {
    let last = run.len().saturating_sub(1);
    let mut keep: Vec<bool> = (0..run.len()).map(|k| k == 0 || k == last).collect();
    let Some(&(from, _)) = run.first() else { return keep };
    let place = |&((lat, lon), alt): &(LatLon, f64)| {
        let across = M_PER_DEG * f64::midpoint(from.0, lat).to_radians().cos();
        [(lat - from.0) * M_PER_DEG, wrap180(lon - from.1) * across, alt]
    };
    let flat: Vec<[f64; 3]> = run.iter().map(place).collect();
    let less = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

    let mut todo = vec![(0, last)];
    while let Some((i, j)) = todo.pop() {
        let (Some(&a), Some(&b)) = (flat.get(i), flat.get(j)) else { continue };
        let d = less(b, a);
        let len2 = dot(d, d);
        let mut worst = (tolerance_m, None);
        for (k, p) in flat.iter().enumerate().take(j).skip(i + 1) {
            let q = less(*p, a);
            let t = if len2 > 0.0 { (dot(q, d) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let off = less(q, d.map(|v| v * t));
            let off = dot(off, off).sqrt();
            if off > worst.0 {
                worst = (off, Some(k));
            }
        }
        if let Some(k) = worst.1
            && let Some(keep) = keep.get_mut(k)
        {
            *keep = true;
            todo.extend([(i, k), (k, j)]);
        }
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Meters north and east of a place, and an altitude.
    fn at(n: f64, e: f64, alt: f64) -> (LatLon, f64) {
        ((n / M_PER_DEG, e / M_PER_DEG), alt)
    }

    #[test]
    fn only_what_is_within_the_tolerance_goes() {
        let line = [
            at(0.0, 0.0, 0.0),
            at(100.0, 0.9, 0.0),
            at(200.0, 0.0, 0.0),
            at(300.0, 1.1, 0.0),
            at(400.0, 0.0, 0.0),
        ];
        assert_eq!(douglas_peucker(&line, 1.0), [line[0], line[3], line[4]]);
        assert_eq!(douglas_peucker(&line, 2.0), [line[0], line[4]]);
        // Up counts as sideways does.
        let climb = [at(0.0, 0.0, 0.0), at(100.0, 0.0, 30.0), at(200.0, 0.0, 0.0)];
        assert_eq!(douglas_peucker(&climb, 5.0), climb);
        // Out and back: past the end of the line between the ends.
        let back = [at(0.0, 0.0, 0.0), at(100.0, 0.0, 0.0), at(0.0, 0.0, 0.0)];
        assert_eq!(douglas_peucker(&back, 5.0), back);
    }

    #[test]
    fn a_ring_keeps_three_wherever_it_begins() {
        // A square, 10 points to a side, each 1 m off.
        let side = |k: usize| (0..10).map(move |i| (k, f64::from(i) * 100.0, f64::from(i % 2)));
        let square: Vec<_> = (0..4)
            .flat_map(side)
            .map(|(k, along, off)| match k {
                0 => at(0.0 + off, along, 0.0),
                1 => at(along, 1000.0 - off, 0.0),
                2 => at(1000.0 - off, 1000.0 - along, 0.0),
                _ => at(1000.0 - along, off, 0.0),
            })
            .collect();
        for start in 0..square.len() {
            let mut ring = square.clone();
            ring.rotate_left(start);
            let less = douglas_peucker_ring(&ring, 2.0);
            // Its four corners, and where it begins and is divided.
            assert!((4..=6).contains(&less.len()), "{start}: {}", less.len());
            assert_eq!(less[0], ring[0]);
            assert_eq!(douglas_peucker_ring(&ring, 1e6).len(), 3);
        }
        for n in 0..=3 {
            assert_eq!(douglas_peucker_ring(&square[..n], 1e6), square[..n]);
        }
        // All in one place: nothing to tell apart, nothing to fail on.
        assert!(douglas_peucker_ring(&[square[0]; 9], 1.0).len() <= 3);
    }

    #[test]
    fn short_lines_stay() {
        for n in 0..=2 {
            let line = vec![at(1.0, 1.0, 0.0); n];
            assert_eq!(douglas_peucker(&line, 1.0), line);
        }
    }

    #[test]
    fn across_180_is_a_straight_line() {
        let line: Vec<_> = [179.98, 179.99, 180.0, -179.99, -179.98].map(|lon| ((0.0, lon), 0.0)).into();
        assert_eq!(douglas_peucker(&line, 1.0), [line[0], line[4]]);
    }

    #[test]
    fn a_long_line_is_done_in_runs_none_of_it_lost() {
        for n in [RUN, RUN + 1, RUN + 2, 3 * RUN + 1, 3 * RUN + 7] {
            let line: Vec<_> = (0..n).map(|k| at(k as f64, 0.0, 0.0)).collect();
            let thin = douglas_peucker(&line, 1.0);
            assert_eq!((thin.first(), thin.last()), (line.first(), line.last()));
            assert_eq!(thin.len(), (n - 1).div_ceil(RUN) + 1, "{n}");
        }
        // A spiral: every point is off by more than nothing.
        let circles: Vec<_> = (0..2 * RUN).map(|k| k as f64).map(|k| at(k * k.sin(), k * k.cos(), k)).collect();
        assert_eq!(douglas_peucker(&circles, 0.0).len(), circles.len());
    }
}
