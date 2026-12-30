//! Areas, lines and points from the files geographic information systems (GIS) write, GeoJSON and
//! shapefiles, and GPS receivers' GPX, read into the shapes a KML file gives. Google Earth's own files
//! too: [`read`] takes any.
//!
//! Only positions on WGS 84 are taken, which is what vehicles fly by: in degrees, or in UTM. Others are
//! refused by name: read as WGS 84 they would put a survey somewhere else.
//!
//! Heights in these files are left out: neither format says what they are measured from in a way a
//! mission could use.

use std::cell::{Cell, RefCell};
use std::path::Path;

use mcs_geo::{utm, wrap180};
use mcs_util::zip;

use crate::convert::Format;
use crate::kml::{self, LatLon, Shape};

mod dbf;
mod geojson;
mod gpx;
mod shapefile;
mod wkt;

/// What is beside a .shp, under its name (the caller reads files: this crate does no I/O).
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// The coordinate system.
    pub prj: Option<String>,
    /// The names.
    pub dbf: Option<Vec<u8>>,
}

impl Beside {
    /// `get`: the file with that ending; None: there is none. Asked for in small letters, then in capitals,
    /// which are another file on Linux.
    pub fn read(get: impl Fn(&str) -> Option<Vec<u8>>) -> Self {
        let get = |ending: &str| get(ending).or_else(|| get(&ending.to_ascii_uppercase()));
        Self {
            prj: get("prj").map(|b| String::from_utf8_lossy(&b).into_owned()),
            dbf: get("dbf"),
        }
    }
}

/// How positions are measured, all on WGS 84.
#[derive(Clone, Copy, PartialEq, Debug)]
enum System {
    /// Longitude and latitude.
    Degrees,
    /// Meters east and north, with UTM's false origins.
    Utm { zone: u32, north: bool },
}

impl System {
    /// EPSG:32601 to 32660 are the zones north of the equator, 32701 to 32760 south of it
    /// (<https://epsg.io/32601>, <https://epsg.io/32760>).
    fn of_epsg(code: u32) -> Option<Self> {
        match code {
            4326 => Some(Self::Degrees),
            32601..=32660 => Some(Self::Utm {
                zone: code - 32600,
                north: true,
            }),
            32701..=32760 => Some(Self::Utm {
                zone: code - 32700,
                north: false,
            }),
            _ => None,
        }
    }

    /// A position from x and y; Err: it can't be one.
    fn place(self, x: f64, y: f64) -> Result<LatLon, String> {
        let Self::Utm { zone, north } = self else { return degrees(x, y) };
        // The next zones are taken too, for files over the edge of one. From the equator, m: 80° south
        // is 8 881 586, 84° north 9 328 094.
        let up = if north { y } else { y - 10_000_000.0 };
        let near = (0.0..=1_000_000.0).contains(&x) && (-8.9e6..=9.4e6).contains(&up);
        if !near || (x <= 180.0 && y.abs() <= 90.0) {
            return Err(format!(
                "a position isn't in UTM zone {zone}, which the file says it is in: save it as EPSG:4326 (WGS 84) in your GIS program, then import that"
            ));
        }
        let (lat, lon) = utm::from_utm(zone, north, x, y);
        degrees(wrap180(lon), lat)
    }
}

/// How likely a field is to be what a shape goes by, the least first; None: it isn't.
fn name_rank(field: &str) -> Option<u8> {
    let field = field.trim().to_ascii_lowercase();
    if field == "name" { Some(0) } else { field.ends_with("name").then_some(1) }
}

/// The plan as a `.geojson` file, and what it couldn't hold.
pub(crate) fn write_geojson(plan: &crate::missionfile::PlanFile) -> (String, Vec<String>) {
    geojson::write(plan)
}

/// Every polygon, line and point in a file of a format that has shapes ([`Format::has_shapes`]).
pub fn read(format: Format, bytes: &[u8], beside: &Beside) -> Result<Vec<Shape>, String> {
    let shapes = match format {
        Format::GeoJson => geojson::parse(&String::from_utf8_lossy(bytes))?,
        Format::Shapefile if bytes.starts_with(b"PK\x03\x04") => zipped(bytes)?,
        Format::Shapefile => shapefile::parse(bytes, beside)?,
        Format::Gpx => gpx::parse(&String::from_utf8_lossy(bytes))?,
        _ => kml::parse_bytes(bytes)?,
    };
    if shapes.is_empty() {
        return Err("no polygons, lines or points in it".into());
    }
    Ok(shapes)
}

/// Every shapefile in a zip, each with the files of its name.
fn zipped(bytes: &[u8]) -> Result<Vec<Shape>, String> {
    let names = RefCell::new(Vec::new());
    zip::read_entry(bytes, |n| {
        names.borrow_mut().push(n.to_string());
        false
    })?;
    let names = names.into_inner();
    // macOS adds "__MACOSX/._field.shp", which is no shapefile.
    let is = |n: &str, ending: &str| Path::new(n).extension().is_some_and(|e| e.eq_ignore_ascii_case(ending)) && !n.starts_with("__MACOSX");
    let mut shapes = Vec::new();
    let mut any = false;
    // For all of them together.
    let left = Cell::new(zip::MOST);
    for name in names.iter().filter(|n| is(n, "shp")) {
        any = true;
        let of = |n: &str| {
            let of = zip::read_entry_within(bytes, left.get(), |e| e == n)?.map(|e| e.1).unwrap_or_default();
            left.set(left.get() - of.len());
            Ok::<_, String>(of)
        };
        let stem = Path::new(name).with_extension("");
        let beside = Beside::read(|ending| {
            let n = names.iter().find(|n| is(n, ending) && Path::new(n).with_extension("") == stem)?;
            of(n).ok()
        });
        shapes.extend(shapefile::parse(&of(name)?, &beside).map_err(|e| format!("{name}: {e}"))?);
    }
    if any {
        Ok(shapes)
    } else {
        Err("no shapefile (.shp) in this zip file".into())
    }
}

/// Why positions in another coordinate system aren't taken, and what to do.
fn elsewhere(system: &str) -> String {
    format!(
        "its positions are in {system}, not on WGS 84 (latitude and longitude, or UTM): save it as EPSG:4326 (WGS 84) in your GIS program, then import that"
    )
}

/// A position from x and y; Err: not degrees.
fn degrees(x: f64, y: f64) -> Result<LatLon, String> {
    if (-180.0..=180.0).contains(&x) && (-90.0..=90.0).contains(&y) {
        Ok([y, x])
    } else {
        Err(elsewhere("another coordinate system"))
    }
}

/// A closed ring without its last point, the first again; None: no area.
fn open(mut ring: Vec<LatLon>) -> Option<Vec<LatLon>> {
    ring.dedup();
    while ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    (ring.len() >= 3).then_some(ring)
}

fn polygon(name: &str, outer: Vec<LatLon>, holes: Vec<Vec<LatLon>>) -> Shape {
    Shape::Polygon {
        name: name.into(),
        outer,
        holes,
        outer_alts: Vec::new(),
        hole_alts: Vec::new(),
        altitude_mode: Default::default(),
    }
}

/// None: no line.
fn line(name: &str, mut points: Vec<LatLon>) -> Option<Shape> {
    points.dedup();
    (points.len() >= 2).then(|| Shape::Line {
        name: name.into(),
        points,
        alts: Vec::new(),
        altitude_mode: Default::default(),
    })
}

fn point(name: &str, [lat, lon]: LatLon) -> Shape {
    Shape::Point {
        name: name.into(),
        lat,
        lon,
        alt: 0.0,
        altitude_mode: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_by_its_format() {
        let dot = br#"{"type":"Point","coordinates":[1,2]}"#;
        assert_eq!(read(Format::GeoJson, dot, &Beside::default()).unwrap().len(), 1);
        let none = read(Format::GeoJson, br#"{"type":"FeatureCollection","features":[]}"#, &Beside::default());
        assert!(none.unwrap_err().contains("no polygons"));
        // The .shp is found in its zip; without its .prj it is refused by name.
        let mut shp = vec![0; 100];
        shp[..4].copy_from_slice(&9994i32.to_be_bytes());
        let e = read(Format::Shapefile, &zip::build("land/field.shp", &shp), &Beside::default()).unwrap_err();
        let gpx = br#"<gpx><wpt lat="1" lon="2"/></gpx>"#;
        assert_eq!(read(Format::Gpx, gpx, &Beside::default()).unwrap().len(), 1);
        assert!(e.contains("land/field.shp") && e.contains(".prj"), "{e}");
        assert!(
            read(Format::Shapefile, &zip::build("a.txt", b"x"), &Beside::default())
                .unwrap_err()
                .contains("no shapefile")
        );
    }

    #[test]
    fn files_beside_are_found_in_capitals_too() {
        let there = |ending: &str| ["PRJ", "dbf"].contains(&ending).then(|| ending.as_bytes().to_vec());
        let b = Beside::read(there);
        assert_eq!((b.prj.as_deref(), b.dbf.as_deref()), (Some("PRJ"), Some(&b"dbf"[..])));
    }

    #[test]
    fn utm_lands_where_it_should() {
        // The Opera House in Sydney, and Chicago (the values `mcs_geo::utm` is tested with).
        let south = System::of_epsg(32756).unwrap().place(334_900.57, 6_252_288.753).unwrap();
        assert!((south[0] + 33.8568).abs() < 1e-6 && (south[1] - 151.2153).abs() < 1e-6, "{south:?}");
        let north = System::of_epsg(32616).unwrap();
        let p = north.place(449_494.589, 4_634_344.729).unwrap();
        assert!((p[0] - 41.8594).abs() < 1e-6 && (p[1] + 87.6085).abs() < 1e-6, "{p:?}");
        // Just past the zone's edge at 180° it goes on, on the other side.
        let past = System::of_epsg(32601).unwrap().place(150_000.0, 1000.0).unwrap();
        assert!(past[1] > 179.0, "{past:?}");
        // Degrees in a file that says UTM, the wrong zone or half: refused, not put on the equator.
        for (x, y) in [(10.0, 50.0), (-87.6, 41.8), (2_000_000.0, 4e6), (5e5, 1.2e7), (f64::NAN, 1.0)] {
            assert!(north.place(x, y).is_err(), "{x} {y}");
        }
        assert!([32600, 32661, 32700, 32761, 3857, 26916].iter().all(|c| System::of_epsg(*c).is_none()));
    }
}
