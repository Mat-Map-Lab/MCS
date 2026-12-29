# What a search and rescue tool would take

Everything that making MCS useful to a rescue crew would touch: what is there, what is missing, what it changes and what
could go wrong. A plan to choose from, not a promise. How searches are planned, and why the patterns are as they are:
[search-patterns.md](search-patterns.md). "3-21" is a page of the U.S. Coast Guard's manual, COMDTINST 16130.2G.

## A rescue, step by step

| Step | In MCS now | Missing |
|---|---|---|
| Where is it? | **Measure drift**, **Wind and current**, **Last seen** | How uncertain the place is |
| Plan the search | Sector, expanding square, lines and crosshatch, which move with the drift; contour; **From sweep width** | Whether the battery lasts |
| Tell the others | Mission files, KML, GCS Relay | A search plan in the crews' own form |
| Launch and fly it | Write, Auto, Expected path, **Late start** | A warning when the start is late |
| Look | Video panel, video behind the HUD | Pointing and zooming the camera; what it has covered; recording |
| Found | **Fly To Here**; a gripper by a logic function | Marking the place at once, with the time |
| Not found | **Search again** | What was covered in fact, added up over all searches |
| Several aircraft | All on one map, commands to the selected one | Areas shared out, kept apart by altitude |

## What each would touch

Size: S is one or two modules, M several crates, L a new part of MCS.

| # | What | Touches | Size | What could go wrong |
|---|---|---|---|---|
| 1 | **Late start** (built, without the clock: the minutes are typed): compare the planned start with now, say how far off the search is, move and write it again | The start time in `.mission`; `mcs-planner`; Mission panel; a warning on the Flight Map; mission upload | M | Writing a mission while it is flown. It must ask first |
| 2 | **Mark a find:** one button or joystick button keeps the place, the time and a note; shown on every map, Fly To Here from it | A new element in `.mission`; `mcs-planner`; Actions, joystick and logic catalogs; both maps; KML export | M | Without a gimbal's angles the mark is where the aircraft is, not what the camera sees. It has to say so |
| 3 | **Sweep width and coverage** (built, no field): how far to each side the object can be seen gives the spacing, the coverage and the chance of detection | One field in `SurveySettings`; `mcs-planner`; survey settings; `mcs-mcp`; guide | S | False confidence, see "The numbers" |
| 4 | **Drift from wind and current** (built): pick what is searched for (person, raft, boat), type both | A table (H-26) and vector sum in `mcs-planner`; survey settings | S | The wind's part goes up to 30° to either side of downwind for a person (H-22): one arrow hides that |
| 5 | **Search plan as text:** start point, center, radius, first leg, speed, altitude, in the order of the manual's forms (C-21) | `mcs-planner` (magnetic variation is there), a Copy button, KML | S | Magnetic and true directions mixed up |
| 6 | **Does the battery last?** The search and the way home against what is left | Battery telemetry, `mcs-planner`, survey settings, a warning | M | Wind, cold and old batteries. An estimate must not read as a promise |
| 7 | **Drift for area patterns** (built; no warning, since they no longer creep along): Lines and Crosshatch flown relative to the drift, and a warning when they creep the way it drifts | `survey.rs`, the dial | M | Creeping along with the drift is "almost completely ineffective" (3-13) |
| 8 | **Camera:** point, zoom, look at a place; the picture's outline on the map | `mcs-vehicle` (gimbal and camera messages), joystick, Actions, Video panel, maps | L | Every maker's gimbal differs. Needs real hardware |
| 9 | **What was covered:** the flown track as wide as the sweep, over all searches | `mcs-vehicle` tracks, maps, `.mission` or a file of its own | M | Only true if the camera was looking down and somebody was watching |
| 10 | **Recording and snapshots** of the video, with place and time | `mcs-video`, `mcs-video-ui`, data folder | M | Pictures of people in distress: where they are kept, who sees them |
| 11 | **Several aircraft:** share an area out, start apart, keep altitudes apart | Plan (one mission today, for one vehicle), transfer, Flight Map, commands | L | Collision. The manual wants 500 ft between aircraft in adjacent areas (3-13) |
| 12 | **Finding people in the picture** by software | A new crate, a model and its license, a graphics card | L | Misses and false alarms, and crews who stop looking |

Each one also means translations, the guide, tests and, where it changes a file, old files that still open.

## What is in scope

**MCS draws waypoints** (decided 2026-12-28). A piece belongs in MCS if it makes or changes the path that is flown. The rest is
a plugin's or another program's job, and adds nothing to `.mission` files. All five below are built (2026-12-28), none tried by a
rescue crew:

1. **Late start (1):** moves the waypoints to where the object is by now. Without it a correct
   plan becomes a wrong one by waiting.
2. **Sweep width (3):** sets the spacing.
3. **Drift for area patterns (7):** Lines and Crosshatch that move with the drift.
4. **Wind and current (4):** sets the drift, and so the path.
5. **Contour search:** a new pattern round a mountain, from the top down, each circuit lower (Land SAR Addendum, 4-29 ff.).
   Size L; terrain data is coarser than cliffs and trees.

Out of scope as planning features: marking a find (2), the plan as text (5), coverage (9), recording (10), finding people by
software (12). Battery (6), camera (8) and several aircraft (11) are questions of their own, not of drawing a search.

## The numbers

- The manual's sweep widths are for people looking out of airplanes, helicopters and boats. For its own
  airborne infrared cameras it has none (H-53), and drones aren't in it. The national committee's drone addendum (2016)
  has none either. So MCS must not offer a number as if it were known:
  the crew types what it has measured with its camera, height and a test object.
- Coverage is sweep width × distance flown / area (H-92). The chance of detection in normal conditions is
  1 − e^(−coverage): 63 % at 1.0 (H-95). It holds only **if the object is in the area**. MCS has to say that beside it.
- For aircraft the manual wants a sector search's radius to be at least what is flown in one minute (3-21): 600 m at
  10 m/s. That is for crewed aircraft; a copter turns on the spot. New circles start at 250 m.

## On land

Left to a plugin (decided 2026-12-28). A lost hiker doesn't drift: what helps is how far such people are usually found from
where they were last known to be, and which areas were searched already. Neither makes a path to fly, so neither belongs
in MCS or in `.mission` files. A plugin can draw the rings and a draggable marker on MISSION and FLIGHT, have a panel
and keep its own data ([plugins.md](plugins.md)). It gets the mission's items, not its surveys, so areas searched would be its
own shapes. The flights themselves are ordinary surveys: **Survey line** along trails, then areas.

## What has to be decided first

- **How far does it go?** MCS plans and flies one search well, or it runs the whole rescue. Crews have software for the second.
- **Who tries it?** No rescue crew has used any of this. One afternoon with one, a dummy in the water and a watch
  would answer more than the next three features.
- **What does MCS promise?** It isn't certified for anything. The guide should say that it doesn't replace the search planner.
