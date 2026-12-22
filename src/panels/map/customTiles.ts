// Tile servers the user adds (SYSTEM > Online services; setting `map.customServers.v1`): their
// organization's imagery, a server on an air-gapped network, any XYZ / quadkey service they may
// use. Each becomes a source of the kind of map the user chose for it (satellite, street map…)
// on every map, or an entry of the maps' overlay menu ("Overlay (static)", or "Overlay (loop)":
// time-stamped frames looped like the radar, overlaySetting.ts / loopOverlay.ts). Rust fetches and
// caches the tiles (layer `Custom-<id>`, its own cache folder; a loop's frames in memory only)
// and is the one that checks a server
// (mcs_map::tiles::CustomTileServer::check); name, attribution and overlay are the UI's.
// Servers are added and removed, never edited: a new address is a new id, so tiles cached from
// the old one are never shown as the new one's.
import { api } from "../../core/api";
import { getSetting, setSetting } from "../../core/settings";
import { createStore } from "../../core/store";
import type { LoopSpec, TimeFormat } from "../../core/types";
import type { MapKind } from "./mapTypes";

/** What a server is: a map kind it is listed under, or an overlay ("Overlay (static)": in the maps'
 *  overlay menu; "Overlay (loop)": in it too, its frames looped like the radar). */
export type ServerKind = MapKind | "overlay" | "overlayLoop";
/** Kinds a server can be (mapTypes.ts MAP_KINDS; a type import only, no cycle). */
const KINDS: readonly ServerKind[] = ["satellite", "hybrid", "street", "topo", "sectional", "custom", "overlay", "overlayLoop"];
export const isOverlayKind = (k: ServerKind): k is "overlay" | "overlayLoop" => k === "overlay" || k === "overlayLoop";
const TIME_FORMATS: readonly TimeFormat[] = ["compact", "iso", "unixSeconds", "unixMs"];
export const DEFAULT_LOOP: LoopSpec = { timeFormat: "iso", stepMinutes: 5, frames: 13, delayMinutes: 10 };

export interface CustomServer {
  /** Letters, digits and '-': the layer is `Custom-<id>` (a loop's frames: `Custom-<id>@<seconds>`). */
  id: string;
  name: string;
  /** The map kind it is listed under (its source in the second menu is its name), or an overlay. */
  kind: ServerKind;
  /** `https://…/{z}/{x}/{y}.png` (or `{quadkey}`, or `{bbox}`); `{s}` = a, b or c; a loop's
   *  `{time}` = the frame's time. */
  url: string;
  /** "Overlay (loop)": its frames (Rust checks them, frame_loop.rs). */
  loop?: LoopSpec;
  /** The highest tile level the server has (maps enlarge beyond it). */
  maxZoom: number;
  /** Shown on the map while it is visible (plain text). */
  attribution: string;
  /** Drawn over the open satellite imagery (a see-through layer: labels, charts) instead of alone. */
  overlay: boolean;
}

export const CUSTOM_SERVERS_KEY = "map.customServers.v1";
export const CUSTOM_PREFIX = "Custom-";

export const customLayerName = (s: CustomServer) => `${CUSTOM_PREFIX}${s.id}`;

function clean(list: unknown): CustomServer[] {
  if (!Array.isArray(list)) return [];
  return list
    .filter((s): s is CustomServer => !!s && typeof s.id === "string" && typeof s.url === "string")
    .map((s) => ({
      id: s.id,
      name: typeof s.name === "string" && s.name.trim() ? s.name : s.id,
      kind: KINDS.includes(s.kind) ? s.kind : "custom",
      url: s.url,
      maxZoom: Number.isFinite(s.maxZoom) ? s.maxZoom : 18,
      attribution: typeof s.attribution === "string" ? s.attribution : "",
      overlay: s.overlay === true,
      ...(s.kind === "overlayLoop" ? { loop: cleanLoop(s.loop) } : {}),
    }));
}

function cleanLoop(l: unknown): LoopSpec {
  const v = (l ?? {}) as Partial<LoopSpec>;
  const int = (n: unknown, d: number) => (typeof n === "number" && Number.isInteger(n) && n >= 0 ? n : d);
  return {
    timeFormat: TIME_FORMATS.includes(v.timeFormat as TimeFormat) ? (v.timeFormat as TimeFormat) : DEFAULT_LOOP.timeFormat,
    stepMinutes: int(v.stepMinutes, DEFAULT_LOOP.stepMinutes),
    frames: int(v.frames, DEFAULT_LOOP.frames),
    delayMinutes: int(v.delayMinutes, DEFAULT_LOOP.delayMinutes),
  };
}

/** The servers Rust has accepted (maps show these). */
export const customServersStore = createStore<CustomServer[]>(clean(getSetting(CUSTOM_SERVERS_KEY, [])));

const toRust = (list: CustomServer[]) =>
  list.map((s) => ({ id: s.id, url: s.url.trim(), maxZoom: s.maxZoom, ...(s.kind === "overlayLoop" && s.loop ? { frameLoop: s.loop } : {}) }));

/** Tell Rust the saved servers (before the maps start). A saved server Rust refuses (a rule that
 *  got stricter) is left out rather than losing them all. */
export async function applyCustomServers(): Promise<void> {
  const saved = customServersStore.get();
  try {
    await api.setCustomTileServers(toRust(saved));
  } catch {
    const usable: CustomServer[] = [];
    for (const s of saved) {
      try {
        await api.setCustomTileServers(toRust([...usable, s]));
        usable.push(s);
      } catch (e) {
        console.error(`tile server "${s.name}" left out`, e);
      }
    }
    await api.setCustomTileServers(toRust(usable));
    customServersStore.set(usable);
  }
}

/** Save a new list (SYSTEM > Online services). Rejects, with Rust's reason, if a server can't be used;
 *  nothing changes then. */
export async function saveCustomServers(list: CustomServer[]): Promise<void> {
  await api.setCustomTileServers(toRust(list));
  setSetting(CUSTOM_SERVERS_KEY, list);
  customServersStore.set(list);
}

/** A new id from a name: "Org Imagery" → "org-imagery", made unique ("-2", "-3", …). */
export function newServerId(name: string, taken: string[]): string {
  const base =
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 32) || "server";
  let id = base;
  for (let n = 2; taken.includes(id); n++) id = `${base}-${n}`;
  return id;
}

/** Plain text for MapLibre's attribution (which is HTML): what the user typed is never markup. */
export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] ?? c);
}
