// What the vehicle's parameters say about joystick control, for the Joystick panel and before
// turning it on (an "error" refuses). From ArduPilot's parameter docs (apm.pdef.xml, Rover / Sub
// 4.7) and ardupilot.org/copter/docs/common-joystick.html:
// - RC_OVERRIDE_TIME: "Timeout after which RC overrides will no longer be used, and RC input will
//   resume, 0 will disable RC overrides, -1 will never timeout" (default 3 s).
// - RC_OPTIONS bit 1: "Ignore MAVLink Overrides".
// - MAV_GCS_SYSID (older SYSID_MYGCS): "what MAVLink source system IDs are accepted for GCS
//   failsafe handling, RC overrides and manual control" (Mission Planner and MCS: 255).
// - The flight-mode channel (FLTMODE_CH, Rover MODE_CH) must not be on the joystick.
// - ArduSub FS_PILOT_INPUT: action when no pilot input arrives for FS_PILOT_TIMEOUT s
//   (0 Disabled, 1 Warn Only, 2 Disarm).
import { t } from "@lingui/core/macro";
import { savedGcsSysid } from "../core/gcsSysid";
import type { JoystickConfig, JoystickPreset } from "../core/types";
import { MODE_CHANNEL_PARAM, channelsOf } from "./joystick";

export type CheckLevel = "error" | "warn" | "ok";
export interface Check {
  level: CheckLevel;
  text: string;
}

export function vehicleChecks(p: JoystickPreset, c: JoystickConfig, get: (name: string) => number | undefined, gcsId = savedGcsSysid()): { problems: Check[] } {
  const out: Check[] = [];
  const gcsParam = get("MAV_GCS_SYSID") !== undefined ? "MAV_GCS_SYSID" : "SYSID_MYGCS";
  const vehicleGcs = get(gcsParam);
  // Newer firmware may take a range of ids (MAV_GCS_SYSID_HI): no verdict from the id then
  // (as the GCS failsafe check, failsafeFlow.ts).
  if (vehicleGcs !== undefined && get("MAV_GCS_SYSID_HI") === undefined && vehicleGcs !== gcsId) {
    out.push({
      level: "error",
      text: t`The vehicle takes sticks only from ground station ${vehicleGcs} (${gcsParam}); MCS is ${gcsId} (SETTINGS > General > This GCS ID).`,
    });
  }
  if (p === "sub") {
    const fs = get("FS_PILOT_INPUT");
    const timeout = get("FS_PILOT_TIMEOUT") ?? "?";
    if (fs === 0)
      out.push({
        level: "warn",
        text: t`Pilot input failsafe is off (FS_PILOT_INPUT 0): if MCS stops sending, the thrusters stop but the vehicle does nothing else.`,
      });
    else if (fs !== undefined)
      out.push({
        level: "ok",
        text:
          fs === 1
            ? t`If the sticks stop arriving for ${timeout} s (FS_PILOT_TIMEOUT), the vehicle warns only (FS_PILOT_INPUT).`
            : fs === 2
              ? t`If the sticks stop arriving for ${timeout} s (FS_PILOT_TIMEOUT), the vehicle disarms (FS_PILOT_INPUT).`
              : t`If the sticks stop arriving for ${timeout} s (FS_PILOT_TIMEOUT), the vehicle does action ${fs} (FS_PILOT_INPUT).`,
      });
    return { problems: out };
  }
  const time = get("RC_OVERRIDE_TIME");
  if (time === 0) out.push({ level: "error", text: t`The vehicle ignores RC overrides: RC_OVERRIDE_TIME is 0.` });
  else if (time !== undefined && time < 0) {
    out.push({
      level: "warn",
      text: t`RC_OVERRIDE_TIME is -1: overrides never time out. If the link drops, the vehicle keeps the last stick positions until it comes back.`,
    });
  } else if (time !== undefined) {
    out.push({
      level: "ok",
      text: t`If MCS stops sending, the vehicle goes back to its RC radio after ${time} s (RC_OVERRIDE_TIME); MCS hands the channels back at once when it can.`,
    });
  }
  const opts = get("RC_OPTIONS");
  if (opts !== undefined && (opts & 2) !== 0)
    out.push({ level: "error", text: t`The vehicle ignores RC overrides: RC_OPTIONS has "Ignore MAVLink Overrides" (bit 1).` });
  const modeParam = MODE_CHANNEL_PARAM[p];
  const modeCh = modeParam ? get(modeParam) : undefined;
  if (modeParam && modeCh !== undefined && channelsOf(c).includes(modeCh)) {
    out.push({ level: "error", text: t`Channel ${modeCh} is the flight mode channel (${modeParam}): take it off the joystick and use a mode button instead.` });
  }
  return { problems: out };
}
