//! Circles of mission items for the maps (loiter and acceptance radius), and where a loiter is left
//! on its tangent. As the app's src/mission/radii.ts and tangents.ts. Values come only through the
//! waypoint columns' mapping. Where the firmware flies its parameter instead of the item's radius
//! (`fallbacks`), that parameter's value is drawn, fainter.

use std::collections::HashSet;

use mcs_mission::DO_JUMP;
use mcs_mission::mav_cmd;
use mcs_mission::mission_commands::{PLANE, ROVER};

use super::fallbacks::{Lookup, assumed_param, loiter_radius_flown, param_radius, radius_ignored};
use super::geo::{LatLon, destination, unwrap_lon};
use super::leg_path::LegPath;
use crate::plan::{Item, get_field, has_position};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RadiusKind {
    Loiter,
    Accept,
}

impl RadiusKind {
    fn field(self) -> &'static str {
        match self {
            RadiusKind::Loiter => "radius",
            RadiusKind::Accept => "acceptRadius",
        }
    }
}

/// Which way a loiter circle is flown (a negative radius: counter-clockwise).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoiterDirection {
    Cw,
    Ccw,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadiusCircle {
    /// Mission row.
    pub index: usize,
    pub at: LatLon,
    /// Meters, always positive.
    pub radius: f64,
    pub kind: RadiusKind,
    /// The vehicle's parameter, not the item's own radius.
    pub from_param: bool,
    /// The parameter isn't read yet: its firmware default.
    pub assumed: bool,
    /// Loiter circles a plane or copter flies around; None for acceptance radii and rovers (which
    /// hold inside the circle).
    pub direction: Option<LoiterDirection>,
}

/// The vehicle's own loiter radius, in meters (negative: counter-clockwise).
pub const LOITER_RADIUS_PARAMS: [&str; 2] = ["WP_LOITER_RAD", "LOIT_RADIUS"];

pub fn mission_radii(rows: &[Item], family: u8, param: Lookup) -> Vec<RadiusCircle> {
    let mut out = Vec::new();
    for (index, row) in rows.iter().enumerate().filter(|(_, r)| has_position(&r.item)) {
        let it = &row.item;
        for kind in [RadiusKind::Loiter, RadiusKind::Accept] {
            let field = kind.field();
            let Some(value) = get_field(it, field, family) else { continue };
            let flown = param_radius(it.command, field, family, value, param);
            let guess = if flown.is_none() {
                param_radius(it.command, field, family, value, &assumed_param)
            } else {
                None
            };
            let from_param = flown.or(guess);
            if from_param.is_none() && radius_ignored(it.command, field, family) {
                continue; // parameter not known
            }
            let signed = from_param.unwrap_or(value);
            if signed == 0.0 || !signed.is_finite() {
                continue;
            }
            let way = if signed < 0.0 { LoiterDirection::Ccw } else { LoiterDirection::Cw };
            out.push(RadiusCircle {
                index,
                at: (it.x, it.y),
                radius: if from_param.is_none() && family == PLANE && it.command == mav_cmd::NAV_LOITER_TURNS {
                    loiter_radius_flown(signed.abs())
                } else {
                    signed.abs()
                },
                kind,
                from_param: from_param.is_some(),
                assumed: guess.is_some(),
                direction: (kind == RadiusKind::Loiter && family != ROVER).then_some(way),
            });
        }
    }
    out
}

/// The point `radius` meters from the center, its longitude continuous with the center's.
fn on_circle(center: LatLon, radius: f64, bearing: f64) -> LatLon {
    let p = destination(center, bearing, radius);
    (p.0, unwrap_lon(center.1, p.1))
}

/// Segments that look round on a map.
pub const RING_SEGMENTS: usize = 72;

/// A closed ring around the center from north, in the order it is flown (the maps put direction
/// chevrons along it).
pub fn circle_ring(center: LatLon, radius: f64, direction: LoiterDirection, segments: usize) -> Vec<LatLon> {
    let turn = if direction == LoiterDirection::Ccw { -360.0 } else { 360.0 };
    let n = segments.max(3);
    (0..=n).map(|i| on_circle(center, radius, (i % n) as f64 / n as f64 * turn)).collect()
}

/// The next waypoint after row `index`, as the autopilot looks ahead for it: past rows with no
/// position, and along a DO_JUMP that still has repeats to its target.
pub fn next_waypoint(rows: &[Item], index: usize, family: u8) -> Option<&Item> {
    let mut seen = HashSet::new();
    let mut i = index + 1;
    while let Some(row) = rows.get(i).filter(|_| seen.insert(i)) {
        if has_position(&row.item) {
            return Some(row);
        }
        i += 1;
        if row.item.command != DO_JUMP || get_field(&row.item, "repeat", family) == Some(0.0) {
            continue;
        }
        // A DO_JUMP counts the first row as 1: home is 0.
        let to = get_field(&row.item, "jumpTo", family).unwrap_or(0.0) - 1.0;
        if to.fract() == 0.0 && (0.0..rows.len() as f64).contains(&to) {
            i = to as usize;
        }
    }
    None
}

/// A waypoint this little of the radius inside a circle is on it: surveys put theirs there with a
/// degree 0.1% longer than `distance_m`'s.
const ON_CIRCLE: f64 = 0.01;

/// Where a loiter that exits on its tangent leaves its circle toward `next`: where its heading
/// points there; at `next` itself when that is on the circle. None when it is inside.
pub fn tangent_exit(c: &RadiusCircle, next: LatLon, path: LegPath) -> Option<LatLon> {
    let d = path.length(c.at, next);
    if d.is_nan() || d <= c.radius * (1.0 - ON_CIRCLE) {
        return None;
    }
    // The angle at the center between the next waypoint and the tangent point: a clockwise circle
    // leaves on the side counter-clockwise of the line to the waypoint.
    let side = (c.radius / d).min(1.0).acos().to_degrees();
    let side = if c.direction == Some(LoiterDirection::Cw) { -side } else { side };
    Some(on_circle(c.at, c.radius, path.bearing(c.at, next) + side))
}

#[cfg(test)]
mod tests {
    use mcs_mission::MissionItem;

    use super::super::geo::{bearing_deg, distance_m};
    use super::*;

    const AT: LatLon = (41.86, -87.6);

    fn row(command: u16, lat: f64, radius: f64, exit: f64) -> Item {
        let item = MissionItem {
            command,
            frame: 3,
            param3: radius,
            param4: exit,
            ..MissionItem::home(lat, AT.1, 100.0)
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

    /// Radius, counter-clockwise, from the parameter, assumed.
    fn circle(command: u16, radius: f64, wp_loiter_rad: Option<f64>) -> (f64, bool, bool, bool) {
        let c = mission_radii(&[row(command, AT.0, radius, 0.0)], PLANE, &|n| wp_loiter_rad.filter(|_| n == "WP_LOITER_RAD"));
        assert!(c.len() == 1 && c[0].kind == RadiusKind::Loiter);
        (c[0].radius, c[0].direction == Some(LoiterDirection::Ccw), c[0].from_param, c[0].assumed)
    }

    #[test]
    fn arduplane_loiter_radius_rules() {
        // LOITER_TIME always flies WP_LOITER_RAD; only a negative radius changes its direction.
        assert_eq!(circle(mav_cmd::NAV_LOITER_TIME, 200.0, Some(80.0)), (80.0, false, true, false));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TIME, -200.0, Some(80.0)), (80.0, true, true, false));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TIME, 1.0, Some(-80.0)), (80.0, true, true, false));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TIME, -200.0, None), (60.0, true, true, true));
        // 1 m or less flies it too (60 m when that is 1 or less).
        assert_eq!(circle(mav_cmd::NAV_LOITER_TURNS, -1.0, Some(80.0)), (80.0, true, true, false));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TURNS, 0.0, Some(0.0)), (60.0, false, true, false));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TURNS, 0.0, None), (60.0, false, true, true));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TURNS, 150.0, Some(80.0)), (150.0, false, false, false));
        // An acceptance radius of 0: WP_RADIUS, or nothing when it isn't known.
        let wp = [row(mav_cmd::NAV_WAYPOINT, AT.0, 0.0, 0.0)];
        let c = mission_radii(&wp, PLANE, &|_| Some(30.0));
        assert!(c.len() == 1 && c[0].kind == RadiusKind::Accept && c[0].radius == 30.0 && c[0].direction.is_none());
        assert!(mission_radii(&wp, PLANE, &|_| None).is_empty());
    }

    #[test]
    fn rings_run_the_way_they_are_flown() {
        // Signed area over (lon, lat): positive is counter-clockwise on the map.
        let area = |r: &[LatLon]| r.windows(2).map(|w| w[0].1 * w[1].0 - w[1].1 * w[0].0).sum::<f64>();
        let ring = |way| circle_ring((-35.36, 149.16), 100.0, way, RING_SEGMENTS);
        assert!(area(&ring(LoiterDirection::Cw)) < 0.0 && area(&ring(LoiterDirection::Ccw)) > 0.0);
        let r = circle_ring((10.0, 179.9999), 50.0, LoiterDirection::Ccw, 16);
        assert!(r.len() == 17 && r[0] == r[16]);
        assert!(r.iter().all(|p| (p.1 - 180.0).abs() < 0.01), "continuous across 180°");
    }

    #[test]
    fn tangents() {
        let next = (41.87, AT.1);
        let of = |radius| {
            tangent_exit(
                &mission_radii(&[row(mav_cmd::NAV_LOITER_TURNS, AT.0, radius, 1.0)], PLANE, &|_| None)[0],
                next,
                LegPath::ArduPlane,
            )
        };
        assert!(of(2000.0).is_none(), "inside the circle");
        for (radius, west) in [(100.0, true), (-100.0, false)] {
            let from = of(radius).unwrap();
            assert!((from.1 < AT.1) == west);
            assert!((distance_m(AT, from) - 100.0).abs() < 0.01);
            // At right angles to the line onward.
            let turn = (bearing_deg(from, next) - bearing_deg(AT, from)).to_radians();
            assert!(turn.cos().abs() < 1e-3);
        }
    }

    #[test]
    fn the_next_waypoint_is_along_a_jump_with_repeats() {
        let jump = |to: f64, repeat: f64| {
            let mut j = row(DO_JUMP, 0.0, 0.0, 0.0);
            (j.item.y, j.item.param1, j.item.param2) = (0.0, to, repeat);
            j
        };
        let (wp, loiter) = (
            |lat| row(mav_cmd::NAV_WAYPOINT, lat, 0.0, 0.0),
            row(mav_cmd::NAV_LOITER_TURNS, AT.0, 100.0, 0.0),
        );
        let next = |j: Item| next_waypoint(&[wp(41.8), loiter.clone(), j, wp(41.9)], 1, PLANE).map(|r| r.item.x);
        assert_eq!(next(jump(1.0, 2.0)), Some(41.8));
        assert_eq!(next(jump(1.0, 0.0)), Some(41.9));
        assert_eq!(next(jump(1.5, 1.0)), Some(41.9), "to no whole item");
        assert_eq!(next(jump(3.0, 1.0)), None, "to itself");
        assert_eq!(next_waypoint(&[loiter], 0, PLANE), None);
    }

    #[test]
    fn a_plane_keeps_whole_tens_of_meters_over_255() {
        assert_eq!(circle(mav_cmd::NAV_LOITER_TURNS, 263.0, None), (260.0, false, false, false));
        assert_eq!(circle(mav_cmd::NAV_LOITER_TURNS, 100.6, None).0, loiter_radius_flown(100.6));
    }
}
