// The readout formulas as the UI computed them before Rust took them over (core/fields.ts history).
// Two uses: fields.test.ts checks Rust's values (generated/readout-samples.json) against them, so
// a formula changed on one side only fails a test; and test vehicles (harness `vehicle()`) get
// their `readouts` from them, as the Rust pump would fill them.
import { distanceM } from "../core/fields";
import type { ReadoutValue, VehicleState } from "../core/types";

const GPS_FIX = ["No GPS", "No Fix", "2D", "3D", "DGPS", "RTK Float", "RTK Fixed", "Static", "PPP"];

type Formula = (v: VehicleState) => number | string | null;

export const REFERENCE: Record<string, Formula> = {
  altRel: (v) => v.altRel,
  altMsl: (v) => v.altMsl,
  terrainHeight: (v) => (v.terrain?.stale ? null : (v.terrain?.terrainHeight ?? null)),
  heightAboveTerrain: (v) => (v.terrain?.stale ? null : (v.terrain?.currentHeight ?? null)),
  groundspeed: (v) => v.groundspeed,
  airspeed: (v) => v.airspeed,
  syntheticAirspeed: (v) => v.syntheticAirspeed,
  airspeedSource: (v) => (v.airspeedSource ? { sensor: "AIR", synthetic: "SYN", none: "NO SRC" }[v.airspeedSource] : null),
  climb: (v) => v.climb,
  windSpeed: (v) => v.wind?.speed ?? null,
  windDir: (v) => (v.wind ? Math.round(v.wind.direction) % 360 : null),
  wpDist: (v) => v.wpDist,
  distHome: (v) => (v.home && v.hasPosition ? distanceM(v.lat, v.lon, v.home.lat, v.home.lon) : null),
  // New in Rust (issue #199); the UI never computed them.
  timeInAir: (v) => v.flight?.airS ?? null,
  timeInAirHms: (v) => {
    if (!v.flight) return null;
    const s = Math.max(0, Math.floor(v.flight.airS));
    return `${Math.floor(s / 3600)}:${Math.floor(s / 60) % 60}:${String(s % 60).padStart(2, "0")}`;
  },
  distFlown: (v) => v.flight?.distance ?? null,
  yaw: (v) => (v.yaw + 360) % 360,
  heading: (v) => v.heading,
  roll: (v) => v.roll,
  aoa: (v) => v.aoa,
  ssa: (v) => v.ssa,
  pitch: (v) => v.pitch,
  throttle: (v) => v.throttle,
  currentWp: (v) => v.currentWp,
  navBearing: (v) => v.navBearing,
  targetBearing: (v) => v.targetBearing,
  xtrackError: (v) => v.xtrackError,
  altError: (v) => v.altError,
  aspdError: (v) => v.aspdError,
  batteryVoltage: (v) => v.batteryVoltage,
  batteryCurrent: (v) => (v.batteryCurrent < 0 ? null : v.batteryCurrent),
  batteryRemaining: (v) => (v.batteryRemaining < 0 ? null : v.batteryRemaining),
  gpsFix: (v) => GPS_FIX[v.gpsFix] ?? String(v.gpsFix),
  gpsSats: (v) => v.gpsSats,
  gpsHdop: (v) => v.gpsHdop,
  lat: (v) => (v.hasPosition ? v.lat : null),
  lon: (v) => (v.hasPosition ? v.lon : null),
  modeName: (v) => v.modeName,
  linkQuality: (v) => v.linkQuality,
  packetsLost: (v) => v.packetsLost,
  sysid: (v) => v.sysid,
  terrainPending: (v) => v.terrain?.pending ?? null,
  terrainLoaded: (v) => v.terrain?.loaded ?? null,
};

/** The readouts Rust would send for this vehicle. */
export function referenceReadouts(v: VehicleState): Record<string, ReadoutValue> {
  const out: Record<string, ReadoutValue> = {};
  for (const [id, f] of Object.entries(REFERENCE)) {
    const x = f(v);
    if (x !== null && x !== undefined) out[id] = x;
  }
  return out;
}
