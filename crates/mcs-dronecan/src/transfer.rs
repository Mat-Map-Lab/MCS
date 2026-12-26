//! DroneCAN transfers on CAN frames: the 29-bit CAN ID, splitting a payload into frames and
//! putting received frames back together.
//!
//! CAN ID (extended): priority (5 bits) | type id | service-not-message bit (bit 7) | source node.
//! - Message: data type id in bits 8-23. Anonymous (source 0): a 14-bit discriminator in bits 10-23
//!   and only the low 2 bits of the type id.
//! - Service: service type id in bits 16-23, request-not-response bit 15, destination node bits 8-14.
//!
//! Every frame ends with a tail byte: start of transfer (0x80), end of transfer (0x40), toggle
//! (0x20, alternating from 0 within a transfer) and the 5-bit transfer id. A payload longer than
//! one frame (7 bytes on CAN, 63 on CAN FD) starts with a CRC-16 of the data type's signature
//! followed by the payload ([`super::dsdl::Compound::crc_base`]).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::dsdl::crc16;

/// A CAN frame: the 29-bit id and up to 8 (CAN) or 64 (CAN FD) data bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanFrame {
    pub id: u32,
    pub data: Vec<u8>,
    pub fd: bool,
}

/// What a CAN id says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CanId {
    pub priority: u8,
    /// Message type id (all 16 bits; for an anonymous frame only the low 2) or service type id.
    pub type_id: u16,
    pub service: bool,
    pub request: bool,
    /// 0 for an anonymous message.
    pub source: u8,
    /// Services only.
    pub dest: u8,
    /// Anonymous messages only.
    pub discriminator: u16,
}

impl CanId {
    pub fn parse(id: u32) -> CanId {
        let id = id & 0x1FFF_FFFF;
        let priority = (id >> 24) as u8 & 0x1F;
        let source = (id & 0x7F) as u8;
        let service = id & 0x80 != 0;
        if service {
            CanId {
                priority,
                type_id: ((id >> 16) & 0xFF) as u16,
                service,
                request: id & 0x8000 != 0,
                source,
                dest: ((id >> 8) & 0x7F) as u8,
                discriminator: 0,
            }
        } else if source == 0 {
            CanId {
                priority,
                type_id: ((id >> 8) & 0x3) as u16,
                service,
                request: false,
                source,
                dest: 0,
                discriminator: ((id >> 10) & 0x3FFF) as u16,
            }
        } else {
            CanId {
                priority,
                type_id: ((id >> 8) & 0xFFFF) as u16,
                service,
                request: false,
                source,
                dest: 0,
                discriminator: 0,
            }
        }
    }

    pub fn message(priority: u8, type_id: u16, source: u8) -> CanId {
        CanId {
            priority,
            type_id,
            service: false,
            request: false,
            source,
            dest: 0,
            discriminator: 0,
        }
    }

    pub fn service(priority: u8, type_id: u8, request: bool, source: u8, dest: u8) -> CanId {
        CanId {
            priority,
            type_id: type_id as u16,
            service: true,
            request,
            source,
            dest,
            discriminator: 0,
        }
    }

    pub fn raw(&self) -> u32 {
        let mut id = ((self.priority as u32 & 0x1F) << 24) | (self.source as u32 & 0x7F);
        if self.service {
            id |= 0x80 | ((self.type_id as u32 & 0xFF) << 16) | ((self.request as u32) << 15) | ((self.dest as u32 & 0x7F) << 8);
        } else if self.source == 0 {
            id |= ((self.discriminator as u32 & 0x3FFF) << 10) | ((self.type_id as u32 & 0x3) << 8);
        } else {
            id |= (self.type_id as u32) << 8;
        }
        id
    }
}

/// CAN FD data lengths for DLC 9-15.
const FD_LENGTHS: [usize; 7] = [12, 16, 20, 24, 32, 48, 64];

pub fn dlc_to_len(dlc: u8) -> usize {
    match dlc {
        0..=8 => dlc as usize,
        9..=15 => FD_LENGTHS.get(dlc as usize - 9).copied().unwrap_or(64),
        _ => 64,
    }
}

pub fn len_to_dlc(len: usize) -> u8 {
    if len <= 8 {
        return len as u8;
    }
    FD_LENGTHS.iter().position(|&l| len <= l).map(|i| 9 + i as u8).unwrap_or(15)
}

/// The frames of one transfer (classic CAN: 8 bytes each).
pub fn split(id: u32, transfer_id: u8, payload: &[u8], crc_base: u16) -> Vec<CanFrame> {
    let per = 7;
    let tid = transfer_id & 0x1F;
    if payload.len() <= per {
        let mut data = payload.to_vec();
        data.push(0xC0 | tid);
        return vec![CanFrame { id, data, fd: false }];
    }
    let crc = crc16(crc_base, payload);
    let mut all = Vec::with_capacity(payload.len() + 2);
    all.extend_from_slice(&crc.to_le_bytes());
    all.extend_from_slice(payload);
    let chunks: Vec<&[u8]> = all.chunks(per).collect();
    let n = chunks.len();
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let mut data = c.to_vec();
            let tail = if i == 0 { 0x80 } else { 0 } | if i + 1 == n { 0x40 } else { 0 } | if i % 2 == 1 { 0x20 } else { 0 } | tid;
            data.push(tail);
            CanFrame { id, data, fd: false }
        })
        .collect()
}

/// A complete transfer, its CRC not yet checked (that needs the data type).
#[derive(Debug, Clone)]
pub struct Received {
    pub id: CanId,
    pub transfer_id: u8,
    /// Payload; for a multi-frame transfer, still led by the 2 CRC bytes.
    pub payload: Vec<u8>,
    pub multi: bool,
    pub fd: bool,
}

impl Received {
    /// The payload after checking a multi-frame transfer's CRC.
    pub fn checked_payload(&self, crc_base: u16) -> Result<&[u8], String> {
        if !self.multi {
            return Ok(&self.payload);
        }
        let Some((want, body)) = self.payload.split_first_chunk() else {
            return Err("transfer too short".into());
        };
        let want = u16::from_le_bytes(*want);
        let got = crc16(crc_base, body);
        if want != got {
            return Err(format!("transfer CRC mismatch ({want:04X} vs {got:04X})"));
        }
        Ok(body)
    }
}

struct Partial {
    data: Vec<u8>,
    toggle: bool,
    frames: usize,
    fd: bool,
    last: Instant,
}

/// Puts frames back together into transfers.
#[derive(Default)]
pub struct Reassembler {
    partial: HashMap<(u32, u8), Partial>,
}

/// A transfer whose frames stop coming is dropped after this.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(2);
/// Largest payload accepted (the largest DSDL type is well below).
const MAX_PAYLOAD: usize = 4096;

impl Reassembler {
    pub fn push(&mut self, f: &CanFrame) -> Option<Received> {
        self.push_at(f, Instant::now())
    }

    pub fn push_at(&mut self, f: &CanFrame, now: Instant) -> Option<Received> {
        let (&tail, body) = f.data.split_last()?;
        let id = f.id & 0x1FFF_FFFF;
        let tid = tail & 0x1F;
        let (start, end, toggle) = (tail & 0x80 != 0, tail & 0x40 != 0, tail & 0x20 != 0);
        // The id without its priority: a sender may not change priority mid-transfer, but the key
        // must not depend on it either way.
        let key = (id & 0x00FF_FFFF, tid);
        if start && end {
            self.partial.remove(&key);
            return Some(Received {
                id: CanId::parse(id),
                transfer_id: tid,
                payload: body.to_vec(),
                multi: false,
                fd: f.fd,
            });
        }
        if start {
            if toggle {
                return None;
            }
            self.partial.insert(
                key,
                Partial {
                    data: body.to_vec(),
                    toggle: false,
                    frames: 1,
                    fd: f.fd,
                    last: now,
                },
            );
            return None;
        }
        let p = self.partial.get_mut(&key)?;
        if toggle == p.toggle || now.duration_since(p.last) > TRANSFER_TIMEOUT {
            // Out of order, repeated or stale: the transfer is lost.
            self.partial.remove(&key);
            return None;
        }
        p.toggle = toggle;
        p.frames += 1;
        p.last = now;
        p.data.extend_from_slice(body);
        if p.data.len() > MAX_PAYLOAD {
            self.partial.remove(&key);
            return None;
        }
        if end {
            let p = self.partial.remove(&key)?;
            return Some(Received {
                id: CanId::parse(id),
                transfer_id: tid,
                payload: p.data,
                multi: true,
                fd: p.fd,
            });
        }
        None
    }

    /// Forget transfers that stopped coming.
    pub fn prune(&mut self, now: Instant) {
        self.partial.retain(|_, p| now.duration_since(p.last) <= TRANSFER_TIMEOUT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mission Planner's capture of an ExecuteOpcode request from node 126 to node 121
    /// (priority 30, service 10): CAN id 1E0AF9FE.
    #[test]
    fn service_id_layout() {
        let id = CanId::service(30, 10, true, 126, 121);
        assert_eq!(id.raw(), 0x1E0A_F9FE);
        assert_eq!(CanId::parse(0x1E0A_F9FE), id);
        let resp = CanId::parse(0x1E0A_7EF9);
        assert!(resp.service && !resp.request);
        assert_eq!((resp.source, resp.dest), (121, 126));
    }

    #[test]
    fn message_and_anonymous_ids() {
        let id = CanId::message(16, 341, 10);
        assert_eq!(CanId::parse(id.raw()), id);
        assert_eq!(id.raw(), (16 << 24) | (341 << 8) | 10);
        let anon = CanId::parse((30 << 24) | (0x1234 << 10) | (1 << 8));
        assert_eq!((anon.source, anon.type_id, anon.discriminator), (0, 1, 0x1234));
    }

    #[test]
    fn split_and_reassemble() {
        let payload: Vec<u8> = (0..40).collect();
        let frames = split(0x1E0A_F9FE, 5, &payload, 0x1234);
        assert_eq!(frames.len(), (40usize + 2).div_ceil(7));
        assert_eq!(frames[0].data.last().unwrap() & 0xE0, 0x80);
        assert_eq!(frames[1].data.last().unwrap() & 0xE0, 0x20);
        assert_eq!(frames.last().unwrap().data.last().unwrap() & 0x40, 0x40);
        let mut r = Reassembler::default();
        let mut out = None;
        for f in &frames {
            out = r.push(f);
        }
        let t = out.unwrap();
        assert!(t.multi);
        assert_eq!(t.transfer_id, 5);
        assert_eq!(t.checked_payload(0x1234).unwrap(), &payload[..]);
        assert!(t.checked_payload(0x1235).is_err());
    }

    #[test]
    fn single_frame() {
        let frames = split(0x100, 31, &[1, 2, 3], 0);
        assert_eq!(
            frames,
            vec![CanFrame {
                id: 0x100,
                data: vec![1, 2, 3, 0xDF],
                fd: false
            }]
        );
        let t = Reassembler::default().push(&frames[0]).unwrap();
        assert!(!t.multi);
        assert_eq!(t.payload, vec![1, 2, 3]);
    }

    #[test]
    fn a_lost_frame_drops_the_transfer() {
        let payload: Vec<u8> = (0..30).collect();
        let frames = split(0x100, 1, &payload, 0);
        let mut r = Reassembler::default();
        r.push(&frames[0]);
        // frame 1 lost: frame 2 has the same toggle as frame 0.
        assert!(r.push(&frames[2]).is_none());
        for f in &frames[3..] {
            assert!(r.push(f).is_none());
        }
    }

    #[test]
    fn dlc() {
        for l in [0, 5, 8, 12, 16, 20, 24, 32, 48, 64] {
            assert_eq!(dlc_to_len(len_to_dlc(l)), l);
        }
        assert_eq!(len_to_dlc(13), 10);
    }
}
