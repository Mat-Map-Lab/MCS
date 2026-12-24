//! Web streams: finding out what an address sends, receiving MJPEG, and the HTTP requests of the
//! streams the WebView plays itself (HLS, WebRTC, files).

use std::io::{BufReader, Read};
use std::time::Instant;

use mcs_net::{Download, NetError, Service, host_of, same_origin};
use serde::Serialize;

use crate::mjpeg::Parts;
use crate::session::{Session, Viewer};
use crate::{Target, VideoAddress, VideoConfig, VideoEnd, VideoEndReason, WebStreamKind};

const SERVICE: Service = Service::VideoStreams;
/// A piece of an HLS stream at most (a few seconds of video).
const MAX_PIECE: u64 = 64 << 20;
/// A video file is read in parts of this size.
const FILE_PART: u64 = 2 << 20;

fn get(target: &Target, url: &str) -> mcs_net::Request {
    let r = mcs_net::get(SERVICE, url);
    // The login is for the server it was given for, not for others a playlist names.
    match target.login() {
        Some((user, password)) if same_origin(url, target.url.as_str()) => r.login(user, password),
        _ => r,
    }
}

/// An answer's body that fails once nobody wants it: a server that keeps sending can't hold on to
/// the thread and the connection.
struct Wanted<'a, R> {
    session: &'a Session,
    body: R,
}

impl<R: Read> Read for Wanted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.session.stopping() || self.session.abandoned() {
            return Err(std::io::Error::other("the stream was closed"));
        }
        self.body.read(buf)
    }
}

pub(crate) fn run(session: &Session, address: &VideoAddress, stream: Option<WebStreamKind>) -> Result<(), VideoEnd> {
    let target = Target::of(address)?;
    if !matches!(target.url.scheme(), "http" | "https") {
        return Err(VideoEnd::unsupported("A web stream's address starts with http:// or https://"));
    }
    let (kind, answer) = match stream.or_else(|| by_name(target.url.path())) {
        Some(kind @ (WebStreamKind::Hls | WebStreamKind::Webrtc)) => (kind, None),
        Some(WebStreamKind::File) => (WebStreamKind::File, None),
        asked => {
            let answer = get(&target, target.url.as_str()).stream()?;
            let sent = by_content_type(&answer.content_type);
            match (asked, sent) {
                (Some(WebStreamKind::Mjpeg), Some(WebStreamKind::Mjpeg)) | (None, Some(_)) => {}
                _ => return Err(not_video(&answer.content_type)),
            }
            (sent.unwrap_or(WebStreamKind::Mjpeg), Some(answer))
        }
    };
    match (kind, answer) {
        (WebStreamKind::Mjpeg, Some(answer)) => receive_mjpeg(session, answer),
        (WebStreamKind::File, _) => {
            // Asked for its first byte: played in parts, so the server must be able to send them.
            let first = get(&target, target.url.as_str()).range(0, Some(0)).stream()?;
            if first.content_range.is_none() {
                return Err(VideoEnd::unsupported("The server can't send this video in parts, which MCS needs to play it."));
            }
            session.play(kind, target);
            Ok(())
        }
        _ => {
            session.play(kind, target);
            Ok(())
        }
    }
}

/// What an address's path says it is.
fn by_name(path: &str) -> Option<WebStreamKind> {
    let path = path.trim_end_matches('/').to_ascii_lowercase();
    if path.ends_with("/whep") {
        return Some(WebStreamKind::Webrtc);
    }
    match path.rsplit_once('.')?.1 {
        "m3u8" => Some(WebStreamKind::Hls),
        "mp4" | "m4v" | "webm" => Some(WebStreamKind::File),
        _ => None,
    }
}

fn by_content_type(content_type: &str) -> Option<WebStreamKind> {
    let kind = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    match kind.as_str() {
        k if k.starts_with("multipart/") => Some(WebStreamKind::Mjpeg),
        "application/vnd.apple.mpegurl" | "application/x-mpegurl" | "audio/mpegurl" | "audio/x-mpegurl" => Some(WebStreamKind::Hls),
        "video/mp4" | "video/webm" => Some(WebStreamKind::File),
        _ => None,
    }
}

fn not_video(content_type: &str) -> VideoEnd {
    let kind = content_type.split(';').next().unwrap_or_default().trim();
    VideoEnd::unsupported(match kind {
        "text/html" => {
            "This address is a web page, not a video stream. Use the address of the stream itself (for WebRTC it usually ends in /whep).".to_string()
        }
        "" => "The server doesn't say what it sends. Choose the kind of stream.".to_string(),
        kind => format!("The server sends {kind}, which MCS can't play."),
    })
}

fn receive_mjpeg(session: &Session, answer: Download) -> Result<(), VideoEnd> {
    let content_type = answer.content_type;
    let body = Wanted { session, body: answer.body };
    let mut parts = Parts::new(&content_type, BufReader::with_capacity(64 << 10, body)).ok_or_else(|| not_video(&content_type))?;
    session.config(&VideoConfig {
        codec: "jpeg".into(),
        description: Vec::new(),
    });
    let start = Instant::now();
    loop {
        match parts.next_part() {
            Ok(Some(picture)) => {
                if !session.frame(true, true, start.elapsed().as_micros() as f64, picture) {
                    return Ok(());
                }
            }
            Ok(None) => return Err(VideoEnd::lost("The server ended the stream.")),
            Err(_) => return Err(VideoEnd::lost("The video stopped arriving.")),
        }
    }
}

fn target_of(session: &Session) -> Result<std::sync::Arc<Target>, String> {
    session.target().ok_or_else(|| "this video stream isn't played by the page".to_string())
}

/// A request of the player failed. What trying again won't change ends the stream, with its reason.
fn failed(session: &Session, e: NetError) -> String {
    let end = VideoEnd::from(e);
    let message = end.message.clone();
    if end.reason != VideoEndReason::Lost {
        session.end(end);
    }
    message
}

/// An answer for the UI's HLS player.
#[derive(Debug)]
pub struct Fetched {
    pub head: VideoFetchHead,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct VideoFetchHead {
    /// Where it came from after redirects: a playlist's addresses are relative to it.
    pub url: String,
    /// From the request to the start of the answer, in ms (the player estimates the link's speed).
    pub first_ms: f64,
}

impl Fetched {
    /// One buffer: the head's length (u32, little-endian), the head (JSON), the bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        let head = serde_json::to_vec(&self.head).unwrap_or_default();
        let mut out = Vec::with_capacity(4 + head.len() + self.bytes.len());
        out.extend_from_slice(&(head.len() as u32).to_le_bytes());
        out.extend_from_slice(&head);
        out.extend_from_slice(&self.bytes);
        out
    }
}

fn is_this_pc(url: &str) -> bool {
    host_of(url).is_some_and(|h| h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()))
}

pub(crate) fn fetch(session: &Session, url: &str, first: Option<u64>, last: Option<u64>) -> Result<Fetched, String> {
    let target = target_of(session)?;
    // An outside server's playlist can't send MCS to a service on this PC.
    if is_this_pc(url) && !is_this_pc(target.url.as_str()) {
        return Err("the playlist names an address on this computer".into());
    }
    let mut request = get(&target, url);
    if !is_this_pc(target.url.as_str()) {
        request = request.not_this_pc();
    }
    if first.is_some() || last.is_some() {
        request = request.range(first.unwrap_or(0), last);
    }
    let asked = Instant::now();
    let answer = request.stream().map_err(|e| failed(session, e))?;
    let first_ms = asked.elapsed().as_secs_f64() * 1e3;
    let mut bytes = Vec::new();
    let body = Wanted { session, body: answer.body };
    let read = body.take(MAX_PIECE + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if read as u64 > MAX_PIECE {
        return Err("a piece of the stream is too large".into());
    }
    // A server that sent the whole although a part was asked for.
    if let (Some(first), None) = (first, &answer.content_range) {
        let end = last.map_or(bytes.len(), |l| (l as usize).saturating_add(1)).min(bytes.len());
        bytes = bytes.get(first as usize..end).unwrap_or_default().to_vec();
    }
    Ok(Fetched {
        head: VideoFetchHead { url: answer.url, first_ms },
        bytes,
    })
}

/// WHEP (<https://datatracker.ietf.org/doc/draft-ietf-wish-whep/>): POST the offer, the answer is
/// the server's. The media then flows between the WebView and that server directly.
pub(crate) fn whep(session: &Session, viewer: &Viewer, offer: &str) -> Result<String, String> {
    let target = target_of(session)?;
    let url = target.url.as_str();
    mcs_net::check_stream(SERVICE, url).map_err(|e| failed(session, e))?;
    let posted = mcs_net::post(SERVICE, url, "application/sdp", offer, target.login()).map_err(|e| failed(session, e))?;
    // Ended when this panel closes the stream (another may have joined before it was known to be
    // WebRTC, and has a session of its own): some servers count viewers.
    if let Some(at) = posted.location.filter(|l| same_origin(l, &posted.url)) {
        viewer.on_leave(move || {
            // The offer may have been sent on to another server: the login isn't for that one.
            let login = target.login().filter(|_| same_origin(&at, target.url.as_str()));
            let _ = mcs_net::delete(SERVICE, &at, login);
        });
    }
    Ok(posted.body)
}

/// Part of a video file.
#[derive(Debug)]
pub struct FilePart {
    pub content_type: String,
    pub content_range: String,
    pub bytes: Vec<u8>,
}

/// `range`: the `Range` header of the WebView's `<video>` (`bytes=0-`). At most [`FILE_PART`] is
/// sent, whatever it asks for: it asks again for what follows.
pub(crate) fn file_part(session: &Session, range: Option<&str>) -> Result<FilePart, String> {
    let target = target_of(session)?;
    let (first, last) = range.map_or(Some((0, None)), parse_range).ok_or("bad range")?;
    let end = first + FILE_PART - 1;
    let last = last.map_or(end, |l| l.min(end));
    let answer = get(&target, target.url.as_str())
        .range(first, Some(last))
        .stream()
        .map_err(|e| failed(session, e))?;
    let content_range = answer.content_range.ok_or("the server sent the whole file")?;
    let mut bytes = Vec::new();
    let body = Wanted { session, body: answer.body };
    body.take(FILE_PART).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(FilePart {
        content_type: answer.content_type,
        content_range,
        bytes,
    })
}

/// `bytes=first-last` or `bytes=first-`.
fn parse_range(range: &str) -> Option<(u64, Option<u64>)> {
    let (first, last) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let first = first.trim().parse().ok()?;
    let last = match last.trim() {
        "" => None,
        l => Some(l.parse().ok().filter(|l| *l >= first)?),
    };
    Some((first, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_streams_kind_from_its_address() {
        assert_eq!(by_name("/live/cam.m3u8"), Some(WebStreamKind::Hls));
        assert_eq!(by_name("/cam/whep/"), Some(WebStreamKind::Webrtc));
        assert_eq!(by_name("/a.MP4"), Some(WebStreamKind::File));
        assert_eq!(by_name("/video.cgi"), None);
        assert_eq!(by_name("/"), None);
    }

    #[test]
    fn a_streams_kind_from_its_content_type() {
        assert_eq!(by_content_type("multipart/x-mixed-replace; boundary=x"), Some(WebStreamKind::Mjpeg));
        assert_eq!(by_content_type("application/vnd.apple.mpegURL"), Some(WebStreamKind::Hls));
        assert_eq!(by_content_type("text/html; charset=utf-8"), None);
        assert!(not_video("text/html; charset=utf-8").message.contains("web page"));
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-"), Some((0, None)));
        assert_eq!(parse_range("bytes=5-9"), Some((5, Some(9))));
        assert_eq!(parse_range("bytes=9-5"), None);
        assert_eq!(parse_range("bytes=-5"), None);
    }
}
