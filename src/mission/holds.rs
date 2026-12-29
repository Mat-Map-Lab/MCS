//! Does the vehicle hold what the plan would write to it (src/mission/vehicleHolds.ts), and how its
//! home compares (homeMatch.ts)? A Read that finds the same list keeps the plan, with what the
//! vehicle never stores: surveys, locks, the selection. The maps draw such a list once.
//!
//! ArduPilot doesn't send back every value it was sent: it keeps altitudes in whole centimeters,
//! some parameters as whole numbers, and drops those a command doesn't use (AP_Mission.cpp
//! `mavlink_int_to_mission_cmd` / `mission_cmd_to_mavlink_int`, `MissionItemProtocol_Rally.cpp`;
//! ArduPilot master, December 2026). So each value must be the plan's, or exactly what ArduPilot
//! makes of the plan's; anything else is a difference.

use mcs_mission::MissionItem;
use mcs_mission::mav_cmd;
use mcs_mission::mission_commands as catalog;
use mcs_ui::tr;
use mcs_vehicle::modes::Firmware;

use super::geo::distance_m;
use crate::units::{Quantity, Units};

/// Equal as the 32-bit floats MAVLink carries. NaN: not set.
fn near(a: f64, b: f64) -> bool {
    if a.is_nan() || b.is_nan() {
        return a.is_nan() && b.is_nan();
    }
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

/// P1-P4 as ArduPilot sends them back, for the commands where that can differ from what it got.
fn stored_params(it: &MissionItem, plane: bool) -> Option<[f64; 4]> {
    let whole = f64::trunc;
    let byte = |v: f64| v.trunc().min(255.0);
    let flag = |v: f64| if v > 0.0 { 1.0 } else { 0.0 };
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    // Above 255 m the radius of LOITER_TURNS is kept in tens of meters.
    let turns_radius = |r: f64| {
        let size = r.abs();
        sign(r) * if size <= 255.0 { whole(size) } else { byte(size * 0.1) * 10.0 }
    };
    let turns = |n: f64| if n > 0.0 && n < 1.0 { whole(n * 256.0) / 256.0 } else { byte(n) };
    let (p1, p2, p3, p4) = (it.param1, it.param2, it.param3, it.param4);
    Some(match it.command {
        // WAYPOINT
        16 if plane => [0.0, byte(p2), byte(p3), 0.0],
        16 => [whole(p1), 0.0, 0.0, 0.0],
        // LOITER_UNLIM, LOITER_TURNS, LOITER_TIME (only the direction of the radius)
        17 => [0.0, 0.0, whole(p3), 0.0],
        18 => [turns(p1), 0.0, turns_radius(p3), flag(p4)],
        19 => [whole(p1), 0.0, sign(p3), flag(p4)],
        // LAND
        21 => [whole(p1), 0.0, 0.0, sign(p4)],
        // TAKEOFF, CONTINUE_AND_CHANGE_ALT, SPLINE_WAYPOINT, VTOL_LAND
        22 | 30 | 82 | 85 => [whole(p1), 0.0, 0.0, 0.0],
        // LOITER_TO_ALT
        31 => [0.0, whole(p2), 0.0, flag(p4)],
        // RETURN_TO_LAUNCH, VTOL_TAKEOFF, DO_LAND_START
        20 | 84 | 189 => [0.0; 4],
        // DO_SET_CAM_TRIGG_DIST
        206 => [p1, 0.0, whole(p3), whole(p4)],
        _ => return None,
    })
}

/// Cut (not rounded) to centimeters, in 32-bit floats; a rally point's to meters.
fn stored_alt(it: &MissionItem) -> f64 {
    if it.command == mav_cmd::NAV_RALLY_POINT {
        it.z.trunc()
    } else {
        f64::from(it.z as f32 * 100.0).trunc() / 100.0
    }
}

fn is_ardupilot(fw: Firmware) -> bool {
    matches!(fw, Firmware::ArduPlane | Firmware::ArduCopter | Firmware::ArduRover | Firmware::ArduSub)
}

fn same_item(plan: &MissionItem, read: &MissionItem, fw: Firmware) -> bool {
    if plan.command != read.command {
        return false;
    }
    let (location, alt) = catalog::command(plan.command).map_or((false, true), |c| (c.has_location, c.has_alt));
    let ardupilot = is_ardupilot(fw);
    // The frame says what the altitude is above: without one the vehicle sends any frame.
    if alt && plan.frame != read.frame {
        return false;
    }
    // ArduPilot has no autocontinue: a mission item comes back with it on, a fence or rally point off.
    if !ardupilot && plan.autocontinue != read.autocontinue {
        return false;
    }
    // Positions travel as whole 1e-7 degrees (1 cm): one apart is rounding.
    let same_place = |a: f64, b: f64| (a - b).abs() <= 1.5e-7;
    if !same_place(plan.x, read.x) || !same_place(plan.y, read.y) {
        return false;
    }
    // A fence point has a position and no altitude: the vehicle doesn't keep it.
    let known = catalog::command(plan.command).is_some();
    let cut = ardupilot && known && alt;
    if !(location && !alt) && !near(plan.z, read.z) && !(cut && near(stored_alt(plan), read.z)) {
        return false;
    }
    let sent = [plan.param1, plan.param2, plan.param3, plan.param4];
    let stored = ardupilot.then(|| stored_params(plan, fw == Firmware::ArduPlane)).flatten();
    let got = [read.param1, read.param2, read.param3, read.param4];
    let as_stored = |i: usize, got: f64| stored.and_then(|s| s.get(i).copied()).is_some_and(|s| near(s, got));
    sent.into_iter()
        .zip(got)
        .enumerate()
        .all(|(i, (sent, got))| near(sent, got) || as_stored(i, got))
}

/// `read`, from a vehicle with firmware `fw`, is what writing `plan` leaves on it. Home isn't
/// compared: ArduPilot replaces it with its own.
pub fn holds<'a>(plan: impl ExactSizeIterator<Item = &'a MissionItem>, read: impl ExactSizeIterator<Item = &'a MissionItem>, fw: Firmware) -> bool {
    plan.len() == read.len() && plan.zip(read).all(|(a, b)| same_item(a, b, fw))
}

/// Latitude, longitude, m MSL.
pub type Home = (f64, f64, f64);

/// How the vehicle's home compares with the plan's: relative altitudes are measured from it.
#[derive(Clone, PartialEq, Debug)]
pub enum HomeMatch {
    Same,
    /// The vehicle has none yet.
    NoVehicle,
    /// The plan has none; it takes the vehicle's.
    NoPlan,
    /// How far apart, and how much higher or lower the vehicle's is.
    Off {
        distance: String,
        height: String,
        higher: bool,
    },
}

/// The vehicle's home beside the plan's, for the maps.
#[derive(Clone, PartialEq, Debug)]
pub struct Homes {
    pub differ: HomeMatch,
    /// The vehicle has none: its mission is drawn above the plan's.
    pub of_plan: bool,
}

impl Default for Homes {
    fn default() -> Self {
        Self {
            differ: HomeMatch::NoPlan,
            of_plan: false,
        }
    }
}

impl Homes {
    /// What the maps say of them; true: a warning.
    pub fn note(&self) -> Option<(String, bool)> {
        Some(match &self.differ {
            _ if self.of_plan => (tr!("No vehicle home yet: heights from the mission's home").into(), true),
            HomeMatch::NoPlan => return None,
            HomeMatch::Same => (tr!("Home matches").into(), false),
            HomeMatch::NoVehicle => (tr!("No vehicle home yet").into(), true),
            HomeMatch::Off { distance, height, higher } => {
                let text = if *higher {
                    tr!("Vehicle home {distance} away, {height} higher", distance, height)
                } else {
                    tr!("Vehicle home {distance} away, {height} lower", distance, height)
                };
                (text, true)
            }
        })
    }
}

pub fn no_home(h: Option<Home>) -> bool {
    h.is_none_or(|h| h.0 == 0.0 && h.1 == 0.0)
}

pub fn match_home(plan: Option<Home>, vehicle: Option<Home>, u: &Units) -> HomeMatch {
    /// GPS wanders by a few meters, more in height.
    const NEAR_M: f64 = 10.0;
    const NEAR_ALT_M: f64 = 5.0;
    let Some(v) = vehicle.filter(|_| !no_home(vehicle)) else {
        return HomeMatch::NoVehicle;
    };
    let Some(p) = plan.filter(|_| !no_home(plan)) else { return HomeMatch::NoPlan };
    let away = distance_m((p.0, p.1), (v.0, v.1));
    let up = v.2 - p.2;
    if away <= NEAR_M && up.abs() <= NEAR_ALT_M {
        return HomeMatch::Same;
    }
    HomeMatch::Off {
        distance: u.format(Quantity::Dist, away, 0),
        height: u.format(Quantity::Alt, up.abs(), 0),
        higher: up >= 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Firmware::{ArduCopter, ArduPlane, Px4};

    fn item(command: u16) -> MissionItem {
        MissionItem {
            command,
            frame: 3,
            ..MissionItem::home(0.0, 0.0, 0.0)
        }
    }

    fn at(command: u16) -> MissionItem {
        MissionItem {
            command,
            frame: 3,
            ..MissionItem::home(41.878_113_6, -87.629_798_2, 100.0)
        }
    }

    fn same(plan: &MissionItem, fw: Firmware, change: impl Fn(&mut MissionItem)) -> bool {
        let mut read = plan.clone();
        change(&mut read);
        holds([plan].into_iter(), [&read].into_iter(), fw)
    }

    #[test]
    fn finds_any_real_difference() {
        let wp = MissionItem { param2: 30.0, ..at(16) };
        assert!(same(&wp, ArduPlane, |_| {}));
        assert!(!same(&wp, ArduPlane, |r| r.x += 1e-6));
        assert!(!same(&wp, ArduPlane, |r| r.y -= 1e-6));
        assert!(!same(&wp, ArduPlane, |r| r.z = 100.01));
        assert!(!same(&wp, ArduPlane, |r| r.frame = 0));
        assert!(!same(&wp, ArduPlane, |r| r.param2 = 0.0));
        assert!(!same(&wp, ArduPlane, |r| r.param2 = 31.0));
        assert!(!same(&wp, ArduPlane, |r| r.param3 = 5.0));
        assert!(!same(&wp, ArduPlane, |r| r.command = 17));
        assert!(!holds([&wp].into_iter(), [&wp, &wp].into_iter(), ArduPlane));
        let speed = MissionItem { param2: 20.0, ..item(178) };
        assert!(!same(&speed, ArduPlane, |r| r.param2 = 0.0));
    }

    #[test]
    fn takes_what_floats_and_centimeters_make_of_a_value() {
        let wp = MissionItem { z: 30.48768, ..at(16) };
        assert!(same(&wp, ArduPlane, |r| (r.x, r.z) = (r.x + 1e-9, f64::from(30.48f32))));
        assert!(!same(&wp, ArduPlane, |r| r.z = f64::from(30.49f32)));
        assert!(!same(&wp, Px4, |r| r.z = f64::from(30.48f32)));
        let cam = MissionItem { param1: 12.3, ..item(206) };
        assert!(same(&cam, ArduPlane, |r| r.param1 = f64::from(12.3f32)));
        let rally = MissionItem { z: 80.7, ..at(5100) };
        assert!(same(&rally, ArduPlane, |r| (r.z, r.autocontinue) = (80.0, false)));
    }

    #[test]
    fn takes_what_ardupilot_sends_back() {
        let speed = MissionItem { param2: 20.0, ..item(178) };
        assert!(same(&speed, ArduPlane, |r| r.frame = 0), "no altitude: any frame");
        assert!(same(&at(21), ArduPlane, |r| r.param4 = 1.0));
        let time = MissionItem {
            param1: 30.0,
            param3: -60.0,
            ..at(19)
        };
        assert!(same(&time, ArduPlane, |r| r.param3 = -1.0));
        assert!(!same(&time, ArduPlane, |r| r.param3 = 1.0), "the other way round");
        let turns = MissionItem {
            param1: 0.5,
            param3: 305.0,
            ..at(18)
        };
        assert!(same(&turns, ArduPlane, |r| r.param3 = 300.0));
        let delay = MissionItem { param1: 5.0, ..at(16) };
        assert!(same(&delay, ArduPlane, |r| r.param1 = 0.0), "Plane has no delay");
        assert!(!same(&delay, ArduCopter, |r| r.param1 = 0.0));
        let yaw = MissionItem { param4: 90.0, ..at(16) };
        assert!(!same(&yaw, Px4, |r| r.param4 = 0.0), "PX4 keeps the yaw");
        let unset = MissionItem { param4: f64::NAN, ..at(16) };
        assert!(same(&unset, ArduPlane, |r| r.param4 = 0.0));
        let circle = MissionItem { param1: 200.0, ..at(5003) };
        assert!(same(&circle, ArduPlane, |r| (r.frame, r.z, r.autocontinue) = (0, 0.0, false)));
    }

    #[test]
    fn compares_homes() {
        let u = crate::units::saved();
        let p = Some((41.0, -87.0, 180.0));
        assert_eq!(match_home(p, Some((41.000_05, -87.0, 183.0)), &u), HomeMatch::Same);
        assert_eq!(match_home(p, Some((0.0, 0.0, 0.0)), &u), HomeMatch::NoVehicle);
        assert_eq!(match_home(None, p, &u), HomeMatch::NoPlan);
        assert!(matches!(match_home(p, Some((41.0, -87.0, 170.0)), &u), HomeMatch::Off { higher: false, .. }));
        let note = |vehicle, of_plan| {
            let differ = match_home(p, vehicle, &u);
            Homes { differ, of_plan }.note().unwrap()
        };
        assert_eq!(note(p, false), ("Home matches".into(), false));
        assert_eq!(note(None, false), ("No vehicle home yet".into(), true));
        assert!(note(None, true).0.contains("heights from the mission's home"));
        let (text, warn) = note(Some((41.0, -87.0, 195.0)), false);
        assert!(warn && text.starts_with("Vehicle home 0 ") && text.ends_with("higher"), "{text}");
    }
}
