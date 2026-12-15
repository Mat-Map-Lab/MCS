//! Shapes from Google Earth `.kml` / `.kmz` files, for importing geofences (polygons) and
//! points, and for the map overlays (drawn at their altitudes on the 3D Flight Map). A `.kmz` is
//! a zip holding a `.kml` (usually `doc.kml`).
//!
//! Altitudes follow the KML reference (https://developers.google.com/kml/documentation/altitudemode):
//! `clampToGround` (the default when no mode is given) ignores the altitude and follows the terrain;
//! `relativeToGround` measures it from the ground below each point; `absolute` from sea level.
//! `gx:altitudeMode` adds `clampToSeaFloor` / `relativeToSeaFloor`, which on land act as
//! `clampToGround` / `relativeToGround` (https://developers.google.com/kml/documentation/kmlreference#gxaltitudemode);
//! MCS has no sea floor heights, so it reads them as those two everywhere.

use serde::Serialize;

/// A position as (latitude, longitude) in degrees.
pub type LatLon = [f64; 2];

/// How a shape's altitudes are measured (KML `altitudeMode`, see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum AltitudeMode {
    /// On the ground, following the terrain; the altitudes are ignored.
    #[default]
    ClampToGround,
    /// Meters above the ground below each point.
    RelativeToGround,
    /// Meters above sea level.
    Absolute,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Shape {
    /// A closed area. The closing point (repeat of the first) is removed. `outer_alts`: the outer
    /// ring's altitudes (m), one per point.
    #[serde(rename_all = "camelCase")]
    Polygon { name: String, outer: Vec<LatLon>, holes: Vec<Vec<LatLon>>, outer_alts: Vec<f64>, altitude_mode: AltitudeMode },
    /// `alts`: the altitudes (m), one per point.
    #[serde(rename_all = "camelCase")]
    Line { name: String, points: Vec<LatLon>, alts: Vec<f64>, altitude_mode: AltitudeMode },
    #[serde(rename_all = "camelCase")]
    Point { name: String, lat: f64, lon: f64, alt: f64, altitude_mode: AltitudeMode },
}

/// Every polygon, line and point in the contents of a `.kml` or `.kmz` file (the caller reads
/// the file: this crate does no I/O).
pub fn parse_bytes(bytes: &[u8]) -> Result<Vec<Shape>, String> {
    let text = if bytes.starts_with(b"PK\x03\x04") {
        kml_from_zip(bytes)?
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    parse(&text)
}

pub fn parse(text: &str) -> Result<Vec<Shape>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("not a KML file: {e}"))?;

    let coords_of = |n: roxmltree::Node| -> Vec<[f64; 3]> {
        n.descendants()
            .find(|c| c.tag_name().name() == "coordinates")
            .and_then(|c| c.text())
            .map(parse_coordinates)
            .unwrap_or_default()
    };

    let mut shapes = Vec::new();
    for pm in doc.descendants().filter(|n| n.tag_name().name() == "Placemark") {
        let name = child(pm, "name").and_then(|n| n.text()).unwrap_or("").trim().to_string();
        // Polygons, lines and points anywhere inside (also inside MultiGeometry).
        for g in pm.descendants() {
            match g.tag_name().name() {
                "Polygon" => {
                    let ring = |b: roxmltree::Node| close_ring(coords_of(b));
                    let outer = child(g, "outerBoundaryIs").map(ring).unwrap_or_default();
                    let holes: Vec<Vec<LatLon>> = g
                        .children()
                        .filter(|c| c.tag_name().name() == "innerBoundaryIs")
                        .map(ring)
                        .filter(|r| r.len() >= 3)
                        .map(|r| lat_lon(&r))
                        .collect();
                    if outer.len() >= 3 {
                        let outer_alts = outer.iter().map(|p| p[2]).collect();
                        // The polygon's mode applies to its rings.
                        let altitude_mode = altitude_mode(g);
                        shapes.push(Shape::Polygon { name: name.clone(), outer: lat_lon(&outer), holes, outer_alts, altitude_mode });
                    }
                }
                "LineString" => {
                    let points = coords_of(g);
                    if points.len() >= 2 {
                        let alts = points.iter().map(|p| p[2]).collect();
                        shapes.push(Shape::Line { name: name.clone(), points: lat_lon(&points), alts, altitude_mode: altitude_mode(g) });
                    }
                }
                "Point" => {
                    let text = g.descendants().find(|c| c.tag_name().name() == "coordinates").and_then(|c| c.text());
                    if let Some([lon, lat, alt]) = text.and_then(|t| t.split_whitespace().next()).map(parse_tuple) {
                        shapes.push(Shape::Point { name: name.clone(), lat, lon, alt, altitude_mode: altitude_mode(g) });
                    }
                }
                _ => {}
            }
        }
    }
    Ok(shapes)
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

/// A geometry's `altitudeMode` or `gx:altitudeMode` child (KML's default when there is none).
fn altitude_mode(geometry: roxmltree::Node) -> AltitudeMode {
    match child(geometry, "altitudeMode").and_then(|n| n.text()).map(str::trim) {
        Some("relativeToGround" | "relativeToSeaFloor") => AltitudeMode::RelativeToGround,
        Some("absolute") => AltitudeMode::Absolute,
        _ => AltitudeMode::ClampToGround,
    }
}

/// "lon,lat[,alt] lon,lat[,alt] ..." → [lat, lon, alt] (alt 0 when missing).
fn parse_coordinates(text: &str) -> Vec<[f64; 3]> {
    text.split_whitespace()
        .map(parse_tuple)
        .filter(|[lon, lat, _]| lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0)
        .map(|[lon, lat, alt]| [lat, lon, alt])
        .collect()
}

fn lat_lon(points: &[[f64; 3]]) -> Vec<LatLon> {
    points.iter().map(|p| [p[0], p[1]]).collect()
}

/// "lon,lat[,alt]" → [lon, lat, alt]; NaN for a missing/bad lon or lat, 0 for a missing alt.
fn parse_tuple(t: &str) -> [f64; 3] {
    let v: Vec<f64> = t.split(',').map(|v| v.trim().parse::<f64>().unwrap_or(f64::NAN)).collect();
    let get = |i: usize| v.get(i).copied();
    [get(0).unwrap_or(f64::NAN), get(1).unwrap_or(f64::NAN), get(2).filter(|a| a.is_finite()).unwrap_or(0.0)]
}

/// KML rings repeat the first point at the end; a fence polygon doesn't.
fn close_ring(mut ring: Vec<[f64; 3]>) -> Vec<[f64; 3]> {
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    ring
}

/// The first `.kml` file in a zip (KMZ).
fn kml_from_zip(zip: &[u8]) -> Result<String, String> {
    match mcs_util::zip::read_entry(zip, |n| n.to_ascii_lowercase().ends_with(".kml")) {
        Ok(Some((_, data))) => Ok(String::from_utf8_lossy(&data).into_owned()),
        Ok(None) => Err("no .kml file inside the KMZ".into()),
        Err(e) => Err(format!("KMZ: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>x</name>
  <Placemark><name>Stadium</name><Polygon><tessellate>1</tessellate><outerBoundaryIs><LinearRing><coordinates>
    -87.6090877829796,41.86175524928638,0 -87.60762834953519,41.86253385291464,0 -87.60773861532805,41.86334937009898,0 -87.6095097894186,41.86303041360025,0 -87.6090877829796,41.86175524928638,0
  </coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark>
  <Placemark><name>Pin</name><Point><coordinates>-87.6,41.86,12</coordinates></Point></Placemark>
</Document></kml>"#;

    #[test]
    fn reads_google_earth_polygon_and_point() {
        let shapes = parse(SAMPLE).unwrap();
        let Shape::Polygon { name, outer, holes, outer_alts, altitude_mode } = &shapes[0] else { panic!("{shapes:?}") };
        assert_eq!(name, "Stadium");
        assert_eq!(outer.len(), 4, "closing point removed");
        assert_eq!(outer[0], [41.86175524928638, -87.6090877829796], "lat, lon order");
        assert!(holes.is_empty());
        assert_eq!(outer_alts, &vec![0.0; 4]);
        assert_eq!(*altitude_mode, AltitudeMode::ClampToGround, "KML's default");
        assert_eq!(
            shapes[1],
            Shape::Point { name: "Pin".into(), lat: 41.86, lon: -87.6, alt: 12.0, altitude_mode: AltitudeMode::ClampToGround }
        );
    }

    #[test]
    fn reads_altitudes_and_altitude_modes() {
        let kml = r#"<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:gx="http://www.google.com/kml/ext/2.2"><Document>
  <Placemark><name>Route</name><LineString><altitudeMode>relativeToGround</altitudeMode>
    <coordinates>-87.60,41.86,100 -87.61,41.87,150</coordinates></LineString></Placemark>
  <Placemark><name>Box</name><Polygon><altitudeMode>absolute</altitudeMode><outerBoundaryIs><LinearRing>
    <coordinates>-87.60,41.86,500 -87.61,41.86,510 -87.61,41.87,520 -87.60,41.86,500</coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark>
  <Placemark><name>Buoy</name><Point><gx:altitudeMode>relativeToSeaFloor</gx:altitudeMode><coordinates>-87.6,41.86,3</coordinates></Point></Placemark>
  <Placemark><name>Flat</name><LineString><coordinates>-87.60,41.86 -87.61,41.87</coordinates></LineString></Placemark>
</Document></kml>"#;
        let shapes = parse(kml).unwrap();
        let Shape::Line { alts, altitude_mode, points, .. } = &shapes[0] else { panic!("{shapes:?}") };
        assert_eq!((alts.clone(), *altitude_mode), (vec![100.0, 150.0], AltitudeMode::RelativeToGround));
        assert_eq!(points[1], [41.87, -87.61]);
        let Shape::Polygon { outer_alts, altitude_mode, .. } = &shapes[1] else { panic!("{shapes:?}") };
        assert_eq!((outer_alts.clone(), *altitude_mode), (vec![500.0, 510.0, 520.0], AltitudeMode::Absolute));
        let Shape::Point { altitude_mode, alt, .. } = &shapes[2] else { panic!("{shapes:?}") };
        assert_eq!((*alt, *altitude_mode), (3.0, AltitudeMode::RelativeToGround), "sea floor modes read as ground on land");
        let Shape::Line { alts, altitude_mode, .. } = &shapes[3] else { panic!("{shapes:?}") };
        assert_eq!((alts.clone(), *altitude_mode), (vec![0.0, 0.0], AltitudeMode::ClampToGround));
    }

    #[test]
    fn reads_kml_inside_kmz() {
        let zip = mcs_util::zip::build("doc.kml", SAMPLE.as_bytes());
        assert_eq!(parse_bytes(&zip).unwrap(), parse(SAMPLE).unwrap());
        assert_eq!(parse_bytes(SAMPLE.as_bytes()).unwrap(), parse(SAMPLE).unwrap());
    }
}
