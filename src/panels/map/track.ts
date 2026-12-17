// Flight track per vehicle, kept outside React so it survives panel re-mounts.
import { snapshotStore } from "../../core/telemetry";
import { distanceM } from "../../core/fields";
import { getSetting, subscribeSetting } from "../../core/settings";
import { tlogStore } from "../../core/tlog";

/** How many points a track keeps (oldest dropped first), on the Flight Map and the 3D Flight Map.
 *  Mission Planner's equivalent is "Track Length" (CONFIG > Planner, in points). */
export const TRACK_LENGTH_KEY = "map.trackLength";
export const TRACK_LENGTHS = [50, 200, 500, 1000, 2000, 5000, 10000, 20000];
export const DEFAULT_TRACK_LENGTH = 500;
/** The most a track keeps, whatever a profile or a hand-edited setting says. */
export const MAX_TRACK_LENGTH = TRACK_LENGTHS[TRACK_LENGTHS.length - 1];
/** A saved track length as used: anything not a number (null from a profile) is the default; at
 *  least 2 points, at most MAX_TRACK_LENGTH. */
export const normalTrackLength = (n: unknown): number =>
  typeof n === "number" && Number.isFinite(n) ? Math.min(MAX_TRACK_LENGTH, Math.max(2, Math.floor(n))) : DEFAULT_TRACK_LENGTH;
export const trackLength = () => normalTrackLength(getSetting<unknown>(TRACK_LENGTH_KEY, DEFAULT_TRACK_LENGTH));

const MIN_STEP_M = 1;
const MAX_JUMP_M = 5000;

const tracks = new Map<number, [number, number][]>();
let version = 0;
const clearListeners = new Set<() => void>();

snapshotStore.subscribe(() => {
  const max = trackLength();
  for (const v of snapshotStore.get().vehicles) {
    if (!v.hasPosition) continue;
    let t = tracks.get(v.sysid);
    if (!t) tracks.set(v.sysid, (t = []));
    const last = t[t.length - 1];
    const step = last ? distanceM(last[1], last[0], v.lat, v.lon) : 0;
    // A jump of kilometers between samples isn't flight: it's a position estimate settling
    // (e.g. ArduPilot reporting ~0,0 while booting). Start a fresh track instead of drawing it.
    if (step > MAX_JUMP_M) {
      t.length = 0;
      t.push([v.lon, v.lat]);
      version++;
    } else if (!last || step >= MIN_STEP_M) {
      t.push([v.lon, v.lat]);
      if (t.length > max) t.splice(0, t.length - max);
      version++;
    }
  }
});

// A shorter length takes effect at once, not only at the next point.
subscribeSetting(TRACK_LENGTH_KEY, () => {
  const max = trackLength();
  for (const t of tracks.values()) if (t.length > max) t.splice(0, t.length - max);
  version++;
});

export const trackStore = {
  version: () => version,
  all: () => tracks,
  /** Clears every vehicle's track, on every map (the 3D Flight Map's trail too). */
  clear() {
    tracks.clear();
    version++;
    clearListeners.forEach((l) => l());
  },
  onClear(fn: () => void): () => void {
    clearListeners.add(fn);
    return () => clearListeners.delete(fn);
  },
};

// A telemetry log starting, stopping or jumping elsewhere (a seek): the track so far isn't part
// of what comes next.
const playbackKey = () => {
  const p = tlogStore.get().playback;
  return p ? `${p.path}#${p.epoch}` : null;
};
let shownPlayback = playbackKey();
tlogStore.subscribe(() => {
  const key = playbackKey();
  if (key === shownPlayback) return;
  shownPlayback = key;
  trackStore.clear();
});
