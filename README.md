# MCS - Mission Control System

A fast, crash-resistant ground control station for ArduPilot and PX4 vehicles, laid out like
Mission Planner so it feels familiar.

**Status:** early development. Working screens:
- **DATA:** HUD, map (with the vehicle's mission), Quick / Actions / Messages / Status tabs,
  serial / UDP / TCP connections, multiple vehicles.
- **PLAN:** mission editor with read/write to the vehicle and `.waypoints` files.
- **SIMULATION:** runs ArduPilot's simulator (SITL) and connects to it.

SETUP, CONFIG and HELP are coming.

## Running it (development)

Needs Rust (via rustup, with the Visual Studio C++ build tools) and Node.js LTS.

```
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
cd src-tauri
cargo run -p mcs-core --example sim_vehicle
```

## Planning missions (PLAN)

- **Click the map** to add a waypoint at the end; **drag** markers (or the **H**ome marker) to
  move them; **right-click** for add / insert / set home / delete / clear.
- The table's columns **always mean the same thing**: Hold (s), Radius (m), Turns, Speed,
  Jump to #, Repeat, Option… A column that doesn't apply to a row's command shows "–".
  More columns (Yaw, Accept radius, Throttle, Servo channel…) are under **Columns ▾**.
- A **+n** badge on a row means it holds values not shown in the current columns (hover to
  see them). Nothing is ever dropped. Tick **Raw P1–P4** to see exactly what is sent.
- **Read / Write** transfer the mission to/from the vehicle (Write asks again if the vehicle is
  armed). **Load file / Save file** use Mission Planner's `.waypoints` format.
- **Ctrl+Z / Ctrl+Y** undo/redo, **Delete** removes the selected item.
- When a vehicle connects, its mission is read automatically and shown on the DATA map (and in
  PLAN if you aren't already editing something).

## Simulator (SIMULATION)

Pick a vehicle (Plane, QuadPlane, Copter, Heli, Rover, Boat) and release, click the map to
choose the start position, press **Start**. The first start downloads ArduPilot's Windows SITL
(about 15 MB) into `%LOCALAPPDATA%\MCS\sitl`; later starts work offline. MCS connects to it
automatically, and the simulator always stops when MCS closes. Windows Firewall asks once per
simulator program; "Cancel" is fine because MCS connects to it on this PC.

## Customising

- Drag panel tabs to rearrange the DATA screen, as in VS Code: drop in the middle of a panel to add
  a tab, near an edge to split it. **⇱** pops a panel out into its own window. The layout is saved
  automatically. **Reset layout** (top bar, click twice) closes pop-out windows and restores
  the default arrangement on every screen.
- **Quick** tab: click ✎ to choose which values are shown and how many columns.
- **⚙ → Units**: metric, aviation (ft, kt) or imperial.

## Maps offline

MCS reads Mission Planner's map cache (`C:\ProgramData\Mission Planner\gmapcache`), so anywhere
you have viewed in Mission Planner, or packaged with MPDataFetcher, works offline. With **Online**
ticked, missing tiles are downloaded and saved into the same cache.

## Building an installer

```
npm run tauri build
```

The installer is written to `src-tauri/target/release/bundle/nsis/`.
