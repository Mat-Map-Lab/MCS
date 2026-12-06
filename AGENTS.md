# MCS: instructions for agents

MCS (Mission Control System): ground control station for ArduPilot and PX4, Rust core + Tauri 2
+ React UI, Windows. Hard rules and skill router. Humans: CONTRIBUTING.md.

## Start here
Architecture and code map: `docs/architecture.md`. Commands, dev env vars: CONTRIBUTING.md
("Get it running").

## Hard rules (what enforces each)
- Mission Planner (GPLv3) is a reference for formats and behavior only: never copy or port
  its code, or any code under an incompatible license: `.github/PULL_REQUEST_TEMPLATE.md`.
- License texts are fetched from their official source, never written from memory;
  `THIRD-PARTY-NOTICES.txt` is generated: `npm run check:notices`, `.agents/skills/mcs-packaging/SKILL.md`.
- Rust is the source of truth for everything that crosses to the UI; `src/core/generated/` is
  never edited by hand. The UI calls Rust only through `src/core/api.ts`, listens only through
  `src/core/events.ts`; Rust emits only with `emit_ui` after `ui_events!`: `npm run check:contract`.
- Each Rust crate has one job (`mcs-util`, `mcs-vehicle`, `mcs-map`, `mcs-logic`, `mcs-plugin`, the app): a new
  module goes in the crate whose name it fits, else ask; `mcs-vehicle` and `mcs-map` never
  depend on each other: `docs/architecture.md` ("Which crate a module goes in").
- A closed set of values that crosses the boundary is a Rust enum, not a string:
  `.agents/skills/mcs-contract/SKILL.md`.
- Never crash, never block: link callbacks in `catch_unwind`, `panic = "unwind"`, every panel in
  `PanelErrorBoundary`, blocking work off the UI thread: `.agents/skills/mcs-vehicle-link/SKILL.md`.
- Everything internal is SI; convert only where shown or typed; parameters are never converted:
  `.agents/skills/mcs-ui-controls/SKILL.md`.
- American English; never respell what isn't ours or what is stored:
  `.agents/skills/mcs-tests/SKILL.md`.
- Waypoint table columns have fixed meanings, never relabeled per command; params only through
  `src/mission/catalog.ts`: `mission_commands.rs` tests.
- MCS never reads the full parameter list on its own; full reads and writes ask first while
  armed: `.agents/skills/mcs-params/SKILL.md`.
- No floating windows; buttons never change size when clicked; risky buttons are a
  `ConfirmButton` in `CONFIRMABLE`; layout-changing UI checks the layout lock; colors use theme
  variables: `.agents/skills/mcs-ui-controls/SKILL.md`, `.agents/skills/mcs-windows/SKILL.md`.
- Maps: open sources by default; Google / Bing download only after the user opts in, never
  when locked by policy; every layer shows its attribution; never bundle tiles or terrain; no
  Google / Bing imagery in screenshots: `src/panels/map/mapTypes.test.ts`, tiles.rs tests.
- Tests and benchmarks bind 127.0.0.1 only, use fake vehicles, and never a port Mission Planner
  holds: `.agents/skills/mcs-tests/SKILL.md`.
- Startup stays fast (window ~0.5 s, first frame ~0.75 s): `npm run check:bundle`,
  `npm run check:startup` (release build), `.agents/skills/mcs-startup/SKILL.md`.
- A pull request with a visible UI change has screenshots of it (before / after), open map
  sources only, attached to the PR with `gh … --attach`; media never goes in the repo or on a
  media branch: `.agents/skills/drive-mcs/SKILL.md`.
- CI runs `npm run check` on every PR: don't run it before committing or opening a PR, and
  don't wait for CI unless asked; fix failures when the user reports them. Generated files are
  still yours to update: `.agents/skills/mcs-tests/SKILL.md`.

## Skills: read the one for your task
| Skill | When |
|---|---|
| `.agents/skills/mcs-contract/SKILL.md` | a Tauri command, an event, a Rust type the UI sends or receives |
| `.agents/skills/mcs-vehicle-link/SKILL.md` | connections, the Hub, telemetry, modes, MAVLink, the mavlink crate |
| `.agents/skills/mcs-mission/SKILL.md` | PLAN, waypoint columns, fence / rally, KML, the mission protocol |
| `.agents/skills/mcs-actions/SKILL.md` | the Actions tab and its tiles, the safety switch, Fly To Here |
| `.agents/skills/mcs-params/SKILL.md` | reading / writing parameters, their docs, CONFIG parameter pages, SETUP pages (servo output, calibrations, battery) |
| `.agents/skills/mcs-logic/SKILL.md` | logic functions, a new readout |
| `.agents/skills/mcs-maps/SKILL.md` | map types and sources, Google / Bing, tile servers, MapLibre |
| `.agents/skills/mcs-map-data/SKILL.md` | the data folder, tile cache, FAA chart, map overlays (sectional, IEM / NOAA radar, loop overlays), SRTM terrain |
| `.agents/skills/mcs-ui-shell/SKILL.md` | screens, panel modules and copies, tabs, layout lock, resets |
| `.agents/skills/mcs-windows/SKILL.md` | tiling, pop-out windows, saved layouts, dockview |
| `.agents/skills/mcs-ui-controls/SKILL.md` | buttons, confirmations, units, themes, settings |
| `.agents/skills/mcs-hud-layout/SKILL.md` | HUD elements, the AOA gauge, the LAYOUT screen, UI profiles |
| `.agents/skills/mcs-plugins/SKILL.md` | plugins: mcs-plugin, the manifest, CONFIG > Plugins, the Plugin panel, a page's bridge |
| `.agents/skills/mcs-packaging/SKILL.md` | installer, bundled SITL, licenses, notices, releases |
| `.agents/skills/mcs-tests/SKILL.md` | writing, placing or running tests; stress tests; the latency benchmark |
| `.agents/skills/mcs-logging/SKILL.md` | a log line (Rust `log::…!`, UI `systemLogWrite`), the system log, Report an issue |
| `.agents/skills/mcs-startup/SKILL.md` | Tauri setup, main.tsx, what the first screen imports, a new dependency |
| `.agents/skills/drive-mcs/SKILL.md` | running MCS and driving it from a script, screenshots |
