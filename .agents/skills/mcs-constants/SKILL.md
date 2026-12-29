---
name: mcs-constants
description: "Use when writing a number that comes from outside MCS (a standard, ArduPilot, MAVLink, a device's protocol), when adding math or a constant another file may already have, or when citing where a value or formula is from."
---

# Numbers, where they live, and their sources

Nothing automatic finds a bare or uncited number: it is up to you and review. Only MAVLink's command
and frame numbers have a test (`mcs_missions_numbers_are_mavlinks`, `crates/mcs-vehicle/src/demo/plane.rs`).

## Whose number is it?
- **Someone else's** (it has to match them, so it changes only when they do): a named constant in the
  module named for the source, used with its path: `ardupilot::plane::LOITER_RADIUS_DEFAULT_M`,
  `mav_cmd::DO_JUMP`, `wgs84::A`. The reader sees whose it is without opening the file.
- **MCS's own choice** (sample spacing, a tolerance, an editor's limit): a plain name beside its use,
  with a comment saying why that value. Never dressed up as a standard.
- **Neither:** 0, 1, 2, 60 s, 180°, 1000 and the like, where the expression says it, stay literals.

Units go in the name (`_M`, `_CM`, `_MS`, `_DEG`) unless the type or the source's own name says it.

## Where it goes
Search for the value and the name first (`177`, `6_378_137`): it may be there already.

| Number or math | Place |
|---|---|
| the Earth, distances, projections, WGS 84 | `crates/mcs-geo/src/` (arithmetic only) |
| MAVLink's commands and frames in a mission | `crates/mcs-mission/src/mav_cmd.rs`, `mav_frame.rs` |
| other MAVLink ids | the `mavlink` crate's own types, where the crate has it |
| how ArduPilot flies a mission | `crates/mcs-planner/src/ardupilot.rs` |
| the rest of ArduPilot | `crates/mcs-vehicle/src/ardupilot.rs` |
| one protocol or model used by one file (u-blox, NTRIP, WMM) | that file, or a private `mod` in it |

By firmware inside the module (`plane`, `copter`) when they differ. No crate dependency only for a
number unless `docs/architecture.md` allows it; a crate edge it lacks is a question for the user.

## Citing
- On the constant or its module: the document and section, or the source file and the name there
  (`AP_Mission.cpp`), and the version or date it was checked. Open the source and read the value;
  a citation from memory is worse than none. Can't find one? Say so in the comment and the PR.
- ArduPilot's names and units change between versions (Plane's `ALT_HOLD_RTL`, cm, became
  `RTL_ALTITUDE`, m): say which one the value is for.
- A parameter's default only stands in until the vehicle's own value is read.
- Values may be read from GPL source; code is never copied from it (`mcs-features`).

## Traps
- Two values for one thing: find out whether the difference is needed before keeping both or calling
  it deliberate. If both stay, the comment says which is for what (`M_PER_DEG`, `EQUATOR_M_PER_DEG`).
- Moving a number changes no result; if it does, that is a behavior change and the PR says how much.
- Replacing names by script also hits text: a warning once told pilots
  `mav_cmd::NAV_RETURN_TO_LAUNCH` instead of RTL (PR #417). Read every changed string and comment.
