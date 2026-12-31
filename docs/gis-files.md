# Areas from GIS files: what MCS reads, and why

For whoever changes it next. What a pilot needs is in the guide (`site/docs/guide/surveys.md`). Code:
`crates/mcs-mission/src/gis.rs` (reading), `crates/mcs-planner/src/plan/import.rs` (what becomes of the shapes).

**The scope:** MCS draws the waypoints. The area to survey usually comes out of a GIS program, so MCS reads
it from there. Showing GIS layers for their own sake and keeping records of a flight don't belong here.

| Format | Read by | Source |
|---|---|---|
| GeoJSON | every kind of shape; a feature's name | RFC 7946 [1]; the older format's `crs` [3] |
| Shapefile, with its .prj and .dbf beside it or in a .zip | points, lines and polygons, also with Z and M; their names, from the .dbf | ESRI's description [2]; the .dbf [4] |
| GPX 1.0 and 1.1 | waypoints, routes and tracks; their names | the schemas [5] |

- **Only WGS 84**, as latitude and longitude or as UTM (EPSG:32601 to 32660 and 32701 to 32760 [6]).
  Anything else is refused by name, with what to do: save it as EPSG:4326.
  Degrees of another datum look the same and are off by meters to hundreds of meters, so a
  shapefile without a .prj is refused too.
- **A .prj is known by its numbers, not its name**: the datum, the meridian, the scale, the false origin and
  the unit. A system can be called UTM and be in feet or on another datum.
- A position that can't be in the UTM zone the file names is refused: degrees read as meters would land near
  the equator.
- **Names** come from the field called `name`, else the first that ends so (`FARM_NAME`), in capitals or not.
  A .dbf goes with the shapes by order alone, so one with another number of records gives no names, and so
  does a damaged one: an area without a name can still be flown.
- Letters in a .dbf are read as UTF-8, or as Windows 1252 where the file says so. Others give no name. The .cpg
  file some programs add isn't read: no description of it was found.
- **Each segment of a GPX track is a line of its own.** A new one begins where reception was lost, and nothing
  says how it went on from there.
- **A survey along a line of more than 300 points** (a recorded track) starts with fewer: first those within
  2 m of the line go, then more until 300 are left. Each pass has a waypoint for every point, so the 2,000
  waypoints a survey can have would soon be used up. An overlay keeps all of them.
- **Shapes can be drawn and changed too** (`crates/mcs-planner/src/plan/drawn.rs`), in any overlay that isn't hidden or locked. That is in
  scope because a survey or a fence can be made from one. Colors for each shape, labels and measuring aren't.
- **An overlay holds only what KML and GeoJSON can**: polygons, lines and points, so the two stay interchangeable.
  **File > Export** to `.kml` and `.geojson` writes them, with the mission, fence and rally points, from one list
  (`layers` in `crates/mcs-mission/src/kml.rs`). In a `.kml` each overlay is a folder, and its shapes
  read back with the same corners and heights, but all into one overlay, without their colors. In a
  `.geojson` each shape has a `layer`; rings go round as RFC 7946, 3.1.6 says, so corners may come back in the other
  order. It has no colors, and no heights: they would be above the ellipsoid (4), and ours are above the sea or
  the ground. Shapes across the 180th meridian aren't cut there, as 3.1.9 asks.
  No circles: neither format has them (GeoJSON: RFC 7946, 1.4). Other programs write one as a polygon of many
  corners, which is read as that.
- **Simplify** (`src/mission/simplify_ui.rs`) is for overlays and surveys, not for fences: leaving out a corner can
  move an edge outward, past what the vehicle must stay inside. It would need a version that only shrinks an
  inclusion zone and only grows an exclusion zone.
- Heights are left out: a mission couldn't tell what they are measured from.
- **Surveys** in the import window makes a survey of each polygon and line, 50 at most. A survey has no
  holes: it flies over them, and the message after the import says how many.

## Not done

- **Other datums and projections** (NAD 83, State Plane, national grids). Each datum needs its own shift to WGS 84.
- **GeoPackage** (`.gpkg`), what QGIS saves by default. It is a SQLite database, so it would need a new dependency.

## Sources

Read on 2026-12-28 and 2026-12-29.

1. RFC 7946, The GeoJSON Format: <https://www.rfc-editor.org/rfc/rfc7946>
2. ESRI Shapefile Technical Description, July 1998: <https://www.esri.com/content/dam/esrisites/sitecore-archive/Files/Pdfs/library/whitepapers/pdfs/shapefile.pdf>
3. The GeoJSON Format Specification, 2008, section 3 (obsolete, still written): <https://geojson.org/geojson-spec.html>
4. Xbase file format, .dbf: <https://www.clicketyclick.dk/databases/xbase/format/dbf.html>
5. GPX 1.1: <https://www.topografix.com/GPX/1/1/>, 1.0: <https://www.topografix.com/GPX/1/0/gpx.xsd>
6. EPSG's list, with each system's .prj text: <https://epsg.io/32616>

No program's code was read for this.
