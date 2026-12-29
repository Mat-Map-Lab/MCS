//! The curve a copter flies to a SPLINE_WAYPOINT: one shape for the maps, the Mission Graph and
//! the ground check, so the line drawn is the line checked. As the app's src/mission/spline.ts.
//!
//! ArduCopter flies a spline leg as a cubic Hermite curve between its ends. The vector it leaves
//! the start with, and the one it reaches the end with, follow its legs before and after:
//! - start: stopped there (no leg before, a hold, or the altitude frame changes between Terrain and
//!   not): none; after a straight leg: that leg; after a spline: that spline's end vector;
//! - end: stops there: none; a straight leg after: from the end to the next point; a spline after:
//!   from the start to the next point;
//! - both scaled down together when their lengths add up to more than four times the leg.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use mcs_geo::EQUATOR_M_PER_DEG as M_PER_DEG;
use mcs_mission::MissionItem;
use mcs_mission::mav_cmd;

use super::geo::{LatLon, PathPoint, unwrap_lon, wrap_lon};
use crate::plan::{Item, TERRAIN};

/// A leg's end, in the order flown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplineEnd {
    pub at: LatLon,
    /// The leg to it is a spline.
    pub spline: bool,
    /// The vehicle flies through it without stopping.
    pub through: bool,
    /// Its altitude is above terrain: a change between legs stops the vehicle.
    pub terrain: bool,
}

/// Flown through without stopping: a waypoint or spline waypoint without a delay.
pub fn flown_through(it: &MissionItem) -> bool {
    matches!(it.command, mav_cmd::NAV_WAYPOINT | mav_cmd::NAV_SPLINE_WAYPOINT) && (it.param1 <= 0.0 || it.param1.is_nan())
}

/// Legs in a curve's points, and the steps it is computed in first.
const STEPS: usize = 64;
const FINE: usize = 1024;

/// Points along the spline leg to `ends[k]`, evenly spaced (the middle one halfway), its ends
/// exactly on the two points; None when that leg is straight or there is none before it.
pub fn spline_curve(ends: &[SplineEnd], k: usize) -> Option<Vec<LatLon>> {
    let b = ends.get(k).filter(|b| b.spline)?;
    let a = ends.get(k.checked_sub(1)?)?;
    // East, north meters from `a` (the short way around the antimeridian).
    let cos = a.at.0.to_radians().cos();
    let en = |p: &SplineEnd| (unwrap_lon(0.0, p.at.1 - a.at.1) * M_PER_DEG * cos, (p.at.0 - a.at.0) * M_PER_DEG);
    let sub = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0, p.1 - q.1);
    let end = en(b);
    let len = end.0.hypot(end.1);
    if len < 1.0 {
        return Some(vec![a.at, b.at]);
    }
    let stop = (0.0, 0.0);
    // The end vector of a spline, by the point after it.
    let end_vec = |start: &SplineEnd, end: &SplineEnd, next: Option<&SplineEnd>| match next {
        Some(next) if end.through && end.terrain == next.terrain => sub(en(next), en(if next.spline { start } else { end })),
        _ => stop,
    };
    let v0 = match k.checked_sub(2).and_then(|k| ends.get(k)) {
        Some(before) if a.through && a.terrain == b.terrain => {
            if a.spline {
                end_vec(before, a, Some(b))
            } else {
                sub(stop, en(before))
            }
        }
        _ => stop,
    };
    let v1 = end_vec(a, b, ends.get(k + 1));
    let sum = v0.0.hypot(v0.1) + v1.0.hypot(v1.1);
    let scale = if sum > 4.0 * len { 4.0 * len / sum } else { 1.0 };
    // Finely along the curve (with the length so far), then points evenly spaced by length: the
    // curve's own parameter bunches them where a long end vector makes it slow.
    let mut fine: Vec<(f64, f64, f64)> = Vec::with_capacity(FINE + 1);
    for s in 0..=FINE {
        let u = s as f64 / FINE as f64;
        let (u2, u3) = (u * u, u * u * u);
        let (h10, h01, h11) = ((u3 - 2.0 * u2 + u) * scale, 3.0 * u2 - 2.0 * u3, (u3 - u2) * scale);
        let (x, y) = (h10 * v0.0 + h01 * end.0 + h11 * v1.0, h10 * v0.1 + h01 * end.1 + h11 * v1.1);
        let so_far = fine.last().map_or(0.0, |p| p.2 + (x - p.0).hypot(y - p.1));
        fine.push((x, y, so_far));
    }
    let mut out = Vec::with_capacity(STEPS + 1);
    out.push(a.at);
    let whole = fine.last()?.2;
    let mut steps = fine.array_windows();
    let [mut p, mut q] = *steps.next()?;
    for s in 1..STEPS {
        let to = whole * s as f64 / STEPS as f64;
        while q.2 < to
            && let Some(step) = steps.next()
        {
            [p, q] = *step;
        }
        let f = if q.2 > p.2 { (to - p.2) / (q.2 - p.2) } else { 0.0 };
        let (x, y) = (p.0 + (q.0 - p.0) * f, p.1 + (q.1 - p.1) * f);
        out.push((a.at.0 + y / M_PER_DEG, wrap_lon(a.at.1 + x / (M_PER_DEG * cos))));
    }
    out.push(b.at);
    Some(out)
}

/// Why a copter stops at a waypoint its spline path would otherwise fly through.
pub const SPLINE_STOP_NOTE: &str = "The copter stops here: the altitude frame changes between Terrain and not, and ArduCopter can't fly a spline through that change. To fly through, use Terrain on both sides, or Absolute / Relative on both.";

fn item_at<'a>(p: &PathPoint, rows: &'a [Item]) -> Option<&'a MissionItem> {
    rows.get(p.row?).map(|r| &r.item)
}

fn end_at(p: &PathPoint, rows: &[Item]) -> SplineEnd {
    let it = item_at(p, rows);
    SplineEnd {
        at: p.at(),
        spline: it.is_some_and(|it| it.command == mav_cmd::NAV_SPLINE_WAYPOINT),
        through: it.is_some_and(flown_through),
        terrain: it.is_some_and(|it| it.frame == TERRAIN),
    }
}

/// The rows where a copter stops on its spline path for a change of altitude frame between Terrain
/// and not: flown through otherwise, with a spline leg in or out. `path`: `geo::path`.
pub fn spline_stops(path: &[PathPoint], rows: &[Item], copter: bool) -> BTreeSet<usize> {
    let stops = |[p, next]: &[PathPoint; 2]| {
        let (a, b) = (end_at(p, rows), end_at(next, rows));
        p.row.filter(|_| a.through && (a.spline || b.spline) && a.terrain != b.terrain)
    };
    path.array_windows().filter(|_| copter).filter_map(stops).collect()
}

/// A RETURN_TO_LAUNCH between path point `k` and the next: the vehicle stops at `k` (the RTL has no
/// location to aim at).
fn rtl_after(path: &[PathPoint], rows: &[Item], k: usize) -> bool {
    let Some(p) = path.get(k) else { return false };
    let from = p.row.map_or(0, |r| r + 1);
    let between = path.get(k + 1).and_then(|next| rows.get(from..next.row?));
    between.is_some_and(|rows| rows.iter().any(|r| r.item.command == mav_cmd::NAV_RETURN_TO_LAUNCH))
}

/// Changes when anything that shapes `path_curves` or `spline_stops` does: a cache key.
pub fn curves_key(path: &[PathPoint], rows: &[Item], copter: bool) -> u64 {
    let mut h = DefaultHasher::new();
    copter.hash(&mut h);
    for (k, p) in path.iter().enumerate() {
        (p.row, p.lat.to_bits(), p.lon.to_bits()).hash(&mut h);
        if let Some(it) = item_at(p, rows).filter(|_| copter) {
            (it.command, it.param1 > 0.0, it.frame, rtl_after(path, rows, k)).hash(&mut h);
        }
    }
    h.finish()
}

/// The spline legs of a mission drawn in list order, by the row each goes to; none unless a copter
/// flies it. `path`: `geo::path`.
pub fn path_curves(path: &[PathPoint], rows: &[Item], copter: bool) -> HashMap<usize, Vec<LatLon>> {
    if !copter || !rows.iter().any(|r| r.item.command == mav_cmd::NAV_SPLINE_WAYPOINT) {
        return HashMap::new();
    }
    let end = |(k, p)| {
        let e = end_at(p, rows);
        SplineEnd {
            through: e.through && !rtl_after(path, rows, k),
            ..e
        }
    };
    let ends: Vec<SplineEnd> = path.iter().enumerate().map(end).collect();
    path.iter().enumerate().filter_map(|(k, p)| Some((p.row?, spline_curve(&ends, k)?))).collect()
}

/// A DO_JUMP's leg to a copter's spline waypoint: from the point it jumps from (`from`; None:
/// home), arriving there as along the path before it, to the target row, aimed on at the point
/// after it. None when the target isn't a spline waypoint, or not a copter.
pub fn jump_curve(path: &[PathPoint], rows: &[Item], from: Option<usize>, to: usize, copter: bool) -> Option<Vec<LatLon>> {
    if !copter || rows.get(to)?.item.command != mav_cmd::NAV_SPLINE_WAYPOINT {
        return None;
    }
    let at = |row| path.iter().position(|p| p.row == row);
    let (from, to) = (at(from)?, at(Some(to))?);
    let before = from.saturating_sub(1);
    let points = path.get(before..=from)?.iter().chain(path.iter().skip(to).take(2));
    let ends: Vec<SplineEnd> = points.map(|p| end_at(p, rows)).collect();
    spline_curve(&ends, from - before + 1)
}

/// A curve with continuous longitudes (they run past ±180 across the antimeridian), as a map line
/// needs.
pub fn continuous(curve: &[LatLon]) -> Vec<LatLon> {
    let mut out: Vec<LatLon> = Vec::with_capacity(curve.len());
    for p in curve {
        out.push((p.0, out.last().map_or(p.1, |last| unwrap_lon(last.1, p.1))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::geo::{distance_m, path};
    use super::*;

    fn end(lat: f64, lon: f64, spline: bool, through: bool) -> SplineEnd {
        SplineEnd {
            at: (lat, lon),
            spline,
            through,
            terrain: false,
        }
    }

    /// Heading from p to q on a local flat grid.
    fn heading(p: LatLon, q: LatLon) -> f64 {
        ((q.1 - p.1) * p.0.to_radians().cos()).atan2(q.0 - p.0).to_degrees()
    }

    #[track_caller]
    fn heads(p: LatLon, q: LatLon, to: f64) {
        let off = unwrap_lon(0.0, heading(p, q) - to);
        assert!(off.abs() < 10.0, "{off}° off"); // each step is ~30 m of a curve
    }

    fn row(lat: f64, lon: f64, command: u16, frame: u8) -> Item {
        let item = MissionItem {
            command,
            frame,
            ..MissionItem::home(lat, lon, 100.0)
        };
        Item {
            uid: 0,
            item,
            locks: vec![],
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }

    fn curves(rows: &[Item], copter: bool) -> HashMap<usize, Vec<LatLon>> {
        path_curves(&path(Some(&MissionItem::home(40.0, -87.0, 200.0)), rows), rows, copter)
    }

    #[test]
    fn ends_and_straight_lines() {
        assert!(spline_curve(&[end(40.0, -87.0, false, true), end(40.01, -87.0, false, true)], 1).is_none());
        assert!(spline_curve(&[end(40.0, -87.0, true, true)], 0).is_none());
        // From a stop to a stop: straight, evenly spaced, exactly on the ends.
        let c = spline_curve(&[end(40.0, -87.0, false, false), end(40.01, -86.99, true, true)], 1).unwrap();
        assert!(c.len() == 65 && c[0] == (40.0, -87.0) && c[64] == (40.01, -86.99));
        assert!(c.iter().all(|p| (p.0 - 40.0 - (p.1 + 87.0)).abs() < 1e-9));
        assert!((c[32].0 - 40.005).abs() < 1e-6);
    }

    #[test]
    fn follows_the_legs_before_and_after() {
        // North, then a spline east, then straight south.
        let ends = [
            end(40.0, -87.0, false, false),
            end(40.01, -87.0, false, true),
            end(40.01, -86.98, true, true),
            end(39.99, -86.98, false, true),
        ];
        let c = spline_curve(&ends, 2).unwrap();
        heads(c[0], c[1], 0.0);
        heads(c[63], c[64], 180.0);
        assert!(c.iter().any(|p| p.0 > 40.01 + 50.0 / M_PER_DEG), "bows out north");
        // A stop at its end: it doesn't arrive toward the next point.
        let mut stop = ends;
        stop[2].through = false;
        let c = spline_curve(&stop, 2).unwrap();
        assert!((heading(c[63], c[64]) - 180.0).abs() > 10.0);
        // Terrain there and not on either side: straight.
        let mut terrain = ends;
        terrain[2].terrain = true;
        assert!(spline_curve(&terrain, 2).unwrap().iter().all(|p| (p.0 - 40.01).abs() < 1e-9));
        // Before another spline: parallel to the line from its start to the point after, and the
        // next one leaves that way.
        let ends = [
            end(40.0, -87.0, false, false),
            end(40.01, -87.0, true, true),
            end(40.01, -86.98, true, true),
            end(40.02, -86.97, true, true),
        ];
        let (c, d) = (spline_curve(&ends, 2).unwrap(), spline_curve(&ends, 3).unwrap());
        let to = heading(ends[1].at, ends[3].at);
        heads(c[63], c[64], to);
        heads(d[0], d[1], to);
    }

    #[test]
    fn a_short_leg_does_not_swing_far_out() {
        let ends = [
            end(39.9, -87.0, false, false),
            end(40.0, -87.0, false, true),
            end(40.0, -86.9999, true, true),
            end(39.9, -86.9999, false, true),
        ];
        let len = distance_m(ends[1].at, ends[2].at);
        assert!(spline_curve(&ends, 2).unwrap().iter().all(|p| distance_m(ends[1].at, *p) < 4.0 * len));
    }

    #[test]
    fn curves_of_a_mission() {
        let mut rows = vec![
            row(40.01, -87.0, 16, 3),
            row(40.01, -86.98, 82, 3),
            row(40.0, -86.97, 82, 3),
            row(39.99, -86.97, 16, 3),
        ];
        let c = curves(&rows, true);
        assert!(c.len() == 2 && c.contains_key(&1) && c.contains_key(&2));
        assert!(curves(&rows, false).is_empty());
        // A jump from the last row back to the first spline is aimed on at the one after it.
        let p = path(None, &rows);
        let j = jump_curve(&p, &rows, Some(3), 1, true).unwrap();
        assert!(j[0] == (39.99, -86.97) && j[64] == (40.01, -86.98));
        heads(j[63], j[64], heading((39.99, -86.97), (40.0, -86.97)));
        assert!(jump_curve(&p, &rows, Some(3), 0, true).is_none());
        // A RETURN_TO_LAUNCH after a spline stops it there, as the end of the mission does.
        rows.truncate(2);
        let last = curves(&rows, true)[&1].clone();
        rows.extend([row(0.0, 0.0, 178, 3), row(40.02, -86.98, 16, 3)]);
        let (on, key) = (curves(&rows, true)[&1].clone(), curves_key(&path(None, &rows), &rows, true));
        rows[2].item.command = mav_cmd::NAV_RETURN_TO_LAUNCH;
        assert!(on != last && curves(&rows, true)[&1] == last);
        assert_ne!(curves_key(&path(None, &rows), &rows, true), key);
    }

    #[test]
    fn stops_at_frame_changes() {
        let mut rows = vec![
            row(40.01, -87.0, 16, 3),
            row(40.01, -86.99, 82, 3),
            row(40.02, -86.99, 82, 10),
            row(40.03, -86.99, 82, 10),
            row(40.03, -86.98, 16, 3),
            row(40.02, -86.98, 82, 0),
            row(40.01, -86.98, 82, 3),
        ];
        let stops = |rows: &[Item], copter| spline_stops(&path(None, rows), rows, copter).into_iter().collect::<Vec<_>>();
        assert_eq!(stops(&rows, true), [1, 3]);
        assert!(stops(&rows, false).is_empty());
        rows[1].item.param1 = 5.0; // stops there on purpose
        assert_eq!(stops(&rows, true), [3]);
    }

    #[test]
    fn continuous_across_the_antimeridian() {
        let c = continuous(&[(0.0, 179.9), (0.0, -179.9), (0.0, -179.8)]);
        assert!((c[1].1 - 180.1).abs() < 1e-9 && (c[2].1 - 180.2).abs() < 1e-9);
    }
}
