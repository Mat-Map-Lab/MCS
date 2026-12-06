---
name: mcs-tests
description: "Use when writing, placing or running tests in MCS: UI tests (Vitest), Tauri command and event tests, core loopback tests, stress tests, or the logic function latency benchmark."
---

# Where tests go and how to run them

## Placement
- **UI** (`npm test`): `*.test.ts(x)` next to the code. Vitest + jsdom + React Testing Library;
  the Rust side is Tauri's `mockIPC`. Code that talks to Rust uses `startApp()` from
  `src/test/harness.ts`: fresh modules, `sendTelemetry` emits what the pump emits, `commands()`
  lists what the UI invoked. Engine timing: `vi.useFakeTimers()` before `startApp`. Components:
  import them after `startApp` (same module instances), render with Testing Library.
- **Stress**: print their numbers and assert limits loose enough for any PC (debug builds
  included): UI `*.stress.test.ts` (`npx vitest run <file> --silent=false`), logic engine
  `cargo test -p mcs-logic --test engine_stress -- --nocapture` (simulated time).
- **Dev environment** (`npm run test:dev`, not in CI): starts and kills `npm run dev` in the
  combinations that broke it (leftover Vite, a running dev / release MCS, another program on the
  port, a stale PID file, two starts at once) on port 1520 with a fake mcs.exe; no Rust build.
  A change to `scripts/dev.mjs` gets a case there: `scripts/dev-stress/run.mjs`.
- **Logic functions**: behavior in Rust (`mcs-logic`: engine unit tests, `tests/logic_loopback.rs`
  with a fake vehicle, the `logic` commands in `ipc_tests.rs`); the UI's tests cover only its side
  (`src/logic/*.test.ts`: `startApp({ logic })` sets what `logic_state` answers, `sendLogic` emits
  the `logic` event).
- **Tauri layer** (`cargo test -p mcs --lib`): `src-tauri/src/ipc_tests.rs` on `tauri::test`'s
  mock runtime with a real Hub and a fake vehicle on loopback: commands as the WebView invokes
  them, events as it receives them.
- **Rust crates** (`cargo test --workspace` or `-p <crate>`): unit tests next to the code, loopback
  tests in each crate's `tests/` (`mcs-logic/tests/common` is a copy of mcs-vehicle's helpers); real SITL tests are `#[ignore]`.
- **Latency** of logic functions end to end, and under a busy / crashed WebView: `scripts/logic-bench/README.md`.
- **Map panning** (tile loading, frame rate) with and without an overlay: `scripts/map-bench/README.md`;
  run it for any change to map layers or overlays.
- **Startup time**: `npm run check:startup` (`.agents/skills/mcs-startup/SKILL.md`).
- **Spelling**: American English; names not ours (params, MAVLink, firmware) or
  stored never change. Frozen: `STORED` in `profile.test.ts`, `theme.test.ts`,
  `mcs-logic/testdata/logic-v1.json` and its `store.rs` tests.
- A regression test goes into its area's existing test file, not a new file named after the bug.

## Rules
- Sockets bind 127.0.0.1 only (each rebuilt test exe would get a firewall prompt), never a port
  Mission Planner holds (14550).
- Fake vehicles only (`src-tauri/crates/mcs-vehicle/examples/sim_vehicle.rs`, the test helpers); never a real vehicle.
- No wall-clock timing in pass/fail except stress tests' loose limits.
- A test that asserts a bug fixed fails without the fix: run it once without it.

## Running everything: CI does it
CI (`.github/workflows/check.yml`) runs `npm run check` on every PR, one named step per check:
the router and skills (`npm run check:agents`), the contract (`npm run check:contract`, includes
tsc), the notices, the bundle budget, the UI tests and the Rust tests.

- Don't run `npm run check` before committing or opening a PR, and don't wait for CI to finish
  unless the user asks. When the user reports a failure, the step's name says which check.
- Run a single test or check only when it helps the work, e.g. the test you are writing.
- Generated files CI only verifies, so make them before committing: after a contract change
  `npm run check:contract -- --write`; after a dependency change the notices
  (`.agents/skills/mcs-packaging/SKILL.md`).
