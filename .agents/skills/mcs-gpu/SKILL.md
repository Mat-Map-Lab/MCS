---
name: mcs-gpu
description: "Use when changing how maps are drawn: wgpu pipelines and .wgsl shaders, the tile atlas, tracks, markers, the 3D view, or anything that costs time per frame on a map; also when upgrading wgpu or eframe."
---

# Drawing maps with wgpu (wgpu 30, inside egui's pass)

`docs/frontend.md` ("How it draws") is the overview. Files, in `crates/ui/mcs-render/src/`:
`gpu.rs` (2D: `MapGpu` pipelines, `TileAtlas`, `ViewGpu` per map), `markers.rs`, `terrain_gpu.rs` (3D),
`cache.rs` (which tiles are on the GPU); in the app: `src/map_world.rs` (what maps share), `src/maps.rs` (one `MapView` per open map).

## Rules
- **What many maps show is loaded and uploaded once**: tiles, tracks and markers live in `MapWorld`;
  a map has only its view (camera, uniforms). A second Flight Map must cost a view, not a copy.
- **The 2D map never pays for 3D:** its pipelines and depth buffer are made when a 3D view opens and
  dropped when it closes.
- **Moving a map changes a uniform, not a buffer.** Points are uploaded when they change and widened
  into lines by the shader; markers are one instanced call for each copy of the world in view.
- **Precision:** world coordinates are web mercator 0-1 (beyond it past 85°) in `f64` (`camera.rs`); only offsets from the
  view's center go to the GPU as `f32`.
- **WebGL2 is the floor**, for the browser build: no compute, no storage buffers or textures;
  uniform offsets are multiples of 256; limits come from `gpu::device_limits`. A line set drawn with
  a first instance other than 0 isn't tried there yet.
- Egui paints what is small and changes each frame (labels, vehicles): `Painter` over the map.
- **The globe is the 2D map** (`Camera::round`, `globe.rs`, `globe.wgsl`): seen from far away, north up. Off
  until the user ticks Globe in the map type menu; flat again from zoom 14 at the equator, sooner toward
  the poles (`FLAT_FROM`). It has pipelines of its own, made when first drawn. Places go through
  `View::screen` and `View::ground`, which are None on its far side and beside it; never add up px from
  `Camera::scale`. North is up only in its middle: `View::screen_north`. A filled area goes through
  `on_globe` (`src/mission/draw/shapes.rs`), or its sides leave their outline.
- **The stars behind it are real** (`stars.rs`, `stars.wgsl`): turned by the computer's clock
  and the place in the middle, tested against Skyfield's numbers. `stars/stars.bin` is made by `scripts/stars.mjs` from the HYG database
  (CC BY-SA 4.0); the Yale catalog's own files may not be passed on changed.
- Tiles are 256 px in the atlas; a larger source is scaled down.
- Zoom is the tile level: MapLibre's zoom (the earlier app, saved views) + 1.
- Loading is behind `TileSource` and `HeightSource`, off the UI thread; the wanted list is replaced each
  frame, so tiles panned past are never loaded.

## Measure
`cargo run --release -- --bench` (2D, about 70 s; `--bench-3d`, about 25 s) prints frame rates
and CPU time per frame: before and after, nothing else running, the window uncovered. The numbers go in the PR for a
new layer or overlay. It uses made-up tiles and touches no settings. By eye: ⚙ > the debug bar.

## Tests
No test may need a GPU: those in `src/mission/draw/tests.rs` pass without one. Shader errors
show only when the pipeline is made: open the 2D map and a 3D view once (`drive-mcs`, `--3d 30,60`).
