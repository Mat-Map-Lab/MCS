// VEHICLE > Failsafes, the logic: groups built from the parameters present, each firmware's
// failsafe flow (trigger → stages), the rehearsal time line, the live checks and the page status.
import { describe, expect, it } from "vitest";
import { vehicle } from "../test/harness";
import { batteryTripped, ekfOver, failsafeSummary, groups, lanes, liveCheck, rehearsalSpan, stageAt } from "./failsafeFlow";

const getter = (p: Record<string, number>) => (n: string) => p[n];
const label = (n: string, v: number) => `${n}:${v}`;
const lane = (p: Record<string, number>, id: string) => lanes(getter(p), label).find((l) => l.key === id)!;

describe("failsafe groups", () => {
  it("lists only the parameters the vehicle has, and drops empty groups", () => {
    const has = (n: string) => ["FS_THR_ENABLE", "FS_THR_VALUE", "FENCE_TYPE"].includes(n);
    const gs = groups(has);
    expect(gs.map((g) => g.id)).toEqual(["radio", "fence"]);
    expect(gs[0].fields.map((f) => f.name)).toEqual(["FS_THR_ENABLE", "FS_THR_VALUE"]);
    expect(gs[1].fields[0].bits).toBe(true);
  });

  it("the GCS section has the vehicle's GCS id and its enforcement, to trip the GCS failsafe on the bench", () => {
    const has = (n: string) => ["FS_GCS_ENABL", "SYSID_MYGCS", "SYSID_ENFORCE"].includes(n);
    expect(groups(has)[0].fields.map((f) => f.name)).toEqual(["FS_GCS_ENABL", "SYSID_MYGCS", "SYSID_ENFORCE"]);
  });
});

describe("failsafe flow", () => {
  it("Copter: RC after RC_FS_TIMEOUT, GCS after FS_GCS_TIMEOUT, EKF, batteries, fence", () => {
    const p = { FS_THR_ENABLE: 1, FS_THR_VALUE: 975, RC_FS_TIMEOUT: 1, FS_GCS_ENABLE: 0, FS_EKF_ACTION: 1, FS_EKF_THRESH: 0.8, BATT_MONITOR: 4, BATT_LOW_VOLT: 14, BATT_FS_LOW_ACT: 2, BATT_CRT_VOLT: 0, BATT2_MONITOR: 0, FENCE_ENABLE: 1, FENCE_TYPE: 7, FENCE_ACTION: 1 };
    expect(lanes(getter(p), label).map((l) => [l.key, l.on])).toEqual([["radio", true], ["gcs", false], ["ekf", true], ["BATT", true], ["fence", true]]);
    expect(lane(p, "radio")).toMatchObject({ trigger: "No RC, or throttle below 975 µs", stages: [{ when: "after 1 s", action: "FS_THR_ENABLE:1", at: 1 }] });
    expect(lane(p, "BATT").stages).toEqual([{ when: "Low: below 14 V", action: "BATT_FS_LOW_ACT:2" }]);
    expect(lane(p, "fence").stages).toEqual([{ when: "on breach", action: "FENCE_ACTION:1" }]);
  });

  it("Plane: RC goes short then long; GCS only long (ArduPilot docs)", () => {
    const p = { THR_FAILSAFE: 1, THR_FS_VALUE: 950, FS_SHORT_ACTN: 0, FS_SHORT_TIMEOUT: 1.5, FS_LONG_ACTN: 1, FS_LONG_TIMEOUT: 5, FS_GCS_ENABL: 1 };
    const short = { when: "after 1.5 s", action: "FS_SHORT_ACTN:0", at: 1.5 };
    const long = { when: "after 5 s", action: "FS_LONG_ACTN:1", at: 5 };
    expect(lane(p, "radio").stages).toEqual([short, long]);
    expect(lane(p, "gcs").stages).toEqual([long]);
    const { FS_SHORT_TIMEOUT: _, ...noShort } = p; // not in every Plane: RC_FS_TIMEOUT + 0.5 s
    expect(lane({ ...noShort, RC_FS_TIMEOUT: 2 }, "radio").stages[0]).toMatchObject({ when: "after 2.5 s", at: 2.5 });
    expect(lane({ ...p, FS_GCS_ENABL: 3 }, "gcs").note).toBe("Plane: the long stage only (FS_GCS_ENABL:3).");
    expect(lane({ ...p, THR_FAILSAFE: 2 }, "radio").note).toMatch(/no failsafe action/);
  });

  it("Rover: FS_ACTION for both, acted on FS_TIMEOUT after the loss is flagged (Rover-4.6.3 source); Sub: pilot input", () => {
    const rover = { FS_THR_ENABLE: 1, FS_ACTION: 2, FS_TIMEOUT: 1, FS_GCS_ENABLE: 1, FS_GCS_TIMEOUT: 5 };
    expect(lane(rover, "radio").stages).toEqual([{ when: "after 1.5 s", action: "FS_ACTION:2", at: 1.5 }]); // 0.5 s without frames + FS_TIMEOUT
    expect(lane(rover, "gcs").stages).toEqual([{ when: "after 6 s", action: "FS_ACTION:2", at: 6 }]); // FS_GCS_TIMEOUT + FS_TIMEOUT
    expect(lane({ FS_PILOT_INPUT: 1, FS_PILOT_TIMEOUT: 3 }, "radio")).toMatchObject({ title: "Pilot input lost", stages: [{ at: 3 }] });
  });

  it("EKF: two variances above the threshold; action 0 still reports, threshold 0 turns it off", () => {
    expect(lane({ FS_EKF_ACTION: 0, FS_EKF_THRESH: 0.8 }, "ekf")).toMatchObject({ on: true, stages: [{ action: "FS_EKF_ACTION:0" }] });
    expect(lane({ FS_EKF_ACTION: 1, FS_EKF_THRESH: 0 }, "ekf").on).toBe(false);
    const l = lane({ FS_EKF_ACTION: 1, FS_EKF_THRESH: 0.8 }, "ekf");
    const ekf = (compass: number, posHoriz: number, velocity: number) => vehicle({ ekf: { compass, posHoriz, velocity, posVert: 0, terrain: 0, flags: 0 } });
    expect(liveCheck(l, getter({ FS_EKF_THRESH: 0.8 }), ekf(0.9, 0.1, 0.1)).tripped).toBe(false);
    expect(liveCheck(l, getter({ FS_EKF_THRESH: 0.8 }), ekf(0.9, 0.85, 0.1)).tripped).toBe(true);
  });

  it("a fence with no type ticked is a gap", () => {
    expect(lane({ FENCE_ENABLE: 1, FENCE_TYPE: 0, FENCE_ACTION: 1 }, "fence")).toMatchObject({ on: false, note: expect.stringMatching(/no fence type/) });
    expect(lane({ FENCE_ENABLE: 0, FENCE_AUTOENABLE: 1, FENCE_TYPE: 1, FENCE_ACTION: 1 }, "fence").on).toBe(true);
  });

  it("rehearsal: the stage reached t seconds after the link was lost", () => {
    const l = lane({ THR_FAILSAFE: 1, FS_SHORT_ACTN: 0, FS_SHORT_TIMEOUT: 1.5, FS_LONG_ACTN: 1, FS_LONG_TIMEOUT: 20 }, "radio");
    expect([0, 1.5, 19.9, 20].map((t) => stageAt(l, t))).toEqual([-1, 0, 0, 1]);
    expect(rehearsalSpan([l])).toBe(27); // 20 × 1.25 + 2
  });
});

describe("failsafe live checks and status", () => {
  it("throttle below the failsafe value trips the radio lane", () => {
    const p = { FS_THR_ENABLE: 1, FS_THR_VALUE: 975, RCMAP_THROTTLE: 3 };
    const l = lane(p, "radio");
    expect(liveCheck(l, getter(p), vehicle({ rcChannels: [1500, 1500, 1100, 1500] }))).toEqual({ text: "Throttle (ch 3) 1100 µs", tripped: false });
    expect(liveCheck(l, getter(p), vehicle({ rcChannels: [1500, 1500, 900, 1500] })).tripped).toBe(true);
    expect(liveCheck(l, getter(p), vehicle({ rcChannels: [] })).tripped).toBe(null);
  });

  it("Plane trips above THR_FS_VALUE when the throttle channel is reversed; Copter never reverses", () => {
    const plane = { THR_FAILSAFE: 1, THR_FS_VALUE: 2050, FS_SHORT_ACTN: 0, FS_LONG_ACTN: 1, RCMAP_THROTTLE: 3, RC3_REVERSED: 1 };
    const l = lane(plane, "radio");
    expect(l.trigger).toBe("No RC, or throttle above 2050 µs (reversed)");
    expect(liveCheck(l, getter(plane), vehicle({ rcChannels: [0, 0, 2100] })).tripped).toBe(true);
    expect(liveCheck(l, getter(plane), vehicle({ rcChannels: [0, 0, 1500] })).tripped).toBe(false);
    const copter = { FS_THR_ENABLE: 1, FS_THR_VALUE: 975, RCMAP_THROTTLE: 3, RC3_REVERSED: 1 };
    expect(liveCheck(lane(copter, "radio"), getter(copter), vehicle({ rcChannels: [0, 0, 900] })).tripped).toBe(true);
  });

  it("GCS: MCS can't tell whether the vehicle hears it", () => {
    const p = { FS_GCS_ENABLE: 1 };
    expect(liveCheck(lane(p, "gcs"), getter(p), vehicle()).tripped).toBe(null);
  });

  it("GCS: tripped when the vehicle counts another GCS id's heartbeats, or reports its failsafe on", () => {
    const msg = (text: string, sysid = 1) => ({ sysid, text, source: "vehicle" });
    const check = (p: Record<string, number>, gcsId: number, messages: { sysid: number; text: string; source: string }[] = []) =>
      liveCheck(lane(p, "gcs"), getter(p), vehicle(), { gcsId, messages });
    const p = { FS_GCS_ENABLE: 1, SYSID_MYGCS: 255 };
    expect(check(p, 255).tripped).toBe(null);
    expect(check(p, 254)).toEqual({ text: "The vehicle only counts GCS 255's heartbeats (SYSID_MYGCS); MCS sends as 254", tripped: true });
    expect(check({ ...p, MAV_GCS_SYSID: 254 }, 254).tripped).toBe(null);
    expect(check({ ...p, MAV_GCS_SYSID_HI: 255 }, 254).tripped).toBe(null); // a range: no verdict from the id
    for (const t of ["GCS Failsafe On: RTL", "GCS Failsafe On: switched to RTL", "GCS Failsafe", "GCS Failsafe - Disarming", "GCS + Battery Failsafe - Continuing Landing", "MYGCS: heartbeat lost"]) {
      expect(check(p, 255, [msg(t)]).tripped, t).toBe(true);
    }
    // The newest of on / cleared wins; another vehicle's messages and MCS's own don't count.
    expect(check(p, 255, [msg("GCS Failsafe Cleared"), msg("GCS Failsafe On: RTL")])).toEqual({ text: "MCS heard the vehicle 0.1 s ago; the vehicle cleared its GCS failsafe", tripped: null });
    expect(check(p, 255, [msg("GCS Failsafe Off"), msg("GCS Failsafe On: RTL")]).tripped).toBe(null); // Plane 4.5
    expect(check(p, 255, [msg("PreArm: RC not calibrated"), msg("GCS Failsafe On: RTL")]).tripped).toBe(true);
    expect(check(p, 255, [msg("GCS Failsafe On: RTL", 2)]).tripped).toBe(null);
    expect(check(p, 255, [{ sysid: 1, text: "GCS Failsafe", source: "gcs" }]).tripped).toBe(null);
  });

  it("EKF follows Copter's ekf_over_threshold, including velocity alone at 2× without optical flow", () => {
    expect(ekfOver(0.1, 1.7, 0.1, 0.8, undefined)).toBe(true); // velocity counts twice, no flow sensor
    expect(ekfOver(0.1, 1.7, 0.1, 0.8, 5)).toBe(null); // a flow sensor: depends on its health
    expect(ekfOver(0.9, 0.1, 0.9, 0.8, undefined)).toBe(true); // position + one vote
    expect(ekfOver(0.1, 0.1, 0.9, 0.8, undefined)).toBe(false); // position alone doesn't
    expect(ekfOver(0.9, 0.9, 0.1, 0.8, 5)).toBe(true);
    expect(ekfOver(0.9, 0.9, 0.1, 0, undefined)).toBe(false); // threshold 0: off
  });

  it("battery: every configured voltage and capacity level, unknown without a capacity count", () => {
    const g = getter({ BATT_LOW_VOLT: 0, BATT_CRT_VOLT: 13.2, BATT_LOW_MAH: 1000, BATT_CAPACITY: 5000 });
    expect(batteryTripped("BATT", g, { voltage: 12, consumed: null })).toBe(true); // critical only
    expect(batteryTripped("BATT", g, { voltage: 16, consumed: 4200 * 3.6 })).toBe(true); // 800 mAh left
    expect(batteryTripped("BATT", g, { voltage: 16, consumed: 1000 * 3.6 })).toBe(false);
    expect(batteryTripped("BATT", g, { voltage: 16, consumed: null })).toBe(null);
  });

  it("the page list warns when the radio or battery failsafe is off", () => {
    expect(failsafeSummary(getter({ FS_THR_ENABLE: 1, BATT_MONITOR: 0 }))).toEqual({ level: "warn", text: "Off: Battery monitor" });
    expect(failsafeSummary(getter({ FS_THR_ENABLE: 1, BATT_MONITOR: 4, BATT_LOW_VOLT: 14, BATT2_MONITOR: 0 }))).toEqual({ level: "ok", text: "2 on" });
    expect(failsafeSummary(getter({ FS_THR_ENABLE: 0, FS_GCS_ENABLE: 1 }))).toEqual({ level: "warn", text: "Off: Radio lost" });
    expect(failsafeSummary(getter({ FS_THR_ENABLE: 1, FS_GCS_ENABLE: 0 }))).toEqual({ level: "ok", text: "1 on" });
    expect(failsafeSummary(getter({}))).toBe(null);
  });
});
