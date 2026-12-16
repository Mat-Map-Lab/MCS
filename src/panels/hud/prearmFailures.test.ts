// The Pre-arm checks panel lists what the vehicle reported recently: a failure the vehicle stopped
// reporting drops out after PREARM_WINDOW_MS (#177), repeats of one kind show once.
import { describe, expect, it } from "vitest";
import type { LogMessage } from "../../core/telemetry";
import { PREARM_WINDOW_MS, recentPrearmFailures } from "./HudPopups";

let id = 0;
const msg = (text: string, time: number, extra: Partial<LogMessage> = {}): LogMessage => ({
  id: id++,
  time,
  sysid: 1,
  severity: 2,
  text,
  source: "vehicle",
  ...extra,
});

describe("recent pre-arm failures", () => {
  const now = 1_000_000;

  it("drops a failure the vehicle stopped reporting", () => {
    const messages = [
      msg("PreArm: Throttle below failsafe", now - 2_000),
      msg("PreArm: 3D Accel calibration needed", now - PREARM_WINDOW_MS - 1),
    ];
    expect(recentPrearmFailures(messages, 1, now).map((f) => f.text)).toEqual(["Throttle below failsafe"]);
  });

  it("keeps one failure re-reported by each re-check", () => {
    expect(PREARM_WINDOW_MS).toBeLessThanOrEqual(15_000);
    const messages = [0, 5_000, 10_000].map((ago) => msg("PreArm: 3D Accel calibration needed", now - ago));
    expect(recentPrearmFailures(messages, 1, now)).toEqual([{ text: "3D Accel calibration needed", time: now }]);
  });

  it("shows the latest of a kind and ignores other vehicles and MCS's own lines", () => {
    const messages = [
      msg("PreArm: heater temp low (35.1 < 40)", now - 1_000),
      msg("PreArm: Compass 2 not calibrated", now - 1_500, { sysid: 2 }),
      msg("PreArm: from MCS", now - 1_600, { source: "gcs" }),
      msg("PreArm: heater temp low (33.8 < 40)", now - 6_000),
    ];
    expect(recentPrearmFailures(messages, 1, now).map((f) => f.text)).toEqual(["heater temp low (35.1 < 40)"]);
  });
});
