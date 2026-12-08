//! MAVLink FTP (https://mavlink.io/en/services/ftp.html): just enough to read one file from the
//! vehicle, which is how MCS gets ArduPilot's packed parameter list (`@PARAM/param.pck`).
//!
//! Every request carries a sequence number; the reply echoes the opcode in `req_opcode` and uses
//! `seq + 1`. Requests are retried on timeout (lossy radio links), re-sending the same sequence
//! number so a late reply to an earlier attempt still matches.

use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};

use crate::hub::{Hub, Subscription};

const STEP_TIMEOUT: Duration = Duration::from_millis(1000);
const RETRIES: usize = 5;
/// Largest data block in one FTP payload.
const MAX_DATA: usize = 239;

// Opcodes.
const TERMINATE_SESSION: u8 = 1;
const RESET_SESSIONS: u8 = 2;
pub(crate) const OPEN_FILE_RO: u8 = 4;
pub(crate) const READ_FILE: u8 = 5;
pub(crate) const ACK: u8 = 128;
const NAK: u8 = 129;
// NAK error codes (first data byte).
const ERR_EOF: u8 = 6;

/// One FTP payload (the 251-byte `payload` of FILE_TRANSFER_PROTOCOL).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Packet {
    pub seq: u16,
    pub session: u8,
    pub opcode: u8,
    pub req_opcode: u8,
    /// Data size; for ReadFile requests, the number of bytes wanted (no data is sent).
    pub size: u8,
    pub offset: u32,
    pub data: Vec<u8>,
}

impl Packet {
    pub(crate) fn encode(&self) -> [u8; 251] {
        let mut p = [0u8; 251];
        p[0..2].copy_from_slice(&self.seq.to_le_bytes());
        p[2] = self.session;
        p[3] = self.opcode;
        let n = self.data.len().min(MAX_DATA);
        p[4] = if n > 0 { n as u8 } else { self.size };
        p[5] = self.req_opcode;
        p[8..12].copy_from_slice(&self.offset.to_le_bytes());
        p[12..12 + n].copy_from_slice(&self.data[..n]);
        p
    }

    pub(crate) fn decode(p: &[u8; 251]) -> Packet {
        let size = (p[4] as usize).min(MAX_DATA);
        Packet {
            seq: u16::from_le_bytes([p[0], p[1]]),
            session: p[2],
            opcode: p[3],
            req_opcode: p[5],
            size: size as u8,
            offset: u32::from_le_bytes([p[8], p[9], p[10], p[11]]),
            data: p[12..12 + size].to_vec(),
        }
    }
}

struct Client<'a> {
    hub: &'a Hub,
    sub: Subscription,
    sysid: u8,
    compid: u8,
    seq: u16,
}

impl Client<'_> {
    /// Send a request and wait for its ACK/NAK (retrying). Returns the reply packet.
    fn request(&mut self, opcode: u8, session: u8, offset: u32, size: u8, data: Vec<u8>) -> Result<Packet, String> {
        self.seq = self.seq.wrapping_add(1);
        let req = Packet { seq: self.seq, session, opcode, req_opcode: 0, size, offset, data };
        let msg = MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
            target_network: 0,
            target_system: self.sysid,
            target_component: self.compid,
            payload: req.encode(),
        });
        for _ in 0..RETRIES {
            self.hub.send(&msg)?;
            let deadline = Instant::now() + STEP_TIMEOUT;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let Some((_, MavMessage::FILE_TRANSFER_PROTOCOL(f))) = self.sub.recv_timeout(left) else { break };
                let reply = Packet::decode(&f.payload);
                if reply.req_opcode == opcode && reply.seq == self.seq.wrapping_add(1) && (reply.opcode == ACK || reply.opcode == NAK) {
                    return Ok(reply);
                }
            }
        }
        Err(format!("no FTP reply from vehicle (opcode {opcode})"))
    }
}

fn nak_text(p: &Packet) -> String {
    match p.data.first() {
        Some(1) => "failed".into(),
        Some(2) => format!("failed (errno {})", p.data.get(1).copied().unwrap_or(0)),
        Some(4) => "invalid session".into(),
        Some(5) => "no sessions available".into(),
        Some(7) => "unknown command (FTP not supported?)".into(),
        Some(10) => "file not found".into(),
        Some(c) => format!("error {c}"),
        None => "error".into(),
    }
}

/// Read a whole file from the vehicle. `progress(bytes_so_far, total_bytes_if_known)`.
pub fn read_file(hub: &Hub, sysid: u8, compid: u8, path: &str, progress: &dyn Fn(usize, usize)) -> Result<Vec<u8>, String> {
    let sub = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
        h.system_id == sysid as u32 && matches!(m, MavMessage::FILE_TRANSFER_PROTOCOL(_))
    });
    let mut c = Client { hub, sub, sysid, compid, seq: 0 };

    // A stale session from an aborted transfer would make the open fail.
    let _ = c.request(RESET_SESSIONS, 0, 0, 0, Vec::new());

    let open = c.request(OPEN_FILE_RO, 0, 0, 0, path.as_bytes().to_vec())?;
    if open.opcode == NAK {
        return Err(format!("FTP open {path}: {}", nak_text(&open)));
    }
    let session = open.session;
    let size = if open.data.len() >= 4 {
        u32::from_le_bytes([open.data[0], open.data[1], open.data[2], open.data[3]]) as usize
    } else {
        0
    };

    let mut out = Vec::with_capacity(size);
    let result = loop {
        let r = match c.request(READ_FILE, session, out.len() as u32, MAX_DATA as u8, Vec::new()) {
            Ok(r) => r,
            Err(e) => break Err(e),
        };
        if r.opcode == NAK {
            if r.data.first() == Some(&ERR_EOF) {
                break Ok(());
            }
            break Err(format!("FTP read {path}: {}", nak_text(&r)));
        }
        if r.offset as usize != out.len() {
            continue; // reply for another offset (late duplicate): ask again
        }
        if r.data.is_empty() {
            break Ok(());
        }
        out.extend_from_slice(&r.data);
        progress(out.len(), size);
        if size > 0 && out.len() >= size {
            break Ok(());
        }
    };
    let _ = c.request(TERMINATE_SESSION, session, 0, 0, Vec::new());
    result.map(|_| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_round_trips() {
        let p = Packet { seq: 513, session: 3, opcode: OPEN_FILE_RO, req_opcode: 0, size: 16, offset: 70_000, data: b"@PARAM/param.pck".to_vec() };
        assert_eq!(Packet { size: 239, data: Vec::new(), ..p.clone() }.encode()[4], 239, "read request asks for 239 bytes");
        let enc = p.encode();
        assert_eq!(enc[4] as usize, 16, "size byte");
        assert_eq!(Packet::decode(&enc), p);
    }
}
