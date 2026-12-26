//! A fake DroneCAN node on a [`super::iface::Loopback`] bus, for tests: NodeStatus, GetNodeInfo,
//! parameters (GetSet, ExecuteOpcode), RestartNode, a firmware update (BeginFirmwareUpdate, then
//! file.Read from the requester until the end of the file), LogMessage; and, when started without
//! a node id, it first asks for one with dynamic node id allocation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::codec::{self, Value};
use super::dsdl::Registry;
use super::iface::{CanPort, Loopback};
use super::session::CanParamValue;
use super::transfer::{CanId, Reassembler, split};

#[derive(Debug, Clone)]
pub struct FakeParam {
    pub name: String,
    pub value: CanParamValue,
    pub default: CanParamValue,
}

/// What the fake node did, for the test to check.
#[derive(Debug, Default, Clone)]
pub struct FakeLog {
    pub saved: usize,
    pub erased: usize,
    pub restarts: usize,
    /// The firmware read, once complete.
    pub firmware: Option<Vec<u8>>,
    pub node_id: u8,
}

pub struct FakeNode {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub log: Arc<Mutex<FakeLog>>,
    pub params: Arc<Mutex<Vec<FakeParam>>>,
}

impl Drop for FakeNode {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn default_params() -> Vec<FakeParam> {
    vec![
        FakeParam {
            name: "CAN_NODE".into(),
            value: CanParamValue::Integer(0),
            default: CanParamValue::Integer(0),
        },
        FakeParam {
            name: "GPS_TYPE".into(),
            value: CanParamValue::Integer(1),
            default: CanParamValue::Integer(1),
        },
        FakeParam {
            name: "MAG_SCALE".into(),
            value: CanParamValue::Real(1.5),
            default: CanParamValue::Real(1.0),
        },
        FakeParam {
            name: "LED_ON".into(),
            value: CanParamValue::Boolean(true),
            default: CanParamValue::Boolean(true),
        },
        FakeParam {
            name: "SERIAL_NAME".into(),
            value: CanParamValue::String("gps".into()),
            default: CanParamValue::String("gps".into()),
        },
    ]
}

struct Node {
    port: Loopback,
    reg: &'static Registry,
    id: u8,
    tid: u8,
    log: Arc<Mutex<FakeLog>>,
    params: Arc<Mutex<Vec<FakeParam>>>,
    started: Instant,
    mode: u64,
    name: String,
    crc: u64,
    /// Firmware being read: from node, path, bytes so far, next request time.
    fw: Option<(u8, Vec<u8>, Vec<u8>, Instant)>,
    reads_pending: Option<u8>,
}

impl Node {
    fn send_msg(&mut self, name: &str, v: &Value) {
        let Some(ti) = self.reg.index_of(name) else { return };
        let Ok(t) = self.reg.at(ti) else { return };
        let Some(dtid) = t.dtid else { return };
        let Ok(payload) = codec::encode(self.reg, ti, false, v, false) else { return };
        let id = CanId::message(16, dtid, self.id);
        let id = if self.id == 0 {
            // Anonymous: discriminator from the payload's CRC, type id low 2 bits.
            CanId {
                discriminator: super::dsdl::crc16(0xFFFF, &payload) & 0x3FFF,
                ..id
            }
        } else {
            id
        };
        self.tid = (self.tid + 1) & 31;
        for f in split(id.raw(), self.tid, &payload, t.crc_base) {
            let _ = self.port.send(&f);
        }
    }

    fn send_svc(&mut self, name: &str, request: bool, dest: u8, tid: u8, v: &Value) {
        let Some(ti) = self.reg.index_of(name) else { return };
        let Ok(t) = self.reg.at(ti) else { return };
        let Some(dtid) = t.dtid else { return };
        let Ok(payload) = codec::encode(self.reg, ti, !request, v, false) else {
            return;
        };
        let id = CanId::service(16, dtid as u8, request, self.id, dest);
        for f in split(id.raw(), tid, &payload, t.crc_base) {
            let _ = self.port.send(&f);
        }
    }

    fn status(&mut self) {
        let v = Value::record([
            ("uptime_sec", Value::UInt(self.started.elapsed().as_secs())),
            ("health", Value::UInt(0)),
            ("mode", Value::UInt(self.mode)),
        ]);
        self.send_msg("uavcan.protocol.NodeStatus", &v);
    }

    fn param_value(p: &FakeParam) -> Value {
        Value::record([
            ("value", value_of(&p.value)),
            ("default_value", value_of(&p.default)),
            (
                "max_value",
                if matches!(p.value, CanParamValue::Integer(_)) {
                    Value::union("integer_value", Value::Int(100))
                } else {
                    Value::union("empty", Value::empty())
                },
            ),
            (
                "min_value",
                if matches!(p.value, CanParamValue::Integer(_)) {
                    Value::union("integer_value", Value::Int(0))
                } else {
                    Value::union("empty", Value::empty())
                },
            ),
            ("name", Value::bytes(p.name.as_bytes())),
        ])
    }

    fn on_request(&mut self, name: &str, src: u8, tid: u8, v: &Value) {
        match name {
            "uavcan.protocol.GetNodeInfo" => {
                let r = Value::record([
                    (
                        "status",
                        Value::record([("uptime_sec", Value::UInt(self.started.elapsed().as_secs())), ("mode", Value::UInt(self.mode))]),
                    ),
                    (
                        "software_version",
                        Value::record([
                            ("major", Value::UInt(1)),
                            ("minor", Value::UInt(6)),
                            ("optional_field_flags", Value::UInt(3)),
                            ("vcs_commit", Value::UInt(0xabcdef01)),
                            ("image_crc", Value::UInt(self.crc)),
                        ]),
                    ),
                    (
                        "hardware_version",
                        Value::record([("major", Value::UInt(2)), ("minor", Value::UInt(1)), ("unique_id", Value::bytes(&[0x42; 16]))]),
                    ),
                    ("name", Value::bytes(self.name.as_bytes())),
                ]);
                self.send_svc(name, false, src, tid, &r);
            }
            "uavcan.protocol.param.GetSet" => {
                let pname = v.get("name").and_then(Value::as_text).unwrap_or_default();
                let mut params = self.params.lock().unwrap_or_else(PoisonError::into_inner);
                let idx = if pname.is_empty() {
                    v.get("index").and_then(Value::as_u64).map(|i| i as usize)
                } else {
                    params.iter().position(|p| p.name == pname)
                };
                let set = super::session::CanParamValue::from_value(v.get("value"));
                let r = match idx.and_then(|i| params.get_mut(i)) {
                    Some(p) => {
                        if set != CanParamValue::Empty && !pname.is_empty() {
                            // Integers are clamped to 0..100 like a real node's limits.
                            p.value = match set {
                                CanParamValue::Integer(i) => CanParamValue::Integer(i.clamp(0, 100)),
                                other => other,
                            };
                        }
                        Self::param_value(p)
                    }
                    None => Value::record([]),
                };
                drop(params);
                self.send_svc(name, false, src, tid, &r);
            }
            "uavcan.protocol.param.ExecuteOpcode" => {
                let op = v.get("opcode").and_then(Value::as_u64).unwrap_or(9);
                let mut l = self.log.lock().unwrap_or_else(PoisonError::into_inner);
                match op {
                    0 => l.saved += 1,
                    1 => {
                        l.erased += 1;
                        for p in self.params.lock().unwrap_or_else(PoisonError::into_inner).iter_mut() {
                            p.value = p.default.clone();
                        }
                    }
                    _ => {}
                }
                drop(l);
                self.send_svc(name, false, src, tid, &Value::record([("ok", Value::Bool(op <= 1))]));
            }
            "uavcan.protocol.RestartNode" => {
                let ok = v.get("magic_number").and_then(Value::as_u64) == Some(super::session::RESTART_MAGIC);
                self.send_svc(name, false, src, tid, &Value::record([("ok", Value::Bool(ok))]));
                if ok {
                    self.log.lock().unwrap_or_else(PoisonError::into_inner).restarts += 1;
                    self.started = Instant::now();
                }
            }
            "uavcan.protocol.file.BeginFirmwareUpdate" => {
                let from = v.get("source_node_id").and_then(Value::as_u64).unwrap_or(src as u64) as u8;
                let path = v.path("image_file_remote_path.path").and_then(Value::as_bytes).unwrap_or_default();
                self.send_svc(name, false, src, tid, &Value::record([("error", Value::UInt(0))]));
                self.mode = 3;
                self.fw = Some((if from == 0 { src } else { from }, path, Vec::new(), Instant::now()));
            }
            _ => {}
        }
    }

    fn next_read(&mut self) {
        if let Some((from, path, got, at)) = &mut self.fw
            && Instant::now() >= *at
        {
            *at = Instant::now() + Duration::from_millis(500); // re-ask if the answer is lost
            let req = Value::record([
                ("offset", Value::UInt(got.len() as u64)),
                ("path", Value::record([("path", Value::bytes(path))])),
            ]);
            let (from, tid) = (*from, self.tid);
            self.tid = (self.tid + 1) & 31;
            self.reads_pending = Some(tid);
            self.send_svc("uavcan.protocol.file.Read", true, from, tid, &req);
        }
    }

    fn on_read_response(&mut self, tid: u8, v: &Value) {
        if self.reads_pending != Some(tid) {
            return;
        }
        let data = v.get("data").and_then(Value::as_bytes).unwrap_or_default();
        let Some((_, _, got, at)) = &mut self.fw else { return };
        got.extend_from_slice(&data);
        *at = Instant::now();
        if data.len() < 256 {
            let image = std::mem::take(got);
            self.crc = super::update::image_crc(&image).unwrap_or(0);
            self.log.lock().unwrap_or_else(PoisonError::into_inner).firmware = Some(image);
            self.fw = None;
            self.mode = 0;
            self.started = Instant::now();
        }
    }
}

fn value_of(v: &CanParamValue) -> Value {
    match v {
        CanParamValue::Empty => Value::union("empty", Value::empty()),
        CanParamValue::Integer(i) => Value::union("integer_value", Value::Int(*i)),
        CanParamValue::Real(f) => Value::union("real_value", Value::Float(*f)),
        CanParamValue::Boolean(b) => Value::union("boolean_value", Value::UInt(*b as u64)),
        CanParamValue::String(s) => Value::union("string_value", Value::bytes(s.as_bytes())),
    }
}

impl FakeNode {
    /// Start a node with id `id` (0: ask for one by dynamic allocation, wanting `wanted`).
    pub fn start(port: Loopback, id: u8, wanted: u8, name: &str) -> FakeNode {
        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Mutex::new(FakeLog {
            node_id: id,
            ..Default::default()
        }));
        let params = Arc::new(Mutex::new(default_params()));
        let mut n = Node {
            port,
            reg: Registry::builtin(),
            id,
            tid: 0,
            log: log.clone(),
            params: params.clone(),
            started: Instant::now(),
            mode: 0,
            name: name.to_string(),
            crc: 0x1111_2222_3333_4444,
            fw: None,
            reads_pending: None,
        };
        let thread = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let uid = [0x5Au8; 16];
                let mut r = Reassembler::default();
                let mut next_status = Instant::now();
                let mut dna_stage = 0usize;
                while !stop.load(Ordering::Relaxed) {
                    if Instant::now() >= next_status {
                        next_status = Instant::now() + Duration::from_millis(200);
                        if n.id != 0 {
                            n.status();
                            if n.started.elapsed() < Duration::from_millis(250) {
                                let lm = Value::record([
                                    ("level", Value::record([("value", Value::UInt(2))])),
                                    ("source", Value::bytes(b"fake")),
                                    ("text", Value::bytes(b"hello")),
                                ]);
                                n.send_msg("uavcan.protocol.debug.LogMessage", &lm);
                            }
                        } else if dna_stage == 0 {
                            // First stage of the allocation: the first 6 bytes of the unique id.
                            let v = Value::record([
                                ("node_id", Value::UInt(wanted as u64)),
                                ("first_part_of_unique_id", Value::Bool(true)),
                                ("unique_id", Value::bytes(&uid[..6])),
                            ]);
                            n.send_msg("uavcan.protocol.dynamic_node_id.Allocation", &v);
                        }
                    }
                    n.next_read();
                    let Ok(Some(f)) = n.port.recv(Duration::from_millis(5)) else { continue };
                    let Some(t) = r.push(&f) else { continue };
                    let reg = n.reg;
                    let c = if t.id.service { reg.service(t.id.type_id) } else { reg.message(t.id.type_id) };
                    let Some(c) = c else { continue };
                    let Some(ti) = reg.index_of(&c.full_name) else { continue };
                    let Ok(p) = t.checked_payload(c.crc_base) else { continue };
                    let Ok(v) = codec::decode(reg, ti, t.id.service && !t.id.request, p, false) else {
                        continue;
                    };
                    if n.id == 0 && c.full_name == "uavcan.protocol.dynamic_node_id.Allocation" {
                        let got = v.get("unique_id").and_then(Value::as_bytes).unwrap_or_default();
                        if !uid.starts_with(&got) {
                            continue;
                        }
                        let given = v.get("node_id").and_then(Value::as_u64).unwrap_or(0) as u8;
                        if got.len() == 16 && given != 0 {
                            n.id = given;
                            n.log.lock().unwrap_or_else(PoisonError::into_inner).node_id = given;
                        } else {
                            dna_stage = got.len();
                            let part = uid.get(got.len()..(got.len() + 6).min(16)).unwrap_or_default();
                            let v = Value::record([
                                ("node_id", Value::UInt(wanted as u64)),
                                ("first_part_of_unique_id", Value::Bool(false)),
                                ("unique_id", Value::bytes(part)),
                            ]);
                            n.send_msg("uavcan.protocol.dynamic_node_id.Allocation", &v);
                        }
                        continue;
                    }
                    if !t.id.service || t.id.dest != n.id || n.id == 0 {
                        continue;
                    }
                    if t.id.request {
                        n.on_request(&c.full_name, t.id.source, t.transfer_id, &v);
                    } else if c.full_name == "uavcan.protocol.file.Read" {
                        n.on_read_response(t.transfer_id, &v);
                    }
                }
            })
        };
        FakeNode {
            stop,
            thread: Some(thread),
            log,
            params,
        }
    }
}
