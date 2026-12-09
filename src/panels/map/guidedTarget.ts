// Where each vehicle was sent with "Fly To Here" / "Fly To Here Alt" (its guided target), for the
// DATA map's green pin and loiter circle. Kept while the vehicle stays in Guided: dropped when it
// leaves Guided (a new mode means a new target), disconnects or is gone. A new point replaces it.
import { findParam } from "../../vehicle/paramStore";
import { createStore } from "../../core/store";
import { LOITER_RADIUS_PARAMS, type LoiterDirection } from "../../mission/radii";
import { snapshotStore } from "../../core/telemetry";
import type { VehicleState } from "../../core/types";

export interface GuidedTarget {
  sysid: number;
  lat: number;
  lon: number;
  /** Meters in `frame` (3 relative to home, 0 AMSL, 10 above terrain). */
  alt: number;
  frame: number;
  /** The vehicle's Guided mode number (from Rust's fly_to). */
  mode: number;
  /** The vehicle has been seen in Guided since the point was sent. */
  seen: boolean;
  /** When the point was sent (ms, `Date.now()`). */
  at: number;
}

/** Guided targets by system id. */
export const guidedTargetStore = createStore<ReadonlyMap<number, GuidedTarget>>(new Map());

/** A telemetry snapshot can still show the old mode for a moment after the point is accepted:
 *  a target not yet seen in Guided is kept this long. */
export const GUIDED_SEEN_GRACE_MS = 5000;

/** The targets still valid for these vehicles (the same map when nothing changed). */
export function pruneGuidedTargets(
  targets: ReadonlyMap<number, GuidedTarget>,
  vehicles: readonly VehicleState[],
  now: number,
): ReadonlyMap<number, GuidedTarget> {
  let out: Map<number, GuidedTarget> | null = null;
  const edit = () => (out ??= new Map(targets));
  for (const [sysid, t] of targets) {
    const v = vehicles.find((x) => x.sysid === sysid);
    if (!v || !v.connected) edit().delete(sysid);
    else if (v.modeNum === t.mode) {
      if (!t.seen) edit().set(sysid, { ...t, seen: true });
    } else if (t.seen || now - t.at > GUIDED_SEEN_GRACE_MS) edit().delete(sysid);
  }
  return out ?? targets;
}

/** The circle the vehicle flies around its guided target: its loiter radius parameter, in meters
 *  (positive; a negative value only means anticlockwise). Null when not known (the parameters
 *  weren't read) or the vehicle has none (Copter hovers over the point). */
export function guidedLoiterRadius(sysid: number): number | null {
  const p = findParam(sysid, LOITER_RADIUS_PARAMS);
  const r = p ? Math.abs(p.value) : 0;
  return r > 0 && Number.isFinite(r) ? r : null;
}

/** Which way a plane circles its guided target (the sign of WP_LOITER_RAD). Null for rovers
 *  (LOIT_RADIUS: they hold inside the circle rather than fly around it) and when not known. */
export function guidedLoiterDirection(sysid: number): LoiterDirection | null {
  const p = findParam(sysid, ["WP_LOITER_RAD"]);
  return p && p.value !== 0 && Number.isFinite(p.value) ? (p.value < 0 ? "ccw" : "cw") : null;
}

let unsubSnapshot: (() => void) | null = null;

function prune() {
  const cur = guidedTargetStore.get();
  const next = pruneGuidedTargets(cur, snapshotStore.get().vehicles, Date.now());
  if (next !== cur) guidedTargetStore.set(next);
  // Follow the telemetry only while there is a target to check.
  if (next.size === 0 && unsubSnapshot) {
    unsubSnapshot();
    unsubSnapshot = null;
  }
}

/** The vehicle accepted a guided target (it is in Guided mode `mode`). */
export function setGuidedTarget(t: Omit<GuidedTarget, "seen" | "at">) {
  unsubSnapshot ??= snapshotStore.subscribe(prune); // before notifying the maps
  const next = new Map(guidedTargetStore.get());
  next.set(t.sysid, { ...t, seen: false, at: Date.now() });
  guidedTargetStore.set(next);
}
