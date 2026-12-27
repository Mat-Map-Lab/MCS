//! VEHICLE > Radio Calibration, the logic (src/vehicle/radioCal.ts): the lowest / highest PWM seen
//! while the user moves every stick and switch, what that calibration would write (RCn_MIN / MAX /
//! TRIM) and what looks wrong with it, and the flight mode switch.

use crate::vehicle::status::Get;
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

/// ArduPilot reads up to 16 RC input channels.
pub const MAX_RC: usize = 16;
/// A channel that moved less than this (µs) wasn't touched: its parameters stay as they are.
const MIN_SPAN: u16 = 100;
/// A stick that moves less than this is probably limited on the transmitter (rates, end points
/// below 100 %).
const NARROW_SPAN: u16 = 600;

/// The stick axes, in the order of `status::rc_map`.
pub const AXES: [Msg; 4] = [
    msg!("stick axis" => "Roll"),
    msg!("stick axis" => "Pitch"),
    msg!("stick axis" => "Throttle"),
    msg!("stick axis" => "Yaw"),
];
pub const THROTTLE: usize = 2;
pub const RCMAP: [&str; 4] = ["RCMAP_ROLL", "RCMAP_PITCH", "RCMAP_THROTTLE", "RCMAP_YAW"];
/// How each stick should move its channel's PWM (ArduPilot's convention, channel not reversed).
pub const DIRECTION: [Msg; 4] = [
    msg!("Roll stick right → PWM goes up"),
    msg!("Pitch stick forward (away from you) → PWM goes DOWN"),
    msg!("Throttle up → PWM goes up"),
    msg!("Yaw stick right → PWM goes up"),
];

/// Give channel `ch` the stick axis `axis`: the two axes swap channels, so each keeps one. The
/// writes that does.
pub fn remap(map: [u8; 4], ch: u8, axis: usize) -> Vec<(String, f64)> {
    let Some((name, now)) = RCMAP.get(axis).zip(map.get(axis)).filter(|(_, now)| **now != ch) else {
        return Vec::new();
    };
    let mut writes = vec![(name.to_string(), f64::from(ch))];
    if let Some((old, _)) = RCMAP.iter().zip(map).find(|(_, c)| *c == ch) {
        writes.push((old.to_string(), f64::from(*now)));
    }
    writes
}

/// Channel `ch`'s PWM, if worth taking: receivers report 0 for a channel they don't have.
pub fn pwm_of(pwm: &[u16], ch: u8) -> Option<u16> {
    let v = pwm.get(usize::from(ch).checked_sub(1)?).copied()?;
    (800..=2200).contains(&v).then_some(v)
}

/// Lowest / highest PWM seen, by channel.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Capture([Option<(u16, u16)>; MAX_RC]);

impl Capture {
    pub fn add(&mut self, pwm: &[u16]) {
        for (ch, seen) in (1..).zip(&mut self.0) {
            if let Some(v) = pwm_of(pwm, ch) {
                let (lo, hi) = seen.unwrap_or((v, v));
                *seen = Some((lo.min(v), hi.max(v)));
            }
        }
    }

    pub fn of(&self, ch: u8) -> Option<(u16, u16)> {
        self.0.get(usize::from(ch).checked_sub(1)?).copied()?
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub ch: u8,
    pub min: u16,
    pub max: u16,
    pub trim: u16,
    /// Moved enough to be calibrated (written unless the user unticks it).
    pub moved: bool,
    pub warnings: Vec<String>,
}

/// What the calibration would write: per channel the range seen, and the trim from where the
/// channel is now (sticks centered, throttle down, switches at rest), kept inside the range.
/// `failsafe`: the throttle failsafe's PWM when it is on.
pub fn plan(seen: &Capture, now: &[u16], channels: &[u8], map: [u8; 4], failsafe: Option<f64>) -> Vec<Row> {
    let one = |ch: u8| {
        let axis = map.iter().position(|c| *c == ch);
        let name = axis.and_then(|a| AXES.get(a)).map_or("", |a| a.tr());
        let mut warnings = Vec::new();
        let Some((lo, hi)) = seen.of(ch) else {
            if axis.is_some() {
                warnings.push(tr!("{name}: no signal on channel {ch}", name, ch));
            }
            return Row {
                ch,
                min: 0,
                max: 0,
                trim: 0,
                moved: false,
                warnings,
            };
        };
        let travel = hi - lo;
        let moved = travel >= MIN_SPAN;
        let trim = pwm_of(now, ch).unwrap_or((lo + hi).div_ceil(2)).clamp(lo, hi);
        let part = |v: u16| f32::from(v) / f32::from(travel.max(1));
        if axis.is_some() && !moved {
            warnings.push(tr!("{name} (channel {ch}) didn't move", name, ch));
        } else if axis.is_some() && travel < NARROW_SPAN {
            warnings.push(tr!(
                "{name}: only {travel} µs of travel (transmitter end points or rates below 100 %?)",
                name,
                travel
            ));
        }
        if moved && axis.is_some_and(|a| a != THROTTLE) && (part(trim - lo) < 0.25 || part(hi - trim) < 0.25) {
            warnings.push(tr!("{name}: trim {trim} is far from the center (was the stick centered?)", name, trim));
        }
        if moved && axis == Some(THROTTLE) {
            if part(trim - lo) > 0.1 {
                warnings.push(tr!("Throttle trim {trim} isn't at the bottom (was the throttle down?)", trim));
            }
            if let Some(fs) = failsafe.filter(|fs| f64::from(lo) <= fs + 10.0) {
                warnings.push(tr!(
                    "Throttle low {lo} µs is not above the throttle failsafe {fsThrottle} µs + 10: the failsafe would trigger at idle",
                    lo,
                    fsThrottle = fs
                ));
            }
        }
        Row {
            ch,
            min: lo,
            max: hi,
            trim,
            moved,
            warnings,
        }
    };
    channels.iter().map(|ch| one(*ch)).collect()
}

/// What each position of the 6-position mode switch covers, and its highest PWM (ArduPilot's).
pub const SLOTS: [(&str, u16); 6] = [
    ("≤1230", 1230),
    ("1231-1360", 1360),
    ("1361-1490", 1490),
    ("1491-1620", 1620),
    ("1621-1749", 1749),
    ("≥1750", u16::MAX),
];

/// The position a PWM selects, from 0.
pub fn slot(pwm: u16) -> usize {
    SLOTS.iter().position(|s| pwm <= s.1).unwrap_or(5)
}

/// The mode switch's channel parameter and what its modes' parameters start with (FLTMODE_CH on
/// Copter and Plane, MODE_CH on Rover).
pub fn mode_params(get: Get) -> Option<(&'static str, &'static str)> {
    let all = [("FLTMODE_CH", "FLTMODE"), ("MODE_CH", "MODE")];
    all.into_iter().find(|p| get(p.0).is_some())
}

/// The throttle failsafe's PWM when it is on (Copter / Rover FS_THR_*, Plane THR_FS*).
pub fn throttle_failsafe(get: Get) -> Option<f64> {
    get("FS_THR_ENABLE").or_else(|| get("THR_FAILSAFE")).filter(|v| *v != 0.0)?;
    get("FS_THR_VALUE").or_else(|| get("THR_FS_VALUE")).filter(|v| *v > 0.0)
}

/// -1 to 1 for a stick's picture: where channel `ch` is between its MIN and MAX.
pub fn stick(pwm: &[u16], ch: u8, get: Get) -> f32 {
    let of = |what: &str| get(&format!("RC{ch}_{what}"));
    let (Some(v), Some(min), Some(max)) = (pwm_of(pwm, ch), of("MIN"), of("MAX")) else {
        return 0.0;
    };
    if max <= min {
        return 0.0;
    }
    let at = ((f64::from(v) - min) / (max - min) * 2.0 - 1.0).clamp(-1.0, 1.0) as f32;
    if of("REVERSED").is_some_and(|r| r != 0.0) { -at } else { at }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: [u8; 4] = [1, 2, 3, 4];

    fn seen(all: &[[u16; 4]]) -> Capture {
        let mut c = Capture::default();
        all.iter().for_each(|p| c.add(p));
        c
    }

    #[test]
    fn a_good_calibration_warns_of_nothing() {
        let c = seen(&[[1000, 1010, 1000, 1500], [2000, 1990, 2000, 1100], [1500, 0, 0, 1900]]);
        let rows = plan(&c, &[1502, 1500, 1002, 1499], &[1, 2, 3, 4, 5], MAP, Some(975.0));
        assert!(rows.iter().all(|r| r.warnings.is_empty()), "{rows:?}");
        assert_eq!((rows[0].min, rows[0].trim, rows[0].max), (1000, 1502, 2000));
        assert_eq!((rows[1].min, rows[1].max), (1010, 1990), "0 is no signal");
        assert!(!rows[4].moved && rows[..4].iter().all(|r| r.moved));
    }

    #[test]
    fn what_looks_wrong_is_said() {
        let c = seen(&[[1000, 1400, 960, 1500], [2000, 1700, 2000, 1510]]);
        let rows = plan(&c, &[1100, 1550, 1500, 1500], &[1, 2, 3, 4], MAP, Some(975.0));
        let all: Vec<_> = rows.iter().flat_map(|r| r.warnings.clone()).collect();
        assert_eq!(
            all,
            [
                "Roll: trim 1100 is far from the center (was the stick centered?)",
                "Pitch: only 300 µs of travel (transmitter end points or rates below 100 %?)",
                "Throttle trim 1500 isn't at the bottom (was the throttle down?)",
                "Throttle low 960 µs is not above the throttle failsafe 975 µs + 10: the failsafe would trigger at idle",
                "Yaw (channel 4) didn't move",
            ]
        );
        assert!(!rows[3].moved);
        let none = plan(&Capture::default(), &[], &[1, 9], MAP, None);
        assert_eq!((none[0].warnings.len(), none[1].warnings.len()), (1, 0));
    }

    #[test]
    fn axes_swap_channels() {
        let named = |w: Vec<(String, f64)>| w.into_iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>();
        assert_eq!(named(remap(MAP, 1, 2)), ["RCMAP_THROTTLE=1", "RCMAP_ROLL=3"]);
        assert_eq!(named(remap([1, 2, 3, 6], 4, 3)), ["RCMAP_YAW=4"]);
        assert!(remap(MAP, 3, 2).is_empty());
    }

    #[test]
    fn switch_positions_and_sticks() {
        assert_eq!([900, 1230, 1231, 1490, 1620, 1749, 1750].map(slot), [0, 0, 1, 2, 3, 4, 5]);
        let get = |n: &str| match n {
            "RC1_MIN" | "RC2_MIN" => Some(1000.0),
            "RC1_MAX" | "RC2_MAX" => Some(2000.0),
            "RC2_REVERSED" => Some(1.0),
            _ => None,
        };
        assert_eq!([1, 2, 3].map(|ch| stick(&[1750, 1750, 1750], ch, &get)), [0.5, -0.5, 0.0]);
        let fs = |on: f64| {
            throttle_failsafe(&move |n: &str| match n {
                "THR_FAILSAFE" => Some(on),
                "THR_FS_VALUE" => Some(950.0),
                _ => None,
            })
        };
        assert_eq!((fs(1.0), fs(0.0)), (Some(950.0), None));
    }
}
