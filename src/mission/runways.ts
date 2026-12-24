// The plan's runways (PlanState.runways): each a line drawn from the threshold landed over to the
// far end, with its approach, the centerline extended out from the threshold. A mission waypoint can
// be held on the approach (planStore.ts `holdOnApproach`): a lock the solver keeps with the others,
// so it slides along the centerline when dragged and goes with the runway when that is moved,
// turned or reversed. Kept in the plan (.mission), never sent to the vehicle.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { createStore } from "../core/store";
import type { Runway } from "../core/types";
import { freeId } from "./gcsEdit";
import { FRAME_TERRAIN } from "./geo";
import { wrapLon } from "./greatCircle";
import {
  HOME_GROUND_RETRY_MS,
  HOME_GROUND_TRIES,
  type PlanItem,
  canHold,
  frameZero,
  glideNote,
  heightFrame,
  note,
  planStore,
  pointDragStore,
  putRunway,
  settleGlide,
} from "./planStore";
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

/** Set the approach angle (° above horizontal; null: none, the held waypoints' altitudes are free).
 *  They go on the glide path through the runway's height at the threshold, once that is known. */
export function setRunwayAngle(id: number, deg: number | null): boolean {
  if (deg !== null && !(deg > 0 && deg < 89)) return false;
  const r = getRunway(id);
  if (r) unknown.delete(groundKey(r)); // asked for again
  const ok = change(id, () => ({ angle: deg ?? undefined }));
  if (ok) glideNote(id);
  return ok;
}
/** Set how high the approach angle is at the threshold (m, in the runway's height frame). */
export const setRunwayHeight = (id: number, m: number) => change(id, () => ({ height: m }));
/** Measure that height from sea level, home or the ground (geo.ts FRAME_…). The height itself stays
 *  where it is, so its number changes; where the two can't be compared, the number stays. */
export function setRunwayHeightFrame(id: number, frame: number): boolean {
  const r = getRunway(id);
  if (!r) return false;
  unknown.delete(groundKey(r));
  const { home } = planStore.get();
  const from = frameZero(r, home, heightFrame(r));
  const to = frameZero(r, home, frame);
  const height = r.height ?? 0;
  const ok = change(id, () => ({ heightFrame: frame, height: from === null || to === null ? height : Number((height + from - to).toFixed(3)) }));
  if (ok) glideNote(id);
  return ok;
}

/** Land the other way: the ends swap, and the waypoints held on the approach go to the new one. */
export const reverseRunway = (id: number) => change(id, reversed);

/** The mission's waypoints held on runway `id`'s approach. */
export const heldOn = (id: number, items: readonly PlanItem[]) => items.filter((it) => it.runway === id && canHold(it));

// ---------------------------------------------------------------- the approach angle
const groundKey = (r: Runway) => `${r.lat},${r.lon}`;
/** Thresholds being looked up, and those whose ground isn't known (not asked for again by itself). */
const looking = new Set<string>();
const unknown = new Set<string>();

/** Give runway `r`, which has an approach angle, its threshold's ground height: part of the undo
 *  step that needed it, as home's is (planStore.ts `groundHome`). */
async function lookUpGround(r: Runway) {
  const key = groundKey(r);
  if (looking.has(key) || unknown.has(key)) return;
  looking.add(key);
  let ground: number | null = null;
  try {
    for (let n = 0; n < HOME_GROUND_TRIES; n++) {
      if (n) await new Promise((done) => setTimeout(done, HOME_GROUND_RETRY_MS));
      const at = await api.terrainAt(r.lat, r.lon, true, "mission");
      ground = at.elevation;
      if (at.status !== "downloading") break;
    }
  } catch {
    // Not running in the app (tests), or the lookup failed: not known.
  } finally {
    looking.delete(key);
  }
  const now = getRunway(r.id);
  // Changed meanwhile: whatever it is now was looked up, or typed, on its own.
  if (!now || groundKey(now) !== key || now.ground !== undefined || now.angle === undefined) return;
  const runwayName = now.name;
  if (ground === null) {
    unknown.add(key);
    if (heightFrame(now) !== FRAME_TERRAIN) return; // not needed
    note(
      t`${runwayName}'s approach angle starts from the ground at its threshold, and the height there isn't known: choose Abs or Rel for its elevation on the RWY tab, and type it.`,
    );
  } else if (!putRunway({ ...now, ground }, false, true)) {
    putRunway({ ...now, angle: undefined }, false, true);
    note(t`${runwayName}'s approach angle conflicts with a locked value, so it was taken off: unlock the value, then set the angle again.`);
  }
}

/** Keep every approach angle in force as the plan changes: the ground at its threshold known, and
 *  the waypoints held on it at its height. */
let following = false;
function followGlide() {
  if (following || pointDragStore.get()) return;
  const angled = getRunways().filter((r) => r.angle !== undefined);
  if (!angled.length) return;
  following = true;
  try {
    settleGlide();
    for (const r of angled) if (r.ground === undefined) void lookUpGround(r);
  } finally {
    following = false;
  }
}
planStore.subscribe(followGlide);
pointDragStore.subscribe(followGlide);
