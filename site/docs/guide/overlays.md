---
description: Draw field boundaries, airspace or a site plan on MCS's maps, from a KML, GPX, GeoJSON or shapefile or your own drawing.
---

# Overlays

An overlay shows shapes on the maps, such as a field boundary, airspace or a site plan. Draw them yourself, or take
them from a file. That can be a `.kml` or `.kmz` file from Google Earth, or a
[GeoJSON, shapefile or `.gpx` file](/guide/surveys#areas-from-a-gis-program).

An overlay is only for reference: it is never sent to the vehicle, and nothing stops the vehicle from crossing its
lines. To keep the vehicle inside an area, make it a [fence](/guide/fence-rally).

## Add an overlay from a file

1. On **MISSION**, choose **+ Add** > **Overlay from a file…** in the **Elements** panel, and pick the file.
2. A window shows what is in it. Leave the polygons, lines and points you want to see on **Overlay**.
3. Press **Import**.

![The Import into the mission window for a KML file with a polygon, a line and a point, each set to Overlay](./images/overlays/import.webp)

The shapes show on the Flight Map too. They are saved in the `.mission` file.

The same window can turn polygons into fence areas, and polygons and lines into surveys, instead: see
[Import a KML file](/guide/fence-rally#import-a-kml-file).

## Draw one

1. On the Mission Map, choose **Overlay area** or **Overlay line** in the tools: the arrow on **Overlay** shows them.
2. Click the map for each corner, then press **Finish** (or Esc). **Overlay point** needs one click.

Shapes go into the overlay that is selected in **Elements**, also one from a file. If none is selected, or that one is
hidden or locked, MCS makes a new one. The same tools are under **+ Add** in **Elements** and under **Overlay** in the
map's right-click menu.

## Change a shape

Click a shape on the map, or in the overlay's list in **Elements**. Its settings show below the list.

- **Name** is what the list and exported files call it.
- Drag a corner to move it. The **+** on an edge adds one. Right-click a corner to delete it.
- **Add corners** goes on where the shape ends.
- **Simplify…** leaves out corners the shape can do without. The slider sets how far its lines may move, and the maps show
  the result. **Done** keeps it, **Cancel** puts everything back.
- **New survey**, **Inclusion fence** and **Exclusion fence** make one from the shape. It's a copy: changing one doesn't
  change the other.
- **Delete shape** takes it out of the overlay. Undo brings it back.

::: warning
**Simplify…** can move an edge outward. If you make a fence from a simplified shape, check that it still keeps the
vehicle where it must stay.
:::

A shape of more than 500 corners can only be moved on the map once it is simplified. In 3D, shapes above the ground
can't be dragged: use the 2D map.

## Use it in another program

Export the mission as `.kml` or `.geojson` ([File menu](/guide/missions#save-open-and-import-files)). The overlays are
in it, beside the waypoints, fence and rally points.

- In a `.kml`, each overlay is a folder, with its shapes, heights and color.
- In a `.geojson`, each shape says in `layer` which overlay it is from. Heights and colors aren't in it.

## Change the overlay

Click the overlay in **Elements**.

![An overlay on the Mission Map: a field boundary, a road and a point in light blue, with its settings and the list of its shapes in Elements](./images/overlays/map.webp)

| Setting or button        | What it does                                                                                   |
| ------------------------ | ---------------------------------------------------------------------------------------------- |
| **Name**, **Color**      | Its name in the list, and the color of its lines                                               |
| **Contents**, **File**   | How many polygons, lines and points it has, and the file it came from                          |
| **Zoom**                 | Zooms the maps to it                                                                           |
| **New survey from it…**  | Starts a [survey](/guide/surveys) from one of its polygons or lines. It's a copy: changing one doesn't change the other |

## Hide, lock or delete it

- The eye on its row in **Elements** hides that overlay on every map.
- **Overlays** in Layers hides them all on the Mission Map or in the 3D view. The 2D Flight Map doesn't have
  that switch.
- The padlock on its row keeps its shapes from being moved, changed or deleted on the maps. You can still make a survey
  or a fence from one, and change them in **Elements**. New shapes you draw go into another overlay.
- **✕** on its row deletes it from the mission, not the file. Undo brings it back.
