//! Sensor calibration and other VEHICLE setup commands (VEHICLE > Accelerometer / Compass / Radio
//! Calibration / Battery Monitor / Motor Test), and what the autopilot reports while a calibration
//! runs.
//!
//! Re-implemented from the MAVLink spec (common + ardupilotmega) and ArduPilot's observed
//! behavior; Mission Planner's pages were a reference for what to offer, not for code.
//!
//! * Accelerometer, gyro, level, barometer: MAV_CMD_PREFLIGHT_CALIBRATION. The six-position
//!   accelerometer calibration is driven by the autopilot: it sends a COMMAND_LONG
//!   MAV_CMD_ACCELCAL_VEHICLE_POS naming the position it wants next (then SUCCESS / FAILED), and
//!   the ground station answers with the same command once the vehicle is in that position.
//! * Compass: MAV_CMD_DO_START_MAG_CAL / ACCEPT / CANCEL; the autopilot streams MAG_CAL_PROGRESS
//!   and MAG_CAL_REPORT per compass. MAV_CMD_FIXED_MAG_CAL_YAW ("large vehicle") calibrates from
//!   the GPS position's expected field and the vehicle's true heading, without turning it.
//!   ArduPilot waits for each position as long as it takes and re-sends the request every few
//!   seconds; a second start is "accepted" but carries on where it was, so only a reboot
//!   abandons it (seen on ArduCopter SITL: `tests/sitl_live.rs`, run it after a protocol change).
//! * Calibration commands are never sent twice: a repeated start would restart a calibration
//!   that is already running (the vehicle's answer can take seconds: gyro calibration blocks
//!   until done). Everything but `RcFast` and `CompassCancel` is refused while armed.
//! * Readings for the pages, in `VehicleState`: `batteries` (SI: consumed charge in coulombs),
//!   `mag_field` (tesla), `accel_cal`, `mag_cal`. While VEHICLE > Radio Calibration is shown the UI
//!   asks for RC_CHANNELS at 10 Hz (`RcFast`).
//! * Spektrum bind (VEHICLE > Radio Calibration): MAV_CMD_START_RX_PAIR, P1 RC_TYPE_SPEKTRUM (0),
//!   P2 RC_SUB_TYPE (DSM2 0, DSMX 1, DSMX8 2; MAVLink common.xml). Satellite receivers have no
//!   bind button, so the autopilot puts the one on its SPKT/DSM port into bind mode
//!   (https://ardupilot.org/copter/docs/common-spektrum-rc.html: "Bind the satellite receiver
//!   using Mission Planner to initiate the bind … in Radio Calibration"). The docs don't say
//!   whether it works armed: MCS refuses while armed, as for the calibrations.
//! * Motor test: MAV_CMD_DO_MOTOR_TEST. ArduCopter (and QuadPlane) spin one motor at a time, by
//!   test order (A, B, C… clockwise from the front), not by output number; a second test
//!   replaces the running one, and while a test runs the autopilot reports itself armed.

use std::time::Duration;

use mavlink::dialects::ardupilotmega::{self as apm, MavCmd};
use serde::{Deserialize, Serialize};

/// A vehicle position of the six-position accelerometer calibration (ACCELCAL_VEHICLE_POS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum AccelPosition {
    Level,
    /// On its left side (left wing / arms down).
    Left,
    Right,
    NoseDown,
    NoseUp,
    /// Upside down.
    Back,
}

impl AccelPosition {
    pub const ALL: [AccelPosition; 6] = [Self::Level, Self::Left, Self::Right, Self::NoseDown, Self::NoseUp, Self::Back];

    /// ACCELCAL_VEHICLE_POS value.
    pub fn number(self) -> f32 {
        match self {
            Self::Level => 1.0,
            Self::Left => 2.0,
            Self::Right => 3.0,
            Self::NoseDown => 4.0,
            Self::NoseUp => 5.0,
            Self::Back => 6.0,
        }
    }
}

/// Where a six-position accelerometer calibration is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccelCalStep {
    /// Asked to start; the autopilot hasn't named the first position yet.
    Starting,
    /// The autopilot waits for the vehicle to be put in `position` (and the user to say so).
    Place {
        position: AccelPosition,
    },
    /// The user said the vehicle is in `position`: the autopilot is sampling it.
    Sampling {
        position: AccelPosition,
    },
    Success,
    Failed,
}

impl AccelCalStep {
    /// The step an ACCELCAL_VEHICLE_POS from the autopilot announces; None for an unknown value.
    pub fn from_vehicle(param1: f32) -> Option<Self> {
        // 16777215 and 16777216 are exact in f32 (2^24 - 1, 2^24).
        match param1 as u32 {
            16_777_215 => Some(Self::Success),
            16_777_216 => Some(Self::Failed),
            n => AccelPosition::ALL
                .into_iter()
                .find(|p| p.number() as u32 == n)
                .map(|position| Self::Place { position }),
        }
    }

    /// Still running (not finished either way).
    pub fn running(self) -> bool {
        !matches!(self, Self::Success | Self::Failed)
    }
}

/// MAG_CAL_STATUS of one compass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum MagCalStatus {
    NotStarted,
    WaitingToStart,
    /// Collecting samples: turn the vehicle through every orientation.
    RunningStepOne,
    RunningStepTwo,
    Success,
    Failed,
    /// The compass seems mounted at another orientation than its COMPASS_ORIENT says.
    FailedOrientation,
    /// The field strength is far from what is expected here.
    FailedRadius,
    /// The offsets came out too large (magnetic interference near the compass).
    FailedOffsets,
    FailedDiagScaling,
    /// The samples fit the sphere poorly (interference, or not turned enough).
    FailedResidualsHigh,
}

impl MagCalStatus {
    pub fn from_mavlink(s: apm::MagCalStatus) -> Self {
        use apm::MagCalStatus as S;
        match s {
            S::MAG_CAL_NOT_STARTED => Self::NotStarted,
            S::MAG_CAL_WAITING_TO_START => Self::WaitingToStart,
            S::MAG_CAL_RUNNING_STEP_ONE => Self::RunningStepOne,
            S::MAG_CAL_RUNNING_STEP_TWO => Self::RunningStepTwo,
            S::MAG_CAL_SUCCESS => Self::Success,
            S::MAG_CAL_FAILED => Self::Failed,
            S::MAG_CAL_FAILED_ORIENTATION => Self::FailedOrientation,
            S::MAG_CAL_FAILED_RADIUS => Self::FailedRadius,
            S::MAG_CAL_FAILED_OFFSETS => Self::FailedOffsets,
            S::MAG_CAL_FAILED_DIAG_SCALING => Self::FailedDiagScaling,
            S::MAG_CAL_FAILED_RESIDUALS_HIGH => Self::FailedResidualsHigh,
        }
    }
}

/// The result of one compass's calibration (MAG_CAL_REPORT). Offsets, diagonals and
/// off-diagonals are in the compass parameters' own terms (COMPASS_OFS_*, COMPASS_DIA_*,
/// COMPASS_ODI_*: parameters are never converted).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MagCalReport {
    /// RMS of the fit's residuals (lower is better; the autopilot's limit is COMPASS_CAL_FIT).
    pub fitness: f32,
    pub offsets: [f32; 3],
    pub diagonals: [f32; 3],
    pub off_diagonals: [f32; 3],
    /// 0 when the autopilot doesn't report it.
    pub scale_factor: f32,
    /// The autopilot saved the result itself (else it waits for Accept).
    pub autosaved: bool,
    /// How sure the autopilot is of the orientation it found (0 when not checked).
    pub orientation_confidence: f32,
    /// MAV_SENSOR_ORIENTATION before and after (they differ when the autopilot fixed it).
    pub old_orientation: u8,
    pub new_orientation: u8,
}

/// One compass's onboard calibration.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MagCal {
    /// Compass number from 0 (COMPASS_* is 0, COMPASS_*2 is 1…).
    pub compass: u8,
    pub status: MagCalStatus,
    /// Attempt number (the autopilot retries after a failure when asked to).
    pub attempt: u8,
    /// 0-100.
    pub percent: u8,
    /// Which of the 80 sections of the sphere around the vehicle have samples (10 bytes, bit 0
    /// of byte 0 = section 0).
    pub sections: Vec<u8>,
    /// Body-frame direction to turn toward next (unit vector; 0,0,0 when not sent).
    pub direction: [f32; 3],
    /// Set once the autopilot reports the result.
    pub report: Option<MagCalReport>,
}

impl MagCal {
    pub fn new(compass: u8) -> Self {
        Self {
            compass,
            status: MagCalStatus::WaitingToStart,
            attempt: 0,
            percent: 0,
            sections: vec![0; 10],
            direction: [0.0; 3],
            report: None,
        }
    }

    pub fn apply_progress(&mut self, p: &apm::MAG_CAL_PROGRESS_DATA) {
        self.status = MagCalStatus::from_mavlink(p.cal_status);
        self.attempt = p.attempt;
        self.percent = p.completion_pct.min(100);
        self.sections = p.completion_mask.to_vec();
        self.direction = [p.direction_x, p.direction_y, p.direction_z];
        // A new attempt (after a failure) starts without a result.
        if self.report.is_some() && !matches!(self.status, MagCalStatus::Success) {
            self.report = None;
        }
    }

    pub fn apply_report(&mut self, r: &apm::MAG_CAL_REPORT_DATA) {
        self.status = MagCalStatus::from_mavlink(r.cal_status);
        if self.status == MagCalStatus::Success {
            self.percent = 100;
        }
        self.report = Some(MagCalReport {
            fitness: r.fitness,
            offsets: [r.ofs_x, r.ofs_y, r.ofs_z],
            diagonals: [r.diag_x, r.diag_y, r.diag_z],
            off_diagonals: [r.offdiag_x, r.offdiag_y, r.offdiag_z],
            scale_factor: r.scale_factor,
            autosaved: r.autosaved != 0,
            orientation_confidence: r.orientation_confidence,
            old_orientation: r.old_orientation as u8,
            new_orientation: r.new_orientation as u8,
        });
    }
}

/// One battery monitor's reading (BATTERY_STATUS), SI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    /// Monitor instance from 0 (ArduPilot: 0 = BATT_*, 1 = BATT2_*…).
    pub id: u8,
    /// Volts (the cells added up).
    pub voltage: f32,
    /// Each cell's volts, when the monitor measures cells; empty otherwise.
    pub cells: Vec<f32>,
    /// Amps; None when the monitor doesn't measure current.
    pub current: Option<f32>,
    /// Charge used since boot, in coulombs (mAh × 3.6); None when not measured.
    pub consumed: Option<f32>,
    /// Percent left; None when unknown.
    pub remaining: Option<u8>,
    /// Kelvin; None when unknown.
    pub temperature: Option<f32>,
}

impl Battery {
    pub fn from_mavlink(b: &apm::BATTERY_STATUS_DATA) -> Self {
        // Cell voltages: UINT16_MAX = no cell. With no per-cell measurement the total is in
        // cell 0 (split over the next cells, UINT16_MAX - 1 each, if it is larger).
        let raw: Vec<u16> = b.voltages.iter().chain(b.voltages_ext.iter()).copied().take_while(|&v| v != u16::MAX).collect();
        let total_mv: u32 = raw.iter().map(|&v| u32::from(v)).sum();
        let per_cell = raw.len() > 1 && raw.iter().all(|&v| v != u16::MAX - 1) && raw.iter().all(|&v| v < 6000);
        Self {
            id: b.id,
            voltage: total_mv as f32 / 1000.0,
            cells: if per_cell {
                raw.iter().map(|&v| v as f32 / 1000.0).collect()
            } else {
                Vec::new()
            },
            current: (b.current_battery >= 0).then(|| b.current_battery as f32 / 100.0),
            consumed: (b.current_consumed >= 0).then_some(b.current_consumed as f32 * 3.6),
            remaining: (0..=100).contains(&b.battery_remaining).then_some(b.battery_remaining as u8),
            temperature: (b.temperature != i16::MAX).then(|| b.temperature as f32 / 100.0 + 273.15),
        }
    }
}

/// The protocol a Spektrum satellite receiver binds with (MAVLink RC_SUB_TYPE).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum DsmProtocol {
    Dsm2,
    Dsmx,
    /// RC_SUB_TYPE_SPEKTRUM_DSMX8 (Mission Planner's "DSM8").
    Dsmx8,
}

impl DsmProtocol {
    /// RC_SUB_TYPE value.
    pub fn sub_type(self) -> f32 {
        match self {
            Self::Dsm2 => 0.0,
            Self::Dsmx => 1.0,
            Self::Dsmx8 => 2.0,
        }
    }
}

/// A VEHICLE setup command for the vehicle's autopilot.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SetupCommand {
    /// Gyro offsets: keep the vehicle still.
    Gyro,
    /// Board level (AHRS_TRIM): the vehicle level, as it flies.
    Level,
    /// Six-position accelerometer calibration (the autopilot then asks for each position).
    AccelFull,
    /// One-position accelerometer calibration, for vehicles too large to turn over.
    AccelSimple,
    /// The vehicle is in the position the autopilot asked for: sample it.
    AccelPosition {
        position: AccelPosition,
    },
    /// Barometer: take the ground pressure now.
    Baro,
    /// Start onboard calibration of every compass. `autosave`: save the result without Accept.
    /// `retry`: start again after a failure. `delay`: seconds before it starts.
    CompassStart {
        autosave: bool,
        retry: bool,
        delay: u8,
    },
    /// Save the compass calibration (when not autosaved).
    CompassAccept,
    CompassCancel,
    /// "Large vehicle" compass calibration: the vehicle's true heading in degrees, from the GPS
    /// position's expected field (needs a 3D fix), without turning the vehicle.
    CompassFromHeading {
        heading: f32,
    },
    /// Restart the autopilot (ArduPilot refuses while armed).
    Reboot,
    /// RC_CHANNELS fast (10 Hz) while radio calibration is shown, or back to normal (2 Hz).
    RcFast {
        fast: bool,
    },
    /// VEHICLE > Motor Test (MAV_CMD_DO_MOTOR_TEST): spin the motor `motor` in the autopilot's
    /// test order (1 = A, the first one clockwise from the front) at `throttle` percent (0-100)
    /// for `duration` seconds (at most 600, ArduPilot's limit), then the next `count - 1` motors
    /// in turn, each for `duration` (count 0 or 1 = only this one). The autopilot spins one motor
    /// at a time: a new test replaces the running one.
    MotorTest {
        motor: u8,
        throttle: f32,
        duration: f32,
        count: u8,
    },
    /// VEHICLE > Motor Test's manual throttle: drive the motor `motor` (test order) at `pwm` µs
    /// (MOTOR_TEST_THROTTLE_PWM, clamped to 800-2200) for `timeout` seconds. The page sends it
    /// again while the slider is in use: a motor test command while one runs replaces its motor,
    /// value and timeout without the start checks (ArduCopter motor_test.cpp), so a short timeout
    /// stops the motor soon after MCS stops sending. `update`: the page's own test is already
    /// running (the autopilot reports armed because of it), so MCS doesn't refuse it as armed;
    /// a new test (`update` false) is refused while armed, and the autopilot refuses one unless
    /// landed.
    MotorPwm {
        motor: u8,
        pwm: f32,
        timeout: f32,
        update: bool,
    },
    /// Stop a running motor test now (a test of 0 s). Allowed while armed: the autopilot arms
    /// the motors itself while a test runs.
    MotorTestStop,
    /// VEHICLE > Install Firmware: ArduPilot rewrites its own bootloader from the copy built into
    /// its firmware (MAV_CMD_FLASH_BOOTLOADER, ardupilotmega.xml: param 5 "Magic number - set to
    /// 290876 to actually flash"). GCS_Common.cpp answers only when done: ACCEPTED when written
    /// or already up to date, FAILED otherwise (no copy built in, or the write failed after 10
    /// tries), with the reason as a status text. ArduPilot only.
    FlashBootloader,
    /// Put the Spektrum satellite receiver on the autopilot's DSM port into bind mode
    /// (MAV_CMD_START_RX_PAIR), to bind the transmitter with `protocol`.
    SpektrumBind {
        protocol: DsmProtocol,
    },
}

/// MAV_CMD_FLASH_BOOTLOADER's magic number (param 5).
pub const FLASH_BOOTLOADER_MAGIC: f32 = 290_876.0;

/// ArduPilot's longest motor test, in seconds (MOTOR_TEST_TIMEOUT_SEC).
pub const MOTOR_TEST_MAX_S: f32 = 600.0;

/// The manual throttle's PWM range, µs: what ArduPilot's servo parameters allow for MAX and TRIM
/// (SERVOn_MAX, SERVOn_TRIM: 800-2200).
pub const MOTOR_PWM_RANGE: (f32, f32) = (800.0, 2200.0);

impl SetupCommand {
    /// The COMMAND_LONG, or None for commands that aren't one.
    pub fn command_long(self) -> Option<(MavCmd, [f32; 7])> {
        let p = |a: [f32; 7]| a;
        Some(match self {
            Self::Gyro => (MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, p([1., 0., 0., 0., 0., 0., 0.])),
            Self::Baro => (MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, p([0., 0., 1., 0., 0., 0., 0.])),
            Self::AccelFull => (MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, p([0., 0., 0., 0., 1., 0., 0.])),
            Self::Level => (MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, p([0., 0., 0., 0., 2., 0., 0.])),
            Self::AccelSimple => (MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, p([0., 0., 0., 0., 4., 0., 0.])),
            Self::AccelPosition { position } => (MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS, p([position.number(), 0., 0., 0., 0., 0., 0.])),
            // P1 compass mask (0 = all), P2 retry, P3 autosave, P4 delay, P5 autoreboot (no: the
            // page offers a reboot itself).
            Self::CompassStart { autosave, retry, delay } => (
                MavCmd::MAV_CMD_DO_START_MAG_CAL,
                p([0., f32::from(u8::from(retry)), f32::from(u8::from(autosave)), f32::from(delay), 0., 0., 0.]),
            ),
            Self::CompassAccept => (MavCmd::MAV_CMD_DO_ACCEPT_MAG_CAL, p([0.; 7])),
            Self::CompassCancel => (MavCmd::MAV_CMD_DO_CANCEL_MAG_CAL, p([0.; 7])),
            // P1 yaw, P2 compass mask (0 = all), P3 / P4 lat / lon (0 = the vehicle's own).
            Self::CompassFromHeading { heading } => (MavCmd::MAV_CMD_FIXED_MAG_CAL_YAW, p([heading.rem_euclid(360.0), 0., 0., 0., 0., 0., 0.])),
            Self::Reboot => (MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN, p([1., 0., 0., 0., 0., 0., 0.])),
            // P1 motor in test order, P2 throttle type (0 = percent), P3 throttle, P4 timeout (s),
            // P5 motor count, P6 test order (0 = the autopilot's default).
            Self::MotorTest {
                motor,
                throttle,
                duration,
                count,
            } => (
                MavCmd::MAV_CMD_DO_MOTOR_TEST,
                p([
                    f32::from(motor.max(1)),
                    0.,
                    if throttle.is_finite() { throttle.clamp(0., 100.) } else { 0. },
                    if duration.is_finite() { duration.clamp(0., MOTOR_TEST_MAX_S) } else { 0. },
                    f32::from(count),
                    0.,
                    0.,
                ]),
            ),
            // P2 1 = MOTOR_TEST_THROTTLE_PWM; count 1.
            Self::MotorPwm { motor, pwm, timeout, .. } => (
                MavCmd::MAV_CMD_DO_MOTOR_TEST,
                p([
                    f32::from(motor.max(1)),
                    1.,
                    if pwm.is_finite() {
                        pwm.clamp(MOTOR_PWM_RANGE.0, MOTOR_PWM_RANGE.1)
                    } else {
                        MOTOR_PWM_RANGE.0
                    },
                    if timeout.is_finite() { timeout.clamp(0., MOTOR_TEST_MAX_S) } else { 0. },
                    1.,
                    0.,
                    0.,
                ]),
            ),
            // A 0 s test of one motor: the autopilot stops the test on its next loop, also in
            // the middle of a sequence (the new count of 1 replaces the old).
            Self::MotorTestStop => (MavCmd::MAV_CMD_DO_MOTOR_TEST, p([1., 0., 0., 0., 1., 0., 0.])),
            Self::FlashBootloader => (MavCmd::MAV_CMD_FLASH_BOOTLOADER, p([0., 0., 0., 0., FLASH_BOOTLOADER_MAGIC, 0., 0.])),
            // P1 RC_TYPE_SPEKTRUM, P2 RC_SUB_TYPE.
            Self::SpektrumBind { protocol } => (MavCmd::MAV_CMD_START_RX_PAIR, p([0., protocol.sub_type(), 0., 0., 0., 0., 0.])),
            Self::RcFast { .. } => return None,
        })
    }

    /// How long to wait for the vehicle's answer. Gyro, level, simple accelerometer and
    /// barometer calibrations answer only when done.
    pub fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::Gyro | Self::Level | Self::AccelSimple | Self::Baro => 30,
            Self::CompassFromHeading { .. } => 10,
            // Erase and write before the answer (Util.cpp expects up to 11 s, plus a second per
            // page and per try).
            Self::FlashBootloader => 60,
            _ => 5,
        })
    }

    /// Refused while armed by MCS itself (the autopilot refuses too; this says why).
    pub fn needs_disarmed(self) -> bool {
        !matches!(
            self,
            Self::RcFast { .. } | Self::CompassCancel | Self::MotorTestStop | Self::MotorPwm { update: true, .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accel_steps_from_the_vehicle() {
        assert_eq!(
            AccelCalStep::from_vehicle(1.0),
            Some(AccelCalStep::Place {
                position: AccelPosition::Level
            })
        );
        assert_eq!(AccelCalStep::from_vehicle(6.0), Some(AccelCalStep::Place { position: AccelPosition::Back }));
        assert_eq!(AccelCalStep::from_vehicle(16_777_215.0), Some(AccelCalStep::Success));
        assert_eq!(AccelCalStep::from_vehicle(16_777_216.0), Some(AccelCalStep::Failed));
        assert_eq!(AccelCalStep::from_vehicle(7.0), None);
        for p in AccelPosition::ALL {
            assert_eq!(AccelCalStep::from_vehicle(p.number()), Some(AccelCalStep::Place { position: p }));
        }
    }

    #[test]
    fn command_params() {
        let (c, p) = SetupCommand::AccelFull.command_long().unwrap();
        assert_eq!(c, MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION);
        assert_eq!(p[4], 1.0);
        let (_, p) = SetupCommand::Level.command_long().unwrap();
        assert_eq!(p[4], 2.0);
        let (_, p) = SetupCommand::Gyro.command_long().unwrap();
        assert_eq!(p[0], 1.0);
        let (c, p) = SetupCommand::CompassStart {
            autosave: true,
            retry: false,
            delay: 2,
        }
        .command_long()
        .unwrap();
        assert_eq!(c, MavCmd::MAV_CMD_DO_START_MAG_CAL);
        assert_eq!(&p[..5], &[0., 0., 1., 2., 0.]);
        let (_, p) = SetupCommand::CompassFromHeading { heading: -90.0 }.command_long().unwrap();
        assert_eq!(p[0], 270.0);
        let (c, p) = SetupCommand::AccelPosition {
            position: AccelPosition::NoseUp,
        }
        .command_long()
        .unwrap();
        assert_eq!((c, p[0]), (MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS, 5.0));
        assert!(SetupCommand::RcFast { fast: true }.command_long().is_none());
    }

    #[test]
    fn motor_test_params() {
        let (c, p) = SetupCommand::MotorTest {
            motor: 3,
            throttle: 7.5,
            duration: 2.0,
            count: 0,
        }
        .command_long()
        .unwrap();
        assert_eq!(c, MavCmd::MAV_CMD_DO_MOTOR_TEST);
        assert_eq!(p, [3., 0., 7.5, 2., 0., 0., 0.]);
        // All in sequence from A.
        let (_, p) = SetupCommand::MotorTest {
            motor: 1,
            throttle: 5.,
            duration: 3.,
            count: 6,
        }
        .command_long()
        .unwrap();
        assert_eq!(&p[..5], &[1., 0., 5., 3., 6.]);
        // Out of range or nonsense never reaches the vehicle as such.
        let (_, p) = SetupCommand::MotorTest {
            motor: 0,
            throttle: 250.,
            duration: 9999.,
            count: 1,
        }
        .command_long()
        .unwrap();
        assert_eq!(&p[..4], &[1., 0., 100., MOTOR_TEST_MAX_S]);
        let (_, p) = SetupCommand::MotorTest {
            motor: 1,
            throttle: f32::NAN,
            duration: -1.,
            count: 1,
        }
        .command_long()
        .unwrap();
        assert_eq!(&p[2..4], &[0., 0.]);
        // Manual throttle: PWM type, one motor, the value kept in the servo range.
        let pwm = |pwm: f32, update: bool| SetupCommand::MotorPwm {
            motor: 2,
            pwm,
            timeout: 2.,
            update,
        };
        assert_eq!(pwm(1900., false).command_long().unwrap().1, [2., 1., 1900., 2., 1., 0., 0.]);
        assert_eq!(pwm(5000., false).command_long().unwrap().1[2], 2200.);
        assert_eq!(pwm(f32::NAN, false).command_long().unwrap().1[2], 800.);
        // A new one is refused while armed; the running one's updates aren't.
        assert!(pwm(1500., false).needs_disarmed());
        assert!(!pwm(1500., true).needs_disarmed());
        // Stop: a 0 s test of one motor, allowed while armed (the test arms the motors).
        let (c, p) = SetupCommand::MotorTestStop.command_long().unwrap();
        assert_eq!((c, p), (MavCmd::MAV_CMD_DO_MOTOR_TEST, [1., 0., 0., 0., 1., 0., 0.]));
        assert!(!SetupCommand::MotorTestStop.needs_disarmed());
        let (c, p) = SetupCommand::FlashBootloader.command_long().unwrap();
        assert_eq!((c, p), (MavCmd::MAV_CMD_FLASH_BOOTLOADER, [0., 0., 0., 0., 290_876., 0., 0.]));
        assert!(SetupCommand::FlashBootloader.needs_disarmed());
        assert!(
            SetupCommand::MotorTest {
                motor: 1,
                throttle: 5.,
                duration: 2.,
                count: 1
            }
            .needs_disarmed()
        );
    }

    #[test]
    fn spektrum_bind_params() {
        for (protocol, sub) in [(DsmProtocol::Dsm2, 0.), (DsmProtocol::Dsmx, 1.), (DsmProtocol::Dsmx8, 2.)] {
            let (c, p) = SetupCommand::SpektrumBind { protocol }.command_long().unwrap();
            assert_eq!((c, p), (MavCmd::MAV_CMD_START_RX_PAIR, [0., sub, 0., 0., 0., 0., 0.]));
            assert!(SetupCommand::SpektrumBind { protocol }.needs_disarmed());
        }
    }

    #[test]
    fn battery_cells_and_totals() {
        let mut b = apm::BATTERY_STATUS_DATA {
            id: 1,
            current_battery: 1234,
            current_consumed: 500,
            battery_remaining: 77,
            temperature: i16::MAX,
            ..Default::default()
        };
        b.voltages = [4100, 4050, 4000, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX];
        b.voltages_ext = [0; 4];
        let r = Battery::from_mavlink(&b);
        assert_eq!(r.id, 1);
        assert!((r.voltage - 12.15).abs() < 1e-4);
        assert_eq!(r.cells, vec![4.1, 4.05, 4.0]);
        assert_eq!(r.current, Some(12.34));
        assert_eq!(r.consumed, Some(1800.0)); // 500 mAh
        assert_eq!(r.remaining, Some(77));
        assert_eq!(r.temperature, None);

        // Only the total (ArduPilot's analog monitor): no cells.
        b.voltages = [12600, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX];
        b.current_battery = -1;
        b.current_consumed = -1;
        b.battery_remaining = -1;
        let r = Battery::from_mavlink(&b);
        assert!((r.voltage - 12.6).abs() < 1e-4);
        assert!(r.cells.is_empty());
        assert_eq!((r.current, r.consumed, r.remaining), (None, None, None));

        // Above 65.534 V: split over cells 0 and 1.
        b.voltages = [
            u16::MAX - 1,
            3000,
            u16::MAX,
            u16::MAX,
            u16::MAX,
            u16::MAX,
            u16::MAX,
            u16::MAX,
            u16::MAX,
            u16::MAX,
        ];
        let r = Battery::from_mavlink(&b);
        assert!((r.voltage - 68.534).abs() < 1e-3);
        assert!(r.cells.is_empty());
    }

    #[test]
    fn mag_progress_then_report() {
        let mut m = MagCal::new(1);
        m.apply_progress(&apm::MAG_CAL_PROGRESS_DATA {
            compass_id: 1,
            cal_status: apm::MagCalStatus::MAG_CAL_RUNNING_STEP_ONE,
            completion_pct: 42,
            completion_mask: [0xff, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            ..Default::default()
        });
        assert_eq!((m.status, m.percent), (MagCalStatus::RunningStepOne, 42));
        assert_eq!(m.sections[0], 0xff);
        m.apply_report(&apm::MAG_CAL_REPORT_DATA {
            compass_id: 1,
            cal_status: apm::MagCalStatus::MAG_CAL_SUCCESS,
            fitness: 3.5,
            ofs_x: 100.0,
            autosaved: 1,
            ..Default::default()
        });
        assert_eq!((m.status, m.percent), (MagCalStatus::Success, 100));
        let r = m.report.unwrap();
        assert!(r.autosaved);
        assert_eq!(r.offsets[0], 100.0);
        // A retry after a failure drops the failed result.
        m.apply_report(&apm::MAG_CAL_REPORT_DATA {
            cal_status: apm::MagCalStatus::MAG_CAL_FAILED,
            ..Default::default()
        });
        m.apply_progress(&apm::MAG_CAL_PROGRESS_DATA {
            cal_status: apm::MagCalStatus::MAG_CAL_RUNNING_STEP_ONE,
            attempt: 2,
            ..Default::default()
        });
        assert!(m.report.is_none());
        assert_eq!(m.attempt, 2);
    }
}
