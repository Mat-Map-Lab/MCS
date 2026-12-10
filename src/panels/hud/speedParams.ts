// The vehicle parameters behind the speed tape's color bands (tapeStyle.ts): from the full list
// when it was read, else each is read by name, once per connection (never the full list:
// .agents/skills/mcs-params/SKILL.md).
import { subscribeSetting } from "../../core/settings";
import { linkStore, vehicleStore } from "../../core/telemetry";
import type { Firmware } from "../../core/types";
import { autopilotParamValue, readParamsByName, singleParamStore } from "../../vehicle/paramStore";
import { DEFAULT_SPEED_BANDS, LIMITS, type LimitSpeeds, SPEED_BANDS_KEY, getSpeedBands } from "./tapeStyle";

/** One airspeed parameter under its names: the current one first (what settings keep), then
 *  ArduPlane 4.4 and before (4.5 renamed them, and the cruise speed went from cm/s to m/s), then
 *  PX4. AIRSPEED_STALL is newer than the rename: 4.4 and 4.5 have no such parameter. */
const FAMILIES: { name: string; old?: string; oldScale?: number; px4?: string }[] = [
  { name: "AIRSPEED_STALL", px4: "FW_AIRSPD_STALL" },
  { name: "AIRSPEED_MIN", old: "ARSPD_FBW_MIN", px4: "FW_AIRSPD_MIN" },
  { name: "AIRSPEED_MAX", old: "ARSPD_FBW_MAX", px4: "FW_AIRSPD_MAX" },
  { name: "AIRSPEED_CRUISE", old: "TRIM_ARSPD_CM", oldScale: 0.01, px4: "FW_AIRSPD_TRIM" },
];
const familyOf = (name: string) => FAMILIES.find((f) => f.name === name || f.old === name || f.px4 === name);

/** A parameter's current name ("ARSPD_FBW_MIN" → "AIRSPEED_MIN"), so a choice made with one
 *  firmware works on the others. */
export const currentName = (name: string) => familyOf(name)?.name ?? name;

/** One of the airspeed parameters above, under any of its names. */
export const isKnownAirspeed = (name: string) => familyOf(name) !== undefined;

/** The names to look for, in order, on this firmware (unknown: all of them), and what makes
 *  each m/s. */
function namesFor(param: string, firmware: Firmware | undefined): { name: string; scale: number }[] {
  const f = familyOf(param);
  if (!f) return [{ name: param, scale: 1 }];
  const out = firmware === "Px4" ? [] : [{ name: f.name, scale: 1 }];
  if (f.old && firmware !== "Px4") out.push({ name: f.old, scale: f.oldScale ?? 1 });
  if (f.px4 && (firmware === "Px4" || firmware === undefined)) out.push({ name: f.px4, scale: 1 });
  return out;
}

/** A limit's parameter on the shown vehicle: the name it has there and its speed in m/s. */
export function speedParam(param: string): { name: string; speed: number } | undefined {
  for (const { name, scale } of namesFor(param, vehicleStore.get()?.firmware)) {
    const value = autopilotParamValue(name);
    if (value !== undefined) return { name, speed: value * scale };
  }
  return undefined;
}

/** The limits' speeds now. `sample` (the layout editor's made-up plane): an example speed for a
 *  parameter that isn't known, so the bands can be seen without a vehicle. */
export function limitSpeeds(sample = false): LimitSpeeds {
  const { limits } = getSpeedBands();
  const out = {} as LimitSpeeds;
  for (const k of LIMITS) {
    const l = limits[k];
    const v = l.from === "value" ? l.value : (speedParam(l.param)?.speed ?? (sample ? DEFAULT_SPEED_BANDS.limits[k].value : undefined));
    out[k] = v !== undefined && Number.isFinite(v) && v > 0 ? v : null;
  }
  return out;
}

let started = false;
/** Read the parameters the bands use from each plane shown, unless already known. */
export function startSpeedParamReads() {
  if (started) return;
  started = true;
  let sysid: number | null = null;
  let link = linkStore.get().link;
  let tried = new Set<string>();
  let busy = false;
  const check = async () => {
    const v = vehicleStore.get();
    if (!v?.connected) {
      sysid = null;
      return;
    }
    if (busy || !["plane", "vtol"].includes(v.vehicleClass)) return;
    // Another vehicle or link, or the values were dropped (disconnected): start over.
    if (sysid !== v.sysid || link !== linkStore.get().link || (tried.size > 0 && singleParamStore.get().sysid !== v.sysid)) {
      sysid = v.sysid;
      link = linkStore.get().link;
      tried = new Set();
    }
    busy = true;
    try {
      const { limits, show } = getSpeedBands();
      if (!Object.values(show).some(Boolean)) return;
      for (const k of LIMITS) {
        if (limits[k].from !== "param") continue;
        for (const { name } of namesFor(limits[k].param, v.firmware)) {
          if (speedParam(limits[k].param)) break;
          if (tried.has(name)) continue;
          tried.add(name);
          await readParamsByName(v.sysid, [name]);
          if (vehicleStore.get()?.sysid !== v.sysid) return;
        }
      }
    } finally {
      busy = false;
    }
  };
  const run = () => void check().catch(() => {});
  vehicleStore.subscribe(run);
  subscribeSetting(SPEED_BANDS_KEY, run);
  run();
}
