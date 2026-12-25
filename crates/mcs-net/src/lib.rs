//! MCS net: the one gate every request to an outside service passes through (RFC #148).
//!
//! A request names its [`Service`] ([`SERVICES`], the table of every outside service). The gate
//! decides whether it may go ([`config`]: the network state Off / Mirrors only / Online, each
//! group's On / Ask / Off, the mirrors, a metered connection; the user's settings overlaid by the
//! administrator's [`policy`]), holds back a server that refused requests or a network that
//! failed ([`backoff`]), and sends it through the one HTTP agent with the honest User-Agent, the
//! service's timeouts and the proxy ([`proxy`]). No other code builds an HTTP client:
//! `tests/one_gate.rs` fails the build if one does.
//!
//! Vehicle links, the phone / LAN server, local SITL and plugins are not outside services and
//! never pass through here: going offline never touches them.
//!
//! Logging (`mcs-logging`): nothing per request. State changes, the first refusal of each kind per
//! group, and servers that refuse requests are logged; [`stats`] counts the rest (the settings
//! page, Report an issue). Addresses are never logged: they can carry a key or a position.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod backoff;
pub mod config;
mod metered;
#[cfg(target_arch = "wasm32")]
mod page;
pub mod policy;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // a page has the browser's proxy
pub mod proxy;
mod services;

pub use backoff::{NO_CONNECTION_PAUSE, REFUSED_BACKOFF, clear_no_connection, no_connection, refused_for};
pub use config::{AskAnswer, GroupSetting, Managed, NetworkState, Policy};
pub use metered::metered;
pub use proxy::ProxySource;
pub use services::{SERVICES, Service, ServiceGroup, ServiceInfo, Timeouts, authority_of, host_of, same_origin};

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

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

/// The agent for addresses someone else chose ([`Request::not_this_pc`]).
static OUTSIDE_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

/// Looks names up as usual, but one that leads to this PC isn't found (a server on this PC is
/// asked by its own name, `localhost` or 127.0.0.1). The addresses checked are those connected to.
#[derive(Debug, Default)]
struct NotThisPc(ureq::unversioned::resolver::DefaultResolver);

impl ureq::unversioned::resolver::Resolver for NotThisPc {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        let named = uri.host().is_some_and(|h| services::is_loopback(h.trim_matches(['[', ']'])));
        if !named && found.iter().any(|a| a.ip().to_canonical().is_loopback() || a.ip().is_unspecified()) {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the server's name leads to this computer",
            )));
        }
        Ok(found)
    }
}

fn agent() -> &'static ureq::Agent {
    // Error statuses come back as answers, so their Retry-After can be read. The proxy is chosen
    // per request (proxy.rs).
    // Redirects are followed by `send`, each new address through the gate.
    // Certificates are checked against the system's store, as browsers check them, not ureq's
    // bundled Mozilla list: antivirus HTTPS scanning and company proxies re-sign every site with
    // a root they add to Windows, and the bundled list failed all of them ("UnknownIssuer").
    // The one exception to the gate: while checking a server the gate let through, Windows and
    // macOS may ask the certificate's authority about revocation or fetch a missing root, with
    // their own networking. Their certificate settings govern that, not the policy (README,
    // "Online and offline"). Nothing is checked while a request is refused: no connection is made.
    AGENT.get_or_init(|| agent_config().into())
}

fn outside_agent() -> &'static ureq::Agent {
    OUTSIDE_AGENT.get_or_init(|| {
        let connector = ureq::unversioned::transport::DefaultConnector::default();
        ureq::Agent::with_parts(agent_config(), connector, NotThisPc::default())
    })
}

fn agent_config() -> ureq::config::Config {
    let config = ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).proxy(None);
    #[cfg(not(target_arch = "wasm32"))]
    let config = config.tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build());
    config.build()
}

/// Why the gate didn't send a request. Its text is for the user (errors reach the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The address isn't one of the service's hosts.
    NotItsAddress,
    /// MCS is offline (`locked`: by the administrator's policy).
    Offline { locked: bool },
    /// Mirrors only, and this service has no mirror.
    NotAMirror,
    /// A mirror or tile server on a host the policy doesn't allow.
    MirrorNotAllowed,
    /// The group is Off (`locked`: by policy).
    GroupOff { group: ServiceGroup, locked: bool },
    /// The group is Ask and the user hasn't allowed it (they are asked).
    Ask { group: ServiceGroup },
    /// A large download on a metered connection (the user is asked).
    Metered { group: ServiceGroup },
    /// The server refused requests (429, or a radar's 403): waiting this much longer.
    RefusedByServer { left: Duration },
    /// The last request to this server found no network: not asked again for this long.
    NoConnection { left: Duration },
    /// In a browser: asked, and no answer yet. Asked again later, it is there.
    UnderWay,
    /// The server redirected to an address this service may not use.
    RedirectedElsewhere,
    /// The policy's proxy can't be used: nothing is sent without it.
    BadProxy,
    /// A stream (an NTRIP caster) can't go through the proxy the policy sets, and may not go
    /// around it.
    StreamPastProxy,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = |d: &Duration| d.as_secs().max(1);
        match self {
            Refusal::NotItsAddress => f.write_str("not one of this service's addresses"),
            Refusal::Offline { locked: true } => f.write_str("MCS is offline (set by your organization's policy)"),
            Refusal::Offline { locked: false } => f.write_str("MCS is offline (turn it online with the network button at the top)"),
            Refusal::NotAMirror => f.write_str("MCS uses mirrors only, and this service has none (SETTINGS > Online services)"),
            Refusal::MirrorNotAllowed => f.write_str("this server is not one your organization allows"),
            Refusal::GroupOff { group, locked: true } => write!(f, "{} is off by your organization's policy", group.label()),
            Refusal::GroupOff { group, locked: false } => write!(f, "{} is off (SETTINGS > Online services)", group.label()),
            Refusal::Ask { group } => write!(
                f,
                "{} is waiting for your answer (allow it when asked, or in SETTINGS > Online services)",
                group.label()
            ),
            Refusal::Metered { group } => write!(f, "the connection is metered: {} downloads wait for your answer", group.label()),
            Refusal::RefusedByServer { left } => write!(f, "waiting: the server limits requests (again in {} s)", secs(left)),
            Refusal::NoConnection { left } => write!(f, "no connection (trying again in {} s)", secs(left)),
            Refusal::UnderWay => f.write_str("on its way"),
            Refusal::RedirectedElsewhere => f.write_str("the server sent MCS on to an address it may not use"),
            Refusal::BadProxy => f.write_str("the proxy your organization set can't be used"),
            Refusal::StreamPastProxy => f.write_str("this stream can't go through the proxy your organization set"),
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
            NetError::Refused(r) => r.fmt(f),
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
            e => NetError::Network(rejected_server_text(&e).unwrap_or_else(|| e.to_string())),
        }
    }
}

/// A server certificate this computer didn't accept, in words the user can act on (the system's
/// certificate store decides: `agent`). `None` for any other error.
#[cfg(target_arch = "wasm32")]
fn rejected_server_text(_: &ureq::Error) -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn rejected_server_text(e: &ureq::Error) -> Option<String> {
    // rustls's own error, or the same wrapped in an I/O error by the TLS stream.
    let tls = match e {
        ureq::Error::Rustls(e) => Some(e),
        ureq::Error::Io(e) => e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()),
        _ => None,
    };
    let Some(rustls::Error::InvalidCertificate(why)) = tls else { return None };
    Some(match why {
        // Something re-signs HTTPS with a root this computer doesn't have, or the root is missing.
        rustls::CertificateError::UnknownIssuer => format!(
            "this computer doesn't trust the server's certificate ({why:?}): antivirus HTTPS scanning or a company network can cause this; \
             turn the scanning off for MCS, or ask your administrator to install their root certificate"
        ),
        _ => format!("this computer didn't accept the server's certificate ({why:?})"),
    })
}

// ------------------------------------------------------------------ asking the user

/// The user is asked whether a group may download (its setting is Ask, or a large download on a
/// metered connection). Answered with [`answer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetAsk {
    pub group: ServiceGroup,
    /// Its name for the user.
    pub label: &'static str,
    /// Asked because the connection is metered (not because the group is Ask).
    pub metered: bool,
}

type AskHook = Box<dyn Fn(NetAsk) + Send + Sync>;
static ASK_HOOK: OnceLock<AskHook> = OnceLock::new();
/// Questions shown and not answered yet (asked once each).
static PENDING: Mutex<BTreeSet<(ServiceGroup, bool)>> = Mutex::new(BTreeSet::new());
/// (group, kind of refusal) already logged this session.
static LOGGED: Mutex<BTreeSet<(ServiceGroup, u8)>> = Mutex::new(BTreeSet::new());

/// Where questions for the user go (the app shows them). Set once at start-up.
pub fn set_ask_hook(f: impl Fn(NetAsk) + Send + Sync + 'static) {
    let _ = ASK_HOOK.set(Box::new(f));
}

/// The user answered a question about `group`.
pub fn answer(group: ServiceGroup, metered: bool, answer: AskAnswer) -> Result<(), String> {
    let result = {
        // One step with the answer: a refusal in between can't leave the question pending.
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        pending.remove(&(group, metered));
        config::answer(group, metered, answer)
    };
    // Allowed (also when it couldn't be saved: it is in force; not when refused, e.g. the policy
    // locks the group): whatever paused after failing meanwhile may try now.
    let allowed = match answer {
        AskAnswer::NotNow => false,
        AskAnswer::Allow if !metered => result.is_ok() || config::group_setting(group).value == GroupSetting::On,
        _ => true,
    };
    if allowed {
        clear_no_connection(&services_of(group));
    }
    result
}

/// Questions not answered yet (a window that opens later shows them too).
pub fn pending_asks() -> Vec<NetAsk> {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|&(group, metered)| NetAsk {
            group,
            label: group.label(),
            metered,
        })
        .collect()
}

fn services_of(group: ServiceGroup) -> Vec<Service> {
    SERVICES.iter().filter(|s| s.group == group).map(|s| s.service).collect()
}

/// After a refusal: ask the user if it is a question, and log its kind once per group.
fn after_refusal(service: Service, r: Refusal) {
    let group = service.info().group;
    let ask = match r {
        Refusal::Ask { .. } => Some(false),
        Refusal::Metered { .. } => Some(true),
        _ => None,
    };
    if let Some(metered) = ask {
        // Checked and noted in one step with `answer` (the hook is called after).
        let new = {
            let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
            !config::declined(group) && pending.insert((group, metered))
        };
        if new {
            if let Some(hook) = ASK_HOOK.get() {
                hook(NetAsk {
                    group,
                    label: group.label(),
                    metered,
                });
            }
        }
    }
    let kind = match r {
        Refusal::NotItsAddress => 0,
        Refusal::Offline { .. } => 1,
        Refusal::NotAMirror => 2,
        Refusal::MirrorNotAllowed => 3,
        Refusal::GroupOff { .. } => 4,
        Refusal::Ask { .. } => 5,
        Refusal::Metered { .. } => 6,
        Refusal::RedirectedElsewhere => 7,
        Refusal::BadProxy => 8,
        Refusal::StreamPastProxy => 9,
        // Logged by the back-off (refusals), or by the caller (its failure).
        Refusal::RefusedByServer { .. } | Refusal::NoConnection { .. } | Refusal::UnderWay => return,
    };
    if LOGGED.lock().unwrap_or_else(|e| e.into_inner()).insert((group, kind)) {
        if kind == 0 {
            log::error!("{}: a request to an address not its own was refused (a bug)", service.info().label);
        } else if kind == 8 {
            // Not its value: it may hold a password.
            log::error!(
                "{}: requests refused: the proxy in the policy can't be used (not an http, https, socks4 or socks5 address)",
                service.info().label
            );
        } else {
            log::info!("{}: requests held back: {r}", service.info().label);
        }
    }
}

// ------------------------------------------------------------------ state, settings, status

/// Change the network state (refused while the policy locks it). Going online again ends the
/// pauses after network failures: try now.
pub fn set_state(state: NetworkState) -> Result<NetworkState, String> {
    // A choice that couldn't be saved is still in force: the pauses end all the same.
    let result = config::set_state(state);
    if config::state() != NetworkState::Off {
        clear_no_connection(&SERVICES.iter().map(|s| s.service).collect::<Vec<_>>());
    }
    result
}

/// What the status indicator shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetStatus {
    pub state: NetworkState,
    /// The administrator's policy sets the state: the user can't change it.
    pub locked: bool,
    /// Requests are failing: the network seems down (not the same as offline by choice).
    pub no_connection: bool,
    /// Windows says the connection is metered: large downloads ask first.
    pub metered: bool,
    /// Where a policy came from (the registry, a file); empty: no policy.
    pub policy: Vec<String>,
}

/// The status now. Cheap (the metered check is cached), but call it off the UI thread.
pub fn status() -> NetStatus {
    let state = config::state();
    NetStatus {
        state,
        locked: config::state_locked(),
        no_connection: state != NetworkState::Off && no_connection(),
        metered: metered(),
        policy: config::policy().sources,
    }
}

/// Requests a service was asked for since start-up (for the settings page and Report an issue).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStats {
    pub requests: u64,
    /// Sent, without an answer (network) or with an error status.
    pub failed: u64,
    /// Not sent: the gate held them back.
    pub refused: u64,
    /// When the last request was sent (ms since 1970).
    pub last_request_ms: Option<i64>,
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

/// One group on the settings page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRow {
    pub group: ServiceGroup,
    pub label: &'static str,
    pub setting: Managed<GroupSetting>,
    pub services: Vec<ServiceRow>,
}

/// One service on the settings page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceRow {
    pub service: Service,
    pub label: &'static str,
    /// Its own hosts (empty: the user's own servers).
    pub hosts: Vec<&'static str>,
    pub mirror: Option<Managed<String>>,
    pub reveals_location: bool,
    pub large_download: bool,
    pub commercial: bool,
    pub stats: ServiceStats,
}

/// Everything the settings page shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetOverview {
    pub status: NetStatus,
    pub groups: Vec<GroupRow>,
    /// Hosts the policy allows for mirrors and the user's tile servers (empty: any).
    pub mirror_hosts: Vec<String>,
    /// The proxy requests go through (`http://host:port`), and where it came from.
    pub proxy: Option<String>,
    pub proxy_source: ProxySource,
}

/// The settings page's contents. May take a moment (the system proxy): off the UI thread.
pub fn overview() -> NetOverview {
    let stats: HashMap<Service, ServiceStats> = stats().into_iter().collect();
    let policy = config::policy();
    let groups = ServiceGroup::all()
        .into_iter()
        .map(|group| GroupRow {
            group,
            label: group.label(),
            setting: config::group_setting(group),
            services: SERVICES
                .iter()
                .filter(|s| s.group == group)
                .map(|s| ServiceRow {
                    service: s.service,
                    label: s.label,
                    hosts: s.hosts.to_vec(),
                    mirror: config::mirror(s.service),
                    reveals_location: s.reveals_location,
                    large_download: s.large_download,
                    commercial: s.commercial,
                    stats: stats.get(&s.service).copied().unwrap_or_default(),
                })
                .collect(),
        })
        .collect();
    // Offline, only what is already known: finding the system proxy can download a setup script.
    let s = status();
    let (proxy, proxy_source) = match proxy::proxy_for("https://terrain.ardupilot.org/", policy.proxy.as_deref(), s.state != NetworkState::Off) {
        Ok((p, from)) => (p.map(|p| format!("{}:{}", p.host(), p.port())), from),
        // Not its value: it may hold a password.
        Err(_) => (
            Some("the policy's proxy can't be used: requests are refused".to_string()),
            proxy::ProxySource::Policy,
        ),
    };
    NetOverview {
        status: s,
        groups,
        mirror_hosts: policy.mirror_hosts,
        proxy,
        proxy_source,
    }
}

/// Counts per service, for Report an issue: `OpenStreetMap 12 (1 failed)`; services held back say
/// so. No addresses.
pub fn report() -> String {
    let s = status();
    let mut lines = vec![format!(
        "network: {:?}{}{}{}",
        s.state,
        if s.locked { " (locked by policy)" } else { "" },
        if s.no_connection { ", no connection" } else { "" },
        if s.metered { ", metered" } else { "" }
    )];
    for (service, st) in stats() {
        lines.push(format!(
            "  {}: {} sent, {} failed, {} held back",
            service.info().label,
            st.requests,
            st.failed,
            st.refused
        ));
    }
    lines.join("\n")
}

// ------------------------------------------------------------------ requests

#[cfg(target_arch = "wasm32")]
pub use page::take_under_way;

/// Whether a request since the last call is still under way ([`Refusal::UnderWay`]).
#[cfg(not(target_arch = "wasm32"))]
pub fn take_under_way() -> bool {
    false
}

/// A GET for `service` (send it with [`Request::bytes`], [`Request::text`] or [`Request::stream`]).
pub fn get(service: Service, url: impl Into<String>) -> Request {
    Request {
        service,
        url: url.into(),
        limit: DEFAULT_LIMIT,
        key: None,
        headers: Vec::new(),
        not_this_pc: false,
    }
}

/// Is there something at `url`? A HEAD request for `service`.
pub fn exists(service: Service, url: &str) -> Result<(), NetError> {
    send(service, url, None, &Method::Head, &[], false).map(drop)
}

/// Would a request for `service` to `url` be held back now? Asks the user like a request would
/// (a group set to Ask), without sending anything.
pub fn check(service: Service, url: &str) -> Result<(), Refusal> {
    let target = config::decide(service, url, metered).inspect_err(|&r| after_refusal(service, r))?;
    let authority = authority_of(&target).ok_or(Refusal::NotItsAddress)?;
    // As `send` would: a policy proxy that can't be used (parsed only, no PAC lookup).
    if proxy::proxy_for(&target, config::policy_proxy().as_deref(), false).is_err() {
        after_refusal(service, Refusal::BadProxy);
        return Err(Refusal::BadProxy);
    }
    backoff::check(service, &authority, &authority)
}

/// May a stream that isn't an HTTP download (an RTSP camera, WebRTC's media) go to the server of
/// `url` (`http://host:port/…`)? For a protocol library that connects by itself: the gate decides
/// and counts as [`connect_tcp`] does, and as there nothing goes around a policy's proxy.
pub fn check_stream(service: Service, url: &str) -> Result<(), NetError> {
    let authority = authority_of(url).ok_or(NetError::BadUrl)?;
    let decided = config::decide(service, url, metered)
        .and_then(|_| backoff::check(service, &authority, &authority))
        .and_then(|()| {
            if config::policy_proxy().is_some() {
                Err(Refusal::StreamPastProxy)
            } else {
                Ok(())
            }
        });
    if let Err(r) = decided {
        count(service, |s| s.refused += 1);
        after_refusal(service, r);
        return Err(NetError::Refused(r));
    }
    count(service, |s| {
        s.requests += 1;
        s.last_request_ms = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as i64);
    });
    Ok(())
}

/// May a stream that [`check_stream`] let through to `url` go on with `to`, an address that server
/// named for its media (WebRTC)? As for a redirect: an outside server can't point MCS at this PC,
/// and Offline and the policy's hosts still count.
pub fn may_stream_on(service: Service, url: &str, to: std::net::SocketAddr) -> Result<(), Refusal> {
    config::may_follow(service, url, &format!("http://{to}/"))
}

/// A server's answer to [`post`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub body: String,
    /// Its `Location`, absolute.
    pub location: Option<String>,
    /// Where it came from, after any redirects.
    pub url: String,
}

/// POST `body` to `url` (WebRTC's WHEP: an SDP offer, answered with one). `login`: HTTP Basic.
pub fn post(service: Service, url: &str, content_type: &str, body: &str, login: Option<(&str, &str)>) -> Result<Posted, NetError> {
    let mut headers = vec![("Content-Type", content_type.to_string())];
    headers.extend(login.map(|(u, p)| ("Authorization", basic_auth(u, p))));
    let mut resp = send(service, url, None, &Method::Post(body), &headers, false)?;
    let url = answered_by(&resp, url);
    let location = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .and_then(|l| resolve_location(&url, l));
    let body = resp.body_mut().with_config().limit(1 << 20).lossy_utf8(true).read_to_string()?;
    Ok(Posted { body, location, url })
}

/// DELETE `url` (ends a WHEP session). `login`: HTTP Basic.
pub fn delete(service: Service, url: &str, login: Option<(&str, &str)>) -> Result<(), NetError> {
    let headers: Vec<_> = login.map(|(u, p)| ("Authorization", basic_auth(u, p))).into_iter().collect();
    send(service, url, None, &Method::Delete, &headers, false).map(drop)
}

/// An HTTP Basic `Authorization` value (RFC 7617).
fn basic_auth(user: &str, password: &str) -> String {
    use base64::Engine as _;
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")))
}

/// A TCP connection for `service` to the host and port of `url` (`http://host:port/…`), for a
/// stream that isn't an HTTP download (an NTRIP caster's corrections): the gate decides as for a
/// request (state, group, the policy's hosts, back-off), then MCS connects directly. The caller
/// speaks the protocol. With a proxy set by the administrator's policy nothing is sent: a stream
/// can't go through it, and going around it is what the policy forbids. Read and write timeouts
/// are the service's `per_read` and `connect`.
pub fn connect_tcp(service: Service, url: &str) -> Result<std::net::TcpStream, NetError> {
    use std::net::{TcpStream, ToSocketAddrs};
    let refused = |r: Refusal| {
        count(service, |s| s.refused += 1);
        after_refusal(service, r);
        Err(NetError::Refused(r))
    };
    let Some(authority) = authority_of(url) else { return Err(NetError::BadUrl) };
    let target = match config::decide(service, url, metered) {
        Ok(t) => t,
        Err(r) => return refused(r),
    };
    if let Err(r) = backoff::check(service, &authority, &authority) {
        return refused(r);
    }
    if config::policy_proxy().is_some() {
        return refused(Refusal::StreamPastProxy);
    }
    let host = host_of(&target).ok_or(NetError::BadUrl)?;
    let port = authority_of(&target)
        .and_then(|a| a.rsplit_once(':').filter(|(_, p)| !p.contains(']')).map(|(_, p)| p.to_string()))
        .map_or(Ok(80), |p| p.parse::<u16>().map_err(|_| NetError::BadUrl))?;
    count(service, |s| {
        s.requests += 1;
        s.last_request_ms = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as i64);
    });
    let t = service.info().timeouts;
    let failed = |e: std::io::Error| {
        count(service, |s| s.failed += 1);
        backoff::note_network_failure(service, &authority);
        NetError::Network(e.to_string())
    };
    let addrs = (host.as_str(), port).to_socket_addrs().map_err(failed)?;
    let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "the server's name didn't resolve to an address");
    for addr in addrs {
        let tried = match t.connect {
            Some(limit) => TcpStream::connect_timeout(&addr, limit),
            None => TcpStream::connect(addr),
        };
        match tried {
            Ok(stream) => {
                let _ = stream.set_read_timeout(t.per_read);
                let _ = stream.set_write_timeout(t.connect);
                let _ = stream.set_nodelay(true);
                backoff::note_answer(service, &authority);
                return Ok(stream);
            }
            Err(e) => last = e,
        }
    }
    Err(failed(last))
}

/// A stream opened with [`connect_tcp`] was answered with HTTP `status` (an NTRIP caster's
/// answer): a refusal (429, or 403 where the service refuses that way) holds `url`'s server back
/// for `retry_after` (or the default), as a refused request would.
pub fn note_stream_status(service: Service, url: &str, status: u16, retry_after: Option<std::time::Duration>) {
    if backoff::is_refusal(service, status)
        && let Some(authority) = authority_of(url)
    {
        backoff::note_refused(service, &authority, status, retry_after);
    }
}

pub struct Request {
    service: Service,
    url: String,
    limit: u64,
    key: Option<String>,
    headers: Vec<(&'static str, String)>,
    not_this_pc: bool,
}

/// A download under way: its length if the server said, and its body.
pub struct Download {
    pub len: Option<u64>,
    /// The `Content-Type`, as sent (empty: none).
    pub content_type: String,
    /// The `Content-Range` of a part ([`Request::range`]); None: the server sent the whole.
    pub content_range: Option<String>,
    /// Where it came from, after any redirects.
    pub url: String,
    pub body: Box<dyn Read + Send>,
}

/// The address an answer came from, after any redirects.
#[derive(Clone)]
struct AnsweredBy(String);

fn answered_by(resp: &ureq::http::Response<ureq::Body>, asked: &str) -> String {
    resp.extensions().get::<AnsweredBy>().map_or_else(|| asked.to_string(), |a| a.0.clone())
}

impl Request {
    /// What a refusal by the server holds back (default: the server, host and port): e.g. one
    /// loop source whose tiles come from several hosts ([`refused_for`] asks with the same key).
    pub fn refusal_key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Only these bytes, both included (`None`: to the end). A server may send the whole anyway.
    pub fn range(mut self, first: u64, last: Option<u64>) -> Self {
        let last = last.map(|l| l.to_string()).unwrap_or_default();
        self.headers.push(("Range", format!("bytes={first}-{last}")));
        self
    }

    /// Sign in with HTTP Basic. Not sent on to another server by a redirect.
    pub fn login(mut self, user: &str, password: &str) -> Self {
        self.headers.push(("Authorization", basic_auth(user, password)));
        self
    }

    /// The address was chosen by someone else (a server's playlist): fail if its name leads to
    /// this PC, also after a redirect.
    pub fn not_this_pc(mut self) -> Self {
        self.not_this_pc = true;
        self
    }

    /// Read at most this many bytes (more is an error).
    pub fn limit(mut self, bytes: u64) -> Self {
        self.limit = bytes;
        self
    }

    #[cfg(target_arch = "wasm32")]
    fn asked(&self, limit: u64) -> Result<page::Answer, NetError> {
        page::ask(self.service, &self.url, self.key.as_deref(), &self.headers, limit)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn bytes(self) -> Result<Vec<u8>, NetError> {
        self.asked(self.limit).map(|a| a.bytes)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn text(self) -> Result<String, NetError> {
        self.asked(self.limit).map(|a| String::from_utf8_lossy(&a.bytes).into_owned())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn stream(self) -> Result<Download, NetError> {
        self.asked(u64::from(u32::MAX)).map(|a| Download {
            len: Some(a.bytes.len() as u64),
            content_type: a.content_type,
            content_range: a.content_range,
            url: a.url,
            body: Box::new(std::io::Cursor::new(a.bytes)),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn bytes(self) -> Result<Vec<u8>, NetError> {
        let mut resp = send(self.service, &self.url, self.key.as_deref(), &Method::Get, &self.headers, self.not_this_pc)?;
        resp.body_mut().with_config().limit(self.limit).read_to_vec().map_err(|e| self.failed(e))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn text(self) -> Result<String, NetError> {
        let mut resp = send(self.service, &self.url, self.key.as_deref(), &Method::Get, &self.headers, self.not_this_pc)?;
        resp.body_mut()
            .with_config()
            .limit(self.limit)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|e| self.failed(e))
    }

    /// The body as it arrives (large downloads with progress). No limit: the caller stops reading.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn stream(self) -> Result<Download, NetError> {
        let resp = send(self.service, &self.url, self.key.as_deref(), &Method::Get, &self.headers, self.not_this_pc)?;
        let len = resp.body().content_length();
        let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        Ok(Download {
            len,
            content_type: header("content-type").unwrap_or_default(),
            content_range: header("content-range"),
            url: answered_by(&resp, &self.url),
            body: Box::new(resp.into_body().into_with_config().limit(u64::MAX).reader()),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn failed(&self, e: ureq::Error) -> NetError {
        count(self.service, |s| s.failed += 1);
        e.into()
    }
}

enum Method<'a> {
    #[cfg_attr(target_arch = "wasm32", expect(dead_code))] // page.rs
    Get,
    Head,
    Post(&'a str),
    Delete,
}

fn send(
    service: Service,
    url: &str,
    key: Option<&str>,
    method: &Method,
    headers: &[(&'static str, String)],
    not_this_pc: bool,
) -> Result<ureq::http::Response<ureq::Body>, NetError> {
    let refused = |r: Refusal| {
        count(service, |s| s.refused += 1);
        after_refusal(service, r);
        Err(NetError::Refused(r))
    };
    if authority_of(url).is_none() {
        return Err(NetError::BadUrl);
    }
    // Where it goes: the service, or its mirror.
    let target = match config::decide(service, url, metered) {
        Ok(t) => t,
        Err(r) => return refused(r),
    };
    let t = service.info().timeouts;
    let ua = user_agent();
    let policy_proxy = config::policy_proxy();
    let mut target = target;
    let first = target.clone();
    let agent = if not_this_pc { outside_agent() } else { agent() };
    for hop in 0..=MAX_REDIRECTS {
        let Some(authority) = authority_of(&target) else {
            return Err(NetError::BadUrl);
        };
        let key = key.unwrap_or(&authority);
        if let Err(r) = backoff::check(service, key, &authority) {
            return refused(r);
        }
        // A proxy the policy sets but that can't be used: nothing goes out (not even directly).
        let Ok((proxy, _)) = proxy::proxy_for(&target, policy_proxy.as_deref(), true) else {
            return refused(Refusal::BadProxy);
        };
        count(service, |s| {
            s.requests += 1;
            s.last_request_ms = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as i64);
        });
        // The service's timeouts, the proxy and the headers, on any method's request.
        macro_rules! prepared {
            ($request:expr) => {{
                let mut request = $request
                    .config()
                    .timeout_connect(t.connect)
                    .timeout_global(t.global)
                    .timeout_per_read(t.per_read)
                    .proxy(proxy)
                    .build()
                    .header("User-Agent", &ua);
                for (name, value) in headers {
                    // A password is for the server it was given for, not one it redirects to.
                    if *name != "Authorization" || same_origin(&target, &first) {
                        request = request.header(*name, value);
                    }
                }
                request
            }};
        }
        let result = match method {
            Method::Get => prepared!(agent.get(&target)).call(),
            Method::Head => prepared!(agent.head(&target)).call(),
            Method::Delete => prepared!(agent.delete(&target)).call(),
            Method::Post(body) => prepared!(agent.post(&target)).send(*body),
        };
        let mut resp = result.map_err(|e| {
            count(service, |s| s.failed += 1);
            let e = NetError::from(e);
            if e.is_network() {
                backoff::note_network_failure(service, &authority);
            }
            e
        })?;
        backoff::note_answer(service, &authority);
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) && hop < MAX_REDIRECTS {
            // Followed here, not by ureq: the new address goes through the gate like the first.
            let next = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .and_then(|l| resolve_location(&target, l));
            let Some(next) = next else {
                count(service, |s| s.failed += 1);
                return Err(NetError::Status(status));
            };
            if let Err(r) = config::may_follow(service, &target, &next) {
                return refused(r);
            }
            target = next;
            continue;
        }
        if status >= 300 {
            count(service, |s| s.failed += 1);
            if backoff::is_refusal(service, status) {
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| backoff::parse_retry_after(v, SystemTime::now()));
                backoff::note_refused(service, key, status, retry_after);
            }
            return Err(NetError::Status(status));
        }
        resp.extensions_mut().insert(AnsweredBy(target));
        return Ok(resp);
    }
    unreachable!("the last hop returns")
}

/// Redirects followed for one request.
const MAX_REDIRECTS: usize = 5;

/// A redirect's `Location` made absolute against the address that sent it.
fn resolve_location(base: &str, location: &str) -> Option<String> {
    let location = location.trim();
    let lower = location.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(location.to_string());
    }
    let scheme_end = base.find("://")? + 3;
    let scheme = &base[..scheme_end - 3];
    if let Some(rest) = location.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    let path_start = base[scheme_end..].find(['/', '?', '#']).map_or(base.len(), |i| scheme_end + i);
    let origin = &base[..path_start];
    if location.starts_with('/') {
        return Some(format!("{origin}{location}"));
    }
    let path = base[path_start..].split(['?', '#']).next().unwrap_or("");
    let dir = path.rfind('/').map_or("/", |i| &path[..=i]);
    if location.starts_with(['?', '#']) {
        return Some(format!("{origin}{path}{location}"));
    }
    Some(format!("{origin}{dir}{location}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn invalid(why: rustls::CertificateError) -> rustls::Error {
        rustls::Error::InvalidCertificate(why)
    }

    #[test]
    fn an_untrusted_certificate_says_what_to_do() {
        // As the user's log showed it: rustls's error inside an I/O error.
        let io = ureq::Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            invalid(rustls::CertificateError::UnknownIssuer),
        ));
        let NetError::Network(text) = NetError::from(io) else {
            panic!("not a network error")
        };
        assert!(
            text.starts_with("this computer doesn't trust the server's certificate (UnknownIssuer)"),
            "{text}"
        );
        assert!(text.contains("antivirus HTTPS scanning"), "{text}");
        // Still a network failure: the server is held back as before.
        assert!(NetError::Network(text).is_network());

        let direct = NetError::from(ureq::Error::Rustls(invalid(rustls::CertificateError::UnknownIssuer)));
        assert!(direct.to_string().starts_with("this computer doesn't trust"), "{direct}");
    }

    #[test]
    fn other_certificate_errors_are_named_without_the_advice() {
        let e = NetError::from(ureq::Error::Rustls(invalid(rustls::CertificateError::Expired)));
        assert_eq!(e.to_string(), "this computer didn't accept the server's certificate (Expired)");
    }

    #[test]
    fn other_errors_keep_their_own_text() {
        let refused = ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused"));
        let text = refused.to_string();
        assert_eq!(NetError::from(refused), NetError::Network(text));
        let tls = ureq::Error::Rustls(rustls::Error::DecryptError);
        let text = tls.to_string();
        assert_eq!(NetError::from(tls), NetError::Network(text));
    }

    #[test]
    fn a_part_of_a_file_with_a_login() {
        let headers = "Content-Type: video/mp4\r\nContent-Range: bytes 2-4/9\r\n".to_string();
        let (url, server) = serve_with(206, headers, "abc");
        let d = get(Service::VideoStreams, &url).range(2, Some(4)).login("me", "secret").stream().unwrap();
        assert_eq!((d.content_type.as_str(), d.content_range.as_deref()), ("video/mp4", Some("bytes 2-4/9")));
        assert_eq!(d.url, url);
        let sent = server.join().unwrap().join("\n").to_lowercase();
        assert!(sent.contains("range: bytes=2-4"), "{sent}");
        assert!(sent.contains("authorization: basic bwu6c2vjcmv0"), "{sent}");
    }

    #[test]
    fn a_login_is_not_sent_on_to_another_server() {
        let (second, asked) = serve_once(200, "video");
        let (first, _) = serve_with(302, format!("Location: {second}\r\n"), "");
        let d = get(Service::VideoStreams, &first).login("me", "secret").stream().unwrap();
        assert_eq!(d.url, second);
        let sent = asked.join().unwrap().join("\n").to_lowercase();
        assert!(!sent.contains("authorization"), "{sent}");
    }

    #[test]
    fn a_post_brings_the_answer_and_where_it_is() {
        let (url, server) = serve_with(201, "Location: /session/1\r\n".into(), "v=0");
        let p = post(Service::VideoStreams, &url, "application/sdp", "offer", None).unwrap();
        assert_eq!(p.body, "v=0");
        assert_eq!(p.location.unwrap(), url.replace("/x", "/session/1"));
        assert!(server.join().unwrap()[0].starts_with("POST /x"));
    }

    #[test]
    fn a_posts_location_is_relative_to_the_server_that_answered() {
        let (second, _) = serve_with(201, "Location: 7\r\n".into(), "v=0");
        let (first, _) = serve_with(307, format!("Location: {second}\r\n"), "");
        let p = post(Service::VideoStreams, &first, "application/sdp", "offer", None).unwrap();
        assert_eq!((p.location.unwrap(), p.url), (second.replace("/x", "/7"), second));
    }

    #[test]
    fn a_password_stays_with_its_scheme_host_and_port() {
        for (a, b) in [("https://cam.example/a", "HTTPS://Cam.Example:443/b"), ("http://[::1]/a", "http://[::1]:80/")] {
            assert!(same_origin(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("https://cam.example/a", "http://cam.example/a"),
            ("http://cam.example:81/", "http://cam.example/"),
            ("http://cam.example/", "http://other.example/"),
            ("cam", "cam"),
        ] {
            assert!(!same_origin(a, b), "{a} {b}");
        }
    }

    #[test]
    fn a_name_that_leads_to_this_pc_is_refused_unless_it_says_so() {
        use ureq::unversioned::resolver::Resolver;
        use ureq::unversioned::transport::NextTimeout;
        let resolve = |url: &str| {
            let timeout = NextTimeout::default();
            NotThisPc::default().resolve(&url.parse().unwrap(), &agent_config(), timeout)
        };
        assert!(resolve("http://localhost:1/").is_ok());
        assert!(resolve("http://127.0.0.1:1/").is_ok());
        // Another way to write 127.0.0.1, which the name check doesn't know (no DNS is asked).
        assert!(resolve("http://[::ffff:127.0.0.1]:1/").is_err());
        assert!(resolve("http://0.0.0.0:1/").is_err());
    }

    /// One-shot HTTP server on 127.0.0.1: answers `status` with `body`, returns the request's
    /// headers.
    fn serve_once(status: u16, body: &'static str) -> (String, std::thread::JoinHandle<Vec<String>>) {
        serve_with(status, String::new(), body)
    }

    /// [`serve_once`] with extra header lines (each ending in `\r\n`).
    fn serve_with(status: u16, headers: String, body: &'static str) -> (String, std::thread::JoinHandle<Vec<String>>) {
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
            // The request's body too: closing with some of it unread resets the connection.
            let len = lines
                .iter()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
            r.read_exact(&mut vec![0; len.unwrap_or(0)]).unwrap();
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            lines
        });
        (url, h)
    }

    #[test]
    fn a_redirect_goes_through_the_gate_too() {
        // To the PC itself: followed.
        let (end, h2) = serve_once(200, "there");
        let (start, h1) = serve_with(302, format!("Location: {end}\r\n"), "");
        assert_eq!(get(Service::ParamDocs, &start).text().unwrap(), "there");
        h1.join().unwrap();
        h2.join().unwrap();
        // To a host that isn't the service's: refused, nothing sent there.
        let (start, h) = serve_with(302, "Location: http://elsewhere.example/x\r\n".into(), "");
        assert!(matches!(
            get(Service::ParamDocs, &start).text(),
            Err(NetError::Refused(Refusal::RedirectedElsewhere))
        ));
        h.join().unwrap();
    }

    #[test]
    fn a_location_is_made_absolute() {
        let base = "https://a.example:8080/dir/file.zip?q=1";
        assert_eq!(resolve_location(base, "https://b.example/x").as_deref(), Some("https://b.example/x"));
        assert_eq!(resolve_location(base, "//b.example/x").as_deref(), Some("https://b.example/x"));
        assert_eq!(resolve_location(base, "/x").as_deref(), Some("https://a.example:8080/x"));
        assert_eq!(resolve_location(base, "other.zip").as_deref(), Some("https://a.example:8080/dir/other.zip"));
        assert_eq!(resolve_location("https://a.example", "x").as_deref(), Some("https://a.example/x"));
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

    #[test]
    fn a_stream_connects_through_the_gate_and_is_counted() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let before = stats().into_iter().find(|(s, _)| *s == Service::NtripCasters).map_or(0, |(_, st)| st.requests);
        let s = connect_tcp(Service::NtripCasters, &format!("http://127.0.0.1:{port}/MOUNT")).unwrap();
        assert_eq!(s.peer_addr().unwrap().port(), port);
        let after = stats().into_iter().find(|(s, _)| *s == Service::NtripCasters).unwrap().1.requests;
        assert_eq!(after, before + 1);
        assert_eq!(connect_tcp(Service::NtripCasters, "caster.example:2101").unwrap_err(), NetError::BadUrl);
        // A service with hosts of its own keeps to them for streams too (not NoaaRadar: another
        // test counts its refusals exactly, and tests run in parallel).
        assert_eq!(
            connect_tcp(Service::IemRadar, "http://example.com:80/").unwrap_err(),
            NetError::Refused(Refusal::NotItsAddress)
        );
    }
}
