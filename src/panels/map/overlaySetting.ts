// What is laid over every map (setting `map.overlay`, shared by all maps like Online), picked in
// the overlay menu of the map toolbar (baseMap.tsx): nothing, the FAA VFR sectional, IEM or NOAA
// weather radar, the terrain heatmap, or one of the user's overlay servers (SYSTEM > Settings,
// customTiles.ts). One at a time, each see-through by its own amount. Static overlays are a tile
// layer of the map style; loop overlays are frames looped by loopOverlay.ts; the terrain is
// terrainOverlay.ts.
import { t } from "@lingui/core/macro";
import { DEMO, WEB } from "../../core/platform";
import { getSetting, isSettingSaved } from "../../core/settings";
import type { LoopSource } from "../../core/types";
import { type CustomServer, customLayerName, escapeHtml } from "./customTiles";
import { SECTIONAL_LAYER } from "./mapTypes";

/** "none", "sectional", "iem", "noaa", "terrain" or `custom:<server id>`. */
export type OverlayId = string;
export interface OverlaySetting {
  id: OverlayId;
  /** 0.1 … 1, per overlay (its default when it has none). */
  opacity: Record<OverlayId, number>;
}
export const OVERLAY_KEY = "map.overlay";
/** Before the overlay menu: the "Sectional" checkbox and its opacity (`{ overlay, opacity }`),
 *  carried over once. */
export const OLD_SECTIONAL_KEY = "map.sectional";

/** An entry of the overlay menu. */
export type OverlayDef =
  | { id: OverlayId; label: string; title: string; kind: "static"; layer: string; defaultOpacity: number }
  | {
      id: OverlayId;
      label: string;
      title: string;
      kind: "loop";
      /** Asked for its frames (Rust `loop_status`). */
      source: LoopSource;
      /** Its frames' layers are `<base>@<unix seconds>`. */
      base: string;
      attribution: string;
      maxZoom: number;
      /** Its tiles' size in px (Rust serves them so: radar.rs NOAA_TILE_PX). */
      tileSize: 256 | 512;
      /** When the frames not shown are loaded ahead (loopOverlay.ts): "always" (while the map is
       *  idle), or only "playing" (the radars: viewing the radar costs one frame, the newest, which
       *  still follows new frames as they come). */
      preload: "always" | "playing";
      /** Weather radar: its age note turns into a caution when the newest frame is old. */
      radar: boolean;
      defaultOpacity: number;
    }
  /** The ground colored by elevation from the SRTM terrain folder (terrainOverlay.ts). */
  | { id: OverlayId; label: string; title: string; kind: "terrain"; defaultOpacity: number };

const radarNote = () => t`For situational awareness only, not a weather briefing.`;
export const IEM_ATTRIBUTION =
  'NEXRAD mosaic: <a href="https://mesonet.agron.iastate.edu/" target="_blank" rel="noopener">Iowa Environmental Mesonet</a>, Iowa State University (NWS radars)';
export const NOAA_ATTRIBUTION = 'Radar: <a href="https://www.weather.gov/" target="_blank" rel="noopener">NOAA, National Weather Service</a> (MRMS)';

export const BUILT_IN_OVERLAYS: OverlayDef[] = [
  {
    id: "sectional",
    get label() {
      return t({ message: "Sectional", context: "map overlay: FAA VFR sectional chart" });
    },
    get title() {
      return t`The FAA VFR sectional chart (US only; zoom level 8 and closer)`;
    },
    kind: "static",
    layer: SECTIONAL_LAYER,
    defaultOpacity: 0.6,
  },
  {
    id: "iem",
    get label() {
      return t`IEM Radar`;
    },
    get title() {
      return `${t`NEXRAD radar mosaic of the continental US by the Iowa Environmental Mesonet, a frame every 5 minutes.`} ${radarNote()}`;
    },
    kind: "loop",
    source: { kind: "iem" },
    base: "IemRadar",
    attribution: IEM_ATTRIBUTION,
    maxZoom: 9,
    tileSize: 256,
    preload: "playing",
    radar: true,
    defaultOpacity: 0.7,
  },
  {
    id: "noaa",
    get label() {
      return t`NOAA Radar`;
    },
    get title() {
      return `${t`The National Weather Service's quality-controlled radar (MRMS) of the continental US, Alaska, Hawaii, the Caribbean and Guam, a frame every 6-8 minutes.`} ${radarNote()}`;
    },
    kind: "loop",
    source: { kind: "noaa" },
    base: "NoaaRadar",
    attribution: NOAA_ATTRIBUTION,
    // 512 px images, a level lower: the same detail for a quarter of the requests (NOAA draws
    // every one, and blocks addresses that ask for too many).
    maxZoom: 8,
    tileSize: 512,
    preload: "playing",
    radar: true,
    defaultOpacity: 0.7,
  },
  {
    id: "terrain",
    get label() {
      return t({ message: "Terrain", context: "map overlay: ground colored by elevation" });
    },
    get title() {
      return t`The ground colored from the lowest (purple) to the highest (red) point in view, with hill shading, from the SRTM terrain data (zoom level 9 and closer; missing terrain downloads while Online). Not for terrain clearance.`;
    },
    kind: "terrain",
    defaultOpacity: 0.6,
  },
];

/** The web demo: the overlays it can't make (the radar loops and the Terrain overlay are made by
 *  Rust), listed in the overlay menu greyed out and marked "Not available in the web demo". */
export const notInDemoOverlays = (): OverlayDef[] => (DEMO ? BUILT_IN_OVERLAYS.filter((d) => d.kind !== "static") : []);

/** Every entry of the overlay menu: the built-in ones, then the user's overlay servers. The web
 *  planner offers the chart only: the radar loops and the Terrain overlay are made by Rust. */
export function overlayDefs(custom: CustomServer[]): OverlayDef[] {
  if (WEB) return BUILT_IN_OVERLAYS.filter((d) => d.kind === "static");
  const mine = custom.flatMap((c): OverlayDef[] => {
    const url = c.url;
    const common = { id: `custom:${c.id}`, label: c.name, title: t`Your tile server: ${url}`, defaultOpacity: 0.7 };
    if (c.kind === "overlay") return [{ ...common, kind: "static", layer: customLayerName(c) }];
    if (c.kind === "overlayLoop" && c.loop) {
      return [
        {
          ...common,
          kind: "loop",
          source: { kind: "custom", id: c.id },
          base: customLayerName(c),
          attribution: escapeHtml(c.attribution),
          maxZoom: c.maxZoom,
          tileSize: 256,
          preload: "always",
          radar: false,
        },
      ];
    }
    return [];
  });
  return [...BUILT_IN_OVERLAYS, ...mine];
}

/** The overlay chosen, if it is offered (a deleted server's is not: no overlay then, and the
 *  setting is kept). */
export function overlayOf(id: OverlayId, defs: OverlayDef[]): OverlayDef | null {
  return defs.find((d) => d.id === id) ?? null;
}

const clampOpacity = (o: unknown): number | null => (typeof o === "number" && Number.isFinite(o) ? Math.max(0.1, Math.min(1, o)) : null);

/** How see-through an overlay is (its own setting, else its default). */
export function opacityOf(s: OverlaySetting, def: OverlayDef): number {
  return s.opacity[def.id] ?? def.defaultOpacity;
}

/** The overlay of a fresh install, or of one that still has the old sectional checkbox. */
export function defaultOverlay(): OverlaySetting {
  const old = isSettingSaved(OLD_SECTIONAL_KEY) ? getSetting<{ overlay?: unknown; opacity?: unknown } | null>(OLD_SECTIONAL_KEY, null) : null;
  const sectional = clampOpacity(old?.opacity);
  return { id: old?.overlay === true ? "sectional" : "none", opacity: sectional === null ? {} : { sectional } };
}

const ID = /^(none|sectional|iem|noaa|terrain|custom:[A-Za-z0-9-]{1,40})$/;

/** A saved overlay setting made safe to use (hand-edited, from an imported profile…). */
export function normOverlay(s: unknown): OverlaySetting {
  const v = (s ?? {}) as Partial<{ id: unknown; opacity: unknown }>;
  const id = typeof v.id === "string" && ID.test(v.id) ? v.id : "none";
  const opacity: Record<string, number> = {};
  if (v.opacity && typeof v.opacity === "object") {
    for (const [k, o] of Object.entries(v.opacity)) {
      const c = clampOpacity(o);
      if (ID.test(k) && c !== null) opacity[k] = c;
    }
  }
  return { id, opacity };
}
