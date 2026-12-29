# Search patterns: how crews plan them, and what MCS does with it

Why the sector and expanding square searches, and their dial on the map, are the way they are. Read it
before changing them. What a whole rescue would need beyond this: [search-and-rescue.md](search-and-rescue.md). Code: `src/map_edit/search_dial.rs` (the dial), `crates/mcs-planner/src/survey.rs`
(`first_leg`, `drift_with`, `fly_sector`, `fly_square`), `crates/mcs-planner/src/plan/sightings.rs` (measuring), `crates/mcs-planner/src/plan/last_seen.rs` (the center, a late start, a second search),
`crates/mcs-planner/src/search.rs` (wind and current, sweep width), `crates/mcs-planner/src/survey/contour.rs` (contour search),
`src/mission/search_ui.rs` (the settings).

## How a search is planned

From the U.S. Coast Guard's SAR manual addendum (COMDTINST 16130.2G, 2022; "3-24" is its page):

1. **The datum:** where the object should be when the searcher *arrives*, not where it was last seen (3-21).
2. **The drift**, from the current and the wind, or measured with a marker in the water (3-22, 3-23).
   Raymarine's plotters measure it the same way: drop a marker, wait, go back to it.
3. **The first leg goes down the drift**, in both patterns "normally" (3-24, 3-26). With no drift it goes
   true north (the Auxiliary's guide for boat coxswains).
4. **The spacing** is how wide a strip the object can be seen in, both sides together (the sweep width),
   for a coverage of 1.0;
   a sector search's radius is about twice that (3-21).
5. **It is flown relative to the object**, not the ground: over the ground the pattern looks stretched (3-22).
6. **Not found:** a second sector search, its first leg 30° to the right of the last course (3-26).

## What follows for MCS

| Decision | Why |
|---|---|
| The drift is the arrow, the main control on the map | Everything else follows from it (2, 3) |
| The first leg follows the drift in new searches (`angleFollowsDrift`) | It is one decision, not two (3) |
| It can still be turned away | Sun, swell and other aircraft matter too (3-13), and the Coast Guard's planning software sometimes picks other directions |
| Searches in older files keep their angle | The path of a saved mission never changes by itself |
| The arrow's length goes by the cube root of drift / search speed | The manual's examples of wind drift are 0.23 and 0.62 knots (0.12 and 0.32 m/s): at 10 m/s a true scale would make them 1 to 4 points long |
| The dial is large, and a value holds until the pointer is well on its way to the next step | The first version was too sensitive: a ring of 90 points, a square root, and every pull also turned it |
| The drift can't be dragged past 90 % of the search speed | It has to be slower, and close to it a search takes forever |
| The search speed isn't on the map | The aircraft and its camera decide it, not the place |
| The dial keeps its size on the screen | The center can drift for kilometers, off the map |
| **Measure drift** takes two places, clicked or typed, and the minutes between | It is how crews get the number (2); a sighting comes from the map or over the radio. The time is typed, not taken from the clicks: they may be entered long after |
| It changes nothing until **Set drift** | A half-entered measurement must not move the pattern |
| **Last seen** moves the center to where the object will be when the search starts | That place is the datum (1). It goes on from the second sighting of **Measure drift**, the last place known |
| The minutes to the start are typed | They hold the time already lost, the launch and the flight there; MCS knows none of them |
| **Search again** is turned by half the angle between two passes | For the standard 3 passes that is the manual's 30° (6). With more passes 30° would fly nearly the same legs again (5 passes are 36° apart). The manual turns from the last course, which is always the first leg's (tested) |
| It starts where the drift has taken the center when the first search ends | The two are flown without a break, the last waypoint of one being the first of the other |
| It is a survey of its own, a copy | Crews change the second plan by what the first one showed. Changed later, the first one doesn't move it |
| Only for a sector search over an area | The manual has no second expanding square, and along a line the search already goes on to its end |
| Along a line, the arrow sets only the drift's speed, and the first leg goes the way the line starts | The line (a river, say) gives the direction |

**Into the wind?** Kasyk and Pleskacz (TransNav 9-2, 2015) write that the first leg is usually directly into
the wind. The addendum, the coxswains' guide and OpenCPN's SAR manual all say down the drift, so MCS does that.

## A search is worked out for one start time

The waypoints are fixed when they are written to the vehicle. If it starts later than planned, the object has moved on by the
drift times the delay: at 0.5 m/s and 10 minutes, 300 m, as much as a small search's radius. The manual moves a late
searcher's area down the drift (H-127), and after a long delay works out a new datum (I-27).

**Late start** does that: it moves the whole search by drift × minutes late. The minutes are typed, not measured against a planned
time: that would need a start time in the file and a clock that everybody means the same by. MCS doesn't write the mission by
itself, since the vehicle may be flying it. The button's hint and the guide say to write it again.

## The spacing

- Coverage = sweep width / spacing (H-92). The chance of finding it is 1 − e^(−coverage): 63 % at 1.0 (H-95).
- That holds only if the object is in the area, so MCS says it in the same sentence, never the number alone.
- MCS offers no sweep width: the manual's are for people looking out of crewed aircraft and boats, and there are none for drones.
- Zigzag, crosshatch, sector and loops don't have the button: their strips aren't one spacing apart, so the formula doesn't fit.
- What is typed isn't in the file: only the spacing makes the path.

## Wind and current

- Drift = current + what the wind adds (leeway), as vectors. Leeway = a share of the wind's speed + a fixed part in **knots**
  (H-22, table H-7 at H-26 and H-27). The PDF's text layer has that table's rows out of order: **read it off the page's picture**.
- The test is the manual's own example: a person in 15 knots of wind drifts at 0.23 knots.
- The wind pushes to one side of downwind, nobody knows which: up to 30° for a person. MCS sets the middle and says the angle.
  The manual works out two datums, one for each side, and goes on from halfway between them if they are close (H-64, H-65).
  MCS's one drift is that middle; a crew can fly a second search to one side of it.
- In light wind the table's formula goes below 0 for some boats. MCS takes 0: nothing drifts against the wind.
- The table has more rows (other rafts, fishing boats by country). MCS has those a small crew may look for.
- Rivers: the current dominates and the method isn't meant for them (H-63). So **Only the current** is a choice, and a search
  along a line has only **Measure drift**.
- It must be the wind 10 m above the water, which the numbers are based on (H.4.2.11).

## Lines that drift

- Lines that creep the way the object drifts are "almost completely ineffective" (3-13). The manual makes up for the
  drift by slanting the area into a parallelogram, or by legs that cross it (H-125, H-126). Moving every waypoint to where its
  place in the pattern will be by then, as the searches do, gives both by itself.
- The manual doesn't bother below (drift × length) / (search speed × spacing) = 0.1. MCS always does it: it costs nothing.
- The lines go along the drift unless turned away, as the manual has it by hand (3-13).
- **It has its own switch** (`linesDrift`). Surveys from before it may hold a drift from when they were a sector search; their lines must
  stay where they are. And mapping crews don't see four rows they don't need.
- A plane's turns are waypoints then, not loiters: a loiter takes time that the drift would have to know.
- Lines along a line (a road, a river bank) don't drift.

## Contour search

From the Land SAR Addendum, table 4-4-6: start at the top, work downhill, each circuit typically 500 ft lower, one aircraft
only.

| Decision | Why |
|---|---|
| The step is the crew's (`spacing`) | 500 ft is for crewed aircraft. No new field: it is the distance between passes, upward |
| Each circuit is level, in altitudes above mean sea level | That is what a contour is, and PX4 and ArduPilot without terrain data can fly it. The survey's altitude is always above the ground: above home, a circuit could be inside the mountain |
| The first circuit is half a step below the top | At the top itself there is nothing to go round |
| The path is kept in the file (`contour`) | It comes from the terrain, so without the terrain the file couldn't be opened the same. It says what it was worked out for, and is worked out again when that changes; until then the old one stays |
| No upwind side first | The addendum flies the upwind side down, then the downwind side. MCS doesn't know the wind. Two surveys do it: draw each side |
| Between two waypoints the ground may come at most 20 % of the altitude nearer | Fewer waypoints cut corners, and on a ridge the cut goes through the hill |
| From one piece to the next it climbs over what is between | Two peaks at the same height have a straight line through whatever stands between them |
| Level by level, the nearest piece next | Simple. With two peaks in one area it crosses between them at every level: draw an area for each |

The way to its first waypoint and from its last isn't the survey's, and can lead through the mountain. The ground check marks it.

## What we don't know

- The IAMSAR manual itself was not read, only what others say it says.
- The addendum is for boats and crewed aircraft. It has nothing on drones; the choices above carry its
  practice over to them. Nobody from a search and rescue crew has tried the dial.

## Sources

- Land SAR Addendum 1.0 to it (the contour search): cited by its table
- COMDTINST 16130.2G: <https://media.defense.gov/2022/Nov/02/2003107036/-1/-1/0/CI_16130_2G.PDF>
- Coast Guard Auxiliary, SAR guide for boat coxswains: <https://wow.uscgaux.info/Uploads_wowII/070-11/SARGuide.pdf>
- OpenCPN, SAR: <https://opencpn-manuals.github.io/main/sar/index.html>
- Raymarine, expanding square: <https://docs.raymarine.com/81406/en-US/latest/CreatingAExpandingSquareSearchPatte-86E1B57B.html>
- Kasyk, Pleskacz, DOI 10.12716/1001.09.02.15
