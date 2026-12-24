# Contributing to MCS

Agents: start from the router in [AGENTS.md](AGENTS.md), which points to a short skill in
[`.agents/skills/`](.agents/skills/README.md) for each kind of work. This page is the full human
guide.

MCS (Mission Control System) is a ground control station for ArduPilot (Plane, QuadPlane / VTOL,
Copter, Rover / Boat, Sub) and PX4 vehicles over MAVLink. It aims to replace Mission Planner for
its users: faster, harder to crash, easier to customize, with a layout they already know. It is
a Windows desktop app: a Rust core, a Tauri 2 shell and a React / TypeScript UI.

Help is welcome, whether that's a one-line fix or owning a whole area. This page covers how to
build it, how the code is laid out, the rules that aren't negotiable, and how to send a change.
Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md); security problems are
reported privately ([SECURITY.md](SECURITY.md)).

## Get it running

Needs Rust (rustup, with the Visual Studio C++ build tools) and Node.js LTS. npm commands run
from the repository root, cargo commands from it too (the root Cargo.toml is the workspace).

```sh
npm install                            # first time (also installs the pre-commit hook)
npm run tauri dev                      # run MCS (UI hot reload; rebuilds Rust on change)
npm run tauri build                    # release installer in target/release/bundle/nsis/
npm run check                          # everything CI runs: contract, notices, bundle, tests
npm run dev:web / npm run build:web    # the web planner in a browser (port 1430) / dist-web/
npm run dev:demo / npm run build:demo  # the web demo, a pretend vehicle (port 1431) / dist-demo/
npx tsc --noEmit                       # type-check the UI
npx tsc --noEmit -p tsconfig.test.json # type-check the UI tests (only they get Node's types)
npm test                               # UI tests (Vitest)
npm run analyze                        # what is in the UI bundle (treemaps), and which file loads which (tree)
npm run analyze:exe                    # everything in mcs.exe: Rust code, UI, data (Windows; a release build)
npm run e2e                            # end-to-end tests on the web builds (build them first; e2e/README.md)
npm run e2e:fakes                      # the fake vehicle and NTRIP caster the app's @full tests drive
npm run format                         # format the files you changed (rustfmt, Prettier)
npm run i18n:extract                   # after changing UI text: update src/locales/*/**/*.po
npm run i18n:missing                   # the messages each language still needs translated
# cargo
cargo test --workspace                 # every crate (what CI runs)
cargo test -p mcs-vehicle              # vehicle unit + loopback tests
cargo test -p mcs-map                  # map tiles, overlays, terrain
cargo test -p mcs-logic                # logic functions
cargo test -p mcs --lib                # Tauri commands / events on the mock runtime
cargo test -p mcs-vehicle --test sitl_live -- --ignored --nocapture   # against real ArduPlane SITL
cargo run -p mcs-vehicle --example sim_vehicle   # a fake ArduPlane sending to UDP 127.0.0.1:14550
```

In Git Bash, add `$HOME/.cargo/bin` and `/c/Program Files/nodejs` to PATH if they aren't found.

Environment variables for development:

- `MCS_AUTOCONNECT=udp:14550` (also `udpout:host:port`, `tcp:host:port`, `serial:COM3:57600`):
  connect on startup.
- `MCS_SIM_TARGET=127.0.0.1:14560`, `MCS_SIM_ARMED=1`: the fake vehicle's destination; start it
  flying.
- `MCS_AUTOSITL=plane|quadplane|copter|heli|rover|boat`: start real SITL on launch.
- `MCS_START_SCREEN=data|plan|sim`: the screen MCS opens on.
- `MCS_LOG=error|warn|info|debug|trace`: how much goes to the system log (System Log panel,
  `%LOCALAPPDATA%\MCS\mcs.log`; default info).
- `MCS_LOGIC_FILE=<path>`: a logic functions file instead of `%LOCALAPPDATA%\MCS\logic.json`
  (use it with a throwaway WebView2 profile when driving MCS from a script, so your own functions
  are never touched).
- `MCS_PLAN_FILE=<path>`: the kept plan (mission, fence, rally, surveys, overlays) instead of
  `%LOCALAPPDATA%\MCS\plan.mission` (same reason).
- `MCS_PASSTHROUGH_FILE=<path>`: the settings a serial passthrough still has to put back, instead of
  `%LOCALAPPDATA%\MCS\passthrough.json` (same reason).
- `MCS_DATA_DIR=<folder>`: the default data folder (tile cache, terrain, overlays) instead of the
  installer's choice or `%ProgramData%`; `MCS_TLOG_DIR=<folder>`: telemetry logs instead of
  `Documents\MCS\logs` (same reason; the e2e launcher sets both, with `LOCALAPPDATA`).
- `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`: dev builds (`npm run tauri dev`) open the WebView2
  debug port 9333 (127.0.0.1 only) when this is unset, so a script or agent can attach to your
  running session (`.agents/skills/drive-mcs`); set it empty to start without the port. Release
  builds never open it.

Mission Planner often holds UDP 14550: use another port (e.g. 14560) when it is open. Windows
Firewall asks once for every new program that listens on a non-loopback port, so tests and the
fake vehicle use 127.0.0.1 only. SITL itself listens on 0.0.0.0:5760 and asks once per binary
(Cancel is fine; MCS connects locally).

## How the code is laid out

[docs/architecture.md](docs/architecture.md) has the full map. The short version:

- `crates/mcs-vehicle`: everything about vehicles, with no UI: the link (serial / UDP /
  TCP), the `Hub` (vehicle state and commands), missions, parameters, SITL.
- `crates/mcs-map`: map tiles and tile servers, overlays (weather radar loops), SRTM
  terrain. Nothing vehicle-side.
- `crates/mcs-logic`: logic functions, running beside the link.
- `crates/mcs-util`: small helpers that know nothing about vehicles, maps or the UI.
- `crates/mcs-net`: the one gate every request to an outside service goes through (the
  service table, the HTTP client); no other crate makes HTTP requests.
- Which crate a new module goes in: `docs/architecture.md` ("Which crate a module goes in").
- `src-tauri/src`: the Tauri app: commands the UI calls, the 30 Hz telemetry pump, the tile
  protocol.
- `src/`: the React UI: `core/` (stores, settings, units, the generated Rust types), `panels/`
  (one folder per dockable panel), `shell/` (screens, windows, menus), `mission/`, `vehicle/`, `system/`,
  `logic/`.

Data flows one way: link → `Hub` → a snapshot 30 times a second → UI. The UI never waits on
the link; commands go UI → Tauri command → `Hub` → link.

## Rules that aren't negotiable

1. **Independent of Mission Planner.** Mission Planner is a reference for file formats and
   vehicle behavior only. Re-implement from the MAVLink specification and the behavior you
   observe; never copy or port its code, and never copy code under a license that isn't
   compatible with `GPL-3.0-or-later`. Compatibility with its files and folders (`.waypoints`,
   the map cache, SRTM) is welcome.
2. **Licenses are exact.** Every dependency's license must be compatible with
   `GPL-3.0-or-later`. License texts are downloaded from their official source, never typed from
   memory. After adding or updating a dependency run `node scripts/third-party-notices.mjs`
   (`npm run check` fails until the notices are up to date).
3. **Map providers' terms are kept.** The open map sources are the default. Google and Bing
   tiles download only after the user turns that on, and never when a PC's policy locks it off.
   Every map shows its attribution. Map tiles and terrain are never bundled, and screenshots in
   issues, pull requests and docs show only open map sources.
4. **Never crash, never block.** Link callbacks run inside `catch_unwind` and release builds
   keep `panic = "unwind"`; every panel is wrapped in an error boundary; blocking work never runs
   on the UI thread. People fly with this.
5. **Rust is the source of truth for what crosses to the UI.** The UI's types, commands and
   events are generated from Rust into `src/core/generated/` and never edited by hand
   (`npm run check:contract`).
6. **The UI keeps its promises to operators.**
   - Everything internal is SI; values are converted only where they are shown or typed in.
     Parameters are never converted.
   - Waypoint table columns always mean the same thing; they are never relabeled per command.
   - Panels are tiled or popped out into real windows; there are no floating windows.
   - Buttons never change size when clicked; every risky button asks for confirmation the way
     the user chose (SETTINGS > Confirmations).
   - The Actions tab is arranged only on SETTINGS > Actions tab, never on the tab itself.
   - Anything that changes the layout respects the layout lock; colors come from the theme.
   - Every text the UI shows is translatable (Lingui `t` / `<Trans>`) and in the catalogs
     (`npm run i18n:extract`); the layout works right to left (Hebrew). Translate it if you know
     the language: until someone does, it is shown in English, and a release waits for it.
7. **The vehicle is never surprised.** MCS never reads the full parameter list on its own (only
   on Refresh, on connect when the user ticked it, and after enabling a feature), and full reads
   or writes ask first while the vehicle is armed. Logic functions ask before sending a command
   unless the user turned that off, and always ask for arm / disarm.
8. **Startup stays fast:** the window in about 0.5 s and the first frame in about 0.75 s
   (`npm run check:bundle`, `npm run check:startup`).

[AGENTS.md](AGENTS.md) and its skills have the long form of these rules. They are written for AI
agents, but they are the most complete description of how MCS is built.

## Tests

Tests sit next to the code: `*.test.ts(x)` for the UI (Vitest, jsdom and React Testing Library,
with the Rust side replaced by a mock in `src/test/harness.ts`), Rust unit tests in their
modules, and loopback integration tests in each crate's `tests/` folder with fake vehicles. Tests
bind 127.0.0.1 only and never touch a real vehicle. Tests against real ArduPilot SITL are marked
`#[ignore]`. The details: [`.agents/skills/mcs-tests/SKILL.md`](.agents/skills/mcs-tests/SKILL.md).

## Sending a change

- One topic per pull request, with a title a newcomer understands. Fill in the pull request
  template.
- **Screenshots for every change you can see in the UI:** a new or changed panel, dialog, menu,
  button, map or HUD element. Show the result (before and after when something changed), taken
  from MCS itself, with only open map sources on any map (no Google / Bing imagery). Leave out
  anything you don't want public: real locations, names, vehicle ids. Put them on the pull
  request itself (drag them into the description, or `gh pr create` / `gh pr edit --attach`
  with gh 2.103+), never in the repository or on a separate branch. Logs go in a gist that the
  pull request links.
- CI runs the checks of `npm run check` for every pull request, as parallel jobs (the Rust tests
  on Windows, Linux and macOS); you don't need to run it before pushing (handy locally when a check
  fails).
- Formatting: the pre-commit hook formats each file you commit, whole (rustfmt, Prettier, 160
  columns); files you don't touch stay as they are for now. CI checks the files a pull request
  changes. Details: `.agents/skills/mcs-format/SKILL.md`.
- New dependencies: say which and why in the pull request, and regenerate the notices.

### Signing off (optional)

Nothing extra is needed to contribute: no sign-off, no agreement to sign (see "License" below).
If you like, you can sign off your commits (`Signed-off-by` at the end of the message), which
certifies the Developer Certificate of Origin below:

```
Signed-off-by: Your Name <you@example.org>
```

`git commit -s` adds it for you.

```
Developer Certificate of Origin
Version 1.1

Copyright (C) 2004, 2006 The Linux Foundation and its contributors.

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.


Developer's Certificate of Origin 1.1

By making a contribution to this project, I certify that:

(a) The contribution was created in whole or in part by me and I
    have the right to submit it under the open source license
    indicated in the file; or

(b) The contribution is based upon previous work that, to the best
    of my knowledge, is covered under an appropriate open source
    license and I have the right under that license to submit that
    work with modifications, whether created in whole or in part
    by me, under the same open source license (unless I am
    permitted to submit under a different license), as indicated
    in the file; or

(c) The contribution was provided directly to me by some other
    person who certified (a), (b) or (c) and I have not modified
    it.

(d) I understand and agree that this project and the contribution
    are public and that a record of the contribution (including all
    personal information I submit with it, including my sign-off) is
    maintained indefinitely and may be redistributed consistent with
    this project or the open source license(s) involved.
```

(Text from https://developercertificate.org/.)

## Export control

MCS is published, publicly available open source. Do not contribute anything that is not already
public and that is subject to export control (for example ITAR technical data or EAR-controlled
technology that is not publicly available), or that you are not free to publish.

## License

MCS is licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`, see
[LICENSE](LICENSE)). By contributing you agree that your contribution is licensed under the same
terms, and that you have the right to license it under them; on GitHub that is also part of its
[Terms of Service](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service#6-contributions-under-repository-license)
(section D.6). Only contribute code you wrote or may share under this license: if your employer
may own what you write, check with them first.
