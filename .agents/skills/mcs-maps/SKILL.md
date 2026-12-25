---
name: mcs-maps
description: "Use when changing the maps: map types and sources, Google / Bing downloads, attribution, user tile servers, the layers and tools on a map, or the default view."
---

# Maps: sources and terms

Map types are in `src/map_ui/sources.rs` (their layers and attributions), overlays in `overlays.rs`, users'
servers in `servers.rs`, the menu in `type_menu.rs`; the layers' addresses and rules in
`crates/mcs-map/src/tiles.rs`. Cache, chart, overlays, terrain: `mcs-map-data`. Drawing: `mcs-gpu`.
What lies over the pictures: `src/map_ui/`.

## Sources (release requirement: no terms-of-service violations by default)
- Open layers are the defaults and download freely: Sentinel-2 cloudless **2016** by EOX (CC BY 4.0;
  later years are non-commercial), USGS imagery and topo (US only, level ≤ 16), OpenStreetMap, the
  FAA chart, IEM and NOAA radar.
- **Google / Bing** (`Layer::commercial`) aren't offered for other programs. Their cached tiles may
  always show. A source of theirs is offered only when the cache has its tiles (`layers_present`)
  or downloads are on; missing tiles download only when the user turned their `mcs-net` group on
  after the notice, and never when the policy locks it off.
- **Every layer shows its attribution**, in the provider's own words, at the map's edge
  (`src/map_ui/cursor.rs`); nothing may cover or hide it. Only Synthetic Vision
  folds it, behind an "i" in its corner.
- Requests go through `mcs-net`, each layer naming its `Service`, with MCS's honest User-Agent.
- **User tile servers** are checked in Rust (`CustomTileServer::check`: `{z}/{x}/{y}`, `{quadkey}`,
  `{bbox}`, `{time}`) and cached in `Custom-<id>`; added or removed, never edited. Their attribution is
  plain text.
- Tested: `layers_are_mcs_maps`, `google_and_bing_only_when_cached_or_allowed` in `src/map_ui/sources.rs`; in the crate
  `commercial_downloads_are_off_until_allowed_and_can_be_locked`,
  `cached_commercial_tiles_are_shown_with_downloads_off`.

## On every map
- The same controls everywhere (`src/map_ui/controls.rs`): tools top left, view and Layers top right;
  never a new bar. The right-click menu has what the map's role allows.
- Every map is its own view, kept by screen and copy; closed and opened again it is where it was. A
  new one starts at the view of the one beside it. `MapView`'s keys: a first copy on its home screen
  has the plain ones.
- Without a saved view a map starts at the last simulator start, else Meigs Field. Views at 0,0 are
  never used or saved.
- Each Flight Map goes to the vehicle at its first position, follow or not.
- Layers a map draws of its own are switched in its Layers panel (`src/map_ui/layers.rs`); the setting
  lists the hidden ones, so a new layer starts shown.

## Pictures
Screenshots, docs and PRs show open sources only. `--fake-tiles` (`drive-mcs`) needs none.
