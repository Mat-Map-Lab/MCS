---
name: mcs-map-data
description: "Use when changing the map and terrain data folder, the tile cache layout, tile downloads, the FAA VFR sectional chart and its editions, weather radar and loop overlays (memory-only frames), a user's overlay server, or terrain (SRTM or AWS Terrain Tiles: ground heights, mission checks, the vehicle's requests, 3D)."
---

# Map and terrain data

`crates/mcs-map` holds it all; the app's settings and its one store of each are in `src/data_dir.rs`,
edited only on SETTINGS > General (`src/settings_ui/map_data.rs`). Map types and terms: `mcs-maps`.

## The data folder (compatible with Mission Planner)
- Tiles: `<data>\gmapcache\TileDBv3\<lang>\<Layer>\<z>\<y>\<x>.jpg` (as MPDataFetcher); SRTM terrain:
  `<data>\srtm\`. Never change this layout: other programs share it.
- The default (`tiles::default_data_dir`): the installer's choice (registry), else Mission Planner's
  folder when it exists, else `%ProgramData%\MCS`; not on Windows, `data` in MCS's own folder.
  `MCS_DATA_DIR` for trial runs. The user can choose a custom folder (setting `data.dir`).
- A changed folder must never show the old one's tiles: the maps load again.
- `layers_present` lists the layers with tiles (empty folders don't count).
- **Never bundle map tiles or terrain** with MCS: the providers' terms forbid redistributing them.

## Offline coverage (what the folder holds, on the maps)
A switch in the Layers panel of the Flight and Mission maps (2D, desktop; each map its own):
`src/map_ui/coverage.rs` colors the view by the deepest zoom level the base map's cache covers
(the deepest of its stacked layers; RdYlBu: red none to blue full detail) and outlines and fills
the chosen terrain on disk; land squares without it say "No terrain data" when large enough (SRTM's
ocean, on none of the server's saved lists, is sea level: not labeled). The cells are worked out
on a thread, at most 4096 of them (a globe is round up to zoom 14: never size by the camera's zoom
alone). `mcs_map::coverage` reads a layer's folder once, off the UI thread, and
`TileStore` adds each tile it writes; a new data folder clears it. A new way of writing tiles
into the cache (a bulk download) must go through the same `written` call.

## FAA VFR sectional
`FaaVfrSectional` is MCS's own folder in that tree: the FAA's ArcGIS service, levels 8-12, US only.
Charts change every 56 days: editions are counted from the anchor in `tiles::chart_edition_start`. A
cached tile from an older edition, or a week old, is fetched again when online, else shown with a
caution (`chart_status`). The edition comes from the ArcGIS catalog item (the MapServer's
description is not kept up to date). No bulk download: only viewed tiles.

## Loops (radar)
IEM / NOAA radar and a user's loop server (`frame_loop.rs`, `radar.rs`): each frame is a layer
`<base>@<unix seconds>`, tiles **in memory only**, never in the data folder, dropped once older than
the loop. NOAA frames are pinned by raster id, never `time=` (it can't reach the newest); 512 px.
Refused (429, radar 403): the gate backs off (`mcs-network`). Radar is old by nature: show its age.

## Terrain
- One setting (`terrain.source`) picks SRTM (`srtm.rs`, the default) or the AWS Terrain Tiles
  (`terrain_tiles.rs`, `<data>\terrarium`). Every lookup names its use and goes through
  `terrain_source.rs`; the other set may fill gaps, per use, off by default. Plugins always get SRTM.
- Lookups never block: they answer "downloading", and are asked again later. No height is shown as
  0: unknown is unknown.
- The app reads heights through `HeightSource` (`crates/ui/mcs-render/src/heights.rs`), which also feeds the 3D view from
  Terrarium tiles.
- Memory: an LRU with the user's limit (`terrain.memoryMb`).

## Tests
`cargo test -p mcs-map`: servers are fakes on 127.0.0.1 or answers in memory; folders are temporary.
Trial runs: `--fake-tiles`, or a scratch folder (`drive-mcs`).
