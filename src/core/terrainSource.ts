// Which terrain answers MCS's ground heights (SYSTEM > Settings > Map and terrain data): SRTM from
// terrain.ardupilot.org (the default, as Mission Planner) or the AWS Terrain Tiles (Mapzen's
// Terrarium PNGs, which the web planner always uses), and for each use whether the other may
// fill the chosen one's gaps (all off by default). Rust does the lookups
// (crates/mcs-map/src/terrain_source.rs); the setting is sent before the UI starts and on every
// change. Plugins always get the SRTM folder.
import { t } from "@lingui/core/macro";
import { api } from "./api";
import { getSetting, setSetting } from "./settings";
import { createStore } from "./store";
import type { TerrainDataset, TerrainSettings, TerrainUse } from "./types";
import { TERRAIN_TILES_CREDIT } from "../web/terrain";

const KEY = "terrain.source";

export const DEFAULT_TERRAIN: TerrainSettings = {
  dataset: "srtm",
  fillGaps: { maps: false, mission: false, vehicle: false, sitl: false },
};

/** The uses, in the order the settings page lists them. */
export const TERRAIN_USES: readonly TerrainUse[] = ["maps", "mission", "vehicle", "sitl"];

export const DATASET_LABEL: Record<TerrainDataset, string> = {
  srtm: "SRTM (ArduPilot)",
  terrainTiles: "Terrain Tiles (AWS)",
};

export const otherDataset = (d: TerrainDataset): TerrainDataset => (d === "srtm" ? "terrainTiles" : "srtm");

/** The saved setting, with anything unknown or missing at its default. */
export function getTerrainSettings(): TerrainSettings {
  const s = getSetting<Partial<TerrainSettings> | null>(KEY, DEFAULT_TERRAIN);
  const f: Partial<TerrainSettings["fillGaps"]> = s?.fillGaps ?? {};
  return {
    dataset: s?.dataset === "terrainTiles" ? "terrainTiles" : "srtm",
    fillGaps: {
      maps: f.maps === true,
      mission: f.mission === true,
      vehicle: f.vehicle === true,
      sitl: f.sitl === true,
    },
  };
}

export const terrainStore = createStore<TerrainSettings>(getTerrainSettings());

// Changes are sent one after another so a slow answer can't overwrite a newer choice.
let queue: Promise<unknown> = Promise.resolve();

/** Tell the Rust side the setting (the saved one unless one is given). */
export function applyTerrainSettings(s: TerrainSettings = getTerrainSettings()): Promise<void> {
  const next = queue.then(() => api.setTerrainSettings(s));
  queue = next.catch(() => {});
  return next.then(() => terrainStore.set(s));
}

export function setTerrainSettings(s: TerrainSettings): Promise<void> {
  setSetting<TerrainSettings>(KEY, s);
  return applyTerrainSettings(s);
}

/** The datasets `use` may read: the chosen one, then the other where it may fill the gaps. */
export function datasetsFor(s: TerrainSettings, use: TerrainUse): TerrainDataset[] {
  return s.fillGaps[use] ? [s.dataset, otherDataset(s.dataset)] : [s.dataset];
}

const CREDIT: Record<TerrainDataset, string> = { srtm: "NASA SRTM", terrainTiles: TERRAIN_TILES_CREDIT };

/** The maps' terrain credit (the Terrain overlay): every dataset they may draw. */
export function mapsTerrainAttribution(s: TerrainSettings): string {
  const credits = datasetsFor(s, "maps")
    .map((d) => CREDIT[d])
    .join(", ");
  return t`Terrain: ${credits}`;
}
