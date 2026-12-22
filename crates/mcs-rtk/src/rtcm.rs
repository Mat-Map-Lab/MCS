//! What an RTCM 3 message number means, for the status table. Names from u-blox's RTCM message
//! list (F9 HPG 1.32 Interface Description, UBX-22008968, section 4.3) and BKG's Ntrip page
//! (igs.bkg.bund.de/ntrip/about: 1071-77 GPS, 1081-87 GLONASS, 1091-97 Galileo, 1121-27 BeiDou
//! MSM 1-7; MSM4 "Full Pseudoranges and PhaseRanges plus CNR", MSM7 the same "(high resolution)").

use serde::Serialize;

/// A satellite system whose observations a correction stream carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Constellation {
    Gps,
    Glonass,
    Galileo,
    Beidou,
}

/// The satellite system message `number` carries observations of, if it carries any.
pub fn constellation(number: u16) -> Option<Constellation> {
    match number {
        1001..=1004 | 1071..=1077 => Some(Constellation::Gps),
        1009..=1012 | 1081..=1087 => Some(Constellation::Glonass),
        1091..=1097 => Some(Constellation::Galileo),
        1121..=1127 => Some(Constellation::Beidou),
        _ => None,
    }
}

/// Message `number` in words.
pub fn describe(number: u16) -> String {
    let msm = |system: &str, n: u16| format!("{system} MSM{n}");
    match number {
        1001 => "GPS L1 observables".into(),
        1002 => "GPS L1 observables (extended)".into(),
        1003 => "GPS L1/L2 observables".into(),
        1004 => "GPS L1/L2 observables (extended)".into(),
        1005 => "Base station position".into(),
        1006 => "Base station position and antenna height".into(),
        1007 => "Antenna descriptor".into(),
        1009 => "GLONASS L1 observables".into(),
        1010 => "GLONASS L1 observables (extended)".into(),
        1011 => "GLONASS L1/L2 observables".into(),
        1012 => "GLONASS L1/L2 observables (extended)".into(),
        1033 => "Receiver and antenna descriptors".into(),
        1071..=1077 => msm("GPS", number - 1070),
        1081..=1087 => msm("GLONASS", number - 1080),
        1091..=1097 => msm("Galileo", number - 1090),
        1121..=1127 => msm("BeiDou", number - 1120),
        1230 => "GLONASS code-phase biases".into(),
        4072 => "u-blox proprietary (moving base)".into(),
        _ => format!("Message {number}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_systems() {
        assert_eq!(describe(1077), "GPS MSM7");
        assert_eq!(describe(1124), "BeiDou MSM4");
        assert_eq!(describe(1005), "Base station position");
        assert_eq!(describe(1999), "Message 1999");
        assert_eq!(constellation(1094), Some(Constellation::Galileo));
        assert_eq!(constellation(1005), None);
        assert_eq!(constellation(1230), None);
    }
}
