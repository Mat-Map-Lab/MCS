//! The relay's "Web browser" endpoint: MCS's own page (a WebAssembly build, given by the app with
//! [`super::Relay::set_page`]) over HTTP, and the page's MAVLink over a WebSocket. Behind that
//! socket a browser is a ground station like any other: `relay.rs` decides what it may send.
//!
//! * **Pairing:** the page is only given to a browser that typed the code shown on SETTINGS > GCS
//!   Relay. Its session is a cookie scripts can't read, good for the address it was paired from,
//!   until the endpoint opens again or the user disconnects it.
//! * **`/link`** (WebSocket): binary messages are MAVLink; MCS's text messages are a [`Said`], first
//!   of all and then each second, so that the page notices a PC that is gone.
//! * **`/param-docs/<system id>`**: ArduPilot's descriptions of that vehicle's parameters, from the
//!   PC's copy ([`super::Relay::set_param_docs`]): the page asks nobody else for anything.
//! * Its system id is chosen here and put on all it sends: two browsers never share one.
//!
//! Plain HTTP (#188): everything but the cookie's secrecy from scripts can be read on the way.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::RelayAccess;

/// A file of the page, gzipped.
#[derive(Debug, Clone, Copy)]
pub struct PageFile {
    pub name: &'static str,
    pub gz: &'static [u8],
}

/// What MCS tells a page on its link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Said {
    /// It isn't paired (any more): the link ends.
    Unpaired,
    /// Every system id is taken: the link ends.
    Full,
    Station {
        /// What the page sends as.
        sysid: u8,
        access: RelayAccess,
        /// Another one: the PC's link changed, and with it perhaps the vehicle.
        epoch: u64,
    },
}

/// Connections served at once, by an endpoint: a page takes four while it loads.
pub(super) const MAX_CONNECTIONS: usize = 32;
/// A request (its head and a form) larger than this is refused.
const MAX_REQUEST: usize = 16 * 1024;
/// For a request to arrive, and for a file while none of it is taken.
const PATIENCE: Duration = Duration::from_secs(10);
/// Of a page's WebSocket message: MAVLink frames are 280 bytes at most.
const MAX_FRAME: usize = 64 * 1024;
const MAX_SESSIONS: usize = 16;
/// Wrong codes in a row before there is a new one, and none is taken for [`REST`].
const TRIES: u32 = 5;
const REST: Duration = Duration::from_secs(30);

// ------------------------------------------------------------------ pairing

/// Who may have the page.
pub(super) struct Pairing(Mutex<State>);

struct State {
    code: String,
    wrong: u32,
    rests_until: Option<Instant>,
    sessions: Vec<(String, IpAddr)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Paired {
    /// The new session.
    Yes(String),
    No,
    /// Too many wrong ones: there is a new code.
    NewCode,
    /// None is taken now.
    Resting,
}

#[cfg(not(target_arch = "wasm32"))]
fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes)
}

/// A page serves none.
#[cfg(target_arch = "wasm32")]
fn random<const N: usize>() -> io::Result<[u8; N]> {
    Err(io::ErrorKind::Unsupported.into())
}

fn new_code() -> io::Result<String> {
    Ok(format!("{:06}", u64::from_le_bytes(random()?) % 1_000_000))
}

impl Pairing {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Mutex::new(State {
            code: new_code()?,
            wrong: 0,
            rests_until: None,
            sessions: Vec::new(),
        })))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn code(&self) -> String {
        self.state().code.clone()
    }

    pub fn try_code(&self, typed: &str, from: IpAddr) -> io::Result<Paired> {
        let mut s = self.state();
        if s.rests_until.is_some_and(|t| Instant::now() < t) {
            return Ok(Paired::Resting);
        }
        if typed != s.code {
            s.wrong += 1;
            if s.wrong < TRIES {
                return Ok(Paired::No);
            }
            s.code = new_code()?;
            s.wrong = 0;
            s.rests_until = Some(Instant::now() + REST);
            return Ok(Paired::NewCode);
        }
        let token: String = random::<16>()?.iter().map(|b| format!("{b:02x}")).collect();
        s.wrong = 0;
        if s.sessions.len() >= MAX_SESSIONS {
            s.sessions.remove(0);
        }
        s.sessions.push((token.clone(), from));
        Ok(Paired::Yes(token))
    }

    pub fn knows(&self, token: &str, from: IpAddr) -> bool {
        self.state().sessions.iter().any(|(t, ip)| t == token && *ip == from)
    }

    /// All its sessions end.
    pub fn forget(&self, ip: IpAddr) {
        self.state().sessions.retain(|s| s.1 != ip);
    }
}

// ------------------------------------------------------------------ HTTP

pub(super) struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    /// None: it isn't one, is too large, or didn't come in time.
    pub fn read(tcp: &mut TcpStream, stopping: impl Fn() -> bool) -> Option<Self> {
        let end = Instant::now() + PATIENCE;
        let mut raw = Vec::new();
        let mut buf = [0_u8; 2048];
        loop {
            if let Some(r) = Self::parse(&raw)? {
                return Some(r);
            }
            if raw.len() > MAX_REQUEST || stopping() || Instant::now() > end {
                return None;
            }
            match tcp.read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => raw.extend_from_slice(buf.get(..n)?),
                Err(e) if waits(&e) => {}
                Err(_) => return None,
            }
        }
    }

    /// Some(None): there is more to come.
    #[allow(clippy::option_option)]
    fn parse(raw: &[u8]) -> Option<Option<Self>> {
        let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
            return Some(None);
        };
        let head = std::str::from_utf8(raw.get(..end)?).ok()?;
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target, version) = (first.next()?, first.next()?, first.next()?);
        if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
            return None;
        }
        let headers: Vec<_> = lines
            .map(|l| l.split_once(':').map(|(n, v)| (n.to_ascii_lowercase(), v.trim().to_string())))
            .collect::<Option<_>>()?;
        let mut r = Self {
            method: method.into(),
            path: target.split('?').next().unwrap_or("/").into(),
            headers,
            body: Vec::new(),
        };
        let length = match r.header("content-length") {
            Some(n) => n.parse::<usize>().ok().filter(|n| *n <= MAX_REQUEST)?,
            None => 0,
        };
        let Some(body) = raw.get(end + 4..end + 4 + length) else {
            return Some(None);
        };
        r.body = body.to_vec();
        Some(Some(r))
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn cookie(&self, name: &str) -> Option<&str> {
        let all = self.header("cookie")?.split(';');
        all.filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v)
    }

    /// Sent by a page of this endpoint, not by another website open in the same browser.
    fn is_from_own_page(&self) -> bool {
        match (self.header("origin"), self.header("host")) {
            (Some(o), Some(h)) => o.strip_prefix("http://") == Some(h),
            _ => false,
        }
    }

    /// The code in the pairing form.
    fn code(&self) -> String {
        let form = String::from_utf8_lossy(&self.body);
        let typed = form.split('&').find_map(|p| p.strip_prefix("code=")).unwrap_or_default();
        typed.chars().filter(char::is_ascii_digit).collect()
    }
}

fn waits(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
}

struct Answer<'a> {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: &'a [u8],
}

impl<'a> Answer<'a> {
    fn new(status: &'static str, content_type: &'static str, body: &'a [u8]) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", content_type.into()), ("Cache-Control", "no-store".into())],
            body,
        }
    }

    fn head(&self) -> String {
        let mut out = format!("HTTP/1.1 {}\r\n", self.status);
        for (n, v) in &self.headers {
            out.push_str(&format!("{n}: {v}\r\n"));
        }
        // Never inside another website's page: a click there could be meant for this one.
        out.push_str(&format!(
            "Content-Length: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: same-origin\r\nConnection: close\r\n\r\n",
            self.body.len()
        ));
        out
    }

    /// A slow network takes a file in many pieces: it goes on while some of it is taken.
    fn send(&self, tcp: &mut TcpStream, stopping: impl Fn() -> bool) -> io::Result<()> {
        let head = self.head();
        for mut left in [head.as_bytes(), self.body] {
            let mut taken = Instant::now();
            while !left.is_empty() {
                if stopping() || taken.elapsed() > PATIENCE {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                match tcp.write(left.get(..64 * 1024).unwrap_or(left)) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => {
                        left = left.get(n..).unwrap_or_default();
                        taken = Instant::now();
                    }
                    Err(e) if waits(&e) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        // Closed with unread input, Windows would take back what was sent.
        let _ = tcp.shutdown(Shutdown::Write);
        Ok(())
    }
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        // Compiled while it arrives only with exactly this.
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        _ => "text/plain; charset=utf-8",
    }
}

const ASK: &str = include_str!("relay_web.html");

fn ask(note: &str) -> String {
    ASK.replace("{{note}}", note)
}

/// What a request came to.
pub(super) enum Served {
    Done,
    /// A paired page's socket, open for its messages.
    Link,
    /// Wrong codes made a new one: the user is told.
    NewCode,
    Paired,
}

/// The descriptions of a vehicle's parameters, as JSON for the page; None: the PC has none.
pub type ParamDocs = std::sync::Arc<dyn Fn(u8) -> Option<Vec<u8>> + Send + Sync>;

/// What a paired browser can get.
#[derive(Clone, Default)]
pub(super) struct Gives {
    pub page: &'static [PageFile],
    pub param_docs: Option<ParamDocs>,
}

/// Answer one request of the browser at `from`; `port`: the endpoint's.
pub(super) fn serve(tcp: &mut TcpStream, from: SocketAddr, port: u16, pairing: &Pairing, gives: &Gives, stopping: impl Fn() -> bool) -> io::Result<Served> {
    const HTML: &str = "text/html; charset=utf-8";
    let Some(r) = Request::read(tcp, &stopping) else {
        Answer::new("400 Bad Request", "text/plain", b"400 Bad Request\n").send(tcp, &stopping)?;
        return Ok(Served::Done);
    };
    // Cookies are the host's, not the port's: two endpoints each have their own.
    let cookie = format!("mcs-relay-{port}");
    let paired = r.cookie(&cookie).is_some_and(|t| pairing.knows(t, from.ip()));
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/link") => {
            let key = r.header("sec-websocket-key").filter(|_| r.is_from_own_page());
            let Some(key) = key else {
                Answer::new("403 Forbidden", "text/plain", b"403 Forbidden\n").send(tcp, &stopping)?;
                return Ok(Served::Done);
            };
            let accept = accept_key(key);
            let head = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
            tcp.write_all(head.as_bytes())?;
            if paired {
                return Ok(Served::Link);
            }
            // A page can't see why a socket was refused, so it is opened to say it.
            say_last(tcp, Said::Unpaired)?;
        }
        ("POST", "/pair") if r.is_from_own_page() => {
            let (status, note, served) = match pairing.try_code(&r.code(), from.ip())? {
                Paired::Yes(token) => {
                    let mut a = Answer::new("303 See Other", HTML, b"");
                    a.headers.push(("Location", "/".into()));
                    a.headers.push(("Set-Cookie", format!("{cookie}={token}; Path=/; HttpOnly; SameSite=Strict")));
                    a.send(tcp, &stopping)?;
                    return Ok(Served::Paired);
                }
                Paired::No => ("403 Forbidden", "That is not the code.", Served::Done),
                Paired::NewCode => (
                    "403 Forbidden",
                    "Too many wrong codes: MCS shows a new one. Wait half a minute.",
                    Served::NewCode,
                ),
                Paired::Resting => (
                    "429 Too Many Requests",
                    "Too many wrong codes. Wait half a minute, then type the new one.",
                    Served::Done,
                ),
            };
            Answer::new(status, HTML, ask(note).as_bytes()).send(tcp, &stopping)?;
            return Ok(served);
        }
        ("GET", "/") if !paired => Answer::new("200 OK", HTML, ask("").as_bytes()).send(tcp, &stopping)?,
        ("GET", path) if paired && path.starts_with("/param-docs/") => {
            let of = path.trim_start_matches("/param-docs/").parse().ok();
            match gives.param_docs.as_ref().zip(of).and_then(|(f, sysid)| f(sysid)) {
                Some(docs) => Answer::new("200 OK", "application/json", &docs).send(tcp, &stopping)?,
                None => Answer::new("404 Not Found", "text/plain", b"404 Not Found\n").send(tcp, &stopping)?,
            }
        }
        ("GET", path) if paired => {
            let name = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
            match gives.page.iter().find(|f| f.name == name) {
                Some(f) => {
                    let mut a = Answer::new("200 OK", content_type(name), f.gz);
                    a.headers.push(("Content-Encoding", "gzip".into()));
                    // Named by their content (scripts/build-web.mjs).
                    if name.starts_with("mcs-") {
                        a.headers.retain(|h| h.0 != "Cache-Control");
                        a.headers.push(("Cache-Control", "private, max-age=31536000, immutable".into()));
                    }
                    a.send(tcp, &stopping)?;
                }
                None if gives.page.is_empty() => {
                    Answer::new("503 Service Unavailable", "text/plain", b"This MCS was built without its page for browsers.\n").send(tcp, &stopping)?;
                }
                None => Answer::new("404 Not Found", "text/plain", b"404 Not Found\n").send(tcp, &stopping)?,
            }
        }
        ("GET" | "POST", _) => Answer::new("403 Forbidden", "text/plain", b"403 Forbidden\n").send(tcp, &stopping)?,
        _ => Answer::new("405 Method Not Allowed", "text/plain", b"405 Method Not Allowed\n").send(tcp, &stopping)?,
    }
    Ok(Served::Done)
}

// ------------------------------------------------------------------ WebSocket (RFC 6455)

const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;

/// A whole message of MCS's.
fn frame(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 4);
    out.push(0x80 | kind);
    match u16::try_from(bytes.len()) {
        Ok(n) if n < 126 => out.push(n as u8),
        Ok(n) => {
            out.push(126);
            out.extend_from_slice(&n.to_be_bytes());
        }
        Err(_) => {
            out.push(127);
            out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(bytes);
    out
}

pub(super) fn mavlink_frame(bytes: &[u8]) -> Vec<u8> {
    frame(BINARY, bytes)
}

pub(super) fn said_frame(said: Said) -> Vec<u8> {
    frame(TEXT, serde_json::to_string(&said).unwrap_or_default().as_bytes())
}

pub(super) fn say_last(tcp: &mut TcpStream, said: Said) -> io::Result<()> {
    tcp.write_all(&said_frame(said))?;
    tcp.write_all(&frame(CLOSE, &[]))?;
    let _ = tcp.shutdown(Shutdown::Write);
    Ok(())
}

/// Takes the first frame out of `raw`, if all of it is there: its kind and what is in it.
fn take_frame(raw: &mut Vec<u8>) -> io::Result<Option<(u8, Vec<u8>)>> {
    let bad = || io::Error::from(io::ErrorKind::ConnectionAborted);
    let [first, second, rest @ ..] = raw.as_slice() else { return Ok(None) };
    // A browser masks all it sends.
    if second & 0x80 == 0 {
        return Err(bad());
    }
    let (length, rest) = match (second & 0x7f, rest) {
        (126, [a, b, rest @ ..]) => (usize::from(u16::from_be_bytes([*a, *b])), rest),
        (126, _) => return Ok(None),
        (127, _) => return Err(bad()),
        (n, rest) => (usize::from(n), rest),
    };
    if length > MAX_FRAME {
        return Err(bad());
    }
    let Some((mask, rest)) = rest.split_at_checked(4) else { return Ok(None) };
    let Some(payload) = rest.get(..length) else { return Ok(None) };
    let clear = payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m).collect();
    let found = (first & 0x0f, clear);
    let used = raw.len() - rest.len() + length;
    raw.drain(..used);
    Ok(Some(found))
}

/// The MAVLink in a page's messages, as one stream of bytes.
pub(super) struct Bytes {
    tcp: TcpStream,
    raw: Vec<u8>,
    clear: io::Cursor<Vec<u8>>,
}

impl Bytes {
    pub fn of(tcp: TcpStream) -> Self {
        Self {
            tcp,
            raw: Vec::new(),
            clear: io::Cursor::default(),
        }
    }
}

impl Read for Bytes {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            let n = self.clear.read(out)?;
            if n > 0 {
                return Ok(n);
            }
            match take_frame(&mut self.raw)? {
                Some((CLOSE, _)) => return Ok(0),
                // 0: a message goes on. Browsers send no pings.
                Some((0 | BINARY, bytes)) => self.clear = io::Cursor::new(bytes),
                Some(_) => {}
                None => {
                    let mut buf = [0_u8; 4096];
                    let n = self.tcp.read(&mut buf)?;
                    if n == 0 {
                        return Ok(0);
                    }
                    self.raw.extend_from_slice(buf.get(..n).unwrap_or_default());
                }
            }
        }
    }
}

/// `Sec-WebSocket-Accept`: only shows that this is a WebSocket server, it protects nothing.
fn accept_key(key: &str) -> String {
    base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = (0..3).fold(0_usize, |n, i| (n << 8) | three.get(i).copied().map_or(0, usize::from));
        for i in 0..4 {
            let digit = DIGITS.get((n >> (18 - 6 * i)) & 63).copied().unwrap_or(b'=');
            out.push(if i <= three.len() { char::from(digit) } else { '=' });
        }
    }
    out
}

/// FIPS 180-4, 6.1.
fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut data = bytes.to_vec();
    data.push(0x80);
    data.resize((bytes.len() + 9).next_multiple_of(64) - 8, 0);
    data.extend_from_slice(&(bytes.len() as u64 * 8).to_be_bytes());
    let mut h: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    for block in data.as_chunks::<64>().0 {
        let mut w: Vec<u32> = block.as_chunks::<4>().0.iter().map(|b| u32::from_be_bytes(*b)).collect();
        for i in 16..80 {
            let at = |back: usize| w.get(i - back).copied().unwrap_or_default();
            w.push((at(3) ^ at(8) ^ at(14) ^ at(16)).rotate_left(1));
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a82_7999),
                20..40 => (b ^ c ^ d, 0x6ed9_eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6_u32),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (h, n) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(n);
        }
    }
    let mut out = [0; 20];
    for (o, b) in out.iter_mut().zip(h.iter().flat_map(|n| n.to_be_bytes())) {
        *o = b;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handshake_of_the_standard() {
        // FIPS 180-4's examples, one block and two; RFC 6455, 1.3.
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        let two = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(&sha1(two)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn frames_come_whole_and_masked_or_not_at_all() {
        let masked = |kind: u8, p: &[u8]| {
            let mask = [1, 2, 3, 4];
            let mut f = frame(kind, p);
            f[1] |= 0x80;
            let at = f.len() - p.len();
            for (i, b) in f[at..].iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
            f.splice(at..at, mask);
            f
        };
        for n in [0, 5, 125, 126, 300, 5000] {
            let sent: Vec<u8> = (0..n).map(|i| i as u8).collect();
            let all = masked(BINARY, &sent);
            for cut in [0, 1, 2, 3, 5, all.len() - 1] {
                assert!(take_frame(&mut all[..cut.min(all.len() - 1)].to_vec()).unwrap().is_none(), "{n} {cut}");
            }
            let mut two = [all.clone(), all].concat();
            assert_eq!(take_frame(&mut two).unwrap(), Some((BINARY, sent.clone())));
            assert_eq!(take_frame(&mut two).unwrap(), Some((BINARY, sent)));
            assert!(two.is_empty());
        }
        assert!(take_frame(&mut frame(BINARY, b"not masked")).is_err());
        assert!(take_frame(&mut vec![0x82, 0xff, 0, 0, 0, 0, 9, 0, 0, 0]).is_err(), "far too long");
    }

    #[test]
    fn five_wrong_codes_make_a_new_one_and_a_rest() {
        let p = Pairing::new().unwrap();
        let (me, other) = (IpAddr::from([127, 0, 0, 1]), IpAddr::from([127, 0, 0, 2]));
        let code = p.code();
        assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
        for _ in 1..TRIES {
            assert_eq!(p.try_code("x", me).unwrap(), Paired::No);
        }
        let Paired::Yes(token) = p.try_code(&code, me).unwrap() else {
            panic!("the right code")
        };
        assert!(p.knows(&token, me) && !p.knows(&token, other) && !p.knows("", me));
        for _ in 1..TRIES {
            assert_eq!(p.try_code("x", me).unwrap(), Paired::No, "counted from the start again");
        }
        assert_eq!(p.try_code("x", me).unwrap(), Paired::NewCode);
        assert_eq!(p.try_code(&p.code(), me).unwrap(), Paired::Resting);
        assert!(p.knows(&token, me), "who is paired stays");
        p.forget(me);
        assert!(!p.knows(&token, me));
    }

    #[test]
    fn requests_as_they_arrive() {
        let raw = b"POST /pair?x=1 HTTP/1.1\r\nHost: 127.0.0.1:9\r\nOrigin: http://127.0.0.1:9\r\nCookie: a=b; mcs-relay-9=tok\r\nContent-Length: 11\r\n\r\ncode=123456";
        assert!(Request::parse(&raw[..40]).unwrap().is_none());
        assert!(Request::parse(&raw[..raw.len() - 1]).unwrap().is_none());
        let r = Request::parse(raw).unwrap().unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.code().as_str()), ("POST", "/pair", "123456"));
        assert_eq!(r.cookie("mcs-relay-9"), Some("tok"));
        assert!(r.is_from_own_page());
        let other = String::from_utf8_lossy(raw).replace("Origin: http://127.0.0.1:9", "Origin: http://bad.example");
        assert!(!Request::parse(other.as_bytes()).unwrap().unwrap().is_from_own_page());
        assert!(Request::parse(b"hello\r\n\r\n").is_none());
        assert!(Request::parse(b"GET / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n").is_none());
    }
}
