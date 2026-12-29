//! How high to fly, how far apart, and how often to take a photo, for a map made of photos: from the
//! camera, the ground resolution wanted (GSD, the ground one pixel covers) and the overlap.
//!
//! The formulas are Pix4D's (`docs/mapping-surveys.md` has the pages and why it is done this way):
//! height = image width × GSD × focal length / sensor width; a photo covers its pixels × GSD, and the
//! next is that × (1 − overlap) further on.
//!
//! Ground that isn't flat: the lowest ground is seen the coarsest and the highest ground gets the
//! least overlap, so the height comes from the one and the distances from the other. What was asked
//! for then holds everywhere.

use serde::{Deserialize, Serialize};

use crate::geo::{distance_m, wrap_lon};
use crate::survey::{MIN_SPACING, Point};

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Camera {
    /// mm.
    pub sensor_width: f64,
    /// The lens's own, not its 35 mm equivalent (mm).
    pub focal_length: f64,
    /// Pixels, along the sensor's width and across it.
    pub image_width: f64,
    pub image_height: f64,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Overlap {
    /// Of each photo with the next (0..1).
    pub front: f64,
    /// Of each line with the one beside it (0..1).
    pub side: f64,
    /// The image's width lies across the flight direction, as cameras are usually mounted.
    pub wide_across: bool,
}

impl Default for Overlap {
    /// Pix4D's least for most cases: 75 % and 60 %.
    fn default() -> Self {
        Self {
            front: 0.75,
            side: 0.6,
            wide_across: true,
        }
    }
}

/// What to set, and what comes of it. Meters.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Photos {
    /// From what the survey's altitudes are measured from.
    pub alt: f64,
    pub spacing: f64,
    pub every: f64,
    /// Above the highest and above the lowest ground.
    pub above: (f64, f64),
    /// GSD at the highest and at the lowest ground.
    pub gsd: (f64, f64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoPhotos {
    /// A number is missing.
    Incomplete,
    /// Some of the ground is as high as the flight.
    IntoGround,
    /// Lines would be closer than a survey's can be.
    TooClose,
}

impl Camera {
    pub fn is_complete(&self) -> bool {
        [self.sensor_width, self.focal_length, self.image_width, self.image_height]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
    }

    /// The height above the ground for a GSD, m.
    pub fn height(&self, gsd: f64) -> f64 {
        self.image_width * gsd * self.focal_length / self.sensor_width
    }

    /// The GSD from a height, m.
    pub fn gsd(&self, height: f64) -> f64 {
        height * self.sensor_width / (self.image_width * self.focal_length)
    }
}

/// `ground`: the lowest and the highest, from what the survey's altitudes are measured from.
pub fn photos(camera: &Camera, overlap: &Overlap, gsd: f64, ground: (f64, f64)) -> Result<Photos, NoPhotos> {
    let share = |o: f64| (0.0..1.0).contains(&o);
    if !camera.is_complete() || !(gsd.is_finite() && gsd > 0.0) || !share(overlap.front) || !share(overlap.side) {
        return Err(NoPhotos::Incomplete);
    }
    let (low, high) = ground;
    let most = camera.height(gsd);
    let alt = low + most;
    let least = alt - high;
    if least <= 0.0 {
        return Err(NoPhotos::IntoGround);
    }
    let finest = camera.gsd(least);
    let (across, along) = if overlap.wide_across {
        (camera.image_width, camera.image_height)
    } else {
        (camera.image_height, camera.image_width)
    };
    let spacing = across * finest * (1.0 - overlap.side);
    if spacing < MIN_SPACING {
        return Err(NoPhotos::TooClose);
    }
    Ok(Photos {
        alt,
        spacing,
        every: along * finest * (1.0 - overlap.front),
        above: (least, most),
        gsd: (finest, gsd),
    })
}

/// As close as the terrain data has heights, and no more points than this each way.
const STEP_M: f64 = 30.0;
const MOST: f64 = 100.0;

/// Where to ask for the ground's height to know an area's lowest and highest: its corners, its edges
/// and a grid inside.
pub fn ground_points(area: &[Point]) -> Vec<Point> {
    let Some(&[lat0, lon0]) = area.first() else { return Vec::new() };
    // From the first corner, so that an area may lie across the 180° meridian.
    let ring: Vec<Point> = area.iter().map(|p| [p[0] - lat0, wrap_lon(p[1] - lon0)]).collect();
    let bound = |i: usize| {
        let all = ring.iter().filter_map(move |p| p.get(i).copied());
        all.fold((0.0f64, 0.0f64), |(a, b), v| (a.min(v), b.max(v)))
    };
    let ((south, north), (west, east)) = (bound(0), bound(1));
    let steps = |a: Point, b: Point| {
        let far = distance_m((lat0 + a[0], a[1]), (lat0 + b[0], b[1]));
        (far / STEP_M).ceil().clamp(1.0, MOST) as usize
    };
    let between = |a: f64, b: f64, i: usize, n: usize| a + (b - a) * i as f64 / n as f64;
    let mut out = Vec::new();
    let sides = || ring.iter().zip(ring.iter().cycle().skip(1));
    for (a, b) in sides() {
        let n = steps(*a, *b);
        out.extend((0..n).map(|i| [between(a[0], b[0], i, n), between(a[1], b[1], i, n)]));
    }
    let (rows, columns) = (steps([south, west], [north, west]), steps([south, west], [south, east]));
    for i in 1..rows {
        let lat = between(south, north, i, rows);
        // Where this row crosses the outline: inside from each odd one to the next.
        let crosses = sides().filter(|(a, b)| (a[0] > lat) != (b[0] > lat));
        let mut at: Vec<f64> = crosses.map(|(a, b)| a[1] + (b[1] - a[1]) * (lat - a[0]) / (b[0] - a[0])).collect();
        at.sort_by(f64::total_cmp);
        let inside = |lon: f64| at.iter().filter(|x| **x < lon).count() % 2 == 1;
        out.extend(
            (1..columns)
                .map(|j| between(west, east, j, columns))
                .filter(|lon| inside(*lon))
                .map(|lon| [lat, lon]),
        );
    }
    out.into_iter().map(|p| [lat0 + p[0], wrap_lon(lon0 + p[1])]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The camera of Pix4D's example.
    const CAMERA: Camera = Camera {
        sensor_width: 6.17,
        focal_length: 5.0,
        image_width: 4000.0,
        image_height: 3000.0,
    };

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 0.01, "{a} {b}");
    }

    /// Its height for 5 cm: 162.07 m. A photo 4000 pixels long the way it flies covers 200 m; at 75 %
    /// the next is 50 m on.
    #[test]
    fn pix4ds_examples() {
        near(CAMERA.height(0.05), 162.07);
        near(CAMERA.gsd(CAMERA.height(0.05)), 0.05);
        let along = Overlap {
            wide_across: false,
            ..Overlap::default()
        };
        let p = photos(&CAMERA, &along, 0.05, (0.0, 0.0)).unwrap();
        near(p.alt, 162.07);
        near(p.every, 50.0);
        near(p.spacing, 150.0 * 0.4);
        let p = photos(&CAMERA, &Overlap::default(), 0.05, (0.0, 0.0)).unwrap();
        near(p.every, 37.5);
        near(p.spacing, 80.0);
    }

    #[test]
    fn hills_keep_both_the_resolution_and_the_overlap() {
        let (low, high) = (-20.0, 60.0);
        let p = photos(&CAMERA, &Overlap::default(), 0.05, (low, high)).unwrap();
        near(p.alt, 142.07);
        near(p.above.0, 82.07);
        near(p.above.1, 162.07);
        assert!(p.gsd.0 < 0.05 && p.gsd.1 == 0.05);
        // On the highest ground, the photos still overlap as much as asked.
        near(1.0 - p.spacing / (4000.0 * p.gsd.0), 0.6);
        near(1.0 - p.every / (3000.0 * p.gsd.0), 0.75);
        assert_eq!(photos(&CAMERA, &Overlap::default(), 0.05, (0.0, 163.0)), Err(NoPhotos::IntoGround));
        assert_eq!(photos(&CAMERA, &Overlap::default(), 1e-5, (0.0, 0.0)), Err(NoPhotos::TooClose));
        assert_eq!(photos(&Camera::default(), &Overlap::default(), 0.05, (0.0, 0.0)), Err(NoPhotos::Incomplete));
        assert_eq!(photos(&CAMERA, &Overlap::default(), f64::NAN, (0.0, 0.0)), Err(NoPhotos::Incomplete));
    }

    #[test]
    fn the_ground_is_asked_for_inside_the_area_only() {
        // An L across the 180° meridian, about 1.1 km.
        let l = [
            [0.0, 179.995],
            [0.0, -179.995],
            [0.005, -179.995],
            [0.005, 180.0],
            [0.01, 180.0],
            [0.01, 179.995],
        ];
        let p = ground_points(&l);
        assert!((500..2000).contains(&p.len()), "{}", p.len());
        let from = |lon: f64| wrap_lon(lon - 180.0);
        assert!(p.iter().all(|p| p[0] <= 0.005 + 1e-9 || from(p[1]) <= 1e-9), "not in the notch");
        assert!(p.iter().any(|p| p[0] > 0.004 && from(p[1]) > 0.004));
        // Any size stays a bounded amount of work.
        assert!(ground_points(&[[0.0, 0.0], [0.0, 50.0], [50.0, 50.0], [50.0, 0.0]]).len() < 11_000);
        assert!(ground_points(&[]).is_empty());
    }
}
