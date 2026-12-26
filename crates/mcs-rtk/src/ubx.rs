//! Setting up a u-blox base station (M8P, F9P) and reading its survey-in. Everything here is from
//! the u-blox F9 HPG 1.32 Interface Description (UBX-22008968):
//!
//! - UBX-CFG-TMODE3 (0x06 0x71, section 3.10.21): survey-in, fixed position or off. Deprecated
//!   after protocol 23.01 in favor of CFG-VALSET but still documented for F9; it is the message
//!   M8 receivers take, so one message serves both generations.
//! - UBX-CFG-MSG (0x06 0x01, section 3.10.10.3), the 3-byte form: a message's rate on the port
//!   the command arrives on, so MCS needn't know which of the receiver's ports it is plugged into.
//!   RTCM 3 output ids are class 0xf5 (section 4.3).
//! - UBX-NAV-SVIN (0x01 0x3b, section 3.15.21): survey-in progress.
//! - UBX-NAV-PVT (0x01 0x07, section 3.15.13): each position fix, for the base's scatter plot.
//! - UBX-ACK-ACK / NAK (0x05 0x01 / 0x00, section 3.9).

use crate::packets::ubx_frame;

pub const CLASS_CFG: u8 = 0x06;
const CFG_MSG: u8 = 0x01;
pub const CFG_TMODE3: u8 = 0x71;
pub const CLASS_NAV: u8 = 0x01;
pub const NAV_SVIN: u8 = 0x3b;
pub const NAV_PVT: u8 = 0x07;
pub const CLASS_ACK: u8 = 0x05;
pub const ACK_ACK: u8 = 0x01;
pub const ACK_NAK: u8 = 0x00;
const CLASS_RTCM: u8 = 0xf5;

/// The RTCM 3 messages a u-blox base is set to send, with their rates (1 = every navigation
/// solution): base position, MSM4 for GPS, GLONASS, Galileo and BeiDou, GLONASS biases. MSM4,
/// not MSM7: a message must fit four 180-byte GPS_RTCM_DATA fragments to reach the vehicle, and
/// MSM7 with many satellites can be longer. A receiver that lacks one (an M8P has no Galileo
/// MSM) answers NAK for it and sends the rest.
pub const BASE_MESSAGES: &[(u16, u8, u8)] = &[
    (1005, 0x05, 5),
    (1074, 0x4a, 1),
    (1084, 0x54, 1),
    (1094, 0x5e, 1),
    (1124, 0x7c, 1),
    (1230, 0xe6, 5),
];

/// UBX-CFG-MSG for the port it arrives on: `class`/`id` every `rate` solutions (0 = off).
pub fn message_rate(class: u8, id: u8, rate: u8) -> Vec<u8> {
    ubx_frame(CLASS_CFG, CFG_MSG, &[class, id, rate])
}

/// Everything a base needs to send corrections, its survey-in progress and its fixes, in order.
pub fn base_output() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = BASE_MESSAGES.iter().map(|&(_, id, rate)| message_rate(CLASS_RTCM, id, rate)).collect();
    v.push(message_rate(CLASS_NAV, NAV_SVIN, 1));
    v.push(message_rate(CLASS_NAV, NAV_PVT, 1));
    v
}

/// UBX-CFG-TMODE3: start a survey-in that ends when it has run `min_duration_s` and its position
/// is within `accuracy_m` (svinMinDur s, svinAccLimit 0.1 mm).
pub fn survey_in(min_duration_s: u32, accuracy_m: f64) -> Vec<u8> {
    let mut p = tmode3(1);
    p[24..28].copy_from_slice(&min_duration_s.to_le_bytes());
    p[28..32].copy_from_slice(&tenths_of_mm(accuracy_m).to_le_bytes());
    ubx_frame(CLASS_CFG, CFG_TMODE3, &p)
}

/// UBX-CFG-TMODE3: a fixed base at ECEF `pos` (m), known to `accuracy_m`. ECEF, not latitude /
/// longitude: it is what a survey-in gives, so a saved survey goes back exactly.
pub fn fixed(pos: [f64; 3], accuracy_m: f64) -> Vec<u8> {
    let mut p = tmode3(2);
    // cm in ecefX (I4) plus 0.1 mm in ecefXHP (I1, -99..99): value = cm + HP / 100.
    let [(x, x_hp), (y, y_hp), (z, z_hp)] = pos.map(|v| {
        let tenths = (v * 10_000.0).round() as i64;
        (((tenths / 100) as i32).to_le_bytes(), (tenths % 100) as i8 as u8)
    });
    p[4..8].copy_from_slice(&x);
    p[8..12].copy_from_slice(&y);
    p[12..16].copy_from_slice(&z);
    p[16..19].copy_from_slice(&[x_hp, y_hp, z_hp]);
    p[20..24].copy_from_slice(&tenths_of_mm(accuracy_m).to_le_bytes());
    ubx_frame(CLASS_CFG, CFG_TMODE3, &p)
}

/// UBX-CFG-TMODE3: an ordinary receiver again (no survey-in, no fixed position).
pub fn disabled() -> Vec<u8> {
    ubx_frame(CLASS_CFG, CFG_TMODE3, &tmode3(0))
}

/// A 40-byte TMODE3 payload: version 0, the mode in flags bits 0-7, ECEF (lla bit 8 clear).
fn tmode3(mode: u8) -> [u8; 40] {
    let mut p = [0u8; 40];
    p[2] = mode;
    p
}

fn tenths_of_mm(m: f64) -> u32 {
    (m.max(0.0) * 10_000.0).round().min(u32::MAX as f64) as u32
}

/// UBX-NAV-SVIN, in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurveyIn {
    /// Time the survey-in has run (s).
    pub duration_s: u32,
    /// The mean position so far, ECEF (m).
    pub mean: [f64; 3],
    /// Its accuracy (m).
    pub accuracy_m: f64,
    pub observations: u32,
    /// The position is good enough (the survey-in finished).
    pub valid: bool,
    /// The survey-in is running.
    pub active: bool,
}

fn four(b: &[u8], at: usize) -> Option<[u8; 4]> {
    b.get(at..at + 4)?.try_into().ok()
}

pub fn parse_survey_in(payload: &[u8]) -> Option<SurveyIn> {
    let payload = payload.first_chunk::<40>()?;
    let u4 = |o: usize| four(payload, o).map(u32::from_le_bytes);
    let i4 = |o: usize| four(payload, o).map(i32::from_le_bytes);
    // meanX (cm) + 0.01 * meanXHP (0.1 mm).
    let axis = |i: usize| Some((i4(12 + 4 * i)? as f64 + 0.01 * *payload.get(24 + i)? as i8 as f64) / 100.0);
    Some(SurveyIn {
        duration_s: u4(8)?,
        mean: [axis(0)?, axis(1)?, axis(2)?],
        accuracy_m: u4(28)? as f64 / 10_000.0,
        observations: u4(32)?,
        valid: payload[36] == 1,
        active: payload[37] == 1,
    })
}

/// UBX-NAV-PVT: the receiver's position fix, the parts the base's plot uses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pvt {
    /// GPS time of week of the epoch (ms): tells one fix from the next.
    pub itow_ms: u32,
    /// fixType: 0 no fix, 1 dead reckoning, 2 2D, 3 3D, 4 GNSS + dead reckoning, 5 time only.
    pub fix_type: u8,
    /// gnssFixOK: within the DOP and accuracy masks.
    pub fix_ok: bool,
    pub satellites: u8,
    /// Degrees; meters above the ellipsoid.
    pub lat: f64,
    pub lon: f64,
    pub height_m: f64,
    /// Horizontal accuracy estimate (m).
    pub h_acc_m: f64,
}

/// None when the message is short or flags3's invalidLlh says the position isn't valid.
pub fn parse_pvt(payload: &[u8]) -> Option<Pvt> {
    let payload = payload.first_chunk::<92>()?;
    let u4 = |o: usize| four(payload, o).map(u32::from_le_bytes);
    let i4 = |o: usize| four(payload, o).map(i32::from_le_bytes);
    let flags3 = u16::from_le_bytes([payload[78], payload[79]]);
    if flags3 & 1 == 1 {
        return None;
    }
    Some(Pvt {
        itow_ms: u4(0)?,
        fix_type: payload[20],
        fix_ok: payload[21] & 1 == 1,
        satellites: payload[23],
        lon: i4(24)? as f64 * 1e-7,
        lat: i4(28)? as f64 * 1e-7,
        height_m: i4(32)? as f64 / 1000.0,
        h_acc_m: u4(40)? as f64 / 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(frame: &[u8]) -> &[u8] {
        &frame[6..frame.len() - 2]
    }

    #[test]
    fn survey_in_sets_mode_duration_and_accuracy() {
        let f = survey_in(60, 2.0);
        assert_eq!(&f[..6], &[0xb5, 0x62, 0x06, 0x71, 40, 0]);
        let p = payload(&f);
        assert_eq!(p[2], 1);
        assert_eq!(p[3], 0, "ECEF: lla clear");
        assert_eq!(u32::from_le_bytes(p[24..28].try_into().unwrap()), 60);
        assert_eq!(u32::from_le_bytes(p[28..32].try_into().unwrap()), 20_000);
    }

    #[test]
    fn fixed_position_keeps_a_tenth_of_a_millimeter() {
        let pos = [157634.12345, -4754532.56789, 4232811.00004];
        let p = payload(&fixed(pos, 0.5)).to_vec();
        assert_eq!(p[2], 2);
        for (i, v) in pos.iter().enumerate() {
            let cm = i32::from_le_bytes(p[4 + 4 * i..8 + 4 * i].try_into().unwrap()) as f64;
            let hp = p[16 + i] as i8;
            assert!((-99..=99).contains(&hp));
            assert!(((cm + hp as f64 / 100.0) / 100.0 - v).abs() < 0.000_051, "axis {i}");
        }
        assert_eq!(u32::from_le_bytes(p[20..24].try_into().unwrap()), 5000);
    }

    #[test]
    fn reads_survey_in_progress() {
        let mut p = [0u8; 40];
        p[8..12].copy_from_slice(&75u32.to_le_bytes());
        p[12..16].copy_from_slice(&15_763_412i32.to_le_bytes());
        p[16..20].copy_from_slice(&(-475_453_256i32).to_le_bytes());
        p[20..24].copy_from_slice(&423_281_100i32.to_le_bytes());
        p[24] = 35;
        p[25] = (-79i8) as u8;
        p[28..32].copy_from_slice(&18_500u32.to_le_bytes());
        p[32..36].copy_from_slice(&75u32.to_le_bytes());
        p[36] = 1;
        let s = parse_survey_in(&p).unwrap();
        assert_eq!(s.duration_s, 75);
        assert!((s.mean[0] - 157634.1235).abs() < 1e-6);
        assert!((s.mean[1] - -4754532.5679).abs() < 1e-6);
        assert!((s.accuracy_m - 1.85).abs() < 1e-9);
        assert!(s.valid && !s.active);
        assert_eq!(s.observations, 75);
    }

    #[test]
    fn base_output_is_rtcm_then_survey_in() {
        let msgs = base_output();
        assert_eq!(msgs.len(), BASE_MESSAGES.len() + 2);
        assert_eq!(payload(&msgs[1]), &[0xf5, 0x4a, 1]);
        assert_eq!(payload(&msgs[msgs.len() - 2]), &[0x01, 0x3b, 1]);
        assert_eq!(payload(msgs.last().unwrap()), &[0x01, 0x07, 1]);
    }

    fn pvt_payload(invalid_llh: bool) -> [u8; 92] {
        let mut p = [0u8; 92];
        p[0..4].copy_from_slice(&123_456_000u32.to_le_bytes());
        p[20] = 3;
        p[21] = 1;
        p[23] = 31;
        p[24..28].copy_from_slice(&(-761_571_128i32).to_le_bytes());
        p[28..32].copy_from_slice(&394_937_868i32.to_le_bytes());
        p[32..36].copy_from_slice(&(-11_668i32).to_le_bytes());
        p[40..44].copy_from_slice(&1_250u32.to_le_bytes());
        p[78] = invalid_llh as u8;
        p
    }

    #[test]
    fn reads_a_position_fix() {
        let f = parse_pvt(&pvt_payload(false)).unwrap();
        assert_eq!((f.itow_ms, f.fix_type, f.fix_ok, f.satellites), (123_456_000, 3, true, 31));
        assert!((f.lat - 39.4937868).abs() < 1e-9 && (f.lon - -76.1571128).abs() < 1e-9);
        assert!((f.height_m - -11.668).abs() < 1e-9 && (f.h_acc_m - 1.25).abs() < 1e-9);
    }

    #[test]
    fn an_invalid_position_or_a_short_message_is_no_fix() {
        assert_eq!(parse_pvt(&pvt_payload(true)), None);
        assert_eq!(parse_pvt(&[0u8; 84]), None);
    }
}
