# CLAUDE.md

@AGENTS.md

Guidance for Claude Code when working in this repository. AGENTS.md (hard rules + skill router,
skills in `.agents/skills/`) is taking over from this file one area at a time; both apply.

## What this is

**MCS (Mission Control System)** is a ground control station for ArduPilot (Plane, QuadPlane/VTOL,
Copter, Rover/Boat, Sub) and PX4 vehicles over MAVLink. It is meant to replace Mission Planner
for its users: faster, less crash-prone, easier to customise, with a familiar layout
(DATA / PLAN / SETUP / CONFIG / SIMULATION top menu, HUD + tabs + map on the DATA screen).

Stack: **Rust core + Tauri 2 desktop shell + React/TypeScript UI** (Vite). Standalone Windows exe;
the UI is drawn by the system WebView2, not a browser.

Done: **DATA** (flight data), **PLAN** (mission editor), **CONFIG** (Full Parameter Tree),
**LAYOUT** (HUD editor), **SIMULATION** (ArduPilot SITL; a workspace screen of panels), user-defined screens (Blender-style
"scenes": saved dock layouts), **About** (⚙ menu > About MCS…: a dialog with version + build commit, GitHub
link, authors; `shell/AboutDialog.tsx`; the commit is stamped by `define` in vite.config.ts, external links open
through tauri-plugin-opener `openUrl`). SETUP is a placeholder. Future requirement: an **offline installer** (bundle
WebView2 via `webviewInstallMode: offlineInstaller`) for air-gapped PCs.

## Layout

Follows Tauri's standard layout (v2.tauri.app/start/project-structure): web frontend at the root,
Rust side in `src-tauri/`, which is the top of the Cargo workspace (Cargo.toml, Cargo.lock,
target/ all live there; the `mcs-core` and `mcs-logic` library crates are members under `src-tauri/crates/`).
npm commands run from the repo root; cargo commands run from `src-tauri/`.

```
package.json, index.html, vite.config.ts, tsconfig*.json   web frontend (Vite + React)
.vscode/                VS Code recommendations (keep .vscode at the repo root only)
src-tauri/              Tauri app + Cargo workspace root: tauri.conf.json, capabilities/, icons/, build.rs
  Cargo.toml            the `mcs` app package + [workspace] (members: crates/mcs-core, crates/mcs-logic) + release profile
  src/lib.rs            Tauri commands, 30 Hz telemetry pump, mcstile:// protocol, panic log
  src/plan.rs, sim.rs   PLAN and SIMULATION commands
src-tauri/crates/mcs-core/   all vehicle/link logic, no UI dependency (unit + integration tested)
  src/link.rs           transports (serial/UDP/TCP), reader + GCS-heartbeat threads, LinkConfig
  src/hub.rs            Hub: owns the link, per-vehicle state, commands (arm, mode, RTL…), events
  src/vehicle.rs        VehicleState: telemetry decoded into UI units (≈ MP CurrentState)
  src/modes.rs          flight-mode tables per firmware
  src/tiles.rs          map tiles from Mission Planner's cache (+ optional download into it);
                        root switchable at run time (`set_root`, data folder); open layers, Google /
                        Bing download policy (`TilePolicy`), user tile servers (`CustomTileServer`)
  src/mission.rs        mission model + MAVLink mission protocol download/upload (retries), for the
                        three lists (MissionKind: mission / fence / rally, by mission_type)
  src/kml.rs            Google Earth .kml / .kmz shapes (fence import) (KMZ via zip.rs)
  src/mission_commands.rs  command catalogue: FIXED columns → P1-P4 slot per vehicle (tested)
  src/wpfile.rs         .waypoints (QGC WPL 110) read/write, byte-identical to Mission Planner
  src/srtm.rs           terrain elevation from MP's SRTM .hgt cache (folder switchable: `set_dir`);
                        `lookup(lat, lon, fetch)` downloads missing 1° squares as MP does (terrain.ardupilot.org
                        SRTM1 then SRTM3, one at a time ≥1 s apart, listings cached a week in MP's format,
                        ocean = on no list; off with the maps' Online box: `set_online`). Never blocks:
                        answers `Downloading`, ask again
  src/zip.rs            tiny zip reader (one stored/deflated entry): KMZ, terrain .hgt.zip
  src/sitl.rs           SITL download/start/stop (MP's Windows builds), kill-on-close job object;
                        stable binaries copied from the installer's bundle (`with_bundled`) first;
                        `SitlOptions.custom_binary` (user's own build; non-.exe copied to custom\)
                        and `extra_args` (appended, `split_args`) from the SIMULATION page
  src/params.rs         parameters: download (MAVFTP param.pck with defaults, else PARAM_REQUEST_LIST
                        + gap re-requests), set (PARAM_SET confirmed by echo), commit, .param files
  src/ftp.rs            minimal MAVLink FTP client (read one file)
  src/param_meta.rs     parameter docs: ArduPilot apm.pdef.xml (downloaded + cached in
                        %LOCALAPPDATA%\MCS\params) or Mission Planner's installed XML offline
  examples/sim_vehicle.rs  fake vehicle for development (no SITL needed)
  tests/                hub_loopback, mission_loopback (fake vehicles, loopback only),
                        sitl_live (mission + fence/rally), sitl_params_live (real ArduPlane;
                        #[ignore], internet first time)
src-tauri/crates/mcs-logic/  logic functions in Rust, on mcs-core's public API only (mcs-core never depends
                        on it): model (rules as stored / exported), catalogue (inputs + actions: editor
                        labels and values), engine (pure: activation, hold, chains, repeat guards; tested
                        with a passed-in clock), runner (thread beside the link: evaluates 20 Hz, asks,
                        sends, LogicEvent to the UI), store (%LOCALAPPDATA%\MCS\logic.json);
                        tests/logic_loopback (fake ArduPlane on loopback)
src/                    web UI (TypeScript/React)
  core/                 framework-free: types (mirror Rust serde), api (invoke wrappers),
                        store (tiny observable + hooks), telemetry (event → stores),
                        settings (localStorage), units, fields (registry of readouts),
                        dataDir (map + terrain data folder, applied before the UI renders)
  mission/              catalogue (column↔slot access), planStore (3 documents: mission / fence /
                        rally, each with undo; "plan mode" picks the edited one), fence (shapes),
                        kmlImport, radii, jumps, geo,
                        vehicleMission (mission on the vehicle, auto-read on connect)
  sim/                  SITL status store (+ log)
  logic/                logic functions (CONFIG > Logic Functions; they run in Rust: mcs-logic): model
                        (editor side of the generated catalogue, examples), engine (client of the Rust
                        engine: state stores, questions, speech / sounds / screens, plan requests)
  panels/               one folder per dockable module + registry.ts (MODULES, each with its home column)
                        + instances.ts (panel copies: instance ids, per-copy settings)
    map/                baseMap (shared map setup), missionOverlay (markers + path), fenceOverlay
                        (fence polygons/circles + rally points), track, WindIndicator (DATA map
                        wind compass from VehicleState.wind: ArduPilot WIND / PX4 WIND_COV),
                        CursorReadout (both maps, bottom left: ground elevation AMSL from SRTM
                        above the coordinates under the mouse; one terrain lookup at a time; downloads
                        a missing square only at zoom level ≥ 9 (user choice; MP uses 7), re-asks every 1 s meanwhile). Zoom
                        levels shown to the user are tile levels (`tileZoom` in baseMap = MapLibre
                        zoom + 1, Mission Planner's / MPDataFetcher's numbers), under the +/- buttons
    plan/               PlanMapPanel, WaypointTablePanel, PlanToolsPanel, PlanModeSwitch, MissionButtons
    sim/                SIMULATION panels: SimSetupPanel ("Simulator": options, Start / Stop), SimMapPanel
                        ("Start Position": H marker), SimLogPanel; simOptions (shared `sim.options`)
    hud/                hudWidgets (every HUD element = movable widget + saved layout), drawHud
                        (horizon background + widgets), HudCanvas (shared by DATA + LAYOUT),
                        HudPopups (pre-arm / EKF / VIBE details)
  layout/               editors for the LAYOUT screen (HudLayoutEditor)
  config/               CONFIG pages: paramStore (vehicle params, pending edits, write/files/compare,
                        auto-read on connect), paramTree (prefix tree), FullParamTree (the page;
                        exports ParamGrid / ParamDetail), paramGroups + ParamGroupsPanel (renamable,
                        add / delete; setting `params.groups`; right-click a parameter → Add to …),
                        SystemSettings (CONFIG > System: MCS's own settings, display units,
                        map and terrain data folder)
  shell/                App (top menu), screens (the screen list: built-in + user screens, templates),
                        ScreenMenu (screen buttons, right-click menu, + to add), Workspace (generic
                        dockview screen: add-panel window menu, tab menu, copies), FlightDataView /
                        PlanView / SimView (DATA / PLAN / SIMULATION default layouts = templates),
                        planShortcuts, ConfigView, LayoutView, ConnectionControls, SettingsMenu, ConfirmButton,
                        windowing (drop zones, pop out / dock, saved layouts), GroupActions (tab-bar
                        ⇱ ▾ ⇲ and PanelTab: right-click / middle-click on a tab)
public/popout.html      empty page dockview moves popped-out panels into
reference-code/         NOT part of MCS (git-ignored): a local copy of Mission Planner source + local tools
```

## Commands

Tools: Rust (rustup, MSVC), Node LTS. In Git Bash prepend `$HOME/.cargo/bin` and
`/c/Program Files/nodejs` to PATH if they aren't found.

```sh
# from the repo root
npm run tauri dev                      # run the app (hot reload for UI, rebuilds Rust on change)
npm run tauri build                    # release installer (NSIS) in src-tauri/target/release/bundle/
npx tsc --noEmit                       # type-check the UI
npm test                               # UI tests: Vitest + jsdom + React Testing Library, the Rust side
                                       # replaced by Tauri's mockIPC (src/test/harness.ts: startApp emits
                                       # "telemetry" like the pump and records every invoke); *.test.ts(x)
                                       # next to the code; *.stress.test.ts print numbers (--silent=false)
# from src-tauri/
cargo test -p mcs-core                 # core unit + loopback tests
cargo test -p mcs-logic                # logic functions: engine unit tests + loopback runner tests
cargo test -p mcs --lib                # Tauri commands / events on the mock runtime (tauri::test,
                                       # src/ipc_tests.rs; a real Hub + fake vehicle on loopback)
cargo test -p mcs-core --test sitl_live -- --ignored --nocapture   # real ArduPlane SITL round trip
cargo run -p mcs-core --example sim_vehicle            # fake ArduPlane → UDP 127.0.0.1:14550
# logic function latency benchmark (UI engine vs Rust prototype): scripts/logic-bench/README.md
cargo run -p mcs-core --example vehicle_lists          # dump mission/fence/rally as stored ON the vehicle
                                                       # (raw SI; SITL's 2nd port 127.0.0.1:5762, MCS can stay on 5760)
```

Dev helpers (env vars):
- `MCS_AUTOCONNECT=udp:14550` (also `udpout:host:port`, `tcp:host:port`, `serial:COM3:57600`) —
  connect on startup.
- `MCS_SIM_TARGET=127.0.0.1:14560`, `MCS_SIM_ARMED=1` — sim vehicle destination / start flying.
- `MCS_AUTOSITL=plane|quadplane|copter|heli|rover|boat` — start real SITL (stable) on launch.
- `MCS_START_SCREEN=data|plan|sim` — opening screen (useful for screenshots/testing).
- `MCS_LOGIC_FILE=<path>` — logic functions file instead of `%LOCALAPPDATA%\MCS\logic.json` (use it with a
  throwaway WebView2 profile when driving MCS, so the user's functions are never touched).
- **Windows Firewall:** binding a non-loopback port prompts once per new exe; Rust test exes
  get a new name on every rebuild. Tests and the sim bind **127.0.0.1 only**
  (`LinkConfig::UdpIn { local_only: true }`, `tests/common`) — keep it that way. SITL itself
  listens on 0.0.0.0:5760 and prompts once per binary (Cancel is fine; MCS connects locally).
- **Mission Planner often holds UDP 14550** on a developer PC. Use another port (e.g. 14560) for
  dev testing and never point the sim at a port Mission Planner is using.

## Architecture rules

- **Data flows one way:** link thread → `Hub` (vehicle state) → snapshot at fixed 30 Hz → UI.
  The UI never waits on the link. Commands go UI → Tauri command → `Hub` method → link.
- **Nothing blocks the UI thread.** Tauri commands are `async`; blocking work uses
  `spawn_blocking`. Tile I/O runs off-thread.
- **Fault isolation:** link callbacks run inside `catch_unwind`; release builds use
  `panic = "unwind"` (src-tauri/Cargo.toml) — don't switch to abort. Every UI panel is wrapped in
  `PanelErrorBoundary`. Panics are appended to `%LOCALAPPDATA%\MCS\crash.log`.
- **High-rate drawing stays outside React.** HUD (canvas) and map (MapLibre) subscribe to stores
  directly and redraw on `requestAnimationFrame` only when dirty. Text panels use
  `useThrottledStore` (4–10 Hz).
- **Screens (`shell/screens.ts`, setting `screens.v1`):** the top menu is a list of
  workspace screens (DATA, PLAN, SIMULATION and screens the user adds with "+": a copy of a screen, or the
  DATA / PLAN / SIMULATION / empty template) and built-in pages (SETUP, CONFIG, LAYOUT: locked,
  drawn with 🔒, still special-cased in App). The screen buttons scroll sideways in their own
  strip when they don't fit (wheel, ‹ › arrows at an edge with more past it, ▾ lists them all); +, ▾ and RESET SCREENS stay
  outside it, always visible. Drag screen buttons to reorder. Right-click a screen:
  rename, icon, duplicate, delete (user screens), hide (built-ins; + menu shows them again), reset
  layout (DATA / PLAN / SIMULATION only: user screens have no default, they only start from a template:
  `WorkspaceDef.resettable`). A screen's layout is saved under
  its workspace id (`workspaceIdOf`: DATA is "flightData" for old layouts). User screens mount on
  first visit. The Logic "Switch screen" action lists the screens live (`SCREEN_CHOICES()`).
  Resets name what they reset: "⟲ RESET SCREENS" at the end of the screen buttons (emergency, two
  clicks: built-in screens all shown, default names, default order ahead of user screens; DATA /
  PLAN layouts to default, their pop-outs closed; user screens are never touched); "Reset <SCREEN> layout" in the window menu,
  ⚙ menu and screen right-click menu; "Reset HUD" on LAYOUT; ⚙ > "Reset all UI…" (`resetAllUi`:
  deletes user screens and panel-copy settings, built-ins + DATA / PLAN layouts to default; keeps
  units, HUD layout, logic functions, param groups, data folder).
- **Adding a module (panel):** create `src/panels/<name>/`, add one entry to `MODULES` in
  `panels/registry.ts` with its `home` (data / plan / config / sim: its column in the add-panel menu).
  Every workspace screen offers every module. Ids are global and saved in layouts: to rename one,
  add the old id to `MODULE_ID_ALIASES`. Default layouts use `addModule()` so titles come from the
  registry. `resizePriority` (high: maps, low: HUD) drives window-resize behaviour.
- **Adding panels / copies (`panels/instances.ts`):** the window menu (tab-bar ▾ or right-click)
  *adds* a module as a tab in that group. `multi: true` modules (Quick, Status, Messages, Flight
  Map, Waypoints) get another copy; others are one per screen and are moved there instead. A panel's
  dockview id is its instance id: the first copy's is the module id (plain settings keys, shared
  across screens as before), extra copies are `<module>~<unique>` with settings under
  `<key>@<instance id>` (starting from the first copy's). Always use `moduleOf(panel.id)` /
  `moduleDef(id)` (accepts instance ids), never compare panel ids to module ids for multi modules.
  In a panel use `usePanelSetting` / `usePanelKey` for settings that should differ per copy. Titles
  are renumbered ("Quick 2"). Unknown modules in a saved layout are dropped, not the whole layout.
- **Layout lock** (🔒 button under the ⚙ in the top bar, `shell/uiLock.tsx`, setting `ui.locked`):
  dockview `disableDnd` (no dragging, pop-outs included; resizing panels still works by user choice), no tab-bar ⇱ ▾,
  tab ✕, tab / window menus, middle-click close or "Add panel…"; screen buttons can't be dragged,
  right-clicked, added (+) or reset; ⚙ hides the resets. Switching screens / tabs and everything
  inside panels still work. `.ui-locked` on each window's <html> for CSS. New layout-changing UI
  must check `useUiLocked()` / `isUiLocked()`.
- **Tabs:** right-click a tab: Close, Close other tabs, Pop out this tab, Add another copy;
  middle-click closes. `hideTabClose` (DATA template) only hides the ✕.
- **Windows (tile / pop out):** panel groups are tiled in the workspace grid (tabs and splits, VS Code
  drop zones: `dropZones` in `shell/windowing.ts`) or popped out into a real OS window. There are
  **no floating windows (user requirement)**: never use `addFloatingGroup` / `floating:`. Pop-out:
  (dockview `addPopoutGroup` → `window.open('/popout.html')`, allowed only for MCS's own URLs by
  `create_main_window` in `src-tauri/src/lib.rs`, which opens them as Tauri windows (no URL bar)
  titled from `document.title`, set in `GroupActions`; `styles.css` hides a lone tab bar there; the main window is built there, `"create": false`
  in tauri.conf.json). A popped-out panel still runs in the main window's JS, so stores are shared.
  Rules for panel code: use the panel's own window (`el.ownerDocument.defaultView`) for
  `requestAnimationFrame` / `devicePixelRatio`, not the global `window`. `PanelHost` (Workspace)
  re-creates a panel when it moves to another window, so MapLibre etc. bind to the right one.
  Saved layouts store pop-outs back in their grid spot (`tiledLayout`; they can't reopen without a click).
  Pop-out windows get the tab-bar right-click menu and planning shortcuts through `onPopoutWindow`
  (Workspace), and a ▾ menu (pop-out → "Return to MCS"). A single-panel pop-out hides its tab bar;
  its ⇲ ▾ buttons appear in the top-right corner on hover (styles.css). Pop-out titles carry the
  screen name. Planning shortcuts (`shell/planShortcuts.ts`: Ctrl+Z/Y, Delete) work on any screen
  whose grid holds the Planner Map or a Waypoints table, and in pop-outs holding one.
- **Waypoint table columns have FIXED meanings (user requirement).** Never relabel columns per
  command like Mission Planner does. Every column↔P1-P4 mapping lives in
  `mission_commands.rs` (with tests that no slot/field is mapped twice per vehicle family);
  the UI reads/writes params only via `mission/catalogue.ts` (`getField`/`setField`), which
  touches exactly one slot. Unmapped slots are preserved, surfaced via the row's "+n" badge and
  the "Raw P1–P4" view. Changing a row's command clears P1-P4. Add commands/columns there + tests.
- **Fence and rally points** are separate vehicle lists moved by the same protocol
  (`MissionKind`; no home item; fence points always uploaded with frame GLOBAL). Fence
  commands 5000-5004 and rally 5100 are in the catalogue with `kind`; a polygon is a run of
  vertices whose P1 = corner count: the UI keeps a `poly` id per vertex and `normaliseFence`
  rewrites P1 and keeps each polygon contiguous on every edit. The Mission / Fence / Rally mode
  (`planModeStore`, setting `plan.mode`) is shared by PLAN and the DATA Waypoints tab. Files:
  Mission Planner writes all three in `.waypoints` format (with a home line); loading sorts the
  items into their lists by command. Verified against real ArduPlane (`sitl_live` fence test).
- **Map overlays** (`mission/overlays.ts`, setting `map.overlays`): KML shapes drawn by
  `panels/map/overlayLayer.ts` as plain GeoJSON lines under everything else on both maps. No
  markers or handlers, so they never take clicks; never sent to the vehicle. "Overlay" is a
  fourth plan mode (`PlanMode`) that is not a vehicle list: in it `editingKind()` is null and
  list actions/shortcuts are off. "Load KML" (`mission/kmlImport.ts`) asks inclusion /
  exclusion / overlay in a plain-DOM dialog (works in pop-out windows).
- **Mission protocol:** always reply with `MISSION_ITEM_INT` (even to the old MISSION_REQUEST) —
  float MISSION_ITEM loses ~1 m. ArduPilot treats item 0 as home (stored separately in
  `Mission.home`); PX4 has no home item. Uploading right after boot returns NO_SPACE.
- **Actions tab "Change Altitude"** = MISSION_ITEM_INT with `current = 3` (ArduPilot's "altitude
  change only", as Mission Planner), answered by MISSION_ACK, so it shares the mission-transfer lock
  (`plan::change_altitude`). "Change Speed" = DO_CHANGE_SPEED; ArduPlane accepts it only in Auto /
  Guided (FAILED otherwise; verified on SITL). Loiter radius writes WP_LOITER_RAD / LOIT_RADIUS
  via `paramStore.writeParamNow` (keeps a negative = anticlockwise sign). Hardware safety switch
  ("Servos Safed" / "Servos Active"): state = SYS_STATUS MOTOR_OUTPUTS enabled
  (`VehicleState.outputs_active`); toggle = DO_SET_MODE base mode 128
  (MAV_MODE_FLAG_DECODE_POSITION_SAFETY), custom 1 = safe, 0 = live (as Mission Planner); safing
  is click-then-hold 3 s by default. Verified on SITL.
- **Actions tab = a grid of tiles (user requirement: arranged ONLY on LAYOUT > Actions tab, never
  on the tab itself).** `panels/actions/actionsGrid.ts` (setting `actions.grid.v2`: cols × rows,
  `locked`, tiles with x / y / w / h; `fits` = inside and on free cells only), tiles in
  `actionTiles.tsx` (`TILE_DEFS`: arm, force, armed indicator, safety, mode button (quick slot of
  the firmware's `QUICK_MODES` or a fixed mode), mode list, current mode, WP pick / prev / next,
  speed / altitude / loiter, heading). `ActionsGridView`: rows are a normal button (30 px, 13 px
  text) and never grow (user: big stretched buttons were rejected); only a too-short panel shrinks
  rows + text to fit, so no scroll bar. Default = the original tab with section headings. Editor `layout/ActionsLayoutEditor.tsx`: real tiles as a preview, drag to
  move, corner to resize, add / remove, "Lock grid" freezes it. A new action: add a tile type.
- **Parameter protocol:** ArduPilot values are numeric floats ("C cast"); PX4 integer params are
  bytewise in the float: `params::encode_value/decode_value` handle both, the UI sees numbers.
  Downloads try MAVFTP `@PARAM/param.pck?withdefaults=1` first (gives defaults; ~1400 plane params
  in ~2 s on SITL), then fall back to the list protocol. A write is "done" only when the echoed
  PARAM_VALUE matches; `*_ENABLE` params are written last and trigger a re-read (new params appear).
  **MCS never reads the full parameter list on its own (user requirement).** Only: Refresh Params,
  the read on connect when "Pull params on connect" is ticked (box under the connection fields,
  setting `conn.pullParams`, default on; checked at connect time), and the re-read after writing an
  `*_ENABLE` param. **Armed vehicle:** every full read or write asks first while armed (Refresh
  Params, Write Params, the post-`*_ENABLE` re-read), and the read on connect waits until the
  vehicle disarms (`paramStore.waitingForDisarm`; reading all params over a weak link in flight
  takes minutes).
- **License: GPL-3.0-or-later** (LICENSE; `license` in package.json and every Cargo.toml).
  License texts are never written from memory: LICENSE and `licenses/` are the official files
  (gnu.org; GCC's COPYING.RUNTIME and libquadmath COPYING.LIB), CONTRIBUTING.md quotes the DCO
  from developercertificate.org. `THIRD-PARTY-NOTICES.txt` is generated from the dependencies'
  own license files (`scripts/third-party-notices.mjs`; `npm run check:notices` fails when a
  dependency changed). A package published without a license file gets one from
  `licenses/third-party/` (text from its exact source commit, recorded in `sources.json` with the
  versions it covers; a new version is reported missing until rechecked). `fetch-sitl.mjs` writes `sitl\NOTICE.txt` (ArduPilot commit and Cygwin
  version read from the binaries, source links) and copies `licenses/` into the bundle; the
  installer ships LICENSE and the notices beside mcs.exe. Contributions are signed off (DCO).
  Community files: CONTRIBUTING.md, CODE_OF_CONDUCT.md (Contributor Covenant 2.1, verbatim),
  SECURITY.md, RELEASING.md (release steps, incl. the source of the shipped GPL binaries),
  `.github/` (CI runs `npm run check` on Windows for every PR; issue / PR templates).
- **Parameter docs aren't bundled** (ArduPilot's, GPL): downloaded from autotest.ardupilot.org and
  cached a week, else read from Mission Planner's install (`param_meta::load`).
- **SITL** must die with MCS: it is placed in a kill-on-close Windows job object (`sitl.rs`).
- **Installer** (NSIS, `bundle.windows.nsis` in tauri.conf.json): install mode `both` (just me →
  %LOCALAPPDATA%\MCS, all users → Program Files). `src-tauri/installer-hooks.nsh` adds the "Map and
  terrain data" folder page (after the files are installed: hooks can only add a page at
  `NSIS_HOOK_PREFINISHPAGE`) and records it in SHCTX `Software\MCS` `DataFolder`; written against
  tauri-cli 2.13's installer.nsi, recheck on upgrade. The stable ArduPlane / ArduCopter / ArduRover
  SITL ship as resources (`src-tauri/sitl-bundle/` → `$INSTDIR\sitl`, fetched by
  `scripts/fetch-sitl.mjs` in `beforeBuildCommand`, git-ignored; ArduPilot publishes Windows SITL
  only for current stable / beta / master). **Never bundle map tiles** (Google / Bing / Esri terms
  forbid redistribution; user decision) and no terrain either. **WebView2 is NOT included**
  (`webviewInstallMode: embedBootstrapper`: setup downloads it if the PC lacks it, so the installer
  needs internet on such a PC). A true offline installer may be wanted later: switch to
  `offlineInstaller` (~130 MB more; user decided against it for now).
- **Buttons never change size when clicked (user requirement):** a button that grows wraps to the
  next row and moves away from the cursor. `ConfirmButton` reserves room for its confirm label
  (`.confirm-stack`; `keepSize={false}` only for ✕ icons at a row end and full-width menu items);
  a label with a changing count reserves its widest text (`.size-stack`, e.g. Write Params);
  progress is shown inside the button (MissionButtons `progressFill`), not as text beside it.
- **Adding a readout:** readouts are computed in Rust (`mcs-core/src/readouts.rs`: `READOUTS` + a case in
  `value`, sent as `VehicleState.readouts`); `npm run check:contract -- --write` regenerates the UI list
  (`core/generated/readouts.ts`) and the samples; add its old-style formula to `src/test/readoutReference.ts`
  (`core/fields.test.ts` checks both agree). Quick, Status and logic conditions pick it up.
- **Logic functions** run in Rust (`crates/mcs-logic`, started in Tauri setup; commands + the `logic`
  event in `src-tauri/src/logic.rs`), beside the link, so a UI reload, a busy JS thread or a crashed
  WebView doesn't stop them (measured: `scripts/logic-bench/README.md`). "When all/any conditions →
  actions". Saved by Rust in `%LOCALAPPDATA%\MCS\logic.json` (export format; `MCS_LOGIC_FILE` overrides;
  the old `logic.rules.v1` / `logic.controls.v1` settings are migrated once when Rust has no file, then
  left as a backup). Inputs and actions: `catalogue.rs` (every numeric readout is an input; numbers SI,
  edited in display units; `arg: "point"` inputs take a lat, lon), generated for the editor as
  `core/generated/logicCatalogue.ts`; `logic/model.ts` adds the editor's side (choices from the
  vehicle's modes / mission commands, operator words, defaults, examples). A new action: an
  `ActionKind` + catalogue entry + a case in `runner.rs` (`carry_out` / `execute`) + its words in
  `catalogue::describe` and `logic/engine.ts` `describeAction` (`logic-describe-samples.json` checks
  both agree). The engine (`engine.rs`, pure, clock passed in) evaluates 20 Hz, chains settle in one
  step. **Each function watches one vehicle** (maintainer decision, PR #12): "Vehicle"
  (`LogicRule.vehicle`: the one selected in the UI, `logic_select_vehicle`, else the first; or a
  fixed system id) and "For" (`vehicleKind`: any / fixed wing incl. VTOL / multirotor incl. heli,
  from `VehicleClass`; with "selected", the selected vehicle if it is of that kind, else the first
  of that kind). Defaults (selected, any) = nothing to set up with one vehicle; radios etc. are
  never vehicles (`is_vehicle_heartbeat`). No vehicle of its kind: it doesn't apply (stops without
  "end" actions, as if disabled; `LogicState.watching` lacks it, the editor says so). When the
  vehicle a function watches changes (another one selected), it takes that vehicle's state without
  running actions, and so do functions that follow it ("function X is active") in that step. Vehicle commands run once per activation, only to a connected vehicle,
  ask first unless the function's "Prompt for confirmation" (`LogicRule.confirm`) is off (Send /
  Don't send shown by the UI, answered with `logic_answer`; 20 s, no answer = not sent, counted in
  Rust; arm / disarm always ask, reading never does: `asks_first`), and don't repeat within 30 s;
  other one-off actions not within 5 s; that guard is skipped when a button press started the
  function. "Write mission" asks the UI for the plan (`needPlan` → `logic_plan_reply`, 5 s) and
  refuses an empty one. The UI (`logic/engine.ts`) mirrors the state (active, switches, pressed,
  live condition values, HUD texts through the `logicText` widget, open questions) and does what
  only it can: messages, speech, sounds, switching screens, PLAN updates. Buttons / switches
  (switch positions not saved, all start off) are inputs `ctrl:<id>`, pressed in the "Logic
  Controls" module (`panels/logic`, home: config, opened on DATA). Export / import: JSON
  `{ format: "mcs-logic-functions" }`, imported as copies with new ids (references remapped; unknown
  actions / operators left out). Keep it easy to read: the editor shows a one-sentence summary and
  each condition's live value (from Rust).
- **Adding a HUD element:** add a `WidgetDef` to `HUD_WIDGETS` in `panels/hud/hudWidgets.ts`
  (default placement = centre as a fraction of the HUD + scale; draw into its own box, sizes x `k`).
  The LAYOUT editor and saved layouts (`hud.layout.v1`, merged over defaults) pick it up.
  Clickable widgets open a popup in `HudPanel`. The AOA gauge (Mission Planner's, from ArduPilot
  AOA_SSA) takes its zone angles from LAYOUT (`panels/hud/aoaZones.ts`, setting `hud.aoaZones.v1`,
  defaults = MP's 0 / 15.6 / 25°; there is no AOA_CRIT parameter in ArduPilot).
- **Adding something to LAYOUT:** add an entry to `ITEMS` in `shell/LayoutView.tsx` with its editor.
  LAYOUT has: AHRS / HUD, Actions tab (the tile grid editor, see "Actions tab = a grid of tiles"),
  Confirmations.
- **Confirmations (user choice per button):** every risky button is a `ConfirmButton` with a
  `confirmId` registered in `CONFIRMABLE` (`shell/confirmStyles.ts`, setting `confirm.styles.v1`):
  styles "Click twice" (default), "Click, then hold" (hold time; a double click or a bouncing mouse
  can't trigger it; default for safing the servos, 3 s), "Confirm window" (plain-DOM modal, works in
  pop-outs; Confirm enabled after 400 ms) and "No confirmation". LAYOUT > Confirmations lists them
  all with a "Try it" button. A new risky button: add a `CONFIRMABLE` entry and pass its id.
- **Rust ↔ TS contract:** generated from Rust, checked by `npm run check:contract`; rules in
  `.agents/skills/mcs-contract/SKILL.md` (moved to AGENTS.md).
- **Units (user requirement):** everything internal is SI (telemetry, plan documents, files, and
  everything sent to the vehicle). Convert only where a value is shown or typed in, via
  `core/units.ts` (`useUnits`/`getUnits`, `convert`/`toSI`, `formatQ`, `decimalsFor`; per-quantity
  choice on CONFIG > System, setting `units.v2`). Quantities: speed, alt, dist (ground distances),
  short (radii / crosstrack), vspeed. Mission columns that hold lengths/speeds are listed in
  `FIELD_QUANTITY` (catalogue.ts; negative speed = "no change" flag, never converted); Raw P1-P4
  and **parameters are never converted**. Typed-in values: `shell/UnitInput`.
- **Map sources (release requirement: no terms-of-service violations by default):** the map toolbar
  picks a map kind (satellite, hybrid, street, topo, sectional, other) then, when the kind has more
  than one, its source (`MapType.kind` / `source` in `panels/map/mapTypes.ts`; the saved `map.type`
  is still one id, old ids like `google-hybrid` kept). The open
  layers (Sentinel-2 cloudless 2016 by EOX: CC BY 4.0, NOT a later year, those are non-commercial;
  USGS imagery / topo: public domain, US only, level ≤ 16; OpenStreetMap; the FAA chart) are the
  default map types and download freely. Google / Bing (`Layer::commercial`) are not offered for
  other programs: their cached tiles always show, and a Google / Bing source is in the menus only
  when the cache has its tiles (`shownMapTypes`; Rust `layers_present` counts non-empty folders)
  or downloads are on; a saved choice not offered shows the default and is kept. Missing tiles
  download only after the user
  accepts the notice on CONFIG > System (`config/MapSourceSettings.tsx`, setting
  `map.commercialTiles`, default off) and never when `HKLM\Software\MCS` DWORD
  `CommercialTileDownloads` = 0 (`commercial_locked_by_policy`, for organisations). Every layer
  shows its attribution (`ATTRIBUTION` in `panels/map/mapTypes.ts`, providers' own wording; the
  map's attribution control stays on). Requests send the honest `tiles::USER_AGENT` (never a
  browser's). **User tile servers** (`panels/map/customTiles.ts`, setting `map.customServers.v1`):
  each is a map type; Rust checks them (`CustomTileServer::check`) and caches them in
  `Custom-<id>`; added / removed, never edited; their attribution is escaped (plain text). The
  data folder, custom servers and the Google / Bing choice reach Rust before the first map renders
  (main.tsx).
- Maps start at their saved view (`map.view` / `plan.view` / `sim.view`), else `defaultView()` in
  `panels/map/baseMap.tsx`: the last SITL start location (`sim.options`), else Meigs Field. Views at
  0,0 are never used or saved; `VehicleState.has_position` is false within 0.001° of 0,0 (what an
  autopilot reports before it has a position).
- `getSetting(key, fallback)` caches the first fallback it is given as the value; to know whether
  the user really saved a setting use `isSettingSaved(key)`.
- **Themes (CONFIG > System > Theme, `core/theme.ts`, `config/ThemeSettings.tsx`):** a theme = values
  for the CSS variables in `styles.css` :root (+ light / dark `color-scheme`, base text size),
  written as a `<style id="mcs-theme">` in the main window and in every pop-out (`themeWindow`,
  kept updated). Built-ins: "MCS Default" (= the stylesheet's own values) and "High Contrast
  (Sunlight)"; user presets `theme.presets.v1`, current `theme.current.v1`; export / import
  `.mcstheme` (`{ format: "mcs-theme" }`). **New UI colours must use the theme variables** (or
  `color-mix` of them), not fixed hex, unless the element sets both its background and its text
  (badges, map markers, toasts). Adding a variable: add it to `:root`, `ThemeVar` / `THEME_VARS`
  and both built-ins (saved themes missing it take it from their built-in / scheme: `cleanTheme`).
- Persistent UI settings go through `core/settings.ts` (`mcs.` localStorage keys); dock layouts are
  saved under `layout.<workspace id>.v<n>` — bump a built-in's version if panel ids change incompatibly.

## Mission Planner as reference

`reference-code/MissionPlanner-master` (GPLv3) is a **reference for formats and behaviour**
(MAVLink usage, `.waypoints` / mission files, mode numbers in `ParameterMetaDataBackup.xml`,
tile cache layout). Re-implement from the spec/behaviour; don't copy or port its code, to keep
MCS's licensing independent.

Compatibility kept with Mission Planner:
- GCS identity sysid 255 / compid 190.
- Map tiles read from/written to `%ProgramData%\Mission Planner\gmapcache\TileDBv3\<lang>\<Layer>\<z>\<y>\<x>.jpg`
  (same layout the user's MPDataFetcher tool produces). SRTM terrain lives in `...\Mission Planner\srtm\`.
  The default data folder (`tiles::default_data_dir`) is the installer's choice (registry), else
  Mission Planner's when it exists, else `%ProgramData%\MCS` (same layout).
  **FAA VFR sectional** (`FaaVfrSectional`, MCS's own folder in that tree; not an MP layer): the FAA's
  ArcGIS tile service, tile levels 8-12 only (MapLibre enlarges 12), US only. Map type "FAA VFR
  Sectional" (over satellite) or the "Sectional" overlay box + opacity slider on any map type
  (setting `map.sectional`). Charts change every 56 days: editions are computed from the anchor
  3 Sep 2026 (`tiles::chart_edition_start`); a cached chart tile from an older edition or a week old
  is fetched again when online (else the cached one is shown). The advisory under the map-type list
  (`ChartAdvisory` in baseMap.tsx, from `chart_status`) shows the edition shown or "Caution: VFR
  chart is N days out of date". The service's edition comes from its ArcGIS catalogue item snippet
  (the MapServer description is NOT kept up to date). Ticking Online reloads the chart
  (`chartReloadStore`, new URL so no cache reuses stale tiles). No bulk download: the service
  forbids tile export, so only viewed tiles are cached.
  CONFIG > System can point both at a custom data folder with the same layout (setting `data.dir`,
  `core/dataDir.ts` → `set_data_dir` in lib.rs; source "missionPlanner" = the default folder).
  Tile URLs then carry `?d=<folder hash>` (ignored by Rust) so maps and the WebView cache never mix
  tiles from two folders; the default folder keeps plain URLs.

## Library notes (versions that bit us)

- `mavlink` 0.21: dialect path is `mavlink::dialects::ardupilotmega`; `MavHeader.system_id` is
  `u32` (MCS uses u8 ids and ignores >255). The `mav2-message-extensions` feature is on (needed
  for `mission_type`), so build messages with `..Default::default()`. Serial `recv()` retries
  timeouts forever — the reader uses `try_recv()` for serial.
- dockview workspaces must not lay out while hidden (zero size squashes panels): `Workspace`
  waits until visible and never saves a zero-size layout. Saved layouts are `layout.<id>.v<n>` (`WorkspaceDef.layoutVersion`,
  default 2; PLAN is 3) — bump a workspace's version when its default layout changes.
- Tauri's file-drop handler blocks HTML drag and drop on Windows (no-entry cursor on panel tabs): keep
  `dragDropEnabled: false` (main window) and `disable_drag_drop_handler()` (pop-outs).
- Window resizes: workspaces use `proportionalLayout={false}` and `applyResizePriorities` (windowing.ts)
  sets each group's internal `_priority` (map groups high, HUD low) so the map absorbs resizes and the
  HUD keeps its size. Recheck when upgrading dockview.
- dockview 8 evens out a row/column when a group leaves it; `keepSizesOnRemove` (windowing.ts) patches
  its internal gridview so only the neighbour grows. Recheck it when upgrading dockview.
- dockview keeps `renderer: "always"` panels (maps, HUD) in a transformed overlay layer, so a
  `position: fixed` element inside a panel is positioned relative to that layer, not the window.
  Context menus / popups go through `createPortal(…, el.ownerDocument.body)` (also right for pop-outs).
- dockview 8: React bindings are the separate `dockview-react` package.
- MapLibre `map.isStyleLoaded()` is also false while tiles are downloading, and the "load" event
  fires only once: never `if (isStyleLoaded()) f(); else map.once("load", f)` for later changes
  (a layer toggle made while tiles loaded was silently lost). Use `onStyleReady(map, f)`
  (`panels/map/styleReady.ts`; maps from createBaseMap are tracked).
- Endless map panning (`panels/map/dragWrap.ts`, on every map via createBaseMap): while the map is
  dragged, the cursor wraps to the opposite edge of the map (Rust `move_cursor_by` moves it) and
  MapLibre's internal mouse-pan `_lastPoint` is shifted by the jump so the map doesn't snap back.
  Internal API: recheck `dragPan._mousePan` when upgrading MapLibre.
- MapLibre 6: no default export; its worker must be registered via `panels/map/maplibreSetup.ts`
  (`setWorkerUrl` with a Vite `?url` import) or tiles won't render.
