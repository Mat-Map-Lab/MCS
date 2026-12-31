---
description: Draw a runway in the mission, hold waypoints on its approach and give each landing direction a glide path.
---

# Runways

Draw the runway you'll land on, and MCS keeps the waypoints of the approach lined up with it. The runway itself
is never sent to the vehicle, only the waypoints. It is saved in the mission and listed in the **Elements** panel.

## Line up on a runway

1. Pick **RWY** in the map's tools (under **Places**). Click the threshold you land over, then the far end. Dashed
   lines show the approach to each end.
2. Right-click a waypoint and choose **Hold on RWY 09/27's approach** (with your runway's name), or pick
   the runway in the **Runway** column of the table.

The waypoint moves onto the runway's extended centerline and stays there: drag it, and it slides along
the line.

![A runway on the Mission Map with waypoints 4 and 5 held on its approach, their distances drawn beside it, and its settings in Elements](./images/runways/overview.webp)

## Change the runway

Drag its ends on the map, or select it in **Elements** to set them exactly. Its waypoints follow, each as far
from the threshold as before.

| Setting                    | What it does                                                     |
| -------------------------- | ---------------------------------------------------------------- |
| **Threshold**, **Far end** | The positions of the two ends. You land over the threshold       |
| **Heading (°)**            | The landing direction, true. The runway turns about its threshold |
| **Length**                 | Moves the far end                                                |
| **Reverse**                | Lands the other way, and moves the waypoints to the other end. Each end keeps its own approach settings |
| **On approach**            | Which waypoints are held on each approach                        |

MCS names the runway as real ones are: the magnetic headings of its two directions, in tens of degrees.
Each end shows its own number on the map. Turn the runway and the name follows, unless you typed your own
in **Elements**. A published name such as RWY 09L/27R works too, and its numbers go on the ends.

![A runway's settings: name, threshold, far end, heading, length and Reverse, then the approach angle, aim point and elevation of each direction, and Show distances](./images/runways/settings.webp)

## Show the distances

Turn on **Show distances** in a runway's settings to see how far each held waypoint is from the runway. The
maps draw it beside the centerline, like a dimension on a drawing: **WP 7 [600 m]**, measured from the
nearer end.

## Set the glide path

For a glide path, select the runway in **Elements** and type an **Approach angle**, 3° for example. Each
direction has its own, so 09 and 27 can differ. The waypoints on that side of the runway then get their
altitude from it, and keep to it as they slide. With no angle, their altitudes are free.
On a 3D map, the dashed approach line climbs from the aim point at this angle; with no angle, it lies on
the ground.

![The runway in 3D, with the approach climbing away from its threshold through waypoints 5 and 4](./images/runways/glide-path.webp)

The heights in this picture are drawn five times larger than they are, with **Exaggeration** in Layers.

**Aim point** is where on the runway the path leads to, counted from the end you land over: the runway's
start, 1/4 or 1/3 of the way down, its midpoint, or its end. **Elevation** says how high the path is there,
and the frame next to it what that is measured from: the ground there (Terrain), home (Rel) or sea level
(Abs). At 0 above the terrain it meets the ground at the aim point; at 15 m it passes 15 m above it. If one
side is measured from home and the other isn't, set home first. Waypoints with altitudes above terrain
don't follow the angle.

## What else follows the runway

A **LAND** or **VTOL_LAND** held on the runway snaps to the aim point of the direction it's flown from: the
side the waypoint before it is on. It moves with the aim point until you drag it somewhere else.

With two waypoints in a row on the approach, the runway sets the **Bearing** between them (and the
**Angle**, with an approach angle), so those cells are locked. To change them, edit the runway or
take one waypoint off the approach.

A yellow **Angle** is a climb or descent steeper than the plane's own limits. It needs the vehicle's
parameters to have been read.

The padlock on a runway's row in **Elements** [locks it on the maps](/guide/missions#elements): its ends can't be
dragged, and **Reverse landing direction** and **Delete** in the map's right-click menu are off. You can still change it
in **Elements**.

Hiding a runway with the eye on its row takes it off the maps, and its waypoints stay held on it. Deleting it
leaves them where they are, unlocked. Undo brings it back.
