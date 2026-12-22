# Web planner

<!-- prettier-ignore -->
Plan missions, geofences and rally points in your browser, with nothing to install:
**[open the web planner](../plan/){target="_self"}**.

It is MCS's own PLAN screen, the same code as the latest release of the desktop app, with the same waypoint table,
map editing, locks, undo and files. What it can't do is talk to a vehicle: to read or write a
plan, or to fly it, use the [desktop app](/download).

## What it does

- **Missions, fences and rally points:** click the map to add items, drag them, and edit them
  in the table. Columns have fixed meanings, as in the desktop app.
- **Files:** **Load** opens a `.waypoints` file (Mission Planner's format). **Save** writes one;
  in Chrome and Edge you pick where, and in other browsers it is downloaded. Files move freely
  between the web planner, MCS and Mission Planner.
- **Load KML:** a `.kml` or `.kmz` from Google Earth as an inclusion or exclusion zone, or as a
  map overlay.
- **Maps:** the open sources (Sentinel-2 and USGS imagery, OpenStreetMap, USGS topo, the FAA VFR
  sectional). The ground height under the cursor comes from the open
  [Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) data set.
- **Units and theme:** **SETTINGS › General**, as in the desktop app.

Your plan and settings stay in this browser: nothing is sent anywhere. Save the plan to a file
to keep it or to move it to another computer.

## What needs the desktop app

Reading from and writing to a vehicle, the DATA, VEHICLE and SIMULATION screens, parameters,
Google and Bing maps, weather radar, the terrain overlay, your own tile servers and plugins.

## Run it yourself

The web planner is also a container image, published with each release. Run it on your own
network (it needs no internet itself; the browser still fetches the map tiles):

```sh
docker run --rm -p 8080:8080 ghcr.io/mat-map-lab/mcs-planner:latest
```

Then open `http://localhost:8080/`. The image holds only MCS's small web server, the planner
and their license texts.

## Plan in the browser, fly with MCS

1. Plan in the web planner and **Save** the `.waypoints` file.
2. In MCS, open **PLAN**, **Load file**, connect, and **Write** it to the vehicle.
