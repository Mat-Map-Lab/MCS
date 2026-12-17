---
name: mcs-maps
description: "Use when changing the maps: map types and sources, Google / Bing downloads, attribution, user tile servers, map overlays drawn on them, the default view, or MapLibre code; also when upgrading MapLibre."
---

# Maps: sources, terms, MapLibre

Every map is MapLibre over tiles served by Rust (`mcstile://`). Tile cache, data folder, terrain and the FAA chart: `mcs-map-data`.
A new layer or overlay: its panning cost in the PR, from `scripts/map-bench/README.md`.

- **Map controls, same on every map** (`MapControls.tsx`): Tools top left, View + Layers top
  right; never a new bar.
- **Map sources (release requirement: no terms-of-service violations by default):** the Layers
  panel picks a map kind (satellite, hybrid, street, topo, sectional, other) then, when the kind has more
  than one, its source (`MapType.kind` / `source` in `panels/map/mapTypes.ts`; the saved `map.type`
  is still one id, old ids like `google-hybrid` kept). The open
  layers (Sentinel-2 cloudless 2016 by EOX: CC BY 4.0, NOT a later year, those are non-commercial;
  USGS imagery / topo: public domain, US only, level ≤ 16; OpenStreetMap; the FAA chart; the
  IEM and NOAA radar overlays, `mcs-map-data`) are the
  default map types and download freely. Google / Bing (`Layer::commercial`) are not offered for
  other programs: their cached tiles always show, and a Google / Bing source is in the menus only
  when the cache has its tiles (`shownMapTypes`; Rust `layers_present` counts non-empty folders)
  or downloads are on; a saved choice not offered shows the default and is kept. Missing tiles
  download only when the user sets their `mcs-net` group (Google, Bing; default Off) On or
  Ask first, after the notice (`GroupSettingField`, SETTINGS > Online services),
  and never when the policy locks it Off (`HKLM\Software\MCS` DWORD `CommercialTileDownloads` =
  0, or a locked group: `mcs-network`). Every layer
  shows its attribution (`ATTRIBUTION` in `panels/map/mapTypes.ts`, providers' own wording; the
  map's attribution control stays on). Downloads go through `mcs-net` (each layer names its
  `Service`), which sends the honest User-Agent (never a browser's). **User tile servers** (`panels/map/customTiles.ts`, setting `map.customServers.v1`):
  each is a map type, or an entry of the overlay menu (kind "Overlay (static)", or "Overlay
  (loop)": `{time}` frames looped like the radar, `mcs-map-data`); Rust checks them
  (`CustomTileServer::check`; `{z}/{x}/{y}`, `{quadkey}` or `{bbox}`) and caches them in
  `Custom-<id>` (a loop's frames in memory only); added / removed, never edited; their
  attribution is escaped (plain text). They
  reach Rust before the first map renders (main.tsx).
- Maps start at their saved view (`map.view` / `plan.view` / `sim.view`), else `defaultView()` in
  `panels/map/baseMap.tsx`: the last SITL start location (`sim.options`), else Meigs Field. Views at
  0,0 are never used or saved; `VehicleState.has_position` is false within 0.001° of 0,0 (what an
  autopilot reports before it has a position).

## MapLibre notes (versions that bit us)

- MapLibre `map.isStyleLoaded()` is also false while tiles are downloading, and the "load" event
  fires only once: never `if (isStyleLoaded()) f(); else map.once("load", f)` for later changes
  (a layer toggle made while tiles loaded was silently lost). Use `onStyleReady(map, f)`
  (`panels/map/styleReady.ts`; maps from createBaseMap are tracked).
- Endless map panning (`panels/map/dragWrap.ts`, on every map via createBaseMap): while the map is
  dragged, the cursor wraps to the opposite edge of the map (Rust `move_cursor_by` moves it) and
  MapLibre's internal mouse-pan `_lastPoint` is shifted by the jump so the map doesn't snap back.
  Internal API: recheck `dragPan._mousePan` when upgrading MapLibre.
- MapLibre 6: no default export; its worker must be registered via `panels/map/maplibreSetup.ts`
  (`setWorkerUrl` with a Vite `?url` import) or tiles won't render.
