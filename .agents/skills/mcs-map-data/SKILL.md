---
name: mcs-map-data
description: "Use when changing the map and terrain data folder, the tile cache layout, tile downloads in tiles.rs, the FAA VFR sectional chart and its editions, the overlay menu, the IEM / NOAA weather radar and loop overlays (memory-only frames), a user's overlay server, or SRTM terrain (Ground readout, SITL home altitude, Terrain overlay)."
---

# Map and terrain data

Where tiles and terrain live, and how they get there. Map types, sources and their terms:
`mcs-maps`.

## The data folder (compatible with Mission Planner)

- Map tiles are read from / written to
  `%ProgramData%\Mission Planner\gmapcache\TileDBv3\<lang>\<Layer>\<z>\<y>\<x>.jpg` (the layout
  MPDataFetcher produces too). SRTM terrain lives in `...\Mission Planner\srtm\`.
- The default data folder (`tiles::default_data_dir`) is the installer's choice (registry), else
  Mission Planner's when it exists, else `%ProgramData%\MCS` (same layout).
- CONFIG > System can point both at a custom data folder with the same layout (setting
  `data.dir`, `core/dataDir.ts` → `set_data_dir` in lib.rs; source "missionPlanner" = the default
  folder). Tile URLs then carry `?d=<folder hash>` (ignored by Rust) so maps and the WebView cache
  never mix tiles from two folders; the default folder keeps plain URLs.
- `layers_present` lists the layers with tiles (empty folders don't count); the map menus use it
  to offer Google / Bing only where the cache has them (`mcs-maps`).
- **Never bundle map tiles or terrain** with MCS: providers' terms forbid redistributing tiles.

## FAA VFR sectional

`FaaVfrSectional` is MCS's own folder in that tree (not a Mission Planner layer): the FAA's
ArcGIS tile service, tile levels 8-12 only (MapLibre enlarges 12), US only. Map type "FAA VFR
Sectional" (over the open imagery) or "Sectional" in the overlay menu + opacity slider on any
other map type (setting `map.overlay`, below). Charts change every 56 days: editions are
computed from the
anchor 3 Sep 2026 (`tiles::chart_edition_start`); a cached chart tile from an older edition or a
week old is fetched again when online (else the cached one is shown). The advisory under the
map-type list (`ChartAdvisory` in baseMap.tsx, from `chart_status`) shows the edition shown or
"Caution: VFR chart is N days out of date". The service's edition comes from its ArcGIS
catalogue item snippet (the MapServer description is NOT kept up to date). Ticking Online
reloads the chart (`chartReloadStore`, new URL so no cache reuses stale tiles). No bulk
download: the service forbids tile export, so only viewed tiles are cached.

## Map overlays (sectional, radar, the user's)

The toolbar's overlay menu (`panels/map/overlaySetting.ts`, setting `map.overlay`, shared by all
maps): one overlay, an opacity each. Loop overlays (IEM / NOAA radar, a user's "Overlay (loop)"
server; `crates/mcs-core/src/frame_loop.rs`, `radar.rs`, `panels/map/loopOverlay.ts`): each
frame is a layer `<base>@<unix seconds>`, tiles **in memory only** (never the data folder),
dropped once older than the loop. NOAA frames are pinned by raster id, never `time=` (it can't
reach the newest raster); 512 px. Radar loops preload only while playing. Refused (429, radar 403): 5 min
back-off (`REFUSED_BACKOFF`).

## Terrain (SRTM)

`src-tauri/crates/mcs-core/src/srtm.rs`: elevation from the `.hgt` cache (folder switchable:
`set_dir`). `lookup(lat, lon, fetch)` downloads missing 1° squares as Mission Planner does
(terrain.ardupilot.org SRTM1 then SRTM3, one at a time ≥ 1 s apart, listings cached a week in
MP's format, ocean = on no list; off with the maps' Online box: `set_online`). Never blocks:
answers `Downloading`, ask again. The cursor readout (`CursorReadout`, both
maps) does one lookup at a time and downloads a missing square only at tile level ≥ 9 (user
choice; MP uses 7), re-asking every 1 s meanwhile. Zoom levels shown to the user
are tile levels (`tileZoom` in baseMap = MapLibre zoom + 1).

Terrain overlay: `terrain_heatmap.rs`.
