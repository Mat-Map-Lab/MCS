//! What the user typed for each kind of source (src/core/rtk.ts): kept for all of them, so
//! switching kinds loses nothing. The connection itself is for this session only.

use mcs_rtk::ntrip::Caster;
use mcs_rtk::{BasePosition, RtkConnect, RtkSource, SurveyInSettings};
use mcs_ui::tr;
use serde::{Deserialize, Deserializer, Serialize};

pub const KEY: &str = "rtk.settings.v1";
/// Base positions saved after a survey-in.
pub const POSITIONS_KEY: &str = "rtk.positions.v1";

/// NTRIP's usual port (ardupilot.org, RTK GPS Correction: "usually 2101").
const NTRIP_PORT: u16 = 2101;

pub const BAUD_RATES: [u32; 8] = [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    Serial,
    Ntrip,
    Tcp,
    Udp,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Serial, Self::Ntrip, Self::Tcp, Self::Udp];

    pub fn label(self) -> &'static str {
        match self {
            Self::Serial => tr!("Base GPS (serial)"),
            Self::Ntrip => tr!("NTRIP caster"),
            Self::Tcp => "TCP",
            Self::Udp => "UDP",
        }
    }
}

/// An unknown kind is the default, and doesn't cost the other settings.
impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "ntrip" => Self::Ntrip,
            "tcp" => Self::Tcp,
            "udp" => Self::Udp,
            _ => Self::Serial,
        })
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Serial {
    pub port: String,
    pub baud: u32,
}

impl Default for Serial {
    fn default() -> Self {
        Self {
            port: String::new(),
            baud: 115_200,
        }
    }
}

/// The crate's `Caster`, with a default for each field an older save lacks.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: NTRIP_PORT,
            username: String::new(),
            password: String::new(),
        }
    }
}

impl Account {
    pub fn caster(&self) -> Caster {
        Caster {
            host: self.host.trim().into(),
            port: self.port,
            username: self.username.clone(),
            password: self.password.clone(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ntrip {
    pub caster: Account,
    pub mountpoint: String,
    pub send_position: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tcp {
    pub host: String,
    pub port: u16,
}

impl Default for Tcp {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: NTRIP_PORT,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Udp {
    pub port: u16,
    pub local_only: bool,
}

impl Default for Udp {
    fn default() -> Self {
        Self { port: 2102, local_only: false }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Survey {
    pub accuracy_m: f64,
    pub duration_s: u32,
}

impl Default for Survey {
    fn default() -> Self {
        let d = SurveyInSettings::default();
        Self {
            accuracy_m: d.accuracy_m,
            duration_s: d.duration_s,
        }
    }
}

impl Survey {
    pub fn limits(&self) -> SurveyInSettings {
        SurveyInSettings {
            accuracy_m: self.accuracy_m,
            duration_s: self.duration_s,
        }
    }
}

/// No `Debug` here or above: the password must never get into a log line.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RtkSettings {
    pub kind: Kind,
    pub serial: Serial,
    pub ntrip: Ntrip,
    pub tcp: Tcp,
    pub udp: Udp,
    /// A u-blox base: set it up and start a survey-in when it opens.
    pub ublox_setup: bool,
    pub survey_in: Survey,
    /// Send what arrives to the vehicle.
    pub inject: bool,
}

impl Default for RtkSettings {
    fn default() -> Self {
        Self {
            kind: Kind::Serial,
            serial: Serial::default(),
            ntrip: Ntrip::default(),
            tcp: Tcp::default(),
            udp: Udp::default(),
            ublox_setup: true,
            survey_in: Survey::default(),
            inject: true,
        }
    }
}

impl RtkSettings {
    /// What to connect to for these settings.
    pub fn connect(&self) -> RtkConnect {
        let source = match self.kind {
            Kind::Serial => RtkSource::Serial {
                port: self.serial.port.clone(),
                baud: self.serial.baud,
            },
            Kind::Ntrip => RtkSource::Ntrip {
                caster: self.ntrip.caster.caster(),
                mountpoint: self.ntrip.mountpoint.trim().into(),
                send_position: self.ntrip.send_position,
            },
            Kind::Tcp => RtkSource::Tcp {
                host: self.tcp.host.trim().into(),
                port: self.tcp.port,
            },
            Kind::Udp => RtkSource::Udp {
                port: self.udp.port,
                local_only: self.udp.local_only,
            },
        };
        RtkConnect {
            source,
            ublox_setup: self.kind == Kind::Serial && self.ublox_setup,
            survey_in: self.survey_in.limits(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedBase {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub position: BasePosition,
}

pub fn new_id(existing: &[SavedBase]) -> String {
    let mut n = existing.len() + 1;
    while existing.iter().any(|p| p.id == format!("base{n}")) {
        n += 1;
    }
    format!("base{n}")
}

/// `%40` and the like; as it is when it isn't well formed.
fn decoded(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        if b != b'%' {
            out.push(b);
            rest = tail;
            continue;
        }
        let hex = tail.split_at_checked(2).filter(|(h, _)| h.iter().all(u8::is_ascii_hexdigit));
        let byte = |h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok();
        let Some((v, tail)) = hex.and_then(|(h, tail)| Some((byte(h)?, tail))) else {
            return s.into();
        };
        out.push(v);
        rest = tail;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.into())
}

/// A caster address as it is usually given, `http://user:pass@host:port/mount` (ntrip:// and no
/// scheme too): the account and the mountpoint, or None if it isn't one.
pub fn parse_ntrip_url(text: &str) -> Option<(Account, String)> {
    let text = text.trim();
    let scheme = |s: &str| text.split_at_checked(s.len()).filter(|(t, _)| t.eq_ignore_ascii_case(s)).map(|(_, rest)| rest);
    // https:// isn't taken: MCS talks to casters without TLS, and the password would go in the clear.
    let rest = scheme("http://").or_else(|| scheme("ntrip://")).unwrap_or(text);
    if rest.contains(char::is_whitespace) {
        return None;
    }
    let (address, mountpoint) = rest.split_once('/').unwrap_or((rest, ""));
    let (account, server) = address.split_once('@').unwrap_or(("", address));
    let (username, password) = account.split_once(':').unwrap_or((account, ""));
    let (host, port) = match server.strip_prefix('[') {
        Some(v6) => {
            let (host, after) = v6.split_once(']')?;
            (host, if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
        }
        None => server.split_once(':').map_or((server, None), |(h, p)| (h, Some(p))),
    };
    let port = match port {
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => p.parse().ok().filter(|p| *p > 0)?,
        Some(_) => return None,
        None => NTRIP_PORT,
    };
    if host.is_empty() || host.contains(['@', ']']) || mountpoint.contains(['/', '?', '#']) {
        return None;
    }
    let account = Account {
        host: host.into(),
        port,
        username: decoded(username),
        password: decoded(password),
    };
    Some((account, mountpoint.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Option<(String, u16, String, String, String)> {
        parse_ntrip_url(text).map(|(a, m)| (a.host, a.port, a.username, a.password, m))
    }

    fn parts(host: &str, port: u16, [user, pass]: [&str; 2], mount: &str) -> Option<(String, u16, String, String, String)> {
        Some((host.into(), port, user.into(), pass.into(), mount.into()))
    }

    #[test]
    fn reads_the_forms_casters_are_given_in() {
        assert_eq!(
            parsed("http://me:secret@caster.example.com:2102/P807_RTCM"),
            parts("caster.example.com", 2102, ["me", "secret"], "P807_RTCM")
        );
        assert_eq!(parsed(" NTRIP://rtk.example:2101/MOUNT "), parts("rtk.example", 2101, ["", ""], "MOUNT"));
        assert_eq!(parsed("caster.example/M"), parts("caster.example", 2101, ["", ""], "M"));
        // An e-mail address as the user name, escaped.
        assert_eq!(parsed("http://a%40b.com:p%3Aw@h:2101/M"), parts("h", 2101, ["a@b.com", "p:w"], "M"));
        assert_eq!(parsed("http://u:50%@h/M"), parts("h", 2101, ["u", "50%"], "M"));
        assert_eq!(parsed("http://[::1]:2101/M"), parts("::1", 2101, ["", ""], "M"));
        assert_eq!(parsed("caster.example"), parts("caster.example", 2101, ["", ""], ""));
        assert_eq!(parsed("http://ü%zé@h/M"), parts("h", 2101, ["ü%zé", ""], "M"));
    }

    #[test]
    fn refuses_what_isnt_an_address() {
        // https: no TLS, so the password would go in the clear.
        for text in [
            "",
            "two words",
            "host:99999/M",
            "host:0/M",
            "https://me:secret@caster.example:443/M",
            "HTTPS://caster.example/M",
            "[::1/M",
        ] {
            assert!(parse_ntrip_url(text).is_none(), "{text}");
        }
    }

    #[test]
    fn a_partial_save_gets_the_defaults() {
        let s: RtkSettings = serde_json::from_str(r#"{"kind":"tcp","ntrip":{"mountpoint":"X","caster":{"host":" c.example "}}}"#).unwrap();
        assert!(s.kind == Kind::Tcp && s.ntrip.mountpoint == "X" && s.ntrip.caster.port == 2101);
        assert!(s.survey_in.accuracy_m == 2.0 && s.survey_in.duration_s == 60 && s.ublox_setup && s.inject);
        assert!(!s.connect().ublox_setup, "only for a serial base");
        let s = RtkSettings { kind: Kind::Ntrip, ..s };
        assert!(matches!(s.connect().source, RtkSource::Ntrip { caster, .. } if caster.host == "c.example"));
        let s: RtkSettings = serde_json::from_str(r#"{"kind":"bogus","udp":{"port":9}}"#).unwrap();
        assert!(s.kind == Kind::Serial && s.udp.port == 9);
    }

    /// The names the app's settings have.
    #[test]
    fn saved_as_the_app_saves() {
        let v = serde_json::to_value(RtkSettings::default()).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "kind": "serial",
                "serial": { "port": "", "baud": 115200 },
                "ntrip": { "caster": { "host": "", "port": 2101, "username": "", "password": "" }, "mountpoint": "", "sendPosition": false },
                "tcp": { "host": "", "port": 2101 },
                "udp": { "port": 2102, "localOnly": false },
                "ubloxSetup": true,
                "surveyIn": { "accuracyM": 2.0, "durationS": 60 },
                "inject": true,
            })
        );
        let base = r#"{"lat":41.8586,"lon":-87.6081,"heightM":150.25,"accuracyM":1.8,"name":"Field","id":"base1"}"#;
        let saved: SavedBase = serde_json::from_str(base).unwrap();
        assert_eq!(serde_json::to_value(&saved).unwrap(), serde_json::from_str::<serde_json::Value>(base).unwrap());
        assert_eq!(new_id(std::slice::from_ref(&saved)), "base2");
        assert_eq!(new_id(&[SavedBase { id: "base2".into(), ..saved }]), "base3");
    }
}
