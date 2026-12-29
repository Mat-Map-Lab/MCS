# Contributing to MCS

Agents: start from the router in [AGENTS.md](AGENTS.md), which points to a short skill in
[`.agents/skills/`](.agents/skills/README.md) for each kind of work. This page is the full human
guide.

MCS (Mission Control System) is a ground control station for ArduPilot (Plane, QuadPlane / VTOL,
Copter, Rover / Boat, Sub) and PX4 vehicles over MAVLink. It aims to replace Mission Planner for
its users: faster, harder to crash, easier to customize, with a layout they already know. It is
a Windows desktop app in Rust, with egui and wgpu.

Help is welcome, whether that's a one-line fix or owning a whole area. This page covers how to
build it, how the code is laid out, the rules that aren't negotiable, and how to send a change.
Security problems are reported privately ([SECURITY.md](SECURITY.md)).

## Get it running

Needs Rust (rustup, with the Visual Studio C++ build tools; on Linux the packages in
`.github/actions/linux-deps/action.yml`); rustup fetches the version in
`rust-toolchain.toml`, the one CI uses. The scripts need Node.js LTS, but no
packages. Commands run from the repository root.

```sh
git config core.hooksPath .githooks    # once: format the Rust files you commit
cargo run                              # run MCS (debug; --release for full speed)
node scripts/dev.mjs                   # the same, rebuilt and reopened on every change, until you close MCS
node scripts/dev.mjs --web             # and with the page it serves to browsers (SETTINGS > GCS Relay)
.\dev --web                            # the same, shorter (Windows)
cargo clippy --workspace --all-targets --no-deps -- -D warnings
cargo run -p mcs-size                  # what makes the program and its browser version large (builds both: minutes)
cargo test --workspace                 # every crate (what CI runs)
cargo test -p mcs-vehicle              # vehicle unit + loopback tests
cargo test -p mcs-map                  # map tiles, overlays, terrain
cargo test -p mcs-logic                # logic functions
cargo test -p mcs-setup                # one part of the window: the VEHICLE pages
cargo test -p mcs                      # the app
cargo test -p mcs-sitl --test sitl_live -- --ignored --nocapture   # against real ArduPlane SITL
cargo run -p mcs-dronecan --example sim_vehicle   # a fake ArduPlane sending to UDP 127.0.0.1:14550
```

In Git Bash, add `$HOME/.cargo/bin` and `/c/Program Files/nodejs` to PATH if they aren't found.

Environment variables for development:

- `MCS_SIM_TARGET=127.0.0.1:14560`, `MCS_SIM_ARMED=1`: the fake vehicle's destination; start it
  flying.
- `MCS_AUTOSITL=plane|quadplane|copter|heli|rover|boat`: start real SITL on launch
  (`saved`: with the options last used on SIMULATE).
- `MCS_LOG=error|warn|info|debug|trace`: how much goes to the system log (System Log panel; default
  info).
- `MCS_QUIET=1`: no sounds and no speech.
- For trying things without touching your own files, each another place for: `MCS_NATIVE_SETTINGS`
  (settings), `MCS_NATIVE_LAYOUT` (where the panels are; the settings and the plan are then beside it),
  `MCS_PLAN_FILE` (the plan kept between runs), `MCS_LOGIC_FILE` (logic functions),
  `MCS_SERVICES_DIR` (NTRIP password), `MCS_NETWORK_FILE` (online services), `MCS_NATIVE_LOG` (the
  system log), `MCS_PARAM_DOCS_DIR` (parameter docs), `MCS_MCP_FILE` (how AI assistants reach MCS),
  `MCS_PLUGIN_HOME` (plugins), `MCS_DATA_DIR` (map tiles, terrain) and `MCS_TLOG_DIR`
  (telemetry logs). Unset, they are in `%LOCALAPPDATA%\MCS`, except the last two: the data folder
  chosen in the installer, and `Documents\MCS\logs`.

To try a part of MCS without hardware, run one of these beside it. The fake vehicles send to a UDP port
of this PC: connect MCS with UDP on the port you name, or start it with `--connect udp:14760`. The
comment at the top of each file lists its other options.

| Command | What it stands in for |
|---|---|
| `cargo run --example param_vehicle -- 127.0.0.1:14760 copter` | A vehicle with parameters, for the VEHICLE pages; also health, batteries and servo outputs |
| `cargo run --example setup_vehicle -- 127.0.0.1:14780 copter` | A vehicle that calibrates its accelerometers and compasses, tests motors and sends RC input |
| `cargo run --example mission_vehicle -- 127.0.0.1:14770` | A plane that stores a mission, fence and rally points; name a `.mission` file after the port to start with its lists |
| `cargo run --example fake_log -- out.bin 6 50` | A flight log for REVIEW, here 6 minutes at 50 Hz; also `out.tlog` and `out.ulg` |
| `cargo run -p mcs-rtk --example fake_base` | An RTK base on 127.0.0.1:2101, over TCP or NTRIP |
| `cargo run -p mcs-joystick --example pads` | Nothing: prints what MCS sees of your game controllers |
| `cargo run -p mcs-vehicle --example vehicle_lists` | Nothing: prints the mission, fence and rally points a vehicle really holds, over a second connection (127.0.0.1:5762, SITL's second port) |

`cargo run -- --help` lists the options: what to connect to, which screen to open, a screenshot.

Mission Planner often holds UDP 14550: use another port (e.g. 14560) when it is open. Windows
Firewall asks once for every new program that listens on a non-loopback port, so tests and the
fake vehicle use 127.0.0.1 only. SITL itself listens on 0.0.0.0:5760 and asks once per binary
(Cancel is fine; MCS connects locally).

## How the code is laid out

[docs/architecture.md](docs/architecture.md) has the full map. The short version:

- `crates/mcs-vehicle`: everything about vehicles, with no UI: the link (serial / UDP /
  TCP), the `Hub` (vehicle state and commands), missions, parameters. Beside it: `mcs-sitl` (the
  simulator), `mcs-dronecan`, `mcs-param-docs` (ArduPilot's parameter descriptions).
- `crates/mcs-map`: map tiles and tile servers, overlays (weather radar loops), SRTM
  terrain. Nothing vehicle-side.
- `crates/mcs-logic`: logic functions, running beside the link.
- `crates/mcs-relay`: the GCS relay: other ground stations sharing the link.
- `crates/mcs-util`: small helpers that know nothing about vehicles, maps or the UI.
- `crates/mcs-net`: the one gate every request to an outside service goes through (the
  service table, the HTTP client); no other crate makes HTTP requests.
- Which crate a new module goes in: `docs/architecture.md` ("Which crate a module goes in").
- Numbers from ArduPilot, MAVLink or a standard: named for their source and cited, in one place
  (`.agents/skills/mcs-constants/SKILL.md`).
- `src/`: the app: window, screens, panels, map ([docs/frontend.md](docs/frontend.md)).

Data flows one way: link → `Hub` → a snapshot → UI. The UI never waits on the link; commands go
UI → `Hub` → link.

## Rules that aren't negotiable

1. **Independent of Mission Planner.** Mission Planner is a reference for file formats and
   vehicle behavior only. Re-implement from the MAVLink specification and the behavior you
   observe; never copy or port its code, and never copy code under a license that isn't
   compatible with `GPL-3.0-or-later`. Compatibility with its files and folders (`.waypoints`,
   the map cache, SRTM) is welcome.
2. **Licenses are exact.** Every dependency's license must be compatible with
   `GPL-3.0-or-later`. License texts are downloaded from their official source, never typed from
   memory. After adding or updating a dependency run `node scripts/third-party-notices.mjs`
   (CI fails until the notices are up to date).
3. **Map providers' terms are kept.** The open map sources are the default. Google and Bing
   tiles download only after the user turns that on, and never when a PC's policy locks it off.
   Every map shows its attribution. Map tiles and terrain are never bundled, and screenshots in
   issues, pull requests and docs show only open map sources.
4. **Never crash, never block.** Link callbacks run inside `catch_unwind` and release builds
   keep `panic = "unwind"`; a panic in a panel stays in that panel; blocking work never runs
   on the UI thread. People fly with this.
   Catching a panic is the last resort: whoever is flying still loses that panel, or the message
   being handled, just when something unusual happened. It has happened: an edit left the Mission
   table fewer rows than it had counted, and the panel was gone. So code outside tests has
   nothing that can panic (clippy checks the first two in CI):
   - no `unwrap`, `expect`, `panic!`, `unreachable!` or `todo!`: pass the error on, or go on without;
   - a list is read with `.get()`, and a row is remembered by its uid, never by its place, which an
     edit can change;
   - a lock is taken with `mcs_util::sync::lock` or `.unwrap_or_else(PoisonError::into_inner)`: with
     `unwrap`, one panic makes every later use of it panic too.
5. **The UI keeps its promises to operators.**
   - Everything internal is SI; values are converted only where they are shown or typed in.
     Parameters are never converted.
   - Waypoint table columns always mean the same thing; they are never relabeled per command.
   - Panels are tiled or popped out into real windows; there are no floating windows.
   - Buttons never change size when clicked; every risky button asks for confirmation the way
     the user chose (SETTINGS > Confirmations).
   - The Actions tab is arranged only on SETTINGS > Actions tab, never on the tab itself.
   - Anything that changes the layout respects the layout lock; colors come from the theme.
   - Texts are plain American English in `tr!("…")`. You needn't translate them: a text
     without a translation shows in English until somebody does (`node scripts/i18n.mjs`). AI agents
     translate what they add.
6. **The vehicle is never surprised.** MCS never reads the full parameter list on its own (only
   on Refresh, on connect when the user ticked it, and after enabling a feature), and full reads
   or writes ask first while the vehicle is armed. Logic functions ask before sending a command
   unless the user turned that off, and always ask for arm / disarm.
7. **Startup stays fast:** the window in about 0.5 s and the first frame in about 0.75 s.

[AGENTS.md](AGENTS.md) and its skills have the long form of these rules. They are written for AI
agents, but they are the most complete description of how MCS is built.

## Tests

Unit tests are in their modules, and loopback integration tests in each `tests/` folder, with fake
vehicles. None needs a screen or a GPU. Tests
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
- CI runs every check for every pull request, as parallel jobs (tests and Clippy on Windows and
  Linux); you don't need to run them before pushing. A change to the packaging also builds and
  installs the packages.
- Formatting: the pre-commit hook formats each Rust file you commit, whole (rustfmt, 160 columns);
  library files you don't touch stay as they are for now. Details:
  `.agents/skills/mcs-format/SKILL.md`.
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
