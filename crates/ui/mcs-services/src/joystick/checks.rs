//! What the vehicle's parameters say about joystick control (src/joystick/checks.ts, which cites
//! ArduPilot's docs): for the panel, and before turning it on (an error refuses).

use mcs_joystick::mapping::{JoystickConfig, JoystickPreset};
use mcs_ui::tr;

use super::setups::{channels_of, mode_channel_param};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Ok,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub level: Level,
    pub text: String,
}

pub fn vehicle_checks(p: JoystickPreset, c: &JoystickConfig, get: impl Fn(&str) -> Option<f64>, gcs_id: u8) -> Vec<Check> {
    let mut out = Vec::new();
    let mut add = |level, text: String| out.push(Check { level, text });
    // The vehicle must never take the pause between two messages for silence, nor one or two lost ones
    // (ardupilot.org/dev/docs/mavlink-rcinput.html: links lag and lose messages).
    let timeouts: &[&str] = if p != JoystickPreset::Sub {
        &["RC_OVERRIDE_TIME", "RC_FS_TIMEOUT"]
    } else if get("FS_PILOT_INPUT") != Some(0.0) {
        &["FS_PILOT_TIMEOUT"]
    } else {
        &[]
    };
    let period = c.send_period().as_secs_f64();
    for (param, time) in timeouts.iter().filter_map(|n| Some((*n, get(n).filter(|t| *t > 0.0)?))) {
        // The vehicle's value is a 32-bit float: 0.1 comes as a little more.
        let time = (time * 1000.0).round() / 1000.0;
        if period >= time {
            add(
                Level::Error,
                tr!(
                    "{rate} Hz is too slow for this vehicle: it takes the sticks as lost after {time} s ({param}), between two messages. Raise the send rate.",
                    rate = c.rate_hz,
                    time,
                    param
                ),
            );
        } else if period * 3.0 > time {
            add(
                Level::Warn,
                tr!(
                    "At {rate} Hz, one or two lost messages are enough for the vehicle to take the sticks as lost: it waits only {time} s ({param}).",
                    rate = c.rate_hz,
                    time,
                    param
                ),
            );
        }
    }
    let gcs_param = if get("MAV_GCS_SYSID").is_some() { "MAV_GCS_SYSID" } else { "SYSID_MYGCS" };
    // Newer firmware may take a range of ids: no verdict from the id then.
    if let Some(id) = get(gcs_param).filter(|id| *id != f64::from(gcs_id) && get("MAV_GCS_SYSID_HI").is_none()) {
        add(
            Level::Error,
            tr!(
                "The vehicle takes sticks only from ground station {vehicleGcs} ({gcsParam}); MCS is {gcsId} (SETTINGS > General > This GCS ID).",
                vehicleGcs = id,
                gcsParam = gcs_param,
                gcsId = gcs_id
            ),
        );
    }
    if p == JoystickPreset::Sub {
        let timeout = get("FS_PILOT_TIMEOUT").map_or("?".into(), |t| t.to_string());
        match get("FS_PILOT_INPUT") {
            None => {}
            Some(0.0) => add(
                Level::Warn,
                tr!("Pilot input failsafe is off (FS_PILOT_INPUT 0): if MCS stops sending, the thrusters stop but the vehicle does nothing else.").into(),
            ),
            Some(1.0) => add(
                Level::Ok,
                tr!(
                    "If the sticks stop arriving for {timeout} s (FS_PILOT_TIMEOUT), the vehicle warns only (FS_PILOT_INPUT).",
                    timeout
                ),
            ),
            Some(2.0) => add(
                Level::Ok,
                tr!(
                    "If the sticks stop arriving for {timeout} s (FS_PILOT_TIMEOUT), the vehicle disarms (FS_PILOT_INPUT).",
                    timeout
                ),
            ),
            Some(n) => add(
                Level::Ok,
                tr!(
                    "If the sticks stop arriving for {timeout} s (FS_PILOT_TIMEOUT), the vehicle does action {fs} (FS_PILOT_INPUT).",
                    timeout,
                    fs = n
                ),
            ),
        }
        return out;
    }
    match get("RC_OVERRIDE_TIME") {
        None => {}
        Some(0.0) => add(Level::Error, tr!("The vehicle ignores RC overrides: RC_OVERRIDE_TIME is 0.").into()),
        Some(t) if t < 0.0 => add(
            Level::Warn,
            tr!("RC_OVERRIDE_TIME is -1: overrides never time out. If the link drops, the vehicle keeps the last stick positions until it comes back.").into(),
        ),
        Some(t) => add(
            Level::Ok,
            tr!(
                "If MCS stops sending, the vehicle goes back to its RC radio after {time} s (RC_OVERRIDE_TIME); MCS hands the channels back at once when it can.",
                time = t
            ),
        ),
    }
    if get("RC_OPTIONS").is_some_and(|o| o as i64 & 2 != 0) {
        add(
            Level::Error,
            tr!("The vehicle ignores RC overrides: RC_OPTIONS has \"Ignore MAVLink Overrides\" (bit 1).").into(),
        );
    }
    if let Some(name) = mode_channel_param(p)
        && let Some(ch) = get(name)
        && channels_of(c).any(|n| f64::from(n) == ch)
    {
        add(
            Level::Error,
            tr!(
                "Channel {modeCh} is the flight mode channel ({modeParam}): take it off the joystick and use a mode button instead.",
                modeCh = ch,
                modeParam = name
            ),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(p: JoystickPreset, params: &[(&str, f64)]) -> Vec<Check> {
        let c = JoystickConfig::preset(p, &[]);
        vehicle_checks(p, &c, |n| params.iter().rev().find(|x| x.0 == n).map(|x| x.1), 255)
    }

    #[test]
    fn a_rate_too_slow_for_the_vehicles_timeouts_warns_or_refuses() {
        use JoystickPreset::*;
        let worst = |p, rate_hz, params: &[(&str, f64)]| {
            let c = JoystickConfig {
                rate_hz,
                ..JoystickConfig::preset(p, &[])
            };
            let all = vehicle_checks(p, &c, |n| params.iter().find(|x| x.0 == n).map(|x| x.1), 255);
            all.into_iter().filter(|c| c.text.contains(" Hz")).map(|c| c.level).next()
        };
        assert_eq!(worst(Copter, 5, &[("RC_OVERRIDE_TIME", 3.0), ("RC_FS_TIMEOUT", 1.0)]), None);
        assert_eq!(worst(Copter, 5, &[("RC_FS_TIMEOUT", 0.5)]), Some(Level::Warn));
        assert_eq!(worst(Copter, 5, &[("RC_FS_TIMEOUT", f64::from(0.2f32))]), Some(Level::Error));
        assert_eq!(worst(Plane, 5, &[("RC_OVERRIDE_TIME", 0.1)]), Some(Level::Error));
        assert_eq!(worst(Plane, 5, &[("RC_OVERRIDE_TIME", -1.0)]), None, "never times out");
        assert_eq!(worst(Sub, 5, &[("FS_PILOT_INPUT", 2.0), ("FS_PILOT_TIMEOUT", 0.1)]), Some(Level::Error));
        assert_eq!(worst(Sub, 5, &[("FS_PILOT_INPUT", 0.0), ("FS_PILOT_TIMEOUT", 0.1)]), None, "failsafe off");
        assert_eq!(worst(Sub, 50, &[("FS_PILOT_INPUT", 2.0), ("FS_PILOT_TIMEOUT", 0.1)]), None);
    }

    #[test]
    fn what_makes_overrides_useless_or_dangerous_refuses() {
        use JoystickPreset::*;
        let good = [("SYSID_MYGCS", 255.0), ("RC_OVERRIDE_TIME", 3.0), ("RC_OPTIONS", 32.0), ("FLTMODE_CH", 8.0)];
        let with = |more: &[(&'static str, f64)]| checks(Plane, &[&good, more].concat());
        assert!(with(&[]).iter().all(|c| c.level == Level::Ok));
        let refused = |c: Vec<Check>| c.iter().any(|c| c.level == Level::Error);
        assert!(refused(with(&[("RC_OVERRIDE_TIME", 0.0)])));
        assert!(refused(with(&[("RC_OPTIONS", 2.0)])));
        assert!(refused(with(&[("FLTMODE_CH", 4.0)])));
        assert!(refused(with(&[("SYSID_MYGCS", 252.0)])));
        assert!(refused(with(&[("MAV_GCS_SYSID", 252.0)])), "the newer name wins");
        assert!(!refused(with(&[("MAV_GCS_SYSID", 252.0), ("MAV_GCS_SYSID_HI", 255.0)])));
        assert_eq!(with(&[("RC_OVERRIDE_TIME", -1.0)])[0].level, Level::Warn);
        assert_eq!(checks(Sub, &[("FS_PILOT_INPUT", 0.0)])[0].level, Level::Warn);
        assert!(
            checks(Sub, &[("FS_PILOT_INPUT", 2.0), ("FS_PILOT_TIMEOUT", 3.0)])[0]
                .text
                .contains("3 s (FS_PILOT_TIMEOUT), the vehicle disarms")
        );
    }
}
