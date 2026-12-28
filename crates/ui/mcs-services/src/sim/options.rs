//! What the simulator is started with (src/panels/sim/simOptions.ts, flyingSites.ts): the values
//! the app offers and saves, under the app's names.

use std::collections::BTreeSet;

use mcs_sitl::{SITL_TCP_PORT, SitlChannel, SitlFrame, SitlOptions, SitlVehicle};
use serde::{Deserialize, Serialize};

use mcs_platform::settings::Key;
use mcs_ui::i18n::Msg;
use mcs_ui::msg;

use mcs_pages::screen::Screen;

pub const VEHICLES: [(SitlVehicle, Msg); 6] = [
    (SitlVehicle::Plane, msg!("ArduPilot vehicle type" => "Plane")),
    (SitlVehicle::QuadPlane, Msg::as_is("QuadPlane")),
    (SitlVehicle::Copter, msg!("ArduPilot vehicle type" => "Copter")),
    (SitlVehicle::Heli, msg!("ArduPilot vehicle type: helicopter" => "Heli")),
    (SitlVehicle::Rover, msg!("ArduPilot vehicle type" => "Rover")),
    (SitlVehicle::Boat, msg!("ArduPilot vehicle type" => "Boat")),
];

pub const CHANNELS: [(SitlChannel, Msg); 3] = [
    (SitlChannel::Stable, msg!("Stable (latest release)")),
    (SitlChannel::Beta, msg!("ArduPilot release channel" => "Beta")),
    (SitlChannel::Latest, msg!("Latest (development)")),
];

pub const SPEEDS: [u32; 5] = [1, 2, 3, 5, 10];

/// The TCP ports offered: SITL's other serial ports listen on the up to 9 after it
/// (https://ardupilot.org/dev/docs/sitl-serial-mapping.html).
pub fn valid_port(p: f64) -> bool {
    p.fract() == 0.0 && (1024.0..=65526.0).contains(&p)
}

/// The app's key (src/panels/sim/simOptions.ts).
pub const OPTIONS: Key<SimOptions> = Key::new("sim.options", SimOptions::default);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimOptions {
    pub vehicle: SitlVehicle,
    /// None: the vehicle's default physics model.
    pub frame: Option<SitlFrame>,
    pub channel: SitlChannel,
    pub home_lat: f64,
    pub home_lon: f64,
    /// m AMSL; None: from terrain.
    pub home_alt: Option<f64>,
    pub heading: f64,
    pub speedup: u32,
    /// The TCP port the simulator listens on for MCS.
    pub port: u16,
    pub wipe: bool,
    #[serde(with = "or_null")]
    pub custom_binary: String,
    #[serde(with = "or_null")]
    pub params_file: String,
    pub extra_args: String,
    /// The screens whose map shows the start flag.
    pub flag_on: BTreeSet<Screen>,
}

/// An empty text is saved as null, as the app does.
mod or_null {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(s: &str, to: S) -> Result<S::Ok, S::Error> {
        Some(s).filter(|s| !s.is_empty()).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
        Ok(Option::<String>::deserialize(from)?.unwrap_or_default())
    }
}

impl Default for SimOptions {
    /// Starts at the former Meigs Field, Chicago.
    fn default() -> Self {
        Self {
            vehicle: SitlVehicle::Plane,
            frame: None,
            channel: SitlChannel::Stable,
            home_lat: 41.85943,
            home_lon: -87.608687,
            home_alt: Some(181.0),
            heading: 0.0,
            speedup: 1,
            port: SITL_TCP_PORT,
            wipe: false,
            custom_binary: String::new(),
            params_file: String::new(),
            extra_args: String::new(),
            flag_on: BTreeSet::from([Screen::Simulate]),
        }
    }
}

impl SimOptions {
    /// Move the start: a new spot takes its ground altitude from terrain.
    pub fn set_start(&mut self, lat: f64, lon: f64) {
        let lon = if (-180.0..=180.0).contains(&lon) {
            lon
        } else {
            (lon + 180.0).rem_euclid(360.0) - 180.0
        };
        (self.home_lat, self.home_lon, self.home_alt) = (lat, lon, None);
    }

    pub fn site(&self) -> Option<&'static Site> {
        // About 0.1 m; the altitude may have been typed in feet and converted back.
        let same = |a: f64, b: f64, by: f64| (a - b).abs() <= by;
        SITES.iter().find(|s| {
            same(self.home_lat, s.lat, 1e-6)
                && same(self.home_lon, s.lon, 1e-6)
                && self.home_alt.is_some_and(|a| same(a, s.alt, 0.05))
                && self.heading == s.heading
        })
    }

    pub fn set_site(&mut self, s: &Site) {
        (self.home_lat, self.home_lon, self.home_alt, self.heading) = (s.lat, s.lon, Some(s.alt), s.heading);
    }

    /// For the simulator. `update`: download it again. `port`: listen there (`--base-port`, which must come
    /// before an `-I` of the user's: SITL's `--help`).
    pub fn sitl(&self, update: bool, port: u16) -> SitlOptions {
        let given = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
        let extra = self.extra_args.trim();
        SitlOptions {
            vehicle: self.vehicle,
            frame: self.frame,
            channel: self.channel,
            home_lat: self.home_lat,
            home_lon: self.home_lon,
            home_alt: self.home_alt,
            heading: self.heading,
            speedup: self.speedup,
            wipe: self.wipe,
            update,
            custom_binary: given(&self.custom_binary),
            params_file: given(&self.params_file),
            extra_args: match port {
                SITL_TCP_PORT => extra.to_string(),
                p => format!("--base-port {p} {extra}").trim_end().to_string(),
            },
        }
    }
}

/// One of RealFlight's flying sites that is a real place. Where the values come from:
/// flyingSites.ts.
#[derive(Debug, PartialEq)]
pub struct Site {
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub alt: f64,
    pub heading: f64,
}

const fn site(name: &'static str, lat: f64, lon: f64, alt: f64, heading: f64) -> Site {
    Site { name, lat, lon, alt, heading }
}

pub const SITES: [Site; 5] = [
    site("Eli Field", 40.059376, -88.551344, 206.1, 43.0),
    site("Superstition Field", 33.4430217, -111.5888472, 520.7, 254.0),
    site("Santa Clara County Model Aircraft Skypark", 37.173023, -121.681603, 102.6, 136.0),
    site("Triple Tree Main Flight Line", 34.675012, -81.995592, 187.7, 27.0),
    site("USAF Museum", 39.773793, -84.108337, 243.1, 274.0),
];

/// What the RealFlight button adds: SITL flies RealFlight's physics through its RealFlight Link.
pub const REALFLIGHT_ARGS: &str = "--model flightaxis:127.0.0.1";

/// The command line's words as typed (quotes kept), those of a `-M` / `--model` argument apart:
/// the others, and the last model given.
fn without_model(args: &str) -> (Vec<&str>, Option<String>) {
    let mut words = Vec::new();
    let (mut from, mut quoted) = (None, false);
    for (i, c) in args.char_indices() {
        quoted ^= c == '"';
        if c.is_whitespace() && !quoted {
            words.extend(from.take().and_then(|f: usize| args.get(f..i)));
        } else {
            from.get_or_insert(i);
        }
    }
    words.extend(from.and_then(|f| args.get(f..)));

    let (mut rest, mut model) = (Vec::new(), None);
    let mut it = words.into_iter();
    while let Some(w) = it.next() {
        let value = match w {
            "-M" | "--model" => it.next(),
            _ => w.strip_prefix("--model=").or_else(|| w.strip_prefix("-M")),
        };
        match value {
            Some(v) => model = Some(v.replace('"', "")),
            None => rest.push(w),
        }
    }
    (rest, model)
}

/// The RealFlight PC's address when the extra arguments fly RealFlight's physics.
pub fn realflight_host(extra_args: &str) -> Option<String> {
    let model = without_model(extra_args).1?;
    match model.strip_prefix("flightaxis")? {
        "" => Some("127.0.0.1".into()),
        host => host.strip_prefix(':').filter(|h| !h.is_empty()).map(String::from),
    }
}

/// The extra arguments with RealFlight's model in place of any other; unchanged when they already
/// use RealFlight (keeping the address typed).
pub fn with_realflight(extra_args: &str) -> String {
    if realflight_host(extra_args).is_some() {
        return extra_args.into();
    }
    let mut words = without_model(extra_args).0;
    words.push(REALFLIGHT_ARGS);
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The React app's own settings are read: its users keep them.
    #[test]
    fn reads_what_the_app_saved() {
        let app = serde_json::json!({
            "vehicle": "plane", "channel": "stable", "homeLat": 41.85943, "homeLon": -87.608687, "homeAlt": 181,
            "heading": 0, "speedup": 1, "wipe": false, "customBinary": null, "paramsFile": null, "extraArgs": "", "frame": null,
        });
        let read: SimOptions = serde_json::from_value(app).unwrap();
        assert!(read == SimOptions::default());
        let saved = serde_json::to_value(&read).unwrap();
        assert_eq!((&saved["customBinary"], &saved["vehicle"]), (&serde_json::Value::Null, &"plane".into()));
    }

    #[test]
    fn a_site_is_named_until_a_value_changes() {
        let mut o = SimOptions::default();
        assert_eq!(o.site(), None);
        o.set_site(&SITES[1]);
        assert_eq!(o.site(), Some(&SITES[1]));
        o.home_alt = o.home_alt.map(|a| a + 0.04);
        assert!(o.site().is_some(), "typed in feet");
        o.heading = 74.0;
        assert_eq!(o.site(), None);
        o.set_start(10.0, 190.0);
        assert_eq!((o.home_lat, o.home_lon, o.home_alt), (10.0, -170.0, None));
    }

    #[test]
    fn what_the_simulator_gets() {
        let mut o = SimOptions {
            custom_binary: "  ".into(),
            params_file: " C:\\a b.parm ".into(),
            extra_args: " --serial1 udpclient:127.0.0.1:14560 ".into(),
            ..Default::default()
        };
        let s = o.sitl(true, SITL_TCP_PORT);
        assert_eq!((s.custom_binary, s.params_file.as_deref(), s.update), (None, Some("C:\\a b.parm"), true));
        assert_eq!(s.extra_args, "--serial1 udpclient:127.0.0.1:14560");
        assert_eq!(o.sitl(false, 14800).extra_args, "--base-port 14800 --serial1 udpclient:127.0.0.1:14560");
        o.extra_args.clear();
        assert_eq!(o.sitl(false, 14800).extra_args, "--base-port 14800");
    }

    #[test]
    fn ports_that_can_be_set() {
        assert!([1024.0, 5760.0, 65526.0].into_iter().all(valid_port));
        assert!(![0.0, -1.0, 80.0, 5760.5, 65527.0, 70000.0].into_iter().any(valid_port));
    }

    /// The cases of simOptions.test.ts.
    #[test]
    fn realflight_in_the_extra_arguments() {
        let host = |s: &str| realflight_host(s);
        assert_eq!(host(""), None);
        assert_eq!(host("--serial1 udpclient:127.0.0.1:14560"), None);
        assert_eq!(host(REALFLIGHT_ARGS).as_deref(), Some("127.0.0.1"));
        assert_eq!(host("--model flightaxis:192.168.1.20").as_deref(), Some("192.168.1.20"));
        assert_eq!(host("--model=flightaxis").as_deref(), Some("127.0.0.1"));
        assert_eq!(host("-Mflightaxis:10.0.0.5 -s1").as_deref(), Some("10.0.0.5"));
        assert_eq!(host("--model \"flightaxis:10.0.0.5\"").as_deref(), Some("10.0.0.5"));
        assert_eq!(host("--model flightaxis:10.0.0.5 -M plane-jet"), None);
        assert_eq!(with_realflight(""), REALFLIGHT_ARGS);
        assert_eq!(with_realflight("-M plane-jet --wipe"), format!("--wipe {REALFLIGHT_ARGS}"));
        assert_eq!(with_realflight("-Mplane-3d"), REALFLIGHT_ARGS);
        let quoted = "--defaults \"C:\\My Params\\a.parm\"";
        assert_eq!(with_realflight(quoted), format!("{quoted} {REALFLIGHT_ARGS}"));
        let typed = "--model flightaxis:192.168.1.20";
        assert_eq!(with_realflight(typed), typed);
    }
}
