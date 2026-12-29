---
description: Draw field boundaries, airspace or a site plan from a KML, GPX, GeoJSON or shapefile on MCS's maps.
---

# Overlays

An overlay draws the shapes of a file on the maps, such as a field boundary, airspace or a site plan. It can
be a `.kml` or `.kmz` file from Google Earth, or a
[GeoJSON, shapefile or `.gpx` file](/guide/surveys#areas-from-a-gis-program). It's only for reference: it is never sent to the vehicle, and nothing stops the vehicle
from crossing its lines. To keep the vehicle inside an area, make it a [fence](/guide/fence-rally).

## Add an overlay

1. On **MISSION**, choose **+ Add** > **Overlay from a file…** in the **Elements** panel, and pick the file.
2. A window shows what is in it. Leave the polygons, lines and points you want to see on **Overlay**.
3. Press **Import**.

![The Import into the mission window for a KML file with a polygon, a line and a point, each set to Overlay](./images/overlays/import.webp)

The shapes show on the Flight Map too. They are saved in the `.mission` file.

The same window can turn polygons into fence areas or surveys instead: see
[Import a KML file](/guide/fence-rally#import-a-kml-file).

## Change it

Click the overlay in **Elements**.

![An overlay on the Mission Map: a field boundary, a road and a point in light blue, with its settings in Elements](./images/overlays/map.webp)

| Setting or button        | What it does                                                                                   |
| ------------------------ | ---------------------------------------------------------------------------------------------- |
| **Name**, **Color**      | Its name in the list, and the color of its lines                                               |
| **Contents**, **File**   | How many polygons, lines and points it has, and the file it came from                          |
| **Zoom**                 | Zooms the maps to it                                                                           |
| **New survey from it…**  | Starts a [survey](/guide/surveys) from one of its polygons or lines. It's a copy: changing one doesn't change the other |

## Hide or delete it

- The eye on its row in **Elements** hides that overlay on every map.
- **Overlays** in Layers hides them all on the Mission Map or in the 3D view. The 2D Flight Map doesn't have
  that switch.
- **✕** on its row deletes it from the mission, not the file. Undo brings it back.
