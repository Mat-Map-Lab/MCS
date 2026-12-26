//! The ways MCS reaches a CAN bus, each a [`CanPort`]:
//! - **SLCAN**: a serial port speaking the Lawicel text protocol (`T<id 8 hex><len><data hex>\r`),
//!   a CAN adapter or an ArduPilot autopilot switched to SLCAN on its USB port.
//! - **MAVLink CAN** ([`MavCan`]): the autopilot forwards one of its CAN buses over the MAVLink link
//!   (MAV_CMD_CAN_FORWARD, renewed every second: ArduPilot stops after 5 s without it; frames as
//!   CAN_FRAME / CANFD_FRAME both ways). Bus numbers: 1-based in the command and in
//!   CAN_FILTER_MODIFY, 0-based in CAN_FRAME (ArduPilot AP_MAVLinkCAN).
//! - **Multicast** ([`Mcast`]): CAN frames in UDP packets to 239.65.82.<bus>:57732, as ArduPilot
//!   SITL and pydronecan's `mcast:` driver use: magic 0x2934, CRC-16 of the rest, flags (1 = CAN
//!   FD), the id (bit 31 = extended), then the data; little-endian.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mcs_vehicle::mavlink::MavHeader;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage};

use super::dsdl::crc16;
use super::transfer::{CanFrame, dlc_to_len, len_to_dlc};
use mcs_vehicle::hub::{Hub, Subscription};
use mcs_vehicle::serial::ReadWhenReady;

/// A CAN bus as MCS sees it: frames out, frames in.
pub trait CanPort: Send + Sync {
    fn send(&self, f: &CanFrame) -> Result<(), String>;
    /// The next frame, `Ok(None)` after `timeout`; `Err` once the port is gone.
    fn recv(&self, timeout: Duration) -> Result<Option<CanFrame>, String>;
    /// Stop: tell the other end, release the port.
    fn close(&self);
}

/// A shared port (the app keeps a handle to a [`MavCan`] for its filter).
impl<T: CanPort + ?Sized> CanPort for Arc<T> {
    fn send(&self, f: &CanFrame) -> Result<(), String> {
        (**self).send(f)
    }
    fn recv(&self, timeout: Duration) -> Result<Option<CanFrame>, String> {
        (**self).recv(timeout)
    }
    fn close(&self) {
        (**self).close()
    }
}

/// A frame as an SLCAN line (without the `\r`): also the line format of `.can` logs.
pub fn slcan_line(f: &CanFrame) -> String {
    let mut s = String::with_capacity(10 + 2 * f.data.len());
    s.push(if f.fd { 'D' } else { 'T' });
    s.push_str(&format!("{:08X}{:X}", f.id & 0x1FFF_FFFF, len_to_dlc(f.data.len())));
    for b in &f.data {
        s.push_str(&format!("{b:02X}"));
    }
    s
}

/// An SLCAN line to a frame (`T`/`t` CAN, `D`/`d`/`B`/`b` CAN FD; a trailing timestamp is
/// ignored). None for anything else (acknowledgements, status replies).
pub fn parse_slcan(line: &str) -> Option<CanFrame> {
    let line = line.trim_matches(|c: char| c == '\x07' || c.is_whitespace());
    let mut chars = line.chars();
    let kind = chars.next()?;
    let (id_len, fd) = match kind {
        'T' => (8, false),
        't' => (3, false),
        'D' | 'B' => (8, true),
        'd' | 'b' => (3, true),
        _ => return None,
    };
    // Damaged bytes come as characters of several bytes: a place in the middle of one is no frame.
    let rest = chars.as_str();
    let id = u32::from_str_radix(rest.get(..id_len)?, 16).ok()?;
    let dlc = u8::from_str_radix(rest.get(id_len..id_len + 1)?, 16).ok()?;
    let n = dlc_to_len(dlc);
    if !fd && n > 8 {
        return None;
    }
    let hex = rest.get(id_len + 1..id_len + 1 + 2 * n)?;
    let data = (0..n)
        .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    Some(CanFrame { id, data, fd })
}

/// How long a read of the SLCAN port waits for data.
const READ_TIMEOUT: Duration = Duration::from_millis(50);

/// An SLCAN serial port.
pub struct Slcan {
    port: Mutex<Box<dyn serialport::SerialPort>>,
    rx: Mutex<(ReadWhenReady<Box<dyn serialport::SerialPort>>, Vec<u8>)>,
    closed: AtomicBool,
}

impl Slcan {
    /// Open `port` and start the CAN channel at 1 Mbit/s (S8): close it first (an adapter may
    /// refuse to open an open channel), set the speed, open, clear the error flags.
    pub fn open(port: &str, baud: u32) -> Result<Slcan, String> {
        let mut p = serialport::new(port, baud).timeout(READ_TIMEOUT).open().map_err(|e| format!("{port}: {e}"))?;
        let _ = p.write_all(b"\r\r\r");
        std::thread::sleep(Duration::from_millis(50));
        let mut junk = [0u8; 4096];
        let until = Instant::now() + Duration::from_millis(200);
        while Instant::now() < until {
            match p.read(&mut junk) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        for cmd in [&b"C\r"[..], b"S8\r", b"O\r", b"F\r"] {
            p.write_all(cmd).map_err(|e| format!("{port}: {e}"))?;
            std::thread::sleep(Duration::from_millis(20));
        }
        let reader = ReadWhenReady::new(p.try_clone().map_err(|e| format!("{port}: {e}"))?, READ_TIMEOUT);
        Ok(Slcan {
            port: Mutex::new(p),
            rx: Mutex::new((reader, Vec::new())),
            closed: AtomicBool::new(false),
        })
    }
}

impl CanPort for Slcan {
    fn send(&self, f: &CanFrame) -> Result<(), String> {
        let mut line = slcan_line(f);
        line.push('\r');
        self.port
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_all(line.as_bytes())
            .map_err(|e| e.to_string())
    }

    fn recv(&self, timeout: Duration) -> Result<Option<CanFrame>, String> {
        let until = Instant::now() + timeout;
        let mut g = self.rx.lock().unwrap_or_else(PoisonError::into_inner);
        let (port, buf) = &mut *g;
        loop {
            // A complete line already buffered?
            while let Some(end) = buf.iter().position(|&b| b == b'\r' || b == 0x07) {
                let line: Vec<u8> = buf.drain(..=end).collect();
                if let Some(f) = parse_slcan(&String::from_utf8_lossy(&line)) {
                    return Ok(Some(f));
                }
            }
            if buf.len() > 4096 {
                buf.clear();
            }
            if self.closed.load(Ordering::Relaxed) {
                return Err("closed".into());
            }
            let mut chunk = [0u8; 512];
            match port.read(&mut chunk) {
                Ok(0) => {}
                Ok(n) => buf.extend(chunk.iter().take(n)),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e.to_string()),
            }
            if Instant::now() >= until {
                return Ok(None);
            }
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        let mut p = self.port.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = p.write_all(b"C\r");
        let _ = p.flush();
    }
}

/// Switch an ArduPilot autopilot's MAVLink port (the one MCS is connected on, SERIAL0 = USB) to
/// SLCAN on CAN bus `bus`, as Mission Planner does: CAN_SLCAN_CPORT = bus (needs a reboot when it
/// was 0), CAN_SLCAN_TIMOUT = 2 (back to MAVLink 2 s after SLCAN goes quiet), CAN_P<bus>_DRIVER = 1,
/// then CAN_SLCAN_SERNUM = 0, sent twice without waiting (the port changes protocol at once).
/// After this the MAVLink link is dead: close it and open the port as SLCAN.
pub fn autopilot_to_slcan(hub: &Hub, sysid: u8, bus: u8) -> Result<(), String> {
    use mcs_vehicle::params;
    let link = hub.link_id();
    let (cport, ptype) = params::read_one(hub, sysid, "CAN_SLCAN_CPORT")
        .map_err(|_| "This autopilot has no SLCAN (CAN_SLCAN_CPORT): use MAVLink CAN1 / CAN2 instead.".to_string())?;
    if cport as u8 != bus {
        params::set(hub, link, sysid, None, "CAN_SLCAN_CPORT", bus as f64, ptype)?;
    }
    if cport == 0.0 {
        return Err(format!(
            "CAN_SLCAN_CPORT was 0 and is now {bus}: reboot the autopilot, reconnect, then connect DroneCAN again."
        ));
    }
    if let Ok((_, t)) = params::read_one(hub, sysid, "CAN_SLCAN_TIMOUT") {
        params::set(hub, link, sysid, None, "CAN_SLCAN_TIMOUT", 2.0, t)?;
    }
    let driver = format!("CAN_P{bus}_DRIVER");
    if let Ok((v, t)) = params::read_one(hub, sysid, &driver)
        && v == 0.0
    {
        params::set(hub, link, sysid, None, &driver, 1.0, t)?;
    }
    let (_, t) = params::read_one(hub, sysid, "CAN_SLCAN_SERNUM")?;
    params::set_blind(hub, sysid, "CAN_SLCAN_SERNUM", 0.0, t)?;
    std::thread::sleep(Duration::from_millis(50));
    params::set_blind(hub, sysid, "CAN_SLCAN_SERNUM", 0.0, t)?;
    Ok(())
}

/// A CAN bus of the autopilot, forwarded over MAVLink.
pub struct MavCan {
    hub: Arc<Hub>,
    link: u64,
    sysid: u8,
    compid: u8,
    /// 1-based.
    bus: u8,
    sub: Mutex<Subscription>,
    stop: Arc<AtomicBool>,
    keepalive: Mutex<Option<JoinHandle<()>>>,
}

fn forward_command(bus: u8) -> [f32; 7] {
    [bus as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
}

impl MavCan {
    /// Ask the autopilot of `sysid` to forward CAN bus `bus` (1 or 2) and keep asking every second.
    pub fn start(hub: Arc<Hub>, sysid: u8, bus: u8) -> Result<MavCan, String> {
        let link = hub.link_id();
        let (compid, _) = hub.vehicle_target(sysid)?;
        let from = bus - 1;
        let sub = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
            h.system_id == u32::from(sysid)
                && match m {
                    MavMessage::CAN_FRAME(f) => f.bus == from,
                    MavMessage::CANFD_FRAME(f) => f.bus == from,
                    _ => false,
                }
        });
        // The first request waits for the answer, so "not supported" (no CAN on that bus, or old
        // firmware) is said instead of an empty node list. No answer at all: go on anyway.
        match hub.command_long_ack(sysid, MavCmd::MAV_CMD_CAN_FORWARD, forward_command(bus), Duration::from_millis(1500)) {
            Ok(_) => {}
            Err(e) if e == "no answer" => log::warn!("DroneCAN: no answer to CAN_FORWARD on bus {bus}; listening anyway"),
            Err(e) => {
                return Err(format!(
                    "The autopilot refused to forward CAN bus {bus} ({e}). Is CAN_P{bus}_DRIVER set and the bus enabled?"
                ));
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let keepalive = {
            let (hub, stop) = (hub.clone(), stop.clone());
            std::thread::Builder::new()
                .name("dronecan-forward".into())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..10 {
                            std::thread::sleep(Duration::from_millis(100));
                            if stop.load(Ordering::Relaxed) {
                                return;
                            }
                        }
                        if hub.link_id() != link {
                            return;
                        }
                        let _ = hub.command_long_to(sysid, Some(compid), MavCmd::MAV_CMD_CAN_FORWARD, forward_command(bus));
                    }
                })
                .map_err(|e| e.to_string())?
        };
        Ok(MavCan {
            hub,
            link,
            sysid,
            compid,
            bus,
            sub: Mutex::new(sub),
            stop,
            keepalive: Mutex::new(Some(keepalive)),
        })
    }

    /// Forward only these DroneCAN message / service type ids (None: everything).
    pub fn set_filter(&self, ids: Option<&[u16]>) -> Result<(), String> {
        let ids = ids.unwrap_or(&[]);
        // More than 16 ids: one REPLACE, then ADDs.
        let chunks: Vec<&[u16]> = if ids.is_empty() { vec![&[][..]] } else { ids.chunks(16).collect() };
        for (i, c) in chunks.iter().enumerate() {
            let mut arr = [0u16; 16];
            for (to, id) in arr.iter_mut().zip(c.iter()) {
                *to = *id;
            }
            let msg = MavMessage::CAN_FILTER_MODIFY(apm::CAN_FILTER_MODIFY_DATA {
                ids: arr,
                target_system: self.sysid,
                target_component: self.compid,
                bus: self.bus,
                operation: if i == 0 {
                    apm::CanFilterOp::CAN_FILTER_REPLACE
                } else {
                    apm::CanFilterOp::CAN_FILTER_ADD
                },
                num_ids: c.len() as u8,
            });
            self.hub.send_on(self.link, &msg)?;
        }
        Ok(())
    }
}

impl CanPort for MavCan {
    fn send(&self, f: &CanFrame) -> Result<(), String> {
        let id = (f.id & 0x1FFF_FFFF) | 0x8000_0000;
        if f.data.len() > 64 {
            return Err(format!("a CAN frame holds 64 bytes, not {}", f.data.len()));
        }
        let msg = if f.data.len() > 8 {
            let mut data = [0u8; 64];
            for (to, from) in data.iter_mut().zip(&f.data) {
                *to = *from;
            }
            MavMessage::CANFD_FRAME(apm::CANFD_FRAME_DATA {
                id,
                target_system: self.sysid,
                target_component: self.compid,
                bus: self.bus - 1,
                len: f.data.len() as u8,
                data,
            })
        } else {
            let mut data = [0u8; 8];
            for (to, from) in data.iter_mut().zip(&f.data) {
                *to = *from;
            }
            MavMessage::CAN_FRAME(apm::CAN_FRAME_DATA {
                id,
                target_system: self.sysid,
                target_component: self.compid,
                bus: self.bus - 1,
                len: f.data.len() as u8,
                data,
            })
        };
        self.hub.send_on(self.link, &msg)
    }

    fn recv(&self, timeout: Duration) -> Result<Option<CanFrame>, String> {
        if self.hub.link_id() != self.link {
            return Err("the MAVLink connection closed".into());
        }
        let got = self.sub.lock().unwrap_or_else(PoisonError::into_inner).recv_timeout(timeout);
        Ok(match got {
            Some((_, MavMessage::CAN_FRAME(f))) => Some(CanFrame {
                id: f.id & 0x1FFF_FFFF,
                data: f.data.iter().copied().take(f.len as usize).collect(),
                fd: false,
            }),
            Some((_, MavMessage::CANFD_FRAME(f))) => Some(CanFrame {
                id: f.id & 0x1FFF_FFFF,
                data: f.data.iter().copied().take(f.len as usize).collect(),
                fd: true,
            }),
            _ => None,
        })
    }

    fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.keepalive.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = t.join();
        }
        if self.hub.link_id() == self.link {
            let _ = self.set_filter(None);
            let _ = self
                .hub
                .command_long_to(self.sysid, Some(self.compid), MavCmd::MAV_CMD_CAN_FORWARD, forward_command(0));
        }
    }
}

const MCAST_MAGIC: u16 = 0x2934;
#[cfg(not(target_arch = "wasm32"))]
const MCAST_PORT: u16 = 57732;
const MCAST_FLAG_CANFD: u16 = 1;

/// A multicast packet for a frame.
pub fn mcast_encode(f: &CanFrame) -> Vec<u8> {
    let mut body = Vec::with_capacity(6 + f.data.len());
    body.extend_from_slice(&(if f.fd { MCAST_FLAG_CANFD } else { 0 }).to_le_bytes());
    body.extend_from_slice(&((f.id & 0x1FFF_FFFF) | 0x8000_0000).to_le_bytes());
    body.extend_from_slice(&f.data);
    let mut p = Vec::with_capacity(4 + body.len());
    p.extend_from_slice(&MCAST_MAGIC.to_le_bytes());
    p.extend_from_slice(&crc16(0xFFFF, &body).to_le_bytes());
    p.extend_from_slice(&body);
    p
}

/// The frame in a multicast packet (None: not one, or damaged).
pub fn mcast_decode(p: &[u8]) -> Option<CanFrame> {
    let &[m0, m1, crc0, crc1, flags0, flags1, id0, id1, id2, id3] = p.first_chunk()?;
    if u16::from_le_bytes([m0, m1]) != MCAST_MAGIC {
        return None;
    }
    if u16::from_le_bytes([crc0, crc1]) != crc16(0xFFFF, p.get(4..)?) {
        return None;
    }
    let flags = u16::from_le_bytes([flags0, flags1]);
    let id = u32::from_le_bytes([id0, id1, id2, id3]);
    Some(CanFrame {
        id: id & 0x1FFF_FFFF,
        data: p.get(10..)?.to_vec(),
        fd: flags & MCAST_FLAG_CANFD != 0,
    })
}

/// CAN frames over UDP multicast (ArduPilot SITL's CAN).
pub struct Mcast {
    sock: UdpSocket,
    group: SocketAddrV4,
}

impl Mcast {
    #[cfg(target_arch = "wasm32")]
    pub fn open(_: u8, _: Ipv4Addr) -> Result<Mcast, String> {
        Err("a browser has no UDP".into())
    }

    /// Join 239.65.82.`bus` on the network interface with address `iface` (0.0.0.0: the default).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(bus: u8, iface: Ipv4Addr) -> Result<Mcast, String> {
        use socket2::{Domain, Protocol, Socket, Type};
        let group = Ipv4Addr::new(239, 65, 82, bus);
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).map_err(|e| e.to_string())?;
        s.set_reuse_address(true).map_err(|e| e.to_string())?;
        s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MCAST_PORT).into())
            .map_err(|e| format!("UDP port {MCAST_PORT}: {e}"))?;
        s.join_multicast_v4(&group, &iface).map_err(|e| format!("joining {group}: {e}"))?;
        s.set_multicast_if_v4(&iface).map_err(|e| e.to_string())?;
        s.set_multicast_loop_v4(true).map_err(|e| e.to_string())?;
        let sock: UdpSocket = s.into();
        Ok(Mcast {
            sock,
            group: SocketAddrV4::new(group, MCAST_PORT),
        })
    }
}

impl CanPort for Mcast {
    fn send(&self, f: &CanFrame) -> Result<(), String> {
        self.sock.send_to(&mcast_encode(f), self.group).map(|_| ()).map_err(|e| e.to_string())
    }

    fn recv(&self, timeout: Duration) -> Result<Option<CanFrame>, String> {
        self.sock
            .set_read_timeout(Some(timeout.max(Duration::from_millis(1))))
            .map_err(|e| e.to_string())?;
        let mut buf = [0u8; 128];
        match self.sock.recv_from(&mut buf) {
            Ok((n, _)) => Ok(buf.get(..n).and_then(mcast_decode)),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn close(&self) {}
}

/// Two ends of an in-memory bus (tests, the fake node).
pub struct Loopback {
    tx: Mutex<mpsc::Sender<CanFrame>>,
    rx: Mutex<mpsc::Receiver<CanFrame>>,
}

pub fn loopback_pair() -> (Loopback, Loopback) {
    let (a_tx, a_rx) = mpsc::channel();
    let (b_tx, b_rx) = mpsc::channel();
    (
        Loopback {
            tx: Mutex::new(a_tx),
            rx: Mutex::new(b_rx),
        },
        Loopback {
            tx: Mutex::new(b_tx),
            rx: Mutex::new(a_rx),
        },
    )
}

impl CanPort for Loopback {
    fn send(&self, f: &CanFrame) -> Result<(), String> {
        self.tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(f.clone())
            .map_err(|_| "closed".to_string())
    }
    fn recv(&self, timeout: Duration) -> Result<Option<CanFrame>, String> {
        match self.rx.lock().unwrap_or_else(PoisonError::into_inner).recv_timeout(timeout) {
            Ok(f) => Ok(Some(f)),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("closed".into()),
        }
    }
    fn close(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slcan_lines() {
        let f = CanFrame {
            id: 0x1E0A_F9FE,
            data: vec![0, 0, 0, 0, 0, 0, 0, 0xC1],
            fd: false,
        };
        assert_eq!(slcan_line(&f), "T1E0AF9FE800000000000000C1");
        assert_eq!(parse_slcan("T1E0AF9FE800000000000000C1\r"), Some(f.clone()));
        // A timestamp after the data is ignored; a bell before it too.
        assert_eq!(parse_slcan("\x07T1E0AF9FE800000000000000C11234"), Some(f));
        assert_eq!(
            parse_slcan("t1232AABB"),
            Some(CanFrame {
                id: 0x123,
                data: vec![0xAA, 0xBB],
                fd: false
            })
        );
        assert_eq!(parse_slcan("z"), None);
        // Bytes damaged on the way, as they come out of the text conversion.
        assert_eq!(parse_slcan(&String::from_utf8_lossy(b"t1\xff\xff2AABB")), None);
        assert_eq!(parse_slcan(&String::from_utf8_lossy(b"t1232A\xffBB0")), None);
        assert_eq!(parse_slcan("T1E0AF9FE8000000"), None);
        let fd = CanFrame {
            id: 5,
            data: (0..12).collect(),
            fd: true,
        };
        assert_eq!(parse_slcan(&slcan_line(&fd)), Some(fd));
    }

    #[test]
    fn mcast_packets() {
        let f = CanFrame {
            id: 0x1001_550A,
            data: vec![1, 2, 3, 0xC0],
            fd: false,
        };
        let p = mcast_encode(&f);
        assert_eq!(&p[..2], &[0x34, 0x29]);
        assert_eq!(u32::from_le_bytes([p[6], p[7], p[8], p[9]]), 0x9001_550A);
        assert_eq!(mcast_decode(&p), Some(f));
        let mut bad = p.clone();
        bad[11] ^= 1;
        assert_eq!(mcast_decode(&bad), None);
    }
}
