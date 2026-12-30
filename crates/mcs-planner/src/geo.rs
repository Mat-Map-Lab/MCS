//! Geometry of plans: the points a path goes through and its legs (src/mission/geo.ts). What isn't about
//! plans is in `mcs_geo`.

use mcs_mission::MissionItem;

use crate::leg_path::LegPath;
use crate::plan::{ABSOLUTE, Item, RELATIVE, TERRAIN, has_position};
pub use mcs_geo::{EARTH_M, LatLon, along_line, bearing_deg, destination, distance_m, great_circle_path, great_circle_point, unwrap_lon, wrap_lon};

/// A point the path goes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PathPoint {
    /// Mission row; None: home.
    pub row: Option<usize>,
    pub lat: f64,
    pub lon: f64,
}

impl PathPoint {
    pub fn at(self) -> LatLon {
        (self.lat, self.lon)
    }
}

/// A home that is somewhere (0, 0 is not set).
pub fn home_set(home: Option<&MissionItem>) -> Option<&MissionItem> {
    home.filter(|h| h.x != 0.0 || h.y != 0.0)
}

/// Home, then every row with a position.
pub fn path(home: Option<&MissionItem>, rows: &[Item]) -> Vec<PathPoint> {
    let at = |row, it: &MissionItem| PathPoint { row, lat: it.x, lon: it.y };
    let rows = rows.iter().enumerate().filter(|(_, r)| has_position(&r.item));
    home_set(home)
        .map(|h| at(None, h))
        .into_iter()
        .chain(rows.map(|(i, r)| at(Some(i), &r.item)))
        .collect()
}

/// The leg to a row from the point before it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Leg {
    /// The row it comes from; None: home.
    pub from: Option<usize>,
    pub dist: f64,
    pub bearing: f64,
    /// Climb (+) or descent angle, degrees; None when the two altitudes can't be compared, or the
    /// vehicle follows the ground along it.
    pub angle: Option<f64>,
    /// An end is in the Terrain frame: flown along the ground (`terrain_legs`).
    pub terrain: bool,
}

/// The leg to each row; None for rows without one.
pub fn legs(home: Option<&MissionItem>, rows: &[Item], path: LegPath) -> Vec<Option<Leg>> {
    let home = home_set(home);
    let msl = |it: &MissionItem| match it.frame {
        ABSOLUTE => Some(it.z),
        RELATIVE => Some(it.z + home?.z),
        _ => None,
    };
    let mut before: Option<(Option<usize>, &MissionItem)> = home.map(|h| (None, h));
    let leg = rows.iter().enumerate().map(|(i, r)| {
        let b = &r.item;
        if !has_position(b) {
            return None;
        }
        before.replace((Some(i), b)).map(|(from, a)| {
            let (pa, pb) = ((a.x, a.y), (b.x, b.y));
            let dist = path.length(pa, pb);
            let terrain = a.frame == TERRAIN || b.frame == TERRAIN;
            let up = match terrain {
                true => None,
                false if a.frame == b.frame => Some(b.z - a.z),
                false => msl(b).zip(msl(a)).map(|(b, a)| b - a),
            };
            Leg {
                from,
                dist,
                bearing: path.bearing(pa, pb),
                angle: up.filter(|_| dist >= 0.1).map(|z| z.atan2(dist).to_degrees()),
                terrain,
            }
        })
    });
    leg.collect()
}
