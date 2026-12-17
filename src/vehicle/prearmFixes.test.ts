// Which setup page a pre-arm failure links to (messages as ArduPilot's documentation lists them),
// and what Preflight check's line in the page list says.
import { describe, expect, it } from "vitest";
import { vehicle } from "../test/harness";
import { pageFixing, preflightStatus } from "./prearmFixes";

describe("the page that fixes a pre-arm failure", () => {
  it.each([
    ["3D Accel calibration needed", "accel"],
    ["Accels inconsistent", "accel"],
    ["Compass not calibrated", "compass"],
    ["Check mag field (xy diff:900>875)", "compass"],
    ["RC not calibrated", "radio"],
    ["Pitch (RC2) is not neutral", "radio"],
    ["Roll radio max too low", "radio"],
    ["RC3_MIN is greater than RC3_TRIM", "radio"],
    ["SERVO5_MAX is less than SERVO5_TRIM", "servo"],
    ["Motors: no SERVOx_FUNCTION set to Motor1", "servo"],
    ["Radio failsafe on", "failsafes"],
    ["FENCE_ALT_MAX < FENCE_ALT_MIN", "failsafes"],
    ["Battery below minimum arming voltage", "battery"],
    ["DroneCAN: Node 10 unhealthy!", "dronecan"],
    ["Motors: Check frame class and type", "params"],
    ["Bad parameter: ATC_ANG_PIT_P must be > 0", "params"],
  ])("%s: %s", (text, page) => expect(pageFixing(text)).toBe(page));

  it.each([
    "Accels calibrated requires reboot",
    "Compass calibrated requires reboot",
    "Accels not healthy",
    "AHRS: waiting for home",
    "Fence requires position",
    "GPS positions differ by 60m",
    "Logging failed",
    "RC not found",
  ])("none for one no setting fixes: %s", (text) => expect(pageFixing(text)).toBeNull());
});

describe("Preflight check's status", () => {
  const ok = { level: "ok", text: "Calibrated" } as const;
  const warn = { level: "warn", text: "Not calibrated" } as const;

  it("counts the pages that warn and failing pre-arm checks", () => {
    expect(preflightStatus([ok, warn, null], vehicle({ connected: true, armed: false, prearmOk: false }))).toEqual({ level: "warn", text: "2 to check" });
    expect(preflightStatus([warn], null)).toEqual({ level: "warn", text: "1 to check" });
  });

  it("doesn't call checks that never ran a pass", () => {
    expect(preflightStatus([ok], vehicle({ connected: true, armed: false, prearmOk: true, prearmEnabled: false }))?.level).toBe("off");
  });

  it("is good only when the vehicle says its checks pass, never just for want of data", () => {
    expect(preflightStatus([ok], vehicle({ connected: true, armed: false, prearmOk: true }))?.level).toBe("ok");
    expect(preflightStatus([ok], vehicle({ connected: true, armed: false, prearmOk: null }))).toBeNull();
    expect(preflightStatus([ok], vehicle({ connected: false, prearmOk: true }))).toBeNull();
    expect(preflightStatus([null], null)).toBeNull();
  });
});
