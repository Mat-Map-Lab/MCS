//! MCS net: the one gate every request to an outside service passes through (RFC #148).
//!
//! It owns the HTTP agent, the honest User-Agent, each service's timeouts, the back-off after a
//! server refuses requests or the network fails ([`backoff`]), and counts requests per service. A
//! request names its [`Service`]; the gate refuses an address that isn't one of the service's, or
//! a server it is leaving alone ([`Refusal`]). No other code builds an HTTP client: `tests/one_gate.rs`
//! fails the build if one does. The
//! web planner (`mcs-web`) never depends on this crate: the browser makes its own requests.
//!
//! Vehicle links, the phone / LAN server and local SITL are not outside services and never pass
//! through here. Nothing is logged per request (`mcs-logging`): callers log failures as before.

pub mod backoff;
mod services;

pub use backoff::{NO_CONNECTION_PAUSE, REFUSED_BACKOFF, clear_no_connection, no_connection, refused_for};
pub use services::{SERVICES, Service, ServiceGroup, ServiceInfo, Timeouts, authority_of, host_of};

use std::collections::HashMap;
use std::fmt;
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// What `bytes()` / `text()` read at most unless the caller says (ureq's own default).
const DEFAULT_LIMIT: u64 = 10 << 20;

static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
static APP_VERSION: OnceLock<String> = OnceLock::new();
static STATS: Mutex<Option<HashMap<Service, ServiceStats>>> = Mutex::new(None);

/// The app's version for the User-Agent (the crates' own versions say nothing). Set once at
/// start-up, before the first request.
pub fn set_app_version(version: &str) {
    let _ = APP_VERSION.set(version.to_string());
}

/// Who MCS says it is, as OpenStreetMap's tile policy requires: never a browser's name.
pub fn user_agent() -> String {
    let version = APP_VERSION.get().map_or(env!("CARGO_PKG_VERSION"), String::as_str);
    format!("MCS/{version} (ground control station; +https://github.com/Mat-Map-Lab/MCS)")
}

fn agent() -> &'static ureq::Agent {
    // The system's proxy settings from the environment, as before (ureq's default). Error
    // statuses come back as answers, so their Retry-After can be read.
    AGENT.get_or_init(|| ureq::Agent::config_builder().http_status_as_error(false).build().into())
}

/// Why the gate didn't send a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The address isn't one of the service's hosts.
    NotItsAddress,
    /// The server refused requests (429, or a radar's 403): waiting this much longer.
    RefusedByServer { left: Duration },
    /// The last request to this server found no network: not asked again for this long.
    NoConnection { left: Duration },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = |d: &Duration| d.as_secs().max(1);
        match self {
            Refusal::NotItsAddress => f.write_str("not one of this service's addresses"),
            Refusal::RefusedByServer { left } => write!(f, "waiting: the server limits requests (again in {} s)", secs(left)),
            Refusal::NoConnection { left } => write!(f, "no connection (trying again in {} s)", secs(left)),
        }
    }
}

/// A request that didn't bring an answer. Never repeats the address: it can carry an API key or
/// a position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    Refused(Refusal),
    /// The server answered with this HTTP status (4xx / 5xx).
    Status(u16),
    BadUrl,
    /// No answer: no connection, a timeout, a broken transfer, a body over its limit.
    Network(String),
}

impl NetError {
    /// The network itself failed (not the server's answer, not the gate).
    pub fn is_network(&self) -> bool {
        matches!(self, NetError::Network(_))
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Refused(r) => write!(f, "refused: {r}"),
            NetError::Status(s) => write!(f, "HTTP {s}"),
            NetError::BadUrl => f.write_str("its address is not valid"),
            NetError::Network(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for NetError {}

impl From<ureq::Error> for NetError {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(s) => NetError::Status(s),
            // Its text repeats the address.
            ureq::Error::BadUri(_) | ureq::Error::Http(_) => NetError::BadUrl,
            e => NetError::Network(e.to_string()),
        }
    }
}

/// Requests a service was asked for since start-up (for the settings page and Report an issue).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServiceStats {
    pub requests: u64,
    /// Sent, without an answer (network) or with an error status.
    pub failed: u64,
    /// Not sent: the gate refused.
    pub refused: u64,
}

/// Each service's counts so far (services never asked are left out).
pub fn stats() -> Vec<(Service, ServiceStats)> {
    let guard = STATS.lock().unwrap_or_else(|e| e.into_inner());
    let mut v: Vec<_> = guard.iter().flat_map(|m| m.iter().map(|(s, st)| (*s, *st))).collect();
    v.sort_by_key(|(s, _)| SERVICES.iter().position(|i| i.service == *s));
    v
}

fn count(service: Service, f: impl FnOnce(&mut ServiceStats)) {
    let mut guard = STATS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new).entry(service).or_default());
}

/// A GET for `service` (send it with [`Request::bytes`], [`Request::text`] or [`Request::stream`]).
pub fn get(service: Service, url: impl Into<String>) -> Request {
    Request { service, url: url.into(), limit: DEFAULT_LIMIT, key: None }
}

/// Is there something at `url`? A HEAD request for `service`.
pub fn exists(service: Service, url: &str) -> Result<(), NetError> {
    send(service, url, None, true).map(drop)
}

/// Would a request for `service` to `url` be held back now (without sending one)?
pub fn check(service: Service, url: &str) -> Result<(), Refusal> {
    let authority = authority_of(url).ok_or(Refusal::NotItsAddress)?;
    if !service.allows(url) {
        return Err(Refusal::NotItsAddress);
    }
    backoff::check(service, &authority, &authority)
}

pub struct Request {
    service: Service,
    url: String,
    limit: u64,
    key: Option<String>,
}

/// A download under way: its length if the server said, and its body.
pub struct Download {
    pub len: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

impl Request {
    /// What a refusal by the server holds back (default: the server, host and port): e.g. one
    /// loop source whose tiles come from several hosts ([`refused_for`] asks with the same key).
    pub fn refusal_key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Read at most this many bytes (more is an error).
    pub fn limit(mut self, bytes: u64) -> Self {
        self.limit = bytes;
        self
    }

    pub fn bytes(self) -> Result<Vec<u8>, NetError> {
        let mut resp = send(self.service, &self.url, self.key.as_deref(), false)?;
        resp.body_mut().with_config().limit(self.limit).read_to_vec().map_err(|e| self.failed(e))
    }

    pub fn text(self) -> Result<String, NetError> {
        let mut resp = send(self.service, &self.url, self.key.as_deref(), false)?;
        resp.body_mut().with_config().limit(self.limit).lossy_utf8(true).read_to_string().map_err(|e| self.failed(e))
    }

    /// The body as it arrives (large downloads with progress). No limit: the caller stops reading.
    pub fn stream(self) -> Result<Download, NetError> {
        let resp = send(self.service, &self.url, self.key.as_deref(), false)?;
        let len = resp.body().content_length();
        Ok(Download { len, body: Box::new(resp.into_body().into_with_config().limit(u64::MAX).reader()) })
    }

    fn failed(&self, e: ureq::Error) -> NetError {
        count(self.service, |s| s.failed += 1);
        e.into()
    }
}

fn send(service: Service, url: &str, key: Option<&str>, head: bool) -> Result<ureq::http::Response<ureq::Body>, NetError> {
    let refused = |r: Refusal| {
        count(service, |s| s.refused += 1);
        Err(NetError::Refused(r))
    };
    let Some(authority) = authority_of(url) else { return Err(NetError::BadUrl) };
    if !service.allows(url) {
        return refused(Refusal::NotItsAddress);
    }
    let key = key.unwrap_or(&authority);
    if let Err(r) = backoff::check(service, key, &authority) {
        return refused(r);
    }
    count(service, |s| s.requests += 1);
    let t = service.info().timeouts;
    let ua = user_agent();
    let result = if head {
        agent().head(url).config().timeout_connect(t.connect).timeout_global(t.global).timeout_per_read(t.per_read).build().header("User-Agent", &ua).call()
    } else {
        agent().get(url).config().timeout_connect(t.connect).timeout_global(t.global).timeout_per_read(t.per_read).build().header("User-Agent", &ua).call()
    };
    let resp = result.map_err(|e| {
        count(service, |s| s.failed += 1);
        let e = NetError::from(e);
        if e.is_network() {
            backoff::note_network_failure(service, &authority);
        }
        e
    })?;
    backoff::note_answer(service, &authority);
    let status = resp.status().as_u16();
    if status >= 400 {
        count(service, |s| s.failed += 1);
        if backoff::is_refusal(service, status) {
            let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| backoff::parse_retry_after(v, SystemTime::now()));
            backoff::note_refused(service, key, status, retry_after);
        }
        return Err(NetError::Status(status));
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// One-shot HTTP server on 127.0.0.1: answers `status` with `body`, returns the request's
    /// headers.
    fn serve_once(status: u16, body: &'static str) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut lines = Vec::new();
            let mut r = BufReader::new(s.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                lines.push(line.trim_end().to_string());
            }
            let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            lines
        });
        (url, h)
    }

    #[test]
    fn sends_who_it_is_and_reads_the_answer() {
        let (url, h) = serve_once(200, "hello");
        assert_eq!(get(Service::ParamDocs, &url).text().unwrap(), "hello");
        let headers = h.join().unwrap();
        let ua = headers.iter().find(|l| l.to_ascii_lowercase().starts_with("user-agent:")).unwrap();
        assert!(ua.contains("MCS/") && !ua.contains("Mozilla"), "{ua}");
    }

    #[test]
    fn an_error_status_is_a_status_not_the_network() {
        let (url, h) = serve_once(404, "");
        let e = get(Service::ParamDocs, &url).bytes().unwrap_err();
        assert_eq!(e, NetError::Status(404));
        assert!(!e.is_network());
        h.join().unwrap();
    }

    #[test]
    fn a_body_over_its_limit_fails() {
        let (url, h) = serve_once(200, "0123456789");
        assert!(get(Service::ParamDocs, &url).limit(4).bytes().unwrap_err().is_network());
        h.join().unwrap();
    }

    #[test]
    fn refuses_an_address_not_the_services_and_counts_it() {
        let before = stats().into_iter().find(|(s, _)| *s == Service::NoaaRadar).map_or(0, |(_, st)| st.refused);
        let e = get(Service::NoaaRadar, "https://example.com/").bytes().unwrap_err();
        assert_eq!(e, NetError::Refused(Refusal::NotItsAddress));
        let after = stats().into_iter().find(|(s, _)| *s == Service::NoaaRadar).unwrap().1.refused;
        assert_eq!(after, before + 1);
    }

    #[test]
    fn a_refusal_holds_requests_back_for_its_retry_after() {
        let (url, h) = serve_once(429, "");
        assert_eq!(get(Service::UserTileServers, &url).bytes().unwrap_err(), NetError::Status(429));
        h.join().unwrap();
        // Not sent again (nobody listens now): held back by the gate.
        let e = get(Service::UserTileServers, &url).bytes().unwrap_err();
        assert!(matches!(e, NetError::Refused(Refusal::RefusedByServer { .. })), "{e:?}");
        let key = authority_of(&url).unwrap();
        assert!(refused_for(Service::UserTileServers, &key).is_some_and(|d| d > REFUSED_BACKOFF - Duration::from_secs(10)));
    }

    #[test]
    fn errors_never_repeat_the_address() {
        let e = get(Service::UserTileServers, "http://exa mple.com/?key=SECRET").bytes().unwrap_err();
        assert!(!e.to_string().contains("SECRET"), "{e}");
    }
}
