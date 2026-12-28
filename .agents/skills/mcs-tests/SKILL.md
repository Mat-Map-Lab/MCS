---
name: mcs-tests
description: "Use when writing, placing or running tests in MCS: unit tests, panels clicked without a window, loopback tests with fake vehicles, stress tests, benchmarks, live SITL tests."
---

# Where tests go and how to run them

## Placement
- **Unit tests** beside the code (`mod tests`), in the app and the crates. Logic worth testing is kept
  apart from its drawing.
- **A panel or page, without a window:** `draw::testing::Hand` (`crates/ui/mcs-ui/src/draw.rs`) draws it, clicks by the text
  shown, types, and says what is drawn. VEHICLE pages with a vehicle: `crates/ui/mcs-setup/src/setup/bench.rs`.
- **Loopback tests** (real Hub, fake vehicle on 127.0.0.1): the app's in `tests/`, a crate's in its own
  tests folder, such as `crates/mcs-vehicle/tests/hub_loopback.rs`. Helpers: `crates/mcs-vehicle/tests/common`
  (mcs-logic has a copy).
- **Stress:** `cargo test -p mcs-logic --test engine_stress -- --nocapture` prints numbers and has limits
  loose enough for any PC.
- **Live SITL:** `#[ignore]`d (`crates/mcs-sitl/tests/sitl_live.rs` and the like); only when asked: SITL
  listens on all interfaces.
- **Map speed:** `mcs-gpu`. **What it looks like:** pictures (`drive-mcs`); no test compares them.
- A regression test goes into its area's existing test file, not one named after the bug.

## Rules
- **127.0.0.1 only** (else each rebuilt test program gets a firewall prompt), a free port (bind port
  0), never 14550 (Mission Planner's).
- Fake vehicles only; never a real serial port, USB device or board. Flashing and motor code reach
  the outside through something a test replaces (`Outside` in `crates/ui/mcs-setup/src/setup/flash.rs`).
- Never the user's files: the settings store has no file in tests; what does gets a temporary folder.
  Tests share that store and the process's environment: don't change a default others rely on.
- No GPU, no internet, no files outside the repository (not the `react-reference` tag either: copy what
  you compare with into the test).
- No wall-clock timing in pass / fail but stress tests' loose limits; wait for a state with a
  deadline, not a sleep.
- A test that asserts a bug fixed fails without the fix: run it once without it.
- Frozen, never respelled or regenerated: `crates/mcs-logic/testdata/logic-v1.json`,
  `crates/mcs-mission/tests/fixtures`, saved themes' and settings' keys.

## Running
```sh
cargo test -p mcs --lib -- tiling         # the app's tests with "tiling" in their path
cargo test -p mcs --test params           # one file of tests/
cargo test -p mcs-vehicle                 # one crate
cargo clippy --workspace --all-targets --no-deps -- -D warnings
```
Local builds are debug builds: `--release` only to measure drawing (`mcs-gpu`), it is slow to build.

## Running everything: CI does it
CI (`.github/workflows/check.yml`) runs on every PR: formatting, clippy (also that nothing outside tests
can panic) and `cargo test --workspace` on Windows and Linux, that the app compiles for the browser, the
notices, `scripts/check-agents.mjs`. A PR of only `site/` or agents' instructions skips the app's jobs.
- Don't run the tests before a commit or PR, or wait for CI, unless asked.
- Run a single test only when it helps the work, such as the one you are writing.
- What CI only verifies you make yourself: the notices after a dependency change (`mcs-packaging`).
