// Which of the data a map shows can only come from the cache now: the base map's layers, the
// overlay (the chart, a radar loop, the Terrain overlay's datasets, the user's servers), each by
// its download group (SYSTEM > Online services). A group whose downloads can't happen (offline,
// no connection, the group Off, Mirrors only without a mirror) shows only what is already on this
// PC; the map says so (CachedOnlyNote in baseMap.tsx).
import { t } from "@lingui/core/macro";
import { LAYER_GROUPS } from "../../core/generated/tileLayers";
import { type DownloadsBlocked, downloadsBlocked } from "../../core/network";
import { DATASET_LABEL, datasetsFor } from "../../core/terrainSource";
import type { NetOverview, NetStatus, ServiceGroup, TerrainDataset, TerrainSettings, TilePolicy } from "../../core/types";
import { CUSTOM_PREFIX } from "./customTiles";
import type { MapType } from "./mapTypes";
import type { OverlayDef } from "./overlaySetting";

/** Data on a map from one download group; `name` is shown when the group has no label yet. */
export interface MapData {
  group: ServiceGroup;
  name: string;
}

const TERRAIN_GROUP: Record<TerrainDataset, ServiceGroup> = { srtm: "arduPilotTerrain", terrainTiles: "awsTerrain" };

/** The groups the base map and the overlay download from, each once. A user's server is named by
 *  itself (its group is all of them). */
export function mapData(active: MapType, overlay: OverlayDef | null, terrain: TerrainSettings): MapData[] {
  const out: MapData[] = [];
  const add = (group: ServiceGroup, name: string) => {
    if (!out.some((d) => d.group === group && d.name === name)) out.push({ group, name });
  };
  const layer = (l: string, name: string) => {
    const g = LAYER_GROUPS[l];
    if (g) add(g, name);
    else if (l.startsWith(CUSTOM_PREFIX)) add("userServers", name);
  };
  for (const l of active.layers) layer(l, active.source);
  if (overlay?.kind === "static") layer(overlay.layer, overlay.label);
  if (overlay?.kind === "loop") {
    if (overlay.source.kind === "custom") add("userServers", overlay.label);
    else layer(overlay.base, overlay.label);
  }
  if (overlay?.kind === "terrain") for (const d of datasetsFor(terrain, "maps")) add(TERRAIN_GROUP[d], DATASET_LABEL[d]);
  return out;
}

/** One line of the note's tooltip: why that data is cached only. */
function why(b: DownloadsBlocked): string {
  switch (b.why) {
    case "offline":
      return t`MCS is offline (the network button at the top)`;
    case "noConnection":
      return t`no connection: the network seems down`;
    case "groupOff":
      return b.locked ? t`downloads are off by your organization's policy` : t`downloads are off (SETTINGS > Online services)`;
    case "noMirror":
      return t`Mirrors only, and it has no mirror (SETTINGS > Online services)`;
  }
}

/** The data shown only from the cache, by name, with why. Google / Bing also follow the tile
 *  policy (known before the groups are). */
export function cachedOnly(
  data: MapData[],
  status: NetStatus | null,
  overview: NetOverview | null,
  policy: TilePolicy | null,
): { name: string; why: string }[] {
  const out: { name: string; why: string }[] = [];
  for (const d of data) {
    let b = downloadsBlocked(d.group, status, overview);
    if (!b && (d.group === "google" || d.group === "bing") && !(policy?.commercialDownloads ?? false))
      b = { why: "groupOff", label: d.name, locked: policy?.lockedOff ?? false };
    if (!b) continue;
    const row = d.group === "userServers" ? undefined : overview?.groups.find((g) => g.group === d.group);
    const name = row?.label ?? d.name;
    if (!out.some((o) => o.name === name)) out.push({ name, why: why(b) });
  }
  return out;
}
