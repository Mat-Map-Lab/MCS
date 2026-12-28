//! GCS relay: shares the vehicle link with other ground stations, as MAVProxy's `--out` does, but
//! with the control decided per endpoint (SETTINGS > GCS Relay).
//!
//! * **Endpoints** (a UDP server, UDP to a fixed address, a TCP server, a serial port, a web
//!   server for browsers: `web.rs`) each get
//!   every message the vehicle sends, re-encoded with the sender's own system / component id.
//! * **What a secondary sends back** depends on its endpoint's [`RelayAccess`]: `Monitor` sends
//!   nothing to the vehicle (commands are refused to the secondary at once: COMMAND_ACK or
//!   MISSION_ACK denied, the current PARAM_VALUE, and a status text now and then); `Control` sends
//!   everything, under the secondary's own ids.
//! * **Answered reads** (`answer_reads`): parameter, mission and single-message requests are
//!   answered by MCS from what it overheard on the link, so a secondary has up-to-date data
//!   without loading the radio. The relay never asks the vehicle for anything itself: what MCS
//!   hasn't read (its parameter list, say) can't be answered.
//! * A secondary using MCS's own system id (255 unless changed) is flagged in the status, and announced while its
//!   endpoint has control: the vehicle's answers to the two can't be told apart.
//!
//! Threads: one writer per endpoint (a bounded queue: a slow serial port drops telemetry, never
//! blocks the link's reader), one reader per transport (and per TCP client). Nothing here runs
//! on the link's reader thread but a cache update and a queue push.

#![allow(deprecated)] // REQUEST_AUTOPILOT_CAPABILITIES, GET_HOME_POSITION, MISSION_ITEM: what GCSs still send

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use mcs_util::log_throttle::{LogThrottle, skipped_note};
use mcs_vehicle::ftp;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::gcs_sysid;
use mcs_vehicle::link_tap::LinkTap;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage};
use mcs_vehicle::mavlink::{self, MavHeader, MavlinkReader, Message, MessageData};
use mcs_vehicle::params::id_str;
use mcs_vehicle::serial::ReadWhenReady;
use mcs_vehicle::vehicle::is_vehicle_heartbeat;

#[cfg(not(target_arch = "wasm32"))]
mod certificate;
#[cfg_attr(target_arch = "wasm32", path = "web_none.rs")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
mod wire;
pub use mcs_vehicle::page_link::RelayAccess;
use mcs_vehicle::page_link::Said;
use web::Web;

// ------------------------------------------------------------------ settings and status

/// SETTINGS > GCS Relay: the endpoints other ground stations connect to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayConfig {
    /// Off: no endpoint runs (each keeps its settings).
    pub enabled: bool,
    pub endpoints: Vec<RelayEndpoint>,
}

/// One place a secondary ground station connects to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayEndpoint {
    /// Chosen by the UI; names the endpoint in [`RelayStatus`] and [`Relay::kick`].
    pub id: String,
    pub enabled: bool,
    pub transport: RelayTransport,
    pub access: RelayAccess,
    /// Answer parameter, mission and single-message reads from what MCS has heard, never asking
    /// the vehicle.
    pub answer_reads: bool,
    /// Servers only: the addresses allowed to connect (empty: any).
    pub allowed_ips: Vec<String>,
}

/// How secondaries reach an endpoint. Serialized as `{"kind":"udpServer","port":14552,…}` etc.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RelayTransport {
    /// Listen for UDP; a ground station that sends anything (its heartbeat) gets the stream.
    UdpServer {
        port: u16,
        /// Bind to 127.0.0.1 only (programs on this PC).
        #[serde(rename = "localOnly")]
        local_only: bool,
    },
    /// Send UDP to an address (Mission Planner's "UDP" connection listens on 14550).
    UdpClient { host: String, port: u16 },
    /// Listen for TCP connections.
    TcpServer {
        port: u16,
        #[serde(rename = "localOnly")]
        local_only: bool,
    },
    /// A serial port (a USB serial cable or radio to the other PC).
    Serial { port: String, baud: u32 },
    /// Serve MCS's page to web browsers, each a ground station once it is paired.
    Web {
        port: u16,
        #[serde(rename = "localOnly")]
        local_only: bool,
    },
}

impl RelayTransport {
    pub fn describe(&self) -> String {
        match self {
            Self::UdpServer { port, local_only } => format!("UDP server {}:{port}", if *local_only { "127.0.0.1" } else { "" }),
            Self::UdpClient { host, port } => format!("UDP to {host}:{port}"),
            Self::TcpServer { port, local_only } => format!("TCP server {}:{port}", if *local_only { "127.0.0.1" } else { "" }),
            Self::Serial { port, baud } => format!("{port} @ {baud}"),
            Self::Web { port, local_only } => format!("web browser {}:{port}", if *local_only { "127.0.0.1" } else { "" }),
        }
    }

    /// Without the address: log lines go into public bug reports.
    fn describe_for_log(&self) -> String {
        match self {
            Self::UdpClient { port, .. } => format!("UDP to port {port}"),
            other => other.describe(),
        }
    }

    fn is_server(&self) -> bool {
        matches!(self, Self::UdpServer { .. } | Self::TcpServer { .. } | Self::Web { .. })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayStatus {
    pub endpoints: Vec<RelayEndpointStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayEndpointStatus {
    pub id: String,
    /// Open and serving.
    pub running: bool,
    /// Why it couldn't open, or stopped (the port is taken, the serial port went away).
    pub error: Option<String>,
    /// The port a server listens on (the one picked when its setting is 0).
    pub local_port: Option<u16>,
    /// What a browser is paired with, on a web browser endpoint.
    pub pairing_code: Option<String>,
    /// The fingerprint of its certificate, as browsers show it; None: it isn't encrypted.
    pub fingerprint: Option<String>,
    pub clients: Vec<RelayClientStatus>,
}

/// A ground station on an endpoint.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayClientStatus {
    pub id: u64,
    /// Its IP address and port, or the serial port.
    pub address: String,
    /// Its MAVLink ids, once it sent something.
    pub sysid: Option<u8>,
    pub compid: Option<u8>,
    /// It uses MCS's own system id (255 unless changed in SETTINGS > General): the vehicle's answers to either go to both.
    pub same_sysid_as_mcs: bool,
    /// Milliseconds since it last sent something (None: never).
    pub heard_ms_ago: Option<u64>,
    /// Messages sent on to the vehicle (control).
    pub to_vehicle: u64,
    /// Messages kept from the vehicle (monitor).
    pub blocked: u64,
    /// Requests MCS answered itself.
    pub answered: u64,
}

// ------------------------------------------------------------------ the relay

/// Sends a secondary's message to the vehicle under the secondary's own ids.
pub type ToVehicle = Arc<dyn Fn(&MavHeader, &MavMessage) -> Result<(), String> + Send + Sync>;
/// A message for the user (severity as MAV_SEVERITY, text).
pub type Notice = Arc<dyn Fn(u8, String) + Send + Sync>;

/// Queued messages per endpoint; when full, telemetry is dropped (a slow serial port).
const QUEUE: usize = 2048;
/// How long reads wait, so threads see `stop`.
const POLL: Duration = Duration::from_millis(200);
/// A UDP server client silent this long is forgotten (ground stations send a heartbeat a second).
const UDP_CLIENT_TIMEOUT: Duration = Duration::from_secs(15);
/// How often a monitor-only secondary is told (status text) that it can't command.
const NOTICE_EVERY: Duration = Duration::from_secs(10);
/// A TCP client that takes longer than this to accept a frame is disconnected (it stopped
/// reading): one slow client never holds up the others.
const TCP_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
/// Pause between the PARAM_VALUEs of a list answered from the cache (about 1000 a second).
const PARAM_PACE: Duration = Duration::from_millis(1);

/// A file of MCS's page, compressed with brotli.
#[derive(Debug, Clone, Copy)]
pub struct PageFile {
    pub name: &'static str,
    pub br: &'static [u8],
}

/// The descriptions of a vehicle's parameters, as JSON for the page; None: the PC has none.
pub type ParamDocs = Arc<dyn Fn(u8) -> Option<Vec<u8>> + Send + Sync>;

/// What a paired browser can get.
#[derive(Clone, Default)]
struct Gives {
    page: &'static [PageFile],
    param_docs: Option<ParamDocs>,
}

pub struct Relay {
    core: Arc<Core>,
    endpoints: Mutex<Vec<Endpoint>>,
    /// The running endpoints' queues, for [`LinkTap::received`] (never waits on `endpoints`).
    outs: RwLock<Vec<SyncSender<Out>>>,
    /// The endpoints by id, for [`Relay::status`] and [`Relay::kick`]: never wait on a
    /// [`Relay::configure`] that is opening ports.
    views: RwLock<Vec<(String, Arc<EpShared>)>>,
}

struct Core {
    cache: Mutex<Cache>,
    to_vehicle: ToVehicle,
    notice: Notice,
    next_client: AtomicU64,
    /// Counts link changes ([`LinkTap::cleared`]): answers made for an earlier link are dropped.
    epoch: AtomicU64,
    /// What browsers are given; empty: this MCS was built without it.
    gives: RwLock<Gives>,
    /// Where the certificate of web browser endpoints is kept.
    folder: RwLock<Option<PathBuf>>,
    /// Encrypted for this PC only too.
    #[cfg(test)]
    always_encrypted: AtomicBool,
    /// The system ids browsers have now.
    given: Mutex<BTreeSet<u8>>,
    /// The system ids other ground stations chose, connected now or before.
    heard: Mutex<BTreeSet<u8>>,
}

impl Core {
    fn encrypts(&self, local_only: bool) -> bool {
        #[cfg(test)]
        if self.always_encrypted.load(Ordering::Relaxed) {
            return true;
        }
        !local_only
    }
}

/// A browser's system id, its own until this is dropped.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct GivenId {
    id: u8,
    core: Arc<Core>,
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl GivenId {
    /// From 254 down: not MCS's own, a vehicle's or another browser's, nor one another ground
    /// station uses while there are others. None: all are taken.
    fn take(core: &Arc<Core>) -> Option<GivenId> {
        let vehicles: Vec<u8> = {
            let cache = core.cache.lock().unwrap_or_else(PoisonError::into_inner);
            cache.autopilots.keys().copied().collect()
        };
        let mut given = core.given.lock().unwrap_or_else(PoisonError::into_inner);
        let free = |id: &u8| *id != gcs_sysid() && !vehicles.contains(id) && !given.contains(id);
        let heard = core.heard.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut ids = (200..=254).rev().filter(free);
        let first = ids.next()?;
        let id = std::iter::once(first).chain(ids).find(|id| !heard.contains(id)).unwrap_or(first);
        given.insert(id);
        Some(GivenId { id, core: core.clone() })
    }
}

impl Drop for GivenId {
    fn drop(&mut self) {
        self.core.given.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.id);
    }
}

impl Relay {
    /// The relay of this Hub's link, with no endpoint yet. Before a link opens: what passed
    /// earlier it hasn't heard.
    pub fn attach(hub: &Hub) -> Arc<Relay> {
        let (vehicle, user) = (hub.tap_sender(), hub.tap_sender());
        let relay = Arc::new(Relay::new(
            Arc::new(move |h, m| vehicle.send_as(h, m)),
            Arc::new(move |severity, text| user.notice(severity, text)),
        ));
        if !hub.set_tap(relay.clone()) {
            log::error!("the GCS relay hears nothing: the link is shared already");
        }
        relay
    }

    pub fn new(to_vehicle: ToVehicle, notice: Notice) -> Relay {
        Relay {
            core: Arc::new(Core {
                cache: Mutex::default(),
                to_vehicle,
                notice,
                next_client: AtomicU64::new(1),
                epoch: AtomicU64::new(0),
                gives: RwLock::default(),
                folder: RwLock::default(),
                #[cfg(test)]
                always_encrypted: AtomicBool::default(),
                given: Mutex::default(),
                heard: Mutex::default(),
            }),
            endpoints: Mutex::default(),
            outs: RwLock::default(),
            views: RwLock::default(),
        }
    }

    /// What web browser endpoints serve.
    pub fn set_page(&self, files: &'static [PageFile]) {
        self.core.gives.write().unwrap_or_else(PoisonError::into_inner).page = files;
    }

    /// Where they keep their certificate, before any opens. Without it, each time they open they have
    /// a new one, and browsers ask again whether to trust it.
    pub fn set_folder(&self, folder: PathBuf) {
        *self.core.folder.write().unwrap_or_else(PoisonError::into_inner) = Some(folder);
    }

    /// Where their pages get a vehicle's parameter descriptions. Runs on a browser's thread, and must
    /// not wait for the network: closing the endpoint waits for it.
    pub fn set_param_docs(&self, docs: ParamDocs) {
        self.core.gives.write().unwrap_or_else(PoisonError::into_inner).param_docs = Some(docs);
    }

    /// Whether they have anything to serve.
    pub fn has_page(&self) -> bool {
        !self.core.gives.read().unwrap_or_else(PoisonError::into_inner).page.is_empty()
    }

    /// Run the endpoints `config` asks for: ones that changed transport (or failed) are opened
    /// again, the others keep their clients and take the new access settings at once.
    pub fn configure(&self, config: &RelayConfig) -> Result<RelayStatus, String> {
        let mut ids = HashSet::new();
        for e in &config.endpoints {
            if !ids.insert(e.id.as_str()) {
                return Err(format!("two endpoints have the id {}", e.id));
            }
        }
        let wanted: Vec<&RelayEndpoint> = config.endpoints.iter().filter(|e| config.enabled && e.enabled).collect();
        // Only what is to run is checked: turning the relay or an endpoint off always works.
        for e in &wanted {
            parse_ips(&e.allowed_ips)?;
        }
        let mut endpoints = self.endpoints.lock().unwrap_or_else(PoisonError::into_inner);
        let before = endpoints.len();
        // Those taken out stop (threads joined) as they are dropped, before a port opens again.
        endpoints.retain(|ep| {
            ep.shared.error.lock().unwrap_or_else(PoisonError::into_inner).is_none()
                && wanted.iter().any(|w| w.id == ep.config.id && w.transport == ep.config.transport)
        });
        let stopped = before - endpoints.len();
        for w in wanted {
            match endpoints.iter_mut().find(|ep| ep.config.id == w.id) {
                Some(ep) => {
                    *ep.shared.settings.write().unwrap_or_else(PoisonError::into_inner) = Settings::of(w);
                    ep.config = w.clone();
                    ep.shared.revoke_disallowed();
                }
                None => endpoints.push(Endpoint::start(w.clone(), self.core.clone())),
            }
        }
        *self.outs.write().unwrap_or_else(PoisonError::into_inner) = endpoints
            .iter()
            .filter(|ep| ep.shared.error.lock().unwrap_or_else(PoisonError::into_inner).is_none())
            .map(|ep| ep.shared.out.clone())
            .collect();
        *self.views.write().unwrap_or_else(PoisonError::into_inner) = endpoints.iter().map(|ep| (ep.config.id.clone(), ep.shared.clone())).collect();
        let running = endpoints
            .iter()
            .filter(|ep| ep.shared.error.lock().unwrap_or_else(PoisonError::into_inner).is_none())
            .count();
        if stopped > 0 || running > 0 {
            log::info!("gcs relay: {running} endpoint(s) running");
        }
        Ok(status_of(&self.views.read().unwrap_or_else(PoisonError::into_inner)))
    }

    pub fn status(&self) -> RelayStatus {
        status_of(&self.views.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Disconnect a ground station from a server endpoint; its address can't connect again until
    /// the endpoint is opened again.
    pub fn kick(&self, endpoint: &str, client: u64) -> Result<(), String> {
        let ep = self
            .views
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(id, _)| id == endpoint)
            .map(|(_, ep)| ep.clone())
            .ok_or("that endpoint isn't running")?;
        if !ep.server {
            return Err("only a server endpoint's ground stations can be disconnected (turn this one off instead)".into());
        }
        let c = ep.remove_client(client).ok_or("that ground station isn't connected")?;
        if let Some(ip) = c.ip {
            ep.kicked.lock().unwrap_or_else(PoisonError::into_inner).insert(ip);
            if let Some(web) = &ep.web {
                web.forget(ip);
            }
        }
        c.close();
        ep.say(6, format!("disconnected the ground station {}", c.who()));
        Ok(())
    }
}

impl LinkTap for Relay {
    /// Every message the vehicle side of the link sent: noted, and passed to every endpoint.
    /// Runs on the link's reader thread: a cache update and queue pushes only.
    fn received(&self, h: &MavHeader, m: &MavMessage) {
        let epoch = {
            let mut cache = self.core.cache.lock().unwrap_or_else(PoisonError::into_inner);
            cache.vehicle_side(h, m);
            self.core.epoch.load(Ordering::SeqCst) // changes under this lock
        };
        let outs = self.outs.read().unwrap_or_else(PoisonError::into_inner);
        for out in outs.iter() {
            // Full: dropped (telemetry comes again).
            let _ = out.try_send(Out::All {
                epoch,
                header: *h,
                msg: m.clone(),
            });
        }
    }

    /// Every message sent to the vehicle (by MCS, or a secondary with control): noted only, so
    /// the mission written to the vehicle is known.
    fn sent(&self, h: &MavHeader, m: &MavMessage) {
        self.core.cache.lock().unwrap_or_else(PoisonError::into_inner).ground_side(h, m);
    }

    /// A component's parameter list read without PARAM_VALUEs on the link (MAVFTP), numbered in
    /// its order: answered as heard ones are, and kept up to date by name from then on.
    fn params_read(&self, sysid: u8, compid: u8, values: Vec<apm::PARAM_VALUE_DATA>) {
        let count = values.len() as u16;
        let table = ParamTable {
            count,
            by_index: values.into_iter().enumerate().map(|(i, p)| (i as u16, p)).collect(),
            by_name: true,
        };
        self.core
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .params
            .insert((sysid, compid), table);
    }

    /// The link closed: what was heard on it no longer describes a vehicle, and messages still
    /// queued from it are dropped.
    fn cleared(&self) {
        let mut cache = self.core.cache.lock().unwrap_or_else(PoisonError::into_inner);
        *cache = Cache::default();
        self.core.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// The ports close, and the threads end.
    fn closing(&self) {
        let _ = self.configure(&RelayConfig::default());
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.outs.write().unwrap_or_else(PoisonError::into_inner).clear();
        self.views.write().unwrap_or_else(PoisonError::into_inner).clear();
        self.endpoints.lock().unwrap_or_else(PoisonError::into_inner).clear(); // each Endpoint stops when dropped
    }
}

fn status_of(endpoints: &[(String, Arc<EpShared>)]) -> RelayStatus {
    RelayStatus {
        endpoints: endpoints
            .iter()
            .map(|(id, ep)| {
                let error = ep.error.lock().unwrap_or_else(PoisonError::into_inner).clone();
                RelayEndpointStatus {
                    id: id.clone(),
                    running: error.is_none(),
                    error,
                    local_port: ep.local_port,
                    pairing_code: ep.web.as_ref().map(Web::code),
                    fingerprint: ep.web.as_ref().and_then(Web::fingerprint),
                    clients: ep.clients.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|c| c.status()).collect(),
                }
            })
            .collect(),
    }
}

fn parse_ips(list: &[String]) -> Result<Vec<IpAddr>, String> {
    list.iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<IpAddr>().map_err(|_| format!("{s} is not an IP address")))
        .collect()
}

// ------------------------------------------------------------------ endpoints

#[derive(Clone)]
struct Settings {
    access: RelayAccess,
    answer_reads: bool,
    allowed: Vec<IpAddr>,
}

impl Settings {
    fn of(e: &RelayEndpoint) -> Settings {
        Settings {
            access: e.access,
            answer_reads: e.answer_reads,
            allowed: parse_ips(&e.allowed_ips).unwrap_or_default(),
        }
    }
}

enum Out {
    /// From the vehicle, to every client, heard during link `epoch`: dropped once the link changed.
    All { epoch: u64, header: MavHeader, msg: MavMessage },
    /// Made by MCS for one client (an answer, a refusal, a notice), during link `epoch`:
    /// dropped once the link changed.
    To {
        client: u64,
        epoch: u64,
        header: MavHeader,
        msg: MavMessage,
    },
}

struct Endpoint {
    config: RelayEndpoint,
    shared: Arc<EpShared>,
    threads: Vec<JoinHandle<()>>,
}

struct EpShared {
    label: String,
    log_label: String,
    settings: RwLock<Settings>,
    stop: AtomicBool,
    clients: Mutex<Vec<Arc<Client>>>,
    /// Addresses disconnected by the user, kept out until the endpoint opens again.
    kicked: Mutex<HashSet<IpAddr>>,
    out: SyncSender<Out>,
    error: Mutex<Option<String>>,
    local_port: Option<u16>,
    /// A UDP / TCP / web server (ground stations connect to it; allowed addresses apply).
    server: bool,
    /// Of a web browser endpoint.
    web: Option<Web>,
    /// Reader threads of TCP clients.
    client_threads: Mutex<Vec<JoinHandle<()>>>,
    core: Arc<Core>,
}

impl Endpoint {
    /// Open the transport and start its threads; one that can't open is kept with its error.
    fn start(config: RelayEndpoint, core: Arc<Core>) -> Endpoint {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let label = config.transport.describe();
        let log_label = config.transport.describe_for_log();
        let mut opened = Transport::open(&config.transport, &core);
        let web = match &mut opened {
            Ok(Transport::Web(_, p)) => p.take(),
            _ => None,
        };
        let local_port = opened.as_ref().ok().and_then(Transport::local_port);
        let shared = Arc::new(EpShared {
            label,
            log_label,
            settings: RwLock::new(Settings::of(&config)),
            stop: AtomicBool::new(false),
            clients: Mutex::default(),
            kicked: Mutex::default(),
            out: tx,
            error: Mutex::new(None),
            local_port,
            server: config.transport.is_server(),
            web,
            client_threads: Mutex::default(),
            core,
        });
        let reader = match opened.and_then(|t| t.reader(&shared)) {
            Ok(r) => r,
            Err(e) => {
                let text = if e.kind() == io::ErrorKind::AddrInUse {
                    "that port is already in use by another program".to_string()
                } else {
                    e.to_string()
                };
                log::warn!("gcs relay {}: could not open: {text}", shared.log_label);
                (shared.core.notice)(4, format!("GCS relay {}: could not open: {text}", shared.label));
                *shared.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
                return Endpoint {
                    config,
                    shared,
                    threads: Vec::new(),
                };
            }
        };
        let mut threads = Vec::new();
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| std::thread::Builder::new().name(name.into()).spawn(f);
        let reader = spawn("relay-reader", reader);
        let writer = {
            let shared = shared.clone();
            spawn("relay-writer", Box::new(move || writer_loop(&shared, rx)))
        };
        for t in [reader, writer] {
            match t {
                Ok(t) => threads.push(t),
                Err(e) => {
                    shared.stop.store(true, Ordering::Relaxed);
                    *shared.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(format!("could not start: {e}"));
                }
            }
        }
        log::info!("gcs relay {}: open ({:?})", shared.log_label, config.access);
        Endpoint { config, shared, threads }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for c in self.shared.clients.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            c.close();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        for t in self.shared.client_threads.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            let _ = t.join();
        }
    }
}

impl EpShared {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// A message to the user about this endpoint (and the system log at info and up).
    fn say(&self, severity: u8, text: String) {
        log::info!("gcs relay {}: {text}", self.log_label);
        (self.core.notice)(severity, format!("GCS relay {}: {text}", self.label));
    }

    fn allowed(&self, ip: IpAddr) -> bool {
        let settings = self.settings.read().unwrap_or_else(PoisonError::into_inner);
        (settings.allowed.is_empty() || settings.allowed.contains(&ip)) && !self.kicked.lock().unwrap_or_else(PoisonError::into_inner).contains(&ip)
    }

    fn add_client(&self, address: String, ip: Option<IpAddr>, sink: Sink, expires: bool) -> Arc<Client> {
        self.add_client_as(None, address, ip, sink, expires)
    }

    /// `given`: a browser's id.
    fn add_client_as(&self, given: Option<GivenId>, address: String, ip: Option<IpAddr>, sink: Sink, expires: bool) -> Arc<Client> {
        let c = Arc::new(Client {
            given,
            id: self.core.next_client.fetch_add(1, Ordering::Relaxed),
            address,
            ip,
            sink,
            expires,
            state: Mutex::new(ClientState::default()),
            seq: Mutex::default(),
            param_reply: AtomicU64::new(0),
        });
        self.clients.lock().unwrap_or_else(PoisonError::into_inner).push(c.clone());
        c
    }

    /// Disconnect the ground stations the allowed addresses no longer include (they changed).
    fn revoke_disallowed(&self) {
        if !self.server {
            return;
        }
        let gone: Vec<_> = self
            .clients
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|c| c.ip.is_some_and(|ip| !self.allowed(ip)))
            .cloned()
            .collect();
        for c in gone {
            self.remove_client(c.id);
            c.close();
            self.say(6, format!("disconnected the ground station {}: its address is no longer allowed", c.who()));
        }
    }

    fn remove_client(&self, id: u64) -> Option<Arc<Client>> {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        let i = clients.iter().position(|c| c.id == id)?;
        Some(clients.remove(i))
    }

    /// A message made for one client (blocks while the queue is full: answers aren't dropped).
    fn send_to(&self, client: &Client, header: MavHeader, msg: MavMessage) {
        let epoch = self.core.epoch.load(Ordering::SeqCst);
        let _ = self.out.send(Out::To {
            client: client.id,
            epoch,
            header,
            msg,
        });
    }

    /// What a page is told of itself.
    fn said(&self, sysid: u8) -> Said {
        Said::Station {
            sysid,
            access: self.settings.read().unwrap_or_else(PoisonError::into_inner).access,
            epoch: self.core.epoch.load(Ordering::SeqCst),
        }
    }

    fn client_left(&self, c: &Client) {
        if self.remove_client(c.id).is_some() && c.state.lock().unwrap_or_else(PoisonError::into_inner).sysid.is_some() {
            self.say(6, format!("the ground station {} left", c.who()));
        }
    }
}

/// Where a client's bytes go.
enum Sink {
    Udp(Arc<UdpSocket>, SocketAddr),
    Stream(Mutex<Box<dyn Write + Send>>, Option<TcpStream>),
    /// A page's WebSocket.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Web(web::Socket),
}

struct Client {
    /// The system id of a browser, whatever it writes in its messages.
    given: Option<GivenId>,
    id: u64,
    address: String,
    ip: Option<IpAddr>,
    sink: Sink,
    /// Forgotten after [`UDP_CLIENT_TIMEOUT`] of silence (UDP server clients).
    expires: bool,
    state: Mutex<ClientState>,
    /// Per sender (sysid, compid): what is added to its sequence numbers, and the last one sent.
    /// MCS's own answers take a number of their own, so the secondary sees no gap (no "lost"
    /// packets) while gaps upstream still show.
    seq: Mutex<HashMap<(u32, u8), (u8, u8)>>,
    /// Counts the parameter lists asked for: a list being sent stops when another is asked for.
    param_reply: AtomicU64,
}

#[derive(Default)]
struct ClientState {
    sysid: Option<u8>,
    compid: Option<u8>,
    heard: Option<Instant>,
    warned_sysid: bool,
    told_blocked: bool,
    last_notice: Option<Instant>,
    to_vehicle: u64,
    blocked: u64,
    answered: u64,
}

impl Client {
    fn status(&self) -> RelayClientStatus {
        let s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        RelayClientStatus {
            id: self.id,
            address: self.address.clone(),
            sysid: s.sysid,
            compid: s.compid,
            same_sysid_as_mcs: s.sysid == Some(gcs_sysid()),
            heard_ms_ago: s.heard.map(|t| t.elapsed().as_millis() as u64),
            to_vehicle: s.to_vehicle,
            blocked: s.blocked,
            answered: s.answered,
        }
    }

    /// "(system id 255)" for messages and logs: never the address (logs go into bug reports).
    fn who(&self) -> String {
        match self.state.lock().unwrap_or_else(PoisonError::into_inner).sysid {
            Some(id) => format!("(system id {id})"),
            None => "(not heard yet)".into(),
        }
    }

    /// The frame for one message, with this client's sequence number for its sender.
    fn frame(&self, h: &MavHeader, m: &MavMessage, made_here: bool) -> Vec<u8> {
        let mut seqs = self.seq.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = seqs.entry((h.system_id, h.component_id)).or_insert((0, h.sequence.wrapping_sub(1)));
        let seq = if made_here {
            entry.0 = entry.0.wrapping_add(1);
            entry.1.wrapping_add(1)
        } else {
            h.sequence.wrapping_add(entry.0)
        };
        entry.1 = seq;
        let mut buf = Vec::with_capacity(64);
        let _ = mavlink::write_v2_msg(&mut buf, MavHeader { sequence: seq, ..*h }, m);
        buf
    }

    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        match &self.sink {
            Sink::Udp(socket, to) => socket.send_to(bytes, to).map(|_| ()),
            Sink::Stream(w, _) => w.lock().unwrap_or_else(PoisonError::into_inner).write_all(bytes),
            Sink::Web(socket) => socket.mavlink(bytes),
        }
    }

    fn close(&self) {
        match &self.sink {
            Sink::Stream(_, Some(tcp)) => _ = tcp.shutdown(Shutdown::Both),
            Sink::Web(socket) => socket.close(),
            _ => {}
        }
    }
}

fn writer_loop(ep: &EpShared, rx: Receiver<Out>) {
    let mut last_prune = Instant::now();
    let mut told = ep.core.epoch.load(Ordering::SeqCst);
    while !ep.stopping() {
        match rx.recv_timeout(POLL) {
            Ok(out) => {
                // Pages hear of another link before anything that was heard on it.
                let now = ep.core.epoch.load(Ordering::SeqCst);
                if now != told {
                    told = now;
                    say_to_pages(ep);
                }
                // Of the link before: its vehicle may not be this one.
                let (Out::All { epoch, .. } | Out::To { epoch, .. }) = &out;
                if *epoch != ep.core.epoch.load(Ordering::SeqCst) {
                    continue;
                }
                let clients = ep.clients.lock().unwrap_or_else(PoisonError::into_inner).clone();
                for c in clients {
                    let bytes = match &out {
                        Out::All { header, msg, .. } => c.frame(header, msg, false),
                        Out::To { client, header, msg, .. } if *client == c.id => c.frame(header, msg, true),
                        Out::To { .. } => continue,
                    };
                    if let Err(e) = c.write(&bytes) {
                        match (&c.sink, e.kind()) {
                            // UDP: nobody listening right now; a full serial port: this frame is dropped.
                            (Sink::Udp(..), _) | (Sink::Stream(_, None), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {}
                            // TCP, including one that stopped reading: it would hold up the others.
                            (Sink::Stream(_, Some(_)) | Sink::Web(..), _) => {
                                c.close();
                                ep.client_left(&c);
                            }
                            (Sink::Stream(_, None), _) => {
                                static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(30));
                                if let Some(skipped) = THROTTLE.allow() {
                                    log::warn!("gcs relay {}: write failed: {e}{}", ep.log_label, skipped_note(skipped));
                                }
                            }
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if last_prune.elapsed() >= Duration::from_secs(1) {
            last_prune = Instant::now();
            let quiet: Vec<_> = ep
                .clients
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter(|c| {
                    c.expires
                        && c.state
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .heard
                            .is_none_or(|t| t.elapsed() > UDP_CLIENT_TIMEOUT)
                })
                .cloned()
                .collect();
            for c in quiet {
                ep.client_left(&c);
            }
            say_to_pages(ep);
        }
    }
}

/// Each second, and when the link changed: what they may do now, and that this PC is still there.
fn say_to_pages(ep: &EpShared) {
    if ep.web.is_none() {
        return;
    }
    let clients = ep.clients.lock().unwrap_or_else(PoisonError::into_inner).clone();
    for c in clients {
        if let (Sink::Web(socket), Some(given)) = (&c.sink, &c.given)
            && socket.say(ep.said(given.id)).is_err()
        {
            c.close();
            ep.client_left(&c);
        }
    }
}

// ------------------------------------------------------------------ transports

enum Transport {
    UdpServer(Arc<UdpSocket>),
    UdpClient(Arc<UdpSocket>, SocketAddr, String),
    TcpServer(TcpListener),
    Serial(Box<dyn serialport::SerialPort>, String),
    Web(TcpListener, Option<Web>),
}

fn bind_ip(local_only: bool) -> IpAddr {
    IpAddr::V4(if local_only { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED })
}

impl Transport {
    fn open(t: &RelayTransport, core: &Core) -> io::Result<Transport> {
        Ok(match t {
            RelayTransport::UdpServer { port, local_only } => {
                let s = UdpSocket::bind((bind_ip(*local_only), *port))?;
                s.set_read_timeout(Some(POLL))?;
                Transport::UdpServer(Arc::new(s))
            }
            RelayTransport::UdpClient { host, port } => {
                let to = (host.as_str(), *port)
                    .to_socket_addrs()?
                    .find(SocketAddr::is_ipv4)
                    .ok_or_else(|| io::Error::other(format!("{host} has no IPv4 address")))?;
                // A loopback target needs no firewall prompt: bind loopback too.
                let s = UdpSocket::bind((bind_ip(to.ip().is_loopback()), 0))?;
                s.set_read_timeout(Some(POLL))?;
                Transport::UdpClient(Arc::new(s), to, format!("{host}:{port}"))
            }
            RelayTransport::TcpServer { port, local_only } => {
                let l = TcpListener::bind((bind_ip(*local_only), *port))?;
                l.set_nonblocking(true)?;
                Transport::TcpServer(l)
            }
            RelayTransport::Serial { port, baud } => {
                let p = serialport::new(port, *baud).timeout(POLL).open().map_err(io::Error::other)?;
                Transport::Serial(p, port.clone())
            }
            RelayTransport::Web { port, local_only } => {
                let l = TcpListener::bind((bind_ip(*local_only), *port))?;
                l.set_nonblocking(true)?;
                let folder = core.folder.read().unwrap_or_else(PoisonError::into_inner).clone();
                Transport::Web(l, Some(Web::open(core.encrypts(*local_only), folder.as_deref())?))
            }
        })
    }

    fn local_port(&self) -> Option<u16> {
        match self {
            Transport::UdpServer(s) => s.local_addr().ok().map(|a| a.port()),
            Transport::TcpServer(l) | Transport::Web(l, _) => l.local_addr().ok().map(|a| a.port()),
            _ => None,
        }
    }

    /// The reader to run until the endpoint stops. The one client of a UDP client or serial
    /// endpoint is added here, before any thread starts: the first message relayed reaches it.
    fn reader(self, ep: &Arc<EpShared>) -> io::Result<Box<dyn FnOnce() + Send>> {
        let ep = ep.clone();
        Ok(match self {
            Transport::UdpServer(s) => Box::new(move || udp_loop(&ep, &s, None)),
            Transport::UdpClient(s, to, address) => {
                let c = ep.add_client(address, Some(to.ip()), Sink::Udp(s.clone(), to), false);
                Box::new(move || udp_loop(&ep, &s, Some((to.ip(), c))))
            }
            Transport::TcpServer(l) => Box::new(move || tcp_accept_loop(&ep, l)),
            Transport::Web(l, _) => Box::new(move || web_accept_loop(&ep, &l)),
            Transport::Serial(port, name) => {
                let writer = port.try_clone().map_err(io::Error::other)?;
                let c = ep.add_client(name, None, Sink::Stream(Mutex::new(Box::new(writer)), None), false);
                Box::new(move || {
                    if let Err(e) = stream_loop(&ep, &c, ReadWhenReady::new(port, POLL)) {
                        ep.client_left(&c);
                        log::warn!("gcs relay {}: serial port lost: {e}", ep.log_label);
                        (ep.core.notice)(
                            4,
                            format!(
                                "GCS relay {}: the serial port was lost ({e}): turn the endpoint off and on to open it again",
                                ep.label
                            ),
                        );
                        *ep.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(format!("the serial port was lost: {e}"));
                    }
                })
            }
        })
    }
}

/// UDP: each datagram holds whole frames. `fixed`: the one address a UDP client endpoint talks to.
fn udp_loop(ep: &Arc<EpShared>, socket: &Arc<UdpSocket>, fixed: Option<(IpAddr, Arc<Client>)>) {
    let mut buf = vec![0u8; 65536];
    while !ep.stopping() {
        let (n, from) = match socket.recv_from(&mut buf) {
            Ok(r) => r,
            // Timeouts, and Windows' ConnectionReset after a send to a closed port: harmless.
            Err(_) => continue,
        };
        let client = match &fixed {
            Some((ip, c)) if from.ip() == *ip => c.clone(),
            Some(_) => continue,
            None => {
                let known = ep
                    .clients
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .find(|c| matches!(&c.sink, Sink::Udp(_, a) if *a == from))
                    .cloned();
                match known {
                    Some(c) => c,
                    None if ep.allowed(from.ip()) => ep.add_client(from.to_string(), Some(from.ip()), Sink::Udp(socket.clone(), from), true),
                    None => continue,
                }
            }
        };
        let Some(datagram) = buf.get(..n) else { continue };
        let mut reader = MavlinkReader::new(datagram);
        while let Ok((h, m)) = reader.read_any_message::<MavMessage>() {
            handle(ep, &client, h, m);
        }
    }
}

fn tcp_accept_loop(ep: &Arc<EpShared>, listener: TcpListener) {
    while !ep.stopping() {
        let (stream, from) = match listener.accept() {
            Ok(r) => r,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        if !ep.allowed(from.ip()) {
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        }
        let setup = || -> io::Result<(TcpStream, TcpStream)> {
            stream.set_nonblocking(false)?;
            stream.set_nodelay(true)?;
            stream.set_read_timeout(Some(POLL))?;
            stream.set_write_timeout(Some(TCP_WRITE_TIMEOUT))?;
            Ok((stream.try_clone()?, stream.try_clone()?))
        };
        let Ok((writer, closer)) = setup() else { continue };
        let c = ep.add_client(
            from.to_string(),
            Some(from.ip()),
            Sink::Stream(Mutex::new(Box::new(writer)), Some(closer)),
            false,
        );
        let (ep2, c2) = (ep.clone(), c.clone());
        let spawned = std::thread::Builder::new().name("relay-tcp-client".into()).spawn(move || {
            let _ = stream_loop(&ep2, &c2, stream);
            ep2.client_left(&c2);
        });
        let mut threads = ep.client_threads.lock().unwrap_or_else(PoisonError::into_inner);
        threads.retain(|t| !t.is_finished());
        match spawned {
            Ok(t) => threads.push(t),
            Err(_) => {
                c.close();
                ep.remove_client(c.id);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn web_accept_loop(_: &Arc<EpShared>, _: &TcpListener) {}

/// Browsers: each request has its thread, a page's link keeps it.
#[cfg(not(target_arch = "wasm32"))]
fn web_accept_loop(ep: &Arc<EpShared>, listener: &TcpListener) {
    while !ep.stopping() {
        let Ok((stream, from)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let mut threads = ep.client_threads.lock().unwrap_or_else(PoisonError::into_inner);
        threads.retain(|t| !t.is_finished());
        if !ep.allowed(from.ip()) || threads.len() >= web::MAX_CONNECTIONS {
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        }
        let ep2 = ep.clone();
        let spawned = std::thread::Builder::new().name("relay-web".into()).spawn(move || {
            if catch_unwind(AssertUnwindSafe(|| _ = web_connection(&ep2, stream, from))).is_err() {
                log::error!("gcs relay: panic while serving a browser; continuing");
            }
        });
        if let Ok(t) = spawned {
            threads.push(t);
        }
    }
}

/// One request of a browser, or its page's link until that ends.
#[cfg(not(target_arch = "wasm32"))]
fn web_connection(ep: &Arc<EpShared>, tcp: TcpStream, from: SocketAddr) -> io::Result<()> {
    use web::Served;
    let Some(web) = &ep.web else { return Ok(()) };
    tcp.set_nonblocking(false)?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(POLL))?;
    tcp.set_write_timeout(Some(TCP_WRITE_TIMEOUT))?;
    let gives = ep.core.gives.read().unwrap_or_else(PoisonError::into_inner).clone();
    let Some(mut wire) = web.accept(tcp, || ep.stopping())? else { return Ok(()) };
    match web::serve(&mut wire, from, ep.local_port.unwrap_or(0), web, &gives, || ep.stopping())? {
        Served::Done => return Ok(()),
        Served::Paired => {
            ep.say(6, "a web browser was paired".into());
            return Ok(());
        }
        Served::NewCode => {
            ep.say(4, "wrong pairing codes were typed several times: there is a new code".into());
            return Ok(());
        }
        Served::Link => {}
    }
    let Some(given) = GivenId::take(&ep.core) else {
        return web::say_last(&mut wire, Said::Full);
    };
    // Before anything else reaches it: the page takes this id first.
    let socket = web::Socket::of(&wire)?;
    socket.say(ep.said(given.id))?;
    let c = ep.add_client_as(Some(given), from.to_string(), Some(from.ip()), Sink::Web(socket), false);
    // Disconnected by the user, or the endpoint closed, since it was let in.
    if ep.stopping() || !ep.allowed(from.ip()) {
        ep.remove_client(c.id);
        c.close();
        return Ok(());
    }
    let ended = stream_loop(ep, &c, web::Bytes::of(wire));
    c.close();
    ep.client_left(&c);
    ended
}

/// A byte stream (TCP client, serial port, a page's link) until it ends or the endpoint stops. Err: it failed.
fn stream_loop<R: io::Read>(ep: &Arc<EpShared>, c: &Arc<Client>, source: R) -> io::Result<()> {
    let mut reader = MavlinkReader::new(source);
    let mut errors = 0u32;
    while !ep.stopping() && ep.clients.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|x| x.id == c.id) {
        match reader.read_any_message::<MavMessage>() {
            Ok((h, m)) => {
                errors = 0;
                handle(ep, c, h, m);
            }
            Err(mavlink::error::MessageReadError::Io(e)) => match e.kind() {
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => {}
                io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted => return Ok(()),
                _ => {
                    errors += 1;
                    if errors > 20 {
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            },
            Err(_) => {} // a corrupt frame: skipped
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ what a secondary sends

/// One message from a secondary; never panics out (a reader thread must keep going).
fn handle(ep: &Arc<EpShared>, c: &Arc<Client>, h: MavHeader, m: MavMessage) {
    if catch_unwind(AssertUnwindSafe(|| handle_inner(ep, c, h, m))).is_err() {
        static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(10));
        if let Some(skipped) = THROTTLE.allow() {
            log::error!("gcs relay: panic while handling a secondary's message; continuing{}", skipped_note(skipped));
        }
    }
}

fn handle_inner(ep: &Arc<EpShared>, c: &Arc<Client>, mut h: MavHeader, m: MavMessage) {
    if let Some(given) = &c.given {
        h.system_id = given.id.into();
    }
    let Ok(sysid) = u8::try_from(h.system_id) else { return };
    if c.given.is_none() {
        ep.core.heard.lock().unwrap_or_else(PoisonError::into_inner).insert(sysid);
    }
    let settings = ep.settings.read().unwrap_or_else(PoisonError::into_inner).clone();
    let (first, warn_sysid) = {
        let mut s = c.state.lock().unwrap_or_else(PoisonError::into_inner);
        let first = s.sysid.is_none();
        s.heard = Some(Instant::now());
        if first || matches!(m, MavMessage::HEARTBEAT(_)) {
            s.sysid = Some(sysid);
            s.compid = Some(h.component_id);
        }
        let warn = sysid == gcs_sysid() && settings.access == RelayAccess::Control && !s.warned_sysid;
        if warn {
            s.warned_sysid = true;
        }
        (first, warn)
    };
    if first {
        let access = match settings.access {
            RelayAccess::Monitor => "monitor only",
            RelayAccess::Control => "with control of the vehicle",
        };
        ep.say(6, format!("a ground station connected (system id {sysid}), {access}"));
    }
    if warn_sysid {
        ep.say(
            4,
            format!(
                "the ground station there uses system id {sysid}, as MCS does: the vehicle's answers go to both. \
                 Give it another MAVLink system id in its settings"
            ),
        );
    }

    if settings.answer_reads && answer(ep, c, &h, &m) {
        c.state.lock().unwrap_or_else(PoisonError::into_inner).answered += 1;
        return;
    }
    // The vehicle never counts on a browser: open on a table, it would hide that the PC's MCS is
    // gone from an autopilot that watches for ground stations' heartbeats.
    if c.given.is_some() && matches!(m, MavMessage::HEARTBEAT(_)) {
        return;
    }
    match settings.access {
        RelayAccess::Control => match (ep.core.to_vehicle)(&h, &m) {
            Ok(()) => {
                c.state.lock().unwrap_or_else(PoisonError::into_inner).to_vehicle += 1;
                if let Some(what) = notable(&m) {
                    log::info!("gcs relay {}: system {sysid} sent {what} to the vehicle", ep.log_label);
                }
            }
            Err(e) => {
                static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(30));
                if notable(&m).is_some()
                    && let Some(skipped) = THROTTLE.allow()
                {
                    log::warn!("gcs relay {}: a secondary's command was not sent: {e}{}", ep.log_label, skipped_note(skipped));
                }
            }
        },
        RelayAccess::Monitor => monitor(ep, c, &h, &m),
    }
}

/// A message worth a log line when a secondary sends it to the vehicle (no values: logs are public).
fn notable(m: &MavMessage) -> Option<String> {
    let cmd = |c: MavCmd| format!("{c:?}").trim_start_matches("MAV_CMD_").to_string();
    Some(match m {
        MavMessage::COMMAND_LONG(c) if !is_data_request(c.command) => cmd(c.command),
        MavMessage::COMMAND_INT(c) if !is_data_request(c.command) => cmd(c.command),
        MavMessage::SET_MODE(_) => "a mode change".into(),
        MavMessage::PARAM_SET(p) => format!("parameter {}", id_str(&p.param_id)),
        MavMessage::MISSION_COUNT(_) => "a mission upload".into(),
        MavMessage::MISSION_CLEAR_ALL(_) => "a mission clear".into(),
        MavMessage::MISSION_SET_CURRENT(_) => "a current waypoint".into(),
        _ => return None,
    })
}

/// Commands that only ask for data: refused quietly in monitor (a GCS sends them on its own).
fn is_data_request(c: MavCmd) -> bool {
    matches!(
        c,
        MavCmd::MAV_CMD_REQUEST_MESSAGE
            | MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL
            | MavCmd::MAV_CMD_GET_MESSAGE_INTERVAL
            | MavCmd::MAV_CMD_REQUEST_AUTOPILOT_CAPABILITIES
            | MavCmd::MAV_CMD_GET_HOME_POSITION
            | MavCmd::MAV_CMD_REQUEST_PROTOCOL_VERSION
            | MavCmd::MAV_CMD_DO_SEND_BANNER
    )
}

/// Monitor: nothing reaches the vehicle. Commands get an immediate refusal (so the secondary
/// doesn't wait for a timeout) and, now and then, a status text saying why.
fn monitor(ep: &Arc<EpShared>, c: &Arc<Client>, h: &MavHeader, m: &MavMessage) {
    let core = &ep.core;
    let vehicle = core.cache.lock().unwrap_or_else(PoisonError::into_inner).autopilot_of(target_of(m));
    let to = (h.system_id as u8, h.component_id);
    let mut not_read: Option<&str> = None;
    match m {
        // What any GCS sends on its own: dropped quietly.
        MavMessage::HEARTBEAT(_)
        | MavMessage::REQUEST_DATA_STREAM(_)
        | MavMessage::SYSTEM_TIME(_)
        | MavMessage::TIMESYNC(_)
        | MavMessage::MISSION_ACK(_)
        | MavMessage::RADIO_STATUS(_) => return,
        MavMessage::COMMAND_LONG(cmd) if is_data_request(cmd.command) => {
            if let Some(v) = vehicle {
                ep.send_to(c, v.header(), command_ack(cmd.command, apm::MavResult::MAV_RESULT_DENIED, to));
            }
            return;
        }
        // MAVFTP (parameter files): refused at once, so the GCS falls back to the parameter list.
        MavMessage::FILE_TRANSFER_PROTOCOL(f) => {
            let req = ftp::Packet::decode(&f.payload);
            let nak = ftp::Packet {
                seq: req.seq.wrapping_add(1),
                session: req.session,
                opcode: ftp::NAK,
                req_opcode: req.opcode,
                size: 1,
                data: vec![ftp::ERR_FAIL],
                ..Default::default()
            };
            let from = MavHeader {
                system_id: f.target_system.into(),
                component_id: f.target_component,
                sequence: 0,
            };
            ep.send_to(
                c,
                from,
                MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                    target_network: 0,
                    target_system: to.0,
                    target_component: to.1,
                    payload: nak.encode(),
                }),
            );
            return;
        }
        // Reads MCS couldn't answer (answers off, or not heard yet).
        MavMessage::PARAM_REQUEST_LIST(_) | MavMessage::PARAM_REQUEST_READ(_) => not_read = Some("MCS: params not read on host yet"),
        MavMessage::MISSION_REQUEST_LIST(_) | MavMessage::MISSION_REQUEST(_) | MavMessage::MISSION_REQUEST_INT(_) => {
            not_read = Some("MCS: mission not read on host yet")
        }
        _ => {}
    }
    if let Some(text) = not_read {
        if let Some(v) = vehicle {
            maybe_tell(ep, c, v, text);
        }
        return;
    }

    let first_block = {
        let mut s = c.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.blocked += 1;
        !std::mem::replace(&mut s.told_blocked, true)
    };
    if first_block {
        log::info!("gcs relay {}: kept commands from system {} from the vehicle (monitor only)", ep.log_label, to.0);
    }
    let Some(v) = vehicle else { return };
    match m {
        MavMessage::COMMAND_LONG(cmd) => ep.send_to(c, v.header(), command_ack(cmd.command, apm::MavResult::MAV_RESULT_DENIED, to)),
        MavMessage::COMMAND_INT(cmd) => ep.send_to(c, v.header(), command_ack(cmd.command, apm::MavResult::MAV_RESULT_DENIED, to)),
        MavMessage::MISSION_COUNT(x) => ep.send_to(c, v.header(), mission_ack(apm::MavMissionResult::MAV_MISSION_DENIED, x.mission_type, to)),
        MavMessage::MISSION_CLEAR_ALL(x) => ep.send_to(c, v.header(), mission_ack(apm::MavMissionResult::MAV_MISSION_DENIED, x.mission_type, to)),
        MavMessage::MISSION_WRITE_PARTIAL_LIST(x) => ep.send_to(c, v.header(), mission_ack(apm::MavMissionResult::MAV_MISSION_DENIED, x.mission_type, to)),
        // The value the vehicle has: the secondary's parameter screen shows it unchanged.
        MavMessage::PARAM_SET(p) => {
            let key = (p.target_system, if p.target_component == 0 { v.compid } else { p.target_component });
            let current = core
                .cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .params
                .get(&key)
                .and_then(|t| t.by_name(&id_str(&p.param_id)).cloned());
            if let Some(value) = current {
                ep.send_to(
                    c,
                    MavHeader {
                        system_id: key.0.into(),
                        component_id: key.1,
                        sequence: 0,
                    },
                    MavMessage::PARAM_VALUE(value),
                );
            }
        }
        _ => {}
    }
    maybe_tell(ep, c, v, "MCS: monitor only, not sent to the vehicle");
}

/// A status text to the secondary, at most every [`NOTICE_EVERY`].
fn maybe_tell(ep: &EpShared, c: &Client, v: Vehicle, text: &str) {
    {
        let mut s = c.state.lock().unwrap_or_else(PoisonError::into_inner);
        if s.last_notice.is_some_and(|t| t.elapsed() < NOTICE_EVERY) {
            return;
        }
        s.last_notice = Some(Instant::now());
    }
    ep.send_to(
        c,
        v.header(),
        MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
            severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
            text: text.into(),
            ..Default::default()
        }),
    );
}

/// The system a request is for (0: none named).
fn target_of(m: &MavMessage) -> u8 {
    match m {
        MavMessage::COMMAND_LONG(x) => x.target_system,
        MavMessage::COMMAND_INT(x) => x.target_system,
        MavMessage::PARAM_REQUEST_LIST(x) => x.target_system,
        MavMessage::PARAM_REQUEST_READ(x) => x.target_system,
        MavMessage::PARAM_SET(x) => x.target_system,
        MavMessage::MISSION_REQUEST_LIST(x) => x.target_system,
        MavMessage::MISSION_REQUEST(x) => x.target_system,
        MavMessage::MISSION_REQUEST_INT(x) => x.target_system,
        MavMessage::MISSION_COUNT(x) => x.target_system,
        MavMessage::MISSION_CLEAR_ALL(x) => x.target_system,
        MavMessage::MISSION_WRITE_PARTIAL_LIST(x) => x.target_system,
        MavMessage::MISSION_SET_CURRENT(x) => x.target_system,
        MavMessage::SET_MODE(x) => x.target_system,
        MavMessage::FILE_TRANSFER_PROTOCOL(x) => x.target_system,
        _ => 0,
    }
}

fn command_ack(command: MavCmd, result: apm::MavResult, to: (u8, u8)) -> MavMessage {
    MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
        command,
        result,
        target_system: to.0,
        target_component: to.1,
        ..Default::default()
    })
}

fn mission_ack(result: apm::MavMissionResult, mission_type: apm::MavMissionType, to: (u8, u8)) -> MavMessage {
    MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
        target_system: to.0,
        target_component: to.1,
        mavtype: result,
        mission_type,
        ..Default::default()
    })
}

/// Answer a read from the cache. False: MCS can't (not heard, or not a read).
fn answer(ep: &Arc<EpShared>, c: &Arc<Client>, h: &MavHeader, m: &MavMessage) -> bool {
    let to = (h.system_id as u8, h.component_id);
    let cache = ep.core.cache.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(v) = cache.autopilot_of(target_of(m)) else { return false };
    let component = |compid: u8| if compid == 0 { v.compid } else { compid };
    match m {
        MavMessage::PARAM_REQUEST_LIST(r) => {
            let key = (v.sysid, component(r.target_component));
            let Some(table) = cache.params.get(&key).filter(|t| t.complete()) else {
                return false;
            };
            let values: Vec<_> = table.by_index.values().cloned().collect();
            drop(cache);
            let (ep, c) = (ep.clone(), c.clone());
            let from = MavHeader {
                system_id: key.0.into(),
                component_id: key.1,
                sequence: 0,
            };
            // Paced on a thread of its own: the reader goes on reading meanwhile. One list at a
            // time per ground station (asking again replaces the one being sent), and none from
            // a link that has since changed. False if it can't start: not answered.
            let me = c.param_reply.fetch_add(1, Ordering::SeqCst) + 1;
            let epoch = ep.core.epoch.load(Ordering::SeqCst);
            std::thread::Builder::new()
                .name("relay-params".into())
                .spawn(move || {
                    for p in values {
                        let current = c.param_reply.load(Ordering::SeqCst) == me && ep.core.epoch.load(Ordering::SeqCst) == epoch;
                        if !current || ep.stopping() || !ep.clients.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|x| x.id == c.id) {
                            break;
                        }
                        ep.send_to(&c, from, MavMessage::PARAM_VALUE(p));
                        std::thread::sleep(PARAM_PACE);
                    }
                })
                .is_ok()
        }
        MavMessage::PARAM_REQUEST_READ(r) => {
            let key = (v.sysid, component(r.target_component));
            let Some(table) = cache.params.get(&key) else { return false };
            let found = if r.param_index >= 0 {
                table.by_index.get(&(r.param_index as u16))
            } else {
                table.by_name(&id_str(&r.param_id))
            };
            let Some(p) = found.cloned() else { return false };
            drop(cache);
            ep.send_to(
                c,
                MavHeader {
                    system_id: key.0.into(),
                    component_id: key.1,
                    sequence: 0,
                },
                MavMessage::PARAM_VALUE(p),
            );
            true
        }
        MavMessage::MISSION_REQUEST_LIST(r) => {
            let Some(items) = cache.missions.get(&(v.sysid, r.mission_type as u8)) else {
                return false;
            };
            let count = items.len() as u16;
            drop(cache);
            let msg = MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                count,
                target_system: to.0,
                target_component: to.1,
                mission_type: r.mission_type,
                ..Default::default()
            });
            ep.send_to(c, v.header(), msg);
            true
        }
        MavMessage::MISSION_REQUEST_INT(r) => {
            let Some(item) = cache
                .missions
                .get(&(v.sysid, r.mission_type as u8))
                .and_then(|l| l.get(r.seq as usize))
                .cloned()
            else {
                return false;
            };
            drop(cache);
            ep.send_to(
                c,
                v.header(),
                MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
                    target_system: to.0,
                    target_component: to.1,
                    ..item
                }),
            );
            true
        }
        MavMessage::MISSION_REQUEST(r) => {
            let Some(item) = cache
                .missions
                .get(&(v.sysid, r.mission_type as u8))
                .and_then(|l| l.get(r.seq as usize))
                .cloned()
            else {
                return false;
            };
            drop(cache);
            let mut float = item_to_float(&item);
            (float.target_system, float.target_component) = to;
            ep.send_to(c, v.header(), MavMessage::MISSION_ITEM(float));
            true
        }
        MavMessage::COMMAND_LONG(cmd) => {
            let wanted = match cmd.command {
                MavCmd::MAV_CMD_REQUEST_MESSAGE => cmd.param1 as u32,
                MavCmd::MAV_CMD_REQUEST_AUTOPILOT_CAPABILITIES => apm::AUTOPILOT_VERSION_DATA::ID,
                MavCmd::MAV_CMD_GET_HOME_POSITION => apm::HOME_POSITION_DATA::ID,
                MavCmd::MAV_CMD_REQUEST_PROTOCOL_VERSION => apm::PROTOCOL_VERSION_DATA::ID,
                _ => return false,
            };
            let compid = component(cmd.target_component);
            let Some(msg) = cache.last.get(&(v.sysid, compid, wanted)).cloned() else {
                return false;
            };
            drop(cache);
            let from = MavHeader {
                system_id: v.sysid.into(),
                component_id: compid,
                sequence: 0,
            };
            ep.send_to(c, from, command_ack(cmd.command, apm::MavResult::MAV_RESULT_ACCEPTED, to));
            ep.send_to(c, from, msg);
            true
        }
        _ => false,
    }
}

// ------------------------------------------------------------------ what MCS overheard

#[derive(Debug, Clone, Copy)]
struct Vehicle {
    sysid: u8,
    compid: u8,
}

impl Vehicle {
    fn header(&self) -> MavHeader {
        MavHeader {
            system_id: self.sysid.into(),
            component_id: self.compid,
            sequence: 0,
        }
    }
}

#[derive(Default)]
struct ParamTable {
    count: u16,
    by_index: BTreeMap<u16, apm::PARAM_VALUE_DATA>,
    /// Read over MAVFTP ([`Relay::params_read`]): numbered by MCS, not by the vehicle, so what
    /// the vehicle sends later updates values by name only.
    by_name: bool,
}

impl ParamTable {
    fn put(&mut self, p: &apm::PARAM_VALUE_DATA) {
        // An answer to a set or a read by name may come without its index: matched by name.
        if self.by_name || p.param_index == u16::MAX || p.param_index >= p.param_count {
            let name = id_str(&p.param_id);
            if let Some(e) = self.by_index.values_mut().find(|e| id_str(&e.param_id) == name) {
                e.param_value = p.param_value;
                e.param_type = p.param_type;
            }
            return;
        }
        // A list of another length (the board rebooted with new features): start over.
        if p.param_count != self.count {
            self.count = p.param_count;
            self.by_index.clear();
        }
        self.by_index.insert(p.param_index, p.clone());
    }

    fn complete(&self) -> bool {
        self.count > 0 && self.by_index.len() == self.count as usize
    }

    fn by_name(&self, name: &str) -> Option<&apm::PARAM_VALUE_DATA> {
        self.by_index.values().find(|e| id_str(&e.param_id) == name)
    }
}

/// A mission list on its way to or from the vehicle.
struct Transfer {
    count: u16,
    items: BTreeMap<u16, apm::MISSION_ITEM_INT_DATA>,
    /// An upload's ground station (system, component); the vehicle's ACK is addressed to it.
    by: (u8, u8),
}

impl Transfer {
    fn new(count: u16) -> Transfer {
        Transfer {
            count,
            items: BTreeMap::new(),
            by: (0, 0),
        }
    }

    fn upload(count: u16, by: (u8, u8)) -> Transfer {
        Transfer { by, ..Transfer::new(count) }
    }

    fn put(&mut self, item: apm::MISSION_ITEM_INT_DATA) {
        if item.seq < self.count {
            self.items.insert(item.seq, item);
        }
    }

    fn done(&self) -> bool {
        self.items.len() == self.count as usize
    }

    fn into_list(self) -> Vec<apm::MISSION_ITEM_INT_DATA> {
        self.items.into_values().collect()
    }
}

type MissionKey = (u8, u8); // system id, MAV_MISSION_TYPE

/// What the relay learned from the link: the vehicles' parameters (as each PARAM_VALUE went by),
/// their mission / fence / rally lists (read or written by any ground station), and the last
/// message of each kind from each component.
#[derive(Default)]
struct Cache {
    autopilots: BTreeMap<u8, u8>,
    params: HashMap<(u8, u8), ParamTable>,
    missions: HashMap<MissionKey, Vec<apm::MISSION_ITEM_INT_DATA>>,
    downloads: HashMap<MissionKey, Transfer>,
    uploads: HashMap<MissionKey, Transfer>,
    /// MISSION_CLEAR_ALL sent, waiting for the vehicle's ACK, and by whom.
    clears: HashMap<MissionKey, (u8, u8)>,
    last: HashMap<(u8, u8, u32), MavMessage>,
}

/// Whether a vehicle's MISSION_ACK answers ground station `by` (a target of 0: anyone).
fn ack_for(a: &apm::MISSION_ACK_DATA, by: (u8, u8)) -> bool {
    (a.target_system == 0 || a.target_system == by.0) && (a.target_component == 0 || a.target_component == by.1)
}

impl Cache {
    /// The vehicle a request names (0: the only / first one heard).
    fn autopilot_of(&self, sysid: u8) -> Option<Vehicle> {
        let (sysid, compid) = if sysid == 0 {
            self.autopilots.iter().next().map(|(s, c)| (*s, *c))?
        } else {
            (sysid, *self.autopilots.get(&sysid)?)
        };
        Some(Vehicle { sysid, compid })
    }

    fn vehicle_side(&mut self, h: &MavHeader, m: &MavMessage) {
        let Ok(sysid) = u8::try_from(h.system_id) else { return };
        let compid = h.component_id;
        self.last.insert((sysid, compid, m.message_id()), m.clone());
        match m {
            MavMessage::HEARTBEAT(hb) if is_vehicle_heartbeat(hb) => {
                self.autopilots.entry(sysid).or_insert(compid);
            }
            MavMessage::PARAM_VALUE(p) => self.params.entry((sysid, compid)).or_default().put(p),
            MavMessage::MISSION_COUNT(c) => {
                let key = (sysid, c.mission_type as u8);
                // A count the known list contradicts: not answered until the new one is complete.
                if self.missions.get(&key).is_some_and(|l| l.len() != c.count as usize) {
                    self.missions.remove(&key);
                }
                if c.count == 0 {
                    self.missions.insert(key, Vec::new());
                    self.downloads.remove(&key);
                } else {
                    self.downloads.insert(key, Transfer::new(c.count));
                }
            }
            MavMessage::MISSION_ITEM_INT(i) => self.downloaded(sysid, i.clone()),
            MavMessage::MISSION_ITEM(i) => self.downloaded(sysid, item_to_int(i)),
            MavMessage::MISSION_ACK(a) => {
                let key = (sysid, a.mission_type as u8);
                // Only the ACK to the ground station that sent the upload / clear ends it: one
                // to another station's operation leaves it waiting.
                let upload = match self.uploads.get(&key) {
                    Some(t) if ack_for(a, t.by) => self.uploads.remove(&key),
                    _ => None,
                };
                let cleared = match self.clears.get(&key) {
                    Some(&by) if ack_for(a, by) => self.clears.remove(&key).is_some(),
                    _ => false,
                };
                if a.mavtype == apm::MavMissionResult::MAV_MISSION_ACCEPTED {
                    match upload {
                        Some(t) if t.done() => {
                            self.missions.insert(key, t.into_list());
                        }
                        Some(_) => {
                            self.missions.remove(&key);
                        }
                        None if cleared => {
                            self.missions.insert(key, Vec::new());
                        }
                        None => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn downloaded(&mut self, sysid: u8, item: apm::MISSION_ITEM_INT_DATA) {
        let key = (sysid, item.mission_type as u8);
        let Some(t) = self.downloads.get_mut(&key) else { return };
        t.put(item);
        if t.done()
            && let Some(t) = self.downloads.remove(&key)
        {
            self.missions.insert(key, t.into_list());
        }
    }

    /// `h`: the ground station that sent `m` (MCS, or a secondary with control).
    fn ground_side(&mut self, h: &MavHeader, m: &MavMessage) {
        let by = (h.system_id as u8, h.component_id);
        match m {
            MavMessage::MISSION_COUNT(c) => {
                self.uploads.insert((c.target_system, c.mission_type as u8), Transfer::upload(c.count, by));
            }
            MavMessage::MISSION_ITEM_INT(i) => {
                if let Some(t) = self.uploads.get_mut(&(i.target_system, i.mission_type as u8)).filter(|t| t.by == by) {
                    t.put(i.clone());
                }
            }
            MavMessage::MISSION_ITEM(i) => {
                if let Some(t) = self.uploads.get_mut(&(i.target_system, i.mission_type as u8)).filter(|t| t.by == by) {
                    t.put(item_to_int(i));
                }
            }
            MavMessage::MISSION_CLEAR_ALL(c) => {
                self.clears.insert((c.target_system, c.mission_type as u8), by);
            }
            // Part of a list changes: what is known of it no longer holds.
            MavMessage::MISSION_WRITE_PARTIAL_LIST(p) => {
                self.missions.remove(&(p.target_system, p.mission_type as u8));
            }
            _ => {}
        }
    }
}

/// Frames whose x / y are degrees (×1e7 in MISSION_ITEM_INT), as ArduPilot converts them;
/// the others are meters (×1e4).
fn degrees_frame(frame: apm::MavFrame) -> bool {
    frame == apm::MavFrame::MAV_FRAME_MISSION || format!("{frame:?}").starts_with("MAV_FRAME_GLOBAL")
}

fn item_to_int(i: &apm::MISSION_ITEM_DATA) -> apm::MISSION_ITEM_INT_DATA {
    let scale = if degrees_frame(i.frame) { 1e7 } else { 1e4 };
    apm::MISSION_ITEM_INT_DATA {
        param1: i.param1,
        param2: i.param2,
        param3: i.param3,
        param4: i.param4,
        x: (f64::from(i.x) * scale).round() as i32,
        y: (f64::from(i.y) * scale).round() as i32,
        z: i.z,
        seq: i.seq,
        command: i.command,
        target_system: i.target_system,
        target_component: i.target_component,
        frame: i.frame,
        current: i.current,
        autocontinue: i.autocontinue,
        mission_type: i.mission_type,
    }
}

fn item_to_float(i: &apm::MISSION_ITEM_INT_DATA) -> apm::MISSION_ITEM_DATA {
    let scale = if degrees_frame(i.frame) { 1e7 } else { 1e4 };
    apm::MISSION_ITEM_DATA {
        param1: i.param1,
        param2: i.param2,
        param3: i.param3,
        param4: i.param4,
        x: (f64::from(i.x) / scale) as f32,
        y: (f64::from(i.y) / scale) as f32,
        z: i.z,
        seq: i.seq,
        command: i.command,
        target_system: i.target_system,
        target_component: i.target_component,
        frame: i.frame,
        current: i.current,
        autocontinue: i.autocontinue,
        mission_type: i.mission_type,
    }
}

#[cfg(test)]
mod tests;
