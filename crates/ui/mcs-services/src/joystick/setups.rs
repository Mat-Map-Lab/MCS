//! The user's setups, one per kind of vehicle (setting `joystick.setups.v3`, as in the app: each
//! axis and button names its device), and what a setup needs of the vehicle.

use mcs_joystick::mapping::{AxisTarget, ChannelRange, JoystickConfig, JoystickPreset, ManualAxis, OutputKind};
use mcs_joystick::pad::PadInfo;
use mcs_ui::tr;
use mcs_vehicle::modes::Firmware;
use serde_json::{Map, Value};

use crate::store;

pub const KEY: &str = "joystick.setups.v3";

pub const PRESETS: [JoystickPreset; 4] = [JoystickPreset::Plane, JoystickPreset::Copter, JoystickPreset::Rover, JoystickPreset::Sub];
pub const MANUAL_AXES: [ManualAxis; 4] = [ManualAxis::X, ManualAxis::Y, ManualAxis::Z, ManualAxis::R];

/// Which setup a firmware uses (None: no joystick for it yet).
pub fn preset_of(fw: Firmware) -> Option<JoystickPreset> {
    match fw {
        Firmware::ArduPlane => Some(JoystickPreset::Plane),
        Firmware::ArduCopter => Some(JoystickPreset::Copter),
        Firmware::ArduRover => Some(JoystickPreset::Rover),
        Firmware::ArduSub => Some(JoystickPreset::Sub),
        Firmware::Px4 | Firmware::Unknown => None,
    }
}

pub fn firmware_of(p: JoystickPreset) -> Firmware {
    match p {
        JoystickPreset::Plane => Firmware::ArduPlane,
        JoystickPreset::Copter => Firmware::ArduCopter,
        JoystickPreset::Rover => Firmware::ArduRover,
        JoystickPreset::Sub => Firmware::ArduSub,
    }
}

pub fn preset_label(p: JoystickPreset) -> &'static str {
    match p {
        JoystickPreset::Plane => tr!("kind of vehicle" => "Plane"),
        JoystickPreset::Copter => tr!("kind of vehicle" => "Copter"),
        JoystickPreset::Rover => tr!("kind of vehicle" => "Rover / Boat"),
        JoystickPreset::Sub => tr!("kind of vehicle: submarine" => "Sub"),
    }
}

pub fn manual_label(a: ManualAxis) -> &'static str {
    match a {
        ManualAxis::X => tr!("Forward (x)"),
        ManualAxis::Y => tr!("Lateral (y)"),
        ManualAxis::Z => tr!("Vertical (z)"),
        ManualAxis::R => tr!("Yaw (r)"),
    }
}

/// The message a kind of vehicle takes the sticks in.
pub fn output_for(p: JoystickPreset) -> OutputKind {
    match p {
        JoystickPreset::Sub => OutputKind::ManualControl,
        _ => OutputKind::RcOverride,
    }
}

fn key(p: JoystickPreset) -> &'static str {
    match p {
        JoystickPreset::Plane => "plane",
        JoystickPreset::Copter => "copter",
        JoystickPreset::Rover => "rover",
        JoystickPreset::Sub => "sub",
    }
}

/// As saved: one that can't be read is left alone, and MCS's default used.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Setups(Map<String, Value>);

impl Setups {
    pub fn load() -> Self {
        Self(store::load(KEY))
    }

    pub fn save(&self) {
        store::save(KEY, &self.0);
    }

    /// The user's own (None: not changed from MCS's default).
    pub fn saved(&self, p: JoystickPreset) -> Option<JoystickConfig> {
        serde_json::from_value(self.0.get(key(p))?.clone()).ok()
    }

    /// The user's setup, else MCS's default for the devices plugged in.
    pub fn get(&self, p: JoystickPreset, devices: &[PadInfo]) -> JoystickConfig {
        self.saved(p).unwrap_or_else(|| JoystickConfig::preset(p, devices))
    }

    /// The ranges are the vehicle's: never saved.
    pub fn set(&mut self, p: JoystickPreset, c: &JoystickConfig) {
        if let Ok(v) = serde_json::to_value(with_ranges(c, |_| None)) {
            self.0.insert(key(p).into(), v);
        }
    }

    pub fn reset(&mut self, p: JoystickPreset) {
        self.0.remove(key(p));
    }
}

/// The parameter that picks the flight mode channel, never put on the joystick
/// (ardupilot.org/copter/docs/common-joystick.html).
pub fn mode_channel_param(p: JoystickPreset) -> Option<&'static str> {
    match p {
        JoystickPreset::Plane | JoystickPreset::Copter => Some("FLTMODE_CH"),
        JoystickPreset::Rover => Some("MODE_CH"),
        JoystickPreset::Sub => None,
    }
}

/// The RC channels a setup drives.
pub fn channels_of(c: &JoystickConfig) -> impl Iterator<Item = u8> + '_ {
    c.axes.iter().filter_map(|b| match b.target {
        AxisTarget::Channel { channel } => Some(channel),
        AxisTarget::Manual { .. } => None,
    })
}

pub fn range_params(c: &JoystickConfig) -> Vec<String> {
    channels_of(c).flat_map(|n| ["MIN", "TRIM", "MAX"].map(|e| format!("RC{n}_{e}"))).collect()
}

/// Parameters the joystick needs or checks.
pub fn params_needed(p: JoystickPreset, c: &JoystickConfig) -> Vec<String> {
    let mut names = range_params(c);
    // Both names of the GCS id first: with one answered the others needn't be waited for.
    names.extend(["MAV_GCS_SYSID", "SYSID_MYGCS", "MAV_GCS_SYSID_HI", "RC_OVERRIDE_TIME", "RC_OPTIONS"].map(String::from));
    match mode_channel_param(p) {
        Some(n) => names.push(n.into()),
        None => names.extend(["FS_PILOT_INPUT", "FS_PILOT_TIMEOUT"].map(String::from)),
    }
    names
}

/// The setup with the vehicle's RC ranges where they are known.
pub fn with_ranges(c: &JoystickConfig, get: impl Fn(&str) -> Option<f64>) -> JoystickConfig {
    let pwm = |n: u8, end: &str| {
        let v = get(&format!("RC{n}_{end}"))?.round();
        (0.0..=f64::from(u16::MAX)).contains(&v).then_some(v as u16)
    };
    let mut c = c.clone();
    for b in &mut c.axes {
        b.range = match b.target {
            AxisTarget::Channel { channel: n } => (|| {
                Some(ChannelRange {
                    min: pwm(n, "MIN")?,
                    trim: pwm(n, "TRIM")?,
                    max: pwm(n, "MAX")?,
                })
            })(),
            AxisTarget::Manual { .. } => None,
        };
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_joystick::pad::gamepad_info;

    #[test]
    fn saved_setups_are_the_apps_and_never_keep_the_vehicles_ranges() {
        let mut all = Setups(serde_json::from_str(r#"{"copter":{"axes":5},"rover":{"output":"rcOverride","axes":[],"buttons":[]}}"#).unwrap());
        assert!(all.saved(JoystickPreset::Copter).is_none(), "not readable: the default");
        assert_eq!(all.get(JoystickPreset::Copter, &[]).axes.len(), 4);
        assert!(all.saved(JoystickPreset::Rover).is_some());
        let c = JoystickConfig::preset(JoystickPreset::Plane, &[gamepad_info(0)]);
        let ranged = with_ranges(&c, |n| Some(if n.ends_with("MIN") { 1000.0 } else { 2000.0 }));
        assert_eq!(ranged.axes[0].range.map(|r| (r.min, r.trim, r.max)), Some((1000, 2000, 2000)));
        all.set(JoystickPreset::Plane, &ranged);
        assert_eq!(all.saved(JoystickPreset::Plane), Some(c));
        assert_eq!(all.0["copter"]["axes"], 5, "left as it was");
        assert_eq!(all.0["plane"]["buttons"][0]["action"]["kind"], "joystickOff");
        all.reset(JoystickPreset::Plane);
        assert!(all.saved(JoystickPreset::Plane).is_none());
    }

    #[test]
    fn a_range_missing_a_value_is_not_known() {
        let c = JoystickConfig::preset(JoystickPreset::Rover, &[]);
        let r = with_ranges(&c, |n| (n != "RC3_TRIM").then_some(1500.0));
        assert!(r.axes[0].range.is_some() && r.axes[1].range.is_none());
        assert!(params_needed(JoystickPreset::Rover, &c).contains(&"MODE_CH".into()));
    }
}
