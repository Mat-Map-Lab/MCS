# Parity with the React app

Where the Rust app (on `main` since PR #309, released since 0.11.0) stands against the earlier React / Tauri
app, so that anyone can take the work over. Remove this file once everything here is done.

- **Goal:** someone who updates from 0.10.0 doesn't notice the switch: same features, defaults, wording,
  places, shortcuts, file formats and folders, and what they had saved is still there.
- **Reference:** the tag `react-reference`. `git worktree add ../mcs-react react-reference` gives its files;
  paths below ending in `.ts` / `.tsx` are there. Its tests and the merged PRs say what is intended.
- **Rules:** `AGENTS.md` and the skills it lists. Code maps: `docs/architecture.md`, `docs/frontend.md`.
- **Keeping it current:** whoever finishes, starts or drops something changes its line here in the same
  commit. "Done" means merged, with tests, and looked at on screen.

Last gone through: 2026-12-26, at `045e8959`, against every pull request: [parity-features.md](parity-features.md) is what the
React app did, [parity-gaps.md](parity-gaps.md) what is still missing or different here. Where a "Done" below disagrees with
the gaps, the gaps are right.

## Next, in this order

1. ~~The plan kept between runs, then Mission Graph.~~ Done.
2. **Old settings brought over at first start, where it makes sense for this app** (decided: not
   everything has to be). Done on Windows. See "Saved data".
3. ~~Runway tool. The new loiters and surveys (#302). The Expected path (#305).~~ Done.
4. The web planner and the demo, see "Browser". *In progress.*
5. The rest of the tables below, most used first.

CI and packages are worked on beside it, see "Release".

## Flight

| Feature | State | Reference |
|---|---|---|
| HUD | Done (`crates/ui/mcs-hud/src/`): every element at its saved place, size and visibility; tapes, horizon, AOA zones and own items as saved, with the React app's keys (`hud.*`); its column keeps its shape as the window is resized (`tiling::keep_hud_shape`); logic functions' texts; the log's time while one plays. Clicking Not Ready to Arm, EKF or VIBE opens its panel, on the Cockpit camera's HUD too. Tried with a fake plane's AIRSPEED_* parameters, not a real one's; not tried: terrain reports | `src/panels/hud/` |
| Quick, Status, Messages | Done. Quick keeps the React app's keys (`quick.*`) | `src/panels/{quick,status,messages}/` |
| Actions panel | Done (`crates/ui/mcs-services/src/actions/`): the grid, presets by vehicle type, its page in SETTINGS, users' buttons and switches, the joystick tile. Each tile tried against fake vehicles, never a real one; not tried: a connected joystick, PX4. The page's picture shows no mission items | `src/panels/actions/`, `src/layout/ActionsLayoutEditor.tsx` |
| HUD layout editor, presets, editors of the tapes, horizon, AOA zones, own items | Done: SETTINGS > AHRS / HUD (`crates/ui/mcs-hud/src/editor/`), with sample data or the vehicle's. A horizon picture and a narrow window were tried on screen; Upload image… in the web demo; not tried: its file dialog on the PC | `src/layout/Hud*.tsx`, `TapesEditor.tsx`, `HorizonEditor.tsx`, `AoaZonesEditor.tsx`, `UserItemEditor.tsx` |
| Video panel, SETTINGS > Video streams | Done (`crates/ui/mcs-video-ui/`), decoded by Windows, with made-up streams over 127.0.0.1: RTSP, UDP, MJPEG, WebRTC (WHEP), HLS (AES-128 too), MP4, WebM. H.265, VP9 and AV1 need Windows' own extensions. After 0.11.0 (decided): anything but MJPEG on Linux and macOS. Not tried: a real camera or capture device, WebRTC over a poor link or from another PC | `src/panels/video/`, #296 |
| Video behind the HUD, Synthetic Vision | Done: chosen in the HUD tab's menu. Video (`crates/ui/mcs-hud/src/background.rs`) with Crop to fill, tried with a made-up MJPEG camera only. Synthetic Vision (`MapView::ui_synthetic`) with its Layers, NO POSITION over the HUD's own horizon, and the maps' credits behind an "i" in its corner; tried with made-up terrain, a mission, fence and rally points, in the app and in the web demo; not with real terrain, nor seen with the vehicle's own track ahead | `src/panels/video/HudVideo.tsx`, `src/panels/hud/hudBackground.ts`, #296, #204 |
| Data Graph, Gyro / Accel, Link Stats | Done (`crates/ui/mcs-hud/src/plots/`, `crates/ui/mcs-hud/src/link_stats.rs`), against a fake vehicle. The Data Graph has the PID "Stream" check boxes too. 10 minutes of samples at 50 Hz: about 10 ms a frame in a debug build. Not tried: a telemetry radio's report, a slow PC. Link Stats is new in FLIGHT's default tabs; Log Playback is there as before | `src/panels/{tuning,linkStats}/`, #122, #178 |
| Pre-arm, EKF and vibration panels | Done, from the panel menu or a click on the HUD | `src/panels/registry.ts`, `HudPopups.tsx` |
| Confirmation styles per button | Done: SETTINGS > Confirmations (`crates/ui/mcs-ui/src/confirm_styles.rs`, `crates/ui/mcs-services/src/confirm_editor.rs`). Holding is tried with a scripted pointer, not a touch screen | `src/layout/ConfirmationsEditor.tsx`, `src/shell/confirmStyles.ts` |
| `.tlog` recording, on by default, and its setting | Done (`crates/ui/mcs-pages/src/tlog.rs`), against a fake vehicle only; Browse, Show and changing the folder not clicked. As before, closing MCS while connected leaves the log in the logs folder's top level; disconnecting files it by vehicle | `src/system/TlogSetting.tsx`, #101 |
| Log chip in the top bar | Done | `src/shell/LogChip.tsx` |

## Mission

| Feature | State | Reference |
|---|---|---|
| Waypoints with legs, fence, rally, overlays, surveys, ground stations; Read, Write, files | Done | `src/panels/plan/`, `src/mission/` |
| Exporting a list or the Mission Planner set marks those lists saved | Done (`Done::Saved` in `src/mission_ui.rs`), in tests | `planFile.ts` |
| Number cells: wheel steps, whole value selected on entering | Done | `NumCell` |
| Curved lines, 2D and 3D | Done (`crates/ui/mcs-render/src/line.rs`). Rounder circles than before, and dashes run along the whole path. Not looked at: vehicle and log tracks, 3D close up, other GPUs | #274, #302 |
| Plan kept between runs, last home | Done; tried with a killed app and a damaged file, not beside a running React app | `planAutosave.ts`, `lastHome.ts` |
| New: Elements panel (surveys, runways, ground stations, overlays, which can also be drawn and simplified), File and Edit menus in MCS's own title bar, Open apart from Import, one undo history and its panel (#385) | Done (`src/mission/elements_ui.rs`, `src/menus.rs`, `src/mission_ui/windows.rs`, `crates/mcs-planner/src/plan/`). Not tried: a real vehicle, a phone or tablet | |
| Mission Graph panel, several Mission panels | Done; several copies side by side and pop-outs not tried | `src/panels/graph/` |
| New: elements can be locked, so that they are changed only in the panels, not on a map | Done (`crates/mcs-planner/src/plan/elements.rs`, `src/map_edit.rs`, `src/mission/map_menu.rs`) | |
| Runway tool | Done (`crates/mcs-planner/src/plan/runways.rs`, `crates/mcs-planner/src/runway.rs`, `src/mission/runway_ui.rs`): RWY tool, its settings in Elements, table column, menus, approach angle, distances. Not tried by hand: dragging an end in 3D | #306 |
| Entry tangent, Racetrack, Figure 8, loiter turns in surveys, loiters of less than a turn | Done (`crates/mcs-planner/src/tangent.rs`, `survey/loiters.rs`). Not tried: writing them to a vehicle, a plan saved by the React app with them | #302 |
| Great circle legs | Done, looked at on long legs. **Differs:** only for PX4, and for Copter, Rover and Sub without a home; other missions follow ArduPilot's own lines, see under Map (#425) | `greatCircle.ts` |

## Map

| Feature | State | Reference |
|---|---|---|
| 2D and 3D, several maps, measuring, Jump to, Fly To Here, layers, wind | Done | `src/panels/map/` |
| Map types and sources: Satellite, Hybrid, Street, Topo, FAA sectional; Google / Bing (opt-in only); users' tile servers with their editor | Done (`src/map_ui/{sources,servers,type_menu}.rs`), only with made-up tiles: no real service, Google / Bing or user's server was asked | `mapTypes.ts`, `customTiles.ts`, `src/system/TileServersEditor.tsx` |
| Overlays with opacity: sectional, radar loops with their player and cautions, terrain colors with legend, users' servers; the "cached only" note | Done (`src/map_ui/{overlays,loops,relief,notes}.rs`), only with made-up tiles. In 3D the terrain colors end where the 3D terrain does | `overlaySetting.ts`, `loopOverlay.ts`, `terrainOverlay.ts`, `cachedOnly.ts` |
| ADS-B traffic on the Flight Maps, with SETTINGS > ADS-B traffic | Done (`src/map_ui/adsb.rs`, `src/settings_ui/adsb.rs`) with a fake vehicle's six aircraft; no real receiver | `adsb.ts`, `adsbOverlay.ts`, `src/layout/AdsbEditor.tsx` |
| Plugin drawings, ground stations | Done (`src/map_ui/plugins.rs`, `src/mission/draw.rs`) with a test plugin | `pluginOverlay.ts`, `gcsOverlay.ts` |
| 3D: the mission's line as flown: loiters at their altitude, a loiter to altitude as the turns it takes, lines down to the ground | Done (`crates/mcs-planner/src/flown_path.rs`); not seen with a real plane's climb rates, nor with real terrain. New: over terrain not loaded yet, Terrain waypoints and their legs are drawn as if the ground were at home's height | `flownPath.ts` |
| Expected path: an estimate of what the plane really flies, a switch in Layers, 2D and 3D | Done (`crates/mcs-planner/src/expected_path.rs`, on a thread of its own). Not tried in the app: a vehicle's own mission on the Flight Map, a Terrain waypoint's leg following the ground (only in tests), a real plane's parameters | `expectedPath.ts`, #305 |
| Layers panel, 2D and 3D; in 3D also elevation colors, exaggeration (3× at first, as before), ground grid, contours, waypoints and terrain warnings off and on | Done (`src/map_ui/layers.rs`, `src/mission/layers.rs`, `crates/ui/mcs-render/src/terrain.wgsl`). Rally points and Fly To Here in 3D too, as before. Fog left out on purpose | `MapControls.tsx`, `Map3dPanel.tsx`, `terrainGrid.ts` |
| 3D: vehicle models by class, the line down to the ground, the heading and target lines, faint behind terrain | Done (`crates/ui/mcs-render/src/vehicle_models.rs`, `Ray` in `crates/ui/mcs-render/src/terrain_gpu.rs`) against a fake vehicle | `models3d.ts`, `scene3d.ts` |
| 3D: Orbit, Chase and Cockpit cameras with the HUD, 2D and 3D looking at the same place, measuring, the position under the mouse, the log's vehicle on the Log Map | Done (`src/map_ui/view_3d.rs`, `crates/ui/mcs-render/src/terrain.rs`) with a fake vehicle and made-up terrain. On the Log Map the HUD has only the attitude: the track has no speeds. | `src/panels/map3d/` |
| Antenna LOS in 2D (new) and 3D (the path colored by the best line of sight, lines to the vehicle, labels, hover) and its report in a ground station's settings | Done (`crates/mcs-planner/src/los.rs`, on threads of its own; `src/mission/draw/sight.rs`). It checks the mission's own line, not the expected path; on the Flight Map the vehicle's mission, or the plan while that isn't read. Unlike before, a leg whose altitude hangs on ground that isn't known is drawn gray, not left out, and Layers says how much isn't known. In 2D blocked stretches are drawn over all other lines, and the labels of a loiter's turns that would cover each other are one. Not tried: real downloaded terrain, the Fresnel criteria on screen, long missions with many stations | `antennaLos.ts`, `AntennaLosSection.tsx`, `Map3dPanel.tsx`, #218 |
| 2D: a loiter's exit tangent is part of the path, not an orange dashed line | Done | `extraLines.ts`, `tangents.ts`, #302 |

New here, not in the React app: very quick clicks never drag the map; dragging to an edge carries on
from the opposite one; **Globe** in Layers (off at first) shows the 2D map as a globe when zoomed out
(`crates/ui/mcs-render/src/{globe.rs,globe.wgsl}`, `Camera::round`), with the real stars behind it (`stars.rs`). Not tried: in a browser, or with a
real vehicle. **Leg comparison** in Layers (2D, off at first) draws long legs as ArduPilot flies them
(`crates/mcs-planner/src/{ardupilot.rs,leg_lines.rs}`), as rhumb lines and as great circles. A mission's
own line, distances, bearings, locks, graph and checks are along the line of the ArduPilot vehicle type
(`leg_path.rs`), also with no vehicle connected: Copter's, Rover's and Sub's as if started at the planned
home (the vehicle's `GPS_GLOBAL_ORIGIN` isn't used yet); PX4's still along the great circle. The lines are from ArduPilot's source; Plane, Copter and Rover 4.7.3 in SITL stayed within 3 m of them, at 60° and at 89.3° north (Sub not flown).

## Review and Simulate

| Feature | State | Reference |
|---|---|---|
| Tracks in log playback: a jump back cuts them there, one ahead leaves a gap | Done (`src/map_world.rs`); seen with a made-up `.tlog` | `track.ts` |
| Log graph, map, parameters, messages, playback for `.bin`, `.tlog`, `.ulg` | Done; only opened with made-up logs | `src/logReview/` |
| "Pause logic functions" in playback, on by default | Done (`crates/ui/mcs-services/src/logic/`, `crates/ui/mcs-review/src/playback.rs`); running them on a log is tested in `mcs-logic` only | `src/panels/tlog/PlaybackControls.tsx` |
| Playback Graph | Done: it is the Log Graph panel, on any screen, as before. Paging along and going to a moment are tested with a made-up log | `PlaybackGraph.tsx`, `timeline.ts` |
| "Download via MAVLink…" in Review | Done (`crates/ui/mcs-setup/src/setup/logs.rs`): Log Graph's start page, Log Playback and the LOG menu, beside MAVFTP, all with one list; against a fake vehicle. From a popped-out window it opens in the main one | `crates/ui/mcs-setup/src/vehicle/VehicleLogsButton.tsx` |
| Log Map: waypoints, terrain warnings and overlay files, each with a switch; several, each with its own | Done (`src/log_map.rs`) | `src/panels/map/` |
| Simulator, its log, start flag | Done; never run with real SITL or RealFlight | `src/panels/sim/` |

## Vehicle

| Feature | State | Reference |
|---|---|---|
| Parameters, groups, failsafes, battery, servo output, preflight, hardware ID | Done | `crates/ui/mcs-setup/src/vehicle/` |
| Accelerometer, compass, radio, ESC calibration, motor test | Done against a fake vehicle only | `crates/ui/mcs-setup/src/vehicle/` |
| Install Firmware, DroneCAN, MAVFTP | Done against fakes only | `crates/ui/mcs-setup/src/vehicle/` |
| Tuning page, PID Tuning and PID Graph panels | Done against a fake Plane and Copter; Rover, Sub and QuadPlane layouts not looked at | `Tuning.tsx`, `TuningPanels.tsx`, `PidLiveGraph.tsx` |
| OSD | Done (`crates/ui/mcs-setup/src/setup/osd.rs`, `osd_items.rs`) against a fake vehicle. Which OSD shows which item, screens, grids and warnings follow ArduPilot's wiki and parameter documentation. No document gives how wide an item is, that the horizon and compass are centered on their position, nor the sidebars' size: these are guesses, and the preview was never compared with a real OSD | `OsdSetup.tsx`, `osd.ts` |
| Serial passthrough | Done (`crates/ui/mcs-setup/src/setup/passthrough.rs`, `passthrough_host.rs`), only with a fake over 127.0.0.1: never over USB, nor with a device behind it. What it changed is kept in the same `passthrough.json`, so either app puts it back | `Passthrough.tsx` |

## Settings and the rest

| Feature | State | Reference |
|---|---|---|
| Units, theme, connection, GCS id, spoken alerts, keep awake, map and terrain data, online services | Done | `src/system/` |
| UDP from other computers, such as a vehicle on Wi-Fi | Done: CONNECT listens on every network, as before; a run by script, and `--connect` without `--lan`, on this PC only. Not tried from another computer | `src/core/generated/LinkConfig.ts` (`localOnly` unset) |
| Logic functions, buttons and switches, joystick, RTK, GCS relay, plugins | Done. A joystick button asks the way SETTINGS › Confirmations says for that button; not tried with a real joystick. New: named joystick profiles and a send rate that can be changed (#403) | `src/system/`, `src/panels/joystick/` |
| Plugins' own panels | Done another way (#322): a plugin chooses a panel MCS draws from what it describes, a window of its own, or pages in the user's browser (`crates/ui/mcs-services/src/plugins/`). Protocol 2; protocol 1's pages in a web view are gone and such plugins are refused. Not tried on Linux | `src/panels/plugin/` |
| Profiles | Done (`src/profile/`, `src/settings_ui/profiles.rs`): files, presets, MCS defaults, the same format; files and layouts of the React app come in, and what can't is named. **Differs:** a screen exported here has its layout in our own form, which the React app can't read (it says so and keeps its own). A profile applies without a restart. Not tried: the Windows file dialogs | `src/layout/ProfilesEditor.tsx`, `src/profiles/` |
| The window, its menus and keys | Done (`src/window.rs`, `src/edit_menu.rs`, `src/top_bar.rs`): starts maximized, the taskbar id of the installer's shortcuts, the shortcuts, a `mcs file` opens the plan or log, Cut / Copy / Paste on a right-click in every text field, arrows at the screen strip. New: the window opens where it was left (Windows; elsewhere only its size), and by the system's choice if that monitor is gone; closing asks if the plan can't be kept or a vehicle on the link is armed (SETTINGS > Confirmations; the earlier app never asked for the latter), and a plan file given at start asks before it replaces unsaved changes (the earlier app didn't). As before, a second `mcs` is a second window, and pop-outs aren't reopened at start. Not tried: several monitors, mixed scaling, grouping in the taskbar | `src/shell/editMenu.ts`, `src/shell/Workspace.tsx`, `src-tauri/tauri.conf.json` |
| Report an issue | Done (`src/debug/report.rs`). New: file paths, user and computer names, addresses and logins are left out of what MCS adds, and what plugins wrote. In place of crash.log: the end of the last run's log, if it crashed. Not tried: opening the browser | `src/debug/ReportIssueDialog.tsx`, #16 |
| Recovery after a crash | Done for 0.11.0 (`src/guard.rs`): a panic in any part of a frame is caught, the part tried again at once, after 2 s and 5 s, then left off with a line that names it; nothing is sent or written twice, a layout is never lost, a pop-out window's panels go back. Panels and the pages of VEHICLE and SETTINGS are tried again the same way (`crates/ui/mcs-ui/src/tries.rs`), then show **Start again**. In place of a broken top bar: a plain one with the screens, CONNECT / DISCONNECT, armed state, mode and the way to the Actions (RTL). Each part tried with a made-up panic (`MCS_BREAK`). New after 0.12.0 (#311; `src/reopen.rs`, `src/lasting.rs`, `src/recovery/`): when the window itself or the graphics device fails, a new window opens in the same process, at once, after 2 s and 5 s, then the recovery page; link, recording, joystick, logic functions, RTK, relay, plugins and simulator go on. **Differs:** nothing restarts after the whole process crashes. Tried on Windows with made-up failures and a fake vehicle: no gap in heartbeats or the `.tlog`. Not tried: Linux, macOS, a graphics driver that really resets, a joystick in use | #293, #311 |
| Translations | Done (`crates/ui/mcs-ui/src/i18n/`, `locales/`): the same seven languages. **Differs:** MCS's own lines in Messages, and texts from the crates without UI (ground check, command names, readouts, the logic catalog), are in English; spoken alerts are in English where Windows has no voice for the language; Hebrew reads right to left, but the page isn't mirrored. New texts are translated by machine and not yet read by native speakers | `src/core/i18n.ts` |
| The web planner on a phone | Left for a later release, on purpose | `src/web/PhoneApp.tsx`, #119 |

## Saved data

- The Rust app keeps its files in the app's data folder (`mcs_util::app_dir::app_dir()`), with the React
  app's setting keys.
- The React app kept most settings, layouts and screens in its web view's local storage, under keys
  `mcs.<key>`: LevelDB in `%LOCALAPPDATA%\com.mcs.app\EBWebView\Default\Local Storage\leveldb`, page
  `http://tauri.localhost`. On a first start (no settings file here yet) `src/old_app/` reads it once and applies
  it like a profile. It never changes the old files, nor what is set here. If they can't be
  opened, it tries again next time, then without the layouts.
- Comes over: everything a profile holds (units, theme, connection, map types and tile servers, parameter
  groups, confirmations, Actions grid and presets, joystick, RTK bases, simulator, folders…), screens and
  layouts, profile presets, RTK and caster login, GCS relay, video streams, recent logs, new waypoints'
  defaults. Logic functions, users' buttons, plugins, Online services and the plan are files both apps share.
- Deliberately not carried over:
  - Panels there are none for here: left out of their layout, noted in the log.
  - Layouts in a format older than 0.10.0's: the new default, as 0.10.0 itself did.
  - The 3D choice, camera and antenna view of a map, and Synthetic Vision's options where nothing reads them yet: their keys
    are kept, for when it does.
  - The page, tab or function last selected, the name of the plan's file: trifles.
  - Windows a layout had popped out: their panels are back in the main window.
  - Linux and macOS: their web views keep the storage in other formats, each needing a reader of its own.
- Tried with storage a real WebView2 made from made-up settings (it is the tests' `src/old_app/fixture/`), never
  with a real user's.

## Browser

The web planner and the demo are this app as WebAssembly. *In progress*. The whole app
compiles for `wasm32-unknown-unknown`, and a check keeps it so. How it works: `crates/mcs-platform/` (which
edition it is, work beside the UI, file dialogs), `crates/mcs-web-std` (a clock, files kept in the
browser's storage) and `crates/mcs-net/src/page.rs` (requests by fetch).

- Runs in a page, on WebGL2: the planner with its maps in 2D and 3D, table, tools, graph, Antenna LOS and
  settings; the plan is kept between visits. A page has no threads, so long work goes in parts
  (`Worker::request_in_parts` in `crates/mcs-planner/src/worker.rs`).
- Left out because a browser can't do it, or its owners don't allow it: links, firmware, plugins, joystick,
  video, logs, folders, pop-out windows, radar loops, Google and Bing maps.
  The planner has no UI profiles; the demo has them, without the parts that are for a PC.
- The demo's plane is an ArduPilot in the page that speaks MAVLink (`crates/mcs-vehicle/src/demo/`), so links,
  parameters, missions and commands take the same way as a real vehicle's. It flies a sample mission from the
  start, and SIMULATE puts it at the start position. It isn't a flight model. VEHICLE has only the pages it can answer:
  no calibrations, radio, ESCs, motors, CAN, files or firmware. Its parameters are read although it is armed.
- The earlier web planner's plan and settings come over on the first visit, from the same browser
  (`src/old_app/page.rs`); its copies stay. The demo keeps its own, apart from the planner's, and starts afresh.
- Load, Save, Save as and every Export tried in Edge, with the files looked at. Saving is always a download: there is
  no picking a place in Chrome and Edge, as there was.
- Releases carry `mcs-web-planner-*.zip` and `mcs-web-demo-*.zip` (`build.yml`).
- **Two repository variables on GitHub switch the rest on** (`WEB_RELEASE` is `latest` since 2026-12-27, `PUBLISH_PLANNER_IMAGE` isn't set):
  - `WEB_RELEASE`: whose planner and demo the website shows (`pages.yml`). Unset: 0.10.0's, the earlier app's. A tag:
    that release's. `latest`: always the newest release's. The site is built again at the next release, change of
    `pages.yml` on main, or run by hand; its pages are always the latest release's.
  - `PUBLISH_PLANNER_IMAGE`: `true` publishes the planner's container at each release (`planner-image.yml`). Unset: it
    is only built and tested.
- The demo has every page, panel and setting that worked in the earlier demo, but for pop-out windows and connecting
  and disconnecting its plane (SIMULATE's Start and Stop do that). **Differs:** the earlier one also listed what it
  couldn't do, grayed out and marked "Not available in the web demo" (#134); this one leaves it out, and a hint on
  "Web demo" at the top says what needs the program.
- Phones: left for a later release, on purpose. A small touch screen gets a note, and can go on anyway.
- Not tried: WebGPU, Firefox, Safari.
- The symbols come from the same two fonts as in the Linux program, see "Release" (0.7 MB).

### MCS's own page (the "Web browser" relay endpoint, in place of #184)

SETTINGS > GCS Relay > Web browser serves this same WebAssembly program (`data-mcs="remote"`) to a paired
browser, which is one more ground station of the relay (`mcs-relay`, `page_link.rs`).

- Has: FLIGHT (map, HUD, Actions, Quick, Status, Messages, live graphs, health), MISSION with Read and Write,
  Fly To Here, SETTINGS of its own, and VEHICLE: the parameters (tree, groups, files) and the pages that are
  made of them (servo output, failsafes, battery, tuning, hardware id, preflight).
- Its parameters are read with Refresh Params only, over the list protocol: no MAVFTP, whose one session MCS on
  the PC may be using, so firmware defaults aren't known. The descriptions come from the PC's copy.
- **Differs** from #184, which showed the PC's own UI: the browser has its own Hub, layout and settings, and
  doesn't see the PC's plan, logic functions, plugins or logs.
- Not yet: OSD, calibrations, DroneCAN, MAVFTP. A page can't block: their waits have to become `async` first,
  as those of missions and parameters did (`crates/mcs-vehicle/src/wait.rs`).
- Left out on purpose: motor test and what else moves motors or flashes the board. A page stops when its tab
  is hidden or the network goes.
- Never: SIMULATE (its simulators run on the PC), plugins, joysticks, serial ports.
- HTTPS when it is open to the network, with a certificate MCS makes: browsers warn the first time, and the
  user compares its fingerprint. Plain HTTP for this PC only. No phone layout. A browser gets its map tiles itself, from the internet.

## Release

- Windows installer and portable zip, Linux `.deb` / `.rpm`, macOS: `scripts/package.mjs`. The checks on a PR
  build them. The Windows ones were also built locally, but the installer was never run.
- The checks update an installed 0.10.0 silently and pass on Windows, Ubuntu 22.04 and Fedora 43: same
  folder, one entry, user files kept, MCS starts, and on Windows it uninstalls
  (`packaging/windows/test.ps1`, `packaging/linux/test-upgrade.sh`). An earlier Windows run hung there with
  its log lost; never explained, not seen again. The installer's windows, and updating while MCS runs, are
  untested. To run them without the next push cancelling them: `gh workflow run check.yml --ref <branch>
  -f packages=true`.
- Linux symbols on tabs and buttons: from DejaVu Sans (`crates/ui/mcs-ui/src/theme.rs`; the packages depend on it), and from
  Noto Emoji (OFL) and emoji-icon-font (MIT), which egui's `monochrome_emoji_fonts` puts into the Linux program
  and the browser build only (0.7 MB). Bundling these two is a choice that can be reversed: remove the `egui` lines for Linux and
  wasm32 in `Cargo.toml`, and ⌖ ⏮ ⏸ 📁 📄 📌 🔒 🔓 need drawn icons instead.
- On Linux the command is `mcs-gcs`, because Mono already has an `mcs`.
- Linux prereleases have `~` in the version (`0.11.0~nightly…`), so that the release sorts after them.
- Every bundled package has its license text (`THIRD-PARTY-NOTICES.txt`).

## Never tried

These have only met fakes or scripted input. Try them before a release; on hardware, propellers off.

- A real vehicle: any link, commands, calibrations, motor test, firmware install, DroneCAN adapters.
- Serial passthrough over USB with a GPS or a radio behind it; the OSD page beside a real OSD.
- A real gamepad, RTK base, NTRIP caster, and the spoken alerts out loud.
- Real logs, real SITL, RealFlight.
- Quick clicks and edge dragging with a real mouse, several monitors with different scaling, Wayland.
