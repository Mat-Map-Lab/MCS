//! GPS passthroughs: a TCP port on this PC (127.0.0.1) bridged to a CAN GPS, so a GPS tool
//! (u-center) can talk to it, as Mission Planner's node menu offers.
//! - **RTCM** (Here3): bytes from the TCP client go on the bus as uavcan.equipment.gnss.RTCMStream
//!   (protocol 3); RTCMStream and ardupilot.gnss.MovingBaselineData from the bus go to the client.
//! - **GPS tunnel** (Here3+, Here4): uavcan.tunnel.Targetted to the chosen node (GPS protocol,
//!   serial id -1 = its GPS port, port locked to the tunnel), sent at least every 0.5 s to keep the
//!   lock; the GPS's answers come back as Targetted addressed to MCS's node. Before bridging, the
//!   GPS port is set to the chosen baud rate with a u-blox CFG-PRT sent at each common rate.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::codec::Value;
use super::session::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanPassthroughKind {
    /// Here3: RTCMStream both ways.
    Rtcm,
    /// Here3+ / Here4: uavcan.tunnel.Targetted to one node.
    GpsTunnel,
}

/// A running passthrough.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanPassthroughState {
    pub kind: CanPassthroughKind,
    pub node: Option<u8>,
    pub port: u16,
    /// A TCP client is connected.
    pub client: bool,
    pub to_bus: u64,
    pub from_bus: u64,
    pub error: Option<String>,
}

pub struct Passthrough {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<CanPassthroughState>>,
    to_bus: Arc<AtomicU64>,
    from_bus: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

/// u-blox UBX frame: sync, class, id, length, payload, Fletcher checksum.
pub fn ubx(class: u8, id: u8, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![class, id];
    body.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    body.extend_from_slice(payload);
    let (mut a, mut b) = (0u8, 0u8);
    for &x in &body {
        a = a.wrapping_add(x);
        b = b.wrapping_add(a);
    }
    let mut out = vec![0xB5, 0x62];
    out.extend_from_slice(&body);
    out.extend_from_slice(&[a, b]);
    out
}

/// UBX CFG-PRT for UART1: 8N1 at `baud`, UBX + NMEA + RTCM3 in and out.
pub fn cfg_prt(baud: u32) -> Vec<u8> {
    let mut p = vec![0x01, 0x00, 0x00, 0x00, 0xD0, 0x08, 0x00, 0x00];
    p.extend_from_slice(&baud.to_le_bytes());
    p.extend_from_slice(&[0x23, 0x00, 0x23, 0x00, 0x00, 0x00, 0x00, 0x00]);
    ubx(0x06, 0x00, &p)
}

fn targetted(node: u8, baud: u32, data: &[u8]) -> Value {
    Value::record([
        ("protocol", Value::record([("protocol", Value::UInt(2))])),
        ("target_node", Value::UInt(node as u64)),
        ("serial_id", Value::Int(-1)),
        ("options", Value::UInt(1)),
        ("baudrate", Value::UInt(baud as u64)),
        ("buffer", Value::bytes(data)),
    ])
}

impl Passthrough {
    /// Listen on 127.0.0.1:`port` and bridge the client to the bus.
    pub fn start(session: Arc<Session>, kind: CanPassthroughKind, node: Option<u8>, port: u16, baud: u32) -> Result<Passthrough, String> {
        if kind == CanPassthroughKind::GpsTunnel && node.is_none() {
            return Err("pick the GPS node".into());
        }
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("TCP port {port}: {e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(CanPassthroughState {
            kind,
            node,
            port,
            client: false,
            to_bus: 0,
            from_bus: 0,
            error: None,
        }));
        let (to_bus, from_bus) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let thread = {
            let (stop, state, to_bus, from_bus) = (stop.clone(), state.clone(), to_bus.clone(), from_bus.clone());
            std::thread::Builder::new()
                .name("dronecan-passthrough".into())
                .spawn(move || {
                    if kind == CanPassthroughKind::GpsTunnel
                        && let Some(n) = node
                    {
                        for b in [9600u32, 38400, 57600, 115200, 230400, 460800] {
                            let mut msg = vec![0x55, 0x55];
                            msg.extend(cfg_prt(baud));
                            let _ = session.broadcast("uavcan.tunnel.Targetted", &targetted(n, b, &msg));
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                    while !stop.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((client, _)) => {
                                state.lock().unwrap_or_else(PoisonError::into_inner).client = true;
                                if let Err(e) = bridge(&session, kind, node, baud, client, &stop, &to_bus, &from_bus) {
                                    log::info!("DroneCAN passthrough client: {e}");
                                }
                                state.lock().unwrap_or_else(PoisonError::into_inner).client = false;
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                            Err(e) => {
                                state.lock().unwrap_or_else(PoisonError::into_inner).error = Some(e.to_string());
                                return;
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?
        };
        Ok(Passthrough {
            stop,
            state,
            to_bus,
            from_bus,
            thread: Some(thread),
        })
    }

    pub fn state(&self) -> CanPassthroughState {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner).clone();
        s.to_bus = self.to_bus.load(Ordering::Relaxed);
        s.from_bus = self.from_bus.load(Ordering::Relaxed);
        s
    }
}

impl Drop for Passthrough {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn bridge(
    session: &Session,
    kind: CanPassthroughKind,
    node: Option<u8>,
    baud: u32,
    mut client: TcpStream,
    stop: &AtomicBool,
    to_bus: &AtomicU64,
    from_bus: &AtomicU64,
) -> Result<(), String> {
    client.set_nodelay(true).ok();
    client.set_read_timeout(Some(Duration::from_millis(10))).map_err(|e| e.to_string())?;
    let tap = session.tap();
    let local = session.local_node();
    let mut last_send = Instant::now();
    let chunk = if kind == CanPassthroughKind::Rtcm { 128 } else { 120 };
    let mut buf = vec![0u8; chunk];
    while !stop.load(Ordering::Relaxed) && session.is_running() {
        // Bus → client.
        while let Ok((src, name, v)) = tap.rx.try_recv() {
            let data = match (kind, name.as_str()) {
                (CanPassthroughKind::Rtcm, "uavcan.equipment.gnss.RTCMStream" | "ardupilot.gnss.MovingBaselineData") => v.get("data").and_then(Value::as_bytes),
                (CanPassthroughKind::GpsTunnel, "uavcan.tunnel.Targetted")
                    if Some(src) == node && v.get("target_node").and_then(Value::as_u64) == Some(local as u64) =>
                {
                    v.get("buffer").and_then(Value::as_bytes)
                }
                _ => None,
            };
            if let Some(d) = data.filter(|d| !d.is_empty()) {
                client.write_all(&d).map_err(|e| e.to_string())?;
                from_bus.fetch_add(d.len() as u64, Ordering::Relaxed);
            }
        }
        // Client → bus.
        match client.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                let data = buf.get(..n).unwrap_or_default();
                match kind {
                    CanPassthroughKind::Rtcm => session.broadcast(
                        "uavcan.equipment.gnss.RTCMStream",
                        &Value::record([("protocol_id", Value::UInt(3)), ("data", Value::bytes(data))]),
                    )?,
                    CanPassthroughKind::GpsTunnel => session.broadcast("uavcan.tunnel.Targetted", &targetted(node.ok_or("pick the GPS node")?, baud, data))?,
                }
                to_bus.fetch_add(n as u64, Ordering::Relaxed);
                last_send = Instant::now();
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
        if kind == CanPassthroughKind::GpsTunnel && last_send.elapsed() >= Duration::from_millis(500) {
            session.broadcast("uavcan.tunnel.Targetted", &targetted(node.ok_or("pick the GPS node")?, baud, &[]))?;
            last_send = Instant::now();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ubx_checksum() {
        // UBX-MON-VER poll: B5 62 0A 04 00 00 0E 34 (u-blox protocol specification).
        assert_eq!(ubx(0x0A, 0x04, &[]), vec![0xB5, 0x62, 0x0A, 0x04, 0x00, 0x00, 0x0E, 0x34]);
        let p = cfg_prt(115200);
        assert_eq!(p.len(), 6 + 20 + 2);
        assert_eq!(&p[14..18], &115200u32.to_le_bytes());
    }
}
