// Flight track per vehicle, kept outside React so it survives panel re-mounts. A track is one or
// more segments (drawn as separate lines, never joined). While a log plays each point has the log
// time it was shown at (Snapshot.playbackMs), so a seek keeps what still applies: back, the points
// after the new moment go and the track goes on from there; forward, the track so far stays and a
// new segment starts (no line across the stretch skipped). Another log, or none: it starts over.
// One track for every map: the Flight Map draws it flat, the 3D Flight Map at its altitudes.
import { snapshotStore } from "../../core/telemetry";
import { distanceM } from "../../core/fields";
import { samePath, tlogStore } from "../../core/tlog";

const MAX_POINTS = 5000;
/** A point is added once the vehicle moved this far, across or up / down (m). */
const MIN_STEP_M = 1;
const MAX_JUMP_M = 5000;

interface Segment {
  coords: [number, number][];
  /** Altitude (m AMSL) of each point. */
  alts: number[];
  /** Log time (ms after the log's start) of each point; null on a live link. */
  times: (number | null)[];
}

const tracks = new Map<number, Segment[]>();
let version = 0;

const newSegment = (): Segment => ({ coords: [], alts: [], times: [] });

/** Points kept at most per vehicle: the oldest go first. */
function cap(segs: Segment[]) {
  let n = segs.reduce((s, x) => s + x.coords.length, 0);
  while (n > MAX_POINTS && segs.length) {
    const first = segs[0];
    const drop = Math.min(first.coords.length, n - MAX_POINTS);
    first.coords.splice(0, drop);
    first.alts.splice(0, drop);
    first.times.splice(0, drop);
    n -= drop;
    if (!first.coords.length && segs.length > 1) segs.shift();
    else if (!first.coords.length) break;
  }
}

snapshotStore.subscribe(() => {
  const snap = snapshotStore.get();
  for (const v of snap.vehicles) {
    if (!v.hasPosition) continue;
    let segs = tracks.get(v.sysid);
    if (!segs) tracks.set(v.sysid, (segs = [newSegment()]));
    const seg = segs[segs.length - 1];
    const prev = seg.coords.length ? seg : segs[segs.length - 2];
    const last = prev?.coords.at(-1);
    const step = last ? distanceM(last[1], last[0], v.lat, v.lon) : 0;
    const climb = prev?.alts.length ? Math.abs(v.altMsl - prev.alts[prev.alts.length - 1]) : 0;
    // A jump of kilometers between samples isn't flight: it's a position estimate settling
    // (e.g. ArduPilot reporting ~0,0 while booting). Start a fresh track instead of drawing it.
    if (step > MAX_JUMP_M) {
      segs.length = 0;
      segs.push({ coords: [[v.lon, v.lat]], alts: [v.altMsl], times: [snap.playbackMs] });
      version++;
    } else if (!seg.coords.length || step >= MIN_STEP_M || climb >= MIN_STEP_M) {
      seg.coords.push([v.lon, v.lat]);
      seg.alts.push(v.altMsl);
      seg.times.push(snap.playbackMs);
      cap(segs);
      version++;
    }
  }
});

export const trackStore = {
  version: () => version,
  /** Each vehicle's segments with a line to draw (2 points or more). */
  lines: (): [number, number][][] => [...tracks.values()].flatMap((segs) => segs.filter((s) => s.coords.length > 1).map((s) => s.coords)),
  /** A vehicle's points, every segment (for tests and readouts). */
  points: (sysid: number): [number, number][][] => (tracks.get(sysid) ?? []).map((s) => s.coords).filter((c) => c.length),
  /** A vehicle's segments as [lon, lat, m AMSL] points (the 3D Flight Map's trail). */
  points3d: (sysid: number): [number, number, number][][] =>
    (tracks.get(sysid) ?? []).filter((s) => s.coords.length).map((s) => s.coords.map(([lon, lat], i): [number, number, number] => [lon, lat, s.alts[i]])),
  clear() {
    tracks.clear();
    version++;
  },
};

/** Back to log time `ms`: the points after it go; the track goes on from the last one left. */
function trimAfter(ms: number) {
  for (const [sysid, segs] of tracks) {
    for (const s of segs) {
      let keep = s.times.length;
      while (keep > 0 && (s.times[keep - 1] ?? -Infinity) > ms) keep--;
      s.coords.length = keep;
      s.alts.length = keep;
      s.times.length = keep;
    }
    const left = segs.filter((s) => s.coords.length);
    if (left.length) tracks.set(sysid, left);
    else tracks.delete(sysid);
  }
  version++;
}

/** Forward past where the track ends: what comes next isn't joined to it. */
function breakTracks() {
  for (const segs of tracks.values()) if (segs[segs.length - 1].coords.length) segs.push(newSegment());
}

// The log playing: which file, which run (epoch: one per seek), and where it was.
let shown = tlogStore.get().playback;
tlogStore.subscribe(() => {
  const p = tlogStore.get().playback;
  const before = shown;
  shown = p;
  if (!p && !before) return;
  if (!p || !before || !samePath(p.path, before.path)) {
    // A log starting, stopping or another one: the track so far isn't part of what comes next.
    trackStore.clear();
    return;
  }
  if (p.epoch === before.epoch) return;
  // A seek in the same log.
  if (p.position < before.position) trimAfter(p.position * 1000);
  else breakTracks();
});
