---
name: mcs-mission
description: "Use when changing PLAN, the waypoint table, mission commands and their columns, fence or rally points, surveys, KML import, map overlays, .mission / .waypoints / .plan / KML export, or the MAVLink mission protocol."
---

# Missions, fences, rally points

Three vehicle lists (mission, fence, rally) edited in PLAN and the DATA Mission tab (module
`waypoints`: table, Read / Write, files, undo, Clear, home, summary).

- **Waypoint table columns have FIXED meanings (user requirement).** Never relabel columns per
  command like Mission Planner does. Every column↔P1-P4 mapping lives in `mission_commands.rs`
  (tests: no slot/field mapped twice); the UI reads/writes params only via
  `mission/catalog.ts` (`getField`/`setField`, one slot each). Unmapped slots are preserved
  (row "+n" badge, "Raw P1–P4" view). A parameter column shows only while an item uses it, leg
  columns only with a leg. Changing a row's command clears P1-P4.
- **Fallbacks** (`mission/fallbacks.ts`): a field whose 0 means "the firmware decides" shows,
  faint in the table and drawn on the maps for radii, what the firmware will use (a parameter
  read by name with `param_read`, never the full list; a firmware constant; a mission value). Add one only where the firmware does it (cite it). A value
  the firmware ignores (Plane LOITER_TIME radius): yellow.
- **Selection** (per list, shared by the table and the PLAN map): `selected` is the row last
  clicked (new items go after it; Shift ranges start there), `selection` all selected uids; read
  it with `selectedUids`. Every reorder (drag #, Reverse / Swap, Shortest `mission/route.ts`)
  goes through `applyStructural`, so DO_JUMP targets follow their item and fence polygons stay
  whole; each is one undo step. Map: all lists at once, `selectAcross`.
- **Constraints** (`mission/constraints.ts`): position, Alt, Dist, Bearing, Angle locks per row;
  leg columns are the leg *to* the row (nav log). Locks toggle in the table (padlocks; header:
  whole column) and on the PLAN map (right-click, `MissionOverlay.legAt`); `litLegsStore` lights
  the same legs on both. Minimal-change solve; home never moves. `locks` are editor state (in `.mission`,
  stripped by `toMission`). Terrain-end legs follow the ground, no Angle lock (`altOffsets`); slopes, ground
  check: `mission/terrainLegs.ts`; TERRAIN_ENABLE: `terrainOff.ts`.
- **Fence and rally points** are separate vehicle lists on the same protocol (`MissionKind`; no
  home item; fence always frame GLOBAL). Commands 5000-5004 / 5100 carry `kind`; a polygon is a
  run of vertices with P1 = corner count: `normalizeFence` keeps it right and contiguous on
  every edit (UI `poly` id per vertex). Mode: `planModeStore` (`plan.mode`). `.waypoints` files
  hold all three (with home); loading sorts items by command.
- **Map overlays** (`mission/overlays.ts`): KML shapes under everything, not clickable;
  "Load KML" (`kmlImport.ts`) asks inclusion / exclusion / overlay. **Ground stations**
  (`mission/gcs.ts`, `GcsPanel`): home + placed points, radio, for 3D Antenna LOS. Both are
  plan modes, not lists (`editsNoList`), never sent, no undo.
- **Surveys** (`survey*.ts`): rows tagged `survey`, one table row, no markers, made from
  `PlanState.surveys` (`normalizeSurveyRows`, `surveyJumps`); entries: `tangentEntry.ts`.
- **`.mission`** (`missionfile.rs`, versioned JSON): the plan. Files: `planFile.ts`;
  kept across restarts: `planAutosave.ts`. Never in settings.
- **Web planner:** model, catalog, `.waypoints`, KML are `mcs-mission` (no I/O), also run in
  the browser (Pages `/MCS/plan/`, `npm run dev:web`, `src/web/`, `crates/mcs-web`). PLAN
  changes show there: vehicle-only UI on `PLANNER`, PC-only on `WEB` (platform.ts).
- **Mission protocol:** always reply with `MISSION_ITEM_INT` (even to MISSION_REQUEST): float
  MISSION_ITEM loses ~1 m. ArduPilot treats item 0 as home (`Mission.home`); PX4 has no
  home item. Uploading right after boot returns NO_SPACE.
