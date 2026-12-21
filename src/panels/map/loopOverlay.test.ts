// Loop overlays: the frames from Rust, playback (shared by the maps showing the overlay), the frame layers on a map
// and the age note under the map menus.
import { mockIPC } from "@tauri-apps/api/mocks";
import { act, renderHook, waitFor } from "@testing-library/react";
import type { Map as MlMap } from "maplibre-gl";
import { describe, expect, it, vi } from "vitest";
import {
  LOOP_STEP_MS,
  fmtZulu,
  frameLayerName,
  loopAdvice,
  loopPlayStoreFor,
  loopStoreFor,
  nextLoopIndex,
  setLoopFrame,
  setLoopPlaying,
  showLoopFrame,
  shownFrame,
  syncLoopLayers,
  useLoopFeed,
} from "./loopOverlay";
import { type OverlayDef, overlayDefs, overlayOf } from "./overlaySetting";

type LoopDef = OverlayDef & { kind: "loop" };
const iem = overlayOf("iem", overlayDefs([])) as LoopDef;
const noaa = overlayOf("noaa", overlayDefs([])) as LoopDef;
const mine: LoopDef = { ...iem, id: "custom:wx", label: "Wx", base: "Custom-wx", radar: false, source: { kind: "custom", id: "wx" } };

/** 03:40 UTC on 5 Dec 2026 (frame_loop.rs tests use the same). */
const AT_0340 = 1_796_442_000_000;
const MIN = 60_000;
const frames = (latest: number, n: number) => Array.from({ length: n }, (_, i) => latest - (n - 1 - i) * 5 * MIN);

describe("loop frames", () => {
  it("names a frame's layer by the time it shows", () => {
    expect(frameLayerName("IemRadar", AT_0340)).toBe("IemRadar@1796442000");
    expect(fmtZulu(AT_0340)).toBe("03:40Z");
  });

  it("shows the newest frame unless one was picked, and loops back to the oldest", () => {
    expect(shownFrame(null, 13)).toBe(12);
    expect(shownFrame(3, 13)).toBe(3);
    expect(shownFrame(20, 13)).toBe(12); // fewer frames now
    expect(nextLoopIndex(3, 13)).toBe(4);
    expect(nextLoopIndex(null, 13)).toBe(0);
  });

  it("asks Rust for the frames of the overlay shown and starts over on another", async () => {
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "loop_status") return null;
      const source = (args as { source: { kind: string } }).source;
      asked.push(source);
      const latestMs = source.kind === "iem" ? AT_0340 : AT_0340 - 2 * MIN;
      return { latestMs, framesMs: frames(latestMs, 13) };
    });
    const { rerender, unmount } = renderHook(({ def }) => useLoopFeed(def), { initialProps: { def: iem as OverlayDef | null } });
    await waitFor(() => expect(loopStoreFor("iem").get()).toMatchObject({ latestMs: AT_0340 }));
    expect(loopStoreFor("iem").get().frames).toHaveLength(13);
    expect(asked[0]).toEqual({ kind: "iem" });

    act(() => setLoopFrame("iem", 4));
    rerender({ def: noaa });
    // Another overlay: from its newest frame, stopped, until its own frames come.
    expect(loopPlayStoreFor("noaa").get()).toEqual({ playing: false, index: null });
    await waitFor(() => expect(loopStoreFor("noaa").get()).toMatchObject({ latestMs: AT_0340 - 2 * MIN }));
    expect(asked).toContainEqual({ kind: "noaa" });
    unmount();
  });

  it("feeds two maps showing different loop overlays at the same time", async () => {
    mockIPC((cmd, args) => {
      if (cmd !== "loop_status") return null;
      const source = (args as { source: { kind: string } }).source;
      const latestMs = source.kind === "iem" ? AT_0340 : AT_0340 - 2 * MIN;
      return { latestMs, framesMs: frames(latestMs, source.kind === "iem" ? 13 : 7) };
    });
    // The 2D map on IEM, the 3D Flight Map on NOAA: neither takes the other's frames.
    const a = renderHook(() => useLoopFeed(iem));
    const b = renderHook(() => useLoopFeed(noaa));
    await waitFor(() => expect(loopStoreFor("iem").get().frames).toHaveLength(13));
    await waitFor(() => expect(loopStoreFor("noaa").get().frames).toHaveLength(7));
    act(() => setLoopFrame("noaa", 2));
    expect(loopPlayStoreFor("noaa").get().index).toBe(2);
    expect(loopPlayStoreFor("iem").get().index).toBeNull();
    b.unmount();
    expect(loopStoreFor("iem").get().frames).toHaveLength(13); // still followed
    a.unmount();
  });

  it("drops an answer asked for before the overlay was closed and shown again", async () => {
    const answers: ((v: unknown) => void)[] = [];
    mockIPC((cmd) => (cmd === "loop_status" ? new Promise((resolve) => answers.push(resolve)) : null));
    renderHook(() => useLoopFeed(iem)).unmount();
    const again = renderHook(() => useLoopFeed(iem));
    await waitFor(() => expect(answers).toHaveLength(2));
    await act(async () => answers[1]({ latestMs: AT_0340, framesMs: frames(AT_0340, 3) }));
    await waitFor(() => expect(loopStoreFor("iem").get().frames).toHaveLength(3));
    await act(async () => {
      answers[0]({ latestMs: AT_0340 - 5 * MIN, framesMs: frames(AT_0340 - 5 * MIN, 5) });
      await new Promise((r) => setTimeout(r, 20));
    });
    expect(loopStoreFor("iem").get().latestMs).toBe(AT_0340);
    again.unmount();
  });

  it("plays from the oldest frame, holds on the newest, and stops when a frame is picked", () => {
    vi.useFakeTimers();
    const loopStore = loopStoreFor("iem");
    const loopPlayStore = loopPlayStoreFor("iem");
    loopStore.set({ frames: frames(AT_0340, 3), latestMs: AT_0340, refusedUntilMs: null });
    loopPlayStore.set({ playing: false, index: null });
    setLoopPlaying("iem", true);
    expect(loopPlayStore.get()).toEqual({ playing: true, index: 0 });
    vi.advanceTimersByTime(LOOP_STEP_MS * 2);
    expect(loopPlayStore.get().index).toBe(2);
    vi.advanceTimersByTime(LOOP_STEP_MS * 4); // held on the newest
    expect(loopPlayStore.get().index).toBe(2);
    vi.advanceTimersByTime(LOOP_STEP_MS);
    expect(loopPlayStore.get().index).toBe(0);
    setLoopFrame("iem", 2); // the newest: stays the newest as frames come in
    expect(loopPlayStore.get()).toEqual({ playing: false, index: null });
    vi.advanceTimersByTime(LOOP_STEP_MS * 10);
    expect(loopPlayStore.get().index).toBeNull();
  });
});

/** Just enough of a MapLibre map: layers in order, sources, opacity, visibility, events. */
function fakeMap() {
  const layers: { id: string; opacity?: number; visibility?: string }[] = [{ id: "OpenSat" }, { id: "GoogleHybridMap" }];
  const sources = new Map<string, unknown>();
  const handlers = new Map<string, (() => void)[]>();
  const layer = (id: string) => layers.find((l) => l.id === id);
  const map = {
    getStyle: () => ({ layers: layers.map((l) => ({ id: l.id })) }),
    getLayer: layer,
    getSource: (id: string) => sources.get(id),
    addSource: (id: string, s: unknown) => sources.set(id, s),
    removeSource: (id: string) => sources.delete(id),
    addLayer: (l: { id: string; layout?: { visibility?: string }; paint: { "raster-opacity": number } }, before?: string) => {
      const at = before ? layers.findIndex((x) => x.id === before) : layers.length;
      layers.splice(at, 0, { id: l.id, opacity: l.paint["raster-opacity"], visibility: l.layout?.visibility ?? "visible" });
    },
    removeLayer: (id: string) =>
      layers.splice(
        layers.findIndex((l) => l.id === id),
        1,
      ),
    setPaintProperty: (id: string, _p: string, v: number) => {
      layer(id)!.opacity = v;
    },
    getLayoutProperty: (id: string) => layer(id)?.visibility,
    setLayoutProperty: (id: string, _p: string, v: string) => {
      layer(id)!.visibility = v;
    },
    on: (event: string, fn: () => void) => handlers.set(event, [...(handlers.get(event) ?? []), fn]),
    triggerRepaint: () => {},
  };
  const fire = (event: string) => handlers.get(event)?.forEach((fn) => fn());
  /** The frame layers that load tiles. */
  const loading = () => layers.filter((l) => l.id.includes("@") && l.visibility === "visible").map((l) => l.id.slice(-4));
  return { map: map as unknown as MlMap, layers, sources, fire, loading };
}

describe("frame layers", () => {
  it("loads the frame shown with the map, and the others one at a time while the map is idle", () => {
    const { map, fire, loading } = fakeMap();
    const f = frames(AT_0340, 4); // …1100, …1400, …1700, …2000
    syncLoopLayers(map, iem, f, "GoogleHybridMap");
    expect(loading()).toEqual([]);
    showLoopFrame(map, iem.base, f, 3, 0.7);
    expect(loading()).toEqual(["2000"]);
    fire("idle"); // all the map shows has loaded: the oldest hidden frame next
    expect(loading()).toEqual(["1100", "2000"]);
    fire("idle");
    fire("idle");
    fire("idle"); // nothing left to load
    expect(loading()).toEqual(["1100", "1400", "1700", "2000"]);
    // Panning: only the frame shown loads with the map's own tiles.
    fire("movestart");
    expect(loading()).toEqual(["2000"]);
    // Playing: the frame shown loads even before the map is idle.
    showLoopFrame(map, iem.base, f, 0, 0.7);
    expect(loading()).toEqual(["1100"]);
    fire("idle");
    expect(loading()).toEqual(["1100", "1400"]);
  });

  it("loads NOAA's hidden frames only while its loop plays", () => {
    const { map, fire, loading, sources } = fakeMap();
    const f = frames(AT_0340, 3);
    syncLoopLayers(map, noaa, f, "GoogleHybridMap");
    expect(sources.get("NoaaRadar@1796442000")).toMatchObject({ tileSize: 512, maxzoom: 8 });
    showLoopFrame(map, noaa.base, f, 2, 0.7, false); // viewing: one frame
    fire("idle");
    fire("idle");
    expect(loading()).toEqual(["2000"]);
    showLoopFrame(map, noaa.base, f, 0, 0.7, true); // playing
    expect(loading()).toEqual(["1400"]);
    fire("idle");
    expect(loading()).toEqual(["1400", "1700"]);
    showLoopFrame(map, noaa.base, f, 1, 0.7, false); // paused on 03:35Z: nothing more loaded ahead
    fire("idle");
    expect(loading()).toEqual(["1700"]);
  });

  it("follows a new radar frame without playing: shows it, loads only it, drops the oldest", () => {
    const { map, fire, loading } = fakeMap();
    const show = (f: number[]) => {
      syncLoopLayers(map, iem, f, "GoogleHybridMap");
      showLoopFrame(map, iem.base, f, shownFrame(loopPlayStoreFor("iem").get().index, f.length), 0.7, false);
    };
    loopPlayStoreFor("iem").set({ playing: false, index: null }); // the newest, nothing picked
    show(frames(AT_0340, 3));
    fire("idle");
    expect(loading()).toEqual(["2000"]);
    show(frames(AT_0340 + 5 * MIN, 3)); // 03:45 has come
    expect(loading()).toEqual(["2300"]);
    fire("idle");
    expect(loading()).toEqual(["2300"]);
  });

  it("puts a loop's frames under the labels, one shown, and removes them for another overlay", () => {
    const { map, layers, sources } = fakeMap();
    const f = frames(AT_0340, 3);
    syncLoopLayers(map, iem, f, "GoogleHybridMap");
    expect(layers.map((l) => l.id)).toEqual(["OpenSat", "IemRadar@1796441400", "IemRadar@1796441700", "IemRadar@1796442000", "GoogleHybridMap"]);
    expect(sources.get("IemRadar@1796442000")).toMatchObject({ type: "raster", maxzoom: 9, attribution: iem.attribution });
    showLoopFrame(map, iem.base, f, 2, 0.7);
    expect(layers.map((l) => l.opacity ?? null)).toEqual([null, 0, 0, 0.7, null]);

    // A newer frame: the oldest goes, the new one comes.
    const g = frames(AT_0340 + 5 * MIN, 3);
    syncLoopLayers(map, iem, g, "GoogleHybridMap");
    expect(layers.map((l) => l.id)).toEqual(["OpenSat", "IemRadar@1796441700", "IemRadar@1796442000", "IemRadar@1796442300", "GoogleHybridMap"]);

    syncLoopLayers(map, mine, g, "GoogleHybridMap");
    expect(layers.filter((l) => l.id.includes("@")).map((l) => l.id)).toEqual(["Custom-wx@1796441700", "Custom-wx@1796442000", "Custom-wx@1796442300"]);
    syncLoopLayers(map, null, [], "GoogleHybridMap");
    expect(layers.map((l) => l.id)).toEqual(["OpenSat", "GoogleHybridMap"]);
    expect(sources.size).toBe(0);
  });
});

describe("age note", () => {
  it("says how old the newest radar frame is, with a caution from 15 minutes", () => {
    expect(loopAdvice(iem, AT_0340, AT_0340 + 2 * MIN + 30_000, true)).toMatchObject({ text: "Latest radar frame is 2 minutes old", caution: false });
    expect(loopAdvice(iem, AT_0340, AT_0340 + MIN, true).text).toBe("Latest radar frame is 1 minute old");
    expect(loopAdvice(noaa, AT_0340, AT_0340 + 15 * MIN, true)).toMatchObject({ text: "⚠ Caution: latest radar frame is 15 minutes old", caution: true });
    expect(loopAdvice(iem, AT_0340, AT_0340 + 180 * MIN, false).text).toBe("⚠ Caution: latest radar frame is 3 hours old");
    expect(loopAdvice(iem, AT_0340, AT_0340, false).detail).toContain("03:40Z");
  });

  it("says when there is no frame yet", () => {
    expect(loopAdvice(iem, null, AT_0340, true)).toMatchObject({ text: "Radar: looking for the latest frame…", caution: false });
    expect(loopAdvice(iem, null, AT_0340, false)).toMatchObject({ text: "⚠ Radar: offline, no frames loaded", caution: true });
  });

  it("says when the service refuses requests, and for how long", () => {
    expect(loopAdvice(noaa, AT_0340, AT_0340 + 2 * MIN, true, AT_0340 + 6 * MIN + 1)).toMatchObject({
      text: "⚠ NOAA Radar: the service is refusing requests, trying again in 5 min",
      caution: true,
    });
    expect(loopAdvice(mine, AT_0340, AT_0340, true, AT_0340 + 30_000)).toMatchObject({
      text: "Wx: the server is refusing requests, trying again in 1 min",
      caution: false,
    });
    // Over, or offline (nothing is asked then anyway): the usual note.
    expect(loopAdvice(noaa, AT_0340, AT_0340 + 2 * MIN, true, AT_0340 + MIN).text).toBe("Latest radar frame is 2 minutes old");
    expect(loopAdvice(noaa, AT_0340, AT_0340 + 2 * MIN, false, AT_0340 + 6 * MIN).text).toBe("Latest radar frame is 2 minutes old");
  });

  it("names a user's loop and never cautions about it", () => {
    expect(loopAdvice(mine, AT_0340, AT_0340 + 40 * MIN, true)).toMatchObject({ text: "Wx: latest frame is 40 minutes old", caution: false });
    expect(loopAdvice(mine, null, AT_0340, false)).toMatchObject({ text: "Wx: offline, no frames loaded", caution: false });
  });
});
