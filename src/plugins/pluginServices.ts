// Plugin services (src-tauri/src/plugin_services.rs) as the UI sees them: their state and status
// (`plugin-service`), what plugins draw on the maps (`plugin-map` from services, and from their
// pages through pageBridge), messages from a service to its pages (`plugin-page`), and the PLAN
// mission sent to Rust as it changes, for services that subscribed to it.
import { api } from "../core/api";
import { onEvent } from "../core/events";
import { createStore } from "../core/store";
import type { PluginMapChange, PluginServiceState } from "../core/types";
import { planStore, toMission } from "../mission/planStore";
import { pluginsStore } from "./pluginStore";

/** Services by plugin id (stopped ones keep their last state for SYSTEM > Plugins). */
export const servicesStore = createStore<Record<string, PluginServiceState>>({});

export const serviceRunning = (id: string) => servicesStore.get()[id]?.state === "running";

/** Who drew a shape: the plugin's service, or its page. */
export type DrawnBy = "service" | "page";

export interface PluginMarker {
  lat: number;
  lon: number;
  label: string;
  draggable: boolean;
}

/** What one plugin draws: by `<by>:<id>`. */
export interface PluginDrawing {
  overlays: Record<string, unknown>;
  markers: Record<string, PluginMarker>;
}

/** What plugins draw on the maps, by plugin id (PLAN map and Flight Maps). */
export const pluginMapStore = createStore<Record<string, PluginDrawing>>({});

/** A drawing key (`service:gcs`) split back into who drew it and its id. */
export function splitKey(key: string): { by: DrawnBy; id: string } {
  const i = key.indexOf(":");
  return { by: key.slice(0, i) as DrawnBy, id: key.slice(i + 1) };
}

/** Apply a map change from a plugin's service or page. */
export function applyMapChange(by: DrawnBy, c: PluginMapChange) {
  pluginMapStore.update((all) => {
    const d: PluginDrawing = all[c.plugin] ?? { overlays: {}, markers: {} };
    const next: PluginDrawing = { overlays: { ...d.overlays }, markers: { ...d.markers } };
    if (c.change === "clear") {
      for (const k of Object.keys(next.overlays)) if (splitKey(k).by === by) delete next.overlays[k];
      for (const k of Object.keys(next.markers)) if (splitKey(k).by === by) delete next.markers[k];
    } else if (c.change === "overlay") {
      if (c.geojson == null) delete next.overlays[`${by}:${c.id}`];
      else next.overlays[`${by}:${c.id}`] = c.geojson;
    } else if (c.change === "marker") {
      next.markers[`${by}:${c.id}`] = { lat: c.lat, lon: c.lon, label: c.label, draggable: c.draggable };
    } else {
      delete next.markers[`${by}:${c.id}`];
    }
    return { ...all, [c.plugin]: next };
  });
}

/** A plugin's pages that are open (pageBridge), each with how to post it a message. */
const pages = new Map<string, Set<(msg: object) => void>>();

export function addPage(pluginId: string, post: (msg: object) => void): () => void {
  const set = pages.get(pluginId) ?? new Set();
  set.add(post);
  pages.set(pluginId, set);
  return () => {
    set.delete(post);
    // The last page of this plugin closed: what pages drew goes with them.
    if (set.size === 0) applyMapChange("page", { change: "clear", plugin: pluginId });
  };
}

/** Post `msg` to every open page of a plugin. */
export function postToPages(pluginId: string, msg: object) {
  for (const post of pages.get(pluginId) ?? []) post(msg);
}

/** The user dragged a plugin's marker on a map. */
export function markerMoved(pluginId: string, key: string, lat: number, lon: number) {
  const { by, id } = splitKey(key);
  applyMapChange(by, { change: "marker", plugin: pluginId, id, lat, lon, ...pick(pluginMapStore.get()[pluginId]?.markers[key]) });
  if (by === "service") void api.pluginMarkerMoved(pluginId, id, lat, lon);
  else postToPages(pluginId, { type: "markerMoved", id, lat, lon });
}

const pick = (m?: PluginMarker) => ({ label: m?.label ?? "", draggable: m?.draggable ?? true });

/** The PLAN mission for plugins (`null` when it has no home and no items). */
export function planMission() {
  const s = planStore.get();
  return s.home || s.items.length ? toMission("mission") : null;
}

const MISSION_DEBOUNCE_MS = 500;
let started = false;

/** Listen for services' events and feed them the mission (once; cheap, no plugin is started). */
export function startPluginServices() {
  if (started) return;
  started = true;
  void onEvent("plugin-service", (s) => {
    const was = servicesStore.get()[s.plugin]?.state;
    servicesStore.update((all) => ({ ...all, [s.plugin]: s }));
    if (s.state === "running" && was !== "running") void api.pluginsMission(planMission());
  });
  void onEvent("plugin-map", (c) => applyMapChange("service", c));
  void onEvent("plugin-page", (m) => postToPages(m.plugin, { type: "service", data: m.data }));
  void api.pluginServices().then((list) => servicesStore.update((all) => ({ ...all, ...Object.fromEntries(list.map((s) => [s.plugin, s])) })));
  // "Draw on the maps" taken back (or the plugin turned off): its pages' drawings go at once (its
  // service is stopped by Rust, which clears the service's).
  pluginsStore.subscribe(() => {
    const list = pluginsStore.get().list;
    for (const [plugin, d] of Object.entries(pluginMapStore.get())) {
      const p = list.find((x) => x.manifest?.id === plugin);
      const pageDrew = [...Object.keys(d.overlays), ...Object.keys(d.markers)].some((k) => splitKey(k).by === "page");
      if (pageDrew && !(p?.enabled && p.granted.includes("map"))) applyMapChange("page", { change: "clear", plugin });
    }
  });
  let timer: number | undefined;
  planStore.subscribe(() => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (Object.values(servicesStore.get()).some((s) => s.state === "running")) void api.pluginsMission(planMission());
    }, MISSION_DEBOUNCE_MS);
  });
}
