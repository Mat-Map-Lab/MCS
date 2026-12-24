# End-to-end tests

Playwright tests that drive a production build of MCS the way a user does (RFC #245). Vitest
(`npm test`) checks the pieces; these check that a build as shipped works: it starts, shows real
text, opens every screen, and nothing throws.

```sh
npm run build:demo && npm run build:web   # the builds under test (needs the wasm32 target)
npm run e2e                               # every web project
npm run e2e -- --project=web-demo --grep @smoke
npx playwright show-trace test-results/<test>/trace.zip   # a failed test, step by step
```

The first run needs Playwright's Chromium: `npx playwright install chromium`.

## Targets

A project in `playwright.config.ts` names the build. A test doesn't know which one it runs on.

| Project       | Build                                                       | When                       |
| ------------- | ----------------------------------------------------------- | -------------------------- |
| `web-demo`    | `dist-demo` (`npm run build:demo`), served on 127.0.0.1     | every PR (`check.yml`)     |
| `web-planner` | `dist-web` (`npm run build:web`), served on 127.0.0.1       | every PR (`check.yml`)     |
| `app-dev`     | an MCS started with the drive-mcs launcher, attached on CDP | by hand, by name only      |
| `app-release` | a release mcs.exe or portable zip (`MCS_E2E_APP_EXE`)       | releases, nightly, by name |

`MCS_E2E_DEMO_DIR` / `MCS_E2E_PLANNER_DIR` point the web projects at another build (a release's
unpacked zip). `app-dev` attaches to port 9334 (`MCS_E2E_CDP_PORT`):

```sh
node .agents/skills/drive-mcs/launch.mjs "<scratch folder>"
npm run e2e -- --project=app-dev
```

It clears the window's localStorage before each test: use it only with the launcher's throwaway
profile, never the user's own MCS (port 9333).

`app-release` starts the release itself (`global-setup.ts`), unpacking a zip first, on port 9335:

```sh
MCS_E2E_APP_EXE=target/release/bundle/portable/MCS_0.9.2_x64-portable.zip npm run e2e -- --project=app-release
```

A release needs no change to be driven: WebView2 appends `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`
(the debug port) to its own arguments. Not from an elevated (administrator) terminal: there WebView2
150 and newer [ignores the `WEBVIEW2_*` variables](https://learn.microsoft.com/microsoft-edge/webview2/concepts/security),
so the port never opens and the profile isn't the scratch one. Run the tests from a normal terminal.
GitHub's Windows runners are always elevated: `e2e-packages.yml` sets the port with a machine-wide
policy there instead (never do that on your own PC: it opens the port on every MCS you start).

The launcher keeps a run away from the user's MCS: the
WebView2 profile, `LOCALAPPDATA` (system log, network settings, plugins), the logic and plan files
(`MCS_LOGIC_FILE`, `MCS_PLAN_FILE`, `MCS_PASSTHROUGH_FILE`), the data folder (`MCS_DATA_DIR`) and telemetry logs
(`MCS_TLOG_DIR`) all go to its scratch folder. One of those paths already set (not empty) in
the environment is kept: unset them unless the run is meant to use that data. The WebView2
profile is always the scratch one, since tests clear its localStorage. `MCS_E2E_VERSION` names the version a build was
stamped with when it isn't package.json's (a nightly).

## Driving MCS from a script

The same driver runs outside the test runner, for checking a change by hand and for PR
screenshots (`.agents/skills/drive-mcs/SKILL.md`):

```sh
node .agents/skills/drive-mcs/launch.mjs "<scratch folder>"    # e2e/driver/launch.ts
node e2e/drive.ts --reset e2e/scripts/example.mjs <out folder>   # a script on the page object
```

A script that proves useful can become a test with little change: same page object, same waits.

| File                 | What                                                                   |
| -------------------- | ---------------------------------------------------------------------- |
| `driver/launch.ts`   | start `tauri dev` isolated (profile, logic and plan files, debug port) |
| `driver/attach.ts`   | attach to a running MCS over CDP; pop-out windows opened later         |
| `driver/mcs.ts`      | the page object: screens, panels, menus, pop-outs, settings            |
| `driver/shot.ts`     | settled screenshots (animations off, two equal frames)                 |
| `driver/fixtures.ts` | the tests' fixtures: `mcs`, `problems`, `tiles`, `vehicle`, `ntrip`    |
| `driver/fakes.ts`    | the fake vehicle, tile server and NTRIP caster, on 127.0.0.1           |
| `drive.ts`           | runs a drive script; `--reset`, `--trace <zip>`                        |

## Tags

| Tag      | What                                                         | When                                   |
| -------- | ------------------------------------------------------------ | -------------------------------------- |
| `@smoke` | starts, every screen, languages, maps; no vehicle            | every PR (web), every release, nightly |
| `@full`  | the app with the fakes: link, telemetry, Arm, modes, RTK…    | nightly (`e2e-packages.yml`), by hand  |
| `@sitl`  | the bundled ArduPilot simulators from SIMULATE (a release's) | nightly, by hand                       |

The `@full` tests skip on the web builds. Their fakes are Rust examples:
`npm run e2e:fakes` builds them (`MCS_E2E_FAKES_DIR` finds them elsewhere):

- `vehicle`: `sim_vehicle` (mcs-vehicle) sending to UDP 14561. It writes every message it receives
  to a file (`MCS_SIM_RECORD`), so a test checks what MCS sent, not what the UI says it did; the
  file is attached to the test.
- `tiles`: a tile server on 127.0.0.1, added in SETTINGS > Online services and picked on FLIGHT's
  map (on the web builds: the fake tiles above); `requests()` counts the tiles fetched.
- `ntrip`: `fake_base` (mcs-rtk), an NTRIP caster on 127.0.0.1:2111.

`@sitl` needs the simulators beside the exe (`sitl\`, a release or `npx tauri build --no-bundle`).
SITL listens on all interfaces: on a PC Windows Firewall asks once per new copy.

## Writing a test

- Use the `mcs` fixture (`driver/fixtures.ts`) and the page object (`driver/mcs.ts`): what a user
  sees (screen buttons, roles, names), never MCS's source modules. When the UI changes, the page
  object changes and every test follows.
- Wait on conditions, never a sleep: Playwright's locators and `expect` retry until the condition
  holds. A feature a test has to wait for gets a readiness marker (below).
- The test fails if the page had an uncaught error, a console error (the CSP refusing something
  is one) or a panel showing its error boundary (`problems` fixture).
- In the web builds nothing leaves 127.0.0.1: map tiles get a fake tile, other outside requests
  are refused and noted on the test. The app's requests aren't intercepted: they follow MCS's
  network settings (a fresh profile is online; the portable zip starts offline). Its maps use the
  `tiles` fixture's server on 127.0.0.1; if MCS is offline, the fixture sets Mirrors only for the test.
- Few tests per feature: one path through, plus what has broken before.

## Readiness markers

MCS marks in its DOM when what a script waits for is ready (every build; plain attributes):

| Where                                   | Marker                                                                       |
| --------------------------------------- | ---------------------------------------------------------------------------- |
| a screen: `main .screen[data-screen=…]` | its `.workspace` has `data-ready` once laid out                              |
| code still loading (a panel, a page)    | `aria-busy="true"` on its placeholder                                        |
| a map: `.map-canvas`                    | `data-ready="true"` when drawn (MapLibre idle), `"error"` if a source failed |
| the top menu's screen buttons           | `data-screen`; the one shown has `aria-current="page"`                       |
| the link: `.conn`                       | `data-state`: `connected` (the port is open), `reconnecting`, `disconnected` |
| the vehicle: `.conn-vehicle`            | a value once a vehicle is picked (its first heartbeat)                       |
| readouts: `.hud-host`, `.quick-panel`   | `data-stale` while there is no vehicle or it has gone quiet                  |
