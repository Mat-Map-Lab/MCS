// VEHICLE > Compass, the logic: ArduPilot's compasses from its parameters (in priority order),
// what each device id says (bus, address, chip: sensorIds.ts), and how good a calibration result is.
import { t } from "@lingui/core/macro";
import type { MagCalStatus } from "../core/types";

export { decodeDeviceId, describeCompass, type DeviceId } from "./sensorIds";

/** Parameter name of compass slot `n` (1-3) for a per-compass setting: suffix "" for 1. */
export const slotName = (base: string, n: number, alt?: string) => (n === 1 ? base : `${alt ?? base}${n}`);

export interface CompassSlot {
  /** Priority slot, 1-3 (the calibration's compass number is n - 1). */
  n: number;
  /** Device id in this slot (0 = empty). */
  devId: number;
  /** The priority parameter for the slot (ArduPilot 4.1+), else null (older: by detection order). */
  prioParam: string | null;
  /** Found at boot (its id is among the detected ones); null when unknown. */
  detected: boolean | null;
  names: { use: string; external: string; orient: string; ofs: [string, string, string] };
}

/** The compass slots the parameters describe, in priority order. Empty slots are left out. */
export function compassSlots(get: (name: string) => number | undefined): CompassSlot[] {
  const detectedIds = [1, 2, 3, 4, 5, 6, 7, 8]
    .map((n) => get(n === 1 ? "COMPASS_DEV_ID" : `COMPASS_DEV_ID${n}`))
    .filter((v): v is number => v !== undefined && v !== 0);
  const hasPrio = get("COMPASS_PRIO1_ID") !== undefined;
  const out: CompassSlot[] = [];
  for (let n = 1; n <= 3; n++) {
    const prioParam = hasPrio ? `COMPASS_PRIO${n}_ID` : null;
    const devId = (prioParam ? get(prioParam) : get(slotName("COMPASS_DEV_ID", n))) ?? 0;
    if (!devId) continue;
    const ofs = (a: string) => (n === 1 ? `COMPASS_OFS_${a}` : `COMPASS_OFS${n}_${a}`);
    out.push({
      n,
      devId,
      prioParam,
      detected: prioParam ? detectedIds.includes(devId) : null,
      names: {
        use: slotName("COMPASS_USE", n),
        external: n === 1 ? "COMPASS_EXTERNAL" : `COMPASS_EXTERN${n}`,
        orient: slotName("COMPASS_ORIENT", n),
        ofs: [ofs("X"), ofs("Y"), ofs("Z")],
      },
    });
  }
  return out;
}

/** Compasses found at boot that have no priority slot (ArduPilot uses three at most). */
export function unusedCompasses(get: (name: string) => number | undefined, slots: CompassSlot[]): number[] {
  if (get("COMPASS_PRIO1_ID") === undefined) return [];
  const used = new Set(slots.map((s) => s.devId));
  return [1, 2, 3, 4, 5, 6, 7, 8].map((n) => get(n === 1 ? "COMPASS_DEV_ID" : `COMPASS_DEV_ID${n}`) ?? 0).filter((id) => id !== 0 && !used.has(id));
}

/** Offsets larger than this (milligauss, any axis) suggest metal or wiring near the compass. */
export const LARGE_OFFSET = 600;

/** Earth's field is about 250-650 mG; outside this the compass or its surroundings look wrong. */
export const FIELD_OK_MG: [number, number] = [200, 800];

export const STATUS_TEXT: Record<MagCalStatus, string> = {
  get notStarted() {
    return t`Not started`;
  },
  get waitingToStart() {
    return t`Waiting to start`;
  },
  get runningStepOne() {
    return t`Collecting (step 1)`;
  },
  get runningStepTwo() {
    return t`Collecting (step 2)`;
  },
  get success() {
    return t({ message: "Done", context: "compass calibration status" });
  },
  get failed() {
    return t({ message: "Failed", context: "compass calibration status" });
  },
  get failedOrientation() {
    return t`Failed: orientation (COMPASS_ORIENT looks wrong)`;
  },
  get failedRadius() {
    return t`Failed: field strength far from expected here`;
  },
  get failedOffsets() {
    return t`Failed: offsets too large (interference)`;
  },
  get failedDiagScaling() {
    return t`Failed: scaling out of range`;
  },
  get failedResidualsHigh() {
    return t`Failed: fit too poor (interference, or not turned enough)`;
  },
};

export const isRunning = (s: MagCalStatus) => s === "waitingToStart" || s === "runningStepOne" || s === "runningStepTwo";
export const isFailed = (s: MagCalStatus) => s.startsWith("failed");

/** Fitness against the autopilot's limit (COMPASS_CAL_FIT): good below half of it. */
export function fitnessLevel(fitness: number, limit: number | undefined): "good" | "ok" | "bad" {
  const lim = limit && limit > 0 ? limit : 16;
  return fitness <= lim / 2 ? "good" : fitness <= lim ? "ok" : "bad";
}

/** How many of the 80 sphere sections have samples. */
export const sectionsFilled = (sections: number[]) => sections.reduce((n, b) => n + popcount(b), 0);
const popcount = (b: number) => {
  let n = 0;
  for (let x = b & 0xff; x; x >>= 1) n += x & 1;
  return n;
};
