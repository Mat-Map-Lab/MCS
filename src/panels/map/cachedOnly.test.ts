// Unit test: which data on a map is shown only from the cache (the base map's layers and the
// overlay, each by its download group), and why.
import { describe, expect, it } from "vitest";
import { DEFAULT_TERRAIN } from "../../core/terrainSource";
import type { GroupRow, GroupSetting, NetOverview, NetStatus, ServiceGroup } from "../../core/types";
import { cachedOnly, mapData } from "./cachedOnly";
import { MAP_TYPES, mapTypes } from "./mapTypes";
import { BUILT_IN_OVERLAYS, overlayDefs } from "./overlaySetting";
import type { CustomServer } from "./customTiles";

const type = (id: string) => MAP_TYPES.find((t) => t.id === id)!;
const overlay = (id: string) => BUILT_IN_OVERLAYS.find((d) => d.id === id)!;
const status = (over: Partial<NetStatus> = {}): NetStatus => ({ state: "online", locked: false, noConnection: false, metered: false, policy: [], ...over });
const LABELS: Partial<Record<ServiceGroup, string>> = {
  eox: "EOX imagery",
  usgs: "USGS maps",
  openStreetMap: "OpenStreetMap",
  google: "Google Maps",
  faa: "FAA sectional chart",
  iem: "IEM weather radar",
  arduPilotTerrain: "ArduPilot terrain (SRTM)",
  awsTerrain: "Terrain Tiles (AWS Open Data)",
  userServers: "Your tile servers",
};
function overview(settings: Partial<Record<ServiceGroup, GroupSetting>> = {}, mirrored: ServiceGroup[] = []): NetOverview {
  const groups: GroupRow[] = Object.entries(LABELS).map(([group, label]) => ({
    group: group as ServiceGroup,
    label: label!,
    setting: { value: settings[group as ServiceGroup] ?? "on", locked: false },
    services: [
      {
        service: "openStreetMap",
        label,
        hosts: [],
        mirror: mirrored.includes(group as ServiceGroup) ? { value: "https://mirror.example.org", locked: false } : null,
        revealsLocation: false,
        largeDownload: false,
        commercial: false,
        stats: { requests: 0, failed: 0, refused: 0, lastRequestMs: null },
      },
    ],
  }));
  return { status: status(), groups, mirrorHosts: [], proxy: null, proxySource: "none" };
}
const DOWNLOADS = { commercialDownloads: true, lockedOff: false };
const names = (l: { name: string }[]) => l.map((c) => c.name);

describe("map data", () => {
  it("names each group the base map and the overlay download from, once", () => {
    expect(mapData(type("open-sat"), null, DEFAULT_TERRAIN).map((d) => d.group)).toEqual(["eox", "usgs"]);
    expect(mapData(type("google-hybrid"), null, DEFAULT_TERRAIN).map((d) => d.group)).toEqual(["google"]);
    expect(mapData(type("osm"), overlay("sectional"), DEFAULT_TERRAIN).map((d) => d.group)).toEqual(["openStreetMap", "faa"]);
    expect(mapData(type("osm"), overlay("iem"), DEFAULT_TERRAIN).map((d) => d.group)).toEqual(["openStreetMap", "iem"]);
  });

  it("the Terrain overlay: the datasets the maps may draw", () => {
    expect(mapData(type("osm"), overlay("terrain"), DEFAULT_TERRAIN).map((d) => d.group)).toEqual(["openStreetMap", "arduPilotTerrain"]);
    const both = { dataset: "terrainTiles" as const, fillGaps: { ...DEFAULT_TERRAIN.fillGaps, maps: true } };
    expect(mapData(type("osm"), overlay("terrain"), both).map((d) => d.group)).toEqual(["openStreetMap", "awsTerrain", "arduPilotTerrain"]);
  });

  it("a user's server is named by itself", () => {
    const custom: CustomServer[] = [
      { id: "a", name: "My charts", url: "https://t.example.org/{z}/{x}/{y}.png", kind: "street", attribution: "", maxZoom: 18 } as CustomServer,
      { id: "b", name: "My overlay", url: "https://o.example.org/{z}/{x}/{y}.png", kind: "overlay", attribution: "", maxZoom: 18 } as CustomServer,
    ];
    const base = mapTypes(custom).find((t) => t.id === "custom:a")!;
    const over = overlayDefs(custom).find((d) => d.id === "custom:b")!;
    expect(mapData(base, over, DEFAULT_TERRAIN)).toEqual([
      { group: "userServers", name: "My charts" },
      { group: "userServers", name: "My overlay" },
    ]);
  });
});

describe("cached only", () => {
  const sat = mapData(type("open-sat"), overlay("iem"), DEFAULT_TERRAIN);

  it("nothing while every group downloads", () => {
    expect(cachedOnly(sat, status(), overview(), DOWNLOADS)).toEqual([]);
  });

  it("offline or without a connection: everything", () => {
    const off = cachedOnly(sat, status({ state: "off" }), overview(), DOWNLOADS);
    expect(names(off)).toEqual(["EOX imagery", "USGS maps", "IEM weather radar"]);
    expect(off[0].why).toMatch(/offline/);
    expect(cachedOnly(sat, status({ noConnection: true }), overview(), DOWNLOADS)[0].why).toMatch(/no connection/);
  });

  it("a group turned off: only its data; Ask first still downloads", () => {
    const l = cachedOnly(sat, status(), overview({ iem: "off", eox: "ask" }), DOWNLOADS);
    expect(l).toEqual([{ name: "IEM weather radar", why: "downloads are off (SETTINGS > Online services)" }]);
  });

  it("Mirrors only: the groups without a mirror; the user's servers are still asked", () => {
    const custom = [{ group: "userServers" as const, name: "My overlay" }];
    const l = cachedOnly([...sat, ...custom], status({ state: "mirrorsOnly" }), overview({}, ["eox"]), DOWNLOADS);
    expect(names(l)).toEqual(["USGS maps", "IEM weather radar"]);
  });

  it("Google / Bing follow the tile policy before the groups are known", () => {
    const g = mapData(type("google-sat"), null, DEFAULT_TERRAIN);
    expect(cachedOnly(g, status(), null, { commercialDownloads: false, lockedOff: true })).toEqual([
      { name: "Google", why: "downloads are off by your organization's policy" },
    ]);
    expect(cachedOnly(g, status(), null, DOWNLOADS)).toEqual([]);
  });
});
