# The app: window, map and panels

Rust with egui and wgpu (`src/`), on the crates in `crates/`. Comments that name `.ts` or `.tsx` files
mean the earlier app, at the tag `react-reference`.

```sh
cargo run --release                                  # connect from the top bar
cargo run --release -- --connect udp:14550           # this PC only; --lan listens on the network
cargo run --release -- --bench [--vsync]             # the 2D benchmark, ~50 s; keep the window uncovered
cargo run --release -- --bench-3d                    # the same in 3D
cargo run --release -- flight.waypoints              # open a mission
node scripts/dev.mjs                                 # rebuild and reopen on every change (debug build)
cargo test --workspace
```

`--help` lists the rest. Tiles come from (and downloads go to) the app's data folder, under the
app's own network settings; `MCS_DATA_DIR` and `MCS_NETWORK_FILE` point it elsewhere. A fake vehicle:
`crates/mcs-dronecan/examples/sim_vehicle.rs`.

## How it draws

- The drawing itself is in `crates/ui/mcs-render/src/` (`gpu.rs`, `line.rs`, `terrain.rs`, …), what is drawn in `src/`.
- **Tiles** (`tiles.rs` there, `map_view.rs`): loaded and decoded on 16 threads. The wanted list is
  replaced every frame, so tiles panned past are not loaded. They sit in one texture array (up to
  1024 tiles, 256 MB) and are drawn in one instanced call.
- **Lines** (`line.rs`, `line.wgsl`): points are uploaded once, in whole numbers that stay exact at
  any zoom, and widened into a line by the shader, so moving the map costs no work per point. A long
  line is also kept with fewer points, for zooming out. Each segment knows its neighbors, so joints
  are clean; a stencil keeps a see-through line from getting darker where it crosses itself.
- **Telemetry** (`telemetry.rs`): a thread looks at the Hub every 5 ms. Between messages, vehicles
  are carried on as in `src/panels/map/motion.ts`.
- **The 2D map never pays for 3D.** Terrain (`terrain.rs`, `terrain_gpu.rs`) has its own pipelines
  and depth buffer, made when a 3D view opens and dropped when it closes; only data (tiles, the
  loader) is shared.

## Mission editing and panels

- `crates/mcs-planner/src/plan.rs` is the plan being edited (no UI): mission, fence and rally points, each with its own undo
  and selection; surveys, overlays, ground stations. That crate also works out what follows from it
  (legs, loiters, the ground check); `mission/` draws it; `mission_ui.rs` is the panel, `mission/table.rs` its table.
- Maps have a role (`mission::layers::Role`). A Flight Map shows the vehicle's lists and changes
  nothing, until "Edit plan" switches it to the plan; a Mission Map edits the plan; the Log Map shows
  a log's mission.
- Rows MCS makes (a survey's, and the waypoint before a loiter with a tangent entry) are made again by
  `Plan` after every edit (`survey_rows.rs`, `tangent.rs` there); nothing edits them by hand.
- `cargo run --example mission_vehicle -- 127.0.0.1:14770 plan.mission`: a fake plane that keeps lists.
- `dock.rs`: panels tile and tab, never float. The layout, its lock and the theme are kept in
  `%LOCALAPPDATA%\MCS\layout.json` (`MCS_NATIVE_LAYOUT` names another file).
- `window.rs`: the main window's place, kept in the layout file; `edit_menu.rs`: Cut / Copy / Paste in any
  text field, so a field needs nothing of its own.
- `profile/`: the setup as `.mcsprofile` files and presets; a new setting gets its place in `profile/parts.rs`
  (a test asks for it). `old_app/`: brings over what the React app kept, on a first start.
- `theme.rs` has the app's two built-in themes; a test compares them with `src/core/theme.ts`.

## Results

2026-12-24, RTX 4080 (Vulkan), 240 Hz monitor, 1600 x 857 px, release build. 20 vehicles at 10 Hz,
made-up JPEG tiles that take 20 ms each to arrive. Still / Pan (800 px/s) / Zoom:

| Track points | FPS, vsync off | FPS, vsync on | CPU per frame, median (vsync on) | Worst frame, vsync on |
|---|---|---|---|---|
| 0 | 2426 / 2356 / 2223 | 240 / 240 / 238 | 0.18 / 0.19 / 0.19 ms | 11.5 / 8.6 / 17.1 ms |
| 100,000 | 2090 / 2134 / 2268 | 239 / 240 / 240 | 0.18 ms | 10.2 / 7.3 / 7.8 ms |
| 1,000,000 | 1190 / 1225 / 1028 | 240 / 239 / 240 | 0.18 ms | 8.5 / 13.7 / 8.5 ms |

- A frame at 240 Hz is 4.2 ms, so a few frames were late. It happens with nothing moving but the
  vehicles too; the cause is not known.
- Not measured: integrated graphics, 4K, two maps at once, memory.

## Missing

The survey kinds above, the Mission Graph panel, the plan kept between runs, ADS-B traffic, a globe. egui has no right-to-left text yet (Hebrew).
