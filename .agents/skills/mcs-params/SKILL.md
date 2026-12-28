---
name: mcs-params
description: "Use when changing how parameters are read, written, compared or saved to files, parameter documentation, or a VEHICLE page that shows or writes parameters (tree, groups, servos, failsafes, battery, calibrations)."
---

# Parameters

`crates/ui/mcs-pages/src/params/` (`Params`, a handle any thread may use; how to call it: the top of its `mod.rs`) on
`crates/mcs-vehicle/src/params.rs` (the protocol). Pages: `crates/ui/mcs-setup/src/vehicle/` (settings of the aircraft),
`crates/ui/mcs-setup/src/setup/` (what acts on hardware).

## When they are read (user requirement)
- **MCS never reads the full list on its own.** Only: Refresh Params, on connect while "Pull params on
  connect" is ticked (`PULL_ON_CONNECT`; it is by default), and after writing an `*_ENABLE` parameter.
- **Armed:** every full read or write asks first, and the read on connect waits until the vehicle
  disarms. A page that needs a few without the list asks by name: `Params::ask_for`.
- Tested in `tests/params.rs` (`never_read_unasked`, `armed_waits_and_reading_can_be_stopped`).

## Reading and writing
- ArduPilot values are numeric floats, PX4 integers are bytewise in the float:
  `params::encode_value` / `decode_value` handle both. Never convert units.
- Reads try MAVFTP `@PARAM/param.pck?withdefaults=1` (gives the defaults), then the list protocol.
- **Written means the vehicle echoed the new value.** `*_ENABLE` ones go last.
- Setup pages write each change at once (`Params::write`: asks while armed or out of range; bound to the
  list it was made on); the tree and Param Groups hold edits until Write Params.
- `Params::reboot` refuses while Copter's ESC_CALIBRATION is set: every reboot button uses it, or checks the same.
- VEHICLE pages, Actions, maps and logic functions use only the autopilot's list; other
  components (list protocol, no docs) only the tree and groups.

## Documentation ("parameter dictionary")
Downloaded from ArduPilot (`crates/mcs-param-docs/src/param_meta.rs`), never bundled (GPL), matched to the
vehicle's firmware version: that release, else the nearest of its series, else the latest, else
Mission Planner's copy. The UI says which is shown and how well it fits (its `docs.rs`).
Offline copies: SETTINGS > Online services (`src/settings_ui/param_docs.rs`).

## VEHICLE pages
- ArduPilot only (`kit::px4_note`). A setting on two pages has one editor: `servo::ServoTable`, the
  battery failsafes, `crates/ui/mcs-setup/src/vehicle/warnings.rs` (values warned about wherever they are edited).
- Pages in `crates/ui/mcs-setup/src/setup/` command hardware: read the rules at the top of the file you change. Motors stop
  by themselves as soon as the page isn't drawn, the link changes or anything fails
  (`motor_drive.rs`); nothing restarts by itself. "Remove all propellers" stays on the page.
- Firmware behavior comes from ArduPilot's docs, cited (`mcs-features`).

## Tests
`cargo test -p mcs-pages -p mcs-setup` (`crates/ui/mcs-setup/src/setup/bench.rs`: real Hub, fake vehicle, clicks by
text), `tests/params.rs`. By hand: `param_vehicle`, `setup_vehicle` (`drive-mcs`). None of the setup
pages was used on real hardware yet: say so when it matters.
