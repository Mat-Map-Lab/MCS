//! The user's video streams (src/panels/video/source.ts): RTSP cameras, web streams, UDP video and
//! capture devices, each with a name, one list for MCS. What was typed for each kind is kept, so
//! switching kinds loses nothing.

use mcs_ui::tr;
use mcs_video::{RtspTransport, VideoAddress, VideoSource, WebStreamKind};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use mcs_platform::settings::Key;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Rtsp,
    Web,
    Udp,
    Device,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Rtsp, Self::Web, Self::Udp, Self::Device];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rtsp => tr!("RTSP camera"),
            Self::Web => tr!("Web stream"),
            Self::Udp => tr!("UDP stream"),
            Self::Device => tr!("Capture device"),
        }
    }
}

/// A field as saved; what can't be read is as if it were missing: the rest stays.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rtsp {
    #[serde(deserialize_with = "lenient")]
    pub url: String,
    #[serde(deserialize_with = "lenient")]
    pub username: String,
    #[serde(deserialize_with = "lenient")]
    pub password: String,
    #[serde(deserialize_with = "transport")]
    pub transport: RtspTransport,
}

fn transport<'de, D: Deserializer<'de>>(d: D) -> Result<RtspTransport, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or(RtspTransport::Tcp))
}

impl Default for Rtsp {
    fn default() -> Self {
        Self {
            url: String::new(),
            username: String::new(),
            password: String::new(),
            transport: RtspTransport::Tcp,
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Web {
    #[serde(deserialize_with = "lenient")]
    pub url: String,
    #[serde(deserialize_with = "lenient")]
    pub username: String,
    #[serde(deserialize_with = "lenient")]
    pub password: String,
    /// None: found out from the address.
    #[serde(deserialize_with = "lenient")]
    pub stream: Option<WebStreamKind>,
}

/// Video sent to this port of this PC. 0: none typed.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Udp {
    #[serde(deserialize_with = "lenient")]
    pub port: u16,
}

impl Default for Udp {
    /// The port most guides for companion computers send video to.
    fn default() -> Self {
        Self { port: 5600 }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    /// Shown while the device isn't plugged in.
    #[serde(deserialize_with = "lenient")]
    pub label: String,
}

/// Saved with logins and this PC's devices: never part of anything shared (a UI profile).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stream {
    pub id: String,
    /// Empty: named after its source.
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub kind: Kind,
    #[serde(deserialize_with = "lenient")]
    pub rtsp: Rtsp,
    #[serde(deserialize_with = "lenient")]
    pub web: Web,
    #[serde(deserialize_with = "lenient")]
    pub udp: Udp,
    #[serde(deserialize_with = "lenient")]
    pub device: Device,
}

/// The user's streams, as the earlier app saved them.
#[derive(Clone, Default, PartialEq, Serialize)]
pub struct Streams(pub Vec<Stream>);

impl<'de> Deserialize<'de> for Streams {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let Value::Array(all) = Value::deserialize(d)? else {
            return Ok(Self::default());
        };
        let one = |v| serde_json::from_value::<Stream>(v).ok().filter(|s| !s.id.is_empty());
        Ok(Self(all.into_iter().filter_map(one).collect()))
    }
}

/// Never in a UI profile: logins, and this PC's devices.
pub const STREAMS: Key<Streams> = Key::new("video.streams.v1", Streams::default);

impl Streams {
    pub fn get(&self, id: &str) -> Option<&Stream> {
        self.0.iter().find(|s| s.id == id)
    }

    /// Adds the stream, or puts it in the place of the one with its id.
    pub fn save(&mut self, s: Stream) {
        match self.0.iter_mut().find(|o| o.id == s.id) {
            Some(o) => *o = s,
            None => self.0.push(s),
        }
    }

    pub fn delete(&mut self, id: &str) {
        self.0.retain(|s| s.id != id);
    }
}

/// An address as typed, with its scheme: `192.168.1.5:8554/main` is one too.
fn with_scheme(url: &str, scheme: &str) -> String {
    let url = url.trim();
    let has = url
        .split_once("://")
        .is_some_and(|(s, _)| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    if url.is_empty() || has { url.into() } else { format!("{scheme}://{url}") }
}

impl Stream {
    pub fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        Self {
            id: format!("stream-{:x}", now.as_nanos()),
            ..Self::default()
        }
    }

    /// Its source is filled in.
    pub fn has_source(&self) -> bool {
        match self.kind {
            Kind::Rtsp => !self.rtsp.url.trim().is_empty(),
            Kind::Web => !self.web.url.trim().is_empty(),
            Kind::Udp => self.udp.port != 0,
            Kind::Device => !self.device.id.is_empty(),
        }
    }

    /// The same picture from the same place, whatever its name and what the other kinds hold.
    pub fn same_source(&self, o: &Self) -> bool {
        self.kind == o.kind
            && match self.kind {
                Kind::Rtsp => self.rtsp == o.rtsp,
                Kind::Web => self.web == o.web,
                Kind::Udp => self.udp == o.udp,
                Kind::Device => self.device.id == o.device.id,
            }
    }

    /// What mcs-video opens; none for a capture device, which it doesn't know.
    pub fn to_open(&self) -> Option<VideoSource> {
        let address = |url: &str, username: &str, password: &str, scheme| VideoAddress {
            url: with_scheme(url, scheme),
            username: username.trim().into(),
            password: password.into(),
        };
        let (r, w) = (&self.rtsp, &self.web);
        Some(match self.kind {
            Kind::Rtsp => VideoSource::Rtsp {
                address: address(&r.url, &r.username, &r.password, "rtsp"),
                transport: r.transport,
            },
            Kind::Web => VideoSource::Web {
                address: address(&w.url, &w.username, &w.password, "http"),
                stream: w.stream,
            },
            Kind::Udp => VideoSource::Udp { port: self.udp.port },
            Kind::Device => return None,
        })
    }

    pub fn shown_name(&self) -> String {
        match self.name.trim() {
            "" => self.source_name(),
            name => name.into(),
        }
    }

    /// The source's address, or its device's name: never its login, nor what follows the path (it
    /// can hold a key).
    pub fn source_name(&self) -> String {
        let of = |url: &str, scheme| {
            let Ok(u) = url::Url::parse(&with_scheme(url, scheme)) else {
                return String::new();
            };
            let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
            let path = if u.path() == "/" { "" } else { u.path() };
            format!("{}{port}{path}", u.host_str().unwrap_or_default())
        };
        match self.kind {
            Kind::Rtsp => of(&self.rtsp.url, "rtsp"),
            Kind::Web => of(&self.web.url, "http"),
            Kind::Udp if self.udp.port == 0 => "UDP".into(),
            Kind::Udp => format!("UDP {}", self.udp.port),
            Kind::Device => self.device.label.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_shows_the_login_or_a_key() {
        let mut s = Stream::default();
        s.rtsp.url = " me:secret@10.0.0.2:8554/main?key=abc ".into();
        assert_eq!(s.shown_name(), "10.0.0.2:8554/main");
        let Some(VideoSource::Rtsp { address, .. }) = s.to_open() else { panic!() };
        assert_eq!(address.url, "rtsp://me:secret@10.0.0.2:8554/main?key=abc");
        s.name = " Nose ".into();
        assert_eq!(s.shown_name(), "Nose");
        s.kind = Kind::Web;
        assert!(!s.has_source() && s.source_name().is_empty());
        s.web.url = "https://cam.local/a.m3u8".into();
        assert_eq!(s.source_name(), "cam.local/a.m3u8");
    }

    #[test]
    fn renaming_is_not_another_source() {
        let a = Stream::new();
        let mut b = a.clone();
        b.name = "x".into();
        b.web.url = "y".into();
        assert!(a.same_source(&b));
        b.rtsp.transport = RtspTransport::Udp;
        assert!(!a.same_source(&b));
        let saved = serde_json::to_string(&b).unwrap();
        assert!(serde_json::from_str::<Stream>(&saved).unwrap() == b);
    }

    /// As the earlier app saved them, one of them damaged.
    #[test]
    fn saved_streams_are_read() {
        let saved = r#"[
            {"id":"stream-1","name":"Nose","kind":"rtsp","rtsp":{"url":"rtsp://10.0.0.2/main","username":"me","password":"pw","transport":"udp"},
             "web":{"url":"","username":"","password":"","stream":null},"udp":{"port":5600},"device":{"id":"","label":""}},
            {"name":"no id"},
            {"id":"s2","kind":"telepathy","udp":{"port":"x"},"web":{"url":"cam/a.m3u8","stream":"hls"}},
            {"id":"s3","kind":"udp"}
        ]"#;
        let all: Streams = serde_json::from_str(saved).unwrap();
        assert_eq!(all.0.len(), 3);
        assert_eq!(all.0[0].shown_name(), "Nose");
        assert!(all.0[0].rtsp.transport == RtspTransport::Udp && all.0[0].rtsp.password == "pw");
        assert!(all.0[1].kind == Kind::Rtsp && all.0[1].web.stream == Some(WebStreamKind::Hls) && all.0[1].web.url == "cam/a.m3u8");
        assert_eq!(all.0[2].source_name(), "UDP 5600");
        let v = serde_json::to_value(&all.0[0]).unwrap();
        assert_eq!(v, serde_json::from_str::<Value>(saved).unwrap()[0]);
        assert!(serde_json::from_str::<Streams>("{}").unwrap().0.is_empty());
    }
}
