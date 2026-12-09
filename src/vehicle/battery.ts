// VEHICLE > Battery Monitor, the logic: ArduPilot's battery monitors (BATT_*, BATT2_* … BATTG_*),
// the calibration sums (voltage multiplier and amps per volt from a measured value), and the
// cell count shown beside the voltages.
import type { Battery, VehicleState } from "../core/types";

/** Parameter prefixes of monitors 1-16, in instance order (BATTERY_STATUS id = index). */
export const BATT_PREFIXES = ["BATT", ...[2, 3, 4, 5, 6, 7, 8, 9].map((n) => `BATT${n}`), ..."ABCDEFG".split("").map((c) => `BATT${c}`)];

export interface Monitor {
  /** Instance from 0 (BATTERY_STATUS id). */
  index: number;
  prefix: string;
  /** BATTn_MONITOR (0 = off). */
  type: number;
}

/** The monitors this vehicle has parameters for. */
export function monitors(get: (name: string) => number | undefined): Monitor[] {
  return BATT_PREFIXES.flatMap((prefix, index) => {
    const type = get(`${prefix}_MONITOR`);
    return type === undefined ? [] : [{ index, prefix, type }];
  });
}

/** The amps-per-volt parameter: BATT_AMP_PERVLT (ArduPilot 4.0+), BATT_AMP_PERVOLT before. */
export const ampPerVoltName = (prefix: string, has: (name: string) => boolean) => (has(`${prefix}_AMP_PERVOLT`) && !has(`${prefix}_AMP_PERVLT`) ? `${prefix}_AMP_PERVOLT` : `${prefix}_AMP_PERVLT`);

/** A monitor's reading: its BATTERY_STATUS, else (monitor 1) SYS_STATUS's battery. */
export function reading(v: VehicleState | null | undefined, index: number): Battery | null {
  if (!v) return null;
  const b = v.batteries.find((x) => x.id === index);
  if (b) return b;
  if (index !== 0 || v.batteryVoltage <= 0) return null;
  return {
    id: 0,
    voltage: v.batteryVoltage,
    cells: [],
    current: v.batteryCurrent >= 0 ? v.batteryCurrent : null,
    consumed: null,
    remaining: v.batteryRemaining >= 0 ? v.batteryRemaining : null,
    temperature: null,
  };
}

/** mAh from coulombs (Battery.consumed). */
export const toMah = (coulombs: number) => coulombs / 3.6;

/**
 * A scale factor corrected by a measurement: the autopilot reports `reported` with `factor`, a
 * meter (or charger) says `measured`, so the factor that reports it right is factor × measured /
 * reported. Works for BATT_VOLT_MULT (volts) and BATT_AMP_PERVLT (amps, or mAh used vs mAh
 * charged back): both are linear in the reading (the current's offset is subtracted before
 * scaling). Null when the reading is too small to scale from.
 */
export function corrected(factor: number, reported: number, measured: number, minReported: number): number | null {
  if (!Number.isFinite(factor) || !Number.isFinite(measured) || !(reported >= minReported) || !(measured > 0)) return null;
  return factor * (measured / reported);
}

/** Smallest readings worth calibrating from (scaling a tiny one magnifies its noise). */
export const MIN_VOLTS = 1;
export const MIN_AMPS = 0.5;
export const MIN_MAH = 50;

/** A LiPo / Li-ion cell, volts: what the cell-count guess assumes. */
const CELL_FULL = 4.35;
const CELL_EMPTY = 3.0;

/** Cell count from a pack voltage: the count whose per-cell voltage is plausible, preferring a
 *  charged pack (null when none fits). */
export function guessCells(volts: number): number | null {
  if (!(volts > CELL_EMPTY * 0.9)) return null;
  for (let n = Math.max(1, Math.ceil(volts / CELL_FULL)); n <= 24; n++) {
    const per = volts / n;
    if (per <= CELL_FULL && per >= CELL_EMPTY) return n;
  }
  return null;
}

export const CELLS_KEY = "setup.battery.cells.v1";
