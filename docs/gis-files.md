# Areas from GIS files: what MCS reads, and why

For whoever changes it next. What a pilot needs is in the guide (`site/docs/guide/surveys.md`). Code:
`crates/mcs-mission/src/gis.rs` (reading), `crates/mcs-planner/src/plan/import.rs` (what becomes of the shapes).

**The scope:** MCS draws the waypoints. The area to survey usually comes out of a GIS program, so MCS reads
it from there. Showing GIS layers for their own sake and keeping records of a flight don't belong here.

| Format | Read by | Source |
|---|---|---|
| GeoJSON | every kind of shape; a feature's `name` | RFC 7946 [1] |
| Shapefile, alone with its .prj or in a .zip | points, lines and polygons, also with Z and M; not the names, which are in the .dbf | ESRI's description [2] |

- **Only WGS 84 latitude and longitude.** Anything else is refused by name, with what to do: save it as
  EPSG:4326. Degrees of another datum look the same and are off by meters to hundreds of meters, so a
  shapefile without a .prj is refused too.
- Heights are left out: a mission couldn't tell what they are measured from.
- **Surveys** in the import window makes a survey of each polygon and line, 50 at most. A survey has no
  holes: it flies over them, and the message after the import says how many.

## Not done

- **UTM and other projections.** Common in GIS files. The math for UTM is in `crates/mcs-geo/src/utm.rs`.
- **Names in a shapefile**, from its .dbf.

## Sources

Read on 2026-12-28.

1. RFC 7946, The GeoJSON Format: <https://www.rfc-editor.org/rfc/rfc7946>
2. ESRI Shapefile Technical Description, July 1998: <https://www.esri.com/content/dam/esrisites/sitecore-archive/Files/Pdfs/library/whitepapers/pdfs/shapefile.pdf>

No program's code was read for this.
