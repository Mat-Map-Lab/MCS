//! VEHICLE > ESC Calibration, the logic (src/vehicle/escCal.ts): which outputs drive ESCs that
//! aren't calibrated, and how far the by-hand calibration is. From ArduPilot's docs:
//! - Copter: https://ardupilot.org/copter/docs/esc-calibration.html ("Semi Automatic")
//! - QuadPlane: https://ardupilot.org/plane/docs/quadplane-esc-calibration.html
//! - Plane's throttle, Rover: https://ardupilot.org/plane/docs/common-esc-calibration.html
//!
//! What ESC_CALIBRATION = 3 does at start-up is from Copter-4.6.3 esc_calibration.cpp: it clears
//! the parameter, waits for the safety switch, sends full throttle for 5 s, then zero until powered
//! off; a start whose radio isn't calibrated clears it without calibrating; brushed motors and
//! helicopters don't calibrate.

use mcs_vehicle::modes::Firmware;

use crate::vehicle::status::Get;

/// ESC_CALIBRATION values.
pub const COPTER_CAL_NONE: f64 = 0.0;
pub const COPTER_CAL_AUTO: f64 = 3.0;
pub const COPTER_CAL_DISABLED: f64 = 9.0;
/// Q_ESC_CAL values.
pub const QUAD_CAL_STICK: f64 = 1.0;
pub const QUAD_CAL_FULL: f64 = 2.0;

/// How the motor outputs talk to their ESCs, from the …PWM_TYPE parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PwmKind {
    Pwm,
    Digital,
    Brushed,
    /// "ESCs that dont calibrate normally".
    Fixed,
    Unknown,
}

/// MOT_PWM_TYPE / Q_M_PWM_TYPE as documented (parameter lists read 2026-12): Rover numbers them
/// its own way.
pub fn pwm_kind(value: Option<f64>, fw: Option<Firmware>) -> PwmKind {
    let rover = fw == Some(Firmware::ArduRover);
    match value.map(|v| v as i32) {
        // Normal, OneShot, OneShot125.
        Some(0..=2) => PwmKind::Pwm,
        Some(3) => PwmKind::Brushed,
        Some(4) if rover => PwmKind::Brushed,
        // DShot150 … DShot1200.
        Some(4..=7) => PwmKind::Digital,
        Some(8) if rover => PwmKind::Digital,
        // PWMRange, PWMAngle.
        Some(8 | 9) if !rover => PwmKind::Fixed,
        _ => PwmKind::Unknown,
    }
}

/// SERVOn_FUNCTION of a throttle that isn't one of a copter's motors: Throttle, ThrottleLeft,
/// ThrottleRight; and Rover's Motor1-Motor4 (omni frames).
pub fn is_throttle(function: Option<f64>, fw: Option<Firmware>) -> bool {
    function.is_some_and(|f| match f as i32 {
        70 | 73 | 74 => true,
        33..=36 => fw == Some(Firmware::ArduRover),
        _ => false,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoCal {
    Can,
    DShot,
}

/// The output's ESC needs no calibration: sent over DroneCAN (CAN_Dn_UC_ESC_BM), or DShot
/// (SERVO_BLH_OTYPE 4-7 on the outputs of SERVO_BLH_MASK).
pub fn uncalibrated_output(output: u8, get: Get) -> Option<NoCal> {
    let bit = |name: &str| get(name).is_some_and(|m| (m as i64) >> (output - 1) & 1 == 1);
    if (1..=3).any(|d| bit(&format!("CAN_D{d}_UC_ESC_BM"))) {
        return Some(NoCal::Can);
    }
    let dshot = get("SERVO_BLH_OTYPE").is_some_and(|t| (4.0..=7.0).contains(&t));
    (dshot && bit("SERVO_BLH_MASK")).then_some(NoCal::DShot)
}

/// ArduPlane's and Rover's MANUAL (FLTMODE1 / MODE1 in their parameter lists).
pub const MANUAL_MODE: u32 = 0;

/// Where a PWM value sits in its MIN…MAX range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    High,
    Low,
    Mid,
}

/// Within 5 % of an end counts as there; none when not reported. `reversed`: a reversed stick or
/// output reads low at full throttle.
pub fn pwm_end(us: Option<u16>, min: Option<f64>, max: Option<f64>, reversed: bool) -> Option<End> {
    let (us, min, max) = (f64::from(us.filter(|u| *u > 0)?), min?, max?);
    if max <= min {
        return None;
    }
    let band = (max - min) * 0.05;
    Some(if us >= max - band {
        if reversed { End::Low } else { End::High }
    } else if us <= min + band {
        if reversed { End::High } else { End::Low }
    } else {
        End::Mid
    })
}

/// The steps of the by-hand calibration, in order: what the vehicle must show before the next one.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum Step {
    Prep,
    Manual,
    Safety,
    Arm,
    StickHigh,
    Battery,
    StickLow,
    Check,
    Done,
}

/// What the page reads live from the vehicle.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub mode: u32,
    /// None: the vehicle doesn't report a safety switch.
    pub outputs_active: Option<bool>,
    pub armed: bool,
    /// The throttle stick against RCn_MIN / RCn_MAX.
    pub stick: Option<End>,
    /// Every throttle output against its SERVOn_MIN / SERVOn_MAX.
    pub outputs: Vec<Option<End>>,
}

impl Live {
    /// The stick is at `end`, and every throttle output reported follows it.
    fn at(&self, end: End) -> bool {
        self.stick == Some(end) && self.outputs.iter().flatten().all(|o| *o == end)
    }
}

/// What the user said or the page saw happen, in the order it happened.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    pub props_off: bool,
    /// The user connected the battery with the stick high and heard the calibration beeps.
    pub battery: bool,
    /// The stick (and outputs) reached zero after that.
    pub lowered: bool,
    /// The vehicle disarmed after the stick reached zero.
    pub finished: bool,
}

/// The step to do now: the first one not done.
pub fn step(live: &Live, p: &Progress) -> Step {
    match p {
        Progress { finished: true, .. } => Step::Done,
        Progress { props_off: false, .. } => Step::Prep,
        Progress { lowered: true, .. } => Step::Check,
        Progress { battery: true, .. } => Step::StickLow,
        _ if live.mode != MANUAL_MODE => Step::Manual,
        _ if live.outputs_active == Some(false) => Step::Safety,
        _ if !live.armed => Step::Arm,
        _ if live.at(End::High) => Step::Battery,
        _ => Step::StickHigh,
    }
}

/// Follow the stick reaching zero and the vehicle disarming. True: the calibration stopped before
/// the ESC learned the range.
pub fn advance(live: &Live, p: &mut Progress) -> bool {
    if p.battery && !p.lowered {
        if !live.armed {
            p.battery = false;
            return true;
        }
        p.lowered = live.at(End::Low);
    } else if p.lowered && !live.armed {
        p.finished = true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_types() {
        use Firmware::{ArduCopter, ArduRover};
        let all = |fw| [0, 2, 3, 4, 7, 8, 9, 12].map(|v| pwm_kind(Some(v.into()), Some(fw)));
        use PwmKind::{Brushed, Digital, Fixed, Pwm, Unknown};
        assert_eq!(all(ArduCopter), [Pwm, Pwm, Brushed, Digital, Digital, Fixed, Fixed, Unknown]);
        assert_eq!(all(ArduRover), [Pwm, Pwm, Brushed, Brushed, Digital, Digital, Unknown, Unknown]);
        assert_eq!(pwm_kind(None, None), Unknown);
        let get = |n: &str| match n {
            "CAN_D1_UC_ESC_BM" => Some(4.0),
            "SERVO_BLH_MASK" => Some(3.0),
            "SERVO_BLH_OTYPE" => Some(5.0),
            _ => None,
        };
        let outputs = [1, 3, 4].map(|n| uncalibrated_output(n, &get));
        assert_eq!(outputs, [Some(NoCal::DShot), Some(NoCal::Can), None]);
    }

    #[test]
    fn ends_of_the_range() {
        let end = |us| pwm_end(Some(us), Some(1100.0), Some(1900.0), false);
        let (high, low, mid) = (Some(End::High), Some(End::Low), Some(End::Mid));
        assert_eq!([1100, 1130, 1500, 1870, 0].map(end), [low, low, mid, high, None]);
        assert_eq!(pwm_end(Some(1100), Some(1100.0), Some(1900.0), true), high);
        assert_eq!(pwm_end(Some(1500), None, Some(1900.0), false), None);
    }

    #[test]
    fn steps_follow_the_vehicle() {
        let mut live = Live {
            mode: 5,
            outputs_active: Some(false),
            armed: false,
            stick: Some(End::Low),
            outputs: vec![Some(End::Low), None],
        };
        let mut p = Progress::default();
        assert_eq!(step(&live, &p), Step::Prep);
        p.props_off = true;
        assert_eq!(step(&live, &p), Step::Manual);
        live.mode = MANUAL_MODE;
        assert_eq!(step(&live, &p), Step::Safety);
        live.outputs_active = Some(true);
        assert_eq!(step(&live, &p), Step::Arm);
        live.armed = true;
        assert_eq!(step(&live, &p), Step::StickHigh);
        // The stick is there, the output isn't: no battery yet.
        live.stick = Some(End::High);
        assert_eq!(step(&live, &p), Step::StickHigh);
        live.outputs[0] = Some(End::High);
        assert_eq!(step(&live, &p), Step::Battery);
        p.battery = true;
        assert!(!advance(&live, &mut p));
        assert_eq!(step(&live, &p), Step::StickLow);
        let mut stopped = p;
        let disarmed = Live { armed: false, ..live.clone() };
        assert!(advance(&disarmed, &mut stopped) && !stopped.battery);
        (live.stick, live.outputs[0]) = (Some(End::Low), Some(End::Low));
        assert!(!advance(&live, &mut p));
        assert_eq!(step(&live, &p), Step::Check);
        live.armed = false;
        assert!(!advance(&live, &mut p));
        assert_eq!(step(&live, &p), Step::Done);
    }
}
