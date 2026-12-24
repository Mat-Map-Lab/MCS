//! MCS video: receives the streams of the Video panel. Nothing is decoded here: the WebView has
//! hardware decoders (WebCodecs, `<video>`), so MCS bundles no codecs.
//!
//! - RTSP cameras ([`rtsp`]): H.264, H.265 or JPEG frames.
//! - Video sent to a UDP port of this PC ([`rtp`]): H.264 or H.265 frames.
//! - Web streams ([`web`]): MJPEG ([`mjpeg`]) is received here like RTSP. HLS, WebRTC (WHEP) and
//!   video files are played by the WebView; this crate makes their HTTP requests, because the UI
//!   never reaches outside by itself.
//!
//! Every stream is a session ([`Videos::open`]) with a queue ([`session`]) that the panel empties
//! with [`Videos::take`]. A slow panel loses frames, never gets them late. Every address MCS
//! connects to goes through the gate (`mcs-net`, service `VideoStreams`). Addresses are never logged or put in an
//! error: they can carry a password.

pub mod mjpeg;
mod rtp;
mod rtsp;
mod session;
mod web;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use mcs_net::{NetError, Refusal};
use serde::{Deserialize, Serialize};
use session::{Session, Viewer};
pub use web::{Fetched, FilePart};

/// Where a stream is, and its login (empty: none, or the one in the address, `user:password@`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct VideoAddress {
    pub url: String,
    pub username: String,
    pub password: String,
}

/// How an RTSP camera sends its video: over the RTSP connection (TCP: nothing lost, late on a
/// poor link), or as UDP packets (losses show, but it stays current).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum RtspTransport {
    Tcp,
    Udp,
}

/// The kinds of web stream MCS plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum WebStreamKind {
    /// HTTP Live Streaming: an `.m3u8` playlist.
    Hls,
    /// JPEG pictures one after another in one answer (`multipart/x-mixed-replace`).
    Mjpeg,
    /// WebRTC, set up over HTTP (WHEP).
    Webrtc,
    /// A video file (MP4, WebM).
    File,
}

/// What to open.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum VideoSource {
    Rtsp {
        address: VideoAddress,
        transport: RtspTransport,
    },
    /// `stream` None: found out from the address and the server's answer.
    Web {
        address: VideoAddress,
        stream: Option<WebStreamKind>,
    },
    /// RTP video that is sent to this PC.
    Udp {
        port: u16,
    },
}

/// How the frames that follow are encoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct VideoConfig {
    /// WebCodecs' name for the codec (`avc1.64001f`), or `jpeg`: each frame is a JPEG picture.
    pub codec: String,
    /// The decoder's setup (an avcC or hvcC box); empty for JPEG, and when each key frame brings
    /// its own (Annex B).
    pub description: Vec<u8>,
}

/// Why a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum VideoEndReason {
    /// MCS may not connect now (offline, the group is off or asks first, the policy).
    NotAllowed,
    /// The server wants a login, or refused this one.
    Login,
    /// The address, or what the server sends, can't be played: trying again won't help.
    Unsupported,
    /// No answer, or the video stopped.
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct VideoEnd {
    pub reason: VideoEndReason,
    pub message: String,
}

impl VideoEnd {
    fn new(reason: VideoEndReason, message: impl Into<String>) -> Self {
        VideoEnd {
            reason,
            message: message.into(),
        }
    }
    fn unsupported(message: impl Into<String>) -> Self {
        Self::new(VideoEndReason::Unsupported, message)
    }
    fn lost(message: impl Into<String>) -> Self {
        Self::new(VideoEndReason::Lost, message)
    }
    /// An HTTP or RTSP status that isn't a success.
    fn status(status: u16) -> Self {
        match status {
            401 | 403 => Self::new(VideoEndReason::Login, "The server refused the user name or password."),
            404 => Self::lost("The server has no stream at this address (404)."),
            _ => Self::lost(format!("The server answered with an error ({status}).")),
        }
    }
}

impl From<NetError> for VideoEnd {
    fn from(e: NetError) -> Self {
        match e {
            // The server asked for a pause: it ends by itself.
            NetError::Refused(r @ (Refusal::RefusedByServer { .. } | Refusal::NoConnection { .. })) => Self::lost(r.to_string()),
            NetError::Refused(r) => Self::new(VideoEndReason::NotAllowed, r.to_string()),
            NetError::Status(s) => Self::status(s),
            NetError::BadUrl => Self::unsupported("The address is not valid."),
            NetError::Network(e) => Self::lost(e),
        }
    }
}

/// An address taken apart: the URL without its login, and the login.
struct Target {
    url: url::Url,
    login: Option<(String, String)>,
}

impl Target {
    fn of(a: &VideoAddress) -> Result<Target, VideoEnd> {
        let bad = || VideoEnd::unsupported("The address is not valid.");
        let mut url = url::Url::parse(a.url.trim()).map_err(|_| bad())?;
        if url.host_str().is_none_or(str::is_empty) {
            return Err(bad());
        }
        let decode = |s: &str| percent_encoding::percent_decode_str(s).decode_utf8_lossy().to_string();
        let login = if !a.username.is_empty() {
            Some((a.username.clone(), a.password.clone()))
        } else if !url.username().is_empty() {
            Some((decode(url.username()), decode(url.password().unwrap_or_default())))
        } else {
            None
        };
        url.set_username("").map_err(|()| bad())?;
        url.set_password(None).map_err(|()| bad())?;
        Ok(Target { url, login })
    }

    fn login(&self) -> Option<(&str, &str)> {
        self.login.as_ref().map(|(u, p)| (u.as_str(), p.as_str()))
    }
}

const CLOSED: &str = "this video stream is closed";

/// A panel's open stream.
struct Open {
    source: VideoSource,
    session: Arc<Session>,
    viewer: Arc<Viewer>,
}

/// The open streams.
#[derive(Default)]
pub struct Videos {
    open: Mutex<HashMap<u32, Open>>,
    next: AtomicU32,
}

impl Videos {
    /// Start receiving, or watch along if another panel already receives the same source (one
    /// connection to the camera). Returns at once: how it goes is in what [`Videos::take`] brings.
    pub fn open(&self, source: VideoSource) -> u32 {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let session = Arc::new(Session::default());
        {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            // Streams whose panel is gone without closing them (the page was reloaded).
            open.retain(|_, o| {
                let keep = !o.viewer.abandoned();
                if !keep {
                    o.session.leave(&o.viewer);
                }
                keep
            });
            let shared = open
                .values()
                .filter(|o| o.source == source)
                .find_map(|o| Some((o.session.clone(), o.session.join()?)));
            let alone = shared.is_none();
            let Some((session, viewer)) = shared.or_else(|| Some((session.clone(), session.join()?))) else {
                return id; // a new session always takes a viewer
            };
            let source = source.clone();
            open.insert(id, Open { source, session, viewer });
            if !alone {
                return id;
            }
        }
        let run = session.clone();
        let spawned = std::thread::Builder::new().name("video".into()).spawn(move || {
            let s = run.clone();
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || match source {
                VideoSource::Rtsp { address, transport } => rtsp::run(&s, &address, transport),
                VideoSource::Web { address, stream } => web::run(&s, &address, stream),
                VideoSource::Udp { port } => rtp::run(&s, port),
            }))
            .unwrap_or_else(|_| {
                log::error!("video: the stream's thread panicked");
                Err(VideoEnd::lost("Receiving the video failed."))
            });
            if let Err(end) = ended {
                run.end(end);
            }
        });
        if let Err(e) = spawned {
            session.end(VideoEnd::lost(e.to_string()));
        }
        id
    }

    fn get(&self, id: u32) -> Option<Arc<Session>> {
        let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        open.get(&id).map(|o| o.session.clone())
    }

    fn needed(&self, id: u32) -> Result<Arc<Session>, String> {
        self.get(id).ok_or_else(|| CLOSED.to_string())
    }

    /// What arrived since the last call, as records ([`session`]); waits up to a second for
    /// something to arrive (then: empty). A closed stream is an error.
    pub async fn take(&self, id: u32) -> Result<Vec<u8>, String> {
        let viewer = {
            let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            open.get(&id).map(|o| o.viewer.clone())
        };
        Ok(viewer.ok_or(CLOSED)?.take().await)
    }

    pub fn close(&self, id: u32) {
        // Left while the list is held: nobody can join a stream that is being stopped.
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(o) = open.remove(&id) {
            o.session.leave(&o.viewer);
        }
    }

    /// A playlist or a piece of an HLS stream. `last` is included.
    pub fn fetch(&self, id: u32, url: &str, first: Option<u64>, last: Option<u64>) -> Result<Fetched, String> {
        web::fetch(&*self.needed(id)?, url, first, last)
    }

    /// The server's answer to a WebRTC offer (WHEP).
    pub fn whep(&self, id: u32, offer: &str) -> Result<String, String> {
        let (session, viewer) = {
            let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            open.get(&id).map(|o| (o.session.clone(), o.viewer.clone())).ok_or(CLOSED)?
        };
        web::whep(&session, &viewer, offer)
    }

    /// Part of a video file, as its `Range` header asks.
    pub fn file_part(&self, id: u32, range: Option<&str>) -> Result<FilePart, String> {
        web::file_part(&*self.needed(id)?, range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(url: &str, username: &str) -> VideoAddress {
        VideoAddress {
            url: url.into(),
            username: username.into(),
            password: "typed".into(),
        }
    }

    #[test]
    fn a_login_comes_from_its_fields_or_the_address() {
        let t = Target::of(&address(" rtsp://me:p%40ss@10.0.0.2:8554/main?x=1 ", "")).ok().unwrap();
        assert_eq!(t.url.as_str(), "rtsp://10.0.0.2:8554/main?x=1");
        assert_eq!(t.login(), Some(("me", "p@ss")));
        let t = Target::of(&address("rtsp://me:x@10.0.0.2/main", "you")).ok().unwrap();
        assert_eq!(t.login(), Some(("you", "typed")));
        assert_eq!(Target::of(&address("http://cam.local/v", "")).ok().unwrap().login(), None);
        assert!(Target::of(&address("camera", "")).is_err());
    }
}
