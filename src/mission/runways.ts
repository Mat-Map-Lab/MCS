// The plan's runways (PlanState.runways): each a line drawn from the threshold landed over to the
// far end, with its approach, the centerline extended out from the threshold. A mission waypoint can
// be held on the approach (planStore.ts `holdOnApproach`): a lock the solver keeps with the others,
// so it slides along the centerline when dragged and goes with the runway when that is moved,
// turned or reversed. Kept in the plan (.mission), never sent to the vehicle.
import { createStore } from "../core/store";
import type { Runway } from "../core/types";
import { freeId } from "./gcsEdit";
import { wrapLon } from "./greatCircle";
import { type PlanItem, canHold, planStore, putRunway } from "./planStore";
import { onCenterline, pointFrom, reversed, runwayLength } from "./runwayGeo";

export const getRunways = (): Runway[] => planStore.get().runways ?? [];
export const getRunway = (id: number) => getRunways().find((r) => r.id === id);

/** The runway being drawn: its landing threshold, until the next click puts its far end (null: none). */
export const runwayDrawingStore = createStore<{ lat: number; lon: number } | null>(null);

/** A click with the runway tool: the threshold first, then the far end, which makes the runway. */
export function runwayClick(lat: number, lon: number) {
  const from = runwayDrawingStore.get();
  if (!from) return runwayDrawingStore.set({ lat, lon: wrapLon(lon) });
  const all = getRunways();
  const names = new Set(all.map((r) => r.name));
  let n = all.length + 1;
  while (names.has(`RWY ${n}`)) n++;
  const added = putRunway({ id: freeId(all.map((r) => r.id)), name: `RWY ${n}`, ...from, endLat: lat, endLon: wrapLon(lon) });
  if (added) runwayDrawingStore.set(null); // else on the threshold itself: still waiting for the far end
}

const change = (id: number, patch: (r: Runway) => Partial<Runway>, record = true, quiet = false): boolean => {
  const r = getRunway(id);
  return !!r && putRunway({ ...r, ...patch(r) }, record, quiet);
};

export const renameRunway = (id: number, name: string) => change(id, () => ({ name }));

/** Move one end (0: the landing threshold, 1: the far end). A drag (`drag`): part of its undo step
 *  (planStore.ts `beginPointDrag`), and where the locks stop it the end stays put. */
export const moveRunwayEnd = (id: number, end: 0 | 1, lat: number, lon: number, drag = false) =>
  change(id, () => (end === 0 ? { lat, lon: wrapLon(lon) } : { endLat: lat, endLon: wrapLon(lon) }), !drag, drag);

/** Turn the runway about its threshold to this landing heading (° true). */
export const setRunwayHeading = (id: number, deg: number) => change(id, (r) => farEnd(pointFrom(r.lat, r.lon, deg, runwayLength(r))));
/** Move the far end to make it this long (m). */
export const setRunwayLength = (id: number, m: number) => m >= 1 && change(id, (r) => farEnd(onCenterline(r, m)));
const farEnd = (p: { lat: number; lon: number }) => ({ endLat: p.lat, endLon: p.lon });

/** Land the other way: the ends swap, and the waypoints held on the approach go to the new one. */
export const reverseRunway = (id: number) => change(id, reversed);

/** The mission's waypoints held on runway `id`'s approach. */
export const heldOn = (id: number, items: readonly PlanItem[]) => items.filter((it) => it.runway === id && canHold(it));
