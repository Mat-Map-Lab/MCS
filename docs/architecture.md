# MCS architecture

How MCS is put together: what runs where, and which file holds what. The rules for each area
are in the skills that `AGENTS.md` routes to; this page is the map.

## What MCS is

**MCS (Mission Control System)** is a ground control station for ArduPilot (Plane, QuadPlane/VTOL,
Copter, Rover/Boat, Sub) and PX4 vehicles over MAVLink. It is meant to replace Mission Planner
for its users: faster, less crash-prone, easier to customize, with a familiar layout
(DATA / PLAN / VEHICLE / SETTINGS / SIMULATE top menu, HUD + tabs + map on the DATA screen).

Stack: **Rust core + Tauri 2 desktop shell + React/TypeScript UI** (Vite). Standalone Windows exe;
the UI is drawn by the system WebView2, not a browser.

Done: **DATA** (flight data), **PLAN** (mission editor), **SETTINGS** (this program on this PC: Buttons & Switches, Logic Functions, Actions tab, Confirmations, HUD, ADS-B traffic, GCS Relay, Online services, Settings, Profiles, Plugins),
**SIMULATE** (ArduPilot SITL; a workspace screen of panels), user-defined screens (Blender-style
"scenes": saved dock layouts), **About** (⚙ menu > About MCS…: a dialog with version + build commit, GitHub
link, authors; `shell/AboutDialog.tsx`; **Report an issue…** in the same menu: `debug/ReportIssueDialog.tsx`; the commit is stamped by `define` in vite.config.ts, external links open
through tauri-plugin-opener `openUrl`). **VEHICLE** (the aircraft's own setup, never mixed with SETTINGS): Preflight check, Accelerometer, Compass, Radio Calibration, ESC Calibration (Copter ESC_CALIBRATION, QuadPlane Q_ESC_CAL, by hand for a throttle output, as steps that tick themselves off from telemetry: `vehicle/escCal.ts`; reboot buttons go through `rebootAutopilot`, which refuses while Copter's is set), Servo Output, Motor Test (one motor, all in sequence, and a manual throttle slider for one motor or all together: `vehicle/MotorTest.tsx`), Failsafes (radio, GCS, EKF, battery, geofence, drawn as a failsafe flow with a lost-link rehearsal), Battery Monitor, OSD (screens 1-4 laid out on a character grid), Tuning (every PID loop, attitude, L1 navigation, speed and height (TECS), position control and pilot feel, built from the parameters the vehicle has: `vehicle/tuningLayout.ts`; collapsible sections under one live PID_TUNING graph per page, its loops per firmware in `vehicle/pidLoops.ts`, GCS_PID_MASK ticked by the user only through `vehicle/PidStream.tsx`, also on DATA > Data Graph; any screen can add the PID Tuning (one section per copy) and PID Graph (the same graph, mirrored) panels: `vehicle/TuningPanels.tsx`), Hardware ID (ArduPilot), Full Parameter Tree, Param Groups, DroneCAN / UAVCAN (CAN devices), MAVFTP file browser, Install Firmware (the flight controller, over USB). **REVIEW** (flight logs from disk, ArduPilot DataFlash .bin or telemetry .tlog: any field on a left or right axis, flight modes, a selected stretch zoomed or fitted with a line; GPS and EKF paths on a map, the logged parameters with their docs, the vehicle's messages by level (a .bin's errors and events from ERR / EV; its texts' severities linked from the .tlog of the same flight, found by time); recent logs; waypoints and messages on the graph and the map; a workspace screen like FLIGHT (shell/ReviewView.tsx): its Log Graph (with the log's field list), Log Map (a Map panel in Review mode), Log Parameters and Log Messages panels are modules like any other, so any screen can show them; the log open is the top bar's LOG, under the network status, on every screen (shell/LogChip.tsx: open, recent, download, close)). Future requirement: an **offline installer** (bundle
WebView2 via `webviewInstallMode: offlineInstaller`) for air-gapped PCs.

## Code layout

Follows Tauri's standard layout (v2.tauri.app/start/project-structure): web frontend at the root,
the Tauri app in `src-tauri/`, a member of the Cargo workspace whose root is the repository root
(Cargo.toml, a virtual manifest, Cargo.lock and target/ live there; the library crates are the
other members, under `crates/`).

**Which crate a module goes in.** Each crate has one job, and a new module goes in the crate
whose name it fits; if none fits, ask before stretching one or adding a crate:

| Crate                   | Holds                                                                                                                                                                                                                                         | Depends on                                                                                                                                                                     |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `mcs-util`              | helpers that know nothing about vehicles, maps or the UI (zip reader, log throttle)                                                                                                                                                           | nothing of ours                                                                                                                                                                |
| `mcs-net`               | the one gate for requests to outside services: the service table, the HTTP client (RFC #148)                                                                                                                                                  | nothing of ours                                                                                                                                                                |
| `mcs-mission`           | mission data with no I/O: the model, the command catalog, `.mission`, `.waypoints`, `.plan` and KML files                                                                                                                                     | `mcs-util`                                                                                                                                                                     |
| `mcs-vehicle`           | talking to vehicles: link, Hub, telemetry, the mission protocol, params, SITL                                                                                                                                                                 | `mcs-util`, `mcs-net`, `mcs-mission`, `mcs-dataflash` (a .bin played back), `mcs-ulog` (a .ulg played back), `mcs-firmware` (.apj files and the manifest for DroneCAN updates) |
| `mcs-map`               | what the map draws and the data folder keeps: tiles, overlays, terrain                                                                                                                                                                        | `mcs-util`, `mcs-net`                                                                                                                                                          |
| `mcs-logic`             | logic functions, beside the link                                                                                                                                                                                                              | `mcs-vehicle`                                                                                                                                                                  |
| `mcs-plugin`            | plugins: programs outside MCS that it starts, supervises and serves pages for                                                                                                                                                                 | `mcs-util`                                                                                                                                                                     |
| `mcs-dataflash`         | reading ArduPilot DataFlash logs (.bin): the index, fields' values, thinning for a graph, line fits; the mission in a log (CMD) as plan rows                                                                                                  | `mcs-mission`                                                                                                                                                                  |
| `mcs-ulog`              | reading PX4 ULog files (.ulg): the index, fields' values, parameters, texts, flight paths; answers with `mcs-dataflash`'s REVIEW types                                                                                                        | `mcs-dataflash`                                                                                                                                                                |
| `mcs-joystick`          | joystick / gamepad control: reading game controllers (XInput, raw HID), axis → channel arithmetic, the sender's thread and safety rules; no MAVLink (the Hub builds the messages)                                                             | nothing of ours                                                                                                                                                                |
| `mcs-rtk`               | RTK corrections for the vehicle's GPS: RTCM 3 from a base GPS (serial; u-blox survey-in and fixed position), an NTRIP caster (through `mcs-net`), TCP or UDP; no MAVLink (the Hub sends GPS_RTCM_DATA)                                        | `mcs-net`                                                                                                                                                                      |
| `mcs-video`             | receiving video for the Video panel and the HUD: RTSP cameras, RTP over UDP, MJPEG, and the HTTP requests of HLS, WebRTC (WHEP) and video files; nothing is decoded here (the WebView does)                                                   | `mcs-net`                                                                                                                                                                      |
| `mcs-firmware`          | flashing flight controllers: firmware files (.apj, .px4), the USB bootloader protocol, finding the bootloader's port, ArduPilot's firmware manifest, installing a bootloader through the STM32's DFU mode (nusb), fakes for tests; no MAVLink | `mcs-net` only with its `net` feature (downloads; off for `mcs-flash`)                                                                                                         |
| `mcs-flash`             | the `mcs-flash` command-line tool: flash a board from a firmware file, or install a bootloader through DFU (only arguments and printing here); never online                                                                                   | `mcs-firmware` (without `net`)                                                                                                                                                 |
| `mcs` (`src-tauri/src`) | the Tauri app: commands, events, the telemetry pump, Windows integration (keep awake)                                                                                                                                                         | all of them but `mcs-web`                                                                                                                                                      |
| `mcs-web`               | the web planner's Rust side (WebAssembly): `mcs-mission` for the browser                                                                                                                                                                      | `mcs-mission`                                                                                                                                                                  |
| `mcs-convert`           | the `mcs-convert` command-line tool: plan files between formats (`mcs-mission` `convert`; only arguments and files here); reads the mission in a .bin or .tlog                                                                                | `mcs-mission`, `mcs-dataflash`, `mcs-vehicle`                                                                                                                                  |
| `mcs-serve`             | the web planner image's web server: static files over HTTP, std only                                                                                                                                                                          | nothing                                                                                                                                                                        |

`mcs-vehicle` and `mcs-map` never depend on each other (SITL gets terrain as a function).
npm and cargo commands both run from the repo root.

```
package.json, index.html, vite.config.ts, tsconfig*.json   web frontend (Vite + React)
.vscode/                VS Code recommendations (keep .vscode at the repo root only)
e2e/                    end-to-end tests (Playwright) on production builds, and their driver: launch / attach,
                        fixtures, page objects (driver/mcs.ts); e2e/README.md
site/                   the website (VitePress, own package.json; GitHub Pages via .github/workflows/pages.yml):
                        landing page, guide, Download page (reads GitHub Releases in the browser; hosts no files);
                        the web planner and web demo zips of the latest release (build.yml `web`) are
                        unpacked at /MCS/plan/ and /MCS/demo/
Cargo.toml              the Cargo workspace (virtual manifest; members: src-tauri, crates/*) + release profile
Cargo.lock, rustfmt.toml, target/   shared by every crate
src-tauri/              Tauri app: tauri.conf.json, capabilities/, icons/, build.rs
  Cargo.toml            the `mcs` app package
  src/lib.rs            Tauri commands, 30 Hz telemetry pump, mcstile:// protocol, panic log
  src/net.rs            online mode (mcs-net): its settings file, the machine policy, the "net-status" /
                        "net-ask" events, its commands; the maps and terrain follow the state
  src/plugins.rs        plugin commands (list / add / remove / turn on / settings / run / cancel), a run's
                        inputs (mission, SRTM terrain, job.json), mcsplugin:// protocol (their pages)
  src/plugin_services.rs  plugin services: start / stop / autostart, permission checks, a 10 Hz pump
                        (telemetry from the Hub, the PLAN mission, map changes and page messages to the UI)
  src/plugin_commands.rs  plugins' vehicle commands (`command` permission): checked, then carried out
                        by mcs-logic `Logic::request` (asks the user unless allowed not to, waits for the ACK)
  src/plan.rs, sim.rs   PLAN and SIMULATE commands; plan.rs: the kept plan, plan files, the .mission file
                        MCS was started with (`bundle.fileAssociations` registers .mission)
  src/ftp.rs            VEHICLE > MAVFTP commands (list, download, upload, view, delete, mkdir, rename,
                        CRC32, cancel) and the `ftp-progress` event
  src/vehicle_logs.rs   "Download via MAVLink" (DATA > Log Playback, REVIEW): list, download into the
                        vehicle's folder in the logs folder, cancel; the `vehicle-log-progress` event
  src/dronecan.rs       VEHICLE > DroneCAN commands: one CAN session (SLCAN / MAVLink CAN1-2 / multicast;
                        SLCAN on the autopilot's USB closes MAVLink and reopens it after Disconnect),
                        node table, inspector, stats, node params, restart, firmware update, passthroughs
  src/passthrough.rs    VEHICLE > Passthrough commands: serial passthrough start / finish (waits out the timeout,
                        connects again, puts the parameters back); what is changed is kept in passthrough.json
  src/keep_awake.rs     Windows power request (screen on, no sleep / idle lock) held while a vehicle
                        is connected and SETTINGS > General says so; updated by the telemetry pump
  src/joystick.rs       Joystick panel commands (preset / state / setup / start / stop), the `joystick` event;
                        mcs-joystick's sender = `Hub::rc_override` / `Hub::manual_control` on the link it was turned on for
  src/rtk.rs            SETTINGS > RTK / GPS Inject commands (connect, status, survey-in, use a position, mountpoints);
                        mcs-rtk's sink = `Hub::send_rtcm`, the caster's position = the first vehicle with one
  src/video.rs          video commands (mcs-video), mcsvideo:// (parts of a video file)
  src/tlog.rs           telemetry logs: where they're recorded (default Documents\MCS\logs, SETTINGS > General),
                        the playback controls (play / pause, speed, seek), the "tlog" event (sent by the pump)
  src/review.rs         REVIEW commands: the flight log open, a .bin (mcs-dataflash), a .ulg (mcs-ulog) or a .tlog
                        (mcs-vehicle tlog_review), one at a time, read and indexed off the UI thread
                        (mcs-vehicle open_log: shared with the player when the same file plays); its
                        summary (modes named for its firmware), fields' values for the stretch a graph
                        shows, fits, parameter docs for its release, a .bin's message severities linked
                        from a .tlog (texts matched in order; the .tlogs recorded during the .bin found by
                        time), a log MCS was started with
crates/mcs-util/   helpers with no MCS knowledge
  src/zip.rs            tiny zip reader (one stored/deflated entry): KMZ, terrain .hgt.zip
  src/log_throttle.rs   first line now, then at most one per period with a skipped count
  src/local_time.rs     the PC's local date and time (Windows GetLocalTime), for file names
  src/job.rs            Windows kill-on-close job object (SITL, plugins: never outlive MCS)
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
  tests/one_gate.rs     no other crate has an HTTP client
  tests/one_gate.rs     fails if another crate depends on an HTTP client or names one
crates/mcs-mission/   mission data, no I/O (so it also runs as WebAssembly in the web planner)
  src/lib.rs            the model: Mission (home kept apart), MissionItem, MissionKind (mission / fence / rally)
  src/kml.rs            Google Earth .kml / .kmz shapes (fence import) from the file's bytes (KMZ via mcs-util zip);
                        the plan written as .kml (export)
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
src-tauri/bin-bundle/   the command-line tools, built by scripts/build-tools.mjs, installed as <install folder>/bin
crates/mcs-web/   the web planner's Rust side: mcs-mission as WebAssembly (scripts/build-wasm.mjs),
                        a plain JSON interface (mcs_alloc / mcs_call / mcs_answer / mcs_free) called by src/web/wasm.ts
crates/mcs-serve/  the web planner's container web server (docker/planner.Dockerfile, FROM scratch): one
                        folder over HTTP, GET / HEAD, never outside it; std only (no third-party program in the image)
crates/mcs-vehicle/   all vehicle/link logic, no UI dependency (unit + integration tested); re-exports
                        mcs-mission's kml / mission_commands / wpfile under their old paths
  src/link.rs           transports (serial/UDP/TCP), reader + GCS-heartbeat threads, LinkConfig
  src/serial.rs         serial ports read without holding up sends (Windows runs one operation at a time)
  src/usb_autopilot.rs  an autopilot plugged in but not connected: heard by listening, restarted into its bootloader
  src/hub.rs            Hub: owns the link, per-vehicle state, commands (arm, mode, RTL…), events;
                        every component heard but ground stations (`Snapshot.components`: the
                        connection bar's vehicle list, e.g. 1-QUADROTOR, 1-ADSB), `component_target`
  src/reconnect.rs      a serial link that dropped (the board rebooted): a thread that opens it again when its
                        COM port is back, gives up after 60 s (`LinkStatus.reconnecting`, SETTINGS > General)
  src/rtcm_inject.rs    an RTK correction frame (mcs-rtk) as GPS_RTCM_DATA: fragments of 180, at most 4 (`Hub::send_rtcm`)
  src/relay.rs          GCS relay (SETTINGS > GCS Relay): other ground stations share the link through
                        endpoints (UDP server / UDP to an address / TCP server / serial); per endpoint
                        monitor (nothing to the vehicle, commands refused at once) or control (sent
                        under the secondary's ids, `Link::send_as`); parameter / mission / message
                        reads answered from what MCS overheard, never asked of the vehicle by the relay
  src/vehicle.rs        VehicleState: telemetry decoded into UI units (≈ MP CurrentState)
  src/calibration.rs    VEHICLE setup commands (accel / gyro / level / baro / compass calibration, reboot, fast
                        RC) and what a calibration reports (ACCELCAL_VEHICLE_POS, MAG_CAL_*), BATTERY_STATUS
  src/modes.rs          flight-mode tables per firmware
  src/mission.rs        MAVLink mission protocol download/upload (retries; Write Fast sends ahead), for the three lists
                        (mcs-mission's MissionKind: mission / fence / rally, by mission_type)
  src/sitl.rs           SITL download/start/stop (MP's Windows builds), kill-on-close job object;
                        stable binaries copied from the installer's bundle (`with_bundled`) first;
                        `SitlOptions.custom_binary` (user's own build; non-.exe copied to custom\),
                        `params_file` (user's .parm, last in --defaults so it wins: `defaults_arg`)
                        and `extra_args` (appended, `split_args`) from the SIMULATE page
  src/flightaxis_relay.rs  between SITL and RealFlight Link (127.0.0.2:18083): RealFlight's world
                        turned so the aircraft starts facing SitlOptions.heading (true north)
                        and a log of which side stood still (RealFlight slow or not answering,
                        SITL quiet), throttled, with a summary when it stops
  src/params.rs         parameters: download (MAVFTP param.pck with defaults, else PARAM_REQUEST_LIST
                        + gap re-requests), set (PARAM_SET confirmed by echo), commit, .param files
  src/ftp.rs            MAVLink FTP client: list, burst read (lost packets re-read singly), write (checked
                        by the vehicle's CRC32), mkdir / rmdir / delete / rename, CRC32, cancel; one
                        conversation at a time (a lock; the param download only tries it)
  src/log_download.rs   the vehicle's onboard logs over MAVLink's log messages (LOG_REQUEST_DATA: one request
                        streams the whole log, some 4x MAVFTP's speed on USB): list, download, lost
                        packets asked for again the quicker way for this link and vehicle; disarmed only
  src/log_fake.rs       a vehicle's side of it (no I/O) for tests/log_download_loopback.rs, ipc_tests and
                        sim_vehicle
  src/ftp_fake.rs       in-memory MAVLink FTP server (no I/O) for tests/ftp_loopback.rs, ipc_tests and
                        sim_vehicle's SD card
  src/dronecan/         DroneCAN (UAVCAN v0): dsdl (parser + signatures of the vendored dsdl/ folder,
                        MIT, built in by build.rs), codec (bit-exact encode / decode), transfer (CAN
                        ids, multi-frame split / reassembly, CRC), iface (SLCAN serial, MAVLink CAN
                        through the Hub, multicast, in-memory loopback), session (node table, GetNodeInfo,
                        LogMessage, DNA server, file server, param get/set/opcode, restart, inspector,
                        stats, .can log), update (firmware images, ArduPilot manifest, CubePilot),
                        passthrough (RTCM / u-center tunnel on 127.0.0.1), fake (a node for
                        tests/dronecan_loopback.rs)
  src/serial_passthrough.rs  ArduPilot's serial passthrough (SERIAL_PASS1 / PASS2 / PASSTIMO): checks, start,
                        restore, the autopilot's USB port and its board's second one
  src/passthrough_fake.rs  an autopilot's side of it (no I/O) for tests/passthrough_loopback.rs and ipc_tests
  src/terrain.rs        answers the autopilot's terrain requests (TERRAIN_REQUEST → TERRAIN_DATA) from
                        the app's `TerrainSource` (SRTM) on a paced sender thread; the vehicle's
                        TERRAIN_REPORT and what MCS couldn't send (`VehicleState.terrain*`)
  src/adsb.rs           ADS-B traffic: ADSB_VEHICLE from any system on the link, per ICAO address, in
                        SI, forgotten after 60 s (at most 500); the telemetry pump sends it as the
                        "adsb" event every 0.5 s while there is any
  src/sources.rs        HUD user items' extra value sources (GPS 2, IMUs, ESCs, batteries, named
                        values…): one row each; snapshots carry only the watched ones; `clear()` starts a
                        new epoch, so an answer asked for on the last link isn't kept
  src/graphs.rs         live graphs (DATA > Data Graph, Gyro / Accel): the last 10 minutes of the values the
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
  src/log_meta.rs       onboard log docs: what each logged message and field is (ArduPilot's LogMessages.xml for
                        the vehicle, downloaded weekly at most, kept in the parameter docs' folder for offline)
  src/param_meta.rs     parameter docs: ArduPilot apm.pdef.xml for the release the vehicle runs
                        (else the closest, else the latest; cached per release in
                        %LOCALAPPDATA%\MCS\params), Mission Planner's installed XML last; offline
                        downloads and the UI profile part (export / import)
  src/firmware_version.rs  the vehicle's firmware version (AUTOPILOT_VERSION, asked for by the hub
                        on connect; else the "ArduPlane V4.5.7" banner)
  examples/sim_vehicle.rs  fake vehicle for development (no SITL needed)
  tests/                hub_loopback, mission_loopback (fake vehicles, loopback only),
                        sitl_live (mission + fence/rally), sitl_params_live (real ArduPlane;
                        #[ignore], internet first time)
crates/mcs-map/    maps and terrain, nothing vehicle-side (uses mcs-util and mcs-net only; mcs-vehicle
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
  src/terrain_contours.rs  contour lines over the 3D views' terrain: transparent PNG tiles (levels
                        11-16, `TerrainContours/<lat>,<lon>/<interval>/z/x/y`) from the same ground
                        as their Terrain3d tiles; per-pixel distance to a level over the slope, so
                        lines keep one width; crowded lines and the terrain's edge fade out
  src/antenna_los.rs    a Map tab's 3D Antenna LOS (from the Antenna LOS plugin): terrain between the
                        GCS antenna and points along a path (geometric line, a part of the first Fresnel
                        zone, Earth curvature with k); the `antenna_los` command (plan.rs) runs it on the
                        maps' terrain, once per ground station. The ground stations and radio are the
                        plan's (src/mission/gcs.ts, edited in PLAN > GCS: src/panels/plan/GcsPanel.tsx);
                        the UI side is src/panels/map3d/antennaLos.ts, AntennaLosSection.tsx
                        (the Expected path above it is UI only: src/panels/map3d/expectedPath.ts flies the
                        mission with the aircraft's L1 and TECS parameters; the 2D maps draw it too:
                        src/panels/map/ExpectedPathLayer.tsx). With no vehicle the 3D Flight
                        Map shows the plan around its home, else the last home used: planView.ts
crates/mcs-logic/  logic functions in Rust, on mcs-vehicle's public API only (mcs-vehicle never depends
                        on it): model (rules as stored / exported), catalog (inputs + actions: editor
                        labels and values), engine (pure: activation, hold, chains, repeat guards; tested
                        with a passed-in clock), runner (thread beside the link: evaluates 20 Hz, asks,
                        sends, LogicEvent to the UI), store (%LOCALAPPDATA%\MCS\logic.json);
                        tests/logic_loopback (fake ArduPlane on loopback)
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
  src/runner.rs         the thread: 50 Hz read, 25 Hz send; off by itself (device, link, vehicle, setup,
                        button, panic) with the release sent; `Core` takes the clock, for tests
crates/mcs-rtk/  RTK corrections, no MAVLink (the app wires it to the Hub)
  src/lib.rs            `Rtk`: one source at a time on its own thread (open, read, send on, open again), status,
                        survey-in and a saved position written to the base
  src/packets.rs        RTCM 3 frames (CRC-24Q) and UBX frames out of a byte stream
  src/rtcm.rs           message numbers in words, their satellite systems
  src/ubx.rs            u-blox base setup (CFG-TMODE3, CFG-MSG), NAV-SVIN
  src/ntrip.rs          NTRIP client (Ntrip 1.0 request, 1.0 or 2.0 answer, chunked), the source table
  src/nmea.rs, geo.rs   GGA for casters; WGS84 ECEF ↔ latitude / longitude / height
crates/mcs-video/  video for the Video panel and the HUD (src/panels/video/), nothing decoded here
  src/lib.rs            `Videos`: the open streams, each received on its own thread, once for all that show it
  src/session.rs        a stream, each viewer's queue and the records `video_take` hands over; late frames are dropped
  src/rtsp.rs           RTSP cameras (the retina crate): H.264, H.265, JPEG
  src/rtp.rs            video sent to a UDP port of this PC (RTP): H.264, H.265
  src/mjpeg.rs          the parts of an MJPEG answer
  src/web.rs            what an address sends; the requests of HLS, WHEP and files, which the WebView plays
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
  src/paths.rs          plugins and plugin-runs folders (MCS_PLUGIN_HOME), mcsplugin:// paths → files
  src/manifest.rs       mcs-plugin.json: what a plugin is, its program and args (placeholders), inputs,
                        page, settings (number / text / choice / flag); checked, args filled in
  src/registry.rs       plugins.json: the plugins MCS knows (folders the user added + plugins), on / off,
                        the user's setting values, permissions granted, autostart; manifests read fresh
  src/service.rs        a service: JSON lines on stdin / stdout (protocol 1), an outbox thread that
                        never blocks MCS (newest per topic + a bounded queue), stop with a grace period
  src/bin/fake_plugin.rs  stand-in plugin for tests/run.rs and tests/service.rs
  tests/examples.rs     runs examples/plugins/ (Node, Python; skipped without the interpreter)
src/                    web UI (TypeScript/React)
  web/                  the web planner (`npm run build:web` / `dev:web`: vite --mode web, relative base "./"):
                        tauri/ (stand-ins for the @tauri-apps modules, aliased in vite.config.ts), backend
                        (answers commands: mcs-web for mission data, files, terrain; others refused as
                        "needs the MCS desktop app"), files (picked / saved files by name), terrain (AWS
                        Terrain Tiles: ArduPilot's SRTM server has no CORS), WebPlannerBar. `core/platform.ts`
                        `WEB` hides what a browser can't do (data folder, Google / Bing, radar, Terrain
                        overlay, SITL, logic, plugins), `PLANNER` what needs a vehicle (DATA / VEHICLE);
                        the web demo lists the setup screens' pages, REVIEW, settings and modules
                        (registry `notInDemo`) it can't run, disabled and marked (shell/NotInDemo.tsx);
                        everything else is the same code
  demo/                 the web demo (`npm run build:demo` / `dev:demo`: vite --mode demo, dist-demo/): the
                        web planner's stand-ins, but invoke goes to demo/tauri/core.ts first: backend
                        (a pretend vehicle's commands and the hub's events, the rest to web/backend),
                        vehicle (an ArduPlane flying its mission, simple kinematics; readouts from
                        test/readoutReference.ts), data (modes, parameters, a small dictionary), DemoBar;
                        SIMULATE is the desktop's screen, its Start / Stop run the plane (sitl_*)
  core/                 framework-free: types (mirror Rust serde), api (invoke wrappers),
                        store (tiny observable + hooks), telemetry (event → stores),
                        settings (localStorage), units, fields (registry of readouts),
                        dataDir (map + terrain data folder, applied before the UI renders),
                        tlog (telemetry logs: recording settings, the log recorded / played),
                        openLog (the log open on REVIEW and playing: one time axis, its bookmarks
                        (session only, kept while it is open or playing), Play from here),
                        speech (the one voice: spoken alerts and logic functions' Say),
                        spokenAlerts (armed, mode, battery, failsafes, messages, callouts read
                        out; edited on SETTINGS > General > Spoken alerts),
                        network (online mode from Rust: state, questions, the old settings handed over),
                        externalLinks (outside links: opened, or their address copied while offline)
  mission/              catalog (column↔slot access), planStore (3 documents: mission / fence /
                        rally, each with undo; "plan mode" picks the edited one), fence (shapes),
                        kmlImport, radii, jumps, geo, constraints (locked position / alt /
                        leg dist / bearing / climb angle, a runway's approach; minimal-perturbation solver for
                        edits and drags), runways (drawn with two clicks; runwayGeo: their centerline;
                        runwayNames: numbered by magnetic heading, declination: the WMM;
                        runwayDims: the held waypoints' distances),
                        route (shortest order through selected waypoints and surveys),
                        survey (lines / crosshatch / zigzag / rings / spiral / sector and expanding
                        square searches over an area; lines / zigzag /
                        loops along a line; searches that drift,
                        and their mission items), surveyStore (surveys in the mission document), surveyRows (a survey's
                        block of rows: kept whole and made from its settings on every edit),
                        profile (the route sampled over the ground for the Mission Graph; ground lookups
                        shared with the table: terrainLegs `useGroundLookup` / `groundAt`),
                        vehicleMission (mission on the vehicle, auto-read on connect),
                        planFile (the plan as a .mission file: Load / Save / Export, the linked file),
                        planAutosave (the plan kept across restarts as a .mission file)
  sim/                  SITL status store (+ log)
  plugins/              pluginStore (the plugin list, runs, progress events), pageBridge (a plugin page's
                        postMessage channel: MCS theme, data kept for it in setting plugin.data.<id>,
                        telemetry / mission / map by permission), pluginServices (services' state,
                        what plugins draw on the maps, the mission fed to services)
  joystick/             the joystick's UI side: joystick (a setup per kind of vehicle, each axis / button on any device, `joystick.setups.v3`; the
                        setup Rust gets, with RC ranges read by name; On / Off; stops in Messages / toast /
                        speech), checks (what the vehicle's parameters say), padActions (device buttons →
                        Actions tab buttons, with their confirmation; lazy)
  debug/                Report an issue dialog (⚙ menu, lazy-loaded) + report (report text, GitHub
                        new-issue link)
  profiles/             UI profiles (SETTINGS > Profiles): profile (parts, export, import plan, apply),
                        presets (up to 10 on this PC), appliedNote (shown after the applying reload)
  logic/                logic functions (SETTINGS > Logic Functions; they run in Rust: mcs-logic): model
                        (editor side of the generated catalog, examples), engine (client of the Rust
                        engine: state stores, questions, speech / sounds / screens, plan requests)
  panels/               one folder per dockable module + registry.ts (MODULES, each with its home column)
                        + instances.ts (panel copies: instance ids, per-copy settings)
    map/                MapView (one map for every job: makes the map once and runs its mode on it,
                        mapModes: Flight = FlightMode, Plan = plan/PlanMode, Review = logReview/ReviewMode; each Map tab opens in its own
                        mode, its variant: Flight Map, Mission Map, Log Map, set in
                        its tab settings, MapTabSettings; in
                        Flight, Edit plan / Done; the 3D button, per tab, shows
                        map3d/Map3dPanel Map3dView over the hidden 2D map; map3d/viewLink keeps both at
                        the same place and scale, so a switch never moves the view; in Plan it
                        edits the plan: waypoints, rally points, GCS, fence and survey
                        corners as waypoints3d markers, scene3d pins / toAltitude,
                        surveys3d),
                        listLayers + listGroups (the mission lists as two layer groups on every
                        map: On vehicle, read-only, and Plan; one the same as the other is drawn
                        once, different ones both, the vehicle's in its own color (--mission-vehicle)
                        and the plan's dashed, ListsLegend naming them; layerGroups: the marker classes lg-vehicle / lg-plan),
                        baseMap (shared map setup), missionOverlay (markers + path), fenceOverlay
                        (fence polygons/circles + rally points), track, WindIndicator (DATA map
                        wind compass from VehicleState.wind: ArduPilot WIND / PX4 WIND_COV),
                        CursorReadout (both maps, bottom left: ground elevation AMSL from SRTM
                        above the coordinates under the mouse; one terrain lookup at a time; downloads
                        a missing square only at zoom level ≥ 9 (user choice; MP uses 7), re-asks every 1 s meanwhile). Zoom
                        levels shown to the user are tile levels (`tileZoom` in baseMap = MapLibre
                        zoom + 1, Mission Planner's / MPDataFetcher's numbers), under the +/- buttons;
                        FlightMenu (the Flight Map's right-click menu, the same in 2D and 3D: Fly To
                        Here, measure, Jump to, simulator start, Edit plan, Clear track); FlyTo (its
                        "Fly To Here" / "Fly To Here Alt…" and the altitude window; Rust `mission::fly_to`)
                        overlaySetting + loopOverlay (the toolbar's overlay menu: VFR sectional, IEM /
                        NOAA radar, Terrain or a user's overlay server, its opacity; a loop overlay's frames,
                        play / pause, "latest frame is N minutes old" note); terrainOverlay (the
                        Terrain overlay: GPU color-relief + hillshade of Rust's elevation tiles, the
                        view's range asked after each move, legend bottom right); adsb (ADS-B choices:
                        setting `adsb.display.v1`, the filter, icons, hover text) + adsbOverlay (the
                        Flight Map's aircraft markers, labels and hover box); pluginOverlay (both
                        maps: plugins' GeoJSON overlays and markers, "Plugin: <name>" attribution)
    plan/               PlanMode (the map's Plan mode: every list editable at once, every tool in
                        the Tools column, the corner count and Finish in a box beside it; picking a tool or
                        selecting an item shows its list in the
                        Mission panel; Box / Lasso select across lists, with chips), planTools (those tools and what a
                        click does) and PlanMenu (the right-click menu), shared with the 3D view, WaypointTablePanel (the Mission panel), MissionStatus, PlanModeSwitch, MissionButtons
    graph/              MissionGraphPanel ("Mission Graph", lazy-loaded): the mission along its route as one of
                        several graphs (graphs.ts: height above terrain, altitude and terrain, climb angle, distance
                        and elevation angle from home; turn at each waypoint as bars), from mission/profile.ts
    tuning/             the live graphs, DATA tabs, lazy-loaded: TuningPanel ("Data Graph": any values, one graph
                        per unit; series.ts: the lines and the sets offered) and ImuPanel ("Gyro / Accel":
                        each axis of every onboard gyro / accelerometer together; imu.ts: how far each is
                        from the middle one, or with "ArduPilot check" ArduPilot's pre-arm rule:
                        each sample against the primary, as a vector). samples.ts fetches from Rust's graphs.rs, LivePlot draws on a
                        canvas outside React, controls.tsx: time shown, rate, pause
    joystick/           JoystickPanel ("Joystick", home System, lazy): each row's device, live axes, axes, buttons, checks, On / Off
    plugin/             PluginPanel ("Plugin": a plugin's page in a sandboxed iframe, Run / Cancel)
    tlog/               TlogPanel ("Log Playback", a DATA tab): logReview/LogStart with no log; Open log (plays it, opens it on REVIEW too), the
                        position slider with bookmarks; what is being recorded. PlaybackControls: play / pause,
                        back 10 s, speed, + Bookmark, Stop, the log's bookmarks (Log Playback's alone: the Log Graph
                        and Log Map have no controls, their right-click menu plays from a moment or bookmarks it)
    sim/                SIMULATE panels: SimSetupPanel ("Simulator": options, Start / Stop), flyingSites (RealFlight's real
                        fields as start positions, with where each coordinate comes from), SimLogPanel; simOptions (shared `sim.options`);
                        simStart (the flag, its layer and "Set simulator start here" on the Flight and Plan maps, 2D and
                        3D; typed in SimSetupPanel with the mission table's position cells, plan/PositionCells); SIMULATE's map is a Flight Map showing it
    hud/                hudWidgets (every HUD element = movable widget + saved layout), userItems
                        (the user's own text + value elements), SourcePicker (the list of live values to
                        pick from, also DATA > Data Graph's), drawHud
                        (horizon background + widgets), HudCanvas (shared by DATA and the HUD editor),
                        HudPopups (pre-arm / EKF / VIBE details)
  layout/               SETTINGS's editors of how things look (HudLayoutEditor, AdsbEditor: ADS-B traffic)
  logReview/            REVIEW screen: reviewStore (the log open, plotted fields, view, selection, fits),
                        LogGraph (canvas: two axes, mode bands; values asked of Rust per stretch shown),
                        LogFields (fieldSearch, on core/fuzzy.ts as the setup screens' Find: fuzzy over names, units, the log docs, typos and our own synonyms), ReviewMode (the Map's Review mode, the Log Map: GPS / EKF paths, cursor dot, waypoints, message dots), LogParams
                        (paramTree groups + docs); LogReview (the top bar's LOG menu, the Log Parameters / Messages panels, messages by level);
                        LogStart (the start screen with no log open, the same on Log Graph and Log Playback: Open log…,
                        Download via MAVLink…, Logs folder, what is recorded, the logs opened last);
                        timeline (the graph as the playback's timeline: playhead, bookmarks, click to play from there,
                        paging along; the player counts on the log's axis); PlaybackGraph (the Log Graph panel: the
                        graph, its timeline while its log plays; FLIGHT's old playbackGraph is an alias); BookmarkMenu
                        (the Log Graph's and Log Map's right-click: Play from here, Add / Remove bookmark, a submenu of passes);
                        bookmarkMarks (the bookmarks on the Log Map, 2D and 3D), BookmarkTool (the map's Bookmark tool);
                        logLayers (the Log Map's Layers switches, one list and setting for 2D and 3D), missionHits (the
                        flags where mission items started or were reached, 2D and 3D)
  vehicle/              VEHICLE pages (everything set on the vehicle): Preflight (pre-arm failures,
                        each page's status, battery, vibration, EKF) + prearmFixes (the page that
                        fixes a failure); ServoOutput
                        (SERVOn_ function / reverse / min / trim / max, written straight away; live
                        SERVO_OUTPUT_RAW position), servoParams (rows, writes); AccelCalibration,
                        CompassCalibration, RadioCalibration, BatteryMonitor, Failsafes (their logic in
                        accelCal / compass / radioCal / battery / failsafeFlow .ts; the battery failsafe
                        editor BatteryFailsafe is BatteryMonitor's, embedded in Failsafes); OsdSetup + osd.ts (the OSD's screens:
                        items from the vehicle's OSDn_* parameters, dragged on a character grid); setupKit
                        (shared: param writes, toolbar, reboot banner, `setup_command` runner), setupParams (write one param now,
                        `rebootStore`), setupStatus (each page's status in the page list); paramStore
                        (vehicle params, pending edits, write/files/compare, auto-read on connect),
                        paramTree (prefix tree), FullParamTree (the page; exports ParamGrid /
                        ParamDetail), paramGroups + ParamGroupsPanel (renamable, add / delete;
                        setting `params.groups`; right-click a parameter → Add to …), ftpStore +
                        VehicleFiles (VEHICLE > MAVFTP: the picked component's files; download files
                        or whole folders, upload, view as text, new folder, rename, delete, CRC32;
                        multi-select, right-click menu, sort, filter, progress with speed / cancel),
                        vehicleLogs + VehicleLogsButton (the "Download via MAVLink…" button and window
                        of DATA > Log Playback and REVIEW: one component on both),
                        DroneCan + dronecanUtil (VEHICLE > DroneCAN: connect bar, Nodes / Parameters /
                        Inspector / Stats / Debug log / Filter tabs; polls `dronecan_state`),
                        Passthrough (VEHICLE > Passthrough: a program on this PC reaches a device on one
                        of the autopilot's serial ports; polls `passthrough_state`)
  system/               SETTINGS pages (this program on this PC): ButtonsSwitches,
                        LogicFunctions, SystemSettings (SETTINGS > General: MCS's own settings, display
                        units, map and terrain data folder, parameter docs), PluginsSettings (SETTINGS >
                        Plugins: add a folder, turn on / off, settings in the user's units, run, log),
                        OnlineServices (SETTINGS > Online services) and netSettings (its editors, shared
                        with the top bar's NetworkIndicator, SETTINGS > General and the maps' Online box)
  shell/                App (top menu), screens (the screen list: built-in + user screens, templates),
                        ScreenMenu (screen buttons, right-click menu, + to add), Workspace (generic
                        dockview screen: add-panel window menu, tab menu, copies), FlightDataView /
                        PlanView / SimView / ReviewView (DATA / PLAN / SIMULATE / REVIEW default layouts = templates),
                        planShortcuts, SetupScreen (grouped page list, Find; used by VehicleView and SystemView), ConnectionControls, SettingsMenu, ConfirmButton,
                        ContextMenu (every right-click menu: MenuItem, SubMenu; on the window's body, kept on screen, arrow keys),
                        NetworkIndicator (the network status and its questions),
                        windowing (drop zones, pop out / dock, saved layouts), GroupActions (tab-bar
                        ⇱ ▾ ⇲ and PanelTab: right-click / middle-click on a tab)
public/popout.html      empty page dockview moves popped-out panels into
reference-code/         NOT part of MCS (git-ignored): a local copy of Mission Planner source + local tools
```

## How data and commands flow

- **Data flows one way:** link thread → `Hub` (vehicle state) → snapshot at fixed 30 Hz → UI.
  The UI never waits on the link. Commands go UI → Tauri command → `Hub` method → link.
- **Nothing blocks the UI thread.** Tauri commands are `async`; blocking work uses
  `spawn_blocking`. Tile I/O runs off-thread.
- **Fault isolation:** link callbacks run inside `catch_unwind`; release builds use
  `panic = "unwind"` (the root Cargo.toml) — don't switch to abort. Every UI panel is wrapped in
  `PanelErrorBoundary`. Panics are appended to `%LOCALAPPDATA%\MCS\crash.log`. When the main
  window's page renderer dies, `src-tauri/src/page_crash.rs` reloads it at once, then after 2 s, then
  after 5 s; the next crash in a row opens the recovery page (`recovery.html`, `src/recovery/`:
  flight data, RTL, Disarm and reload buttons), which imports no panel, map or dock code.
- **System log** (`src-tauri/src/syslog.rs`): `log::…!` from every crate, panics, and UI errors
  (`PanelErrorBoundary`, uncaught errors: `system_log_write`) go to memory (last 2000 lines: the System Log
  panel, `panels/debug/` beside the MAVLink Inspector, polls it while open) and `%LOCALAPPDATA%\MCS\mcs.log` (writer thread; `mcs.previous.log` past 4 MB).
  `MCS_LOG=debug` for more; other crates only at warn and up.
- **High-rate drawing stays outside React.** HUD (canvas) and map (MapLibre) subscribe to stores
  directly and redraw on `requestAnimationFrame` only when dirty. Text panels use
  `useThrottledStore` (4–10 Hz).
- **Translations:** the UI's text is Lingui messages (`lingui.config.ts`); `src/core/i18n.ts` loads
  a language's catalogs (`src/locales/<locale>/`, a file for each folder of `src/` and each panel
  folder) as one chunk and sets each window's `dir` (Hebrew
  is right to left); the root is redrawn on a change. Rust's text is English.
- **Settings:** persistent UI settings go through `src/core/settings.ts` (`mcs.` localStorage
  keys). Rust keeps its own files in `%LOCALAPPDATA%\MCS` (logic functions, parameter docs,
  crash log, system log).
