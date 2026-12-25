---
name: drive-mcs
description: Run MCS from a script and take pictures of it - open a screen, page or panel, click and type, beside a fake vehicle, on files of its own. Use to check a UI change in the real app or to make screenshots for a PR and attach them to it.
---

# Running MCS from a script

MCS drives itself from its command line: `--do` clicks and types inside the window (the PC's mouse
is never touched), `--screenshot` saves the window as a PNG and closes it. Work in Git Bash.

## 1. Build and run
```sh
cargo build && cargo build --example param_vehicle
D="<a scratch folder>"
node .agents/skills/drive-mcs/run.mjs "$D" --vehicle "param_vehicle 127.0.0.1:14760 copter" -- \
  --fake-tiles --connect udp:14760 --screen vehicle --screenshot "$D/vehicle.png"
```
`run.mjs` points every file MCS keeps (settings, layout, plan, logs, tiles …) into the folder, keeps it offline and silent, and stops the fake vehicle at the end.
**Never start MCS for a trial without it**: a plain `target/debug/mcs.exe` uses, and changes, the
user's own setup. A new file MCS keeps goes in `scripts/own-files.mjs`.
- The same folder again: as the last run left it. A new one: as for a new user.
- `--release` runs that build, `--online` allows downloads (real tiles: leave `--fake-tiles` out).
- `mcs --help` lists all options; `node scripts/dev.mjs` rebuilds on every change.

## 2. Options for pictures
- `--screen flight|mission|review|vehicle|simulate|settings`; `--page <id>`: a page of VEHICLE or
  SETTINGS (ids: `src/vehicle/mod.rs`, `src/settings_ui/mod.rs`); `--panel "Log Graph,Quick"`: opens
  panels by title (`src/registry.rs`).
- `--fake-tiles`: made-up map and ground. `--view lat,lon,zoom`, `--map satellite|street|topo`,
  `--3d bearing,tilt`.
- `--plan file`, `--log file` (`cargo run --example fake_log -- out.bin 6 50` makes one; `.tlog` and
  `.ulg` too), `--fake-mission 200`.
- `--do "click:X,Y right:X,Y double:X,Y drag:X,Y,X2,Y2 pan:X,Y,X2,Y2 grab:X,Y,X2,Y2 move:X,Y scroll:X,Y,DOWN type:two_words key:Enter wait:MS see:ARMED press:Start"`:
  steps a third of a second apart, in points (a pixel of the picture at 100 % scaling). Take a picture
  first and read the positions off it. `_` types a space; a `wait` counts only before another step.
  `see` waits (up to a minute) for exactly that text, `press` then clicks it.
  The picture comes 1.5 s after the last step, or 8 s after the start without `--do`.

- `--texts file.txt` with `--screenshot`: the texts on screen; `�` is a missing symbol.

## 3. Fake vehicles
Run by `--vehicle`; the top of each file has its arguments. Pick a free port, never 14550 (Mission
Planner's).
- `examples/param_vehicle.rs`: parameters, health, batteries, PID_TUNING.
- `examples/setup_vehicle.rs`: calibrations, motor test, RC input.
- `examples/mission_vehicle.rs`: keeps a mission, fence and rally points.
- `crates/mcs-vehicle/examples/sim_vehicle.rs`: a flying plane or copter with files, logs, DroneCAN
  nodes and ADS-B, but no parameters. Its target is the variable `MCS_SIM_TARGET=127.0.0.1:14760`;
  without it, it would send to 14550, so `run.mjs` refuses.

## 4. Look at the pictures
Read each before using it. All windows of MCS are in the one picture.

## 5. Put them on the pull request
Pictures never go in the repository or on a branch: upload them to the PR (gh 2.103 or newer).
```sh
gh pr create --body-file body.md --attach './before.png#<alt>' --attach './after.png#<alt>'
gh pr edit <N> --attach './after.png#<alt>'      # add to an existing PR
```
Write the body with the images where they belong (`![alt](./after.png)`): gh replaces each such
reference with the uploaded one. Before and after side by side in a table when something changed.
Logs and other text go in a gist that the PR links.

Anyone with the link can open them: nothing private (real places, names, vehicle ids), no Google /
Bing imagery. If the upload is refused (a fork's PR), say in the PR which files are waiting, and
leave them for a maintainer.
