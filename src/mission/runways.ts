// The plan's runways (PlanState.runways): each a line drawn from the threshold landed over to the
// far end, with its approaches, the centerline extended out from both. A mission waypoint can
// be held on the approach (planStore.ts `holdOnApproach`): a lock the solver keeps with the others,
// so it slides along the centerline when dragged and goes with the runway when that is moved,
// turned or reversed. Kept in the plan (.mission), never sent to the vehicle.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { createStore } from "../core/store";
import type { Runway, RunwayAim, RunwayApproach } from "../core/types";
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
  heldEnd,
  heightFrame,
  note,
  planStore,
  pointDragStore,
  putRunway,
  settleGlide,
} from "./planStore";
import type { HeldPoint } from "./runwayDims";
import { type RunwayEnd, aimPoint, approachOf, onCenterline, pointFrom, reversed, runwayLength, withApproach } from "./runwayGeo";
import { defaultRunwayName, hasDefaultName } from "./runwayNames";

export const getRunways = (): Runway[] => planStore.get().runways ?? [];
export const getRunway = (id: number) => getRunways().find((r) => r.id === id);

/** The runway being drawn: its landing threshold, until the next click puts its far end (null: none). */
export const runwayDrawingStore = createStore<{ lat: number; lon: number } | null>(null);

/** The runway the RWY tab edits (not in the plan, or null: the first one). */
export const runwaySelStore = createStore<number | null>(null);

/** A click with the runway tool: the threshold first, then the far end, which makes the runway. */
export function runwayClick(lat: number, lon: number) {
  const from = runwayDrawingStore.get();
  if (!from) return runwayDrawingStore.set({ lat, lon: wrapLon(lon) });
  const all = getRunways();
  const ends = { ...from, endLat: lat, endLon: wrapLon(lon) };
  const id = freeId(all.map((r) => r.id));
  const added = putRunway({ id, name: defaultRunwayName(ends, all), ...ends });
  if (!added) return; // on the threshold itself: still waiting for the far end
  runwayDrawingStore.set(null);
  runwaySelStore.set(id);
}

const change = (id: number, patch: (r: Runway) => Partial<Runway>, record = true, quiet = false): boolean => {
  const r = getRunway(id);
  return !!r && putRunway({ ...r, ...patch(r) }, record, quiet);
};

/** Change where the runway is: while it has the name it got by itself, that follows its headings. */
const changeEnds = (id: number, patch: (r: Runway) => Partial<Runway>, record = true, quiet = false): boolean =>
  change(
    id,
    (r) => {
      const ends = patch(r);
      if (!hasDefaultName(r)) return ends;
      const next = { ...r, ...ends };
      // Same numbers: the same name, its "(2)" too.
      return hasDefaultName(next)
        ? ends
        : {
            ...ends,
            name: defaultRunwayName(
              next,
              getRunways().filter((o) => o.id !== id),
            ),
          };
    },
    record,
    quiet,
  );

export const renameRunway = (id: number, name: string) => change(id, () => ({ name }));

/** Move one end (0: the landing threshold, 1: the far end). A drag (`drag`): part of its undo step
 *  (planStore.ts `beginPointDrag`), and where the locks stop it the end stays put. */
export const moveRunwayEnd = (id: number, end: 0 | 1, lat: number, lon: number, drag = false) =>
  changeEnds(id, () => (end === 0 ? { lat, lon: wrapLon(lon) } : { endLat: lat, endLon: wrapLon(lon) }), !drag, drag);

/** Turn the runway about its threshold to this landing heading (° true). */
export const setRunwayHeading = (id: number, deg: number) => changeEnds(id, (r) => farEnd(pointFrom(r.lat, r.lon, deg, runwayLength(r))));
/** Move the far end to make it this long (m). */
export const setRunwayLength = (id: number, m: number) => m >= 1 && changeEnds(id, (r) => farEnd(onCenterline(r, m)));
const farEnd = (p: { lat: number; lon: number }) => ({ endLat: p.lat, endLon: p.lon });

/** Change what is set for the approach to one end. */
const changeApproach = (id: number, end: RunwayEnd, patch: RunwayApproach) => change(id, (r) => withApproach(r, end, patch));

/** Set the angle of the approach to `end` (° above horizontal; null: none, the held waypoints' altitudes are free).
 *  They go on the glide path through its height at the aim point, once that is known. */
export function setRunwayAngle(id: number, end: RunwayEnd, deg: number | null): boolean {
  if (deg !== null && !(deg > 0 && deg < 89)) return false;
  const r = getRunway(id);
  if (r) unknown.delete(groundKey(r, end)); // asked for again
  const ok = changeApproach(id, end, { angle: deg ?? undefined });
  if (ok) glideNote(id);
  return ok;
}
/** Set where on the runway the approach angle leads to; its height there stays the number it is. */
export const setRunwayAim = (id: number, end: RunwayEnd, aim: RunwayAim) => changeApproach(id, end, { aim: aim === "start" ? undefined : aim });
/** Set how high the approach angle is at the aim point (m, in its height frame). */
export const setRunwayHeight = (id: number, end: RunwayEnd, m: number) => changeApproach(id, end, { height: m });
/** Measure that height from sea level, home or the ground (geo.ts FRAME_…). The height itself stays
 *  where it is, so its number changes; where the two can't be compared, the number stays. */
export function setRunwayHeightFrame(id: number, end: RunwayEnd, frame: number): boolean {
  const r = getRunway(id);
  if (!r) return false;
  unknown.delete(groundKey(r, end));
  const a = approachOf(r, end);
  const { home } = planStore.get();
  const from = frameZero(a, home, heightFrame(a));
  const to = frameZero(a, home, frame);
  const height = a.height ?? 0;
  const ok = changeApproach(id, end, {
    heightFrame: frame,
    height: from === null || to === null ? height : Number((height + from - to).toFixed(3)),
  });
  if (ok) glideNote(id);
  return ok;
}

/** Land the other way: the ends swap, each keeping its own approach's settings, and the waypoints
 *  held on one approach go to the other. */
export const reverseRunway = (id: number) => changeEnds(id, (r) => ({ ...reversed(r), ...approachOf(r, 1), far: approachOf(r, 0) }));

/** The mission's waypoints held on runway `id`'s approach. */
export const heldOn = (id: number, items: readonly PlanItem[]) => items.filter((it) => it.runway === id && canHold(it));
/** Where they are, with their numbers in the mission, as the maps draw them. */
export function heldPoints(id: number, items: readonly PlanItem[]): HeldPoint[] {
  const r = getRunway(id);
  return r ? items.flatMap((it, i) => (it.runway === id && canHold(it) ? [{ lat: it.x, lon: it.y, n: i + 1, end: heldEnd(r, items, it) }] : [])) : [];
}

// ---------------------------------------------------------------- the approach angle
const groundKey = (r: Runway, end: RunwayEnd) => {
  const p = aimPoint(r, end);
  return `${p.lat},${p.lon}`;
};
/** Aim points being looked up, and those whose ground isn't known (not asked for again by itself). */
const looking = new Set<string>();
const unknown = new Set<string>();

/** Give the approach to `end` of runway `r`, which has an angle, its aim point's ground height: part of the undo
 *  step that needed it, as home's is (planStore.ts `groundHome`). */
async function lookUpGround(r: Runway, end: RunwayEnd) {
  const key = groundKey(r, end);
  const aim = aimPoint(r, end);
  if (looking.has(key) || unknown.has(key)) return;
  looking.add(key);
  let ground: number | null = null;
  try {
    for (let n = 0; n < HOME_GROUND_TRIES; n++) {
      if (n) await new Promise((done) => setTimeout(done, HOME_GROUND_RETRY_MS));
      const at = await api.terrainAt(aim.lat, aim.lon, true, "mission");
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
  if (!now || groundKey(now, end) !== key) return;
  const a = approachOf(now, end);
  if (a.ground !== undefined || a.angle === undefined) return;
  const runwayName = now.name;
  if (ground === null) {
    unknown.add(key);
    if (heightFrame(a) !== FRAME_TERRAIN) return; // not needed
    note(
      t`${runwayName}'s approach angle starts from the ground at its aim point, and the height there isn't known: choose Abs or Rel for its elevation on the RWY tab, and type it.`,
    );
  } else if (!putRunway(withApproach(now, end, { ground }), false, true)) {
    putRunway(withApproach(now, end, { angle: undefined }), false, true);
    note(t`${runwayName}'s approach angle conflicts with a locked value, so it was taken off: unlock the value, then set the angle again.`);
  }
}

/** Keep every approach angle in force as the plan changes: the ground at its aim point known, and
 *  the waypoints held on it at its height. */
let following = false;
function followGlide() {
  if (following || pointDragStore.get()) return;
  const angled = getRunways().flatMap((r) => ([0, 1] as const).filter((end) => approachOf(r, end).angle !== undefined).map((end) => ({ id: r.id, end })));
  if (!angled.length) return;
  following = true;
  try {
    settleGlide();
    for (const { id, end } of angled) {
      const r = getRunway(id);
      if (r && approachOf(r, end).ground === undefined) void lookUpGround(r, end);
    }
  } finally {
    following = false;
  }
}
planStore.subscribe(followGlide);
pointDragStore.subscribe(followGlide);
