# MCS - Mission Control System

A fast, crash-resistant ground control station for ArduPilot and PX4 vehicles, laid out like
Mission Planner so it feels familiar.

**Status:** early development. The DATA (Flight Data) screen works: HUD, map, Quick / Actions /
Messages / Status tabs, serial / UDP / TCP connections, multiple vehicles. PLAN, SETUP, CONFIG
and the rest are coming.

## Running it (development)

Needs Rust (via rustup, with the Visual Studio C++ build tools) and Node.js LTS.

```
cd app
npm install          (first time only)
npm run tauri dev
```

Then pick a port at the top right and press **CONNECT**:
- **COMx** + baud rate for a telemetry radio or USB.
- **UDP** + port to listen for a vehicle / SITL / telemetry bridge (14550 is the usual port; if
  Mission Planner is open it may already be using it).
- **TCP** + host/port for SITL (usually 127.0.0.1:5760).

No vehicle handy? Run the built-in simulator in a second terminal:

```
cargo run -p mcs-core --example sim_vehicle
```

## Customising

- Drag panel tabs to rearrange the DATA screen: tabs, splits, or floating windows. The layout
  is saved automatically. **⚙ → Reset layout** restores the Mission Planner arrangement.
- **Quick** tab: click ✎ to choose which values are shown and how many columns.
- **⚙ → Units**: metric, aviation (ft, kt) or imperial.

## Maps offline

MCS reads Mission Planner's map cache (`C:\ProgramData\Mission Planner\gmapcache`), so anywhere
you have viewed in Mission Planner, or packaged with MPDataFetcher, works offline. With **Online**
ticked, missing tiles are downloaded and saved into the same cache.

## Building an installer

```
cd app
npm run tauri build
```

The installer is written to `target/release/bundle/nsis/`.
