# Surveys for maps made of photos: what MCS does, and why

For whoever changes it next. What a pilot needs is in the guide (`site/docs/guide/surveys.md`).

**The scope:** MCS draws the waypoints. A feature belongs here if it makes or changes the path that is
flown. Making the map from the photos, showing GIS layers and keeping records of a flight don't.

## How crews plan such a flight

They start from the ground resolution the map needs (GSD: how much ground one pixel covers) and how much
the photos must overlap, so that software can match them. From these and the camera come the height, the
distance between lines and the distance between photos. The area usually comes out of a GIS program.

So MCS has two pieces: **From camera** in a survey's settings, and areas from GIS files.

## From camera (`crates/mcs-planner/src/photos.rs`, `src/mission/camera_ui.rs`)

| What | How | Source |
|---|---|---|
| Height | image width (px) × GSD × focal length / sensor width | Pix4D [1], with its example as a test: 5 cm, 162.07 m |
| Distance between photos | what a photo covers in the flight direction × (1 − front overlap) | Pix4D [2], with its example as a test: 200 m, 75 %, 50 m |
| Distance between lines | what a photo covers across it × (1 − side overlap) | ours: the same rule, sideways. Pix4D's pages give no formula for it |
| Landscape or portrait | which side of the image lies across the flight direction | QGroundControl's setting [4]; Pix4D [2] calls across "the usual case" |
| Overlap to begin with | 75 % front, 60 % side; the tooltips name 85 % over forest | Pix4D [3] |

**Ground that isn't flat.** QGroundControl's guide [4] says it: the ground is taken as flat, and where it is
higher, the photos overlap less. MCS has the terrain, so it does better:

- the altitude comes from the **lowest** ground in the area, which is seen the coarsest;
- the spacing and the photo distance come from the **highest**, where a photo covers the least.

The resolution and the overlap asked for then hold everywhere, for more lines and photos than flat ground
needs. This is our decision, not a rule from a book. The heights are looked up every 30 m, or 100 times
across a larger area, so a sharp peak between two of them can be missed. Trees and buildings may be in
the terrain data or not.

- With altitudes above the ground (**Terrain**), the vehicle follows it, and the ground is taken as flat.
  ArduPilot's page [5] advises that for flights at 60 m or more, as the terrain data is only good to about 10 m.
- Without terrain data, or without a home, altitudes above home take the ground as flat at home's height,
  and the settings say so. Altitudes above mean sea level can't be worked out then.

**What is kept.** The camera and the overlap are the user's settings (`plan.camera`, `plan.photoOverlap`).
The survey gets three numbers it always had, altitude, spacing and **Camera every**, and only when the
button is pressed. The `.mission` format is unchanged, and any MCS or other program flies the result.

**For patterns with lines or rings side by side:** Lines, Crosshatch, Concentric and Spiral. A zigzag's
legs aren't parallel, so its overlap changes along each leg.

## Areas from GIS files (`crates/mcs-mission/src/gis.rs`)

| Format | Read by | Source |
|---|---|---|
| GeoJSON | every kind of shape; a feature's `name` | RFC 7946 [6] |
| Shapefile, alone with its .prj or in a .zip | points, lines and polygons, also with Z and M; not the names, which are in the .dbf | ESRI's description [7] |

- **Only WGS 84 latitude and longitude.** Anything else is refused by name, with what to do: save it as
  EPSG:4326. Degrees of another datum look the same and are off by meters to hundreds of meters, so a
  shapefile without a .prj is refused too.
- Heights are left out: a mission couldn't tell what they are measured from.
- **Surveys** in the import window makes a survey of each polygon and line, 50 at most. A survey has no
  holes: it flies over them, and the message after the import says how many.

## Not done

- **UTM and other projections.** Common in GIS files. MCS has UTM for typed positions
  (`crates/ui/mcs-ui/src/coords.rs`), in a crate this one can't use.
- **A list of cameras.** Each one's numbers would need a source.
- **Whether the camera keeps up.** Pix4D [2]: the time between photos is their distance / the speed over the
  ground. MCS doesn't know the camera's shortest interval.
- **Photos past the edge of the area**, so that its edge is in as many as its middle. **Overshoot**
  lengthens the lines; no source read says how far.
- **Not flown yet**, nor in a simulator.

## Sources

Read on 2026-12-28.

1. Pix4D, computing the flight height for a given GSD: <https://support.pix4d.com/hc/en-us/articles/202557469>
2. Pix4D, computing the image rate for a given frontal overlap: <https://support.pix4d.com/hc/en-us/articles/202557479>
3. Pix4D, selecting the image acquisition plan type: <https://support.pix4d.com/hc/en-us/articles/202557459>
4. QGroundControl's guide, Survey: <https://docs.qgroundcontrol.com/master/en/qgc-user-guide/plan_view/pattern_survey.html>
5. ArduPilot, Terrain Following: <https://ardupilot.org/copter/docs/terrain-following.html>
6. RFC 7946, The GeoJSON Format: <https://www.rfc-editor.org/rfc/rfc7946>
7. ESRI Shapefile Technical Description, July 1998: <https://www.esri.com/content/dam/esrisites/sitecore-archive/Files/Pdfs/library/whitepapers/pdfs/shapefile.pdf>

ArduPilot's page on Mission Planner's Survey (Grid) says that it takes the camera and the overlap and
works out the photo distance, but not how:
<https://ardupilot.org/copter/docs/common-camera-control-and-auto-missions-in-mission-planner.html>.
No program's code was read for this.
