//! The relay's "Web browser" endpoint: MCS's own page (a WebAssembly build, given by the app with
//! [`super::Relay::set_page`]) over HTTP, and the page's MAVLink over a WebSocket. Behind that
//! socket a browser is a ground station like any other: `lib.rs` decides what it may send.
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
//! **Encrypted** (`certificate.rs`, `wire.rs`) when the endpoint is open to the network: HTTPS only,
//! and plain HTTP is sent there. For this PC only it is plain HTTP, which never leaves the PC.
//!
//! Requests are parsed by httparse, WebSocket frames by tungstenite; the limits are here.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use mcs_vehicle::page_link::Said;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::frame::coding::{Control, Data, OpCode};
use tungstenite::protocol::frame::{Frame, FrameSocket};

use super::Gives;
use super::certificate::{self, Certificate};
use super::wire::{Wire, waits};

/// Connections served at once, by an endpoint: a page takes four while it loads.
pub(super) const MAX_CONNECTIONS: usize = 32;
/// A request (its head and a form) larger than this is refused.
const MAX_REQUEST: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;
/// For a request to arrive, and for a file while none of it is taken.
const PATIENCE: Duration = Duration::from_secs(10);
/// Of a file, written at once.
const PIECE: usize = 16 * 1024;
/// Of a page's WebSocket message: MAVLink frames are 280 bytes at most.
const MAX_FRAME: usize = 64 * 1024;
const MAX_SESSIONS: usize = 16;
/// Wrong codes in a row before there is a new one, and none is taken for [`REST`].
const TRIES: u32 = 5;
const REST: Duration = Duration::from_secs(30);

// ------------------------------------------------------------------ the endpoint

/// What a web browser endpoint has besides its port.
pub(super) struct Web {
    pairing: Pairing,
    /// None: plain HTTP.
    certificate: Option<Certificate>,
}

impl Web {
    /// `folder`: where the certificate is kept. Never plain HTTP when it was to be encrypted.
    pub fn open(encrypted: bool, folder: Option<&Path>) -> io::Result<Self> {
        let certificate = || certificate::load_or_make(folder).map_err(|e| io::Error::other(format!("no certificate for HTTPS could be made: {e}")));
        Ok(Self {
            pairing: Pairing::new()?,
            certificate: encrypted.then(certificate).transpose()?,
        })
    }

    pub fn code(&self) -> String {
        self.pairing.code()
    }

    /// Of its certificate.
    pub fn fingerprint(&self) -> Option<String> {
        self.certificate.as_ref().map(|c| c.fingerprint.clone())
    }

    pub fn forget(&self, ip: IpAddr) {
        self.pairing.forget(ip);
    }

    /// The connection of a browser. None: it is dealt with.
    pub fn accept(&self, tcp: TcpStream, stopping: impl Fn() -> bool) -> io::Result<Option<Wire>> {
        let Some(certificate) = &self.certificate else {
            return Ok(Some(Wire::plain(tcp)));
        };
        let end = Instant::now() + PATIENCE;
        let mut first = [0];
        loop {
            match tcp.peek(&mut first) {
                Ok(0) => return Ok(None),
                Ok(_) => break,
                Err(e) if waits(&e) && !stopping() && Instant::now() < end => {}
                Err(e) => return Err(e),
            }
        }
        // How every TLS connection starts.
        if first == [0x16] {
            return Wire::encrypted(tcp, certificate.config.clone()).map(Some);
        }
        // Typed without "https://".
        let mut wire = Wire::plain(tcp);
        let request = Request::read(&mut wire, &stopping).filter(|r| r.method == "GET");
        let to = request.and_then(|r| Some(format!("https://{}{}", r.header("host")?, r.path)));
        match to {
            Some(to) => {
                let mut a = Answer::new("307 Temporary Redirect", "text/plain", b"");
                a.headers.push(("Location", to));
                a.send(&mut wire, &stopping)?;
            }
            None => Answer::new("400 Bad Request", "text/plain", b"400 Bad Request\n").send(&mut wire, &stopping)?,
        }
        Ok(None)
    }
}

// ------------------------------------------------------------------ pairing

/// Who may have the page.
struct Pairing(Mutex<State>);

struct State {
    code: String,
    wrong: u32,
    rests_until: Option<Instant>,
    sessions: Vec<(String, IpAddr)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Paired {
    /// The new session.
    Yes(String),
    No,
    /// Too many wrong ones: there is a new code.
    NewCode,
    /// None is taken now.
    Resting,
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes)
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

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    /// None: it isn't one, is too large, or didn't come in time.
    pub fn read(wire: &mut Wire, stopping: impl Fn() -> bool) -> Option<Self> {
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
            match wire.read(&mut buf) {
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
        let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
        let mut head = httparse::Request::new(&mut headers);
        let httparse::Status::Complete(end) = head.parse(raw).ok()? else {
            return Some(None);
        };
        let target = head.path.filter(|t| t.starts_with('/'))?;
        let mut r = Self {
            method: head.method?.into(),
            path: target.split('?').next().unwrap_or("/").into(),
            headers: Vec::new(),
            body: Vec::new(),
        };
        for h in head.headers.iter() {
            r.headers.push((h.name.to_ascii_lowercase(), std::str::from_utf8(h.value).ok()?.trim().into()));
        }
        // No browser sends these a form in pieces.
        if r.header("transfer-encoding").is_some() {
            return None;
        }
        let length = match r.header("content-length") {
            Some(n) => n.parse::<usize>().ok().filter(|n| *n <= MAX_REQUEST)?,
            None => 0,
        };
        let Some(body) = raw.get(end..end + length) else {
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
    fn is_from_own_page(&self, encrypted: bool) -> bool {
        let scheme = if encrypted { "https://" } else { "http://" };
        match (self.header("origin"), self.header("host")) {
            (Some(o), Some(h)) => o.strip_prefix(scheme) == Some(h),
            _ => false,
        }
    }

    /// Browsers take brotli only over HTTPS, and most from this PC too.
    fn takes_brotli(&self) -> bool {
        self.header("accept-encoding").is_some_and(|all| {
            all.split(',').any(|one| {
                let (name, q) = one.split_once(';').unwrap_or((one, ""));
                let q = q
                    .trim()
                    .strip_prefix(['q', 'Q'])
                    .and_then(|q| q.strip_prefix('='))
                    .and_then(|q| q.parse::<f32>().ok());
                name.trim().eq_ignore_ascii_case("br") && q != Some(0.0)
            })
        })
    }

    /// The code in the pairing form.
    fn code(&self) -> String {
        let form = String::from_utf8_lossy(&self.body);
        let typed = form.split('&').find_map(|p| p.strip_prefix("code=")).unwrap_or_default();
        typed.chars().filter(char::is_ascii_digit).collect()
    }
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
    fn send(&self, wire: &mut Wire, stopping: impl Fn() -> bool) -> io::Result<()> {
        let head = self.head();
        for mut left in [head.as_bytes(), self.body] {
            let mut taken = Instant::now();
            while !left.is_empty() {
                if stopping() || taken.elapsed() > PATIENCE {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                match wire.write(left.get(..PIECE).unwrap_or(left)) {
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
        // Encrypted, the last of it may still wait.
        let last = Instant::now();
        while let Err(e) = wire.flush() {
            if !waits(&e) || stopping() || last.elapsed() > PATIENCE {
                return Err(e);
            }
        }
        wire.end();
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

const ASK: &str = include_str!("web.html");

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

/// Answer one request of the browser at `from`; `port`: the endpoint's.
pub(super) fn serve(wire: &mut Wire, from: SocketAddr, port: u16, web: &Web, gives: &Gives, stopping: impl Fn() -> bool) -> io::Result<Served> {
    const HTML: &str = "text/html; charset=utf-8";
    let Some(r) = Request::read(wire, &stopping) else {
        Answer::new("400 Bad Request", "text/plain", b"400 Bad Request\n").send(wire, &stopping)?;
        return Ok(Served::Done);
    };
    // Cookies are the host's, not the port's: two endpoints each have their own.
    // "__Host-": a browser takes it from nobody but this host, encrypted.
    let (prefix, secure) = if wire.is_encrypted() { ("__Host-", " Secure;") } else { ("", "") };
    let cookie = format!("{prefix}mcs-relay-{port}");
    let pairing = &web.pairing;
    let own = r.is_from_own_page(wire.is_encrypted());
    let paired = r.cookie(&cookie).is_some_and(|t| pairing.knows(t, from.ip()));
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/link") => {
            let key = r.header("sec-websocket-key").filter(|_| own);
            let Some(key) = key else {
                Answer::new("403 Forbidden", "text/plain", b"403 Forbidden\n").send(wire, &stopping)?;
                return Ok(Served::Done);
            };
            let accept = derive_accept_key(key.as_bytes());
            let head = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
            wire.write_all(head.as_bytes())?;
            if paired {
                return Ok(Served::Link);
            }
            // A page can't see why a socket was refused, so it is opened to say it.
            say_last(wire, Said::Unpaired)?;
        }
        ("POST", "/pair") if own => {
            let (status, note, served) = match pairing.try_code(&r.code(), from.ip())? {
                Paired::Yes(token) => {
                    let mut a = Answer::new("303 See Other", HTML, b"");
                    a.headers.push(("Location", "/".into()));
                    a.headers
                        .push(("Set-Cookie", format!("{cookie}={token}; Path=/;{secure} HttpOnly; SameSite=Strict")));
                    a.send(wire, &stopping)?;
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
            Answer::new(status, HTML, ask(note).as_bytes()).send(wire, &stopping)?;
            return Ok(served);
        }
        ("GET", "/") if !paired => Answer::new("200 OK", HTML, ask("").as_bytes()).send(wire, &stopping)?,
        ("GET", path) if paired && path.starts_with("/param-docs/") => {
            let of = path.trim_start_matches("/param-docs/").parse().ok();
            match gives.param_docs.as_ref().zip(of).and_then(|(f, sysid)| f(sysid)) {
                Some(docs) => Answer::new("200 OK", "application/json", &docs).send(wire, &stopping)?,
                None => Answer::new("404 Not Found", "text/plain", b"404 Not Found\n").send(wire, &stopping)?,
            }
        }
        ("GET", path) if paired => {
            let name = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
            match gives.page.iter().find(|f| f.name == name) {
                Some(f) => {
                    let mut clear = Vec::new();
                    let packed = r.takes_brotli();
                    if !packed {
                        brotli_decompressor::BrotliDecompress(&mut &*f.br, &mut clear)?;
                    }
                    let mut a = Answer::new("200 OK", content_type(name), if packed { f.br } else { &clear });
                    a.headers.push(("Vary", "Accept-Encoding".into()));
                    if packed {
                        a.headers.push(("Content-Encoding", "br".into()));
                    }
                    // Named by their content (scripts/build-web.mjs).
                    if name.starts_with("mcs-") {
                        a.headers.retain(|h| h.0 != "Cache-Control");
                        a.headers.push(("Cache-Control", "private, max-age=31536000, immutable".into()));
                    }
                    a.send(wire, &stopping)?;
                }
                None if gives.page.is_empty() => {
                    Answer::new("503 Service Unavailable", "text/plain", b"This MCS was built without its page for browsers.\n").send(wire, &stopping)?;
                }
                None => Answer::new("404 Not Found", "text/plain", b"404 Not Found\n").send(wire, &stopping)?,
            }
        }
        ("GET" | "POST", _) => Answer::new("403 Forbidden", "text/plain", b"403 Forbidden\n").send(wire, &stopping)?,
        _ => Answer::new("405 Method Not Allowed", "text/plain", b"405 Method Not Allowed\n").send(wire, &stopping)?,
    }
    Ok(Served::Done)
}

// ------------------------------------------------------------------ WebSocket (RFC 6455)

fn frame(kind: OpCode, bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    Frame::message(bytes, kind, true).format(&mut out).map_err(of_socket)?;
    Ok(out)
}

fn said_frame(said: Said) -> io::Result<Vec<u8>> {
    frame(OpCode::Data(Data::Text), serde_json::to_vec(&said)?)
}

fn of_socket(e: tungstenite::Error) -> io::Error {
    match e {
        tungstenite::Error::Io(e) => e,
        // Not what a browser sends: it is let go.
        e => io::Error::new(io::ErrorKind::ConnectionAborted, e),
    }
}

pub(super) fn say_last(wire: &mut Wire, said: Said) -> io::Result<()> {
    wire.write_all(&said_frame(said)?)?;
    wire.write_all(&frame(OpCode::Control(Control::Close), Vec::new())?)?;
    wire.end();
    Ok(())
}

/// Where what a page is sent goes.
pub(super) struct Socket(Mutex<Wire>, TcpStream);

impl Socket {
    pub fn of(wire: &Wire) -> io::Result<Self> {
        Ok(Self(Mutex::new(wire.try_clone()?), wire.closer()?))
    }

    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).write_all(bytes)
    }

    pub fn mavlink(&self, bytes: &[u8]) -> io::Result<()> {
        self.write(&frame(OpCode::Data(Data::Binary), bytes.to_vec())?)
    }

    pub fn say(&self, said: Said) -> io::Result<()> {
        self.write(&said_frame(said)?)
    }

    /// At once, even while another thread writes.
    pub fn close(&self) {
        let _ = self.1.shutdown(Shutdown::Both);
    }
}

/// The MAVLink in a page's messages, as one stream of bytes.
pub(super) struct Bytes<R = Wire> {
    socket: FrameSocket<R>,
    clear: io::Cursor<Vec<u8>>,
}

impl<R: Read> Bytes<R> {
    pub fn of(wire: R) -> Self {
        Self {
            socket: FrameSocket::new(wire),
            clear: io::Cursor::default(),
        }
    }
}

impl<R: Read> Read for Bytes<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            let n = self.clear.read(out)?;
            if n > 0 {
                return Ok(n);
            }
            let Some(frame) = self.socket.read(Some(MAX_FRAME)).map_err(of_socket)? else {
                return Ok(0);
            };
            // A browser masks all it sends.
            let mask = frame.header().mask.ok_or(io::ErrorKind::ConnectionAborted)?;
            match frame.header().opcode {
                OpCode::Control(Control::Close) => return Ok(0),
                // Continue: a message goes on. Browsers send no pings.
                OpCode::Data(Data::Continue | Data::Binary) => {
                    let clear = frame.payload().iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m).collect();
                    self.clear = io::Cursor::new(clear);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives `1` bytes at a time, and between them nothing yet.
    struct Slowly(Vec<u8>, usize, bool);

    impl Read for Slowly {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.2 = !self.2;
            if self.2 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let n = self.1.min(self.0.len()).min(out.len());
            for (o, b) in out.iter_mut().zip(self.0.drain(..n)) {
                *o = b;
            }
            Ok(n)
        }
    }

    fn all_of(raw: Vec<u8>, at_once: usize) -> io::Result<Vec<u8>> {
        let mut b = Bytes::of(Slowly(raw, at_once, false));
        let (mut got, mut buf) = (Vec::new(), [0; 100]);
        loop {
            match b.read(&mut buf) {
                Ok(0) => return Ok(got),
                Ok(n) => got.extend_from_slice(&buf[..n]),
                Err(e) if waits(&e) => {}
                Err(e) => return Err(e),
            }
        }
    }

    #[test]
    fn messages_come_whole_and_masked_or_not_at_all() {
        let masked = |kind: Data, p: &[u8]| {
            let mut f = Frame::message(p.to_vec(), OpCode::Data(kind), true);
            f.header_mut().mask = Some([1, 2, 3, 4]);
            let mut out = Vec::new();
            f.format(&mut out).unwrap();
            out
        };
        let sent: Vec<u8> = (0..5000).map(|i| i as u8).collect();
        let parts = [&sent[..0], &sent[..5], &sent[5..130], &sent[130..256], &sent[256..]];
        let raw: Vec<u8> = parts
            .iter()
            .flat_map(|p| [masked(Data::Text, b"no MAVLink"), masked(Data::Binary, p)].concat())
            .collect();
        for at_once in [1, 3, 300, 100_000] {
            assert_eq!(all_of(raw.clone(), at_once).unwrap(), sent, "{at_once}");
        }
        assert!(all_of(frame(OpCode::Data(Data::Binary), b"not masked".to_vec()).unwrap(), 9).is_err());
        assert!(all_of(vec![0x82, 0xff, 0, 0, 0, 0, 9, 0, 0, 0, 1, 1, 1, 1], 99).is_err(), "far too long");
        let huge = masked(Data::Binary, &vec![0; MAX_FRAME + 1]);
        assert!(all_of(huge, 9000).is_err());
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
        assert!(r.is_from_own_page(false) && !r.is_from_own_page(true));
        let other = String::from_utf8_lossy(raw).replace("Origin: http://127.0.0.1:9", "Origin: http://bad.example");
        assert!(!Request::parse(other.as_bytes()).unwrap().unwrap().is_from_own_page(false));
        assert!(Request::parse(b"hello\r\n\r\n").is_none());
        assert!(Request::parse(b"POST /pair HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n").is_none());
        let takes = |v: &str| {
            let raw = format!("GET / HTTP/1.1\r\nAccept-Encoding: {v}\r\n\r\n");
            Request::parse(raw.as_bytes()).unwrap().unwrap().takes_brotli()
        };
        assert!(takes("gzip, deflate, br, zstd") && takes("br;q=0.5"));
        assert!(!takes("gzip, deflate") && !takes("gzip, br;q=0") && !takes("br;Q=0"));
        assert!(Request::parse(b"GET / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n").is_none());
    }
}
