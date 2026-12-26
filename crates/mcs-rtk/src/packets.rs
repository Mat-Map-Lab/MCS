//! The bytes a correction source sends, split into packets: RTCM 3 frames (what goes to the
//! vehicle) and UBX frames (a u-blox base's answers: survey-in progress, ACK / NAK). Anything else
//! (NMEA sentences, noise, a caster's text) is skipped.
//!
//! RTCM 3 frame (u-blox F9 HPG 1.32 Interface Description, UBX-22008968, section 4.4): preamble
//! 0xd3; 6 reserved bits (zero) and a 10-bit payload length; the payload, whose first 12 bits are
//! the message number; a 3-byte CRC. The CRC is CRC-24Q: polynomial 0x864cfb, init 0, not
//! reflected, no final XOR (the reveng CRC catalogue's CRC-24/LTE-A parameters, check 0xcde703),
//! over the header and payload, sent high byte first.
//!
//! UBX frame (same document, sections 3.2 and 3.4): 0xb5 0x62, class, id, a little-endian 16-bit
//! payload length, the payload, CK_A CK_B (8-bit Fletcher over class to the end of the payload).

/// The largest RTCM 3 payload its 10-bit length can give.
pub const RTCM_MAX_PAYLOAD: usize = 1023;
/// UBX messages a base sends are small; a longer "length" is noise that happened to start 0xb5 0x62.
const UBX_MAX_PAYLOAD: usize = 4096;

/// CRC-24Q of `data` (see the module docs).
pub fn crc24q(data: &[u8]) -> u32 {
    let mut crc: u32 = 0;
    for &b in data {
        crc ^= (b as u32) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x0100_0000 != 0 {
                crc ^= 0x0086_4cfb;
            }
        }
    }
    crc & 0x00ff_ffff
}

/// The UBX checksum (CK_A, CK_B) over `data` (class, id, length and payload).
pub fn ubx_checksum(data: &[u8]) -> (u8, u8) {
    let (mut a, mut b) = (0u8, 0u8);
    for &x in data {
        a = a.wrapping_add(x);
        b = b.wrapping_add(a);
    }
    (a, b)
}

/// The message number of an RTCM 3 frame (header included).
pub fn message_number(frame: &[u8]) -> Option<u16> {
    let &[_, _, _, high, low, _] = frame.first_chunk()?;
    Some((u16::from(high) << 4) | (u16::from(low) >> 4))
}

/// One RTCM 3 frame around `payload` (tests and fakes: a base station's output).
pub fn rtcm_frame(payload: &[u8]) -> Vec<u8> {
    assert!(payload.len() <= RTCM_MAX_PAYLOAD);
    let mut f = vec![0xd3, (payload.len() >> 8) as u8 & 0x03, payload.len() as u8];
    f.extend_from_slice(payload);
    let crc = crc24q(&f);
    f.extend_from_slice(&[(crc >> 16) as u8, (crc >> 8) as u8, crc as u8]);
    f
}

/// One UBX frame.
pub fn ubx_frame(class: u8, id: u8, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![class, id, payload.len() as u8, (payload.len() >> 8) as u8];
    body.extend_from_slice(payload);
    let (a, b) = ubx_checksum(&body);
    let mut f = vec![0xb5, 0x62];
    f.append(&mut body);
    f.extend_from_slice(&[a, b]);
    f
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    /// A whole RTCM 3 frame, header and CRC included: what the vehicle's GPS takes.
    Rtcm(Vec<u8>),
    Ubx {
        class: u8,
        id: u8,
        payload: Vec<u8>,
    },
}

/// Splits a byte stream into packets; bytes may arrive in any pieces.
#[derive(Default)]
pub struct Splitter {
    buf: Vec<u8>,
    /// Frames that looked like RTCM but failed their CRC.
    pub bad_rtcm: u64,
}

impl Splitter {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Packet> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            // The next byte that can start a packet.
            let rest = self.buf.get(at..).unwrap_or_default();
            let Some(i) = rest.iter().position(|&b| b == 0xd3 || b == 0xb5) else {
                at = self.buf.len();
                break;
            };
            at += i;
            match packet(rest.get(i..).unwrap_or_default(), &mut self.bad_rtcm) {
                Found::Packet(p, len) => {
                    out.push(p);
                    at += len;
                }
                Found::NotOne => at += 1,
                Found::NeedMore => break,
            }
        }
        self.buf.drain(..at);
        out
    }
}

fn packet(rest: &[u8], bad_rtcm: &mut u64) -> Found {
    match *rest {
        [] | [0xd3] | [0xd3, _] => Found::NeedMore,
        [0xd3, a, b, ..] => {
            if a & 0xfc != 0 {
                return Found::NotOne;
            }
            let len = ((usize::from(a) & 0x03) << 8) | usize::from(b);
            let total = 3 + len + 3;
            let Some(frame) = rest.get(..total) else { return Found::NeedMore };
            let Some((body, &[c0, c1, c2])) = frame.split_last_chunk() else {
                return Found::NeedMore;
            };
            if crc24q(body) != u32::from_be_bytes([0, c0, c1, c2]) {
                *bad_rtcm += 1;
                return Found::NotOne;
            }
            Found::Packet(Packet::Rtcm(frame.to_vec()), total)
        }
        [_, second, ..] if second != 0x62 => Found::NotOne,
        [_, _, class, id, len0, len1, ..] => {
            let len = usize::from(u16::from_le_bytes([len0, len1]));
            if len > UBX_MAX_PAYLOAD {
                return Found::NotOne;
            }
            let total = 6 + len + 2;
            let Some((body, &[a, b])) = rest.get(2..total).and_then(|f| f.split_last_chunk()) else {
                return Found::NeedMore;
            };
            let Some(payload) = body.get(4..).filter(|_| ubx_checksum(body) == (a, b)) else {
                return Found::NotOne;
            };
            let payload = payload.to_vec();
            Found::Packet(Packet::Ubx { class, id, payload }, total)
        }
        _ => Found::NeedMore,
    }
}

enum Found {
    Packet(Packet, usize),
    NotOne,
    NeedMore,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc24q_matches_the_catalogue_check() {
        assert_eq!(crc24q(b"123456789"), 0xcde703);
        assert_eq!(crc24q(&[]), 0);
    }

    /// A 1005-numbered payload (the bits after the number are only filler here).
    fn payload(number: u16, len: usize) -> Vec<u8> {
        let mut p = vec![0u8; len];
        p[0] = (number >> 4) as u8;
        p[1] = ((number & 0x0f) << 4) as u8;
        p
    }

    #[test]
    fn finds_frames_among_other_bytes_in_any_pieces() {
        let a = rtcm_frame(&payload(1005, 19));
        let b = rtcm_frame(&payload(1077, 300));
        let u = ubx_frame(0x05, 0x01, &[0x06, 0x71]);
        let mut stream = b"$GNGGA,junk*00\r\n".to_vec();
        stream.extend_from_slice(&a);
        stream.extend_from_slice(&[0xd3, 0xff, 0x00]); // reserved bits set: not a frame
        stream.extend_from_slice(&u);
        stream.extend_from_slice(&b);
        for piece in [1, 7, 64, stream.len()] {
            let mut s = Splitter::default();
            let mut got = Vec::new();
            for chunk in stream.chunks(piece) {
                got.extend(s.push(chunk));
            }
            assert_eq!(
                got,
                vec![
                    Packet::Rtcm(a.clone()),
                    Packet::Ubx {
                        class: 0x05,
                        id: 0x01,
                        payload: vec![0x06, 0x71]
                    },
                    Packet::Rtcm(b.clone())
                ],
                "pieces of {piece}"
            );
            assert_eq!(message_number(&a), Some(1005));
            assert_eq!(message_number(&b), Some(1077));
        }
    }

    #[test]
    fn a_frame_with_a_bad_crc_is_skipped_and_counted() {
        let mut bad = rtcm_frame(&payload(1074, 40));
        let n = bad.len();
        bad[n - 1] ^= 0x01;
        let good = rtcm_frame(&payload(1084, 40));
        let mut s = Splitter::default();
        let mut stream = bad.clone();
        stream.extend_from_slice(&good);
        assert_eq!(s.push(&stream), vec![Packet::Rtcm(good)]);
        assert_eq!(s.bad_rtcm, 1);
    }

    #[test]
    fn ubx_checksum_is_fletcher_over_class_to_payload() {
        // UBX-ACK-ACK for UBX-CFG-TMODE3: a = sum, b = sum of running sums (UBX-22008968 3.4).
        let f = ubx_frame(0x05, 0x01, &[0x06, 0x71]);
        let data = [0x05u8, 0x01, 0x02, 0x00, 0x06, 0x71];
        let a = data.iter().fold(0u8, |a, &x| a.wrapping_add(x));
        let mut run = 0u8;
        let b = data.iter().fold(0u8, |b, &x| {
            run = run.wrapping_add(x);
            b.wrapping_add(run)
        });
        assert_eq!(&f[f.len() - 2..], &[a, b]);
    }
}
