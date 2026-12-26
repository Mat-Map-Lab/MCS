//! A DroneCAN session: MCS as a node on one CAN bus ([`super::iface`]).
//!
//! What it does, as Mission Planner's DroneCAN page does:
//! - Joins the bus as node `local_node` (127 by default): NodeStatus every second, answers
//!   GetNodeInfo.
//! - Keeps the node table from NodeStatus (offline after 3 s of silence) and asks each new node
//!   for its GetNodeInfo (name, versions, unique id); asks again every 10 s, one node at a time.
//! - Decodes every transfer it hears with the DSDL registry for the inspector (latest value,
//!   count, rate, last few values per node and type), the node's debug LogMessages and the
//!   CanStats / Stats tables.
//! - Optionally the dynamic node id allocator (anonymous Allocation, three stages of the unique id).
//! - A file server (file.GetInfo, file.Read) for firmware updates.
//! - Service calls with retries: parameters (GetSet by index until an empty name, set by name,
//!   ExecuteOpcode save / erase), RestartNode, BeginFirmwareUpdate.
//! - Optionally logs every frame both ways as SLCAN lines to a `.can` file (Mission Planner's
//!   format).
//!
//! Threads: a reader (frames → transfers → handlers, inside `catch_unwind`) and a ticker (1 s
//! jobs). Blocking calls ([`Session::call`]) wait on a channel the reader fills; they never run on
//! the reader.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::codec::{self, Value};
use super::dsdl::{Kind, Registry, Section, Ty};
use super::iface::{CanPort, slcan_line};
use super::transfer::{CanFrame, CanId, Reassembler, Received, split};

/// Priority MCS sends with (Mission Planner's 30: low, below flight traffic).
const PRIORITY: u8 = 30;
/// A node silent this long is offline (DroneCAN's OFFLINE_TIMEOUT).
const OFFLINE_AFTER: Duration = Duration::from_secs(3);
const LOG_KEEP: usize = 100;
const RECENT_KEEP: usize = 20;
/// Bytes per file.Read answer (the response's maximum).
const READ_CHUNK: usize = 256;
pub const DEFAULT_LOCAL_NODE: u8 = 127;
pub const RESTART_MAGIC: u64 = 0xAC_CE55_1B1E;

/// A node's health (NodeStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CanHealth {
    Ok,
    Warning,
    Error,
    Critical,
}

/// A node's mode (NodeStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanMode {
    Operational,
    Initialization,
    Maintenance,
    SoftwareUpdate,
    Offline,
    Unknown,
}

impl CanHealth {
    fn from(v: u64) -> Self {
        match v {
            0 => Self::Ok,
            1 => Self::Warning,
            2 => Self::Error,
            _ => Self::Critical,
        }
    }
}

impl CanMode {
    fn from(v: u64) -> Self {
        match v {
            0 => Self::Operational,
            1 => Self::Initialization,
            2 => Self::Maintenance,
            3 => Self::SoftwareUpdate,
            7 => Self::Offline,
            _ => Self::Unknown,
        }
    }
}

/// A node on the bus, as the node table shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanNode {
    pub id: u8,
    /// From GetNodeInfo (None until it answers).
    pub name: Option<String>,
    pub health: CanHealth,
    pub mode: CanMode,
    pub sub_mode: u8,
    pub uptime_sec: u32,
    pub vendor_code: u16,
    /// Heard within the last 3 s.
    pub online: bool,
    /// "2.1"
    pub hw_version: Option<String>,
    /// The 16-byte unique id, hex.
    pub unique_id: Option<String>,
    /// "1.7.4a3f2b1c" (major.minor.commit when the node gives it).
    pub sw_version: Option<String>,
    /// The firmware image CRC-64, hex (when the node gives it).
    pub sw_crc: Option<String>,
    /// A newer published firmware (version text), when update checks are on.
    pub update_available: Option<String>,
}

/// What kind of transfer an inspector entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CanTransferKind {
    Message,
    Request,
    Response,
}

/// One message type heard from one node.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanMessageEntry {
    pub node: u8,
    /// Full DSDL name.
    pub type_name: String,
    pub kind: CanTransferKind,
    /// The data type id.
    pub type_id: u16,
    /// Service transfers: the other node.
    pub peer: Option<u8>,
    pub count: u64,
    pub hz: f64,
    pub age_ms: u64,
}

/// A decoded field for the inspector: a value, or children (structs, arrays of structs).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectField {
    pub name: String,
    pub value: Option<String>,
    /// The value as a number, for graphing.
    pub number: Option<f64>,
    pub children: Vec<InspectField>,
}

/// The latest value of one inspector entry, and its last few (oldest first, as text).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanInspect {
    pub fields: Vec<InspectField>,
    pub recent: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CanLogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

/// A node's debug.LogMessage.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanLogEntry {
    pub node: u8,
    pub level: CanLogLevel,
    pub source: String,
    pub text: String,
    /// Seconds since the session started.
    pub at: f64,
}

/// A parameter's value (DroneCAN param.Value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum CanParamValue {
    Empty,
    Integer(i64),
    Real(f64),
    Boolean(bool),
    String(String),
}

impl CanParamValue {
    pub fn from_value(v: Option<&Value>) -> Self {
        match v {
            Some(Value::Union(n, inner)) => match n.as_str() {
                "integer_value" => Self::Integer(inner.as_i64().unwrap_or(0)),
                "real_value" => Self::Real(inner.as_f64().unwrap_or(0.0)),
                "boolean_value" => Self::Boolean(inner.as_u64().unwrap_or(0) != 0),
                "string_value" => Self::String(inner.as_text().unwrap_or_default()),
                _ => Self::Empty,
            },
            _ => Self::Empty,
        }
    }
    fn to_value(&self) -> Value {
        match self {
            Self::Empty => Value::union("empty", Value::empty()),
            Self::Integer(i) => Value::union("integer_value", Value::Int(*i)),
            Self::Real(f) => Value::union("real_value", Value::Float(*f)),
            Self::Boolean(b) => Value::union("boolean_value", Value::UInt(*b as u64)),
            Self::String(s) => Value::union("string_value", Value::bytes(s.as_bytes())),
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Integer(i) => Some(*i as f64),
            Self::Real(f) => Some(*f),
            Self::Boolean(b) => Some(*b as u8 as f64),
            _ => None,
        }
    }
}

/// A node parameter.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanParam {
    pub index: u16,
    pub name: String,
    pub value: CanParamValue,
    pub default: CanParamValue,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

fn numeric(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Union(n, inner)) if n != "empty" => inner.as_f64(),
        _ => None,
    }
}

fn param_from(index: u16, v: &Value) -> CanParam {
    CanParam {
        index,
        name: v.get("name").and_then(Value::as_text).unwrap_or_default(),
        value: CanParamValue::from_value(v.get("value")),
        default: CanParamValue::from_value(v.get("default_value")),
        min: numeric(v.get("min_value")),
        max: numeric(v.get("max_value")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CanUpdatePhase {
    /// Downloading the firmware from the internet.
    Downloading,
    /// Asking the node to start (BeginFirmwareUpdate), waiting for its first read.
    Starting,
    /// The node is reading the file.
    Sending,
    /// All sent; waiting for the node to come back.
    Restarting,
    Done,
    /// The node already runs this image (same CRC).
    AlreadyCurrent,
    Failed,
    Cancelled,
}

/// A firmware update's progress.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanUpdateState {
    pub node: u8,
    pub file: String,
    pub phase: CanUpdatePhase,
    pub sent: u64,
    pub total: u64,
    pub message: Option<String>,
}

/// A parameter read in progress.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanParamProgress {
    pub node: u8,
    pub done: u16,
}

/// A row of bus counters a node reports (dronecan.protocol.CanStats per interface,
/// dronecan.protocol.Stats).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanStatsRow {
    pub node: u8,
    /// "CanStats" or "Stats".
    pub kind: String,
    /// CanStats: the interface.
    pub interface: Option<u8>,
    pub fields: Vec<(String, f64)>,
}

/// Everything the DroneCAN page shows, polled a few times a second.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroneCanState {
    pub connected: bool,
    /// "SLCAN COM5", "MAVLink CAN1 (vehicle 1)"…
    pub description: String,
    /// Why the session stopped, or a lasting problem.
    pub error: Option<String>,
    pub local_node: u8,
    pub rx_frames: u64,
    pub tx_frames: u64,
    /// Transfers that failed their CRC or could not be decoded.
    pub rx_errors: u64,
    pub nodes: Vec<CanNode>,
    /// Newest first.
    pub log: Vec<CanLogEntry>,
    pub param_read: Option<CanParamProgress>,
    pub update: Option<CanUpdateState>,
    /// The `.can` file frames are logged to.
    pub log_file: Option<String>,
    pub dna: bool,
}

struct NodeEntry {
    node: CanNode,
    last_seen: Instant,
    info_asked: Option<Instant>,
    image_crc: Option<u64>,
    vcs_commit: Option<u32>,
}

struct InspectEntry {
    type_index: usize,
    response: bool,
    type_id: u16,
    peer: Option<u8>,
    count: u64,
    last: Instant,
    hz: f64,
    value: Value,
    recent: VecDeque<(f64, Value)>,
}

#[derive(Default)]
struct Dna {
    /// The unique id gathered so far, and when the last part came.
    pending: Vec<u8>,
    last: Option<Instant>,
    /// Node ids given out or seen, by unique id.
    allocated: HashMap<u8, Vec<u8>>,
}

struct Waiter {
    node: u8,
    service: u16,
    tid: u8,
    tx: mpsc::Sender<Value>,
}

/// File read progress, for the update in progress.
struct FileServed {
    data: Arc<Vec<u8>>,
}

struct State {
    nodes: BTreeMap<u8, NodeEntry>,
    reassembler: Reassembler,
    inspector: HashMap<(u8, usize, CanTransferKind, u8), InspectEntry>,
    log: VecDeque<CanLogEntry>,
    dna: Dna,
    files: HashMap<String, FileServed>,
    update: Option<CanUpdateState>,
    /// Reads seen for the update in progress: node, highest offset + length.
    update_reads: Option<(u8, u64, Instant)>,
    param_read: Option<CanParamProgress>,
    error: Option<String>,
    info_round: usize,
    /// Firmware newer than each node's, by node id (update checks).
    updates_available: HashMap<u8, String>,
}

/// Options of a session.
#[derive(Debug, Clone)]
pub struct SessionOptions {
    pub local_node: u8,
    pub dna: bool,
    pub log_file: Option<PathBuf>,
    pub description: String,
}

/// Where a tap gets every decoded transfer: (source node, type name, value).
type TapSender = mpsc::Sender<(u8, String, Value)>;

struct Inner {
    port: Box<dyn CanPort>,
    reg: &'static Registry,
    opts: SessionOptions,
    running: AtomicBool,
    started: Instant,
    state: Mutex<State>,
    waiters: Mutex<Vec<Waiter>>,
    tids: Mutex<HashMap<(bool, u16, u8), u8>>,
    log: Mutex<Option<BufWriter<File>>>,
    rx_frames: AtomicU64,
    tx_frames: AtomicU64,
    rx_errors: AtomicU64,
    /// Watchers of every decoded transfer (passthroughs): (source, type name, value).
    taps: Mutex<Vec<(u64, TapSender)>>,
    next_tap: AtomicU64,
}

/// A running session. Dropping it stops it.
pub struct Session {
    inner: Arc<Inner>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// Receives every decoded transfer until dropped.
pub struct Tap {
    id: u64,
    pub rx: mpsc::Receiver<(u8, String, Value)>,
    inner: Arc<Inner>,
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.inner.taps.lock().unwrap_or_else(PoisonError::into_inner).retain(|(i, _)| *i != self.id);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

impl Session {
    pub fn start(port: Box<dyn CanPort>, opts: SessionOptions) -> Result<Session, String> {
        let log = match &opts.log_file {
            Some(p) => {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                Some(BufWriter::new(File::create(p).map_err(|e| format!("{}: {e}", p.display()))?))
            }
            None => None,
        };
        let inner = Arc::new(Inner {
            port,
            reg: Registry::builtin(),
            opts,
            running: AtomicBool::new(true),
            started: Instant::now(),
            state: Mutex::new(State {
                nodes: BTreeMap::new(),
                reassembler: Reassembler::default(),
                inspector: HashMap::new(),
                log: VecDeque::new(),
                dna: Dna::default(),
                files: HashMap::new(),
                update: None,
                update_reads: None,
                param_read: None,
                error: None,
                info_round: 0,
                updates_available: HashMap::new(),
            }),
            waiters: Mutex::new(Vec::new()),
            tids: Mutex::new(HashMap::new()),
            log: Mutex::new(log),
            rx_frames: AtomicU64::new(0),
            tx_frames: AtomicU64::new(0),
            rx_errors: AtomicU64::new(0),
            taps: Mutex::new(Vec::new()),
            next_tap: AtomicU64::new(1),
        });
        let reader = {
            let inner = inner.clone();
            std::thread::Builder::new()
                .name("dronecan-rx".into())
                .spawn(move || inner.read_loop())
                .map_err(|e| e.to_string())?
        };
        let ticker = {
            let inner = inner.clone();
            std::thread::Builder::new()
                .name("dronecan-tick".into())
                .spawn(move || inner.tick_loop())
                .map_err(|e| e.to_string())?
        };
        Ok(Session {
            inner,
            threads: Mutex::new(vec![reader, ticker]),
        })
    }

    pub fn local_node(&self) -> u8 {
        self.inner.opts.local_node
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::Relaxed)
    }

    /// Stop the threads and close the port.
    pub fn stop(&self) {
        self.inner.running.store(false, Ordering::Relaxed);
        for t in self.threads.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            let _ = t.join();
        }
        self.inner.port.close();
        if let Some(mut l) = self.inner.log.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = l.flush();
        }
    }

    pub fn state(&self) -> DroneCanState {
        let i = &self.inner;
        let s = i.state.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        DroneCanState {
            connected: i.running.load(Ordering::Relaxed),
            description: i.opts.description.clone(),
            error: s.error.clone(),
            local_node: i.opts.local_node,
            rx_frames: i.rx_frames.load(Ordering::Relaxed),
            tx_frames: i.tx_frames.load(Ordering::Relaxed),
            rx_errors: i.rx_errors.load(Ordering::Relaxed),
            nodes: s
                .nodes
                .values()
                .map(|e| {
                    let mut n = e.node.clone();
                    n.online = now.duration_since(e.last_seen) < OFFLINE_AFTER;
                    n.update_available = s.updates_available.get(&n.id).cloned();
                    n
                })
                .collect(),
            log: s.log.iter().rev().cloned().collect(),
            param_read: s.param_read.clone(),
            update: s.update.clone(),
            log_file: i.opts.log_file.as_ref().map(|p| p.display().to_string()),
            dna: i.opts.dna,
        }
    }

    /// Every message type heard, by node.
    pub fn inspector(&self) -> Vec<CanMessageEntry> {
        let s = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let mut v: Vec<CanMessageEntry> = s
            .inspector
            .iter()
            .filter(|((_, _, _, inst), _)| *inst == 0)
            .filter_map(|(key, e)| Some((key, e, self.inner.reg.types.get(key.1)?)))
            .map(|((node, _, kind, _), e, ty)| CanMessageEntry {
                node: *node,
                type_name: ty.full_name.clone(),
                kind: *kind,
                type_id: e.type_id,
                peer: e.peer,
                count: e.count,
                hz: if now.duration_since(e.last) > Duration::from_secs(3) { 0.0 } else { e.hz },
                age_ms: now.duration_since(e.last).as_millis() as u64,
            })
            .collect();
        v.sort_by(|a, b| (a.node, &a.type_name, a.kind as u8).cmp(&(b.node, &b.type_name, b.kind as u8)));
        v
    }

    /// The latest value of `type_name` from `node` as fields, and its recent values as text.
    pub fn inspect(&self, node: u8, type_name: &str, kind: CanTransferKind) -> Option<CanInspect> {
        let reg = self.inner.reg;
        let ti = reg.index_of(type_name)?;
        let s = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        let e = s.inspector.get(&(node, ti, kind, 0))?;
        let t = reg.types.get(e.type_index)?;
        let sec = if t.kind == Kind::Service { t.section(e.response) } else { &t.request };
        Some(CanInspect {
            fields: fields_of(reg, sec, &e.value),
            recent: e.recent.iter().map(|(at, v)| format!("{at:9.3}  {}", value_text(v))).collect(),
        })
    }

    pub fn stats(&self) -> Vec<CanStatsRow> {
        let reg = self.inner.reg;
        let (Some(cs), Some(st)) = (reg.index_of("dronecan.protocol.CanStats"), reg.index_of("dronecan.protocol.Stats")) else {
            return Vec::new();
        };
        let s = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut rows: Vec<CanStatsRow> = s
            .inspector
            .iter()
            .filter(|((_, ti, _, _), _)| *ti == cs || *ti == st)
            .map(|((node, ti, _, inst), e)| CanStatsRow {
                node: *node,
                kind: if *ti == cs { "CanStats".into() } else { "Stats".into() },
                interface: (*ti == cs).then_some(inst.saturating_sub(1)),
                fields: match &e.value {
                    Value::Struct(f) => f.iter().filter_map(|(n, v)| v.as_f64().map(|x| (n.clone(), x))).collect(),
                    _ => Vec::new(),
                },
            })
            .collect();
        rows.sort_by(|a, b| (&a.kind, a.node, a.interface).cmp(&(&b.kind, b.node, b.interface)));
        rows
    }

    /// Watch every decoded transfer.
    pub fn tap(&self) -> Tap {
        let (tx, rx) = mpsc::channel();
        let id = self.inner.next_tap.fetch_add(1, Ordering::Relaxed);
        self.inner.taps.lock().unwrap_or_else(PoisonError::into_inner).push((id, tx));
        Tap {
            id,
            rx,
            inner: self.inner.clone(),
        }
    }

    /// Send a message (broadcast) of type `type_name` from MCS's node.
    pub fn broadcast(&self, type_name: &str, value: &Value) -> Result<(), String> {
        self.inner.broadcast(type_name, value)
    }

    /// Call service `type_name` of `node`: the response, or Err after `tries` × `timeout`.
    pub fn call(&self, node: u8, type_name: &str, request: &Value, timeout: Duration, tries: usize) -> Result<Value, String> {
        self.inner.call(node, type_name, request, timeout, tries)
    }

    /// Every parameter of `node` (GetSet by index until it answers an empty name).
    pub fn read_params(&self, node: u8, cancel: &AtomicBool) -> Result<Vec<CanParam>, String> {
        let mut out = Vec::new();
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).param_read = Some(CanParamProgress { node, done: 0 });
        let result = (|| {
            for index in 0..=8191u16 {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".to_string());
                }
                let req = Value::record([("index", Value::UInt(index as u64)), ("value", Value::union("empty", Value::empty()))]);
                let resp = self
                    .inner
                    .call(node, "uavcan.protocol.param.GetSet", &req, Duration::from_millis(500), 4)
                    .map_err(|e| format!("node {node} parameter {index}: {e}"))?;
                let p = param_from(index, &resp);
                if p.name.is_empty() {
                    return Ok(());
                }
                out.push(p);
                if let Some(pr) = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).param_read.as_mut() {
                    pr.done = index + 1;
                }
            }
            Ok(())
        })();
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).param_read = None;
        result.map(|_| out)
    }

    /// Set parameter `name` of `node`; the node's answer (its value may be clamped).
    pub fn set_param(&self, node: u8, name: &str, value: &CanParamValue) -> Result<CanParam, String> {
        let req = Value::record([("index", Value::UInt(0)), ("value", value.to_value()), ("name", Value::bytes(name.as_bytes()))]);
        let resp = self.inner.call(node, "uavcan.protocol.param.GetSet", &req, Duration::from_millis(500), 4)?;
        let p = param_from(0, &resp);
        if p.name != name {
            return Err(if p.name.is_empty() {
                format!("node {node} has no parameter {name}")
            } else {
                format!("node {node} answered {} for {name}", p.name)
            });
        }
        if p.value != *value && !(matches!((&p.value, value), (CanParamValue::Real(a), CanParamValue::Real(b)) if (a - b).abs() <= 1e-6 * b.abs().max(1.0))) {
            log::info!("DroneCAN node {node}: {name} set to {:?}, node keeps {:?}", value, p.value);
        }
        Ok(p)
    }

    /// ExecuteOpcode: 0 save to non-volatile storage, 1 erase it (defaults after a restart).
    pub fn param_opcode(&self, node: u8, opcode: u8) -> Result<(), String> {
        let req = Value::record([("opcode", Value::UInt(opcode as u64)), ("argument", Value::Int(0))]);
        let resp = self.inner.call(node, "uavcan.protocol.param.ExecuteOpcode", &req, Duration::from_secs(1), 4)?;
        if resp.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(format!("node {node} refused"))
        }
    }

    pub fn restart(&self, node: u8) -> Result<(), String> {
        let req = Value::record([("magic_number", Value::UInt(RESTART_MAGIC))]);
        // A node may restart before it answers: no answer is not a failure.
        match self.inner.call(node, "uavcan.protocol.RestartNode", &req, Duration::from_millis(500), 3) {
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(false) => Err(format!("node {node} refused to restart")),
            _ => Ok(()),
        }
    }

    /// Serve `data` as `path` to file.Read / file.GetInfo requests.
    pub fn serve_file(&self, path: &str, data: Arc<Vec<u8>>) {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .files
            .insert(path.to_string(), FileServed { data });
    }

    /// Report an update's progress; a new one (Starting, or none) forgets the reads seen.
    pub fn set_update(&self, u: Option<CanUpdateState>) {
        let mut s = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        if u.as_ref().is_none_or(|u| u.phase == CanUpdatePhase::Starting) {
            s.update_reads = None;
        }
        s.update = u;
    }

    pub fn set_updates_available(&self, m: HashMap<u8, String>) {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).updates_available = m;
    }

    /// (name, hardware version, software commit) of each node that has answered GetNodeInfo.
    pub fn node_infos(&self) -> Vec<(u8, String, String, Option<u32>)> {
        let s = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.nodes
            .values()
            .filter_map(|e| Some((e.node.id, e.node.name.clone()?, e.node.hw_version.clone().unwrap_or_default(), e.vcs_commit)))
            .collect()
    }

    pub fn node(&self, id: u8) -> Option<(CanNode, Option<u64>)> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .nodes
            .get(&id)
            .map(|e| (e.node.clone(), e.image_crc))
    }

    /// The update reads seen: node, bytes read so far, when the last read came.
    pub fn update_reads(&self) -> Option<(u8, u64, Instant)> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).update_reads
    }

    /// Ask a node for its GetNodeInfo again.
    pub fn refresh_info(&self, node: u8) {
        self.inner.request_info(node);
    }

    pub fn registry(&self) -> &'static Registry {
        self.inner.reg
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.threads.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
            self.stop();
        }
    }
}

/// A value as one line of text (the inspector's recent list).
pub fn value_text(v: &Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::UInt(u) => u.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => fmt_float(*f),
        Value::Array(a) => {
            if let Some(t) = printable(v) {
                return format!("{t:?}");
            }
            format!("[{}]", a.iter().map(value_text).collect::<Vec<_>>().join(", "))
        }
        Value::Struct(f) => format!(
            "{{{}}}",
            f.iter().map(|(n, v)| format!("{n}: {}", value_text(v))).collect::<Vec<_>>().join(", ")
        ),
        Value::Union(n, v) => format!("{n}: {}", value_text(v)),
    }
}

fn fmt_float(f: f64) -> String {
    if f.is_finite() && f == f.trunc() && f.abs() < 1e15 {
        format!("{f:.1}")
    } else {
        format!("{}", (f as f32))
    }
}

/// A byte array that reads as text (names, log lines).
fn printable(v: &Value) -> Option<String> {
    let b = v.as_bytes()?;
    if b.is_empty() || !b.iter().all(|&c| (0x20..0x7F).contains(&c) || c == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&b).trim_end_matches('\0').to_string())
}

/// Fields of `v` (of section `sec`) for the inspector, with constant names beside values
/// (`health 0 (HEALTH_OK)`).
pub fn fields_of(reg: &Registry, sec: &Section, v: &Value) -> Vec<InspectField> {
    let Value::Struct(fields) = v else {
        if let Value::Union(n, inner) = v {
            let ty = sec.fields.iter().find(|f| f.name.as_deref() == Some(n)).map(|f| &f.ty);
            return vec![field_of(reg, n, ty, inner, sec)];
        }
        return Vec::new();
    };
    fields
        .iter()
        .map(|(n, val)| {
            let ty = sec.fields.iter().find(|f| f.name.as_deref() == Some(n)).map(|f| &f.ty);
            field_of(reg, n, ty, val, sec)
        })
        .collect()
}

fn field_of(reg: &Registry, name: &str, ty: Option<&Ty>, v: &Value, sec: &Section) -> InspectField {
    let leaf = |value: String, number: Option<f64>| InspectField {
        name: name.to_string(),
        value: Some(value),
        number,
        children: Vec::new(),
    };
    match (v, ty) {
        (Value::Struct(_) | Value::Union(..), Some(Ty::Compound(c))) => InspectField {
            name: name.to_string(),
            value: None,
            number: None,
            children: reg.types.get(*c).map(|t| fields_of(reg, &t.request, v)).unwrap_or_default(),
        },
        (Value::Array(items), Some(Ty::Array { elem, .. })) => {
            if let Some(t) = printable(v) {
                return leaf(format!("{t:?}"), None);
            }
            match elem.as_ref() {
                Ty::Compound(c) => InspectField {
                    name: name.to_string(),
                    value: Some(format!("{} items", items.len())),
                    number: None,
                    children: items
                        .iter()
                        .enumerate()
                        .map(|(i, it)| InspectField {
                            name: format!("[{i}]"),
                            value: None,
                            number: None,
                            children: reg.types.get(*c).map(|t| fields_of(reg, &t.request, it)).unwrap_or_default(),
                        })
                        .collect(),
                },
                _ if items.len() > 16 => leaf(
                    format!(
                        "[{}] ({} items)",
                        items.iter().take(16).map(value_text).collect::<Vec<_>>().join(", ") + ", …",
                        items.len()
                    ),
                    None,
                ),
                _ => leaf(format!("[{}]", items.iter().map(value_text).collect::<Vec<_>>().join(", ")), None),
            }
        }
        _ => {
            let number = v.as_f64();
            let mut text = value_text(v);
            // A constant of this section named after the field: NodeStatus' HEALTH_OK for health.
            if let Some(x) = number {
                let prefix = format!("{}_", name.to_uppercase());
                let mut names = sec.constants.iter().filter(|c| c.value == x).map(|c| c.name.as_str());
                if let Some(name) = names.find_map(|name| name.strip_prefix(prefix.as_str())) {
                    text = format!("{text} ({name})");
                }
            }
            leaf(text, number)
        }
    }
}

impl Inner {
    fn now_s(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn write_log(&self, f: &CanFrame) {
        if let Some(l) = self.log.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            let _ = l.write_all(slcan_line(f).as_bytes());
            let _ = l.write_all(b"\r");
        }
    }

    fn send_frames(&self, frames: &[CanFrame]) -> Result<(), String> {
        for f in frames {
            self.port.send(f)?;
            self.tx_frames.fetch_add(1, Ordering::Relaxed);
            self.write_log(f);
        }
        Ok(())
    }

    fn next_tid(&self, service: bool, type_id: u16, dest: u8) -> u8 {
        let mut t = self.tids.lock().unwrap_or_else(PoisonError::into_inner);
        let e = t.entry((service, type_id, dest)).or_insert(0);
        let v = *e;
        *e = (v + 1) & 0x1F;
        v
    }

    fn type_of(&self, name: &str) -> Result<(usize, u16), String> {
        let i = self.reg.index_of(name).ok_or_else(|| format!("unknown DroneCAN type {name}"))?;
        let id = self.reg.at(i)?.dtid.ok_or_else(|| format!("{name} has no data type id"))?;
        Ok((i, id))
    }

    fn broadcast(&self, name: &str, value: &Value) -> Result<(), String> {
        let (ti, dtid) = self.type_of(name)?;
        let t = self.reg.at(ti)?;
        let payload = codec::encode(self.reg, ti, false, value, false)?;
        let tid = self.next_tid(false, dtid, 0);
        let id = CanId::message(PRIORITY, dtid, self.opts.local_node).raw();
        self.send_frames(&split(id, tid, &payload, t.crc_base))
    }

    fn send_service(&self, ti: usize, request: bool, dest: u8, tid: u8, priority: u8, value: &Value) -> Result<(), String> {
        let t = self.reg.at(ti)?;
        let dtid = t.dtid.unwrap_or(0);
        let payload = codec::encode(self.reg, ti, !request, value, false)?;
        let id = CanId::service(priority, dtid as u8, request, self.opts.local_node, dest).raw();
        self.send_frames(&split(id, tid, &payload, t.crc_base))
    }

    /// Send a request without waiting (its response goes to the handlers).
    fn request(&self, node: u8, name: &str, value: &Value) -> Result<(), String> {
        let (ti, dtid) = self.type_of(name)?;
        let tid = self.next_tid(true, dtid, node);
        self.send_service(ti, true, node, tid, PRIORITY, value)
    }

    fn request_info(&self, node: u8) {
        let _ = self.request(node, "uavcan.protocol.GetNodeInfo", &Value::empty());
    }

    fn call(&self, node: u8, name: &str, request: &Value, timeout: Duration, tries: usize) -> Result<Value, String> {
        if !self.running.load(Ordering::Relaxed) {
            return Err("DroneCAN is not connected".into());
        }
        let (ti, dtid) = self.type_of(name)?;
        for _ in 0..tries.max(1) {
            let tid = self.next_tid(true, dtid, node);
            let (tx, rx) = mpsc::channel();
            self.waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Waiter { node, service: dtid, tid, tx });
            let sent = self.send_service(ti, true, node, tid, PRIORITY, request);
            let got = if sent.is_ok() { rx.recv_timeout(timeout).ok() } else { None };
            self.waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|w| !(w.node == node && w.service == dtid && w.tid == tid));
            sent?;
            if let Some(v) = got {
                return Ok(v);
            }
            if !self.running.load(Ordering::Relaxed) {
                return Err("DroneCAN disconnected".into());
            }
        }
        Err(format!("no answer from node {node}"))
    }

    fn read_loop(self: Arc<Self>) {
        while self.running.load(Ordering::Relaxed) {
            match self.port.recv(Duration::from_millis(100)) {
                Ok(Some(f)) => {
                    self.rx_frames.fetch_add(1, Ordering::Relaxed);
                    self.write_log(&f);
                    if catch_unwind(AssertUnwindSafe(|| self.on_frame(&f))).is_err() {
                        log::error!("DroneCAN: a frame handler panicked; frame {}", slcan_line(&f));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    log::warn!("DroneCAN: {}: {e}", self.opts.description);
                    self.state.lock().unwrap_or_else(PoisonError::into_inner).error = Some(format!("Connection lost: {e}"));
                    self.running.store(false, Ordering::Relaxed);
                }
            }
        }
    }

    fn tick_loop(self: Arc<Self>) {
        let mut last_status = Instant::now() - Duration::from_secs(2);
        let mut round = 0u64;
        while self.running.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            if last_status.elapsed() < Duration::from_secs(1) {
                continue;
            }
            last_status = Instant::now();
            round += 1;
            let _ = catch_unwind(AssertUnwindSafe(|| self.tick(round)));
        }
    }

    fn tick(&self, round: u64) {
        let status = Value::record([
            ("uptime_sec", Value::UInt(self.started.elapsed().as_secs())),
            ("health", Value::UInt(0)),
            ("mode", Value::UInt(0)),
            ("sub_mode", Value::UInt(0)),
            ("vendor_specific_status_code", Value::UInt(0)),
        ]);
        if let Err(e) = self.broadcast("uavcan.protocol.NodeStatus", &status) {
            log::debug!("DroneCAN NodeStatus: {e}");
        }
        // Nodes whose info is missing: ask (again every 3 s); every 10 s refresh one node.
        let mut ask = Vec::new();
        {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            s.reassembler.prune(Instant::now());
            let ids: Vec<u8> = s.nodes.keys().copied().collect();
            for e in s.nodes.values_mut() {
                let online = e.last_seen.elapsed() < OFFLINE_AFTER;
                if online && e.node.name.is_none() && e.info_asked.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                    e.info_asked = Some(Instant::now());
                    ask.push(e.node.id);
                }
            }
            if round.is_multiple_of(10) && !ids.is_empty() {
                let i = s.info_round % ids.len();
                s.info_round += 1;
                if let Some(id) = ids.get(i).filter(|id| !ask.contains(id)) {
                    ask.push(*id);
                }
            }
        }
        for n in ask {
            self.request_info(n);
        }
    }

    fn on_frame(&self, f: &CanFrame) {
        let id = CanId::parse(f.id);
        // Our own frames (multicast loops them back).
        if id.source == self.opts.local_node && id.source != 0 {
            return;
        }
        let t = self.state.lock().unwrap_or_else(PoisonError::into_inner).reassembler.push(f);
        if let Some(t) = t {
            self.on_transfer(t);
        }
    }

    fn on_transfer(&self, t: Received) {
        let reg = self.reg;
        let ti = if t.id.service {
            reg.service(t.id.type_id)
        } else if t.id.source == 0 {
            // Anonymous: only the low 2 bits of the id; Allocation (1) is the one in use.
            reg.message(if t.id.type_id == 1 { 1 } else { u16::MAX })
        } else {
            reg.message(t.id.type_id)
        }
        .and_then(|c| reg.index_of(&c.full_name));
        let Some(ti) = ti else { return };
        let Ok(ty) = reg.at(ti) else { return };
        let response = t.id.service && !t.id.request;
        let value = match t.checked_payload(ty.crc_base).and_then(|p| codec::decode(reg, ti, response, p, t.fd)) {
            Ok(v) => v,
            Err(e) => {
                self.rx_errors.fetch_add(1, Ordering::Relaxed);
                log::debug!("DroneCAN {} from {}: {e}", ty.full_name, t.id.source);
                return;
            }
        };
        let kind = if !t.id.service {
            CanTransferKind::Message
        } else if t.id.request {
            CanTransferKind::Request
        } else {
            CanTransferKind::Response
        };
        self.record(&t, ti, kind, &value);
        {
            let taps = self.taps.lock().unwrap_or_else(PoisonError::into_inner);
            for (_, tx) in taps.iter() {
                let _ = tx.send((t.id.source, ty.full_name.clone(), value.clone()));
            }
        }
        let to_us = t.id.service && t.id.dest == self.opts.local_node;
        match (ty.full_name.as_str(), kind) {
            ("uavcan.protocol.NodeStatus", _) => self.on_node_status(t.id.source, &value),
            ("uavcan.protocol.GetNodeInfo", CanTransferKind::Response) => self.on_node_info(t.id.source, &value),
            ("uavcan.protocol.GetNodeInfo", CanTransferKind::Request) if to_us => self.answer_node_info(&t),
            ("uavcan.protocol.debug.LogMessage", _) => self.on_log(t.id.source, &value),
            ("uavcan.protocol.dynamic_node_id.Allocation", _) if t.id.source == 0 && self.opts.dna => self.on_allocation(&t, &value),
            ("uavcan.protocol.file.Read", CanTransferKind::Request) if to_us => self.answer_read(&t, &value),
            ("uavcan.protocol.file.GetInfo", CanTransferKind::Request) if to_us => self.answer_get_info(&t, &value),
            _ => {}
        }
        if kind == CanTransferKind::Response && to_us {
            let mut w = self.waiters.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(pos) = w
                .iter()
                .position(|w| w.node == t.id.source && w.service == t.id.type_id && w.tid == t.transfer_id)
            {
                let w = w.remove(pos);
                let _ = w.tx.send(value);
            }
        }
    }

    fn record(&self, t: &Received, ti: usize, kind: CanTransferKind, value: &Value) {
        let now = Instant::now();
        let at = self.now_s();
        let reg = self.reg;
        // CanStats comes once per interface: one entry each (instance = interface + 1); the main
        // entry (instance 0) holds the latest of any.
        let mut keys = vec![(t.id.source, ti, kind, 0u8)];
        if reg.at(ti).is_ok_and(|t| t.full_name == "dronecan.protocol.CanStats") {
            let iface = value.get("interface").and_then(Value::as_u64).unwrap_or(0) as u8;
            keys.push((t.id.source, ti, kind, iface.saturating_add(1)));
        }
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for key in keys {
            let e = s.inspector.entry(key).or_insert_with(|| InspectEntry {
                type_index: ti,
                response: kind == CanTransferKind::Response,
                type_id: t.id.type_id,
                peer: t.id.service.then_some(t.id.dest),
                count: 0,
                last: now,
                hz: 0.0,
                value: value.clone(),
                recent: VecDeque::new(),
            });
            let dt = now.duration_since(e.last).as_secs_f64();
            if e.count > 0 && dt > 0.0 {
                let inst = 1.0 / dt;
                e.hz = if e.hz == 0.0 { inst } else { e.hz * 0.8 + inst * 0.2 };
            }
            e.count += 1;
            e.last = now;
            e.value = value.clone();
            e.recent.push_back((at, value.clone()));
            if e.recent.len() > RECENT_KEEP {
                e.recent.pop_front();
            }
        }
    }

    fn on_node_status(&self, src: u8, v: &Value) {
        if src == 0 {
            return;
        }
        let health = CanHealth::from(v.get("health").and_then(Value::as_u64).unwrap_or(0));
        let mode = CanMode::from(v.get("mode").and_then(Value::as_u64).unwrap_or(0));
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let new = !s.nodes.contains_key(&src);
        let e = s.nodes.entry(src).or_insert_with(|| NodeEntry {
            node: CanNode {
                id: src,
                name: None,
                health,
                mode,
                sub_mode: 0,
                uptime_sec: 0,
                vendor_code: 0,
                online: true,
                hw_version: None,
                unique_id: None,
                sw_version: None,
                sw_crc: None,
                update_available: None,
            },
            last_seen: Instant::now(),
            info_asked: None,
            image_crc: None,
            vcs_commit: None,
        });
        let uptime = v.get("uptime_sec").and_then(Value::as_u64).unwrap_or(0) as u32;
        // Restarted (uptime went back): its info may have changed (a firmware update).
        let restarted = uptime + 2 < e.node.uptime_sec;
        e.node.health = health;
        e.node.mode = mode;
        e.node.sub_mode = v.get("sub_mode").and_then(Value::as_u64).unwrap_or(0) as u8;
        e.node.uptime_sec = uptime;
        e.node.vendor_code = v.get("vendor_specific_status_code").and_then(Value::as_u64).unwrap_or(0) as u16;
        e.last_seen = Instant::now();
        if new || restarted {
            e.info_asked = Some(Instant::now());
            drop(s);
            self.request_info(src);
        }
    }

    fn on_node_info(&self, src: u8, v: &Value) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let uid = v.path("hardware_version.unique_id").and_then(Value::as_bytes);
        if let Some(uid) = &uid {
            s.dna.allocated.insert(src, uid.clone());
        }
        let Some(e) = s.nodes.get_mut(&src) else { return };
        e.node.name = v.get("name").and_then(Value::as_text);
        let hw = v.get("hardware_version");
        e.node.hw_version = hw.map(|h| {
            format!(
                "{}.{}",
                h.get("major").and_then(Value::as_u64).unwrap_or(0),
                h.get("minor").and_then(Value::as_u64).unwrap_or(0)
            )
        });
        e.node.unique_id = uid.map(|u| hex(&u));
        if let Some(sw) = v.get("software_version") {
            let flags = sw.get("optional_field_flags").and_then(Value::as_u64).unwrap_or(0);
            let commit = sw.get("vcs_commit").and_then(Value::as_u64).unwrap_or(0) as u32;
            let crc = sw.get("image_crc").and_then(Value::as_u64).unwrap_or(0);
            let (maj, min) = (
                sw.get("major").and_then(Value::as_u64).unwrap_or(0),
                sw.get("minor").and_then(Value::as_u64).unwrap_or(0),
            );
            e.node.sw_version = Some(if flags & 1 != 0 {
                format!("{maj}.{min}.{commit:08x}")
            } else {
                format!("{maj}.{min}")
            });
            e.vcs_commit = (flags & 1 != 0).then_some(commit);
            e.image_crc = (flags & 2 != 0).then_some(crc);
            e.node.sw_crc = (flags & 2 != 0).then(|| format!("{crc:016X}"));
        }
    }

    fn answer_node_info(&self, t: &Received) {
        let Some(ti) = self.reg.index_of("uavcan.protocol.GetNodeInfo") else { return };
        let mut uid = [0u8; 16];
        uid[..3].copy_from_slice(b"MCS");
        let version: Vec<u64> = env!("CARGO_PKG_VERSION").split('.').map(|x| x.parse().unwrap_or(0)).collect();
        let v = Value::record([
            (
                "status",
                Value::record([
                    ("uptime_sec", Value::UInt(self.started.elapsed().as_secs())),
                    ("health", Value::UInt(0)),
                    ("mode", Value::UInt(0)),
                ]),
            ),
            (
                "software_version",
                Value::record([
                    ("major", Value::UInt(*version.first().unwrap_or(&0))),
                    ("minor", Value::UInt(*version.get(1).unwrap_or(&0))),
                ]),
            ),
            ("hardware_version", Value::record([("unique_id", Value::bytes(&uid))])),
            ("name", Value::bytes(b"io.github.mat-map-lab.mcs")),
        ]);
        let _ = self.send_service(ti, false, t.id.source, t.transfer_id, t.id.priority, &v);
    }

    fn on_log(&self, src: u8, v: &Value) {
        let level = match v.path("level.value").and_then(Value::as_u64).unwrap_or(1) {
            0 => CanLogLevel::Debug,
            1 => CanLogLevel::Info,
            2 => CanLogLevel::Warning,
            _ => CanLogLevel::Error,
        };
        let e = CanLogEntry {
            node: src,
            level,
            source: v.get("source").and_then(Value::as_text).unwrap_or_default(),
            text: v.get("text").and_then(Value::as_text).unwrap_or_default(),
            at: self.now_s(),
        };
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.log.push_back(e);
        if s.log.len() > LOG_KEEP {
            s.log.pop_front();
        }
    }

    /// Dynamic node id allocation (DroneCAN's centralized allocator): the node sends its unique id
    /// in up to three anonymous parts; each is answered with what was gathered so far, and the
    /// last with the node id given.
    fn on_allocation(&self, t: &Received, v: &Value) {
        let first = v.get("first_part_of_unique_id").and_then(Value::as_bool).unwrap_or(false);
        let part = v.get("unique_id").and_then(Value::as_bytes).unwrap_or_default();
        let wanted = v.get("node_id").and_then(Value::as_u64).unwrap_or(0) as u8;
        let reply = {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let stale = s.dna.last.is_some_and(|l| l.elapsed() > Duration::from_millis(1000));
            if stale {
                s.dna.pending.clear();
            }
            s.dna.last = Some(Instant::now());
            if first {
                s.dna.pending = part;
                Some((0u8, s.dna.pending.clone()))
            } else if !s.dna.pending.is_empty() && s.dna.pending.len() < 16 {
                s.dna.pending.extend_from_slice(&part);
                if s.dna.pending.len() >= 16 {
                    let uid = std::mem::take(&mut s.dna.pending);
                    let local = self.opts.local_node;
                    let id = if let Some((&id, _)) = s.dna.allocated.iter().find(|(_, u)| **u == uid) {
                        id
                    } else {
                        let free =
                            |s: &State, id: u8| id != local && (1..=125).contains(&id) && !s.nodes.contains_key(&id) && !s.dna.allocated.contains_key(&id);
                        let id = if wanted != 0 && free(&s, wanted) {
                            Some(wanted)
                        } else {
                            (1..=125u8).rev().find(|&id| free(&s, id))
                        };
                        match id {
                            Some(id) => id,
                            None => return,
                        }
                    };
                    s.dna.allocated.insert(id, uid.clone());
                    log::info!("DroneCAN: node id {id} allocated to {}", hex(&uid));
                    Some((id, uid))
                } else {
                    Some((0, s.dna.pending.clone()))
                }
            } else {
                s.dna.pending.clear();
                None
            }
        };
        if let Some((id, uid)) = reply {
            let msg = Value::record([
                ("node_id", Value::UInt(id as u64)),
                ("first_part_of_unique_id", Value::Bool(false)),
                ("unique_id", Value::bytes(&uid)),
            ]);
            let _ = self.broadcast("uavcan.protocol.dynamic_node_id.Allocation", &msg);
        }
        let _ = t;
    }

    fn answer_read(&self, t: &Received, v: &Value) {
        let Some(ti) = self.reg.index_of("uavcan.protocol.file.Read") else { return };
        let path = v.path("path.path").and_then(Value::as_text).unwrap_or_default();
        let offset = v.get("offset").and_then(Value::as_u64).unwrap_or(0);
        let (resp, read) = {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            match s.files.get(&path).map(|f| f.data.clone()) {
                Some(data) => {
                    let start = (offset as usize).min(data.len());
                    let end = (start + READ_CHUNK).min(data.len());
                    let chunk = data.get(start..end).unwrap_or_default();
                    if s.update.as_ref().is_some_and(|u| u.node == t.id.source) {
                        let got = offset + chunk.len() as u64;
                        let best = s.update_reads.map(|(_, b, _)| b).unwrap_or(0).max(got);
                        s.update_reads = Some((t.id.source, best, Instant::now()));
                    }
                    (
                        Value::record([("error", Value::record([("value", Value::Int(0))])), ("data", Value::bytes(chunk))]),
                        true,
                    )
                }
                None => (Value::record([("error", Value::record([("value", Value::Int(2))]))]), false),
            }
        };
        if !read {
            log::warn!("DroneCAN node {} asked for {path:?}, which MCS does not serve", t.id.source);
        }
        let _ = self.send_service(ti, false, t.id.source, t.transfer_id, t.id.priority, &resp);
    }

    fn answer_get_info(&self, t: &Received, v: &Value) {
        let Some(ti) = self.reg.index_of("uavcan.protocol.file.GetInfo") else {
            return;
        };
        let path = v.path("path.path").and_then(Value::as_text).unwrap_or_default();
        let size = self.state.lock().unwrap_or_else(PoisonError::into_inner).files.get(&path).map(|f| f.data.len());
        let resp = match size {
            // FLAG_FILE | FLAG_READABLE
            Some(n) => Value::record([
                ("size", Value::UInt(n as u64)),
                ("error", Value::record([("value", Value::Int(0))])),
                ("entry_type", Value::record([("flags", Value::UInt(1 | 8))])),
            ]),
            None => Value::record([("error", Value::record([("value", Value::Int(2))]))]),
        };
        let _ = self.send_service(ti, false, t.id.source, t.transfer_id, t.id.priority, &resp);
    }
}
