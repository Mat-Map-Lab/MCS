//! A plane's loiter flown into along its circle instead of across it (src/mission/tangentEntry.ts).
//! ArduPlane flies to a loiter's center and starts circling where it meets the circle. A waypoint
//! on the circle, where the leg to it touches the circle going the loiter's way round, makes the
//! plane arrive already on the circle and heading along it.
//!
//! A loiter row with `tangent_entry` gets that waypoint (`entry_point`) as the row before it, made
//! and kept by [`normalize_entries`] after every edit: moved when the loiter, its radius or
//! direction, or what is flown before it changes; taken away with the loiter. Its table row is the
//! loiter's, and it has no marker on the maps. The point flown from is the waypoint before (or
//! home); a loiter before it that leaves on its tangent is left along the line tangent to both
//! circles, else from its center.

use std::collections::BTreeSet;

use mcs_geo::EQUATOR_M_PER_DEG as M_PER_DEG;
use mcs_mission::MissionItem;
use mcs_mission::mission_commands::PLANE;

use super::fallbacks::{loiter_radius_flown, param_radius};
use super::geo::{home_set, unwrap_lon, wrap_lon};
use crate::plan::{Item, Uid, get_field, has_position, new_waypoint, set_field};

const NAV_WAYPOINT: u16 = 16;
const LOITER_TURNS: u16 = 18;
const LOITER_TO_ALT: u16 = 31;

type Lookup<'a> = &'a dyn Fn(&str) -> Option<f64>;

/// Whether a row with this command can be flown into on a tangent: ArduPlane's loiters but
/// LOITER_TO_ALT, whose climb or descent toward it the aircraft's own parameters handle.
pub fn takes_tangent_entry(command: u16, family: u8) -> bool {
    family == PLANE && matches!(command, 17..=19)
}

/// A circle flown one way round (`hand` 1 clockwise, -1 counter-clockwise, as seen on the map);
/// radius 0: a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub lat: f64,
    pub lon: f64,
    pub radius: f64,
    pub hand: f64,
}

impl Round {
    pub fn point([lat, lon]: [f64; 2]) -> Self {
        Self::circle([lat, lon], 0.0, 1.0)
    }

    pub fn circle([lat, lon]: [f64; 2], radius: f64, hand: f64) -> Self {
        Round { lat, lon, radius, hand }
    }
}

/// Where a straight leg from `from` (left on its circle going its way round) touches circle `to`
/// going its way round: the point to put the entry waypoint on. None when there is no such leg (one
/// circle inside the other, the point inside the circle).
///
/// Flat frame at `to`'s center (x east, y north). Going along unit direction u, the point of a
/// circle the leg touches is C + hand · r · left(u) (clockwise, the center is on the right of the
/// way flown). Both touch points on one line along u: cross(u, D) = k with D = C_to - C_from and
/// k = hand_from · r_from - hand_to · r_to, so u is at D's angle less asin(k / |D|).
pub fn tangent_point(from: Round, to: Round) -> Option<[f64; 2]> {
    let kx = M_PER_DEG * to.lat.to_radians().cos();
    let d = [(to.lon - unwrap_lon(to.lon, from.lon)) * kx, (to.lat - from.lat) * M_PER_DEG];
    let len = d[0].hypot(d[1]);
    let k = from.hand * from.radius - to.hand * to.radius;
    // Touching or inside: no leg between them (a hair of slack for a point on the circle itself).
    if !(len >= 1e-6 && k.abs() < len - 1e-6) {
        return None;
    }
    let (sin, cos) = (d[1].atan2(d[0]) - (k / len).asin()).sin_cos();
    let s = to.hand * to.radius;
    Some([to.lat + s * cos / M_PER_DEG, wrap_lon(to.lon - s * sin / kx)])
}

/// The circle a plane flies a loiter item on: its WP_LOITER_RAD (`param`) for a radius of 0 or ±1
/// and every LOITER_TIME.
fn round_of(it: &MissionItem, family: u8, param: Lookup) -> Round {
    let value = get_field(it, "radius", family).unwrap_or(0.0);
    let own = if it.command == LOITER_TURNS && family == PLANE {
        loiter_radius_flown(value.abs()).copysign(value)
    } else {
        value
    };
    let r = param_radius(it.command, "radius", family, value, param).unwrap_or(own);
    Round::circle([it.x, it.y], r.abs(), if r < 0.0 { -1.0 } else { 1.0 })
}

/// Where the leg to the end of `out` starts from: the waypoint before it (a loiter's circle, when
/// it leaves on its tangent), or home.
fn flown_from(home: Option<&MissionItem>, out: &[Item], family: u8, param: Lookup) -> Option<Round> {
    if let Some(r) = out.iter().rev().find(|r| has_position(&r.item)) {
        let it = &r.item;
        let tangent = matches!(it.command, 17..=19 | LOITER_TO_ALT) && get_field(it, "exitTangent", family) == Some(1.0);
        return Some(if tangent { round_of(it, family, param) } else { Round::point([it.x, it.y]) });
    }
    home_set(home).map(|h| Round::point([h.x, h.y]))
}

/// The entry waypoint for a loiter `radius` m across (either sign): reached half the radius before
/// the circle, so the loiter starts its turn with the plane still nearly along it instead of past
/// the point. The waypoint is reached "when Plane comes within the acceptance distance of its
/// target, or when it crosses the finish line through that target, whichever happens first";
/// acceptance radius "in whole meters, 0 to 255", pass radius 0 so it decides
/// (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html).
pub fn entry_waypoint(mut base: MissionItem, radius: f64, family: u8) -> MissionItem {
    set_field(&mut base, "acceptRadius", (radius.abs() / 2.0).round().clamp(1.0, 255.0), family);
    set_field(&mut base, "passRadius", 0.0, family);
    base
}

/// The mission's rows with each tangent-entry loiter's waypoint right before it, where it is now
/// (its uid kept while it stays before its loiter), and no other entry waypoint. A loiter with
/// nothing to enter from on a tangent (home or the waypoint before inside its circle) has none
/// until there is. A row that is no longer a loiter loses the mark; for a vehicle that flies none,
/// it keeps the mark but has no waypoint, so a plane's plan is whole again once a plane is back.
pub fn normalize_entries(home: Option<&MissionItem>, rows: Vec<Item>, family: u8, param: Lookup, new_uid: &mut dyn FnMut() -> Uid) -> Vec<Item> {
    if !rows.iter().any(|r| r.tangent_entry || r.entry_point) {
        return rows;
    }
    let mut out: Vec<Item> = Vec::with_capacity(rows.len() + 1);
    let mut before: Option<Item> = None;
    for mut row in rows {
        if row.entry_point {
            before = Some(row);
            continue;
        }
        let before = before.take();
        row.tangent_entry &= takes_tangent_entry(row.item.command, PLANE);
        if row.tangent_entry && takes_tangent_entry(row.item.command, family) && has_position(&row.item) {
            let round = round_of(&row.item, family, param);
            if let Some([lat, lon]) = flown_from(home, &out, family, param).and_then(|from| tangent_point(from, round)) {
                // At the loiter's altitude and frame: how the plane climbs or descends toward it on
                // the leg in is left to its own parameters, as for any waypoint.
                let base = MissionItem {
                    command: NAV_WAYPOINT,
                    z: row.item.z,
                    frame: row.item.frame,
                    ..new_waypoint(lat, lon, family)
                };
                let made = entry_waypoint(base, round.radius, family);
                let uid = before.map_or_else(&mut *new_uid, |b| b.uid);
                out.push(Item {
                    entry_point: true,
                    ..Item::plain(uid, made)
                });
            }
        }
        out.push(row);
    }
    out
}

/// `uids` with each tangent-entry loiter's waypoint added to it, and the loiter to its waypoint:
/// selected, moved and deleted as one row.
pub fn with_entries(rows: &[Item], uids: &BTreeSet<Uid>) -> BTreeSet<Uid> {
    let mut out = uids.clone();
    for [entry, loiter] in rows.array_windows() {
        if entry.entry_point && loiter.tangent_entry && (uids.contains(&entry.uid) || uids.contains(&loiter.uid)) {
            out.extend([entry.uid, loiter.uid]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Meigs Field.
    const LAT0: f64 = 41.8586;
    const LON0: f64 = -87.6075;
    fn kx() -> f64 {
        M_PER_DEG * LAT0.to_radians().cos()
    }
    fn round(e: f64, n: f64, radius: f64, hand: f64) -> Round {
        Round::circle([LAT0 + n / M_PER_DEG, LON0 + e / kx()], radius, hand)
    }
    fn en(p: [f64; 2]) -> [f64; 2] {
        [(p[1] - LON0) * kx(), (p[0] - LAT0) * M_PER_DEG]
    }

    #[test]
    fn between_two_circles_the_leg_is_on_their_outer_tangent() {
        // Leaving a clockwise circle in the east toward one in the west: entered at its south point.
        let p = en(tangent_point(round(1000., 0., 110., 1.), round(0., 0., 110., 1.)).unwrap());
        assert!(p[0].abs() < 0.5 && (p[1] + 110.0).abs() < 0.5, "{p:?}");
    }

    #[test]
    fn from_a_point_it_arrives_the_circles_way_round() {
        for hand in [1.0, -1.0] {
            let [x, y] = en(tangent_point(round(800., 300., 0., 1.), round(0., 0., 150., hand)).unwrap());
            assert!((x.hypot(y) - 150.0).abs() < 0.5);
            // Square to the radius there, the center on the right of the way flown when clockwise.
            assert!(((x - 800.0) * x + (y - 300.0) * y).abs() < 1.0);
            assert_eq!(((x - 800.0) * -y - (y - 300.0) * -x).signum(), -hand);
        }
        assert_eq!(tangent_point(round(50., 0., 0., 1.), round(0., 0., 150., 1.)), None);
    }
}
