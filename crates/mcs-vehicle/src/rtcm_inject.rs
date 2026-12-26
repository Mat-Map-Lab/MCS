//! RTK corrections to the vehicle: an RTCM 3 frame as GPS_RTCM_DATA messages (mavlink.io,
//! common.xml, GPS_RTCM_DATA, id 233): `data` holds 180 bytes; a longer frame is fragmented.
//! Flags: "LSB: 1 means message is fragmented, next 2 bits are the fragment ID, the remaining 5 bits
//! are used for the sequence ID." The autopilot flushes a frame to its GPS "when either all 4
//! fragments are present, or all the fragments before the first fragment with a non full payload
//! is received", so a fragmented frame whose length is a multiple of 180 ends with an empty
//! fragment. The frames come from `mcs-rtk`.

use std::sync::atomic::{AtomicU8, Ordering};

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};

/// The next frame's sequence id: it changes from frame to frame so the autopilot never joins the
/// fragments of two (one GPS feed per MCS, so one counter).
static SEQ: AtomicU8 = AtomicU8::new(0);

pub fn next_seq() -> u8 {
    SEQ.fetch_add(1, Ordering::Relaxed) & 0x1f
}

/// Bytes in one GPS_RTCM_DATA.
pub const FRAGMENT: usize = 180;
/// Fragments one frame may use (the 2-bit fragment id).
pub const MAX_FRAGMENTS: usize = 4;

/// The GPS_RTCM_DATA messages for `frame`, with sequence id `seq` (5 bits). `None`: too long to
/// send (over 4 × 180 bytes).
pub fn messages(frame: &[u8], seq: u8) -> Option<Vec<MavMessage>> {
    let seq = (seq & 0x1f) << 3;
    let msg = |flags: u8, part: &[u8]| {
        let mut data = [0u8; FRAGMENT];
        for (to, from) in data.iter_mut().zip(part) {
            *to = *from;
        }
        MavMessage::GPS_RTCM_DATA(apm::GPS_RTCM_DATA_DATA {
            flags,
            len: part.len() as u8,
            data,
        })
    };
    if frame.len() <= FRAGMENT {
        return Some(vec![msg(seq, frame)]);
    }
    if frame.len() > FRAGMENT * MAX_FRAGMENTS {
        return None;
    }
    let mut parts: Vec<&[u8]> = frame.chunks(FRAGMENT).collect();
    // Every fragment full and fewer than 4: an empty one tells the autopilot the frame ended.
    if frame.len().is_multiple_of(FRAGMENT) && parts.len() < MAX_FRAGMENTS {
        parts.push(&[]);
    }
    Some(parts.iter().enumerate().map(|(i, part)| msg(1 | (i as u8) << 1 | seq, part)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(frame_len: usize, seq: u8) -> Vec<(u8, u8)> {
        let frame: Vec<u8> = (0..frame_len).map(|i| i as u8).collect();
        messages(&frame, seq)
            .unwrap()
            .into_iter()
            .map(|m| match m {
                MavMessage::GPS_RTCM_DATA(d) => (d.flags, d.len),
                _ => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn short_frame_is_one_unfragmented_message() {
        assert_eq!(parts(100, 3), vec![(3 << 3, 100)]);
        assert_eq!(parts(180, 0), vec![(0, 180)]);
    }

    #[test]
    fn long_frame_is_fragmented_in_order() {
        // 400 bytes: 180, 180, 40; fragmented bit, fragment ids 0-2, sequence 5.
        assert_eq!(parts(400, 5), vec![(1 | 5 << 3, 180), (1 | 1 << 1 | 5 << 3, 180), (1 | 2 << 1 | 5 << 3, 40)]);
        // The sequence id is 5 bits.
        assert_eq!(parts(200, 33)[0].0 >> 3, 1);
    }

    #[test]
    fn exact_multiple_ends_with_an_empty_fragment_unless_all_four() {
        assert_eq!(parts(360, 0), vec![(1, 180), (1 | 1 << 1, 180), (1 | 2 << 1, 0)]);
        assert_eq!(parts(720, 0).len(), 4);
        assert_eq!(parts(720, 0)[3], (1 | 3 << 1, 180));
        assert!(messages(&[0u8; 721], 0).is_none());
    }

    #[test]
    fn data_is_carried_in_order() {
        let frame: Vec<u8> = (0..500).map(|i| (i % 251) as u8).collect();
        let mut back = Vec::new();
        for m in messages(&frame, 0).unwrap() {
            if let MavMessage::GPS_RTCM_DATA(d) = m {
                back.extend_from_slice(&d.data[..d.len as usize]);
            }
        }
        assert_eq!(back, frame);
    }
}
