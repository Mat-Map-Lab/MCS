// Loop overlays (IEM / NOAA radar, a user's "Overlay (loop)" server): every frame is its own tile
// layer named by the time it shows, `<base>@<unix seconds>` (Rust: crates/mcs-vehicle/src/
// frame_loop.rs). All the loop's frames are on the map at once, the one shown at the overlay's
// opacity and the others at 0, loaded while the map is idle so the loop runs smoothly without
// holding up the map's own tiles while it is panned (Preload below). The frames
// come from Rust (`loop_status`), asked every 30 s while a map shows the overlay. The loop (play /
// pause, the frame shown) is shared by every map that shows the same overlay.
import { useEffect } from "react";
import { plural, t } from "@lingui/core/macro";
import type { Map as MlMap, RasterSourceSpecification } from "maplibre-gl";
import { api } from "../../core/api";
import { type Store, createStore } from "../../core/store";
import { tileUrl } from "./mapTypes";
import type { OverlayDef } from "./overlaySetting";

/** The newest radar frame is this old or older: the age note turns into a caution. */
export const RADAR_CAUTION_MIN = 15;
/** Loop speed: one frame every so often, and a pause on the newest before starting over. */
export const LOOP_STEP_MS = 500;
const LOOP_HOLD_STEPS = 4;
const POLL_MS = 30_000;
/** A loop frame's layer (and only those): `<base>@<unix seconds>`. */
const FRAME_LAYER = /^[A-Za-z0-9-]+@\d+$/;

/** A frame's layer name: `IemRadar@1796442000` for 03:40 UTC on 5 Dec 2026. */
export const frameLayerName = (base: string, ms: number) => `${base}@${Math.round(ms / 1000)}`;

/** "03:40Z". */
export const fmtZulu = (ms: number) => new Date(ms).toISOString().slice(11, 16) + "Z";

/** A loop overlay's frames, oldest first, the newest last; `refusedUntilMs`: its service refused
 *  requests and is left alone until then. */
export interface LoopFrames {
  frames: number[];
  latestMs: number | null;
  refusedUntilMs: number | null;
}

/** A loop's playback: playing or not, and the frame shown (counted from the oldest; null = the
 *  newest, so it stays the newest as new frames come in). */
export interface LoopPlay {
  playing: boolean;
  index: number | null;
}

const NO_FRAMES: LoopFrames = { frames: [], latestMs: null, refusedUntilMs: null };
const STOPPED: LoopPlay = { playing: false, index: null };

/** Every overlay id has its own frames and playback, shared by the maps that show it; maps showing
 *  different loop overlays (the 2D maps on one, the 3D Flight Map on another) each follow their own. */
interface Loop {
  /** Set once a map shows it. */
  def?: OverlayDef & { kind: "loop" };
  frames: Store<LoopFrames>;
  play: Store<LoopPlay>;
  /** Maps showing it now: polled while there is one. */
  users: number;
  /** Bumped when a feed starts: an answer asked for before it is dropped. */
  feed: number;
  pollTimer?: ReturnType<typeof setInterval>;
  loopTimer?: ReturnType<typeof setInterval>;
  hold: number;
}
const loops = new Map<string, Loop>();

function loopOf(id: string): Loop {
  let l = loops.get(id);
  if (!l) {
    l = { frames: createStore(NO_FRAMES), play: createStore(STOPPED), users: 0, feed: 0, hold: 0 };
    loops.set(id, l);
  }
  return l;
}

/** For hooks given no loop overlay: never changes. */
const noFramesStore = createStore(NO_FRAMES);
const stoppedStore = createStore(STOPPED);

/** The frames of overlay `id` (none until a map shows it). */
export const loopStoreFor = (id: string | null | undefined): Store<LoopFrames> => (id ? loopOf(id).frames : noFramesStore);

/** The playback of overlay `id`. */
export const loopPlayStoreFor = (id: string | null | undefined): Store<LoopPlay> => (id ? loopOf(id).play : stoppedStore);

/** The frame index shown (0 = oldest) for `count` frames. */
export function shownFrame(index: number | null, count: number): number {
  return index === null || index >= count ? count - 1 : Math.max(0, index);
}

/** Next loop step: through the frames, back to the oldest after the newest. */
export function nextLoopIndex(index: number | null, count: number): number {
  const i = shownFrame(index, count);
  return i >= count - 1 ? 0 : i + 1;
}

function refreshOne(l: Loop): Promise<void> {
  const def = l.def;
  if (!def) return Promise.resolve();
  const feed = l.feed;
  return api
    .loopStatus(def.source)
    .then((s) => {
      if (l.feed !== feed) return; // closed and shown again since
      const cur = l.frames.get();
      const refusedUntilMs = s.refusedUntilMs ?? null;
      const same =
        cur.latestMs === s.latestMs &&
        cur.refusedUntilMs === refusedUntilMs &&
        cur.frames.length === s.framesMs.length &&
        cur.frames.every((f, i) => f === s.framesMs[i]);
      if (!same) l.frames.set({ frames: s.framesMs, latestMs: s.latestMs, refusedUntilMs });
    })
    .catch(() => {});
}

/** Ask Rust now for the frames of every loop overlay a map shows. */
export function refreshLoop(): Promise<void> {
  return Promise.all([...loops.values()].filter((l) => l.users > 0).map(refreshOne)).then(() => {});
}

/** Follow `def`'s frames while at least one map shows it. */
export function useLoopFeed(def: OverlayDef | null) {
  const loopDef = def?.kind === "loop" ? def : null;
  const key = loopDef?.id ?? null;
  useEffect(() => {
    if (!loopDef) return;
    const l = loopOf(loopDef.id);
    l.def = loopDef;
    if (l.users++ === 0) {
      // Shown again: its newest frames, from the newest, stopped.
      l.feed++;
      setLoopPlaying(loopDef.id, false);
      l.play.set(STOPPED);
      l.frames.set(NO_FRAMES);
      clearInterval(l.pollTimer);
      l.pollTimer = setInterval(() => void refreshOne(l), POLL_MS);
      void refreshOne(l);
    }
    return () => {
      if (--l.users === 0) {
        clearInterval(l.pollTimer);
        l.pollTimer = undefined;
        setLoopPlaying(loopDef.id, false); // no map shows it: stop it
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- keyed by the overlay's id
  }, [key]);
}

export function setLoopPlaying(id: string, playing: boolean) {
  const l = loops.get(id);
  if (!l) return;
  const cur = l.play.get();
  if (cur.playing === playing) return;
  clearInterval(l.loopTimer);
  l.loopTimer = undefined;
  if (!playing) {
    l.play.set({ ...cur, playing: false });
    return;
  }
  l.hold = 0;
  const count = l.frames.get().frames.length;
  // Start from the oldest frame unless the user picked one.
  const start = cur.index === null || cur.index >= count - 1 ? 0 : cur.index;
  l.play.set({ playing: true, index: start });
  l.loopTimer = setInterval(() => {
    const n = l.frames.get().frames.length;
    if (n < 2) return;
    const { index } = l.play.get();
    if (shownFrame(index, n) === n - 1 && l.hold++ < LOOP_HOLD_STEPS) return;
    l.hold = 0;
    l.play.set({ playing: true, index: nextLoopIndex(index, n) });
  }, LOOP_STEP_MS);
}

/** Show one frame of overlay `id` (stops its loop). The newest is stored as null, so it stays the newest. */
export function setLoopFrame(id: string, index: number) {
  const l = loops.get(id);
  if (!l) return;
  setLoopPlaying(id, false);
  const count = l.frames.get().frames.length;
  l.play.set({ playing: false, index: index >= count - 1 ? null : index });
}

/** Which of a map's frame layers load tiles. MapLibre sends every tile of a map through one
 *  first-come queue (16 at a time, 8 while the map moves), so a dozen hidden frames asking for
 *  their tiles at once would keep the map's own imagery waiting while it is panned. Only the
 *  frame shown loads with the map; the hidden ones are switched on one at a time while the map is
 *  idle (all it shows loaded) and off again when it starts moving, which also drops their queued
 *  requests. Tiles they loaded stay in MapLibre's cache, so switching back on is quick. An
 *  overlay with `preload: "playing"` (the radars) loads hidden frames only while its loop plays;
 *  until then it costs one frame, the newest (it follows new frames: refreshLoop). */
interface Preload {
  /** The loop's frame layers, oldest first (the loop starts at the oldest). */
  layers: string[];
  shown: string | null;
  /** Hidden frames switched on to load since the map last moved. */
  warm: Set<string>;
  /** Hidden frames may be loaded now. */
  ahead: boolean;
}
const preloads = new WeakMap<MlMap, Preload>();

function preloadOf(map: MlMap): Preload {
  let p = preloads.get(map);
  if (!p) {
    const state: Preload = { layers: [], shown: null, warm: new Set(), ahead: true };
    preloads.set(map, state);
    map.on("movestart", () => {
      state.warm.clear();
      applyFrameVisibility(map, state);
    });
    map.on("idle", () => {
      if (!state.ahead) return;
      const next = state.layers.find((id) => id !== state.shown && !state.warm.has(id));
      if (!next || !map.getLayer(next)) return;
      state.warm.add(next);
      map.setLayoutProperty(next, "visibility", "visible"); // loads it; "idle" again once it has
    });
    p = state;
  }
  return p;
}

function applyFrameVisibility(map: MlMap, p: Preload) {
  for (const id of p.layers) {
    const want = id === p.shown || p.warm.has(id) ? "visible" : "none";
    if (map.getLayer(id) && map.getLayoutProperty(id, "visibility") !== want) map.setLayoutProperty(id, "visibility", want);
  }
}

/** Put a loop overlay's frames on a map (adding / removing frame layers; none = no loop overlay),
 *  under `before`. New layers start switched off: `showLoopFrame` picks the one shown, the others
 *  load while the map is idle (see Preload). */
export function syncLoopLayers(map: MlMap, def: OverlayDef | null, frames: number[], before: string | undefined) {
  const wantedList = def?.kind === "loop" ? frames.map((ms) => frameLayerName(def.base, ms)) : [];
  const wanted = new Set(wantedList);
  for (const l of map.getStyle().layers) {
    if (FRAME_LAYER.test(l.id) && !wanted.has(l.id)) {
      map.removeLayer(l.id);
      if (map.getSource(l.id)) map.removeSource(l.id);
    }
  }
  const p = preloadOf(map);
  p.layers = wantedList;
  for (const id of [...p.warm]) if (!wanted.has(id)) p.warm.delete(id);
  if (p.shown && !wanted.has(p.shown)) p.shown = null;
  if (def?.kind !== "loop") return;
  for (const name of wantedList) {
    if (map.getSource(name)) continue;
    const source: RasterSourceSpecification = {
      type: "raster",
      tiles: [tileUrl(name, "")], // memory only in Rust: not tied to the data folder
      tileSize: def.tileSize,
      maxzoom: def.maxZoom,
      ...(def.attribution ? { attribution: def.attribution } : {}),
    };
    map.addSource(name, source);
    const at = before && map.getLayer(before) ? before : undefined;
    map.addLayer({ id: name, type: "raster", source: name, layout: { visibility: "none" }, paint: { "raster-opacity": 0, "raster-fade-duration": 0 } }, at);
  }
}

/** Show frame `index` of `frames` at `opacity`; the others are at 0, loaded while the map is idle
 *  if `ahead` (for the loop). */
export function showLoopFrame(map: MlMap, base: string, frames: number[], index: number, opacity: number, ahead = true) {
  const p = preloadOf(map);
  p.shown = index >= 0 && index < frames.length ? frameLayerName(base, frames[index]) : null;
  if (ahead && !p.ahead) map.triggerRepaint(); // an "idle" to start from, if the map is idle now
  p.ahead = ahead;
  frames.forEach((ms, i) => {
    const id = frameLayerName(base, ms);
    if (map.getLayer(id)) map.setPaintProperty(id, "raster-opacity", i === index ? opacity : 0);
  });
  applyFrameVisibility(map, p);
}

const ageText = (min: number) => {
  const hours = Math.floor(min / 60);
  return min < 120 ? plural(min, { one: "# minute", other: "# minutes" }) : plural(hours, { one: "# hour", other: "# hours" });
};

/** The note under the map menus: how old the newest frame is (the time it shows). Radar: a
 *  caution from RADAR_CAUTION_MIN minutes on, or with no frame offline. A service refusing
 *  requests (`refusedUntilMs`, Rust's back-off) says so first. */
export function loopAdvice(
  def: OverlayDef & { kind: "loop" },
  latestMs: number | null,
  now: number,
  online: boolean,
  refusedUntilMs: number | null = null,
): { text: string; detail: string; caution: boolean } {
  const name = def.label;
  if (online && refusedUntilMs !== null && refusedUntilMs > now) {
    const min = Math.max(1, Math.ceil((refusedUntilMs - now) / 60_000));
    return {
      caution: def.radar,
      text: def.radar
        ? t`⚠ ${name}: the service is refusing requests, trying again in ${min} min`
        : t`${name}: the server is refusing requests, trying again in ${min} min`,
      detail: `${t`It answered "too many requests": MCS leaves it alone for a few minutes. Frames already loaded still show.`} ${def.title}`,
    };
  }
  if (latestMs === null) {
    return online
      ? { caution: false, text: def.radar ? t`Radar: looking for the latest frame…` : t`${name}: looking for the latest frame…`, detail: def.title }
      : {
          caution: def.radar,
          text: def.radar ? t`⚠ Radar: offline, no frames loaded` : t`${name}: offline, no frames loaded`,
          detail: `${t`Go online to load it.`} ${def.title}`,
        };
  }
  const min = Math.max(0, Math.floor((now - latestMs) / 60_000));
  const local = new Date(latestMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const time = fmtZulu(latestMs);
  const latest = def.radar ? t`Latest frame: radar as of ${time} (${local} local).` : t`Latest frame: ${name} as of ${time} (${local} local).`;
  const detail = `${latest} ${online ? "" : `${t`Offline: go online for newer frames.`} `}${def.title}`;
  const age = ageText(min);
  if (!def.radar) return { caution: false, text: t`${name}: latest frame is ${age} old`, detail };
  if (min >= RADAR_CAUTION_MIN) return { caution: true, text: t`⚠ Caution: latest radar frame is ${age} old`, detail };
  return { caution: false, text: t`Latest radar frame is ${age} old`, detail };
}
