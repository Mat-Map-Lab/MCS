---
name: mcs-mission
description: "Use when changing the plan, the waypoint table, mission commands and their columns, fence or rally points, surveys, KML, the Mission Graph, .mission / .waypoints / .plan files, or the MAVLink mission protocol."
---

# Missions, fences, rally points

`crates/mcs-planner/src/plan.rs` (`Plan`, no UI): three lists (commands, fence, rally), each with its selection,
plus the elements (surveys, runways, ground stations, overlays) and one undo history over all of it. That crate also works out what follows from it, without egui
(texts and colors are made where shown); `src/mission/` draws it;
`src/mission_ui.rs` the panel, `src/menus.rs` the File and Edit menus, `src/mission/table.rs` its table, `src/map_edit.rs` editing on a map.

- **Waypoint table columns have FIXED meanings (user requirement)**, never relabeled per command.
  Every column ↔ P1-P4 mapping is in `crates/mcs-mission/src/mission_commands.rs` (tested: no slot or
  field mapped twice); read and write parameters only through it. Unmapped slots are kept and shown.
  A new command clears P1-P4.
- **Every change goes through `Plan`**: one undo step each; a drag is one step (`live` keys joined until
  `end_live`). DO_JUMP targets follow their rows, fence polygons stay whole, survey rows stay a block
  made from its settings, never edited one by one.
- **Work it out once:** legs, circles and the ground check are in `Analysis` (`analysis.rs` there),
  for the table, the maps and the graph alike; long work is off the UI thread.
- **Fallbacks** (`fallbacks.rs`): where 0 means "the firmware decides", what it will use is
  shown faint. Those parameters are read by name, never the full list. Cite the firmware.
- **Constraints** (`constraints.rs`): position, Alt, Dist, Bearing, Angle locks per row; leg
  columns are the leg *to* the row. Home never moves. Locks are MCS's own: in `.mission`, never sent.
- **Fence and rally** use the same protocol (`MissionKind`; no home item; fence always frame GLOBAL).
  A polygon is a run of vertices with P1 = corner count.
- **Elements** (`plan/elements.rs`, `src/mission/elements_ui.rs`): ground stations and overlays are never
  sent; hidden: only not drawn; locked: not changed on a map. Change by `edit_gcs` / `edit_overlays`, for undo.
- **Tools** (`plan/hand.rs`): one in hand on one map; it changes no tab. A press outside that map puts it
  down, except on what calls `keep_tool`.
- **Files:** `.mission` is opened, everything else imported (`plan/import.rs`, `src/mission_ui/windows.rs`),
  as one step. In the UI it is "mission", never "plan" (QGroundControl's `.plan` excepted).
- **A Flight Map changes nothing** until "Edit mission"; what each map shows: `src/mission/layers.rs`.
- **The vehicle's lists** are kept apart from the plan. A Read that finds the same list keeps the plan
  with its surveys and locks (`src/mission/holds.rs`). One transfer at a time: `Transfer` in
  `crates/ui/mcs-pages/src/transfer.rs`.

## Files (`mcs-mission`, no I/O; `src/mission/files.rs`)
- `.mission` (`missionfile.rs`, rules at its top): **every release's files must go on opening, before 1.0
  too (user requirement)**: add optional fields, never rename or redefine. Tests:
  `crates/mcs-mission/tests/fixtures/released/`: frozen.
- `.waypoints`: byte-identical to Mission Planner's; `.plan` from QGC's format docs; KML.
- `mcs-convert` turns one into another on the command line; `mcs-mcp` edits them for AI assistants: a new
  survey setting is offered there too (`crates/mcs-mcp/src/tools.rs`, tested).

## Protocol (`crates/mcs-vehicle/src/mission.rs`)
Always answer with `MISSION_ITEM_INT` (even to MISSION_REQUEST): the float item loses ~1 m.
ArduPilot treats item 0 as home (`Mission.home`); PX4 has no home item. Uploading right after boot
returns NO_SPACE.

## Tests
`cargo test -p mcs-mission`, `cargo test -p mcs --lib -- mission plan`, `tests/mission_transfer.rs`. By hand:
`examples/mission_vehicle.rs` keeps the lists (`drive-mcs`).
