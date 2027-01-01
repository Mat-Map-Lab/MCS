---
description: Choose a base map, add charts, radar and terrain, follow the vehicle, measure, watch ADS-B traffic, and switch to 3D.
---

# Maps and layers

The **Flight Map** on FLIGHT shows where your vehicle is, where it has been and where it is going.
The **Mission Map** on MISSION is the same map with planning tools. Base maps, overlays and most
controls work the same on both.

![Flight Map with the vehicle, its purple track, the numbered mission, three aircraft, the wind indicator and the map buttons](./images/maps/flight-map.webp)

## What is on the Flight Map

| On the map              | What it means                                                                                             |
| ----------------------- | --------------------------------------------------------------------------------------------------------- |
| Red vehicle icon        | The selected vehicle. Others are yellow: click one to select it. Gray means the connection to it is lost. |
| Red line                | The vehicle's heading.                                                                                    |
| Orange line             | The direction to the waypoint it is flying to, while armed.                                               |
| Purple line             | The track it has flown.                                                                                   |
| Yellow line and numbers | The mission on the vehicle. The waypoint it is flying to is filled in.                                    |
| Green pin               | Where you sent the vehicle with **Fly To Here**, while it is in Guided.                                   |
| **H**                   | Home.                                                                                                     |
| Dial at the top right   | The wind (see [Wind](#wind)).                                                                             |

Nothing on the Flight Map can be dragged by accident. To change the mission there, press **Edit
mission**: the map gets a frame and the planning tools, and **Done** switches back. See
[Missions](/guide/missions).

The boxes at the bottom left show the scale, the ground elevation under the mouse (above mean sea
level) and its coordinates. If the elevation says **zoom in for terrain**, zoom in to level 9 or
closer to download it. The zoom level is the number under the **+** and **−** buttons.

## Follow, center and jump

- **Follow** (the arrow button) keeps the selected vehicle centered. Dragging the map turns it off.
- **Center** (the target button) moves to the vehicle once.
- **Fit** zooms out or in to show the mission, geofence and rally points. On the Mission Map it shows the
  whole mission, with survey areas, runways and ground stations.
- Right-click the map and choose **Jump to…** to go to typed coordinates: decimal degrees,
  degrees-minutes-seconds, UTM or MGRS.

## The Layers panel

Press the **Layers** button (the stack of sheets, last in the column at the top right).

![Layers panel of the Flight Map: base map, overlay and opacity, then switches for what the map draws](./images/maps/layers.webp)

| Section         | What you set                                                                                                                |
| --------------- | --------------------------------------------------------------------------------------------------------------------------- |
| **Base map**    | The kind of map, its source, and one overlay with its opacity. **Globe** shows [the Earth as a globe](#show-the-earth-as-a-globe). |
| **On vehicle**  | The mission, geofence and rally points read from the vehicle.                                                               |
| **In MCS**, or **Editing** | The same three lists as you have them in MCS. It says **Editing** on the map where you edit them.            |
| **Elements**    | Survey areas, runways, ground stations and overlays. Only on a map where you edit.                                      |
| **On this map** | Track, heading, target bearing, the **Fly To Here point**, plugin drawings, the simulator's start, ADS-B traffic, the expected path, [Antenna LOS](/guide/ground-stations#check-the-antenna-s-line-of-sight) and [Leg comparison](#compare-the-lines-of-long-legs). Each map lists the ones it can draw. |

When your mission and the vehicle hold the same thing, it is drawn once and the map says **Mission matches
vehicle**. When they differ, both are drawn: the vehicle's as a solid line and yours dashed.

### Compare the mission with the vehicle

The box in the corner of the map compares the two when both are shown. On FLIGHT they are
from the start; on MISSION, turn on the lists under **On vehicle** in **Layers**. It works the same in the
3D view.

![The box on the Mission Map: Mission matches vehicle, and in amber that the vehicle's home is 220 m away and 15 m higher](./images/maps/plan-status.webp)

| The box says                                          | What it means                                                                                             |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **Mission matches vehicle**                              | The vehicle holds your lists                                                                              |
| **Mission differs from vehicle**                         | You haven't written your changes, or the vehicle holds something else                                     |
| **Home matches**                                      | The vehicle's home is within 10 m of yours, and 5 m in height                                        |
| **Vehicle home 220 m away, 15 m higher**              | Altitudes in the **Rel** frame are measured from the vehicle's home, so the route is that much higher too |
| **No vehicle home yet**                               | The vehicle hasn't set its home. It needs a GPS fix                                                       |
| **No vehicle home yet: heights from the mission's home** | The same: the vehicle's waypoints are drawn above your mission's home until it has its own                    |

The home line follows the vehicle. ArduPilot sets home again when it arms, so look at it once more after you
arm. To move your mission's home there, press **Use vehicle home** on MISSION.

::: warning
The vehicle flies the mission that is on the vehicle, not the one on your screen. If the map says the
two differ, press **Write** on MISSION before you rely on your changes.
:::

### Show the expected path

Turn on **Expected path** in Layers to see how a plane is likely to fly the mission: where it cuts or
overshoots turns, and how it joins and leaves loiters. It is a pink line over the mission. The Flight
Map uses the mission on the vehicle; the Mission Map uses yours and follows it as you edit.

![Flight Map with the expected path in pink, rounding the corners of the yellow mission](./images/maps/expected-path.webp)

It works for ArduPlane only, and needs the vehicle's parameters: if the switch is gray, point at it to
see why. **Too tight** on a loiter means the plane may not be able to turn in that circle. The switch is
the same one as in the [3D view](/guide/view-3d).

::: warning
**Expected path** assumes still air and a plane that does everything its parameters ask for. Don't use it to
judge clearance from terrain or obstacles.
:::

### Compare the lines of long legs

ArduPilot doesn't fly a long leg along the shortest way, and MCS
[draws the mission along the line it does fly](/guide/missions#the-line-a-long-leg-follows). **Leg comparison** in
Layers shows the difference, on legs of 1 km or more. It is off to begin with, and only on the flat map and the globe,
not in 3D. The Flight Map uses the mission on the vehicle; the Mission Map uses yours.

| Color  | Line                                            |
| ------ | ----------------------------------------------- |
| Green  | Plane                                           |
| Orange | Copter and Rover                                |
| Blue   | The great circle: the shortest way              |
| White  | A rhumb line: the same true course all along    |

Where lines are the same, they cover each other. The number on a leg is how far the vehicle type you plan for gets
from the great circle. Point at it for the other lines. With a PX4 vehicle connected there are no numbers, as the
colored lines are ArduPilot's.

### Choose a base map

1. Open **Layers**.
2. Pick the kind under **Map**.
3. Pick a **Source**, if there is more than one.

| Map                   | Source offered by default   | Coverage                                       |
| --------------------- | --------------------------- | ---------------------------------------------- |
| **Satellite**         | **Open (Sentinel-2, USGS)** | Worldwide, with sharper USGS imagery in the US |
| **Street map**        | **OpenStreetMap**           | Worldwide                                      |
| **Topographic**       | **USGS (US)**               | US; elsewhere it shows OpenStreetMap           |
| **FAA VFR Sectional** | **FAA**                     | US, from zoom level 8                          |

You can add your own tile servers in SETTINGS > **Online services**. Outside the US, that is the usual
way to get sharper imagery than Sentinel-2.

The line at the bottom of the map credits whoever made the data on screen. The providers ask for that
credit, so leave it in when you share a screenshot.

### Show the Earth as a globe

A flat map stretches the land toward the poles. Turn on **Globe** in Layers, under **Base map**, to see the
Earth from far away when you zoom out, with north up. Closer in, from about zoom level 14, the map is
flat as before.

The stars around the globe are the real ones: those behind the Earth at this moment, seen from above the
middle of the map. They follow your computer's clock and work offline too.

Missions, overlays, measuring and the other tools work the same on the globe. The map data ends near the
poles, at 85° of latitude, so you see only streaks of color there. Waypoints and everything else drawn on the map
still show in the right place. Each map has its own **Globe** switch,
and it is off to begin with. The 3D view doesn't have it.

### Google and Bing maps

Google and Bing are off when you install MCS, and are not in the menus. Google and Microsoft offer their
imagery to other programs only through paid services, and their terms don't allow a program like MCS to
download it the way their own maps do.

They appear as sources, with a **Hybrid** kind of map, in two cases:

- Your map folder already holds their tiles, for example from Mission Planner. MCS shows those tiles
  without downloading more.
- Someone turned their downloads on in SETTINGS > **Online services** and accepted a notice that says
  complying with the terms is their own responsibility. An organization can lock this off.

### Map data without a connection

MCS keeps the tiles you have looked at. If something on the map can't be downloaded now, a **cached
only** note at the bottom right names it; hover the note to see why. Before a day in the field, look over
the area at the zoom levels you will use. More in
[Online, offline and map data](/guide/online-offline).

#### Check what is on this PC

**Offline coverage** in Layers shows what this PC holds for working offline. It works on the flat Flight Map and
Mission Map, for the base map you have chosen.

- **Colors** show how far in you can zoom on tiles already downloaded: red for none, then orange and yellow, to
  dark blue for full detail. The scale at the bottom right gives the zoom levels.
- **A thick pink line** goes around the terrain on this PC. Larger squares without it say **No terrain data**.

![Offline coverage around Chicago: a blue area downloaded in detail within a red one with nothing, the scale of zoom levels, and a pink line around the terrain on this PC](./images/maps/offline-coverage.webp)

Point at a place to read its zoom level and whether its terrain is there. It doesn't cover overlays, such as the
sectional chart.

## Overlays

An overlay is laid over the base map. Pick one under **Overlay** in Layers and set how see-through it is
with **Opacity**. One shows at a time. Each map has its own choice.

### FAA sectional chart

**Sectional** lays the FAA VFR chart over any base map. It covers the US, from zoom level 8.

![FAA sectional chart of Chicago over the satellite map, with a note giving the chart's edition and last valid day](./images/maps/sectional.webp)

The note at the top left gives the edition and the last day it is valid. The FAA replaces charts every
56 days. If the note turns into **Caution: VFR chart is … out of date**, go online to load the current
edition.

::: warning
The chart doesn't show temporary flight restrictions or authorizations. Check those with the FAA or an
approved service before you fly.
:::

### Weather radar

| Overlay        | Coverage                                               | New frame            |
| -------------- | ------------------------------------------------------ | -------------------- |
| **IEM Radar**  | Continental US                                         | Every 5 minutes      |
| **NOAA Radar** | Continental US, Alaska, Hawaii, the Caribbean and Guam | Every 6 to 8 minutes |

![NOAA weather radar over the Midwest, with the age of the latest frame and the loop player at the top left](./images/maps/radar.webp)

Press play to loop the last hour, or drag the slider to one frame. Frames load newest first, and the loop
and the slider reach further back as each older frame arrives. Times are UTC (**Z**). The note above the
player gives the age of the latest frame and becomes a caution at 15 minutes.

While map tiles are loading, a small bar fills up in the box at the bottom right of the map.

::: warning Not a weather briefing
Radar is for situational awareness only. It is always minutes old, it shows precipitation rather than
wind, cloud or visibility, and a gap in coverage looks the same as clear sky. Get a proper briefing, and
don't use radar to pick a way between storms.
:::

### Terrain

**Terrain** colors the ground from the lowest point in view (purple) to the highest (red), from zoom level 9. The scale changes when you move the map, so the same color can mean a different height. It is not for
judging terrain clearance: use the [Mission Graph](/guide/graphs#mission-graph) for that.

### Your own shapes and files

To show a field boundary, airspace or a site plan, draw it or take it from a KML, GeoJSON, GPX or shapefile: see
[Overlays](/guide/overlays).

## Vehicle track

The track keeps the last 500 points. Choose from 50 to 20,000 beside **Track** in Layers; the oldest points
go first. A point is added for each meter or more the vehicle moves. **Clear track** empties it on every map.

## Measure a distance

1. Right-click the starting point and choose **Measure distance from here**.
2. Click each point along the way. Each leg shows its distance and bearing, and the end shows the total.
3. Double-click or press Enter to finish, or Esc to cancel.

![A two-leg measurement from the shore out over the lake, with each leg's distance and bearing and the total](./images/maps/measure.webp)

The line stays on the map until you right-click and choose **Clear measurement**.

::: warning
**Fly To Here** is in the same right-click menu. It sends the vehicle to that spot. See
[Actions and modes](/guide/actions).
:::

## Wind

The dial at the top right shows the autopilot's own estimate of the wind. The arrow points the way the wind
is **blowing**; under it are the speed and the direction it comes **from**. Hover it for the headwind and
crosswind on the present heading. The dial appears once the vehicle reports wind.

It is an estimate made at the vehicle's altitude, and can be wrong until the vehicle has flown for a while.

## ADS-B traffic

If your vehicle has an ADS-B receiver, the Flight Map shows the aircraft it hears. Hover one for its details.

![A simulated helicopter on the map with its callsign, type, altitude, speed, heading and distance](./images/maps/traffic.webp)

An aircraft turns red when it is within 2 nautical miles **and** 1,000 ft of your vehicle's altitude, or when
it sends an emergency code (7500, 7600 or 7700). Others are orange. Change these limits, the icons, the labels
and which aircraft show in SETTINGS > **ADS-B traffic**. An aircraft not heard for 30 seconds disappears.

The receiver is set up on the vehicle: see
[ADS-B receivers](https://ardupilot.org/plane/docs/common-ads-b-receiver.html) in ArduPilot's documentation.

::: warning
Many aircraft don't send ADS-B, and your receiver may not hear those that do. An empty map doesn't mean an
empty sky. Keep watching and listening, and give way to crewed aircraft.
:::

## 3D view

Press **3D**, first of the buttons under the zoom level, to see the terrain, the vehicle, its track and the
mission at their altitudes. Press it again to go back; you stay at the same place.

![3D view of the mission: the vehicle, its track and numbered waypoints on lines down to the ground](./images/maps/3d.webp)

| Button      | View                                                                                                                         |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------- |
| **Orbit**   | Around the vehicle. Drag to move, right-drag to turn, wheel to zoom on the mouse, double-click to orbit there.               |
| **Chase**   | From behind and above the vehicle.                                                                                           |
| **Cockpit** | From the vehicle, looking ahead, with the HUD over it if you want.                                                           |

In 3D, **Layers** also has a **Terrain** section. **Ground** switches between colors by elevation and the base
map, and **Exaggeration** makes hills look taller than they are: 3× to begin with, 1× for their true shape.
To plan in 3D, see [3D view](/guide/view-3d).

### Synthetic Vision

**Synthetic Vision** puts the terrain, as seen from the vehicle, behind the HUD. Right-click the **HUD** tab and pick it
under **Background**. To keep the plain HUD too, add another HUD first: each has its own background.

Click the **i** in the bottom left corner to see whose maps and terrain are shown; click it again to fold them away.

![Synthetic Vision: the HUD over 3D terrain, with the mission path ahead](./images/maps/synthetic-vision.webp)

::: warning
The 3D views draw stored terrain data, not what is there now. Trees, buildings, towers and wires can be missing.
Never use them to fly close to the ground or to avoid obstacles.
:::
