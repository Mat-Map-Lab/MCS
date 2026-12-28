//! Ready-made MAVLink commands for "Send a MAVLink command" (src/logic/commonCommands.ts; a test
//! compares them). Only the numbers are stored, so a change here never changes a saved button.

use mcs_ui::i18n::Msg;
use mcs_ui::msg;

pub struct Common {
    pub label: Msg,
    pub command: u16,
    pub params: [f64; 7],
    pub hint: Msg,
}

const fn common(label: Msg, command: u16, params: [f64; 7], hint: Msg) -> Common {
    Common { label, command, params, hint }
}

/// Its P1 and P2 are the user's.
pub const AUX_FUNCTION: u16 = 218;

pub const COMMON: [Common; 31] = [
    common(
        msg!("Reboot autopilot"),
        246,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("PREFLIGHT_REBOOT_SHUTDOWN, P1 = 1 (reboot). ArduPilot refuses while armed."),
    ),
    common(
        msg!("Reboot autopilot to bootloader"),
        246,
        [3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("PREFLIGHT_REBOOT_SHUTDOWN, P1 = 3 (bootloader, for firmware loading)"),
    ),
    common(
        msg!("Calibrate barometer (ground pressure)"),
        241,
        [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        msg!("PREFLIGHT_CALIBRATION, P3 = 1. On the ground only."),
    ),
    common(
        msg!("Calibrate gyros"),
        241,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("PREFLIGHT_CALIBRATION, P1 = 1. Keep the vehicle still."),
    ),
    common(
        msg!("Calibrate airspeed"),
        241,
        [0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0],
        msg!("PREFLIGHT_CALIBRATION, P6 = 2 (ArduPilot)"),
    ),
    common(
        msg!("Start mission"),
        300,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!(
            "MISSION_START (ArduPilot): switches to Auto, so an armed vehicle can take off or drive away at once. The mission goes on from its current item, or starts over if MIS_RESTART is 1."
        ),
    ),
    common(msg!("Return to launch"), 20, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], msg!("NAV_RETURN_TO_LAUNCH")),
    common(
        msg!("Loiter here"),
        17,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("NAV_LOITER_UNLIM: loiter at the current position (ArduPilot: switches to Loiter)"),
    ),
    common(
        msg!("Pause (hold position)"),
        193,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_PAUSE_CONTINUE, P1 = 0"),
    ),
    common(msg!("Continue"), 193, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], msg!("DO_PAUSE_CONTINUE, P1 = 1")),
    common(
        msg!("Go to the landing sequence"),
        189,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_LAND_START: jumps to the mission's DO_LAND_START item"),
    ),
    common(
        msg!("Set home here"),
        179,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_SET_HOME, P1 = 1 (the vehicle's current position)"),
    ),
    common(
        msg!("VTOL: transition to hover"),
        3000,
        [3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_VTOL_TRANSITION, P1 = 3 (multicopter state)"),
    ),
    common(
        msg!("VTOL: transition to forward flight"),
        3000,
        [4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_VTOL_TRANSITION, P1 = 4 (fixed-wing state)"),
    ),
    common(msg!("Geofence on"), 207, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], msg!("DO_FENCE_ENABLE, P1 = 1")),
    common(msg!("Geofence off"), 207, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], msg!("DO_FENCE_ENABLE, P1 = 0")),
    common(
        msg!("Take a picture"),
        203,
        [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        msg!("DO_DIGICAM_CONTROL, P5 = 1 (shoot)"),
    ),
    common(
        msg!("Gripper: release"),
        211,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_GRIPPER, P1 = gripper 1, P2 = 0 (release)"),
    ),
    common(
        msg!("Gripper: grab"),
        211,
        [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_GRIPPER, P1 = gripper 1, P2 = 1 (grab)"),
    ),
    common(
        msg!("Parachute: release"),
        208,
        [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_PARACHUTE, P1 = 2 (release)"),
    ),
    common(
        msg!("Engine start"),
        223,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_ENGINE_CONTROL, P1 = 1"),
    ),
    common(msg!("Engine stop"), 223, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], msg!("DO_ENGINE_CONTROL, P1 = 0")),
    common(
        msg!("Battery 1: reset to full"),
        42651,
        [1.0, 100.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("BATTERY_RESET, P1 = battery mask (1 = first), P2 = 100 %"),
    ),
    common(
        msg!("ADS-B out: ident"),
        10001,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_ADSB_OUT_IDENT. Only when air traffic control asks for it."),
    ),
    common(
        msg!("Scripting: stop and restart"),
        42701,
        [3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("SCRIPTING (ArduPilot), P1 = 3: stops the Lua scripts and starts them again"),
    ),
    common(
        msg!("Scripting: stop"),
        42701,
        [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("SCRIPTING (ArduPilot), P1 = 2: stops the Lua scripts"),
    ),
    common(
        msg!("High latency telemetry on"),
        2600,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("CONTROL_HIGH_LATENCY, P1 = 1"),
    ),
    common(
        msg!("High latency telemetry off"),
        2600,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("CONTROL_HIGH_LATENCY, P1 = 0"),
    ),
    common(
        msg!("Format the SD card"),
        526,
        [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("STORAGE_FORMAT, P1 = 1 (first card), P2 = 1. Erases everything on it, the logs included."),
    ),
    common(
        msg!("Auxiliary function (RCx_OPTION)"),
        218,
        [0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_AUX_FUNCTION (ArduPilot): P1 = the function's RCx_OPTION number, P2 = 0 low / 1 middle / 2 high"),
    ),
    common(
        msg!("Flight termination"),
        185,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        msg!("DO_FLIGHTTERMINATION, P1 = 1. Stops the motors in flight: the vehicle falls."),
    ),
];

/// The ready-made one these numbers are, if any.
pub fn known(command: f64, params: [f64; 7]) -> Option<&'static Common> {
    COMMON
        .iter()
        .find(|c| f64::from(c.command) == command && (c.command == AUX_FUNCTION || c.params == params))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_find_their_command_again() {
        for c in &COMMON {
            assert_eq!(known(c.command.into(), c.params).map(|k| k.label), Some(c.label));
        }
        assert_eq!(known(218.0, [41.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0]).map(|k| k.command), Some(AUX_FUNCTION));
        assert!(known(246.0, [9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).is_none());
    }
}
