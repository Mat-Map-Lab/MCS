---
description: Cover an area, a circle or a strip with a pattern of waypoints, for mapping, inspection or search.
---

# Surveys

A survey fills an area with waypoints for you: draw the area, pick a pattern, and MCS works out the path.
Use it for mapping, inspection and searches.

![A survey rectangle over the lake filled with parallel lines, with the survey's settings open in the Survey tab](./images/surveys/overview.webp)

## Make a survey

1. Open **MISSION** and pick a survey tool from the left of the map.

   | Tool               | Draw it like this                                                     | It covers                                        |
   | ------------------ | --------------------------------------------------------------------- | ------------------------------------------------ |
   | **Survey polygon** | Click three or more corners, then press Enter                         | The area inside                                  |
   | **Survey circle**  | Click the center. The radius starts at 250 m                          | The circle                                       |
   | **Survey line**    | Click two or more points, then press Enter. The width starts at 100 m | A strip along the line: a road, a river, a fence |

2. The **Survey** tab opens with its settings. Choose a **Pattern** and set the **Spacing**.
3. Set the **Altitude**, and what it's measured from.
4. For photos, set **Camera every** to the distance between them.
5. Check the results under the settings.
6. Open **Command** and press **⇧ Write**. The survey is part of the mission.

You can also survey a shape you already have. **New from a shape…** on the **Survey** tab copies a fence
polygon, or a polygon or line from a [KML overlay](/guide/fence-rally#import-a-kml-file).

::: warning
A survey is only the pattern. Add the takeoff before it and the landing after it, and check the flight to
the first line and home from the last. See [Missions](/guide/missions).
:::

## Patterns

![Eight surveys side by side. Top row: lines, crosshatch, zigzag, concentric. Bottom row: spiral, sector, expanding square, and loops along a line](./images/surveys/patterns.webp)

In the picture, top row: Lines, Crosshatch, Zigzag, Concentric. Bottom row: Spiral, Sector, Expanding
square, Loops.

| Pattern              | What it flies                                                                                                           | Good for                                                          |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| **Lines**            | Parallel lines, back and forth                                                                                          | Mapping                                                           |
| **Crosshatch**       | The lines, then a second set across them                                                                                | Mapping with height detail                                        |
| **Zigzag**           | Slanted legs from side to side, one waypoint per turn                                                                   | A quick look over an area                                         |
| **Concentric**       | Rings, each inside the last                                                                                             | Areas with an odd outline                                         |
| **Spiral**           | One continuous path winding in or out                                                                                   | Covering an area without sharp turns back                         |
| **Sector**           | Passes through the center at even angles                                                                                | Searching around a known point                                    |
| **Expanding square** | From the center outward in growing legs, until a leg would leave the area                                               | Searching outward from a last known position                      |
| **Loops**            | Circles one after another along the line. Only for a survey line                                                        | Looking at each part of a strip from all sides                    |
| **Racetrack**        | A half-turn loiter at each end of the line, joined by legs along it, lapped. Only for a survey line                     | Holding a plane over a stretch, or orbiting a site in a long oval |
| **Figure 8**         | A loiter at each end of the line, turning opposite ways, the legs crossing between them, lapped. Only for a survey line | Holding a plane over a point between two ends, turning both ways  |

Survey lines can use **Lines**, **Zigzag**, **Sector**, **Expanding square**, **Loops**, **Racetrack** and **Figure 8**. Circles start
as **Sector**, and polygons as **Lines**.

## Settings

![The settings of a survey: pattern, spacing, skip lines, angle, overshoot, edge margin, start, altitude and camera distance, with the results below](./images/surveys/settings.webp)

You see only the settings that the pattern uses.

| Setting              | What it does                                                                                                                                                         |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Spacing**          | The distance between lines, rings or loops                                                                                                                           |
| **Skip lines**       | Flies every second or third line first and comes back for the others, so turns are wider. Useful for planes                                                          |
| **Passes**           | Sector only: how many times it crosses the center. 3 is the standard sector search                                                                                   |
| **Angle**            | The direction of the lines, or of the first leg, in degrees true. **Along longest edge** usually gives the fewest turns                                              |
| **Search speed**     | Sector and expanding square: the speed to fly, set at the first waypoint and **kept after the search**. 0 leaves the speed alone                                     |
| **Drift**            | Moves the pattern along with something that drifts, such as a boat. Set how fast, and which way. It needs a search speed                                             |
| **Overshoot**        | Carries each line past the edge, so the turn is made outside the area                                                                                                |
| **Edge margin**      | Keeps the path this far inside the boundary                                                                                                                          |
| **Start**            | Where to begin. By default, the place nearest the waypoint before it, or home                                                                                        |
| **Rings**, **Turns** | From outside in or inside out, and clockwise or counterclockwise                                                                                                     |
| **Turn radius**      | Racetrack, figure 8: the radius of the loiter at each end                                                                                                            |
| **Laps**             | Racetrack, figure 8: how many times round before the mission goes on. As for a DO_JUMP's repeat, -1 flies it until you take over, and 0 adds no DO_JUMP (once round) |
| **Entry tangent**    | Racetrack, figure 8, and a plane's loops, rings and spirals with **Loiter turns**: flies into the first loiter along its circle, from the waypoint before            |
| **Loiter turns**     | Planes: fly circles, and turns between lines, as loiters (on) or by waypoints (off, as it starts)                                                                    |
| **Min turn radius**  | Planes: the tightest of those turns. 0 uses the plane's **WP_LOITER_RAD**                                                                                            |
| **Altitude**         | The height of every survey waypoint, and what it's measured from                                                                                                     |
| **Camera every**     | Triggers the camera each time the vehicle has flown this far, from the first survey waypoint to the last. 0 adds no camera commands                                  |

MCS doesn't work out spacing from your camera. Get the spacing and photo distance from your camera's
field of view, the height, and the overlap you want.

Under the settings you see the result: the number of waypoints, lines or rings, the length, and the time
once a search speed is set. A survey can have up to 2,000 waypoints; if it needs more, MCS tells you.

::: warning
The path doesn't go around notches in an area. If the outline bends inward, the vehicle flies straight
across the gap. Split the area into two surveys if it must stay out of there.
:::

## Racetrack

A racetrack flies a long oval along a survey line: a half turn round each end, and legs along the line
between them, as many laps as you set. It's made for ArduPlane.

![A racetrack along a line with a bend: a loiter circle at each end, the legs following the line on either side with a waypoint at the bend, and its settings in the Survey tab](./images/surveys/racetrack.webp)

1. Pick **Survey line** and click two or more points, then press Enter.
2. Choose **Racetrack** as the **Pattern**.
3. Set the **Turn radius**, **Laps**, and **Turns** (clockwise or counterclockwise).
4. Tick **Entry tangent** to fly into it along the first circle.

What MCS puts in the mission:

- A **LOITER_TURNS** at each end of the line, half a turn, at the **Turn radius**, with **Exit tangent** 1.
  ArduPilot allows "fractional turns between 0 and 1" and a negative radius for counterclockwise
  ([Mission commands](https://ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html)).
- A waypoint on each circle where the leg arrives, so the plane meets each end already on the circle, as
  [Entry tangent](/guide/missions#fly-into-a-loiter-along-its-circle) does for a loiter. Its **Accept radius**
  is half the turn radius.
- Legs that follow the line one turn radius to either side: out on one side, back on the other. A line with
  a bend gets a waypoint at the bend on each leg. **Turns** sets which side is which.
- A waypoint back at the first circle, so each lap is whole, then a **DO_JUMP** back to the first loiter.
  It repeats one time fewer than **Laps**, or forever (−1) when **Laps** is −1. One lap, or 0, has no DO_JUMP.

With **Entry tangent**, the first waypoint moves to where the leg from the waypoint before (or home) touches
the first circle, going the racetrack's way round. That first loiter then turns only as far as the point
where it leaves, at most half a turn, so the plane leaves at the same place whether it came in from outside
or round from the last lap. A plane leaves a LOITER_TURNS with **Exit tangent** 1 only once its turns are
done and it's heading at the next waypoint. If the waypoint before is inside the first circle, the racetrack
starts at its usual point.

If the plane would join the first circle within 45° of the point where it leaves, just before it or just past
it, it skips that loiter on the first lap. Joining just before, a plane can miss the heading it leaves on;
joining just past, it has to go nearly all the way round to reach it. Instead, the plane comes in along the
line that touches the circle, and the first waypoint is where that line meets the first leg. It turns less
than 45° onto the leg there. With more than one lap, the first loiter's half turn comes after the waypoint
that closes each lap, and the **DO_JUMP** goes back to the first leg. The last lap ends after that half turn.

On the map, each end shows only the half of its circle the plane flies, not the whole circle.

A turn radius over 255 m is rounded down to whole 10 m, as ArduPlane stores it.

## Figure 8

A figure 8 is a racetrack whose second loiter turns the other way. The legs between the two ends cross in
the middle, so the plane turns one way round the first end and the other way round the second.

![The same bent line as a figure 8: a loiter circle at each end of the line, the two legs crossing between them, and its settings in the Survey tab](./images/surveys/figure-8.webp)

1. Pick **Survey line** and click two or more points, then press Enter.
2. Choose **Figure 8** as the **Pattern**.
3. Set the **Turn radius**, **Laps**, and **Turns**. **Turns** is the way round the first loiter; the
   second turns the other way.
4. Tick **Entry tangent** to fly into it along the first circle.

It's made the same way as a [racetrack](#racetrack), with these differences:

- The second **LOITER_TURNS** has a negative radius: counterclockwise when the first is clockwise.
- Each leg is a straight line that touches both circles and crosses the line between them. It flies from
  one end of the line to the other, so a bend in the line isn't followed.
- Each loiter goes round the far side of its circle, from where the leg in touches it to where the leg out
  does. That's a little more than half a turn: its **Turns** are rounded down to 0.01, and the plane leaves
  when it's heading at the next waypoint.
- The line's ends must be more than the turn diameter apart, or the legs can't cross between the circles.
  The **Survey** tab says so.

**Entry tangent**, **Laps** and the rule for joining within 45° of the exit work as for a racetrack.

## Loops

Loops fly a circle across the strip every **Spacing** along a survey line. The circles are as wide as the
strip, less the **Edge margin** on each side.

For ArduPlane, tick **Loiter turns**. Each loop is then a **LOITER_TURNS** with **Exit tangent** 1, and a waypoint on its circle where
the leg arrives, as in a racetrack. That takes two items for each loop, and the plane flies a true circle.

- Each loop goes round about once and leaves where it's heading at the next waypoint. Its number of turns is often 0.95,
  so the turns are done just before that point and the heading ends the loop. At a bend, a loop turns a little
  more or less than a full circle.
- Bends between loops get a waypoint of their own.
- The last waypoint is one radius straight on from the last loop, so the plane has somewhere to leave toward.
- With **Entry tangent**, the first loop is entered along its circle from the waypoint before (or home).

With **Loiter turns** off, each loop is a ring of waypoints. Other vehicles always fly it that way, as they have
no **Exit tangent**.

## Rings and spirals with a plane

Over a survey circle, tick **Loiter turns** and ArduPlane flies **Concentric** and **Spiral** with
**LOITER_TURNS** instead of a ring of waypoints, so it follows true curves with far fewer items.

- **Concentric**: one loiter for each ring, joined by short straight legs. Going in, each leg runs onto the
  next ring along its edge; going out, the plane flies straight on until it reaches the next ring. So it
  never swings back and forth between rings, and flies each one whole.
- **Spiral**: half circles joined end to end, each half a **Spacing** smaller than the last (or larger, from
  inside to outside).
- After each loiter there's a waypoint just ahead. It gives the plane a heading to leave on, and counts as
  reached right away.
- Circles tighter than the plane's own **WP_LOITER_RAD** (60 m until MCS has read it) stay as waypoints. A
  plane that can't turn as tightly as a loiter asks may circle there forever.
- ArduPlane stores a radius in whole meters, and in tens of meters over 255 m, so the gaps between large
  rings can vary by up to 10 m, and between turns of a large spiral by a little more.

With **Entry tangent**, the plane joins the first circle along its edge. Without it, the plane arrives across
the circle and can miss a short stretch where it begins.

Polygons, other vehicles, and planes with **Loiter turns** off use waypoints.

## Turns between lines with a plane

A plane can't turn a square corner. On **Lines** and **Crosshatch**, tick **Loiter turns** and ArduPlane turns from one line to the next
with a **LOITER_TURNS**, outside the area, and is back on the next line before it begins:

- **Lines at least two WP_LOITER_RAD apart** (120 m with the default 60 m): half a circle as wide as the gap.
- **Closer lines**: a teardrop. The plane angles out to the other side, then loops round onto the next line.
- **Lines more than four WP_LOITER_RAD apart**, and from a crosshatch's first set of lines to its second: a
  waypoint at each corner, as for other vehicles.

::: warning
These turns are flown outside the area: up to about three **WP_LOITER_RAD** past the end of a line. Check that
your fence and the ground there leave room.
:::

Set your own radius with **Min turn radius**, or leave **Loiter turns** off to fly to a waypoint at each
end of a line instead. Don't set a radius tighter than the plane can turn: it may circle there forever.

Teardrops make a survey of close lines longer. **Skip lines** makes the turns wider, so there are fewer of
them. The survey's **Length** counts the lines and the gaps between them, not the turns.

## A survey in the mission

In the **Command** table, a survey is one row, however many waypoints it has.

![A single row in the mission table marked SURVEY, named Harbor, with Edit and Decompose buttons](./images/surveys/survey-row.webp)

- A new survey goes in after the selected row, or at the end. Move it with **↑** and **↓**.
- **Edit** opens its settings again. The path is worked out anew whenever you change something.
- Drag a corner on the map to change the area. **Add corners** adds more.
- **Decompose** turns it into plain waypoints that you can edit one by one. It's no longer a survey after
  that; **↶ Undo** brings it back.
- **✕** deletes the survey.

The vehicle gets plain waypoints. Surveys stay editable in the plan on your computer and in `.mission`
files, so save one before you close a plan you want to change later.

To look at the survey over the terrain, switch the map to the [3D view](/guide/view-3d).
