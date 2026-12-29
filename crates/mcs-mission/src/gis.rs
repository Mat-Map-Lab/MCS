//! Areas, lines and points from the files geographic information systems (GIS) write: GeoJSON and
//! shapefiles, read into the shapes a KML file gives. Google Earth's own files too: [`read`] takes any.
//!
//! Only positions in WGS 84 degrees are taken, which is what vehicles fly by. Others are refused by
//! name: read as degrees of WGS 84 they would put a survey somewhere else.
//!
//! Heights in these files are left out: neither format says what they are measured from in a way a
//! mission could use.

use std::cell::RefCell;
use std::path::Path;

use mcs_util::zip;

use crate::convert::Format;
use crate::kml::{self, LatLon, Shape};

mod geojson;
mod shapefile;

/// Every polygon, line and point in a file of a format that has shapes ([`Format::has_shapes`]).
/// `prj`: what is in the .prj file beside a .shp (the caller reads files: this crate does no I/O).
pub fn read(format: Format, bytes: &[u8], prj: Option<&str>) -> Result<Vec<Shape>, String> {
    let shapes = match format {
        Format::GeoJson => geojson::parse(&String::from_utf8_lossy(bytes))?,
        Format::Shapefile if bytes.starts_with(b"PK\x03\x04") => zipped(bytes)?,
        Format::Shapefile => shapefile::parse(bytes, prj)?,
        _ => kml::parse_bytes(bytes)?,
    };
    if shapes.is_empty() {
        return Err("no polygons, lines or points in it".into());
    }
    Ok(shapes)
}

/// Every shapefile in a zip, each with the .prj of its name.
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
    for name in names.iter().filter(|n| is(n, "shp")) {
        any = true;
        let of = |n: &str| zip::read_entry(bytes, |e| e == n).map(|e| e.map(|e| e.1).unwrap_or_default());
        let stem = Path::new(name).with_extension("");
        let prj = names.iter().find(|n| is(n, "prj") && Path::new(n).with_extension("") == stem);
        let prj = prj.map(|n| of(n)).transpose()?.map(|b| String::from_utf8_lossy(&b).into_owned());
        shapes.extend(shapefile::parse(&of(name)?, prj.as_deref()).map_err(|e| format!("{name}: {e}"))?);
    }
    if any {
        Ok(shapes)
    } else {
        Err("no shapefile (.shp) in this zip file".into())
    }
}

/// Why positions in another coordinate system aren't taken, and what to do.
fn elsewhere(system: &str) -> String {
    format!("its positions are in {system}, not in WGS 84 latitude and longitude: save it as EPSG:4326 (WGS 84) in your GIS program, then import that")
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
        assert_eq!(read(Format::GeoJson, dot, None).unwrap().len(), 1);
        let none = read(Format::GeoJson, br#"{"type":"FeatureCollection","features":[]}"#, None);
        assert!(none.unwrap_err().contains("no polygons"));
        // The .shp is found in its zip; without its .prj it is refused by name.
        let mut shp = vec![0; 100];
        shp[..4].copy_from_slice(&9994i32.to_be_bytes());
        let e = read(Format::Shapefile, &zip::build("land/field.shp", &shp), None).unwrap_err();
        assert!(e.contains("land/field.shp") && e.contains(".prj"), "{e}");
        assert!(read(Format::Shapefile, &zip::build("a.txt", b"x"), None).unwrap_err().contains("no shapefile"));
    }
}
