// The Flight Map centers once on the selected vehicle's first position (it may have none yet
// when it connects), and again after every vehicle has gone and one comes back. A jump made by
// the user (Jump to…) cancels that pending centering: the map stays where they sent it. Empty
// telemetry snapshots before any vehicle connects don't bring it back (the pump repeats them).

export interface FirstFix {
  /** A telemetry snapshot with `vehicles` vehicles arrived. */
  snapshot(vehicles: number): void;
  /** The user moved the map on purpose: don't center on the next first position. */
  cancel(): void;
  /** The selected vehicle has a position: center on it now? (true once per arming) */
  take(): boolean;
  /** Whether a first position would center the map now. */
  readonly pending: boolean;
}

export function firstFixTracker(): FirstFix {
  let pending = true;
  let hadVehicles = false;
  return {
    snapshot(vehicles) {
      // Re-armed only when the last vehicle goes, not by every empty snapshot.
      if (vehicles === 0 && hadVehicles) pending = true;
      hadVehicles = vehicles > 0;
    },
    cancel() {
      pending = false;
    },
    take() {
      const was = pending;
      pending = false;
      return was;
    },
    get pending() {
      return pending;
    },
  };
}

const perMap = new WeakMap<object, FirstFix>();

/** The tracker of one map, kept while the map lives: a map switching modes (Plan, then Flight
 *  again) has already centered once and must not jump back to the vehicle. */
export function firstFixFor(map: object): FirstFix {
  let t = perMap.get(map);
  if (!t) perMap.set(map, (t = firstFixTracker()));
  return t;
}
