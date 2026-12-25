//! Antenna line of sight: where terrain stands between the ground station's antenna and the
//! aircraft (the 3D Flight Map's Antenna LOS layer). Brought in from the Antenna LOS plugin
//! (Mat-Map-Lab/antennaLOS-mcsPlugin, `los_template.html` `rayCheck`), same math:
//!
//! - the straight line from the antenna (its ground plus its height) to the aircraft is sampled
//!   about every [`RAY_STEP_M`] (SRTM's 1 arc-second spacing), and its clearance above the ground
//!   at each sample is the line's height minus the ground's;
//! - Earth curvature, when on: the ground under the line is raised by d1·d2 / (2·k·R), with k the
//!   effective Earth radius factor (4/3 for a standard atmosphere, ITU-R P.453 / P.530);
//! - a Fresnel criterion, when chosen: a sample must also clear a fraction of the first Fresnel
//!   zone's radius there, √(λ·d1·d2 / d) (ITU-R P.530 §2.2.2).
//!
//! A point is Blocked where the line itself goes under the ground, Fresnel where only the zone
//! does, else Clear; Unknown where a ground height under the line (or the antenna's) isn't known.

use std::cell::RefCell;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::srtm::Terrain;

/// Mean Earth radius, m (IUGG), as the plugin.
const EARTH_RADIUS_M: f64 = 6_371_008.8;
const LIGHT_SPEED_M_S: f64 = 299_792_458.0;
const M_PER_DEG: f64 = EARTH_RADIUS_M * std::f64::consts::PI / 180.0;
/// The line to the aircraft is sampled this often (SRTM's spacing, ~30 m)…
pub const RAY_STEP_M: f64 = 30.0;
/// …but at most this many times (a longer line is sampled more sparsely).
const RAY_MAX_SAMPLES: usize = 600;
/// The path is checked at least this often along it…
pub const PATH_STEP_M: f64 = 50.0;
/// …and at most at this many points in all (a longer path is checked more sparsely).
const PATH_MAX_SAMPLES: usize = 1000;

/// The ground station's antenna.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LosAntenna {
    pub lat: f64,
    pub lon: f64,
    /// Height of the antenna above the ground under it, m.
    pub height: f64,
}

/// What must be clear between the antenna and the aircraft.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LosRadio {
    /// Part of the first Fresnel zone that must be clear too; null: the line itself only
    /// (geometric line of sight).
    pub fresnel: Option<LosFresnel>,
    /// Earth curvature with this effective Earth radius factor (k, 4/3 standard); null: a flat
    /// Earth.
    pub k_factor: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LosFresnel {
    /// The link's frequency, Hz.
    pub frequency: f64,
    /// The fraction of the first Fresnel zone's radius that must be clear, 0 to 1 (0.6: 60%).
    pub clearance: f64,
}

/// What stands between the antenna and a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LosStatus {
    /// The line and the Fresnel zone asked for are clear of the terrain.
    Clear,
    /// The line is clear, the part of the Fresnel zone asked for isn't.
    Fresnel,
    /// The terrain is in the way of the line itself.
    Blocked,
    /// A ground height under the line (or the antenna's) isn't known.
    Unknown,
}

/// A point checked: where it is and what stands between it and the antenna.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LosSample {
    pub lat: f64,
    pub lon: f64,
    /// m AMSL
    pub alt: f64,
    pub status: LosStatus,
    /// The least clearance against the criterion along the line, m (negative: obstructed by that
    /// much); null when Unknown, or the point is at the antenna.
    pub clearance: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LosResult {
    /// The ground under the antenna, m AMSL; null when not known (yet).
    pub antenna_ground: Option<f64>,
    /// Each path given, resampled along it (about every 50 m, the ends kept), each point checked.
    pub paths: Vec<Vec<LosSample>>,
    /// Some terrain was still downloading: ask again shortly for the Unknown points.
    pub pending: bool,
}

/// A ground height: known (sea level over the ocean), missing for good (a void, offline), or not
/// yet (downloading).
fn height(t: Terrain, pending: &mut bool) -> Option<f64> {
    match t {
        Terrain::Height(h) => Some(h),
        Terrain::Ocean => Some(0.0),
        Terrain::Downloading => {
            *pending = true;
            None
        }
        Terrain::Missing | Terrain::Offline => None,
    }
}

fn wrap180(d: f64) -> f64 {
    (d + 540.0).rem_euclid(360.0) - 180.0
}

/// Checks every path (points: lat, lon, m AMSL) from `antenna`, with `ground` giving the terrain
/// at a point (lat, lon).
pub fn analyze(antenna: &LosAntenna, radio: &LosRadio, paths: &[Vec<(f64, f64, f64)>], ground: impl Fn(f64, f64) -> Terrain) -> Result<LosResult, String> {
    let mut a = Analysis::new(antenna, radio, paths, ground)?;
    a.go_on(usize::MAX);
    Ok(a.finish())
}

/// [`analyze`] a few samples at a time, for a page: it has no thread to do it all on.
pub struct Analysis<F> {
    antenna: LosAntenna,
    radio: LosRadio,
    ground: Memo<F>,
    /// The path and the sample to check next.
    next: (usize, usize),
    result: LosResult,
}

impl<F: Fn(f64, f64) -> Terrain> Analysis<F> {
    pub fn new(antenna: &LosAntenna, radio: &LosRadio, paths: &[Vec<(f64, f64, f64)>], ground: F) -> Result<Self, String> {
        if !(antenna.lat.is_finite() && antenna.lon.is_finite() && antenna.lat.abs() <= 90.0) {
            return Err("The antenna's position isn't a valid latitude and longitude.".into());
        }
        if !antenna.height.is_finite() || antenna.height < 0.0 {
            return Err("The antenna's height above the ground can't be negative.".into());
        }
        if let Some(f) = radio.fresnel
            && !(f.frequency.is_finite() && f.frequency > 0.0 && (0.0..=1.0).contains(&f.clearance))
        {
            return Err("The Fresnel zone needs a frequency above 0 and a clearance from 0 to 100%.".into());
        }
        if let Some(k) = radio.k_factor
            && !(k.is_finite() && k > 0.0)
        {
            return Err("The Earth radius factor k must be above 0.".into());
        }
        let mut pending = false;
        let antenna_ground = height(ground(antenna.lat, antenna.lon), &mut pending);
        let unknown = |(lat, lon, alt)| LosSample {
            lat,
            lon,
            alt,
            status: LosStatus::Unknown,
            clearance: None,
        };
        let paths = resample(paths).into_iter().map(|p| p.into_iter().map(unknown).collect()).collect();
        Ok(Self {
            antenna: *antenna,
            radio: *radio,
            ground: Memo::new(ground),
            next: (0, 0),
            result: LosResult {
                antenna_ground,
                paths,
                pending,
            },
        })
    }

    /// Checks up to `samples` more. True: that was the last one.
    pub fn go_on(&mut self, samples: usize) -> bool {
        let LosResult {
            antenna_ground: Some(g),
            paths,
            pending,
        } = &mut self.result
        else {
            return true;
        };
        let top = *g + self.antenna.height;
        let mut left = samples;
        while let Some(path) = paths.get_mut(self.next.0) {
            let Some(s) = path.get_mut(self.next.1) else {
                self.next = (self.next.0 + 1, 0);
                continue;
            };
            if left == 0 {
                return false;
            }
            (s.status, s.clearance) = check_ray(&self.antenna, top, &self.radio, (s.lat, s.lon, s.alt), &self.ground, pending);
            self.next.1 += 1;
            left -= 1;
        }
        true
    }

    /// What wasn't checked is unknown.
    pub fn finish(self) -> LosResult {
        self.result
    }
}

/// Ground lookups cached for one check. Rays to neighboring path points cross the same ground
/// (all of it near the antenna), and a lookup where no tile is ready (downloading, missing)
/// costs a try at the file each time. Known heights are kept per [`CELL_DEG`] cell, the answer
/// at the cell's center; an unknown answer for the whole [`BLOCK_DEG`] block around it (a tile
/// spans more: asked again on the next check).
struct Memo<F> {
    ground: F,
    cells: RefCell<HashMap<(i64, i64), Terrain>>,
    blocks: RefCell<HashMap<(i64, i64), Terrain>>,
}

/// SRTM's spacing, 1 arc-second.
const CELL_DEG: f64 = 1.0 / 3600.0;
/// ~500 m: inside one tile of either dataset nearly everywhere (level 12 tiles: 0.088°).
const BLOCK_DEG: f64 = 0.005;

impl<F: Fn(f64, f64) -> Terrain> Memo<F> {
    fn new(ground: F) -> Self {
        Self {
            ground,
            cells: RefCell::default(),
            blocks: RefCell::default(),
        }
    }

    fn at(&self, lat: f64, lon: f64) -> Terrain {
        let cell = ((lat / CELL_DEG).round() as i64, (lon / CELL_DEG).round() as i64);
        if let Some(t) = self.cells.borrow().get(&cell) {
            return *t;
        }
        let block = ((lat / BLOCK_DEG).floor() as i64, (lon / BLOCK_DEG).floor() as i64);
        if let Some(t) = self.blocks.borrow().get(&block) {
            return *t;
        }
        let t = (self.ground)(cell.0 as f64 * CELL_DEG, cell.1 as f64 * CELL_DEG);
        match t {
            Terrain::Height(_) | Terrain::Ocean => self.cells.borrow_mut().insert(cell, t),
            _ => self.blocks.borrow_mut().insert(block, t),
        };
        t
    }
}

/// Meters east and north of `from` to `to` (a flat Earth around `from`: fine for the tens of km
/// a radio link spans).
fn east_north(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let cos = from.0.to_radians().cos();
    (wrap180(to.1 - from.1) * M_PER_DEG * cos, (to.0 - from.0) * M_PER_DEG)
}

/// The line from the antenna's top (`top`, m AMSL) to `target`: its status and least clearance
/// against the criterion.
fn check_ray<F: Fn(f64, f64) -> Terrain>(
    antenna: &LosAntenna,
    top: f64,
    radio: &LosRadio,
    target: (f64, f64, f64),
    ground: &Memo<F>,
    pending: &mut bool,
) -> (LosStatus, Option<f64>) {
    let (lat, lon, alt) = target;
    let (e, n) = east_north((antenna.lat, antenna.lon), (lat, lon));
    let d = e.hypot(n);
    if d < 1.0 {
        return (LosStatus::Clear, None);
    }
    let steps = ((d / RAY_STEP_M).ceil() as usize).clamp(2, RAY_MAX_SAMPLES);
    let dlon = wrap180(lon - antenna.lon);
    let lambda = radio.fresnel.map(|f| LIGHT_SPEED_M_S / f.frequency);
    let (mut geo, mut crit) = (f64::INFINITY, f64::INFINITY);
    let mut unknown = false;
    for i in 1..steps {
        let t = i as f64 / steps as f64;
        let Some(h) = height(ground.at(antenna.lat + (lat - antenna.lat) * t, wrap180(antenna.lon + dlon * t)), pending) else {
            unknown = true;
            continue;
        };
        let (d1, d2) = (d * t, d * (1.0 - t));
        let bulge = radio.k_factor.map_or(0.0, |k| d1 * d2 / (2.0 * k * EARTH_RADIUS_M));
        let g = top + (alt - top) * t - h - bulge;
        let c = match (radio.fresnel, lambda) {
            (Some(f), Some(l)) => g - f.clearance * (l * d1 * d2 / d).sqrt(),
            _ => g,
        };
        geo = geo.min(g);
        crit = crit.min(c);
    }
    // Blocked where it's known to be, whatever else isn't known; otherwise an unknown ground
    // height could hide an obstruction.
    if geo < 0.0 {
        (LosStatus::Blocked, Some(crit))
    } else if unknown {
        (LosStatus::Unknown, None)
    } else if crit < 0.0 {
        (LosStatus::Fresnel, Some(crit))
    } else {
        (LosStatus::Clear, Some(crit))
    }
}

/// Each path resampled about every [`PATH_STEP_M`] (sparser past [`PATH_MAX_SAMPLES`] in all),
/// straight between its points (altitude too), each given point kept.
pub fn resample(paths: &[Vec<(f64, f64, f64)>]) -> Vec<Vec<(f64, f64, f64)>> {
    let len = |a: &(f64, f64, f64), b: &(f64, f64, f64)| {
        let (e, n) = east_north((a.0, a.1), (b.0, b.1));
        e.hypot(n)
    };
    let total: f64 = paths.iter().flat_map(|p| p.windows(2).map(|w| len(&w[0], &w[1]))).sum();
    let step = PATH_STEP_M.max(total / PATH_MAX_SAMPLES as f64);
    paths
        .iter()
        .map(|p| {
            let mut out = Vec::new();
            for w in p.windows(2) {
                let (a, b) = (w[0], w[1]);
                // Less a millimeter: 1000 m at 50 m is 20 pieces, not 21 from rounding.
                let n = (((len(&a, &b) - 1e-3) / step).ceil() as usize).max(1);
                let dlon = wrap180(b.1 - a.1);
                for k in 0..n {
                    let t = k as f64 / n as f64;
                    out.push((a.0 + (b.0 - a.0) * t, wrap180(a.1 + dlon * t), a.2 + (b.2 - a.2) * t));
                }
            }
            if let Some(last) = p.last() {
                out.push(*last);
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANT: LosAntenna = LosAntenna {
        lat: 0.0,
        lon: 0.0,
        height: 2.0,
    };
    const GEO: LosRadio = LosRadio { fresnel: None, k_factor: None };
    /// A point `m` meters north of the antenna at `alt`.
    fn north(m: f64, alt: f64) -> (f64, f64, f64) {
        (m / M_PER_DEG, 0.0, alt)
    }
    /// A 50 m ridge `at` meters north of the antenna (flat at 0 m elsewhere).
    fn ridge(at: f64) -> impl Fn(f64, f64) -> Terrain {
        move |lat, _| {
            let m = lat * M_PER_DEG;
            Terrain::Height(if (m - at).abs() < 40.0 { 50.0 } else { 0.0 })
        }
    }
    fn one(radio: &LosRadio, p: (f64, f64, f64), ground: impl Fn(f64, f64) -> Terrain) -> LosSample {
        analyze(&ANT, radio, &[vec![p]], ground).unwrap().paths[0][0]
    }

    #[test]
    fn in_parts_it_finds_the_same() {
        let paths = [vec![north(200.0, 60.0), north(3000.0, 60.0)], vec![], vec![north(500.0, 300.0)]];
        let whole = analyze(&ANT, &GEO, &paths, ridge(1000.0)).unwrap();
        let mut a = Analysis::new(&ANT, &GEO, &paths, ridge(1000.0)).unwrap();
        let parts = 1 + std::iter::repeat_with(|| a.go_on(7)).take_while(|done| !done).count();
        assert_eq!(parts, whole.paths.iter().map(Vec::len).sum::<usize>().div_ceil(7));
        assert_eq!(a.finish(), whole);
    }

    #[test]
    fn flat_ground_is_clear() {
        let s = one(&GEO, north(5000.0, 100.0), |_, _| Terrain::Height(0.0));
        assert_eq!(s.status, LosStatus::Clear);
        assert!(s.clearance.unwrap() > 1.9, "{:?}", s.clearance);
    }

    #[test]
    fn ridge_blocks_low_aircraft_not_high() {
        // Halfway, the line from 2 m to 80 m passes at 41 m: under the 50 m ridge.
        assert_eq!(one(&GEO, north(2000.0, 80.0), ridge(1000.0)).status, LosStatus::Blocked);
        // From 2 m to 200 m it passes at 101 m.
        assert_eq!(one(&GEO, north(2000.0, 200.0), ridge(1000.0)).status, LosStatus::Clear);
    }

    #[test]
    fn fresnel_zone_obstructed_while_the_line_is_clear() {
        // The line clears the ridge by ~4-6 m at 1 km of 2 km; 60% of F1 at 900 MHz there is ~7.7 m.
        let radio = LosRadio {
            fresnel: Some(LosFresnel {
                frequency: 900e6,
                clearance: 0.6,
            }),
            k_factor: None,
        };
        let s = one(&radio, north(2000.0, 110.0), ridge(1000.0));
        assert_eq!(s.status, LosStatus::Fresnel);
        assert!(s.clearance.unwrap() < 0.0);
        assert_eq!(one(&GEO, north(2000.0, 110.0), ridge(1000.0)).status, LosStatus::Clear);
    }

    #[test]
    fn earth_curvature_raises_the_ground_between() {
        // 40 km out at 30 m over flat sea-level ground: the bulge midway is 20 km²/(2·4/3·R) ≈ 23.5 m,
        // the line there 16 m.
        let curved = LosRadio {
            fresnel: None,
            k_factor: Some(4.0 / 3.0),
        };
        assert_eq!(one(&GEO, north(40_000.0, 30.0), |_, _| Terrain::Ocean).status, LosStatus::Clear);
        assert_eq!(one(&curved, north(40_000.0, 30.0), |_, _| Terrain::Ocean).status, LosStatus::Blocked);
    }

    #[test]
    fn unknown_ground_is_unknown_and_pending_while_downloading() {
        let r = analyze(&ANT, &GEO, &[vec![north(2000.0, 100.0)]], |lat, _| {
            if lat * M_PER_DEG > 500.0 {
                Terrain::Downloading
            } else {
                Terrain::Height(0.0)
            }
        })
        .unwrap();
        assert_eq!(r.paths[0][0].status, LosStatus::Unknown);
        assert!(r.pending);
        // A void for good: unknown, not pending.
        let r = analyze(&ANT, &GEO, &[vec![north(2000.0, 100.0)]], |lat, _| {
            if lat * M_PER_DEG > 500.0 { Terrain::Missing } else { Terrain::Height(0.0) }
        })
        .unwrap();
        assert_eq!(r.paths[0][0].status, LosStatus::Unknown);
        assert!(!r.pending);
        // The antenna's own ground unknown: every point is.
        let r = analyze(&ANT, &GEO, &[vec![north(2000.0, 100.0)]], |_, _| Terrain::Downloading).unwrap();
        assert_eq!(r.antenna_ground, None);
        assert_eq!(r.paths[0][0].status, LosStatus::Unknown);
    }

    #[test]
    fn blocked_where_known_even_with_gaps() {
        let r = one(&GEO, north(2000.0, 80.0), |lat, _| {
            let m = lat * M_PER_DEG;
            if m > 1500.0 {
                Terrain::Missing
            } else {
                Terrain::Height(if (m - 1000.0).abs() < 40.0 { 50.0 } else { 0.0 })
            }
        });
        assert_eq!(r.status, LosStatus::Blocked);
    }

    #[test]
    fn resample_keeps_the_points_and_spaces_the_rest() {
        let path = vec![north(0.0, 100.0), north(1000.0, 200.0), north(1100.0, 200.0)];
        let out = resample(std::slice::from_ref(&path));
        assert_eq!(out[0].len(), 20 + 2 + 1);
        assert_eq!(out[0][0], path[0]);
        assert_eq!(out[0][20], path[1]);
        assert_eq!(*out[0].last().unwrap(), path[2]);
        // Altitude goes straight between the points.
        assert!((out[0][10].2 - 150.0).abs() < 1e-9);
        // A long path is sampled more sparsely, never more than the cap.
        let long = vec![north(0.0, 100.0), north(200_000.0, 100.0)];
        assert!(resample(&[long])[0].len() <= PATH_MAX_SAMPLES + 1);
    }

    #[test]
    fn ground_is_asked_once_per_cell_and_once_per_unknown_block() {
        use std::cell::Cell;
        // 200 points along a 10 km leg: ~200 rays of up to ~330 samples, over the same ground.
        let leg = vec![north(0.0, 200.0), (10_000.0 / M_PER_DEG, 0.01, 200.0)];
        let asked = Cell::new(0);
        let r = analyze(&ANT, &GEO, std::slice::from_ref(&leg), |_, _| {
            asked.set(asked.get() + 1);
            Terrain::Height(0.0)
        })
        .unwrap();
        let samples: usize = r.paths[0].len();
        assert!(samples > 150);
        // ~33 000 samples in all; the rays overlap nearly everywhere on this straight leg.
        assert!(asked.get() < 3_000, "{} lookups for {samples} points", asked.get());
        // Nothing there yet: a few lookups, not one per sample.
        asked.set(0);
        let r = analyze(&ANT, &GEO, &[leg], |lat, _| {
            asked.set(asked.get() + 1);
            if lat * M_PER_DEG > 300.0 {
                Terrain::Downloading
            } else {
                Terrain::Height(0.0)
            }
        })
        .unwrap();
        assert!(r.pending);
        assert!(asked.get() < 2_000, "{} lookups", asked.get());
    }

    #[test]
    fn bad_input_is_refused() {
        let flat = |_: f64, _: f64| Terrain::Height(0.0);
        assert!(analyze(&LosAntenna { height: -1.0, ..ANT }, &GEO, &[], flat).is_err());
        let r = LosRadio {
            fresnel: Some(LosFresnel {
                frequency: 0.0,
                clearance: 0.6,
            }),
            k_factor: None,
        };
        assert!(analyze(&ANT, &r, &[], flat).is_err());
        assert!(
            analyze(
                &ANT,
                &LosRadio {
                    fresnel: None,
                    k_factor: Some(0.0)
                },
                &[],
                flat
            )
            .is_err()
        );
    }
}
