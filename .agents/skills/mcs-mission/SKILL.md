---
name: mcs-mission
description: "Use when changing PLAN, the waypoint table, mission commands and their columns, fence or rally points, KML import or map overlays, .waypoints files, or the MAVLink mission protocol."
---

# Missions, fences, rally points

Three vehicle lists (mission, fence, rally) edited in PLAN and the DATA Mission tab (module `waypoints`, titled Mission: the table plus
Read / Write, files, undo, Clear, home, summary).

- **Waypoint table columns have FIXED meanings (user requirement).** Never relabel columns per
  command like Mission Planner does. Every column↔P1-P4 mapping lives in
  `mission_commands.rs` (with tests that no slot/field is mapped twice per vehicle family);
  the UI reads/writes params only via `mission/catalog.ts` (`getField`/`setField`), which
  touches exactly one slot. Unmapped slots are preserved, surfaced via the row's "+n" badge and
  the "Raw P1–P4" view. A parameter column shows only while some item in the list uses it, the
  leg columns only when there is a leg: nothing to choose. A lockable column's header has a padlock
  for the whole column; right-click a header for widths. Changing a row's command clears P1-P4. Add commands/columns there + tests.
- **Fallbacks** (`mission/fallbacks.ts`): a field whose 0 means "the firmware decides" shows,
  faint in the table (and drawn on the maps for radii), what the firmware will use: a parameter
  (Plane loiter radius → WP_LOITER_RAD, acceptance radius → WP_RADIUS; from the full list or,
  when it wasn't read, read by name on connect with `param_read`, never the full list), a
  firmware constant (takeoff pitch 4°) or a value from the mission (land abort altitude = the
  takeoff before it, else 30 m). Add one only where the firmware's code really does it. Plane
  loiters follow `update_loiter`: radius ≤ 1 m flies WP_LOITER_RAD, LOITER_TIME always does
  (`radiusIgnored`: a typed radius > 1 m is marked yellow, like a steep leg).
- **Selection** (per list, shared by the table and the PLAN map): `selected` is the row last
  clicked (new items go after it; Shift+click ranges start from it), `selection` all selected
  uids; read it with `selectedUids` (drops rows an undo removed). Table: Ctrl / Shift+click, drag
  a row's # to move the selection, Reverse / Swap, Shortest (3+ waypoints in a row: shortest
  path between their neighbors, `mission/route.ts`); map: Ctrl+click, Box / Lasso tools or
  Shift+drag (`panels/map/areaSelect.ts`). Every reorder goes through `applyStructural`, so
  DO_JUMP targets follow their item and fence polygons stay whole; each is one undo step.
- **Constraints (mission, `mission/constraints.ts`):** position (lat + lon together), Alt,
  Dist, Bearing, Angle lock per row (padlock left of the value; the leg columns are the leg *to*
  the row, drawn between it and the row before, like a nav log; a waypoint hovered or selected
  lights its two legs, a leg hovered or edited outlines its two waypoints, and `litLegsStore`
  lights the same legs on the map). On the PLAN map a leg shows the pointer and a click selects its two waypoints
  (Ctrl adds), as in the table; right-click a waypoint (position, altitude)
  or a leg (`MissionOverlay.legAt`; distance, bearing, angle) to toggle the same locks; a marker's
  badge shows only its own locks, a leg's show as the band on the leg. Typed values and map drags are
  solved with minimal perturbation; drags are a rope and stop where locks can't follow; markers
  stay draggable when locked (no map pan). Home is never moved by the solver. `locks` on
  `PlanItem` / `PlanHome` are UI-only: kept by undo / reorder, stripped by `toMission`.
- **Fence and rally points** are separate vehicle lists moved by the same protocol
  (`MissionKind`; no home item; fence points always uploaded with frame GLOBAL). Fence
  commands 5000-5004 and rally 5100 are in the catalog with `kind`; a polygon is a run of
  vertices whose P1 = corner count: the UI keeps a `poly` id per vertex and `normalizeFence`
  rewrites P1 and keeps each polygon contiguous on every edit. The Mission / Fence / Rally mode
  (`planModeStore`, setting `plan.mode`) is shared by PLAN and the DATA Mission tab. Files:
  Mission Planner writes all three in `.waypoints` format (with a home line); loading sorts the
  items into their lists by command. Verified against real ArduPlane (`sitl_live` fence test).
- **Map overlays** (`mission/overlays.ts`, setting `map.overlays`): KML shapes drawn by
  `panels/map/overlayLayer.ts` as plain GeoJSON lines under everything else on both maps. No
  markers or handlers, so they never take clicks; never sent to the vehicle. "Overlay" is a
  fourth plan mode (`PlanMode`) that is not a vehicle list: in it `editingKind()` is null and
  list actions/shortcuts are off. "Load KML" (`mission/kmlImport.ts`) asks inclusion /
  exclusion / overlay in a plain-DOM dialog (works in pop-out windows).
- **Mission protocol:** always reply with `MISSION_ITEM_INT` (even to the old MISSION_REQUEST) —
  float MISSION_ITEM loses ~1 m. ArduPilot treats item 0 as home (stored separately in
  `Mission.home`); PX4 has no home item. Uploading right after boot returns NO_SPACE.
