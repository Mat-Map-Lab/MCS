# MCS architecture

How MCS is put together: what runs where, and which file holds what. The rules for each area
are in the skills that `AGENTS.md` routes to; this page is the map.

## What MCS is

**MCS (Mission Control System)** is a ground control station for ArduPilot (Plane, QuadPlane/VTOL,
Copter, Rover/Boat, Sub) and PX4 vehicles over MAVLink. It is meant to replace Mission Planner
for its users: faster, less crash-prone, easier to customize, with a familiar layout.

One Rust program: egui for the window, wgpu for the maps, the library crates below for the rest.
More on the window, the maps and the panels: `docs/frontend.md`. The earlier app (React in a Tauri
window) is the tag `react-reference`; comments that name `.ts` / `.tsx` files mean it.

## Code layout

**Which crate a module goes in.** Each crate has one job, and a new module goes in the crate
whose name it fits; if none fits, ask before stretching one or adding a crate:

| Crate                   | Holds                                                                                                                                                                                                                                         | Depends on                                                                                                                                                                     |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `mcs-util`              | helpers that know nothing about vehicles, maps or the UI (zip reader, log throttle)                                                                                                                                                           | nothing of ours                                                                                                                                                                |
| `mcs-geo` | distances, bearings and great circles on the Earth, UTM / MGRS, Earth-centered positions, Web Mercator, lines with fewer points; arithmetic only | nothing of ours |
| `mcs-net`               | the one gate for requests to outside services: the service table, the HTTP client (RFC #148)                                                                                                                                                  | nothing of ours                                                                                                                                                                |
| `mcs-mission`           | mission data with no I/O: the model, the command catalog, `.mission`, `.waypoints`, `.plan`, KML and GIS files                                                                                                                                | `mcs-geo`, `mcs-util`                                                                                                                                                          |
| `mcs-vehicle` | talking to vehicles: link, Hub, telemetry, the mission protocol, params | `mcs-geo`, `mcs-util`, `mcs-mission`, `mcs-dataflash` (a .bin played back), `mcs-ulog` (a .ulg played back) |
| `mcs-relay` | the GCS relay: other ground stations sharing the vehicle link, what each may send, and what MCS answers them itself | `mcs-util`, `mcs-vehicle` (whose Hub knows only its `LinkTap`) |
| `mcs-dronecan` | DroneCAN: nodes, their parameters, firmware updates, over MAVLink, SLCAN or multicast; the fake vehicle for development | `mcs-firmware` (.apj files and the manifest), `mcs-net`, `mcs-vehicle` |
| `mcs-param-docs` | ArduPilot's documentation of parameters and logged messages, downloaded for the vehicle's firmware and kept | `mcs-net`, `mcs-util`, `mcs-vehicle` (which firmware) |
| `mcs-sitl` | ArduPilot's simulator: downloading, starting and stopping it, the relay to RealFlight | `mcs-net`, `mcs-util`; `mcs-vehicle` only for its tests |
| `mcs-map`               | what the map draws and the data folder keeps: tiles, overlays, terrain                                                                                                                                                                        | `mcs-geo`, `mcs-util`, `mcs-net`                                                                                                                                                          |
| `mcs-logic`             | logic functions, beside the link                                                                                                                                                                                                              | `mcs-vehicle`                                                                                                                                                                  |
| `mcs-platform` | what MCS does with the PC it runs on, alike on the desktop and in a browser: work beside the UI, file dialogs, saved settings; no egui | `mcs-util` |
| `mcs-planner` | the plan being edited, and what follows from it: legs and loiters as flown, surveys, runways, constraints, the ground check, line of sight, the expected path; no egui and no vehicle link: texts and colors are made where they are shown | `mcs-geo`, `mcs-map`, `mcs-mission`, `mcs-platform`, `mcs-util` |
| `mcs-video-ui` (`crates/ui/`) | video on screen: the Video panel, the user's streams, their players, decoding with Windows' own decoders; not in a browser | `mcs-net`, `mcs-platform`, `mcs-ui`, `mcs-video` |
| `mcs-render` (`crates/ui/`) | drawing on the graphics card: map tiles, lines, markers, the 3D view's terrain, cameras and vehicle models; what a map shows and why is the app's | `mcs-geo`, `mcs-map`, `mcs-net`, `mcs-platform`, `mcs-ui`, `mcs-vehicle` (a vehicle's class) |
| `mcs-review` (`crates/ui/`) | REVIEW's panels: a flight log's graph, fields, parameters and messages, its search and summary, playback; its map is the app's | `mcs-dataflash`, `mcs-mission`, `mcs-pages`, `mcs-param-docs`, `mcs-platform`, `mcs-setup` (downloading a log), `mcs-ui`, `mcs-ulog`, `mcs-util`, `mcs-vehicle` |
| `mcs-hud` (`crates/ui/`) | the flight panels: the HUD and its editor, live graphs (Data Graph, Gyro / Accel), Quick and Status, Link Stats | `mcs-pages`, `mcs-platform`, `mcs-setup` (PID loops), `mcs-ui`, `mcs-util`, `mcs-vehicle`, `mcs-video-ui` (not in a browser) |
| `mcs-services` (`crates/ui/`) | what runs beside flying, with its pages and panels: logic functions, joystick, RTK, relay, plugins, AI assistants, the Actions tab, the simulator, the voice | `mcs-geo`, `mcs-joystick`, `mcs-logic`, `mcs-map`, `mcs-mcp`, `mcs-mission`, `mcs-pages`, `mcs-planner`, `mcs-platform`, `mcs-plugin`, `mcs-relay`, `mcs-rtk`, `mcs-sitl`, `mcs-ui`, `mcs-util`, `mcs-vehicle` |
| `mcs-setup` (`crates/ui/`) | the VEHICLE pages: parameters, failsafes, calibrations, motor test, firmware, files, DroneCAN; what keeps the vehicle from arming | `mcs-dronecan`, `mcs-firmware`, `mcs-net`, `mcs-pages`, `mcs-platform`, `mcs-ui`, `mcs-util`, `mcs-vehicle` |
| `mcs-pages` (`crates/ui/`) | what the pages and panels share: the vehicle's parameters, sending commands, messages, live graphs, opening outside links, where telemetry logs go, the frame of the setup screens; no page itself | `mcs-geo`, `mcs-net`, `mcs-param-docs`, `mcs-platform`, `mcs-ui`, `mcs-util`, `mcs-vehicle` |
| `mcs-ui` (`crates/ui/`) | what every part of the window is made of: theme, confirmations, toasts, units, text and its translations (`locales/`, packed by build.rs); no panel or map | `mcs-geo`, `mcs-platform`, `mcs-vehicle` (which quantity a readout is) |
| `mcs-plugin`            | plugins: programs outside MCS that it starts and supervises; their panels' views, and their pages for the browser                                                                                                                              | `mcs-util`                                                                                                                                                                     |
| `mcs-dataflash`         | reading ArduPilot DataFlash logs (.bin): the index, fields' values, thinning for a graph, line fits; the mission in a log (CMD) as plan rows                                                                                                  | `mcs-mission`                                                                                                                                                                  |
| `mcs-ulog`              | reading PX4 ULog files (.ulg): the index, fields' values, parameters, texts, flight paths; answers with `mcs-dataflash`'s REVIEW types                                                                                                        | `mcs-dataflash`                                                                                                                                                                |
| `mcs-joystick`          | joystick / gamepad control: reading game controllers (XInput, raw HID), axis → channel arithmetic, the sender's thread and safety rules; no MAVLink (the Hub builds the messages)                                                             | nothing of ours                                                                                                                                                                |
| `mcs-rtk`               | RTK corrections for the vehicle's GPS: RTCM 3 from a base GPS (serial; u-blox survey-in and fixed position), an NTRIP caster (through `mcs-net`), TCP or UDP; no MAVLink (the Hub sends GPS_RTCM_DATA)                                        | `mcs-geo`, `mcs-net`                                                                                                                                                           |
| `mcs-video`             | receiving video for the Video panel and the HUD: RTSP cameras, RTP over UDP, WebRTC (WHEP), MJPEG, and the HTTP requests of HLS and video files; nothing is decoded here                                                                            | `mcs-net`                                                                                                                                                                      |
| `mcs-firmware`          | flashing flight controllers: firmware files (.apj, .px4), the USB bootloader protocol, finding the bootloader's port, ArduPilot's firmware manifest, installing a bootloader through the STM32's DFU mode (nusb), fakes for tests; no MAVLink | `mcs-net` only with its `net` feature (downloads; off for `mcs-flash`)                                                                                                         |
| `mcs-flash`             | the `mcs-flash` command-line tool: flash a board from a firmware file, or install a bootloader through DFU (only arguments and printing here); never online                                                                                   | `mcs-firmware` (without `net`)                                                                                                                                                 |
| `mcs` (`src/`) | the app: window, panels, pages, map drawing (egui, wgpu), and wiring the crates together | all but the command-line tools, `mcs-serve` and `crates/dev/` |
| `mcs-convert`           | the `mcs-convert` command-line tool: plan files between formats (`mcs-mission` `convert`; only arguments and files here); reads the mission in a .bin or .tlog                                                                                | `mcs-mission`, `mcs-dataflash`, `mcs-vehicle`                                                                                                                                  |
| `mcs-mcp` | mission planning for AI assistants (Model Context Protocol): the tools, on `.mission` files or on the plan open in the app, the app's endpoint for that (127.0.0.1), and the `mcs-mcp` command-line tool assistants start; nothing reaches a vehicle | `mcs-mission`, `mcs-planner`, `mcs-util` |
| `mcs-web-std` | what Rust's `std` lacks in a browser: a clock, files (kept in the browser's storage), waits that never block; every other crate takes it for `std` there, and only there | nothing |
| `mcs-serve` | a small web server of static files, std only, for a browser build | nothing |
| `mcs-size` (`crates/dev/`) | the `mcs-size` developer tool: what the program and its browser version are made of, by crate, module and function | nothing of ours |

`mcs-vehicle` and `mcs-map` never depend on each other (SITL gets terrain as a function).
`crates/mcs-net/tests/crate_layers.rs` holds this table's dependencies and fails on any other.

A crate with UI code (it depends on egui or wgpu) goes in `crates/ui/`; a tool only for
developing MCS, never shipped, in `crates/dev/` (no other crate uses it); every other one in `crates/`; the
same test checks it. The app's UI moves there in steps (RFC #323).

```
Cargo.toml              the `mcs` app package, the workspace (crates/) and the shipped profiles
src/                    the app
  main.rs, lib.rs       the command line; the window, `App`, and which panel draws what
  screens.rs, dock.rs, tiling.rs, popout.rs, window_drag.rs, top_bar.rs   screens, tiled panels, OS windows, the top bar
  connection.rs, telemetry.rs   connecting, watching the Hub
  closing.rs           what is asked before the window closes
  maps.rs, map_view.rs, map_world.rs, map_edit.rs, map_ui/   the maps, and what lies over them
  mission_ui.rs, mission/   the plan's panel, its table, its drawing on the maps, its files
  log_map.rs, debug/    the map of a flight log; the system log and link panels
  web.rs                the page's start, in a browser
  web_page.rs           the page MCS serves to browsers, built in by build.rs (packages only)
  settings_ui/, profile/   the SETTINGS pages; the setup as `.mcsprofile` files and presets
  old_app/              brings over what the React app kept, on a first start
  guard.rs, reopen.rs   catching a panic in a part of the frame; one window after another when the window itself fails
  lasting.rs            what outlives a window: services, simulator, parameters, messages, the selected vehicle
  recovery/             the page that opens after four failures in a row: no map or graphics code (a test checks)
  script.rs, trial.rs   `--do` steps and pictures for trial runs
examples/               fake vehicles and logs for trying the app; examples/plugins/
tests/                  the app's tests with a fake vehicle on 127.0.0.1
packaging/, scripts/    the packages (`mcs-packaging`), building and checking
site/                   the website and user guide (`mcs-docs`)
crates/ui/mcs-ui/  what every part of the window is made of; the app has it under its old paths (`crate::theme`)
  src/theme.rs, units.rs, coords.rs   colors and fonts, display units, positions
  src/i18n/, bidi.rs    the languages and `tr!`; Hebrew
  src/confirm.rs, confirm_styles.rs, button_color.rs   risky buttons and how each asks
  src/icons.rs, toast.rs, shown.rs, draw.rs, job.rs   pictures on buttons; toasts; the window now open; text drawn by hand (and `draw::testing::Hand` for tests); one piece
                        of work off the UI thread
crates/ui/mcs-review/   REVIEW's panels; the app has it as `crate::review`, and its map in `src/log_map.rs`
  src/lib.rs, state.rs  `LogPanels`; `Review`: the one log all of them show
  src/graph.rs, fields.rs, params.rs, messages.rs, playback.rs   a panel each
  src/start.rs, summary.rs, search.rs   opening a log, what is in it, finding one
crates/ui/mcs-hud/   the flight panels; the app has it as `crate::hud`, `crate::plots` and `crate::readouts`
  src/lib.rs, draw.rs, tapes.rs, layout.rs, items.rs, background.rs   the HUD, its elements, and what is behind it
  src/editor/           SETTINGS > AHRS / HUD
  src/plots/, readouts.rs, link_stats.rs   the panels with live graphs; Quick and Status; Link Stats
crates/ui/mcs-services/   what runs beside flying; the app has it as `crate::services`, `crate::actions` and `crate::sim`
  src/lib.rs            `Services`: all of them, started, polled and stopped together
  src/logic/, joystick/, rtk/, relay/, plugins/   each with its page or panel
  src/actions/, confirm_editor.rs   the Actions tab and its editor; how each risky button asks
  src/sim/              the simulator's panels, and starting it
  src/speech.rs, spoken.rs, sound.rs, store.rs   the voice, what it says, chimes; saving their files
crates/ui/mcs-setup/   the VEHICLE screen; the app has it under its old paths (`crate::vehicle`, `crate::setup`)
  src/vehicle/          the screen, and the pages that change parameters
  src/setup/            the pages that act on hardware, each with its work beside it
  src/health.rs, gcs_id.rs   what keeps the vehicle from arming, vibration; MCS's own system id
crates/ui/mcs-pages/   what pages and panels share; the app has it under its old paths (`crate::params`)
  src/params/           `Params`: the list read from the vehicle, edits, docs, reading and writing
  src/setup_screen.rs   the frame of SETTINGS and VEHICLE, and `Cx`: what a page may use
  src/commands.rs, transfer.rs, messages.rs   sending commands, one mission transfer at a time; Messages
  src/registry.rs, screen.rs   every panel and every screen there is
  src/motion.rs, playback.rs   vehicles between two messages; what others do while a log plays
  src/graph.rs, tlog.rs   what draws a live graph; the folder telemetry logs are recorded in
crates/ui/mcs-video-ui/   the Video panel; the app has it as `crate::video` (a browser has `src/no_video.rs`)
  src/lib.rs, form.rs, source.rs   the panel, the form of a stream, the user's streams
  src/player.rs, play.rs, mf.rs   the players, once for all that show a stream; Windows (Media Foundation) decodes
crates/ui/mcs-render/   drawing maps on the graphics card; the app has it under its old paths (`crate::gpu`)
  src/gpu.rs, map.wgsl, line.rs, line.wgsl, markers.rs, markers.wgsl   the 2D map, its lines and markers
  src/tiles.rs, cache.rs   loading tiles, and which are on the graphics card
  src/terrain.rs, terrain_gpu.rs, terrain.wgsl, heights.rs, vehicle_models.rs   the 3D view
  src/camera.rs         where a 2D map looks
crates/mcs-platform/   the PC it runs on; the app has it as `crate::platform` and `crate::settings`
  src/lib.rs, desktop.rs, browser.rs   work beside the UI, file dialogs, downloads: a thread, or a page's turns
  src/settings.rs       saved settings: `Key`, each declared once with its default
crates/mcs-planner/   the plan and what follows from it; the app has it as `crate::plan` and in `crate::mission`
  src/plan.rs, plan/    `Plan`: the lists being edited, each with its selection, one undo history; its runways, overlay shapes
  src/ardupilot.rs      ArduPilot's own numbers that missions are flown by (defaults, limits) and the lines it flies
                        between waypoints, and where they are from
  src/analysis.rs       `Analysis`: everything worked out from a plan, once per change
  src/leg_path.rs       the line a leg follows for the firmware planned for: its points, length and bearing, for all that need them
  src/leg_lines.rs      a leg as each line it can be, for Leg comparison
  src/terrain_legs.rs, radii.rs, jumps.rs, spline.rs, tangent.rs, route.rs   legs and circles as flown
  src/survey.rs, survey_rows.rs   surveys, and the rows made from them
  src/constraints.rs, fallbacks.rs   locks between waypoints; what the firmware uses for 0
  src/ground_check.rs, los.rs, expected_path.rs   the long work, each on a thread (`worker.rs`); the
                        ground is given to it (`GroundSource`), and so is how to ask for a frame (`Wake`)
  src/kept.rs           the plan kept between runs
crates/mcs-util/   helpers with no MCS knowledge
  src/zip.rs            tiny zip reader (one stored/deflated entry): KMZ, zipped shapefiles, terrain .hgt.zip
  src/log_throttle.rs   first line now, then at most one per period with a skipped count
  src/local_time.rs     the PC's local date and time (Windows GetLocalTime), for file names
  src/file.rs           writing a file whole, never half; `write_synced` also survives a power cut
  src/sync.rs           `lock`: a mutex's value also after a panic
  src/job.rs            Windows kill-on-close job object (SITL, plugins: never outlive MCS)
crates/mcs-geo/    distances, bearings, great circles, wrapping angles (lib.rs); utm.rs (with MGRS), ecef.rs (WGS84 ECEF ↔
                   latitude / longitude / height), wgs84.rs (its ellipsoid), mercator.rs (web maps),
                   simplify.rs (a line with fewer points: Douglas-Peucker)
crates/mcs-net/    the one gate for outside requests (RFC #148); vehicle links never use it
  src/lib.rs            the HTTP agent, the honest User-Agent (`set_app_version`), each service's
                        timeouts, refusals (`NetError`), request counts (`stats`)
  src/services.rs       `SERVICES`: every outside service, its group, hosts and timeouts; a request
                        to a host not its service's is refused
  src/config.rs         the state (Online / Mirrors only / Off), each group's On / Ask / Off, mirrors,
                        this session's answers; `decide` (network.json, overlaid by the policy)
  src/policy.rs         the administrator's policy: HKLM\Software\MCS, or mcs-policy.json beside mcs.exe
  src/backoff.rs        a service refusing (429, radar 403) or an address failing is left alone a while
  src/proxy.rs          the proxy: policy, HTTPS_PROXY / HTTP_PROXY, else Windows' (WinHTTP, PAC)
  src/metered.rs        whether Windows says the connection is metered (large downloads ask first)
  tests/one_gate.rs     fails if another crate depends on an HTTP client or names one
  tests/crate_layers.rs  fails if a crate depends on one of ours, or on egui / wgpu, that isn't listed for it
crates/mcs-mission/   mission data, no I/O (so it can run as WebAssembly)
  src/lib.rs            the model: Mission (home kept apart), MissionItem, MissionKind (mission / fence / rally)
  src/mav_cmd.rs, mav_frame.rs   MAVLink's command and frame numbers, under its names
  src/kml.rs            Google Earth .kml / .kmz shapes (fences, surveys, overlays) from the file's bytes (KMZ via mcs-util zip);
                        the plan written as .kml (export)
  src/gis.rs, gis/      shapes from GeoJSON, shapefiles and GPX (WGS 84 only), the plan written as GeoJSON; every file with shapes is read through it
                        (why it is so: docs/gis-files.md)
  src/mission_commands.rs  command catalog: FIXED columns → P1-P4 slot per vehicle (tested; that every id is a
                        MAVLink command is tested in mcs-vehicle, which has the dialect)
  src/wpfile.rs         .waypoints (QGC WPL 110) read/write, byte-identical to Mission Planner
  src/missionfile.rs    .mission (MCS's plan file, JSON, versioned): every list, surveys, overlays, ground
                        stations (Antenna LOS), locks;
                        tests/fixtures/ holds a file per version; parse_any tells opened files apart,
                        export writes the formats below
  src/convert.rs        any plan format read into a PlanFile and written from one (mcs-convert, tests)
  src/qgcplan.rs        QGroundControl .plan read / write (from QGC's file format docs; gaps noted there)
crates/mcs-convert/  mcs-convert.exe: `mcs-convert <in> <out>`, `info`, `validate` (--help); also reads .bin / .tlog; tests/cli.rs
crates/mcs-flash/  mcs-flash.exe: `mcs-flash <file.apj>`, `info`, `identify`, `bootloader <file_bl.bin>`, `ports` (--help); tests/cli.rs
crates/mcs-mcp/  mcs-mcp.exe, which an AI assistant starts and talks to on stdin / stdout; tests/program.rs
  src/rpc.rs, tools.rs  the protocol (with and without a handshake); the tools as the assistant reads them
  src/ops.rs, view.rs   what each does to a `Plan`, all of it or nothing, one undo step; a plan as it is read, and checked
  src/files.rs, live.rs   the plan is a file's, or the app's: its endpoint, open while SETTINGS > AI assistants
                        allows it (`crates/ui/mcs-services/src/mcp.rs` does the calls between two frames)
crates/mcs-serve/  a web server for one folder: GET / HEAD, never outside it; std only
crates/dev/mcs-size/  `cargo run -p mcs-size`: what mcs.exe (its linker's map) and the browser version (its WebAssembly) are
                        made of; builds both in target/size/, writes report.html there, a tree and a treemap
crates/mcs-vehicle/   all vehicle/link logic, no UI dependency (unit + integration tested); re-exports
                        mcs-mission's kml / mission_commands / wpfile under their old paths
  src/link.rs           transports (serial/UDP/TCP), reader + GCS-heartbeat threads, LinkConfig
  src/serial.rs         serial ports read without holding up sends (Windows runs one operation at a time)
  src/usb_autopilot.rs  an autopilot plugged in but not connected: heard by listening, restarted into its bootloader
  src/hub.rs            Hub: owns the link, per-vehicle state, commands (arm, mode, RTL…), events;
                        every component heard but ground stations (`Snapshot.components`,
                        e.g. 1-QUADROTOR, 1-ADSB), `component_target`
  src/reconnect.rs      a serial link that dropped (the board rebooted): a thread that opens it again when its
                        COM port is back, gives up after 60 s (`LinkStatus.reconnecting`, SETTINGS > General)
  src/rtcm_inject.rs    an RTK correction frame (mcs-rtk) as GPS_RTCM_DATA: fragments of 180, at most 4 (`Hub::send_rtcm`)
  src/link_tap.rs       LinkTap: the one listener that hears every message on the open link, both ways, and sends under
                        another station's ids (mcs-relay); the Hub knows nothing else of the relay
  src/page_link.rs      a browser's end of the relay (mcs-relay): the WebSocket as a link of the Hub, opened again after a loss
  src/wait.rs           waits for the vehicle that block a thread on the desktop and are awaited in a page (missions,
                        parameters, setup commands)
  src/vehicle.rs        VehicleState: telemetry decoded into SI units and degrees (≈ MP CurrentState)
  src/ardupilot.rs      ArduPilot's own numbers that MCS has to match, and where they are from
  src/calibration.rs    VEHICLE setup commands (accel / gyro / level / baro / compass calibration, reboot, fast
                        RC) and what a calibration reports (ACCELCAL_VEHICLE_POS, MAG_CAL_*), BATTERY_STATUS
  src/modes.rs          flight-mode tables per firmware
  src/mission.rs        MAVLink mission protocol download/upload (retries; Write Fast sends ahead), for the three lists
                        (mcs-mission's MissionKind: mission / fence / rally, by mission_type)
  src/params.rs         parameters: download (MAVFTP param.pck with defaults, else PARAM_REQUEST_LIST
                        + gap re-requests), set (PARAM_SET confirmed by echo), commit, .param files
  src/ftp.rs            MAVLink FTP client: list, burst read (lost packets re-read singly), write (checked
                        by the vehicle's CRC32), mkdir / rmdir / delete / rename, CRC32, cancel; one
                        conversation at a time (a lock; the param download only tries it)
  src/log_download.rs   the vehicle's onboard logs over MAVLink's log messages (LOG_REQUEST_DATA: one request
                        streams the whole log, some 4x MAVFTP's speed on USB): list, download, lost
                        packets asked for again the quicker way for this link and vehicle; disarmed only
  src/log_fake.rs       a vehicle's side of it (no I/O) for tests/log_download_loopback.rs and
                        sim_vehicle
  src/demo/             the web demo's vehicle: a pretend plane that speaks MAVLink (pages and tests only)
  src/ftp_fake.rs       in-memory MAVLink FTP server (no I/O) for tests/ftp_loopback.rs and
                        sim_vehicle's SD card
  src/serial_passthrough.rs  ArduPilot's serial passthrough (SERIAL_PASS1 / PASS2 / PASSTIMO): checks, start,
                        restore, the autopilot's USB port and its board's second one
  src/passthrough_fake.rs  an autopilot's side of it (no I/O) for tests/passthrough_loopback.rs
  src/terrain.rs        answers the autopilot's terrain requests (TERRAIN_REQUEST → TERRAIN_DATA) from
                        the app's `TerrainSource` (SRTM) on a paced sender thread; the vehicle's
                        TERRAIN_REPORT and what MCS couldn't send (`VehicleState.terrain*`)
  src/adsb.rs           ADS-B traffic: ADSB_VEHICLE from any system on the link, per ICAO address, in
                        SI, forgotten after 60 s (at most 500)
  src/texts.rs          long texts (STATUSTEXT in pieces) put back together, for the Hub's events,
                        the readouts and the banner alike
  src/sources.rs        HUD user items' extra value sources (GPS 2, IMUs, ESCs, batteries, named
                        values…): one row each; snapshots carry only the watched ones; `clear()` starts a
                        new epoch, so an answer asked for on the last link isn't kept
  src/graphs.rs         live graphs (FLIGHT: Data Graph, Gyro / Accel): the last 10 minutes of the values the
                        UI asks for, one sample per message carrying them (sources.rs `carrier`), at its
                        arrival (a played log's time); the rate graphs want of the vehicle
                        (SET_MESSAGE_INTERVAL, halved when denied) and its own rate back afterwards
  src/inspector.rs      MAVLink Inspector: latest copy, rate and bandwidth of every message type per
                        component, in (reader) and out (Link's sent hook, as gcs_sysid()/190); field text
                        from the messages' serde form, only for the ones the panel has open
  src/link_stats.rs     Link Stats: bytes, packets, losses (sequence gaps per sender), longest gap and
                        RADIO_STATUS of the open link, second by second for 10 minutes (a played log's time)
  src/tlog.rs           telemetry logs (.tlog, Mission Planner's format: 8-byte big-endian µs + the
                        MAVLink frame): the Recorder the Hub runs per link (writer thread; filed under
                        <vehicle type>\<sysid>\ on close), the frame reader (skips damaged bytes)
  src/open_log.rs       a flight log opened from disk, read once and shared by REVIEW and the player: the
                        .bin (mcs-dataflash) or .ulg (mcs-ulog) parsed or the .tlog indexed, its playback made from that on
                        first ask; `open` hands out the one open already (weakly held, per path, re-read
                        when the file changed); one time axis (a .bin's first record, a .ulg's start of
                        logging, a .tlog's first message)
  src/playback.rs       playing a .tlog (or a .bin or .ulg, below) as a link (`LinkConfig::Tlog`, nothing sent): the log indexed
                        once (mission / fence / rally transfers and parameters, PARAM_VALUE and FTP
                        param.pck, found in it answer the usual reads), the Player thread (pace,
                        speed, seek: Restart + the latest state before the new moment; messages that add up,
                        such as a text, come as `LinkEvent::History`)
  src/dataflash_playback.rs  a DataFlash .bin played back: its messages (mcs-dataflash) turned into the
                        MAVLink the vehicle would have sent, streams at most 10 Hz, as a .tlog's bytes
                        (heartbeats from MODE / EV, PARM as a parameter list, CMD as a mission download)
  src/ulog_playback.rs  a PX4 .ulg played back the same way: its topics (mcs-ulog) turned into what PX4's
                        MAVLink module sends; its version, and its flight modes by MAVLink number
  src/log_sender.rs     what both share: the messages written, heartbeats, stream rates, units, start time
  src/tlog_review.rs    a .tlog for REVIEW (from playback's index): the vehicle's messages as
                        fields, values, texts with severity, modes, parameters, GPS / EKF paths, the
                        mission sent and items reached
  src/firmware_version.rs  the vehicle's firmware version (AUTOPILOT_VERSION, asked for by the hub
                        on connect; else the "ArduPlane V4.5.7" banner)
  tests/                hub_loopback, mission_loopback and the like (fake vehicles, loopback only)

crates/mcs-sitl/   ArduPilot's simulator
  src/lib.rs            SITL download/start/stop (MP's Windows builds), kill-on-close job object;
                        stable binaries copied from the installer's bundle (`with_bundled`) first;
                        `SitlOptions.custom_binary` (user's own build; non-.exe copied to custom\),
                        `params_file` (user's .parm, last in --defaults so it wins: `defaults_arg`)
                        and `extra_args` (appended, `split_args`) from the SIMULATE page
  src/flightaxis_relay.rs  between SITL and RealFlight Link (127.0.0.2:18083): RealFlight's world
                        turned so the aircraft starts facing SitlOptions.heading (true north)
                        and a log of which side stood still (RealFlight slow or not answering,
                        SITL quiet), throttled, with a summary when it stops
  tests/                sitl_live (mission + fence/rally), sitl_params_live and others (real ArduPlane;
                        #[ignore], internet first time)

crates/mcs-param-docs/   ArduPilot's documentation of parameters and logged messages
  src/param_meta.rs     parameter docs: ArduPilot apm.pdef.xml for the release the vehicle runs
                        (else the closest, else the latest; cached per release in
                        %LOCALAPPDATA%\MCS\params), Mission Planner's installed XML last; offline
                        downloads and the UI profile part (export / import)
  src/log_meta.rs       onboard log docs: what each logged message and field is (ArduPilot's LogMessages.xml for
                        the vehicle, downloaded weekly at most, kept in the parameter docs' folder for offline)

crates/mcs-dronecan/   DroneCAN, on mcs-vehicle's public API
  src/                  DroneCAN (UAVCAN v0): dsdl (parser + signatures of the vendored dsdl/ folder,
                        MIT, built in by build.rs), codec (bit-exact encode / decode), transfer (CAN
                        ids, multi-frame split / reassembly, CRC), iface (SLCAN serial, MAVLink CAN
                        through the Hub, multicast, in-memory loopback), session (node table, GetNodeInfo,
                        LogMessage, DNA server, file server, param get/set/opcode, restart, inspector,
                        stats, .can log), update (firmware images, ArduPilot manifest, CubePilot),
                        passthrough (RTCM / u-center tunnel on 127.0.0.1), fake (a node for
                        tests/dronecan_loopback.rs)
  examples/sim_vehicle.rs  fake vehicle for development (no SITL needed)

crates/mcs-map/    maps and terrain, nothing vehicle-side (uses mcs-geo, mcs-net and mcs-util only; mcs-vehicle
                        never depends on it: SITL gets terrain as a function)
  src/tiles.rs          map tiles from Mission Planner's cache (+ optional download into it);
                        root switchable at run time (`set_root`, data folder); open layers, Google /
                        Bing download policy (`TilePolicy`), user tile servers (`CustomTileServer`)
  src/frame_loop.rs     loop overlays: frame layer names (`<base>@<unix seconds>`), the memory-only
                        frame cache, a user loop server's frames (`LoopSpec`, `{time}` formats)
  src/radar.rs          IEM and NOAA radar for the maps' overlay menu: tile URLs, newest frame /
                        raster catalog, each frame's rasters
  src/srtm.rs           terrain elevation from MP's SRTM .hgt cache (folder switchable: `set_dir`);
                        `lookup(lat, lon, fetch)` downloads missing 1° squares as MP does (terrain.ardupilot.org
                        SRTM1 then SRTM3, one at a time ≥1 s apart, listings cached a week in MP's format,
                        ocean = on no list; none while offline: `set_online`, the gate). Never blocks:
                        answers `Downloading`, ask again
  src/terrain_tiles.rs  the AWS Terrain Tiles (Mapzen Terrarium PNGs) in `<data>\terrarium\z\x\y.png`:
                        `lookup` (level 12), `tile` (any level); downloads on demand, a few at once,
                        through the gate (service TerrainTiles)
  src/terrain_source.rs  which dataset answers (`TerrainSettings`, SETTINGS > General): every lookup
                        names its `TerrainUse` (maps, mission, vehicle, sitl); the other dataset
                        fills gaps per use when allowed. Plugins always get the SRTM folder
  src/terrain_heatmap.rs  the maps' Terrain overlay: Terrarium PNG elevation tiles (levels 9-14) from
                        the chosen dataset: SRTM through its own memory-capped cache of thinned grids
                        (not Srtm's), missing squares via `Srtm::lookup`, or the Terrain Tiles pixel
                        for pixel; `range` = lowest / highest ground in a view for the color scale,
                        `generation` when terrain arrived or the setting changed
  src/coverage.rs       what the data folder holds, for the maps' Offline coverage layer: a layer's
                        cache read once off the UI thread into a `TileIndex` (counts per tile 8
                        levels down), kept current by `TileStore` as tiles are written; SRTM squares
                        and Terrain Tiles on disk, and the outline of a set of squares
  src/antenna_los.rs    a map's Antenna LOS, 2D and 3D (from the Antenna LOS plugin): terrain between the
                        GCS antenna and points along a path (geometric line, a part of the first Fresnel
                        zone, Earth curvature with k). The ground stations and radio are the
                        plan's
crates/mcs-logic/  logic functions in Rust, on mcs-vehicle's public API only (mcs-vehicle never depends
                        on it): model (rules as stored / exported), catalog (inputs + actions: editor
                        labels and values), engine (pure: activation, hold, chains, repeat guards; tested
                        with a passed-in clock), runner (thread beside the link: evaluates 20 Hz, asks,
                        sends, LogicEvent to the UI), store (%LOCALAPPDATA%\MCS\logic.json);
                        tests/logic_loopback (fake ArduPlane on loopback)
crates/mcs-relay/  the GCS relay, on mcs-vehicle's public API (mcs-vehicle never depends on it)
  src/lib.rs            Relay (SETTINGS > GCS Relay): other ground stations share the link through
                        endpoints (UDP server / UDP to an address / TCP server / serial / web browser); per
                        endpoint monitor (nothing to the vehicle, commands refused at once) or control (sent
                        under the secondary's ids, `Link::send_as`); parameter / mission / message
                        reads answered from what MCS overheard, never asked of the vehicle by the relay
                        `Relay::attach` makes it the Hub's LinkTap; the app does, before anything connects
  src/web.rs            the web browser endpoint: an HTTP server for MCS's page (`Relay::set_page`), pairing by a
                        code, and the page's MAVLink over a WebSocket; its system id is given here
  src/certificate.rs    HTTPS when that endpoint is open to the network: MCS's own certificate, made once and
                        kept (`Relay::set_folder`), known by the fingerprint shown beside the pairing code
  src/wire.rs           a browser's connection, plain or encrypted (rustls)
  src/web_none.rs       web.rs in a browser: nothing is served
crates/mcs-dataflash/  ArduPilot DataFlash logs, no vehicle, map or UI knowledge
  src/log.rs            one pass over the file: where each message is and its time (damaged bytes skipped), FMT /
                        FMTU / UNIT / MULT (units; instances split: GPS[0], GPS[1]); a field's values decoded when
                        first asked for and kept; parameters (PARM), texts (MSG), modes (MODE), the mission (CMD), paths (GPS, POS), the
                        mission as stored (CMD) and its items as they started (MISE, else "Mission: n" texts);
                        every record in time order with its fields (`records`, for playback)
  src/codes.rs          ArduPilot's names for logged errors (ERR subsystems, codes) and events (EV), and how
                        serious each is (log.rs: `events()`)
  src/series.rs         a field thinned for a graph (each pixel column's first, lowest, highest, last sample),
                        least-squares line fit over a stretch
  src/synth.rs          writes small DataFlash logs for tests
crates/mcs-ulog/  PX4 ULog files (.ulg), no vehicle, map or UI knowledge
  src/log.rs            one pass over the file: where each message is and its time (damaged bytes skipped to the
                        next sync message); formats laid out flat (nested messages, arrays: esc[0].esc_rpm, q[3]);
                        parameters with defaults and changes, texts, nav_state, paths, mission items reached;
                        a field's values decoded when first asked for and kept
  src/synth.rs          writes small ULog files for tests
  examples/ulog_info.rs prints what MCS reads from a .ulg
crates/mcs-joystick/  joystick / gamepad control, no MAVLink (the app wires it to the Hub)
  src/pad.rs            the device model (numbered axes and buttons), XInput, SystemPads, a fake for tests
  src/hid.rs            every other game controller (joysticks, throttles, pedals) through raw HID;
                        both readers work without focus (WGI does not)
  src/mapping.rs        the setup (any device's axis → RC channel 1-8 or Sub axis, reverse, expo, deadzone, buttons), presets,
                        stick → PWM in RCn_MIN / TRIM / MAX, MANUAL_CONTROL values, validation, the release
  src/runner.rs         the thread: 50 Hz read, send at the setup's rate (25 Hz unless changed); off by itself (device, link, vehicle, setup,
                        button, panic) with the release sent; `Core` takes the clock, for tests
crates/mcs-rtk/  RTK corrections, no MAVLink (the app wires it to the Hub)
  src/lib.rs            `Rtk`: one source at a time on its own thread (open, read, send on, open again), status,
                        survey-in and a saved position written to the base
  src/packets.rs        RTCM 3 frames (CRC-24Q) and UBX frames out of a byte stream
  src/rtcm.rs           message numbers in words, their satellite systems
  src/ubx.rs            u-blox base setup (CFG-TMODE3, CFG-MSG), NAV-SVIN
  src/ntrip.rs          NTRIP client (Ntrip 1.0 request, 1.0 or 2.0 answer, chunked), the source table
  src/nmea.rs           GGA for casters
crates/mcs-video/  video for the Video panel and the HUD, nothing decoded here (`mcs-video-ui` does)
  src/hls.rs, nal.rs    HLS: which pieces to fetch when; H.264 / H.265 setup data as decoders want it
  src/lib.rs            `Videos`: the open streams, each received on its own thread, once for all that show it
  src/session.rs        a stream, each viewer's queue and the records `video_take` hands over; late frames are dropped
  src/rtsp.rs           RTSP cameras (the retina crate): H.264, H.265, JPEG
  src/rtp.rs            video sent to a UDP port of this PC (RTP): H.264, H.265
  src/webrtc.rs         WebRTC servers and cameras, set up over HTTP (WHEP; the str0m crate): H.264, H.265, VP8, VP9, AV1
  src/mjpeg.rs          the parts of an MJPEG answer
  src/web.rs            what an address sends; the requests of HLS and files, decrypting HLS
crates/mcs-firmware/  flashing flight controllers through their USB bootloader, no MAVLink
  src/apj.rs            firmware files (.apj, .px4): board id, image (zlib + base64), refused when inconsistent
  src/crc.rs            the bootloader's CRC-32 (seed 0, no final XOR) over the whole flash
  src/bootloader.rs     the protocol (sync, identify, erase, program, CRC, boot) and `flash`: checks the file
                        fits the board before erasing, never boots unless the CRCs match
  src/find.rs           scanning for the bootloader's port: a named port, one that appears, or one named "-BL" is probed
  src/manifest.rs       ArduPilot's firmware manifest read as a stream (autopilot .apj builds per vehicle /
                        release / board, AP_Periph for DroneCAN); `net` feature: the daily cache, downloads
  src/fake.rs           a bootloader in memory for tests (faults: failed erase, flipped bit, pulled cable);
                        tests/flash.rs
  src/dfu.rs            installing a bootloader through the STM32 ROM's DFU mode (AN3156's DfuSe): checks
                        the file is one, erases only its pages, writes, reads back and compares, then leaves
  src/dfu_usb.rs        the DFU device over USB (nusb): finding it, its driver on Windows (WinUSB), its flash
  src/fake_dfu.rs       an STM32 in DFU mode for tests (faults: read protection, failed erase, flipped bit,
                        pulled cable); tests/dfu.rs
crates/mcs-plugin/  plugins, nothing vehicle- or map-side (the app gives them their inputs)
  src/run.rs            Supervisor: a plugin process with no window, below-normal priority, in the job object,
                        time limit, cancel, output read on its own threads (lines capped)
  src/paths.rs          plugins and plugin-runs folders (MCS_PLUGIN_HOME), a page's path → its file
  src/manifest.rs       mcs-plugin.json: what a plugin is, its program and args (placeholders), inputs,
                        how it is seen (panel, window, browser), settings (number / text / choice /
                        flag); checked, args filled in
  src/view.rs           the panel a plugin describes: its widgets, with limits; what the user did in it
  src/pages.rs          a plugin's pages for the user's browser: a server on 127.0.0.1 per plugin, a
                        secret in its addresses; src/mcs.js is what a page connects with
  src/registry.rs       plugins.json: the plugins MCS knows (folders the user added + plugins), on / off,
                        the user's setting values, permissions granted, autostart; manifests read fresh
  src/service.rs        a service: JSON lines on stdin / stdout (protocol 2), an outbox thread that
                        never blocks MCS (newest per topic + a bounded queue), stop with a grace period
  src/bin/fake_plugin.rs  stand-in plugin for tests/run.rs and tests/service.rs
  tests/examples.rs     runs examples/plugins/ (Node, Python; skipped without the interpreter)
```

## How data and commands flow

- **Data flows one way:** link thread → `Hub` (vehicle state) → `src/telemetry.rs`, a thread that
  watches the Hub and wakes the window → UI. The UI never waits on the link. Commands go through
  `actions::Commands`: a thread → `Hub` method → link, the answer in Messages.
- **Nothing blocks the UI thread.** Files, network and waits run on threads; a frame looks whether
  the answer is there. A frame is drawn only when something changed.
- **Fault isolation:** link callbacks, panels and the other parts of a frame (`src/guard.rs`) run inside
  `catch_unwind`; the shipped profiles use `panic = "unwind"` (Cargo.toml): don't switch to abort.
- **The window can fail alone** (`src/reopen.rs`, #311): a panic outside those parts, or an error or the
  loss of the graphics device, ends only the window. `run` owns the Hub and `Lasting` (`src/lasting.rs`) and lends
  them to one window after another; what works in the background reaches the window now open through `mcs_ui::shown::Shown`.
  The fourth failure in a row opens the recovery page (`src/recovery/`).
- **System log** (`src/debug/syslog.rs`): `log::…!` from every crate and panics go to memory (last
  2000 lines: the System Log panel) and `%LOCALAPPDATA%\MCS\mcs.log`. `MCS_LOG=debug` for more;
  other people's crates only at warn and up.
- **Settings:** the UI's go through `crates/mcs-platform/src/settings.rs`, the layout through `src/dock.rs`; the crates keep
  files of their own in `%LOCALAPPDATA%\MCS` (logic functions, parameter docs, plugins, network).
