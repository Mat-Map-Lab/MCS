# MCS: instructions for agents

MCS (Mission Control System): ArduPilot / PX4 ground station; Rust, egui, wgpu; Windows first.
Code maps: `docs/architecture.md` (crates), `docs/frontend.md` (the app, `src/`); commands: CONTRIBUTING.md.
Still missing against the earlier app, and who started what: `docs/parity.md` (keep it current).
The earlier React app is the tag `react-reference`: comments naming `.ts` / `.tsx` mean it.

## Hard rules (and what enforces each; "review" = nothing automatic)
- New features take ArduPilot / Mission Planner behavior from their docs, not memory (basic
  actions excepted); never copy or port Mission Planner's (GPLv3) or other incompatible code:
  `.github/PULL_REQUEST_TEMPLATE.md`, review; `mcs-features`.
- License texts come from their official source, never from memory; `THIRD-PARTY-NOTICES.txt` is
  generated: `node scripts/third-party-notices.mjs --check` in CI, `mcs-packaging`.
- Each crate has one job: a new module goes in the crate its name fits, else ask; `mcs-vehicle` and
  `mcs-map` never depend on each other: `docs/architecture.md`, `crates/mcs-net/tests/crate_layers.rs`, review.
- Numbers from outside are named for their source and cited, in one place: `mcs-constants`, review.
- Never crash, never block: files, network, serial and waits run off the UI thread; link callbacks and
  panels in `catch_unwind`, `panic = "unwind"`: `mcs-ui`, `mcs-vehicle-link`, review.
- Outside tests nothing may panic: no `unwrap`, `expect`, `panic!`; lists by `.get()`:
  CONTRIBUTING.md (4), clippy in CI.
- Everything internal is SI; convert only where shown or typed (`crates/ui/mcs-ui/src/units.rs`); parameters are never
  converted: `mcs-ui-controls`, review.
- UI text: `tr!` with plain American English; agents translate what they add; never respell what
  isn't ours or is stored: `mcs-i18n`.
- Waypoint table columns have fixed meanings, never relabeled per command: tests in
  `crates/mcs-mission/src/mission_commands.rs`.
- MCS never reads the full parameter list on its own; full reads and writes ask first while armed:
  `mcs-params`.
- No floating windows; buttons never resize when clicked; risky buttons ask first
  (`crates/ui/mcs-ui/src/confirm.rs`); the layout lock holds; colors come from the theme: `mcs-ui-controls`,
  `mcs-ui-shell`, review.
- A feature shown or edited on several pages offers the same settings on each (one shared editor), all
  pages in one change: `mcs-features`, review.
- Every outside request goes through `mcs-net`: `crates/mcs-net/tests/one_gate.rs`, `mcs-network`.
- Maps: open sources by default, Google / Bing only on opt-in; every layer shows its attribution;
  never bundle tiles or terrain: tests in `src/map_ui/sources.rs`, `crates/mcs-map/src/tiles.rs`; `mcs-maps`.
- Tests and trial runs: 127.0.0.1 only, fake vehicles, never UDP 14550, never the user's own files:
  `mcs-tests`, `drive-mcs`.
- Startup stays fast (window ~0.5 s): nothing slow before the first frame (unmeasured): `mcs-ui`.
- A PR with a visible UI change has before / after screenshots (open map sources only) attached
  with `gh … --attach`, never committed: `drive-mcs`.
- Commits are formatted by the pre-commit hook, only the files you change: `mcs-format`.
- CI runs the tests and checks on every PR: don't run them first (a single test only when it helps the
  work) or wait for CI, unless asked: `mcs-tests`. After editing AGENTS.md or a skill,
  `node scripts/check-agents.mjs` passes before you push: `mcs-skills`.

## Skills: read your task's
| Skill (in `.agents/skills/`) | When |
|---|---|
| `mcs-features/SKILL.md` | first, for a new feature or anything on more than one page |
| `mcs-constants/SKILL.md` | numbers from outside, shared math, citing sources |
| `mcs-ui/SKILL.md` | UI code: a panel, a page, state, settings, threads, startup, a new dependency |
| `mcs-ui-controls/SKILL.md` | buttons, confirmations, units, colors, toasts, wording |
| `mcs-i18n/SKILL.md` | shown text, translations |
| `mcs-ui-shell/SKILL.md` | screens, tiling, copies, pop-out windows, layout lock, saved layouts |
| `mcs-gpu/SKILL.md` | map drawing: wgpu, shaders, tiles, tracks, 3D; speed |
| `mcs-hud-layout/SKILL.md` | the HUD |
| `mcs-vehicle-link/SKILL.md` | connections, Hub, telemetry, modes, MAVLink and its crate, relay, .tlog files |
| `mcs-mission/SKILL.md` | the plan, waypoint columns, fence / rally, KML, mission protocol |
| `mcs-actions/SKILL.md` | Actions panel, sending commands, safety switch, Fly To Here |
| `mcs-params/SKILL.md` | parameters: reading, writing, docs; VEHICLE pages |
| `mcs-firmware/SKILL.md` | Install Firmware, flashing, bootloaders, mcs-flash |
| `mcs-logic/SKILL.md` | logic functions, buttons & switches, a new readout |
| `mcs-joystick/SKILL.md` | joystick / gamepad, RC overrides |
| `mcs-rtk/SKILL.md` | RTK / GPS Inject, NTRIP |
| `mcs-plugins/SKILL.md` | plugins: mcs-plugin, manifests, services |
| `mcs-maps/SKILL.md` | map types and sources, Google / Bing, tile servers |
| `mcs-map-data/SKILL.md` | data folder, tile cache, FAA chart, radar loops, terrain |
| `mcs-network/SKILL.md` | outside requests, online mode, mirrors, proxy, policy |
| `mcs-logging/SKILL.md` | a log line, the system log |
| `mcs-tests/SKILL.md` | tests: writing, placing, running |
| `mcs-format/SKILL.md` | formatting, pre-commit hook |
| `mcs-packaging/SKILL.md` | installer, bundled SITL, licenses, notices, releases |
| `drive-mcs/SKILL.md` | running MCS from a script, screenshots |
| `mcs-docs/SKILL.md` | the website's user guide (`site/`) |
| `mcs-skills/SKILL.md` | editing AGENTS.md or a skill |
