// VEHICLE > Preflight check, the logic: what its line in the page list says, and which setup
// page fixes a pre-arm failure. The messages and their fixes are from ArduPilot's documentation,
// https://ardupilot.org/copter/docs/common-prearm-safety-checks.html (read 2026-12-17). One whose
// fix isn't a setting (wait for GPS, turn the transmitter on, reboot, replace hardware) has no page.
import { t } from "@lingui/core/macro";
import type { VehicleState } from "../core/types";
import type { PageStatus } from "./setupStatus";

/** First match wins. The pages are ids in shell/VehicleView.tsx. */
const FIXES: [RegExp, string | null][] = [
  [/requires reboot|^accels? not healthy/i, null],
  [/^(3D )?accels?\b/i, "accel"],
  [/^compass|^check mag field|^EKF compass variance/i, "compass"],
  [/SERVO\w*_FUNCTION|^SERVO\w+_(MIN|MAX|TRIM)/, "servo"],
  [/^(roll|pitch|yaw|throttle) (\(RC\w+\)|radio)|^RC (not calibrated|calibrating)|^RC\w+_(MIN|MAX|TRIM)|^mode channel and RC|^duplicate aux/i, "radio"],
  [/^(radio|GCS) failsafe|^throttle below failsafe|FENCE_|^fences enabled/i, "failsafes"],
  [/^battery/i, "battery"],
  [/^DroneCAN/i, "dronecan"],
  [/^bad parameter|^motors: (MOT_|check )|^invalid MultiCopter/i, "params"],
];

/** The setup page where a pre-arm failure (without its "PreArm:") is fixed, or null. */
export const pageFixing = (failure: string): string | null => FIXES.find(([re]) => re.test(failure))?.[1] ?? null;

/** Preflight check's own status: how many of the setup pages warn, plus failing pre-arm checks. */
export function preflightStatus(pages: (PageStatus | null)[], v: VehicleState | null): PageStatus | null {
  const checks = v?.connected && !v.armed ? v.prearmOk : null;
  const n = pages.filter((s) => s?.level === "warn").length + (checks === false ? 1 : 0);
  if (n) return { level: "warn", text: t({ message: `${n} to check`, comment: "VEHICLE page list: how many setup pages or checks need a look" }) };
  // Checks that didn't run count as passing in prearmOk: not a reason to say they pass.
  if (checks && !v?.prearmEnabled) return { level: "off", text: t`Pre-arm checks not run` };
  return checks ? { level: "ok", text: t`Pre-arm checks pass` } : null;
}
