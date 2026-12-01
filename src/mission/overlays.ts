// Map overlays: shapes from KML / KMZ files drawn as plain lines on the DATA and PLAN maps, for
// reference only. They are not part of the mission, fence or rally points, can't be dragged or
// clicked, and are never sent to the vehicle. Kept in settings so they survive a restart.
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import type { KmlShape } from "../core/types";

export interface MapOverlay {
  id: number;
  name: string;
  /** File it was loaded from. */
  file: string;
  color: string;
  visible: boolean;
  shapes: KmlShape[];
}

const KEY = "map.overlays";
/** Distinct, readable on satellite imagery. */
const PALETTE = ["#00e5ff", "#ff4fd8", "#ffd60a", "#ff9f43", "#7cff6b", "#ffffff", "#a78bfa"];

export const overlayStore = createStore<MapOverlay[]>(getSetting<MapOverlay[]>(KEY, []));
overlayStore.subscribe(() => setSetting(KEY, overlayStore.get()));

export function addOverlay(name: string, file: string, shapes: KmlShape[]): MapOverlay {
  const list = overlayStore.get();
  const o: MapOverlay = {
    id: Math.max(0, ...list.map((x) => x.id)) + 1,
    name,
    file,
    color: PALETTE[list.length % PALETTE.length],
    visible: true,
    shapes,
  };
  overlayStore.set([...list, o]);
  return o;
}

export function updateOverlay(id: number, patch: Partial<Pick<MapOverlay, "name" | "color" | "visible">>) {
  overlayStore.set(overlayStore.get().map((o) => (o.id === id ? { ...o, ...patch } : o)));
}

export function removeOverlay(id: number) {
  overlayStore.set(overlayStore.get().filter((o) => o.id !== id));
}

/** "2 polygons, 1 line, 3 points". */
export function describeShapes(shapes: KmlShape[]): string {
  const n = (t: KmlShape["type"], w: string) => {
    const c = shapes.filter((s) => s.type === t).length;
    return c ? `${c} ${w}${c === 1 ? "" : "s"}` : "";
  };
  return [n("polygon", "polygon"), n("line", "line"), n("point", "point")].filter(Boolean).join(", ") || "nothing";
}

/** Every [lat, lon] in the shapes (for zooming to them). */
export function shapePoints(shapes: KmlShape[]): [number, number][] {
  return shapes.flatMap((s) =>
    s.type === "polygon" ? [...s.outer, ...s.holes.flat()] : s.type === "line" ? s.points : [[s.lat, s.lon] as [number, number]],
  );
}

/** "Zoom to" requests from the overlay list; the maps subscribe and fit to the points. */
export const overlayZoomStore = createStore<{ points: [number, number][]; seq: number } | null>(null);
let zoomSeq = 0;
export function zoomToOverlay(id: number) {
  const o = overlayStore.get().find((x) => x.id === id);
  if (o) overlayZoomStore.set({ points: shapePoints(o.shapes), seq: ++zoomSeq });
}
