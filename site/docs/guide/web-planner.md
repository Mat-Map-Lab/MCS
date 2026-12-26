---
description: Plan missions, fences and rally points in your browser, with nothing to install.
---

# Web planner

<!-- prettier-ignore -->
Plan missions, geofences and rally points in your browser, with nothing to install:
**[open the web planner](../plan/){target="_self"}**.

It is MCS's own MISSION screen, the same code as the latest release of the desktop app, with the same waypoint table,
map editing, locks, undo and files. What it can't do is talk to a vehicle: to read or write a
plan, or to fly it, use the [desktop app](/download).

## What it does

- **Missions, fences and rally points:** click the map to add items, drag them, and edit them
  in the table. Columns have fixed meanings, as in the desktop app. See [Missions](/guide/missions) and
  [Fence and rally points](/guide/fence-rally).
- **Files:** **Save** keeps the whole plan (mission, fence and rally points) in a `.mission` file, MCS's
  own format. The browser downloads it. **Load** opens
  `.mission` files, Mission Planner's `.waypoints` files and QGroundControl's `.plan` files.
  **Export** writes files for other programs.
- **Load KML:** a `.kml` or `.kmz` from Google Earth as an inclusion or exclusion zone, or as a
  map overlay.
- **Maps:** the open sources (Sentinel-2 and USGS imagery, OpenStreetMap, USGS topo, the FAA VFR
  sectional). The ground height under the cursor comes from the open
  [Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) data set.
- **3D view, terrain colors and Antenna LOS**, as in the desktop app.
- **Units and theme:** **SETTINGS › General**, as in the desktop app.

Your plan and settings stay in this browser. The map and terrain providers see which areas you look at. Save the plan to a file
to keep it or to move it to another computer.

## What needs the desktop app

Reading from and writing to a vehicle, the FLIGHT, REVIEW, SIMULATE and VEHICLE screens, parameters,
Google and Bing maps, weather radar, your own tile servers, profiles and [plugins](/guide/plugins).

The planner isn't laid out for phones. On one it says so first, and you can go on anyway.

## Run it yourself

The web planner is also a container image, published with each release. Run it on your own
network (it needs no internet itself; the browser still fetches the map tiles):

```sh
docker run --rm -p 8080:8080 ghcr.io/mat-map-lab/mcs-planner:latest
```

Then open `http://localhost:8080/`. The image holds only MCS's small web server, the planner
and their license texts.

## Plan in the browser, fly with MCS

1. Plan in the web planner and **Save** the `.mission` file.
2. In MCS, open **MISSION** and **Load** the file.
3. [Connect](/guide/connections) and **Write** the mission to the vehicle. Fence and rally points are written
   separately, each from its own list.
