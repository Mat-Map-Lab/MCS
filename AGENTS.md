# MCS: instructions for agents

MCS (Mission Control System): ground station for ArduPilot and PX4, Rust + Tauri 2 + React,
Windows. Code map: `docs/architecture.md`; commands, dev env
vars: CONTRIBUTING.md.

## Hard rules (what enforces each)
- New features take ArduPilot / Mission Planner behavior from their docs, not memory (basic
  actions excepted); never copy or port Mission Planner's (GPLv3) or other incompatible code:
  `.github/PULL_REQUEST_TEMPLATE.md`, `mcs-features`.
- License texts are fetched from their official source, never written from memory;
  `THIRD-PARTY-NOTICES.txt` is generated: `npm run check:notices`, `mcs-packaging`.
- Rust is the source of truth for everything that crosses to the UI; `src/core/generated/` is
  never edited by hand. The UI calls Rust only through `src/core/api.ts`, listens only through
  `src/core/events.ts`; Rust emits only with `emit_ui` after `ui_events!`: `npm run check:contract`.
- Each Rust crate has one job: a new module goes in the crate whose name it fits, else
  ask; `mcs-vehicle` and `mcs-map` never depend on each other:
  `docs/architecture.md` ("Which crate a module goes in").
- A closed set of values that crosses the boundary is a Rust enum, not a string: `mcs-contract`.
- Never crash, never block: link callbacks in `catch_unwind`, `panic = "unwind"`, every panel in
  `PanelErrorBoundary`, blocking work off the UI thread: `mcs-vehicle-link`.
- Everything internal is SI; convert only where shown or typed; parameters are never converted:
  `mcs-ui-controls`.
- American English; never respell what isn't ours or what is stored: `mcs-tests`.
- Waypoint table columns have fixed meanings, never relabeled per command; params only through
  `src/mission/catalog.ts`: `mission_commands.rs` tests.
- MCS never reads the full parameter list on its own; full reads and writes ask first while
  armed: `mcs-params`.
- No floating windows; buttons never change size when clicked; risky buttons are a
  `ConfirmButton` in `CONFIRMABLE`; layout-changing UI checks the layout lock; colors use theme
  variables: `mcs-ui-controls`, `mcs-windows`.
- A feature shown or edited on several pages offers the same settings on each (one shared
  editor), every page done in one change: `mcs-features`.
- Every outside request goes through `mcs-net`: `src-tauri/crates/mcs-net/tests/one_gate.rs`,
  `mcs-network`.
- Maps: open sources by default, Google / Bing only if the user opts in; every layer shows its
  attribution; never bundle tiles or terrain: `src/panels/map/mapTypes.test.ts`, tiles.rs tests.
- Tests and benchmarks bind 127.0.0.1 only, use fake vehicles, never a port Mission Planner
  holds: `mcs-tests`.
- Startup stays fast (window ~0.5 s, first frame ~0.75 s): `npm run check:bundle`,
  `npm run check:startup`, `mcs-startup`.
- A PR with a visible UI change has before / after screenshots (open map sources only) attached
  with `gh … --attach`, never committed: `drive-mcs`.
- Commits are formatted (rustfmt, Prettier) by the pre-commit hook, only the files you change;
  never reformat others: `npm run format`, `mcs-format`.
- CI runs `npm run check` on every PR: don't run it first or wait for CI unless asked; make
  generated files yourself: `mcs-tests`. But edited AGENTS.md or a skill: `npm run check:agents`
  passes before you push.

## Skills: read the one for your task
| Skill (in `.agents/skills/`) | When |
|---|---|
| `mcs-features/SKILL.md` | first, for a new feature or anything on more than one page |
| `mcs-contract/SKILL.md` | a Tauri command, an event, a Rust type the UI sends or receives |
| `mcs-vehicle-link/SKILL.md` | connections, Hub, telemetry, modes, MAVLink and its crate, .tlog files |
| `mcs-mission/SKILL.md` | PLAN, waypoint columns, fence / rally, KML, the mission protocol |
| `mcs-actions/SKILL.md` | Actions tab, its tiles, safety switch, Fly To Here |
| `mcs-params/SKILL.md` | parameters: reading, writing, docs; VEHICLE (tree, servos, calibrations, battery, Param Groups) |
| `mcs-firmware/SKILL.md` | Install Firmware, flashing, bootloaders, mcs-flash |
| `mcs-logic/SKILL.md` | logic functions, a new readout |
| `mcs-maps/SKILL.md` | map types and sources, Google / Bing, tile servers, MapLibre |
| `mcs-map-data/SKILL.md` | data folder, tile cache, FAA chart, overlays (sectional, radar loops), SRTM terrain |
| `mcs-network/SKILL.md` | outside requests, online mode, mirrors, proxy, policy, CSP |
| `mcs-ui-shell/SKILL.md` | screens, panel modules and copies, tabs, layout lock, resets |
| `mcs-windows/SKILL.md` | tiling, pop-out windows, saved layouts, dockview |
| `mcs-ui-controls/SKILL.md` | buttons, confirmations, units, themes, settings |
| `mcs-hud-layout/SKILL.md` | HUD elements, AOA gauge, their editors, UI profiles |
| `mcs-joystick/SKILL.md` | joystick / gamepad, RC overrides, Joystick panel |
| `mcs-rtk/SKILL.md` | RTK / GPS Inject, NTRIP |
| `mcs-plugins/SKILL.md` | plugins: mcs-plugin, manifests, SETTINGS > Plugins, the Plugin panel, page bridges |
| `mcs-packaging/SKILL.md` | installer, bundled SITL, licenses, notices, releases, nightlies |
| `mcs-format/SKILL.md` | formatting, the pre-commit hook, `npm run format` |
| `mcs-tests/SKILL.md` | tests: writing, placing, running; stress tests, latency benchmark |
| `mcs-logging/SKILL.md` | a log line (`log::…!`, `systemLogWrite`), system log, Report an issue |
| `mcs-startup/SKILL.md` | Tauri setup, main.tsx, what the first screen imports, a new dependency |
| `drive-mcs/SKILL.md` | running MCS and driving it from a script, screenshots |
| `mcs-skills/SKILL.md` | editing AGENTS.md or a skill |
