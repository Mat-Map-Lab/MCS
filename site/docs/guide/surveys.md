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

| Pattern              | What it flies                                                             | Good for                                       |
| -------------------- | ------------------------------------------------------------------------- | ---------------------------------------------- |
| **Lines**            | Parallel lines, back and forth                                            | Mapping                                        |
| **Crosshatch**       | The lines, then a second set across them                                  | Mapping with height detail                     |
| **Zigzag**           | Slanted legs from side to side, one waypoint per turn                     | A quick look over an area                      |
| **Concentric**       | Rings, each inside the last                                               | Areas with an odd outline                      |
| **Spiral**           | One continuous path winding in or out                                     | Covering an area without sharp turns back      |
| **Sector**           | Passes through the center at even angles                                  | Searching around a known point                 |
| **Expanding square** | From the center outward in growing legs, until a leg would leave the area | Searching outward from a last known position   |
| **Loops**            | Circles one after another along the line. Only for a survey line          | Looking at each part of a strip from all sides |

Survey lines can use **Lines**, **Zigzag**, **Sector**, **Expanding square** and **Loops**. Circles start
as **Sector**, and polygons as **Lines**.

## Settings

![The settings of a survey: pattern, spacing, skip lines, angle, overshoot, edge margin, start, altitude and camera distance, with the results below](./images/surveys/settings.webp)

You see only the settings that the pattern uses.

| Setting              | What it does                                                                                                                        |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Spacing**          | The distance between lines, rings or loops                                                                                          |
| **Skip lines**       | Flies every second or third line first and comes back for the others, so turns are wider. Useful for planes                         |
| **Passes**           | Sector only: how many times it crosses the center. 3 is the standard sector search                                                  |
| **Angle**            | The direction of the lines, or of the first leg, in degrees true. **Along longest edge** usually gives the fewest turns             |
| **Search speed**     | Sector and expanding square: the speed to fly, set at the first waypoint and **kept after the search**. 0 leaves the speed alone    |
| **Drift**            | Moves the pattern along with something that drifts, such as a boat. Set how fast, and which way. It needs a search speed            |
| **Overshoot**        | Carries each line past the edge, so the turn is made outside the area                                                               |
| **Edge margin**      | Keeps the path this far inside the boundary                                                                                         |
| **Start**            | Where to begin. By default, the place nearest the waypoint before it, or home                                                       |
| **Rings**, **Turns** | From outside in or inside out, and clockwise or counterclockwise                                                                    |
| **Altitude**         | The height of every survey waypoint, and what it's measured from                                                                    |
| **Camera every**     | Triggers the camera each time the vehicle has flown this far, from the first survey waypoint to the last. 0 adds no camera commands |

MCS doesn't work out spacing from your camera. Get the spacing and photo distance from your camera's
field of view, the height, and the overlap you want.

Under the settings you see the result: the number of waypoints, lines or rings, the length, and the time
once a search speed is set. A survey can have up to 2,000 waypoints; if it needs more, MCS tells you.

::: warning
The path doesn't go around notches in an area. If the outline bends inward, the vehicle flies straight
across the gap. Split the area into two surveys if it must stay out of there.
:::

## A survey in the mission

In the **Command** table, a survey is one row, however many waypoints it has.

![A single row in the mission table marked SURVEY, named Harbor, with Edit and Decompose buttons](./images/surveys/survey-row.webp)

- A new survey goes in after the selected row, or at the end. Move it with **↑** and **↓**.
- **Edit** opens its settings again. The path is worked out anew whenever you change something.
- Drag a corner on the map to change the area. **Add corners** adds more.
- **Decompose** turns it into plain waypoints that you can edit one by one. It's no longer a survey after
  that; **↶ Undo** brings it back.
- **✕** deletes the survey.

The vehicle gets plain waypoints. If you read them back unchanged, MCS keeps your survey. If the
vehicle's mission is different, it replaces the plan, survey included; **↶ Undo** brings it back.
Surveys stay editable in the plan on your computer and in `.mission` files, so save one before you close
a plan you want to change later.

To look at the survey over the terrain, switch the map to the [3D view](/guide/view-3d).
