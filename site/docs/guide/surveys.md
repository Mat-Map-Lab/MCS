---
description: Cover an area, a circle or a strip with a pattern of waypoints, for mapping, inspection or search.
---

# Surveys

A survey fills an area with waypoints for you: draw the area, pick a pattern, and MCS works out the path.
Use it for mapping, inspection and searches.

![A survey rectangle over the lake filled with parallel lines, with the survey's settings open](./images/surveys/overview.webp)

## Make a survey

1. Open **MISSION** and pick a survey tool from the left of the map.

   | Tool               | Draw it like this                                                     | It covers                                        |
   | ------------------ | --------------------------------------------------------------------- | ------------------------------------------------ |
   | **Survey polygon** | Click three or more corners, then press Enter                         | The area inside                                  |
   | **Survey circle**  | Click the center. The radius starts at 250 m                          | The circle                                       |
   | **Survey line**    | Click two or more points, then press Enter. The width starts at 100 m | A strip along the line: a road, a river, a fence |

2. Its settings show in the **Elements** panel. Choose a **Pattern** and set the **Spacing**.
3. Set the **Altitude**, and what it's measured from.
4. For photos, set **Camera every** to the distance between them.
5. Check the results under the settings.
6. On the **Command** tab, press **⇧ Write**. The survey is part of the mission.

You can also survey a shape you already have. **+ Add** > **Survey from a shape…** in **Elements** copies a fence
polygon, or a polygon or line from a [KML overlay](/guide/fence-rally#import-a-kml-file).

::: warning
A survey is only the pattern. Add the takeoff before it and the landing after it, and check the flight to
the first line and home from the last. See [Missions](/guide/missions).
:::

## Patterns

![Eight surveys side by side. Top row: lines, crosshatch, zigzag, concentric. Bottom row: spiral, sector, expanding square, and loops along a line](./images/surveys/patterns.webp)

In the picture, top row: Lines, Crosshatch, Zigzag, Concentric. Bottom row: Spiral, Sector, Expanding
square, Loops.

| Pattern              | What it flies                                                             | Good for                                        |
| -------------------- | ------------------------------------------------------------------------- | ----------------------------------------------- |
| **Lines**            | Parallel lines, back and forth                                            | Mapping                                         |
| **Crosshatch**       | The lines, then a second set across them                                  | Mapping with height detail                      |
| **Zigzag**           | Slanted legs from side to side, one waypoint per turn                     | A quick look over an area                       |
| **Concentric**       | Rings, each inside the last                                               | Areas with an odd outline                       |
| **Spiral**           | One continuous path winding in or out                                     | Covering an area without sharp turns back       |
| **Sector**           | Passes through the center at even angles                                  | Searching around a known point                  |
| **Expanding square** | From the center outward in growing legs, until a leg would leave the area | Searching outward from a last known position    |
| **Contour**          | Round a mountain along its contours, from the top down                    | Searching a mountainside                        |
| **Loops**            | Circles one after another along a line                                    | Looking at each part of a strip from all sides  |
| **Racetrack**        | A long oval along a line, lapped                                          | Holding a plane over a stretch                  |
| **Figure 8**         | An 8 along a line, lapped                                                 | Holding a plane over a point, turning both ways |

What you drew decides which patterns you can pick:

- **Survey polygon** and **Survey circle**: Lines, Crosshatch, Zigzag, Concentric, Spiral, Sector,
  Expanding square and Contour. A polygon starts as **Lines**, a circle as **Sector**.
- **Survey line**: Lines, Zigzag, Sector, Expanding square, Loops, Racetrack and Figure 8.

## Settings

![The settings of a survey: pattern, loiter turns, spacing, skip lines, angle, overshoot, edge margin, start, altitude and camera distance, with the results below](./images/surveys/settings.webp)

You see only the settings that the pattern uses.

| Setting              | What it does                                                                                                                               |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| **Spacing**          | The distance between lines, rings or loops. For a search, see [Spacing from what you can see](#spacing-from-what-you-can-see)              |
| **Height step**      | Contour only: how much lower each circuit is than the one before                                                                           |
| **Skip lines**       | How many lines to skip between one pass and the next, up to 20, so turns are wider. The skipped lines are flown later. Useful for planes   |
| **Passes**           | Sector only: how many times it crosses the center. 3 is the standard sector search                                                         |
| **Follow a drift**   | Lines and crosshatch over an area: the lines move with something that drifts. Shows the three settings below                               |
| **Angle**            | The direction of the lines, or of the first leg, in degrees true. **Along longest edge** usually gives the fewest turns                    |
| **Search speed**     | Searches: the speed to fly, set at the first waypoint and **kept after the search**. 0 leaves the speed alone                              |
| **Drift**            | Moves the pattern along with something that drifts, such as a boat. Set how fast, and which way. It needs a search speed                   |
| **Along the drift**  | The first leg, or the lines, go the way the drift goes. On in new surveys                                                                  |
| **Overshoot**        | Carries each line past the edge, so the turn is made outside the area                                                                      |
| **Edge margin**      | Keeps the path this far inside the boundary                                                                                                |
| **Start**            | Where to begin. By default, the place nearest the waypoint before it, or home                                                              |
| **Rings**, **Turns** | From outside in or inside out, and clockwise or counterclockwise                                                                           |
| **Loiter turns**     | Planes: fly circles, and turns between lines, as loiters. Off to begin with. See [Smoother turns for a plane](#smoother-turns-for-a-plane) |
| **Min turn radius**  | Planes, with **Loiter turns**: the tightest turn to fly. 0 uses the plane's **WP_LOITER_RAD**                                              |
| **Entry tangent**    | Planes: join the first circle along its edge. See [Join the first circle smoothly](#join-the-first-circle-smoothly)                        |
| **Turn radius**      | Racetrack and figure 8: the radius of the turn at each end                                                                                 |
| **Laps**             | Racetrack and figure 8: how many times round. −1 keeps going until you take over                                                           |
| **Altitude**         | The height of every survey waypoint, and what it's measured from                                                                           |
| **Camera every**     | Triggers the camera each time the vehicle has flown this far, from the first survey waypoint to the last. 0 adds no camera commands        |

For mapping, MCS doesn't work out spacing from your camera. Get the spacing and photo distance from your camera's
field of view, the height, and the overlap you want.

Under the settings you see the result: the number of waypoints, lines or rings, the length, and the time
once a search speed is set. A survey can have up to 2,000 waypoints; if it needs more, MCS tells you.
Your vehicle may hold fewer: see [If a write fails](/guide/missions#if-a-write-fails).

::: warning
The path doesn't go around notches in an area. If the outline bends inward, the vehicle flies straight
across the gap. Split the area into two surveys if it must stay out of there.
:::

## Smoother turns for a plane

A plane can't turn a square corner, and it cuts across a ring made of waypoints. Tick **Loiter turns** and
MCS uses ArduPlane's **LOITER_TURNS** for the curves instead. The plane then flies true circles, and is
lined up again before the next line begins.

It's off until you tick it, and only shows for ArduPlane. It works with:

- **Lines** and **Crosshatch**: the turns from one line to the next.
- **Concentric** and **Spiral** over a **survey circle**. Over a polygon they stay waypoints.
- **Loops** along a survey line.

**Racetrack** and **Figure 8** are always flown with loiters.

::: warning
Don't set **Min turn radius** tighter than your plane can turn: it may circle there forever. At 0, MCS uses
the plane's **WP_LOITER_RAD**, or 60 m until it has read it from the plane.
:::

In the pictures below, the magenta line is the path MCS expects the plane to fly. It's drawn at the plane's
height, so it looks a little shifted from the area on the ground.
[See it for your own survey](#check-the-path-before-you-fly).

### Turns between lines

|                                             Loiter turns off                                              |                                                      Loiter turns on                                                       |
| :-------------------------------------------------------------------------------------------------------: | :------------------------------------------------------------------------------------------------------------------------: |
| ![Lines flown by waypoints: the plane swings wide after each turn](./images/surveys/lines-waypoints.webp) | ![Lines joined by loiters: the plane is straight on each line before the area begins](./images/surveys/lines-loiters.webp) |

The shape of the turn depends on how far apart the lines are:

| Lines apart               | The turn                                                         |
| ------------------------- | ---------------------------------------------------------------- |
| Less than two turn radii  | A teardrop: out to the other side, then round onto the next line |
| Two to four turn radii    | Half a circle, as wide as the gap                                |
| More than four turn radii | A waypoint at each corner, as without **Loiter turns**           |

The turn radius here is **Min turn radius**. The leg from a crosshatch's first set of lines to its second
also has a waypoint at each corner.

::: warning
These turns are flown outside the area, up to about three turn radii past the end of a line. Check that your
fence and the ground there leave room.
:::

Teardrops make a survey of close lines longer. **Skip lines** makes the turns wider, so there are fewer of
them. The survey's **Length** counts the lines and the gaps between them, not the turns.

### Rings and spirals

|                            Loiter turns off                            |                                      Loiter turns on                                      |
| :--------------------------------------------------------------------: | :---------------------------------------------------------------------------------------: |
| ![Rings made of waypoints](./images/surveys/concentric-waypoints.webp) | ![Rings flown as loiters, joined by legs](./images/surveys/concentric-loiters.webp) |
| ![A spiral made of waypoints](./images/surveys/spiral-waypoints.webp)  |    ![A spiral of half circles flown as loiters](./images/surveys/spiral-loiters.webp)     |

- **Concentric** flies one loiter for each ring, with a short leg from each ring to the next.
- **Spiral** joins half circles end to end, each half a **Spacing** smaller than the last, or larger from
  the inside out.
- Circles tighter than **Min turn radius** stay as waypoints.
- The mission gets far fewer items.
- ArduPlane keeps a radius over 255 m in steps of 10 m, so the gaps between large rings can vary a little.

### Loops

|                         Loiter turns off                          |                                         Loiter turns on                                          |
| :---------------------------------------------------------------: | :----------------------------------------------------------------------------------------------: |
| ![Loops made of waypoints](./images/surveys/loops-waypoints.webp) | ![Loops flown as loiters, one after another along the line](./images/surveys/loops-loiters.webp) |

There's a loop every **Spacing** along the line, as wide as the strip less the **Edge margin** on each side.
With **Loiter turns**, each loop is a loiter of about one turn and takes two mission items. After the last
loop the plane flies straight on for one radius.

### Join the first circle smoothly

Tick **Entry tangent** and the plane meets the first circle along its edge, coming from the waypoint before
the survey, or from home. Without it, the plane arrives across the circle and can miss a short stretch where
it begins.

It's there for **Racetrack**, **Figure 8**, and **Loops**, **Concentric** and **Spiral** with **Loiter
turns**. [Entry tangent](/guide/missions#fly-into-a-loiter-along-its-circle) does the same for a single loiter
in a mission.

## Racetrack

A racetrack flies a long oval along a survey line: out on one side, round the end, and back on the other
side. It's made for ArduPlane.

![A racetrack from above: a half circle at each end of the line, and a leg on either side with a waypoint at the bend](./images/surveys/racetrack.webp)

![The same racetrack in 3D with the path the plane is expected to fly](./images/surveys/racetrack-3d.webp)

1. Pick **Survey line**, click two or more points, then press Enter.
2. Choose **Racetrack** as the **Pattern**.
3. Set the **Turn radius**, and **Turns** to clockwise or counterclockwise.
4. Set the **Laps**. After the last one, the mission goes on. **−1** keeps the plane there until you change
   the mode or the mission item yourself.
5. Tick **Entry tangent** to join the first circle along its edge.

Good to know:

- The legs follow bends in the line, one turn radius to either side. If a bend is too sharp for the turn
  radius, the survey's settings say so: use a smaller radius or a gentler bend.
- With **Entry tangent**, the first turn may be shorter than half a circle, as the plane joins it partway
  round. If it would join close to where it leaves, it skips that turn at first and goes straight onto the
  leg. Either way it finishes where it began: after the last lap it flies the part of the turn it skipped.
- A turn radius over 255 m is rounded down to a multiple of 10 m, and can be 2550 m at most.

## Figure 8

A figure 8 is a racetrack whose second end turns the other way. The legs cross in the middle.

![A figure 8 from above: a loiter circle at each end of the line, the two legs crossing between them](./images/surveys/figure-8.webp)

![The same figure 8 in 3D with the path the plane is expected to fly](./images/surveys/figure-8-3d.webp)

Make it like a [racetrack](#racetrack), with **Figure 8** as the **Pattern**. The differences:

- **Turns** is the way round the first end. The second end turns the other way.
- The legs go straight from one end to the other, so bends in the line aren't followed.
- The line's ends must be more than twice the turn radius apart. If they aren't, its settings say so.

::: details What MCS puts in the mission
Each end is a **LOITER_TURNS** of about half a turn, with **Exit tangent** 1, so the plane leaves once it's
heading at the next waypoint. ArduPilot takes "fractional turns between 0 and 1", and a negative radius for
counterclockwise
([Mission commands](https://ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html)).
Before each end there's a waypoint on its circle, so the plane arrives already on it.

Laps are flown with a **DO_JUMP** back to the start. Its repeat is one less than **Laps**, or −1 for forever.
With 1 lap, or 0, there's no DO_JUMP.
:::

## Search for something that drifts

A person or a boat in the water moves while you search. With **Sector** or **Expanding square**, MCS moves the
pattern along with it. **Lines** and **Crosshatch** do the same once you tick **Follow a drift**. Set it on the map:

1. Put the survey's center where the object should be **when the vehicle gets there**, not where it was last seen.
   MCS can [work it out](#start-from-where-it-was-last-seen).
2. Type a **Search speed** in **Elements**. MCS needs it to work out where the center drifts to.
3. Drag the arrow at the center to where the object drifts. The farther out, the faster. Pull it back to the center
   for no drift. Hold **Ctrl** for finer steps.
4. Check the dashed line. It ends where the center will be when the search is over.

The first leg follows the arrow, because search and rescue crews normally fly it down the drift. To fly it another
way, for example out of the sun, drag the round grip on the ring. Drag it back beside the arrow and it follows again.

Drifts are slow. In the U.S. Coast Guard's
[SAR manual](https://media.defense.gov/2022/Nov/02/2003107036/-1/-1/0/CI_16130_2G.PDF), examples of the wind's part
alone are 0.1 to 0.3 m/s; a current adds to that. If you can, measure it. If you can't, work it out from wind and current.

### Measure the drift

You need two places where the object, or something that floats like it, was seen, and the time between.

1. Press **Measure drift**, under **Drift** in **Elements**.
2. Click the map where it was first seen, then where it was seen again. Or type the positions, for example from
   the radio, and press Enter.
3. Type the **Minutes between**. More time makes the result better: a few meters of error in the places matter less.
4. Check the result and press **Set drift**. Nothing changes before that, and undo takes it back.

### Work the drift out from wind and current

1. Press **Wind and current**, under **Drift** in **Elements**.
2. Pick the **Object**. A raft catches more wind than a swimmer.
3. Type the **Wind** and where it comes **from**, then the **Current** and where it goes **toward**. Use the average since
   the object began to drift, measured over open water if you can.
4. Check the result and press **Set drift**.

How fast the wind pushes each object comes from the Coast Guard's manual. The wind rarely pushes it straight downwind:
MCS shows how far to either side it may go. For a person that's up to 30°. If the first search finds nothing, look to both sides.

In a river, pick **Only the current**: the manual's wind numbers aren't meant for rivers.

### Start from where it was last seen

Set the drift first. Then:

1. Press **Last seen**, under **Drift** in **Elements**.
2. Click the map where the object was last seen, or type the position and press Enter. If you've just measured the
   drift, the second sighting is already filled in.
3. Type the **Minutes to start**: from that sighting until the vehicle starts the search. Count the time that has
   passed, the launch and the flight there.
4. The dashed line goes to where the object will be by then. Press **Set center** to move the search there.

![A sector search over the lake with its drift arrow; a dashed line leads from where the object was last seen to where it will be in 20 minutes](./images/surveys/last-seen.webp)

### Launching late?

The search is worked out for one start time. If the vehicle starts later, the object has drifted on: at 0.5 m/s, 300 m
in 10 minutes.

1. Press **Late start**, under **Drift** in **Elements**.
2. Type the **Minutes late**, and press **Move**. The whole search moves with the drift.
3. **Write the mission to the vehicle again.** Until you do, it flies the old one.

### Spacing from what you can see

The sweep width is how wide a strip you can see the object in, to both sides together. It depends on your camera, the
height, the light and the object. No manual gives it for drones, so measure it: put out a test object of the same size, and
fly past it at different distances.

1. Press **From sweep width**, beside **Spacing**. It's there for Lines, Concentric, Spiral and Expanding square.
2. Type the **Sweep width**.
3. Set the **Coverage**. At 1, the strips you see just touch. More finds more, and takes longer.
4. Press **Set spacing**.

MCS shows how often such a search finds the object: 63 times in 100 at a coverage of 1. That's **only if the object is in
the area**, and in normal conditions.

### Nothing found? Search again

For a **Sector** search, press **Search again**, beside **Passes**. MCS adds a second search right after the first:

- It starts where the drift has taken the center by then.
- It's turned so that it passes between the first one's legs. For 3 passes that's 30°, as the Coast Guard flies it.

It's a survey of its own. If you change the first one afterward, delete the second and press **Search again** once more.
**Search again** is also in the survey's right-click menu. It isn't there for a search along a line.

## Search a mountainside

**Contour** goes round a mountain at one height, then lower, and so on from the top down. That way the vehicle doesn't have
to climb and dive along the slope.

1. Draw a **Survey polygon** or **Survey circle** round **one** mountain, or one side of it.
2. Pick **Contour**. MCS works out the circuits from its terrain data. It may have to download that first.
3. Set the **Height step**. Crewed aircraft typically go 500 ft lower each time; a drone's camera needs far less.
4. Set the **Altitude**: how far above the ground each circuit is.

![A contour search round a mountain in Scotland: nine circuits, each following the slope at one height](./images/surveys/contour.webp)

Each circuit is level. Its waypoints are altitudes above mean sea level, whatever the mission's other waypoints use. Where the
path crosses from one part of the slope to another, it climbs over the ground between.

::: danger
The terrain data doesn't know trees, masts or cables, and it smooths out cliffs and narrow ridges. Leave plenty of
height. Check **Height above terrain** in the **Mission Graph**, also for the way to the first waypoint and home from the last:
that part isn't the survey's, and may lead through the mountain.
:::

On flat ground there are no contours to follow, and gentle slopes get few circuits. Use **Lines** there.

## Check the path before you fly

MCS can draw how a plane should fly the survey, with its turns and climbs:

1. Connect the plane and let its parameters load.
2. Press **3D** on the map.
3. Open **Layers** and tick **Expected path**. It's the magenta line.

Compare it with the mission. Look at the ends of the lines, the tightest circles, and the way in and out of the
survey. If a circle is tighter than the plane can turn, the map marks it.

It's an estimate for still air: wind makes turns wider. See [3D view](/guide/view-3d).

## A survey in the mission

In the **Command** table, a survey is one row, however many waypoints it has.

- A new survey goes in after the selected row, or at the end. Move it with **↑** and **↓**.
- Click the row to see its settings in **Elements**. The path is worked out anew whenever you change something.
- Drag a corner on the map to change the area. **Add corners** adds more.
- **Decompose** turns it into plain waypoints that you can edit one by one. It's no longer a survey after
  that; undo brings it back.
- **✕** deletes the survey.

The vehicle gets plain waypoints. If you read them back unchanged, MCS keeps your survey. If the
vehicle's mission is different, it replaces yours, survey included; undo brings it back.
Surveys stay editable in the mission on your computer and in `.mission` files, so save one before you close
a mission you want to change later.
