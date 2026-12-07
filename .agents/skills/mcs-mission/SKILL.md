---
name: mcs-mission
description: "Use when changing PLAN, the waypoint table, mission commands and their columns, fence or rally points, KML import or map overlays, .waypoints files, or the MAVLink mission protocol."
---

# Missions, fences, rally points

Three vehicle lists (mission, fence, rally) edited in PLAN and the DATA Mission tab (module
`waypoints`: the table plus Read / Write, files, undo, Clear, home, summary).

- **Waypoint table columns have FIXED meanings (user requirement).** Never relabel columns per
  command like Mission Planner does. Every column↔P1-P4 mapping lives in `mission_commands.rs`
  (tests: no slot/field mapped twice per vehicle family); the UI reads/writes params only via
  `mission/catalog.ts` (`getField`/`setField`, one slot each). Unmapped slots are preserved
  (row "+n" badge, "Raw P1–P4" view). A parameter column shows only while an item uses it, leg
  columns only when there is a leg. Changing a row's command clears P1-P4. Add commands/columns
  there + tests.
- **Fallbacks** (`mission/fallbacks.ts`): a field whose 0 means "the firmware decides" shows,
  faint in the table and drawn on the maps for radii, what the firmware will use (a parameter
  read by name on connect with `param_read`, never the full list; a firmware constant; or a
  value from the mission). Add one only where the firmware's code does it (cite it there). A
  value the firmware ignores (Plane LOITER_TIME radius) is marked yellow, like a steep leg.
- **Selection** (per list, shared by the table and the PLAN map): `selected` is the row last
  clicked (new items go after it; Shift ranges start there), `selection` all selected uids; read
  it with `selectedUids`. Every reorder (drag #, Reverse / Swap, Shortest `mission/route.ts`)
  goes through `applyStructural`, so DO_JUMP targets follow their item and fence polygons stay
  whole; each is one undo step. Map: Ctrl+click, Box / Lasso / Shift+drag (`panels/map/areaSelect.ts`).
- **Constraints** (`mission/constraints.ts`): position, Alt, Dist, Bearing, Angle locks per row;
  leg columns are the leg *to* the row, like a nav log. The same locks toggle in the table
  (padlocks; a column header's for the whole column) and on the PLAN map (right-click a waypoint
  or a leg, `MissionOverlay.legAt`); `litLegsStore` lights the same legs on both. Edits are
  solved with minimal perturbation; drags are a rope that stops where locks can't follow
  (markers stay draggable, no map pan); home never moves. `locks` are UI-only: kept by undo /
  reorder, stripped by `toMission`. A leg with a Terrain end (Terrain to Terrain too) follows the
  ground, so it takes no Angle: never set or locked (`altOffsets`; `planStore` drops such a lock
  with a note); its Angle shows the flown slope over SRTM ground (`mission/terrainLegs.ts`, the
  ArduPlane / AC_WPNav rule) and the steep check uses its steepest 200 m. A plane without terrain
  data, or with TERRAIN_ENABLE 0 (read by name with the fallback parameters), flies Terrain
  altitudes above home in a straight line: with TERRAIN_ENABLE 0 that is the Angle shown, and
  either way a leg that would then pass within 30 m of the ground is marked.
- **Fence and rally points** are separate vehicle lists on the same protocol (`MissionKind`; no
  home item; fence always frame GLOBAL). Commands 5000-5004 / 5100 carry `kind`; a polygon is a
  run of vertices with P1 = corner count: `normalizeFence` keeps it right and contiguous on
  every edit (UI `poly` id per vertex). Mode: `planModeStore` (`plan.mode`). `.waypoints` files
  hold all three (with a home line); loading sorts items by command. Verified against real
  ArduPlane (`sitl_live` fence test).
- **Map overlays** (`mission/overlays.ts`, `map.overlays`): KML shapes as plain GeoJSON lines
  under everything on both maps, never clickable, never sent to the vehicle. "Overlay" is a
  fourth plan mode, not a vehicle list (`editingKind()` null, list actions off). "Load KML"
  (`mission/kmlImport.ts`) asks inclusion / exclusion / overlay in a plain-DOM dialog.
- **Mission protocol:** always reply with `MISSION_ITEM_INT` (even to the old MISSION_REQUEST) —
  float MISSION_ITEM loses ~1 m. ArduPilot treats item 0 as home (`Mission.home`); PX4 has no
  home item. Uploading right after boot returns NO_SPACE.
