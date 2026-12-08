// Flight track per vehicle, kept outside React so it survives panel re-mounts.
import { snapshotStore } from "../../core/telemetry";
import { distanceM } from "../../core/fields";
import { tlogStore } from "../../core/tlog";

const MAX_POINTS = 5000;
const MIN_STEP_M = 1;
const MAX_JUMP_M = 5000;

const tracks = new Map<number, [number, number][]>();
let version = 0;

snapshotStore.subscribe(() => {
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
      if (t.length > MAX_POINTS) t.splice(0, t.length - MAX_POINTS);
      version++;
    }
  }
});

export const trackStore = {
  version: () => version,
  all: () => tracks,
  clear() {
    tracks.clear();
    version++;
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
