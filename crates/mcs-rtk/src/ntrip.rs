//! An NTRIP client: RTK corrections from a caster on the internet, through MCS's one gate
//! (`mcs_net::connect_tcp`, service `NtripCasters`).
//!
//! The protocol, from BKG's Ntrip 1.0 Transport Protocol Definition (igs.bkg.bund.de) and their
//! Ntrip page: the client's request is an HTTP message for the mountpoint, its User-Agent begins
//! with "NTRIP", a protected mountpoint takes HTTP Basic authentication; the communication is
//! "fully compatible to HTTP 1.1" with non-persistent connections. A request without a mountpoint
//! (or for one the caster doesn't have) is answered with the source table ("SOURCETABLE 200 OK",
//! records up to "ENDSOURCETABLE"), whose STR records describe the streams. A stream whose STR
//! `nmea` field is 1 needs the client's position as NMEA GGA after the request; more may follow
//! at any time. Ntrip 2.0 "adds chunked transfer encoding" and is "fully downward compatible", so
//! MCS sends a 1.0 request and reads either answer: 1.0's status line ("ICY 200 OK", data
//! straight after) or an HTTP one with headers (chunked or not).

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use mcs_net::Service;
use serde::{Deserialize, Serialize};

/// A caster and the account on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Caster {
    /// Its host name or address (no `http://`).
    pub host: String,
    pub port: u16,
    /// Empty: no account (an open caster).
    pub username: String,
    pub password: String,
}

/// A stream the caster offers (an STR record of its source table: BKG's Ntrip 1.0 definition,
/// table 1).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Mountpoint {
    pub name: String,
    /// Where it is, in the operator's words (often the nearest city).
    pub identifier: String,
    /// "RTCM 3", "RTCM 3.2", "CMR"…
    pub format: String,
    /// The messages and their periods in seconds, e.g. "1005(10),1074(1)".
    pub format_details: String,
    /// "GPS+GLO+GAL+BDS"…
    pub nav_system: String,
    pub country: String,
    /// Its approximate position (degrees; 0, 0 when the caster doesn't say).
    pub lat: f64,
    pub lon: f64,
    /// The caster needs the client's position (NMEA GGA): a virtual reference station or the
    /// nearest base.
    pub needs_position: bool,
}

/// Longest answer head (status line and headers) MCS reads.
const MAX_HEAD: usize = 16 * 1024;
/// How long the caster has to answer a request (status line and headers).
const HEAD_DEADLINE: Duration = Duration::from_secs(15);
/// How often a wait for the answer looks at its stop flag.
const HEAD_POLL: Duration = Duration::from_millis(250);

/// Largest source table MCS reads (big networks list a few thousand streams).
const MAX_TABLE: usize = 4 << 20;

impl Caster {
    /// The address the gate checks: `http://host:port/mount`.
    fn url(&self, mount: &str) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("http://{host}:{}/{mount}", self.port)
    }

    fn request(&self, mount: &str) -> String {
        let mut r = format!("GET /{mount} HTTP/1.0\r\nUser-Agent: NTRIP {}\r\nAccept: */*\r\n", mcs_net::user_agent());
        if !self.username.is_empty() {
            r += &format!("Authorization: Basic {}\r\n", base64(format!("{}:{}", self.username, self.password).as_bytes()));
        }
        r += "Connection: close\r\n\r\n";
        r
    }

    /// A refusal in the answer (429) holds the caster back in MCS's gate, as for any request.
    fn note_status(&self, mount: &str, head: &Head) {
        if let Some(code) = head.code {
            mcs_net::note_stream_status(Service::NtripCasters, &self.url(mount), code, head.retry_after);
        }
    }

    fn connect(&self, mount: &str) -> Result<TcpStream, String> {
        let host = self.host.trim();
        if host.is_empty() || host.contains(['/', ' ', '@']) {
            return Err("give the caster's address (a host name, without http://)".into());
        }
        if mount.contains(['/', ' ', '?', '#']) {
            return Err("a mountpoint is one name, without / or spaces".into());
        }
        let mut s = mcs_net::connect_tcp(Service::NtripCasters, &self.url(mount)).map_err(|e| format!("couldn't reach the caster: {e}"))?;
        s.write_all(self.request(mount).as_bytes())
            .map_err(|e| format!("the caster closed the connection: {e}"))?;
        Ok(s)
    }
}

/// A stream from a caster: the socket (GGA goes out on it), the bytes that came with the answer's
/// head, and how the body is framed.
pub struct Stream {
    pub socket: TcpStream,
    pub body: Body,
    /// Data that arrived with the head, already through `body`.
    pub first: Vec<u8>,
    /// How many bytes `first` came in (chunk framing included), counted like any later read.
    pub first_raw: usize,
}

/// Open `mount` on `caster`; `stop` ends the wait for the caster's answer.
pub fn open(caster: &Caster, mount: &str, stop: &AtomicBool) -> Result<Stream, String> {
    if mount.is_empty() {
        return Err("pick a mountpoint".into());
    }
    let mut socket = caster.connect(mount)?;
    let (head, rest) = read_head(&mut socket, stop)?;
    caster.note_status(mount, &head);
    match head.kind {
        HeadKind::Ok => {
            let mut body = if head.chunked { Body::chunked() } else { Body::Plain };
            let first = body.push(&rest);
            Ok(Stream {
                socket,
                body,
                first,
                first_raw: rest.len(),
            })
        }
        HeadKind::SourceTable => Err(format!("the caster has no mountpoint \"{mount}\" (get the list again and pick one)")),
        HeadKind::Unauthorized => Err("the caster refused the username or password".into()),
        HeadKind::Other => Err(format!("the caster answered \"{}\"", head.status)),
    }
}

/// The streams `caster` offers.
pub fn mountpoints(caster: &Caster) -> Result<Vec<Mountpoint>, String> {
    let mut socket = caster.connect("")?;
    let (head, rest) = read_head(&mut socket, &AtomicBool::new(false))?;
    caster.note_status("", &head);
    let _ = socket.set_read_timeout(Some(Duration::from_secs(15)));
    match head.kind {
        HeadKind::Ok | HeadKind::SourceTable => {}
        HeadKind::Unauthorized => return Err("the caster refused the username or password".into()),
        HeadKind::Other => return Err(format!("the caster answered \"{}\"", head.status)),
    }
    let mut body = if head.chunked { Body::chunked() } else { Body::Plain };
    let mut text = body.push(&rest);
    let mut buf = [0u8; 8192];
    while !contains(&text, b"ENDSOURCETABLE") && text.len() < MAX_TABLE && !body.ended() {
        match socket.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => text.extend(body.push(&buf[..n])),
            Err(e) => return Err(format!("the source table stopped coming: {e}")),
        }
    }
    Ok(parse_table(&String::from_utf8_lossy(&text)))
}

/// The STR records of a source table.
pub fn parse_table(text: &str) -> Vec<Mountpoint> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.trim_end_matches('\r').split(';').collect();
            if f.first() != Some(&"STR") || f.len() < 2 || f[1].is_empty() {
                return None;
            }
            let field = |i: usize| f.get(i).map_or(String::new(), |s| s.trim().to_string());
            let num = |i: usize| f.get(i).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            Some(Mountpoint {
                name: field(1),
                identifier: field(2),
                format: field(3),
                format_details: field(4),
                nav_system: field(6),
                country: field(8),
                lat: num(9),
                lon: num(10),
                needs_position: field(11) == "1",
            })
        })
        .collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[derive(Debug, PartialEq)]
enum HeadKind {
    Ok,
    SourceTable,
    Unauthorized,
    Other,
}

#[derive(Debug)]
struct Head {
    status: String,
    kind: HeadKind,
    chunked: bool,
    /// The HTTP status code (none for Ntrip 1.0's "ICY 200 OK" or "SOURCETABLE 200 OK").
    code: Option<u16>,
    /// Its Retry-After header.
    retry_after: Option<Duration>,
}

/// The answer's status line and headers, and what came after them: within [`HEAD_DEADLINE`], and
/// given up as soon as `stop` is set (a disconnect never waits for a silent caster).
fn read_head(socket: &mut TcpStream, stop: &AtomicBool) -> Result<(Head, Vec<u8>), String> {
    let mut got = Vec::new();
    let mut buf = [0u8; 2048];
    let deadline = Instant::now() + HEAD_DEADLINE;
    let restore = socket.read_timeout().ok().flatten();
    let _ = socket.set_read_timeout(Some(HEAD_POLL));
    let result = loop {
        if let Some(head) = parse_head(&got) {
            break Ok(head);
        }
        if got.len() > MAX_HEAD {
            break Err("the caster's answer isn't NTRIP".into());
        }
        if stop.load(Ordering::SeqCst) {
            break Err("stopped".into());
        }
        if Instant::now() >= deadline {
            break Err(format!("no answer from the caster in {} s", HEAD_DEADLINE.as_secs()));
        }
        match socket.read(&mut buf) {
            Ok(0) => {
                break Err(if got.is_empty() {
                    "the caster closed the connection without answering".into()
                } else {
                    format!("the caster answered \"{}\"", first_line(&got))
                });
            }
            Ok(n) => got.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(e) => break Err(format!("no answer from the caster: {e}")),
        }
    };
    let _ = socket.set_read_timeout(restore);
    result
}

fn first_line(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == b'\r' || c == b'\n').unwrap_or(b.len()).min(120);
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// A whole head in `got`: Ntrip 1.0's "ICY 200 OK" line (data follows at once), or a status line
/// and headers up to the blank line.
fn parse_head(got: &[u8]) -> Option<(Head, Vec<u8>)> {
    let line_end = got.windows(2).position(|w| w == b"\r\n")?;
    let status = String::from_utf8_lossy(&got[..line_end]).trim().to_string();
    let upper = status.to_ascii_uppercase();
    if upper.starts_with("ICY 200") {
        let head = Head {
            status,
            kind: HeadKind::Ok,
            chunked: false,
            code: None,
            retry_after: None,
        };
        return Some((head, got[line_end + 2..].to_vec()));
    }
    // The blank line; with no headers it begins at the status line's own CRLF.
    let end = line_end + got[line_end..].windows(4).position(|w| w == b"\r\n\r\n")?;
    let raw_headers = String::from_utf8_lossy(&got[(line_end + 2).min(end)..end]).to_string();
    let headers = raw_headers.to_ascii_lowercase();
    let chunked = headers
        .lines()
        .any(|h| h.split_once(':').is_some_and(|(k, v)| k.trim() == "transfer-encoding" && v.contains("chunked")));
    // From the headers as sent: an HTTP date's month and "GMT" are case-sensitive.
    let retry_after = raw_headers.lines().find_map(|h| {
        let (k, v) = h.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("retry-after")
            .then(|| mcs_net::backoff::parse_retry_after(v.trim(), SystemTime::now()))?
    });
    let code = upper.split_whitespace().nth(1).unwrap_or("");
    let http_code = if upper.starts_with("HTTP/") { code.parse::<u16>().ok() } else { None };
    let kind = if upper.starts_with("SOURCETABLE 200") {
        HeadKind::SourceTable
    } else if code == "401" {
        HeadKind::Unauthorized
    } else if code == "200" {
        // Ntrip 2.0 sends the table as an HTTP 200 with Content-Type gnss/sourcetable.
        if headers.contains("gnss/sourcetable") {
            HeadKind::SourceTable
        } else {
            HeadKind::Ok
        }
    } else {
        HeadKind::Other
    };
    Some((
        Head {
            status,
            kind,
            chunked,
            code: http_code,
            retry_after,
        },
        got[end + 4..].to_vec(),
    ))
}

/// How a caster's body is framed: plain bytes, or HTTP/1.1 chunks (Ntrip 2.0).
pub enum Body {
    Plain,
    Chunked(Dechunk),
}

impl Body {
    fn chunked() -> Self {
        Body::Chunked(Dechunk::default())
    }

    /// The data in the next bytes off the socket.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<u8> {
        match self {
            Body::Plain => bytes.to_vec(),
            Body::Chunked(d) => d.push(bytes),
        }
    }

    /// The last chunk came: the caster ended the stream.
    pub fn ended(&self) -> bool {
        matches!(self, Body::Chunked(d) if d.state == ChunkState::Done)
    }
}

/// HTTP/1.1 chunked transfer coding, fed in any pieces: "size in hex [;ext]\r\n", that many bytes,
/// "\r\n"; size 0 ends it.
#[derive(Default)]
pub struct Dechunk {
    state: ChunkState,
    size_line: Vec<u8>,
}

#[derive(Default, PartialEq, Debug)]
enum ChunkState {
    #[default]
    Size,
    Data(usize),
    /// The CRLF after a chunk's data (bytes of it left).
    DataEnd(u8),
    Done,
}

impl Dechunk {
    pub fn push(&mut self, mut bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while !bytes.is_empty() {
            match self.state {
                ChunkState::Size => {
                    let b = bytes[0];
                    bytes = &bytes[1..];
                    if b == b'\n' {
                        let line = String::from_utf8_lossy(&self.size_line).to_string();
                        self.size_line.clear();
                        let hex = line.split(';').next().unwrap_or("").trim();
                        if hex.is_empty() {
                            continue; // a stray CRLF
                        }
                        self.state = match usize::from_str_radix(hex, 16) {
                            Ok(0) | Err(_) => ChunkState::Done,
                            Ok(n) => ChunkState::Data(n),
                        };
                    } else if self.size_line.len() < 256 {
                        self.size_line.push(b);
                    }
                }
                ChunkState::Data(left) => {
                    let n = left.min(bytes.len());
                    out.extend_from_slice(&bytes[..n]);
                    bytes = &bytes[n..];
                    self.state = if n == left { ChunkState::DataEnd(2) } else { ChunkState::Data(left - n) };
                }
                ChunkState::DataEnd(left) => {
                    bytes = &bytes[1..];
                    self.state = if left > 1 { ChunkState::DataEnd(left - 1) } else { ChunkState::Size };
                }
                ChunkState::Done => break,
            }
        }
        out
    }
}

/// Base64 (RFC 4648, with padding) for HTTP Basic authentication.
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_keeps_its_code_and_retry_after() {
        let (head, _) = parse_head(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\n\r\n").unwrap();
        assert_eq!(head.kind, HeadKind::Other);
        assert_eq!(head.code, Some(429));
        assert_eq!(head.retry_after, Some(Duration::from_secs(120)));
        let (dated, _) = parse_head(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: Fri, 01 Jan 2100 00:00:00 GMT\r\n\r\n").unwrap();
        assert!(
            dated.retry_after.is_some_and(|d| d > Duration::from_secs(365 * 86_400)),
            "{:?}",
            dated.retry_after
        );
        let (icy, _) = parse_head(b"ICY 200 OK\r\n").unwrap();
        assert_eq!((icy.code, icy.retry_after), (None, None));
    }

    #[test]
    fn waiting_for_a_silent_caster_stops_when_asked() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let _held = listener.accept().unwrap(); // accepted, never answered
        let stop = AtomicBool::new(true);
        let started = Instant::now();
        assert_eq!(read_head(&mut socket, &stop).unwrap_err(), "stopped");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn base64_matches_rfc_4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn request_is_ntrip_1_with_basic_auth() {
        let c = Caster {
            host: "caster.example".into(),
            port: 2101,
            username: "me".into(),
            password: "pw".into(),
        };
        let r = c.request("MOUNT1");
        assert!(r.starts_with("GET /MOUNT1 HTTP/1.0\r\nUser-Agent: NTRIP "), "{r}");
        assert!(r.contains("Authorization: Basic bWU6cHc=\r\n"));
        assert!(r.ends_with("\r\n\r\n"));
        let open = Caster { username: String::new(), ..c };
        assert!(!open.request("M").contains("Authorization"));
        assert_eq!(open.url("M"), "http://caster.example:2101/M");
    }

    #[test]
    fn reads_both_kinds_of_answer() {
        let (h, rest) = parse_head(b"ICY 200 OK\r\n\xd3\x00").unwrap();
        assert_eq!(h.kind, HeadKind::Ok);
        assert_eq!(rest, b"\xd3\x00");
        let (h, rest) = parse_head(b"HTTP/1.1 200 OK\r\nNtrip-Version: Ntrip/2.0\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n").unwrap();
        assert_eq!(h.kind, HeadKind::Ok);
        assert!(h.chunked);
        assert_eq!(rest, b"5\r\n");
        assert!(parse_head(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n").is_none(), "headers not finished");
        assert_eq!(
            parse_head(b"SOURCETABLE 200 OK\r\nServer: x\r\n\r\nSTR;").unwrap().0.kind,
            HeadKind::SourceTable
        );
        assert_eq!(
            parse_head(b"HTTP/1.1 200 OK\r\nContent-Type: gnss/sourcetable\r\n\r\n").unwrap().0.kind,
            HeadKind::SourceTable
        );
        assert_eq!(parse_head(b"HTTP/1.0 401 Unauthorized\r\n\r\n").unwrap().0.kind, HeadKind::Unauthorized);
        assert_eq!(parse_head(b"HTTP/1.1 404 Not Found\r\n\r\n").unwrap().0.kind, HeadKind::Other);
    }

    #[test]
    fn dechunks_in_any_pieces() {
        let wire = b"5\r\nhello\r\n7;ext=1\r\n, world\r\n0\r\n\r\n";
        for piece in [1, 2, 5, wire.len()] {
            let mut d = Dechunk::default();
            let out: Vec<u8> = wire.chunks(piece).flat_map(|c| d.push(c)).collect();
            assert_eq!(out, b"hello, world", "pieces of {piece}");
            assert_eq!(d.state, ChunkState::Done);
        }
    }

    #[test]
    fn reads_str_records() {
        // A line of the example table in BKG's Ntrip 1.0 definition (appendix A), and a VRS stream.
        let t = "SOURCETABLE 200 OK\r\nCAS;129.217.182.51;80;EUREF;BKG;0;DEU;51.5;7.5;http://x\r\n\
                 STR;FFMJ2;Frankfurt;RTCM 2.1;1(1),3(19),16(59);0;GPS;GREF;DEU;50.12;8.68;0;1;GPSNet V2.10;none;N;N;560;Demo\r\n\
                 STR;VRS3;Network;RTCM 3.2;1005(10),1074(1);2;GPS+GLO;Net;USA;41.90;-87.60;1;0;sNTRIP;none;B;N;2400;\r\n\
                 ENDSOURCETABLE\r\n";
        let m = parse_table(t);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].name, "FFMJ2");
        assert_eq!(m[0].identifier, "Frankfurt");
        assert_eq!(m[0].format, "RTCM 2.1");
        assert_eq!(m[0].nav_system, "GPS");
        assert_eq!(m[0].country, "DEU");
        assert!((m[0].lat - 50.12).abs() < 1e-9 && (m[0].lon - 8.68).abs() < 1e-9);
        assert!(!m[0].needs_position);
        assert!(m[1].needs_position);
        assert_eq!(m[1].format_details, "1005(10),1074(1)");
    }
}
