---
description: See the mission and the vehicle over the terrain in 3D, change altitudes there, and check terrain and antenna line of sight.
---

# 3D view

The 3D view draws the ground with your mission above it at its real heights. Use it to see whether a
route clears the hills and whether your antenna can see the vehicle all the way.

![The MISSION screen in 3D: a route over downtown Chicago and the lake, with a yellow warning mark where it passes close to the ground](./images/view-3d/overview.webp)

## Turn it on and move around

Press **3D** on the right of the map, on **FLIGHT** or **MISSION**. Press it again for the flat map. MCS
remembers your choice.

| To do this             | Do this                   |
| ---------------------- | ------------------------- |
| Turn and tilt          | Drag                      |
| Move                   | Right-drag, or Shift-drag |
| Zoom                   | Mouse wheel               |
| Turn around a point    | Double-click it           |
| Go back to the vehicle | Press the Home key        |
| See the whole mission  | Press **Fit**             |

Pick a camera with the buttons on the right:

- **Orbit** looks from anywhere you like. Planning is easiest here.
- **Chase** follows behind and above the vehicle.
- **Cockpit** looks ahead from the vehicle. **HUD** draws the flight instruments over it.

## Choose what it shows

Press **Layers**.

| Layer                           | What it shows                                                                                               |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| **Ground**                      | **Elevation colors**, or **Map** for the base map laid over the terrain                                     |
| **Exaggeration**                | Draws the terrain up to 5 times taller. It starts at 3×; choose **1×** for true shapes                      |
| **Grid**, **Contours**          | Lines every 200 m, and lines of equal height                                                                |
| **Waypoints**                   | Numbered markers, each on a line down to the ground                                                         |
| **Terrain warnings**            | Marks where the route is too close to the ground                                                            |
| **Expected path**               | An estimate of how a plane will fly the route, with its turns and climbs. It needs the vehicle's parameters |
| **Antenna LOS**                 | Where the ground station can see the vehicle                                                                |

**Mission**, **Fence**, **Rally points**, **Track**, **Heading**, **Target bearing**, **Fly To Here point** and
**Overlays** work as on the [flat map](/guide/maps).

::: warning
**Expected path** assumes still air and a plane that does everything its parameters ask for. Don't use it to
judge clearance from terrain or obstacles.
:::

## Plan in 3D

On **MISSION**, the same tools and right-click menu work in 3D as on the flat map. Three things differ:

- **Changing altitude.** Hold Shift and drag a waypoint or rally point up or down. The new altitude shows
  as you drag. A plain drag moves it over the ground.
- **Adding waypoints.** A new waypoint goes in after the selected one, not at the end.
- **The vehicle's track.** The selected vehicle's track, heading and target bearing are drawn too.
  **Clear track**, among the tools and in the right-click menu, empties the track.

![Waypoint 3 dragged upward in 3D, with a label showing its new altitude of 407 m relative to home](./images/view-3d/altitude.webp)

The yellow line in the picture is the mission still on the vehicle. Press **⇧ Write** to send the change.

Shift-drag also changes the height of a ground station's antenna, and the radius of a fence circle when
you drag its center. See [Missions](/guide/missions) and [Fence and rally points](/guide/fence-rally) for
the tools themselves, and [Surveys](/guide/surveys) for area patterns.

## Check the terrain

A yellow **!** marks a place where the route comes within the caution distance of the ground, and a red
**!** where it goes into it. Point at a mark to see why. The **Mission Graph** shows the same places from
the side.

Fix it by raising the waypoints on both sides of the mark, or by adding one before the high ground. The
caution distance is **Terrain caution distance** in **SETTINGS** > **General**.

::: warning
The ground comes from SRTM radar data. It can miss or blur buildings, trees, towers and wires. A clear
check doesn't mean a clear path.
:::

## Check the antenna's line of sight

**Antenna LOS** shows where hills or buildings in the terrain data come between your ground station and the
route. Radio links often fail there.

1. On **MISSION**, turn on **3D**, or stay on the flat map: it works on both.
2. Press **Layers** and tick **Antenna LOS**.
3. In **Elements**, select **Home**, the first ground station. Set its **Height** to the height of your
   antenna above the ground; it starts at 1.5 m.
4. Choose a **Criterion**, described below.
5. Look at the route's colors, and at **Obstructed** under the settings.

![The route in 3D colored green, with a short red stretch behind downtown labeled Blocked, about 23 seconds, and the ground station's settings below](./images/view-3d/antenna-los.webp)

| Color  | Meaning                                                                        |
| ------ | ------------------------------------------------------------------------------ |
| Green  | Clear                                                                          |
| Yellow | The straight line is clear, but the ground cuts into the space the radio needs |
| Red    | The ground blocks the line                                                     |
| Purple | Two or more ground stations see it                                             |
| Gray   | Not known: the terrain or altitude is missing                                  |

On the flat map, the turns of a climbing or descending loiter lie on top of each other. Red is always drawn
on top, so a circle can look red when only some of its turns are blocked. Turn on **3D** to see which ones.

A radio signal needs some room around the straight line, called the Fresnel zone. **Criterion** sets how
much of it must be clear:

- **Geometric line of sight**: only the straight line.
- **2.4 GHz** and **900 MHz**: 60% and 30% of the first Fresnel zone at those frequencies.
- **Custom Fresnel zone**: your own frequency and percentage.

**Curvature** counts the bulge of the Earth; leave it on. **Cruise** is the speed used to work out how long
each blocked stretch lasts.

To cover a gap, raise the antenna or the route, or add a second station: choose **+ Add** > **Ground station** and click
where it stands. **Overlap** then shows where both see the vehicle, which is where you can hand over the
link. Ground stations are saved in the mission and never sent to the vehicle.

::: warning
This checks terrain only. It knows nothing of your radio's power, antenna pattern, interference or trees.
Set a [failsafe](/guide/vehicle-setup) for a lost link on every flight.
:::

## In flight

On **FLIGHT**, the 3D view shows the vehicle at its height, turned the way it's really turned, with its
track behind it.

![The plane from behind in the Chase camera, flying along the yellow mission line toward waypoint 3, with its purple track behind it](./images/view-3d/chase.webp)

The lines ahead of it are its heading and the bearing to its target. The yellow line is the mission on the
vehicle, and the waypoint it's flying to is green. **Clear track** empties the track.

With **Antenna LOS** on, a ground station's settings show under **Vehicle now** whether it sees the vehicle
at this moment.

For a view from the cockpit behind the HUD, see [Synthetic Vision](/guide/maps#synthetic-vision).
