//! The user's setups (setting `joystick.setups.v3`, as in the app: each axis and button names its
//! device), and what a setup needs of the vehicle.
//!
//! A kind of vehicle has one or more profiles, each a setup with a name, one of them selected. The
//! selected one's setup is kept where the only setup was before there were profiles (`"plane"`), the
//! names and the other profiles beside it (`"profiles"`): older settings and exported UI profiles
//! are read as they are.

use mcs_joystick::mapping::{AxisTarget, ChannelRange, DEFAULT_RATE, JoystickConfig, JoystickPreset, ManualAxis, OutputKind};
use mcs_joystick::pad::PadInfo;
use mcs_ui::tr;
use mcs_vehicle::modes::Firmware;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::store;

pub const KEY: &str = "joystick.setups.v3";

/// The longest profile name, in characters.
const MAX_NAME: usize = 40;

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

/// Where [`Setups`] keeps what isn't a selected setup.
const PROFILES: &str = "profiles";

/// A profile that isn't selected. Its setup is as saved, even if it can't be read (null: MCS's default).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Profile {
    name: String,
    #[serde(default)]
    setup: Value,
}

/// The profiles of a kind of vehicle.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Profiles {
    /// The selected one's name.
    name: String,
    others: Vec<Profile>,
}

/// A profile's name as shown: the one every kind of vehicle starts with has none.
pub fn profile_label(name: &str) -> &str {
    if name.is_empty() {
        tr!("the joystick profile there is from the start" => "Default")
    } else {
        name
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

    /// The selected profile back to MCS's default.
    pub fn reset(&mut self, p: JoystickPreset) {
        self.0.remove(key(p));
    }

    fn profiles_of(&self, p: JoystickPreset) -> Profiles {
        let saved = self.0.get(PROFILES).and_then(|all| all.get(key(p)));
        saved.and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
    }

    fn keep_profiles(&mut self, p: JoystickPreset, now: &Profiles) {
        let Ok(v) = serde_json::to_value(now) else { return };
        let all = self.0.entry(PROFILES).or_insert_with(|| Map::new().into());
        if !all.is_object() {
            *all = Map::new().into();
        }
        if let Some(all) = all.as_object_mut() {
            all.insert(key(p).into(), v);
        }
    }

    /// The selected profile's name (empty: see [`profile_label`]).
    pub fn profile(&self, p: JoystickPreset) -> String {
        self.profiles_of(p).name
    }

    /// Every profile's name, the selected one's too, in the order shown.
    pub fn profiles(&self, p: JoystickPreset) -> Vec<String> {
        let now = self.profiles_of(p);
        let mut names: Vec<String> = now.others.into_iter().map(|o| o.name).chain([now.name]).collect();
        names.sort_by_cached_key(|n| (n.to_lowercase(), n.clone()));
        names
    }

    /// Whether a profile is shown by this name (upper and lower case are the same).
    fn is_taken(&self, p: JoystickPreset, name: &str) -> bool {
        self.profiles(p).iter().any(|n| profile_label(n).to_lowercase() == name.to_lowercase())
    }

    pub fn select_profile(&mut self, p: JoystickPreset, name: &str) {
        let mut now = self.profiles_of(p);
        let Some(i) = now.others.iter().position(|o| o.name == name) else { return };
        let to = now.others.swap_remove(i);
        now.others.push(Profile {
            name: std::mem::replace(&mut now.name, to.name),
            setup: self.0.remove(key(p)).unwrap_or_default(),
        });
        if !to.setup.is_null() {
            self.0.insert(key(p).into(), to.setup);
        }
        self.keep_profiles(p, &now);
    }

    /// A new profile, a copy of the selected one, and selected.
    pub fn add_profile(&mut self, p: JoystickPreset) {
        let mut n = self.profiles(p).len() + 1;
        let mut name = tr!("Profile {n}", n);
        while self.is_taken(p, &name) {
            n += 1;
            name = tr!("Profile {n}", n);
        }
        let mut now = self.profiles_of(p);
        now.others.push(Profile {
            name: std::mem::replace(&mut now.name, name),
            setup: self.0.get(key(p)).cloned().unwrap_or_default(),
        });
        self.keep_profiles(p, &now);
    }

    /// Rename the selected profile; false: another one has that name.
    pub fn rename_profile(&mut self, p: JoystickPreset, name: &str) -> bool {
        let name: String = name.trim().chars().take(MAX_NAME).collect();
        let mut now = self.profiles_of(p);
        if name.is_empty() || name == profile_label(&now.name) {
            return true;
        }
        let same = profile_label(&now.name).to_lowercase() == name.to_lowercase();
        if !same && self.is_taken(p, &name) {
            return false;
        }
        now.name = name;
        self.keep_profiles(p, &now);
        true
    }

    /// Delete the selected profile and select the first of the others (the only one stays).
    pub fn delete_profile(&mut self, p: JoystickPreset) {
        let gone = self.profile(p);
        let Some(next) = self.profiles(p).into_iter().find(|n| *n != gone) else {
            return;
        };
        self.select_profile(p, &next);
        let mut now = self.profiles_of(p);
        now.others.retain(|o| o.name != gone);
        self.keep_profiles(p, &now);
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
    // Its shortest is 0.1 s: only a slow rate can be too slow for it. Firmware without it doesn't
    // answer, which holds up turning on, so it isn't asked for otherwise.
    if p != JoystickPreset::Sub && c.rate_hz < DEFAULT_RATE {
        names.push("RC_FS_TIMEOUT".into());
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
    fn profiles_are_named_setups_of_a_kind_of_vehicle() {
        const P: JoystickPreset = JoystickPreset::Plane;
        let mut all = Setups::default();
        assert_eq!((all.profile(P), all.profiles(P)), (String::new(), vec![String::new()]));
        let mut c = JoystickConfig::preset(P, &[gamepad_info(0)]);
        all.set(P, &c);
        all.add_profile(P);
        assert_eq!(all.profile(P), "Profile 2");
        assert_eq!(all.saved(P), Some(c.clone()), "starts as a copy");
        c.rate_hz = 10;
        all.set(P, &c);
        assert!(all.rename_profile(P, "  Long range "));
        assert!(!all.rename_profile(P, "default"), "another one is shown so");
        assert!(all.rename_profile(P, "Long Range"), "its own name, written another way");
        assert_eq!(all.profiles(P), ["", "Long Range"]);
        assert_eq!(all.profiles(JoystickPreset::Copter), [""], "each kind of vehicle has its own");

        // Kept through the settings file.
        let mut all: Setups = Setups(serde_json::from_str(&serde_json::to_string(&all.0).unwrap()).unwrap());
        all.select_profile(P, "");
        assert_eq!(all.saved(P).map(|c| c.rate_hz), Some(25));
        all.reset(P);
        all.select_profile(P, "Long Range");
        assert_eq!(all.saved(P).map(|c| c.rate_hz), Some(10), "resetting one leaves the others");
        all.select_profile(P, "not there");
        assert_eq!(all.profile(P), "Long Range");
        all.delete_profile(P);
        assert_eq!((all.profile(P), all.saved(P)), (String::new(), None));
        all.delete_profile(P);
        assert_eq!(all.profiles(P), [""], "the only one stays");
    }

    #[test]
    fn a_profile_that_cant_be_read_is_kept() {
        const P: JoystickPreset = JoystickPreset::Plane;
        let mut all = Setups(serde_json::from_str(r#"{"plane":{"axes":5}}"#).unwrap());
        all.add_profile(P);
        all.set(P, &JoystickConfig::preset(P, &[]));
        all.select_profile(P, "");
        assert_eq!(all.0["plane"]["axes"], 5);
    }

    #[test]
    fn setups_saved_before_there_was_a_rate_send_at_25_hz() {
        let all = Setups(serde_json::from_str(r#"{"rover":{"output":"rcOverride","axes":[],"buttons":[]}}"#).unwrap());
        let mut c = all.saved(JoystickPreset::Rover).unwrap();
        assert_eq!(c.rate_hz, 25);
        let asks = |c: &JoystickConfig| params_needed(JoystickPreset::Rover, c).contains(&"RC_FS_TIMEOUT".into());
        assert!(!asks(&c));
        c.rate_hz = 5;
        assert!(asks(&c));
    }

    #[test]
    fn a_range_missing_a_value_is_not_known() {
        let c = JoystickConfig::preset(JoystickPreset::Rover, &[]);
        let r = with_ranges(&c, |n| (n != "RC3_TRIM").then_some(1500.0));
        assert!(r.axes[0].range.is_some() && r.axes[1].range.is_none());
        assert!(params_needed(JoystickPreset::Rover, &c).contains(&"MODE_CH".into()));
    }
}
