//! VEHICLE > Failsafes, the logic (src/vehicle/failsafeFlow.ts): which failsafe parameters this
//! vehicle has (each firmware names them its own way, so it goes by the parameters, not the
//! vehicle type), what trips each failsafe and what the vehicle then does, and how close it is.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use mcs_vehicle::calibration::Battery;
use mcs_vehicle::vehicle::VehicleState;

use super::battery::{Monitor, mah, monitors, reading};
use super::status::{Get, Status, rc_map};
use mcs_pages::params::number;
use mcs_pages::setup_screen::Level;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Radio,
    Gcs,
    Ekf,
    Battery,
    Fence,
    Other,
}

pub struct Group {
    pub part: Part,
    pub title: Msg,
    pub about: Msg,
    /// Name, label; every one MCS knows, a vehicle has only some.
    pub fields: &'static [(&'static str, Msg)],
}

/// In the page's order; the battery's are per monitor, and come after the EKF.
pub const GROUPS: [Group; 5] = [
    Group {
        part: Part::Radio,
        title: msg!("Radio (RC)"),
        about: msg!("The receiver loses the transmitter, or the throttle channel drops below the failsafe value the receiver is set to send."),
        fields: &[
            ("THR_FAILSAFE", msg!("Throttle failsafe")),
            ("FS_THR_ENABLE", msg!("Throttle failsafe")),
            ("THR_FS_VALUE", msg!("Throttle below")),
            ("FS_THR_VALUE", msg!("Throttle below")),
            ("RC_FS_TIMEOUT", msg!("No RC for")),
            ("FS_SHORT_ACTN", msg!("Short action")),
            ("FS_SHORT_TIMEOUT", msg!("Short after")),
            ("FS_LONG_ACTN", msg!("Long action")),
            ("FS_LONG_TIMEOUT", msg!("Long after")),
            ("FS_ACTION", msg!("failsafe field: the action taken" => "Action")),
            ("FS_TIMEOUT", msg!("failsafe field: delay before acting" => "After")),
            ("FS_PILOT_INPUT", msg!("Pilot input lost")),
            ("FS_PILOT_TIMEOUT", msg!("failsafe field: delay before acting" => "After")),
        ],
    },
    Group {
        part: Part::Gcs,
        title: msg!("Ground station (GCS)"),
        about: msg!("The autopilot stops hearing a ground station's heartbeat (only once it has heard one)."),
        fields: &[
            ("FS_GCS_ENABLE", msg!("GCS failsafe")),
            ("FS_GCS_ENABL", msg!("GCS failsafe")),
            ("FS_GCS_TIMEOUT", msg!("No GCS for")),
            // Which GCS the vehicle counts: with another id the failsafe can be tried on the bench.
            ("MAV_GCS_SYSID", msg!("Vehicle's GCS id")),
            ("SYSID_MYGCS", msg!("Vehicle's GCS id")),
            ("SYSID_ENFORCE", msg!("Only this GCS")),
            ("MAV_OPTIONS", msg!("MAVLink options")),
        ],
    },
    Group {
        part: Part::Ekf,
        title: msg!("EKF (position estimate)"),
        about: msg!("The position estimate becomes untrustworthy: its variances stay above the threshold."),
        fields: &[
            ("FS_EKF_ACTION", msg!("failsafe field: the action taken" => "Action")),
            ("FS_EKF_THRESH", msg!("Variance above")),
            ("FS_DR_ENABLE", msg!("Dead reckoning action")),
            ("FS_DR_TIMEOUT", msg!("Dead reckon for")),
        ],
    },
    Group {
        part: Part::Fence,
        title: msg!("Geofence"),
        about: msg!("The vehicle crosses the fence: altitude, circle around home, or the polygons uploaded on MISSION › Fence."),
        fields: &[
            ("FENCE_ENABLE", msg!("failsafe field: fence on/off" => "Fence")),
            ("FENCE_AUTOENABLE", msg!("geofence field" => "Auto enable")),
            ("FENCE_TYPE", msg!("geofence field: which fence types" => "Fences")),
            ("FENCE_ACTION", msg!("Action on breach")),
            ("FENCE_ALT_MAX", msg!("Max altitude")),
            ("FENCE_MAXALT", msg!("Max altitude")),
            ("FENCE_ALT_MIN", msg!("Min altitude")),
            ("FENCE_MINALT", msg!("Min altitude")),
            ("FENCE_RADIUS", msg!("Circle radius")),
            ("FENCE_MARGIN", msg!("geofence margin" => "Margin")),
            ("FENCE_RET_ALT", msg!("Return altitude")),
            ("FENCE_RETALT", msg!("Return altitude")),
            ("FENCE_RET_RALLY", msg!("Return to")),
            ("FENCE_OPTIONS", msg!("failsafe field: option bits" => "Options")),
        ],
    },
    Group {
        part: Part::Other,
        title: msg!("Other failsafes"),
        about: msg!("Crash and vibration checks, failsafe options, and (Sub) leaks, pressure and temperature."),
        fields: &[
            ("FS_OPTIONS", msg!("failsafe field: option bits" => "Options")),
            ("FS_CRASH_CHECK", msg!("Crash check")),
            ("FS_VIBE_ENABLE", msg!("Vibration failsafe")),
            ("FS_LEAK_ENABLE", msg!("failsafe field: Sub leak detector" => "Leak")),
            ("FS_PRESS_ENABLE", msg!("Internal pressure")),
            ("FS_PRESS_MAX", msg!("Pressure above")),
            ("FS_TEMP_ENABLE", msg!("Internal temperature")),
            ("FS_TEMP_MAX", msg!("Temperature above")),
            ("FS_TERRAIN_ENAB", msg!("Terrain data lost")),
        ],
    },
];

/// Shown as a check box per bit.
pub fn is_bits(name: &str) -> bool {
    ["MAV_OPTIONS", "FENCE_TYPE", "FENCE_OPTIONS", "FS_OPTIONS"].contains(&name)
}

pub struct Stage {
    /// "after 1.5 s", "below 14 V".
    pub when: String,
    pub action: String,
    /// Seconds since the link was lost (`Lane::timed`).
    pub at: f64,
}

/// One failsafe: what trips it, then what the vehicle does.
pub struct Lane {
    pub part: Part,
    /// The battery monitor's prefix.
    pub key: String,
    pub title: String,
    pub trigger: String,
    pub on: bool,
    /// In order; none when off.
    pub stages: Vec<Stage>,
    /// The stages count from the loss of a link: they can be rehearsed.
    pub timed: bool,
    pub note: Option<String>,
    /// Sub: the sticks come from the GCS, there is no receiver.
    pub pilot: bool,
}

/// A value's documented name.
pub type Label<'a> = &'a dyn Fn(&str, f64) -> String;

fn num(v: f64) -> String {
    number(v, false)
}

fn after(s: f64, action: String) -> Stage {
    Stage {
        when: tr!("after {seconds} s", seconds = num((s * 10.0).round() / 10.0)),
        action,
        at: s,
    }
}

fn lane(part: Part, title: impl Into<String>, trigger: impl Into<String>, on: bool, stages: Vec<Stage>) -> Lane {
    Lane {
        part,
        key: String::new(),
        title: title.into(),
        trigger: trigger.into(),
        on,
        stages: if on { stages } else { Vec::new() },
        timed: matches!(part, Part::Radio | Part::Gcs),
        note: None,
        pilot: false,
    }
}

// What each firmware does, from ArduPilot's failsafe docs and source (failsafeFlow.ts has the
// references):
// - Copter: RC lost for RC_FS_TIMEOUT, then FS_THR_ENABLE's action; no GCS for FS_GCS_TIMEOUT,
//   then FS_GCS_ENABLE's.
// - Plane: RC lost for RC_FS_TIMEOUT and 0.5 s more (or FS_SHORT_TIMEOUT), then FS_SHORT_ACTN;
//   FS_LONG_ACTN after FS_LONG_TIMEOUT. The GCS failsafe has only the long stage.
// - Rover: FS_ACTION for both, once the loss (seen after 0.5 s for RC, FS_GCS_TIMEOUT for the GCS)
//   has lasted FS_TIMEOUT.

/// Plane's long stage.
fn long(get: Get, label: Label) -> Vec<Stage> {
    let at = get("FS_LONG_TIMEOUT").unwrap_or(5.0);
    get("FS_LONG_ACTN").map(|a| after(at, label("FS_LONG_ACTN", a))).into_iter().collect()
}

/// The throttle's failsafe value, and whether it trips above it: Plane turns the test around with
/// a reversed throttle channel, the others don't.
fn throttle(get: Get) -> Option<(f64, bool)> {
    let plane = get("THR_FS_VALUE");
    let value = plane.or_else(|| get("FS_THR_VALUE")).filter(|v| *v != 0.0)?;
    let reversed = || get(&format!("RC{}_REVERSED", rc_map(get)[2])) == Some(1.0);
    Some((value, plane.is_some() && reversed()))
}

fn radio(get: Get, label: Label) -> Option<Lane> {
    let plane = get("FS_SHORT_ACTN").is_some();
    let name = if plane { "THR_FAILSAFE" } else { "FS_THR_ENABLE" };
    let Some(enabled) = get(name) else {
        // Sub: a joystick over MAVLink, no receiver.
        let pilot = get("FS_PILOT_INPUT")?;
        let at = get("FS_PILOT_TIMEOUT").unwrap_or(3.0);
        let stages = vec![after(at, label("FS_PILOT_INPUT", pilot))];
        let mut l = lane(
            Part::Radio,
            tr!("Pilot input lost"),
            tr!("No joystick input from the GCS"),
            pilot != 0.0,
            stages,
        );
        l.pilot = true;
        return Some(l);
    };
    let trigger = match throttle(get) {
        None => tr!("No RC").into(),
        Some((v, true)) => tr!("No RC, or throttle above {value} µs (reversed)", value = num(v)),
        Some((v, false)) => tr!("No RC, or throttle below {value} µs", value = num(v)),
    };
    let timeout = get("RC_FS_TIMEOUT").unwrap_or(1.0);
    let mut note = None;
    let stages = if plane && enabled == 2.0 {
        note = Some(tr!("Detected and reported only: no failsafe action."));
        vec![Stage {
            when: tr!("failsafe stage start" => "at once").into(),
            action: label(name, enabled),
            at: 0.0,
        }]
    } else if plane {
        note = Some(tr!("Plane: short, then long (the GCS failsafe uses only the long stage)."));
        let at = get("FS_SHORT_TIMEOUT").unwrap_or(timeout + 0.5);
        let short = get("FS_SHORT_ACTN").map(|a| after(at, label("FS_SHORT_ACTN", a)));
        short.into_iter().chain(long(get, label)).collect()
    } else if let Some(rover) = get("FS_ACTION") {
        vec![after(0.5 + get("FS_TIMEOUT").unwrap_or(1.0), label("FS_ACTION", rover))]
    } else {
        vec![after(timeout, label(name, enabled))]
    };
    let mut l = lane(Part::Radio, tr!("Radio lost"), trigger, enabled != 0.0, stages);
    l.note = note.filter(|_| l.on).map(Into::into);
    Some(l)
}

fn gcs(get: Get, label: Label) -> Option<Lane> {
    let (name, enabled) = ["FS_GCS_ENABLE", "FS_GCS_ENABL"].iter().find_map(|n| Some((*n, get(n)?)))?;
    let timeout = get("FS_GCS_TIMEOUT").unwrap_or(5.0);
    let mut note = None;
    let stages = if get("FS_LONG_ACTN").is_some() {
        note = Some(tr!("Plane: the long stage only ({action}).", action = label(name, enabled)));
        long(get, label)
    } else if let Some(rover) = get("FS_ACTION") {
        note = (enabled == 2.0).then(|| label(name, enabled));
        vec![after(timeout + get("FS_TIMEOUT").unwrap_or(1.0), label("FS_ACTION", rover))]
    } else {
        vec![after(timeout, label(name, enabled))]
    };
    let mut l = lane(Part::Gcs, tr!("GCS lost"), tr!("No GCS heartbeat"), enabled != 0.0, stages);
    l.note = note.filter(|_| l.on);
    Some(l)
}

fn ekf(get: Get, label: Label) -> Option<Lane> {
    let action = get("FS_EKF_ACTION")?;
    let threshold = get("FS_EKF_THRESH").unwrap_or(0.8);
    let trigger = tr!(
        "Compass and velocity variances, or position and one of them, at {threshold} or more (velocity alone at {velocityAlone} without optical flow)",
        threshold = num(threshold),
        velocityAlone = num(2.0 * threshold)
    );
    let stage = Stage {
        when: tr!("for 1 s").into(),
        action: label("FS_EKF_ACTION", action),
        at: 0.0,
    };
    // A threshold of 0 turns it off; action 0 still reports.
    Some(lane(Part::Ekf, tr!("EKF bad"), trigger, threshold > 0.0, vec![stage]))
}

fn batteries(get: Get, label: Label) -> Vec<Lane> {
    let one = |m: Monitor| {
        let p = &m.prefix;
        let stage = |level: &str, word: &str| {
            let of = |what: &str| get(&format!("{p}_{level}_{what}")).filter(|v| *v > 0.0);
            let limit = match (of("VOLT"), of("MAH")) {
                (Some(v), Some(m)) => tr!("below {volts} V or {charge} mAh left", volts = num(v), charge = num(m)),
                (Some(v), None) => tr!("below {volts} V", volts = num(v)),
                (None, Some(m)) => tr!("{charge} mAh left", charge = num(m)),
                (None, None) => return None,
            };
            let name = format!("{p}_FS_{level}_ACT");
            let action = get(&name).filter(|a| *a != 0.0);
            Some(Stage {
                when: format!("{word}: {limit}"),
                action: action.map_or(tr!("Warn only").into(), |a| label(&name, a)),
                at: 0.0,
            })
        };
        let stages: Vec<_> = [
            stage("LOW", tr!("battery failsafe level" => "Low")),
            stage("CRT", tr!("battery failsafe level" => "Critical")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let title = tr!("Battery {n}", n = m.index + 1);
        let mut l = lane(Part::Battery, title, tr!("Pack voltage or capacity runs low"), !stages.is_empty(), stages);
        l.key = m.prefix;
        l
    };
    monitors(get).into_iter().filter(|m| m.kind != 0.0).map(one).collect()
}

fn fence(get: Get, label: Label) -> Option<Lane> {
    let (enabled, action) = (get("FENCE_ENABLE"), get("FENCE_ACTION"));
    if enabled.is_none() && action.is_none() {
        return None;
    }
    let enabled = enabled.unwrap_or(0.0) != 0.0;
    let auto = get("FENCE_AUTOENABLE").unwrap_or(0.0);
    let set = enabled || auto > 0.0;
    let none = get("FENCE_TYPE") == Some(0.0);
    let stage = Stage {
        when: tr!("fence failsafe stage start" => "on breach").into(),
        action: action.map_or("?".into(), |a| label("FENCE_ACTION", a)),
        at: 0.0,
    };
    let mut l = lane(Part::Fence, tr!("Fence breach"), tr!("Outside the fence"), set && !none, vec![stage]);
    if set && none {
        l.note = Some(tr!("Enabled, but no fence type is ticked.").into());
    } else if set && !enabled {
        l.note = Some(tr!("Turns on by itself ({autoLabel}).", autoLabel = label("FENCE_AUTOENABLE", auto)));
    }
    Some(l)
}

/// Every failsafe this vehicle has.
pub fn lanes(get: Get, label: Label) -> Vec<Lane> {
    let first = [radio(get, label), gcs(get, label), ekf(get, label)].into_iter().flatten();
    first.chain(batteries(get, label)).chain(fence(get, label)).collect()
}

impl Lane {
    /// The stage it is in this long after the link was lost.
    pub fn stage_at(&self, t: f64) -> Option<usize> {
        self.stages.iter().rposition(|s| t >= s.at)
    }
}

/// How far the rehearsal's time goes: past the last stage.
pub fn span(lanes: &[Lane]) -> f64 {
    let stages = lanes.iter().filter(|l| l.timed).flat_map(|l| &l.stages);
    stages.map(|s| s.at * 1.25 + 2.0).fold(10.0, f64::max)
}

/// How the vehicle stands against a lane's trigger.
pub struct Live {
    pub text: String,
    /// None: it doesn't report what that would take.
    pub tripped: Option<bool>,
}

fn live(text: impl Into<String>, tripped: Option<bool>) -> Live {
    Live { text: text.into(), tripped }
}

/// `gcs`: the id MCS sends with, and what the vehicle last said of its GCS failsafe.
pub fn check(lane: &Lane, get: Get, v: Option<&VehicleState>, gcs: (u8, Option<&(bool, String)>)) -> Live {
    let Some(v) = v.filter(|v| v.connected) else {
        return live(tr!("Not connected"), None);
    };
    match lane.part {
        Part::Radio if lane.pilot => live(tr!("Sticks come from the GCS's joystick"), None),
        Part::Radio => {
            let ch = rc_map(get)[2];
            let Some(pwm) = v.rc_channels.get(usize::from(ch) - 1).filter(|p| **p != 0) else {
                return live(tr!("No RC channels reported"), None);
            };
            let x = f64::from(*pwm);
            let over = throttle(get).is_some_and(|(limit, above)| if above { x > limit } else { x < limit });
            live(tr!("Throttle (ch {ch}) {pwm} µs", ch, pwm), Some(over))
        }
        Part::Gcs => heard(get, v, gcs.0, gcs.1),
        Part::Ekf => {
            let Some(e) = v.ekf else { return live(tr!("No EKF status reported"), None) };
            let text = tr!(
                "Compass {compass}, velocity {velocity}, position {position}",
                compass = format!("{:.2}", e.compass),
                velocity = format!("{:.2}", e.velocity),
                position = format!("{:.2}", e.pos_horiz)
            );
            let [c, s, p] = [e.compass, e.velocity, e.pos_horiz].map(f64::from);
            live(text, ekf_over(c, s, p, get("FS_EKF_THRESH").unwrap_or(0.8), get("FLOW_TYPE")))
        }
        Part::Battery => {
            let m = monitors(get).into_iter().find(|m| m.prefix == lane.key);
            let Some(b) = m.and_then(|m| reading(Some(v), m.index)) else {
                return live(tr!("No reading"), None);
            };
            live(tr!("{volts} V now", volts = format!("{:.2}", b.voltage)), battery_low(&lane.key, get, &b))
        }
        Part::Fence => match v.fence_breached {
            None => live(tr!("No fence status reported"), None),
            Some(true) => live(tr!("Outside the fence"), Some(true)),
            Some(false) => live(tr!("Inside the fence"), Some(false)),
        },
        Part::Other => live("", None),
    }
}

/// That MCS hears the vehicle says nothing about the vehicle hearing MCS: ArduPilot counts only
/// its own GCS's heartbeats, and says itself when the failsafe trips.
fn heard(get: Get, v: &VehicleState, ours: u8, said: Option<&(bool, String)>) -> Live {
    let heard = tr!(
        "MCS heard the vehicle {seconds} s ago",
        seconds = format!("{:.1}", v.ms_since_heartbeat as f64 / 1000.0)
    );
    let on = said.is_some_and(|s| s.0);
    let theirs = ["MAV_GCS_SYSID", "SYSID_MYGCS"].iter().find_map(|n| Some((*n, get(n)?)));
    // Newer firmware may take a range of ids: no verdict from the id then.
    if let Some((name, id)) = theirs.filter(|t| t.1 != f64::from(ours) && get("MAV_GCS_SYSID_HI").is_none()) {
        let text = if on {
            tr!(
                "The vehicle only counts GCS {id}'s heartbeats ({name}); MCS sends as {ours}. It reports its GCS failsafe on",
                id = num(id),
                name,
                ours
            )
        } else {
            tr!(
                "The vehicle only counts GCS {id}'s heartbeats ({name}); MCS sends as {ours}",
                id = num(id),
                name,
                ours
            )
        };
        return live(text, Some(true));
    }
    match said {
        Some((true, text)) => live(tr!("The vehicle reports its GCS failsafe on: \"{message}\"", message = text), Some(true)),
        Some(_) => live(tr!("{heard}; the vehicle cleared its GCS failsafe", heard), None),
        None => live(heard, None),
    }
}

/// Copter's ekf_over_threshold: compass and velocity each vote, velocity twice at double the
/// threshold unless optical flow is healthy; position trips with one vote. None when it hangs on
/// the flow sensor's health, which isn't reported.
fn ekf_over(compass: f64, velocity: f64, position: f64, threshold: f64, flow: Option<f64>) -> Option<bool> {
    if threshold.is_nan() || threshold <= 0.0 {
        return Some(false);
    }
    let base = u8::from(compass >= threshold);
    let trips = |votes: u8| votes >= 2 || (position >= threshold && votes >= 1);
    let single = trips(base + u8::from(velocity >= threshold));
    if velocity < 2.0 * threshold || single {
        return Some(single);
    }
    let twice = trips(base + 2);
    if flow.unwrap_or(0.0) == 0.0 { Some(twice) } else { (!twice).then_some(false) }
}

/// Any level crossed; None when one can't be checked (nothing counts the charge).
fn battery_low(p: &str, get: Get, b: &Battery) -> Option<bool> {
    let mut unknown = false;
    for level in ["LOW", "CRT"] {
        let of = |what: &str| get(&format!("{p}_{level}_{what}")).filter(|v| *v > 0.0);
        if of("VOLT").is_some_and(|v| f64::from(b.voltage) < v) {
            return Some(true);
        }
        let Some(least) = of("MAH") else { continue };
        match (b.consumed, get(&format!("{p}_CAPACITY")).filter(|c| *c > 0.0)) {
            (Some(used), Some(all)) if all - mah(used) < least => return Some(true),
            (Some(_), Some(_)) => {}
            _ => unknown = true,
        }
    }
    (!unknown).then_some(false)
}

/// The page list's word: a warning when radio or battery protection is off.
pub fn summary(get: Get) -> Status {
    let all = lanes(get, &|n, v| format!("{n}={v}"));
    if all.is_empty() {
        return None;
    }
    let off = all.iter().filter(|l| !l.on && matches!(l.part, Part::Radio | Part::Battery));
    let mut off: Vec<_> = off.map(|l| l.title.as_str()).collect();
    if get("BATT_MONITOR") == Some(0.0) {
        off.push(tr!("Battery monitor"));
    }
    Some(if off.is_empty() {
        (Level::Ok, tr!("{count} on", count = all.iter().filter(|l| l.on).count()))
    } else {
        (Level::Warn, tr!("Off: {list}", list = off.join(", ")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    type Shown = (String, bool, Vec<(String, String, f64)>);

    fn of(values: &[(&str, f64)]) -> Vec<Shown> {
        let get = |n: &str| values.iter().find(|v| v.0 == n).map(|v| v.1);
        let all = lanes(&get, &|n, v| format!("{n}={v}"));
        let stages = |l: &Lane| l.stages.iter().map(|s| (s.when.clone(), s.action.clone(), s.at)).collect();
        all.iter().map(|l| (l.title.clone(), l.on, stages(l))).collect()
    }

    fn stage(when: &str, action: &str, at: f64) -> (String, String, f64) {
        (when.into(), action.into(), at)
    }

    #[test]
    fn copter_acts_once() {
        let got = of(&[("FS_THR_ENABLE", 1.0), ("RC_FS_TIMEOUT", 1.0), ("FS_GCS_ENABLE", 5.0), ("FS_GCS_TIMEOUT", 5.0)]);
        assert_eq!(got[0], ("Radio lost".into(), true, vec![stage("after 1 s", "FS_THR_ENABLE=1", 1.0)]));
        assert_eq!(got[1], ("GCS lost".into(), true, vec![stage("after 5 s", "FS_GCS_ENABLE=5", 5.0)]));
    }

    #[test]
    fn plane_acts_twice_but_once_for_the_gcs() {
        let plane = [
            ("THR_FAILSAFE", 1.0),
            ("FS_SHORT_ACTN", 0.0),
            ("FS_LONG_ACTN", 1.0),
            ("FS_LONG_TIMEOUT", 5.0),
            ("FS_GCS_ENABL", 1.0),
        ];
        let got = of(&plane);
        let long = stage("after 5 s", "FS_LONG_ACTN=1", 5.0);
        assert_eq!(got[0].2, [stage("after 1.5 s", "FS_SHORT_ACTN=0", 1.5), long.clone()]);
        assert_eq!(got[1].2, [long]);
        assert!(!of(&[("THR_FAILSAFE", 0.0), ("FS_SHORT_ACTN", 0.0)])[0].1);
    }

    #[test]
    fn rover_waits_on_top_of_seeing_the_loss() {
        let rover = [("FS_THR_ENABLE", 1.0), ("FS_ACTION", 2.0), ("FS_TIMEOUT", 1.5), ("FS_GCS_ENABLE", 1.0)];
        let got = of(&rover);
        assert_eq!([got[0].2[0].2, got[1].2[0].2], [2.0, 6.5]);
    }

    #[test]
    fn a_battery_without_levels_is_a_gap() {
        assert_eq!(of(&[("BATT_MONITOR", 4.0)])[0], ("Battery 1".into(), false, vec![]));
        let got = of(&[
            ("BATT_MONITOR", 4.0),
            ("BATT_LOW_VOLT", 14.0),
            ("BATT_CRT_MAH", 300.0),
            ("BATT_FS_CRT_ACT", 1.0),
        ]);
        let want = [
            stage("Low: below 14 V", "Warn only", 0.0),
            stage("Critical: 300 mAh left", "BATT_FS_CRT_ACT=1", 0.0),
        ];
        assert_eq!(got[0].2, want);
    }

    #[test]
    fn the_ekf_votes_as_copter_counts() {
        assert_eq!(ekf_over(0.9, 0.9, 0.0, 0.8, None), Some(true));
        assert_eq!(ekf_over(0.9, 0.1, 0.0, 0.8, None), Some(false));
        assert_eq!(ekf_over(0.0, 0.9, 0.9, 0.8, None), Some(true));
        assert_eq!(ekf_over(0.0, 0.1, 5.0, 0.8, None), Some(false));
        assert_eq!(ekf_over(0.0, 1.7, 0.0, 0.8, None), Some(true));
        assert_eq!(ekf_over(0.0, 1.7, 0.0, 0.8, Some(5.0)), None);
        assert_eq!(ekf_over(9.0, 9.0, 9.0, 0.0, None), Some(false));
    }

    #[test]
    fn a_battery_level_that_cannot_be_checked() {
        let b = |voltage, consumed| Battery {
            id: 0,
            voltage,
            cells: vec![],
            current: None,
            consumed,
            remaining: None,
            temperature: None,
        };
        let get = |n: &str| {
            let v = [("BATT_LOW_VOLT", 14.0), ("BATT_LOW_MAH", 500.0), ("BATT_CAPACITY", 5000.0)];
            v.iter().find(|x| x.0 == n).map(|x| x.1)
        };
        assert_eq!(battery_low("BATT", &get, &b(13.9, None)), Some(true));
        assert_eq!(battery_low("BATT", &get, &b(15.0, None)), None);
        assert_eq!(battery_low("BATT", &get, &b(15.0, Some(3600.0))), Some(false));
        assert_eq!(battery_low("BATT", &get, &b(15.0, Some(4600.0 * 3.6))), Some(true));
    }

    #[test]
    fn the_list_warns_of_what_is_off() {
        let get = |n: &str| [("FS_THR_ENABLE", 0.0), ("BATT_MONITOR", 0.0)].iter().find(|x| x.0 == n).map(|x| x.1);
        assert_eq!(summary(&get), Some((Level::Warn, "Off: Radio lost, Battery monitor".into())));
        assert_eq!(summary(&|_| None), None);
    }
}
