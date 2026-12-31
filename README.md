# MCS - Mission Control System

A fast, crash-resistant ground control station for ArduPilot and PX4 vehicles, laid out like
Mission Planner so it feels familiar.

**Status:** early development, made for Windows; Linux packages are built too. Working screens:

- **FLIGHT:** HUD, map (with the vehicle's mission), Quick / Actions / Messages / Status tabs,
  live graphs of any telemetry value (Data Graph) and of every onboard gyro and accelerometer compared,
  serial / UDP / TCP connections, multiple vehicles.
- **MISSION:** mission, fence and rally editor with read/write to the vehicle; missions are saved as
  `.mission` files.
- **REVIEW:** a flight log (`.bin`, `.ulg`, `.tlog`): graphs, map, messages, parameters, playback.
- **VEHICLE:** the aircraft: a preflight check, calibrations, servo output, failsafes, battery
  monitor, motor test, full parameter tree, parameter groups, MAVFTP file browser.
- **SETTINGS:** this program: buttons and switches, logic functions, HUD (with your own text and
  value items), Actions tab and confirmation editors, plugins, settings.
- **SIMULATE:** runs ArduPilot's simulator (SITL) and connects to it.
- Your own screens, built from any of the panels.

## Safety

MCS is experimental software under active development. It is not certified or approved for
any use, and it comes with no warranty (see [LICENSE](LICENSE)). It commands real aircraft and
vehicles: test every change in the simulator first, keep a way to take control that doesn't
depend on MCS (an RC transmitter, or another ground station), and follow the rules where you
operate. You are responsible for the safe operation of your vehicle.

## Website and guide

The [MCS website](https://mat-map-lab.github.io/MCS/) has downloads, the getting-started guide,
screen documentation and links to the browser-based [planner](https://mat-map-lab.github.io/MCS/plan/)
and [demo](https://mat-map-lab.github.io/MCS/demo/).

The website source is in [`site/`](site/). Its landing page and guide are built with VitePress:

```sh
cd site
npm ci
npm run dev
```

`npm run build` builds the complete static site locally.

## Trying it

Needs only [Rust](https://rustup.rs) (on Windows with the Visual Studio C++ build tools, on Linux with
the packages in [`.github/actions/linux-deps/action.yml`](.github/actions/linux-deps/action.yml)):

```
cargo run --release
```

The first build takes a few minutes. `cargo run --release -- --help` lists the options.

- **Without building:** the [nightly](https://github.com/Mat-Map-Lab/MCS/releases/tag/nightly) is built
  from `main` every night it changes. For a branch, a maintainer can run
  `gh workflow run check.yml --ref <branch> -f packages=true`: its packages are under Artifacts on the
  run's page.
- **The simulator** (SIMULATE screen, Windows): `node scripts/fetch-sitl.mjs` brings ArduPilot's
  programs once, for use offline; else MCS downloads them when you start it.
- **While changing code:** `node scripts/dev.mjs` rebuilds and reopens MCS on every change.

This is a rewrite in Rust (egui, wgpu) of the earlier React / Tauri app, which is kept at the tag
`react-reference`. It doesn't do everything yet.

Then pick a port at the top right and press **CONNECT**:

- **COMx** + baud rate for a telemetry radio or USB.
- **UDP** + port to listen for a vehicle / SITL / telemetry bridge (14550 is the usual port; if
  Mission Planner is open it may already be using it).
- **TCP** + host/port for SITL (usually 127.0.0.1:5760).

No vehicle handy? Run the built-in simulator in a second terminal:

```
cargo run -p mcs-dronecan --example sim_vehicle
```

## Planning missions (MISSION)

- **Home** (map toolbar): click the map to put the mission's home there, on the ground.
- **Waypoint** (map toolbar): each click on the map adds a waypoint at the end; **drag** markers (or the
  **H**ome marker) to move them; **right-click** for add / insert / set home / delete.
- **3D** (top right) edits the same mission over the terrain, with the same tools, Fit and right-click
  menu. There **Shift+drag** changes a marker's altitude.
- The table's columns **always mean the same thing**: Hold (s), Radius (m), Turns, Speed,
  Jump to #, Repeat, Option… A column shows only while some row's command uses it (Yaw,
  Accept radius, Throttle, Servo channel… appear with the commands that have them); one that
  doesn't apply to a row's command shows "–". The padlock in the Lat / Lon, Alt, Dist,
  Bearing and Angle headers locks or unlocks the whole column; right-click a header for widths.
- A yellow dot beside a row's number means it holds values its command doesn't use on this vehicle
  (hover the number to see them). Nothing is ever dropped. Tick **Raw P1–P4** to see exactly what is sent.
- **Read / Write** transfer the mission to/from the vehicle (Write asks again if the vehicle is
  armed). The **File** menu opens and saves `.mission` files, which hold the whole mission, imports
  parts of others (Mission Planner, QGroundControl, KML, GeoJSON, shapefiles, GPX, flight logs), and exports
  to `.waypoints`, `.plan`, `.kml` and `.geojson`.
- **Ctrl+Z / Ctrl+Y** undo/redo (one history for the whole mission; **Undo History** panel), **Delete** removes the
  selected items.
- A serial / USB link that drops (the autopilot rebooted) is opened again when its port is back
  within 60 seconds; after that, press **CONNECT**. **RECONNECTING** meanwhile, click it to stop
  (SETTINGS > General turns this off).
- When a vehicle connects, its mission is read automatically and shown on the FLIGHT map (and on
  MISSION if you aren't already editing something).

### Fence and rally points

The **Command | Fence | Rally** switch (Mission panel toolbar, on MISSION and the FLIGHT
screen's Mission tab) picks which list you are editing; the other two stay on the map, faded.

- **Fence:** pick a shape under **Fence** in the map toolbar (inclusion / exclusion polygon or circle, return
  point) and click the map. A polygon gets a corner per click until **Finish** (or Esc); drag
  corners, circle centers and the radius handle; **+** on an edge inserts a corner; right-click
  for delete / convert inclusion ↔ exclusion. Corner counts are filled in automatically.
- **Rally:** pick **Rally point** under **Places** in the map toolbar, then click the map.
- **File > Import into mission…** opens a Google Earth `.kml` / `.kmz`, GeoJSON, shapefile or GPX file and
  asks what its shapes become: **inclusion** or **exclusion zones**, **surveys**, or an **overlay**: drawn on
  both maps for reference, never sent to the vehicle.
- **Read / Write** act on the list being edited, the **File** menu on the whole mission. **Export** can
  write one list in Mission Planner's `.waypoints` format.
- The vehicle's fence and rally points are read on connect and drawn on the FLIGHT map. The vehicle
  only uses the fence when it is enabled (ArduPilot `FENCE_ENABLE` / `FENCE_TYPE`).

### Elements

The **Elements** panel lists the surveys, runways, ground stations and overlays, each with show / hide,
lock, delete and its settings. **+ Add** or the map's tools make new ones. A locked one can't be changed on a
map, only in the panels. An overlay's shapes can be drawn, changed and simplified, and made into surveys or
fences.

## Simulator (SIMULATE)

Pick a vehicle (Plane, QuadPlane, Copter, Heli, Rover, Boat) and release, choose the
start position (type it, or right-click the map > **Set simulator start here**), press **Start**, then
fly from the same screen: HUD, Actions, Mission, Joystick and Messages beside the map. The installer includes the current stable ArduPlane,
ArduCopter and ArduRover simulators, so Plane, QuadPlane, Copter, Rover and Boat start without
internet. Heli, Beta and Latest are downloaded from ArduPilot (about 15 MB) on their first start.
Simulators are kept in `%LOCALAPPDATA%\MCS\sitl`; later starts work offline.
**Custom SITL program** runs your own Windows SITL build (`.exe`, or ArduPilot's `.elf`) instead;
the vehicle buttons still pick the model and default parameters. **Extra arguments** are added to
the end of the simulator's command line, like Mission Planner's "Extra command line" (e.g.
`--serial1 udpclient:127.0.0.1:14560` to also send MAVLink to another program). MCS connects to it
automatically, and the simulator always stops when MCS closes. Windows Firewall asks once per
simulator program; "Cancel" is fine because MCS connects to it on this PC.

## Logic functions (SETTINGS > Logic Functions)

"When all / any of these conditions are true → do these actions", e.g. "airspeed below 12 m/s for
5 s → write ARSPD_AUTOCAL". Buttons and switches, made on **SETTINGS > Buttons & Switches**, are pressed
in the **Logic Controls** tab, which also shows a light for every enabled function: green while it is
active.

How often they are checked, and what that costs:

- **Checked 20 times a second,** on a thread of their own beside the link, and at once when a button
  is pressed. The checks go on with no new data, so hold times ("for 5 s") and "time since armed"
  keep counting if the link goes quiet. Each check evaluates every function in one pass.
- **No extra traffic to the vehicle.** Conditions only read telemetry MCS already has. The vehicle
  is only sent something when a function's actions run: once when it becomes active (vehicle
  commands don't repeat within 30 s).
- **Cheap per check.** Each condition is a lookup and a comparison; "message contains …" only
  looks at the last 2 seconds of vehicle messages. The screen gets new values at most 5 times a
  second, and at once when a function turns on or off.
- **Many functions are fine.** Two dozen functions with ~3 conditions each is ~70 comparisons per
  check, ~1,400 a second: far less work than drawing the HUD and map. This is an estimate from the
  code, not a measurement.

## Plugins (SETTINGS > Plugins)

A plugin is a program in any language, such as an `.exe` or a Python or Node script, that MCS
starts beside itself. A plugin can:

- run on the mission on MISSION and terrain;
- follow telemetry;
- draw on the maps;
- show a panel in MCS, a window of its own or a page in your browser;
- send vehicle commands, which ask you first by default.

Each permission is yours to grant. To write one, see [docs/plugins.md](docs/plugins.md) and the
examples in [examples/plugins/](examples/plugins/).

## Customizing

- Drag panel tabs to rearrange the FLIGHT screen, as in VS Code: drop in the middle of a panel to add
  a tab, near an edge to split it. **⇱** pops a panel out into its own window. The layout is saved
  automatically. **RESET SCREENS** (top bar, click twice) puts all built-in screens back to their
  default names, order and layouts and closes their pop-out windows; your own screens stay as they are.
  The **⚙** menu can reset just one screen's layout.
- **Quick** tab: click ✎ to choose which values are shown and how many columns.
- **⚙ → Units…** (SETTINGS > General): a unit for each kind of value (altitude in ft, speed in kts…).
- **SETTINGS > General > Language:** English, German, Spanish, Hebrew, Japanese, Brazilian Portuguese,
  Ukrainian or Simplified Chinese.

## Maps offline

MCS reads map tiles and terrain from a data folder laid out like Mission Planner's
(`gmapcache\TileDBv3\…` and `srtm\*.hgt`). By default that is Mission Planner's own folder
(`C:\ProgramData\Mission Planner`), so anywhere you have viewed in Mission Planner, or packaged
with MPDataFetcher, works offline. Without Mission Planner it is `C:\ProgramData\MCS`. The
installer asks which folder to use, and **SETTINGS > General** can change it later. While MCS is
online (see below), missing tiles are downloaded and saved into that folder. No map or terrain data ships
with MCS (map providers' terms don't allow redistributing their tiles). Before you go to the field,
**Offline coverage** (the map's **Layers**) shows how far in the downloaded tiles reach and which
terrain is on this PC.

The map's **Layers** button picks the kind of map (satellite, street map, topographic, FAA VFR
sectional…) and its source. The default sources are open data that may be downloaded freely: Sentinel-2
cloudless (EOX, CC BY 4.0) and USGS imagery, OpenStreetMap, USGS topo and the FAA charts; each
map shows its attribution. Google and Bing tiles already in the folder are shown, but MCS
downloads new ones only if you turn that on in **SETTINGS > Online services** after reading why
(their tile servers aren't offered to other programs; an administrator can lock it off for a PC
with the DWORD `HKLM\Software\MCS\CommercialTileDownloads` = 0). The same page adds your own tile
servers (your organization's imagery, a server on a closed network).

**Overlay**, also under **Layers**, lays the FAA VFR sectional, a weather radar, the terrain in elevation
colors or one of your own overlay servers over any map, with a slider for how see-through it is. **IEM Radar** is the NEXRAD
base reflectivity mosaic of the continental US from the Iowa Environmental Mesonet (Iowa State
University, from National Weather Service radars), a frame every 5 minutes; **NOAA Radar** is the
National Weather Service's own quality-controlled radar (MRMS) of the continental US, Alaska,
Hawaii, the Caribbean and Guam, a frame every 6-8 minutes. Play / pause and a slider loop the last
hour, and a note on the map says how old the latest frame is (a caution from 15
minutes on). Radar is kept in memory only, never saved in the data folder. It is for situational
awareness, not a weather briefing. If a radar service refuses requests (too many), MCS leaves
it alone for a few minutes and the note says so. A tile server added in **SETTINGS > Online services** as "Overlay
(static)" or "Overlay (loop)" (time-stamped frames, `{time}` in its address) appears in the same
menu.

Terrain (the "Ground" readout above the coordinates on both maps, SITL home altitude) works like
Mission Planner: when a lookup lands in a 1° square that isn't in the `srtm` folder, MCS downloads
it from terrain.ardupilot.org (SRTM1, about 30 m, first; else SRTM3, about 90 m; 4-25 MB a
square), one square at a time, at most one a second. The maps only ask for it when zoomed in
to level 9 or more (shown under the maps' +/- buttons; Mission Planner uses 7); further
out the readout says "zoom in for terrain".
Squares with no tile on the server are ocean (0 m). Downloads follow the same network switch as
map tiles, and pause for 30 s after a network failure. The server's file lists are cached in the
`srtm` folder for a week (the `SRTM1`, `SRTM3`, `North_America`… files, shared with Mission Planner).
**SETTINGS > General** can choose Terrain Tiles (AWS) instead of SRTM.

## Online and offline (SETTINGS > Online services)

Everything MCS fetches from outside the PC (map tiles, weather radar, terrain, ArduPilot's
parameter docs, simulators and firmware) goes through one switch, shown at the top right:
**Online**, **Mirrors only** (only your own copies of those services and your own tile servers)
or **Offline** (nothing leaves the PC; maps and terrain come from what is already on it). Vehicle links (serial, UDP, TCP, the GCS relay) never
depend on it, and a camera on your local network still plays in the Video panel while offline.
While MCS is offline, or a policy sets the network, links to web pages aren't opened: their address is
copied instead.

**SETTINGS > Online services** lists each service with its hosts, what was sent since MCS started,
and its setting: **On**, **Ask first** or **Off**, by who runs it. A service can have a mirror (your
own copy, same paths). On a metered connection, large downloads (simulators, firmware, radar
loops) ask first. MCS uses the proxy Windows is set to (or `HTTPS_PROXY`).

Administrators can set or lock all of this for a PC in `HKLM\Software\MCS` (`Network` = `Off`,
`MirrorsOnly` or `Online`, `NetworkLocked` = 1, `MirrorHosts`, `Proxy`, and the subkeys `Groups`,
`GroupDefaults` and `Mirrors`), or in `mcs-policy.json` beside `mcs.exe` (the portable build ships
one that starts offline). The fields are described in
`crates/mcs-net/src/policy.rs`.

Server certificates are checked by the operating system, as in a browser, so a root your
organization installs (antivirus HTTPS scanning, a company proxy) is trusted. While checking a
server MCS connects to, Windows and macOS may contact the certificate's authority (revocation) or
Microsoft / Apple (a missing root) on their own; MCS's policy doesn't cover those lookups, the
system's certificate settings do. Nothing is checked while MCS is offline or a request is held back.

## Building an installer

```
node scripts/fetch-sitl.mjs --update
node scripts/package.mjs nsis
```

This also needs Node.js and, for the browser page MCS serves, `rustup target add wasm32-unknown-unknown`
and `cargo install --locked "wasm-bindgen-cli@$(node scripts/wasm-bindgen-version.mjs)"`.

The installer is written to `target/package/nsis/MCS_<version>_x64-setup.exe`.
`node scripts/package.mjs` with no kind makes the portable zip too. Running the installer asks:

1. **Just me or all users.** "Just me" needs no administrator rights and installs into
   `%LOCALAPPDATA%\Programs\MCS`; "all users" installs into `C:\Program Files\MCS`. An installed MCS is
   updated where it is.
2. The program folder.
3. After installing, the **map and terrain data folder** (see above). Silent installs (`/S`) use
   the default.

The build fetches the stable ArduPlane / ArduCopter / ArduRover SITL simulators into
`packaging/sitl-bundle/` and puts them in the installer. `node scripts/fetch-sitl.mjs --update`
refreshes them to the current stable release.

`node scripts/package.mjs portable` makes `target/package/portable/MCS_<version>_x64-portable.zip`.
It runs without installing and starts in offline mode, with the default map and terrain data folder.
The native `mcs.exe` built with `cargo build --profile dist --bin mcs` or found in
`target/dist/` has no WebView2 dependency.

## License

MCS is free software, licensed under the GNU General Public License v3.0 or later
(`GPL-3.0-or-later`); see [LICENSE](LICENSE). The third-party packages it is built with keep their
own licenses: [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The ArduPilot simulators in the
installer are GPLv3 and come with their own notice and source links (`sitl\NOTICE.txt` in the
installed program, also in About MCS): ArduPilot's repository at the exact commit, and the Cygwin
runtime's source packages attached to each [GitHub Release](https://github.com/Mat-Map-Lab/MCS/releases). Map imagery belongs to its providers and is shown under their terms (see the
attribution on each map). Contributions: [CONTRIBUTING.md](CONTRIBUTING.md).

## Acknowledgements

Shout out to [@HighTechRedneck1232](https://github.com/HighTechRedneck1232) for being the first to fly with MCS!
