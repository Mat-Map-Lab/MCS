# CLAUDE.md

Guidance for Claude Code when working in this repository.

## What this is

**MCS (Mission Control System)** is a ground control station for ArduPilot (Plane, QuadPlane/VTOL,
Copter, Rover/Boat, Sub) and PX4 vehicles over MAVLink. It is meant to replace Mission Planner
for its users: faster, less crash-prone, easier to customise, with a familiar layout
(DATA / PLAN / SETUP / CONFIG / SIMULATION / HELP top menu, HUD + tabs + map on the DATA screen).

Stack: **Rust core + Tauri 2 desktop shell + React/TypeScript UI** (Vite). Standalone Windows exe;
the UI is drawn by the system WebView2, not a browser.

Current milestone: **Flight Data (DATA screen)**. Other screens are placeholders.

## Layout

```
Cargo.toml              workspace (members: crates/mcs-core, app/src-tauri); release profile lives here
crates/mcs-core/        all vehicle/link logic, no UI dependency (unit + integration tested)
  src/link.rs           transports (serial/UDP/TCP), reader + GCS-heartbeat threads, LinkConfig
  src/hub.rs            Hub: owns the link, per-vehicle state, commands (arm, mode, RTL…), events
  src/vehicle.rs        VehicleState: telemetry decoded into UI units (≈ MP CurrentState)
  src/modes.rs          flight-mode tables per firmware
  src/tiles.rs          map tiles from Mission Planner's cache (+ optional download into it)
  examples/sim_vehicle.rs  fake vehicle for development (no SITL needed)
  tests/hub_loopback.rs end-to-end hub test over a real UDP socket
app/src-tauri/src/lib.rs  Tauri commands, 30 Hz telemetry pump, mcstile:// protocol, panic log
app/src/
  core/                 framework-free: types (mirror Rust serde), api (invoke wrappers),
                        store (tiny observable + hooks), telemetry (event → stores),
                        settings (localStorage), units, fields (registry of readouts)
  panels/               one folder per dockable panel + registry.ts (the list of panels)
  shell/                App (top menu), ConnectionControls, FlightDataView (dockview), SettingsMenu
reference-code/         NOT part of MCS (git-ignored): Mission Planner source + user's Python tools
```

## Commands

Tools: Rust (rustup, MSVC), Node LTS. In Git Bash prepend `$HOME/.cargo/bin` and
`/c/Program Files/nodejs` to PATH if they aren't found.

```sh
cd app && npm run tauri dev            # run the app (hot reload for UI, rebuilds Rust on change)
cd app && npm run tauri build          # release installer (NSIS) in target/release/bundle/
cargo test -p mcs-core                 # core unit + loopback tests
cd app && npx tsc --noEmit             # type-check the UI
cargo run -p mcs-core --example sim_vehicle            # fake ArduPlane → UDP 127.0.0.1:14550
```

Dev helpers (env vars):
- `MCS_AUTOCONNECT=udp:14550` (also `udpout:host:port`, `tcp:host:port`, `serial:COM3:57600`) —
  connect on startup.
- `MCS_SIM_TARGET=127.0.0.1:14560`, `MCS_SIM_ARMED=1` — sim vehicle destination / start flying.
- **Mission Planner often holds UDP 14550** on this machine. Use another port (e.g. 14560) for
  dev testing and never point the sim at a port Mission Planner is using.

## Architecture rules

- **Data flows one way:** link thread → `Hub` (vehicle state) → snapshot at fixed 30 Hz → UI.
  The UI never waits on the link. Commands go UI → Tauri command → `Hub` method → link.
- **Nothing blocks the UI thread.** Tauri commands are `async`; blocking work uses
  `spawn_blocking`. Tile I/O runs off-thread.
- **Fault isolation:** link callbacks run inside `catch_unwind`; release builds use
  `panic = "unwind"` (workspace Cargo.toml) — don't switch to abort. Every UI panel is wrapped in
  `PanelErrorBoundary`. Panics are appended to `%LOCALAPPDATA%\MCS\crash.log`.
- **High-rate drawing stays outside React.** HUD (canvas) and map (MapLibre) subscribe to stores
  directly and redraw on `requestAnimationFrame` only when dirty. Text panels use
  `useThrottledStore` (4–10 Hz).
- **Adding a panel:** create `app/src/panels/<name>/`, add one entry to `panels/registry.ts`.
- **Adding a readout:** add a `FieldDef` to `core/fields.ts`; Quick and Status pick it up.
- **Rust ↔ TS types:** Rust structs use `#[serde(rename_all = "camelCase")]`; keep
  `app/src/core/types.ts` in sync by hand when changing them.
- Units: telemetry is SI internally; convert only for display (`core/units.ts`).
- Persistent UI settings go through `core/settings.ts` (`mcs.` localStorage keys); the dock layout
  is saved under `layout.flightData.v1` — bump the version if panel ids change incompatibly.

## Mission Planner as reference

`reference-code/MissionPlanner-master` (GPLv3) is a **reference for formats and behaviour**
(MAVLink usage, `.waypoints` / mission files, mode numbers in `ParameterMetaDataBackup.xml`,
tile cache layout). Re-implement from the spec/behaviour; don't copy or port its code, to keep
MCS's licensing independent.

Compatibility kept with Mission Planner:
- GCS identity sysid 255 / compid 190.
- Map tiles read from/written to `%ProgramData%\Mission Planner\gmapcache\TileDBv3\<lang>\<Layer>\<z>\<y>\<x>.jpg`
  (same layout the user's MPDataFetcher tool produces). SRTM terrain lives in `...\Mission Planner\srtm\`.

## Library notes (versions that bit us)

- `mavlink` 0.21: dialect path is `mavlink::dialects::ardupilotmega`; `MavHeader.system_id` is
  `u32` (MCS uses u8 ids and ignores >255); MAVLink 2 extension fields are not generated.
  Serial `recv()` retries timeouts forever — the reader uses `try_recv()` for serial.
- dockview 8: React bindings are the separate `dockview-react` package.
- MapLibre 6: no default export; its worker must be registered via `panels/map/maplibreSetup.ts`
  (`setWorkerUrl` with a Vite `?url` import) or tiles won't render.
