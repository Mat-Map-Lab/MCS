//! The autopilot's firmware version: from AUTOPILOT_VERSION (asked for on connect, see `hub`),
//! else from the text ArduPilot sends when a GCS connects ("ArduPlane V4.5.7 (8d4c3e5e)").
//! Used to pick parameter documentation that matches the vehicle (`param_meta`). Also the
//! board the firmware runs on, from the banner's board line (shown in the top bar).

use serde::Serialize;

/// Kind of build (MAVLink FIRMWARE_VERSION_TYPE, the low byte of `flight_sw_version`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum ReleaseType {
    Dev,
    Alpha,
    Beta,
    Rc,
    Official,
}

/// A firmware version, e.g. 4.5.7 official, 4.6.0 beta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FirmwareVersion {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
    pub release: ReleaseType,
    /// Short git commit of the build, when the autopilot reports it.
    pub git: Option<String>,
}

impl FirmwareVersion {
    /// "4.5.7".
    pub fn number(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    /// (major, minor, patch), for comparing.
    pub fn triple(&self) -> (u8, u8, u8) {
        (self.major, self.minor, self.patch)
    }

    /// "4.5.7", "4.6.0-beta", "4.7.0-dev".
    pub fn label(&self) -> String {
        match self.release {
            ReleaseType::Official => self.number(),
            ReleaseType::Rc => format!("{}-rc", self.number()),
            ReleaseType::Beta => format!("{}-beta", self.number()),
            ReleaseType::Alpha => format!("{}-alpha", self.number()),
            ReleaseType::Dev => format!("{}-dev", self.number()),
        }
    }

    /// From AUTOPILOT_VERSION: `flight_sw_version` is major << 24 | minor << 16 | patch << 8 |
    /// type, `flight_custom_version` the first 8 characters of the git hash. `None` for 0 (the
    /// autopilot doesn't know).
    pub fn from_autopilot_version(sw: u32, custom: &[u8; 8]) -> Option<Self> {
        if sw == 0 {
            return None;
        }
        let ty = (sw & 0xff) as u8;
        let release = match ty {
            255 => ReleaseType::Official,
            192..=254 => ReleaseType::Rc,
            128..=191 => ReleaseType::Beta,
            64..=127 => ReleaseType::Alpha,
            _ => ReleaseType::Dev,
        };
        let git: String = custom.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
        let git = (git.len() >= 6 && git.chars().all(|c| c.is_ascii_hexdigit())).then(|| git.to_ascii_lowercase());
        Some(Self { major: (sw >> 24) as u8, minor: (sw >> 16) as u8, patch: (sw >> 8) as u8, release, git })
    }

    /// From ArduPilot's banner text: "ArduPlane V4.5.7 (8d4c3e5e)", "ArduCopter V4.6.0-beta3
    /// (…)", "Rover V4.5.0-dev". Text without a vehicle-and-version banner gives `None`.
    pub fn from_banner(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let name = words.next()?;
        if !["ArduPlane", "ArduCopter", "ArduRover", "Rover", "ArduSub", "AntennaTracker", "Blimp"].contains(&name) {
            return None;
        }
        let ver = words.next()?.strip_prefix('V')?;
        let (nums, suffix) = ver.split_once('-').unwrap_or((ver, ""));
        let mut it = nums.split('.').map(|n| n.parse::<u8>().ok());
        let (major, minor) = (it.next()??, it.next()??);
        let patch = it.next().flatten().unwrap_or(0);
        let suffix = suffix.to_ascii_lowercase();
        let release = if suffix.is_empty() {
            ReleaseType::Official
        } else if suffix.starts_with("rc") {
            ReleaseType::Rc
        } else if suffix.starts_with("beta") {
            ReleaseType::Beta
        } else if suffix.starts_with("alpha") {
            ReleaseType::Alpha
        } else {
            ReleaseType::Dev
        };
        let git = words
            .next()
            .and_then(|w| w.strip_prefix('(')?.strip_suffix(')').map(str::to_ascii_lowercase))
            .filter(|g| g.len() >= 6 && g.chars().all(|c| c.is_ascii_hexdigit()));
        Some(Self { major, minor, patch, release, git })
    }
}

/// The board line of ArduPilot's banner: the board name and its unique id in 8-digit hex groups
/// ("CubeOrange 0035003B 34395106 35333839"). Other text gives `None`.
pub fn board_from_banner(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (name, id) = words.split_first()?;
    let name_ok = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && name.chars().any(|c| c.is_ascii_alphabetic());
    let id_ok = !id.is_empty() && id.iter().all(|w| w.len() == 8 && w.chars().all(|c| c.is_ascii_hexdigit()));
    (name_ok && id_ok).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_autopilot_version() {
        let sw = (4 << 24) | (5 << 16) | (7 << 8) | 255;
        let v = FirmwareVersion::from_autopilot_version(sw, b"8d4c3e5e").unwrap();
        assert_eq!((v.number(), v.release, v.git.as_deref()), ("4.5.7".into(), ReleaseType::Official, Some("8d4c3e5e")));
        let beta = FirmwareVersion::from_autopilot_version((4 << 24) | (6 << 16) | 128, &[0; 8]).unwrap();
        assert_eq!((beta.label(), beta.git), ("4.6.0-beta".into(), None));
        assert_eq!(FirmwareVersion::from_autopilot_version((4 << 24) | (7 << 16), &[0; 8]).unwrap().release, ReleaseType::Dev);
        assert!(FirmwareVersion::from_autopilot_version(0, &[0; 8]).is_none());
    }

    #[test]
    fn reads_ardupilot_banner() {
        let v = FirmwareVersion::from_banner("ArduPlane V4.5.7 (8d4c3e5e)").unwrap();
        assert_eq!((v.triple(), v.release, v.git.as_deref()), ((4, 5, 7), ReleaseType::Official, Some("8d4c3e5e")));
        let b = FirmwareVersion::from_banner("ArduCopter V4.6.0-beta3 (a1b2c3d4)").unwrap();
        assert_eq!((b.label(), b.release), ("4.6.0-beta".into(), ReleaseType::Beta));
        assert_eq!(FirmwareVersion::from_banner("Rover V4.5.0-dev").unwrap().release, ReleaseType::Dev);
        assert_eq!(FirmwareVersion::from_banner("ArduSub V4.1.2-rc1 (00000000)").unwrap().release, ReleaseType::Rc);
        assert!(FirmwareVersion::from_banner("ChibiOS: 123abc").is_none());
        assert!(FirmwareVersion::from_banner("PreArm: Battery 1 low voltage").is_none());
        assert!(FirmwareVersion::from_banner("ArduPlane Vx").is_none());
    }

    #[test]
    fn reads_board_line() {
        assert_eq!(board_from_banner("CubeOrange 0035003B 34395106 35333839").as_deref(), Some("CubeOrange 0035003B 34395106 35333839"));
        assert_eq!(board_from_banner("MatekH743 00450031  3131510B 33363530").as_deref(), Some("MatekH743 00450031 3131510B 33363530"));
        assert!(board_from_banner("ArduPlane V4.5.7 (0358a9c2)").is_none());
        assert!(board_from_banner("ChibiOS: 6a85082c").is_none());
        assert!(board_from_banner("RCOut: PWM:1-14").is_none());
        assert!(board_from_banner("IOMCU: 410 2001 411FC231").is_none());
        assert!(board_from_banner("CubeOrange").is_none());
        assert!(board_from_banner("12345678 0035003B").is_none());
    }
}
