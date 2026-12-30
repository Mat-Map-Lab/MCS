---
description: Mark where your antennas stand, and check where hills block the radio link to the mission's route.
---

# Ground stations

A ground station marks where an antenna stands: yours, or another crew's. MCS uses it to check whether the
ground gets between the antenna and the route. Ground stations are saved in the mission and never sent to
the vehicle.

They are in the **Elements** panel on **MISSION**. **Home** is always the first, at the vehicle's home, or at the
mission's when no vehicle's home is known. You can't delete it.

## Add a ground station

1. In **Elements**, choose **+ Add** > **Ground station**, or pick the **GCS** tool on the map (under **Places**).
2. Click where the antenna stands.
3. Set its **Height** in **Elements**. It starts with the same height as **Home**'s.

| Setting                 | What it does                                                                                     |
| ----------------------- | ------------------------------------------------------------------------------------------------ |
| **Name**, **Color**     | How it shows on the maps. **Home** has neither                                                    |
| **Position**            | Type it, or press **Pick** and click the map. Reads decimal degrees, degrees-minutes-seconds, UTM and MGRS |
| **Height**              | The antenna's height above the ground                                                            |
| **Use for Antenna LOS** | Turn it off to keep the station in the mission without checking it                               |
| **Vehicle now**         | The line of sight to the vehicle at this moment, while **Antenna LOS** is on                       |

![The settings of a ground station named North crew: color, position, height and Use for Antenna LOS, with the Antenna LOS settings below](./images/ground-stations/settings.webp)

Hiding a station with the eye on its row takes its marker off the maps. **Antenna LOS** still uses it.

## Check the antenna's line of sight

**Antenna LOS** shows where hills or buildings in the terrain data come between your ground station and the
route. Radio links often fail there.

1. On **MISSION**, turn on **3D**, or stay on the flat map: it works on both.
2. Press **Layers** and tick **Antenna LOS**.
3. In **Elements**, select **Home**. Set its **Height** to the height of your antenna above the ground; it
   starts at 1.5 m.
4. Choose a **Criterion**, described below.
5. Look at the route's colors, and at **Obstructed** under the settings.

![The route in 3D colored green, with two red stretches over downtown labeled Blocked, about 33 and 37 seconds, and the ground station's settings in Elements on the right](./images/ground-stations/antenna-los.webp)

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

To cover a gap, raise the antenna or the route, or [add a second station](#add-a-ground-station). **Overlap** then
shows where both see the vehicle, which is where you can hand over the link.

![Two ground stations checked on the map: most of the route is purple and labeled Overlap, with a short red stretch downtown labeled Blocked, about 22 seconds](./images/ground-stations/overlap.webp)

::: warning
This checks terrain only. It knows nothing of your radio's power, antenna pattern, interference or trees.
Set a [failsafe](/guide/vehicle-setup) for a lost link on every flight.
:::
