//! GeoJSON, by RFC 7946 (<https://www.rfc-editor.org/rfc/rfc7946>): positions are longitude, then
//! latitude, in degrees of WGS 84 (3.1.1, 4), or as a "crs" of the 2008 format says. A ring's way round is not checked: "parsers SHOULD NOT
//! reject Polygons that do not follow the right-hand rule" (3.1.6).

use serde_json::Value;

use super::{System, elsewhere, line, name_rank, open, point, polygon};
use crate::kml::{LatLon, Shape};

pub(super) fn parse(text: &str) -> Result<Vec<Shape>, String> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("not a GeoJSON file: {e}"))?;
    let system = system(&v)?;
    let mut out = Vec::new();
    take(&v, system, "", &mut out)?;
    Ok(out)
}

/// The 2008 format could name another coordinate system in "crs", and some programs still write one
/// (<https://geojson.org/geojson-spec.html>, 3; "CRS shall not change coordinate ordering").
fn system(v: &Value) -> Result<System, String> {
    let Some(crs) = v.get("crs").filter(|c| !c.is_null()) else {
        return Ok(System::Degrees);
    };
    let name = crs
        .pointer("/properties/name")
        .and_then(Value::as_str)
        .unwrap_or("a coordinate system it doesn't name");
    let code = name.rsplit(':').next().unwrap_or_default();
    // "urn:ogc:def:crs:OGC:1.3:CRS84", "urn:ogc:def:crs:EPSG::4326", "EPSG:4326".
    let known = match code {
        "CRS84" | "CRS84h" => Some(System::Degrees),
        _ if name.to_ascii_uppercase().contains("EPSG") => code.parse().ok().and_then(System::of_epsg),
        _ => None,
    };
    known.ok_or_else(|| elsewhere(name))
}

fn list<'a>(v: &'a Value, key: &str) -> Result<&'a [Value], String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("not a GeoJSON file: no {key:?} list"))
}

/// The name a feature goes by, however its property is spelled.
fn name_of(feature: &Value) -> &str {
    let properties = feature.get("properties").and_then(Value::as_object);
    let all = properties
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((name_rank(k)?, v.as_str()?.trim())))
        .filter(|n| !n.1.is_empty());
    all.min_by_key(|n| n.0).map(|n| n.1).unwrap_or_default()
}

fn take(v: &Value, system: System, name: &str, out: &mut Vec<Shape>) -> Result<(), String> {
    match v.get("type").and_then(Value::as_str).unwrap_or_default() {
        "FeatureCollection" => list(v, "features")?.iter().try_for_each(|f| take(f, system, name, out)),
        // One without a place has a null geometry (3.2).
        "Feature" => match v.get("geometry") {
            Some(g) if !g.is_null() => take(g, system, name_of(v), out),
            _ => Ok(()),
        },
        "GeometryCollection" => list(v, "geometries")?.iter().try_for_each(|g| take(g, system, name, out)),
        kind => {
            // An empty one is no error (3.1).
            let at = v.get("coordinates").unwrap_or(&Value::Null);
            let each = || at.as_array().map(Vec::as_slice).unwrap_or_default().iter();
            match kind {
                "Point" if each().len() > 0 => out.push(point(name, position(at, system)?)),
                "Point" => {}
                "MultiPoint" => {
                    for p in each() {
                        out.push(point(name, position(p, system)?));
                    }
                }
                "LineString" => out.extend(line(name, positions(at, system)?)),
                "MultiLineString" => {
                    for l in each() {
                        out.extend(line(name, positions(l, system)?));
                    }
                }
                "Polygon" => out.extend(rings(name, at, system)?),
                "MultiPolygon" => {
                    for p in each() {
                        out.extend(rings(name, p, system)?);
                    }
                }
                _ => return Err("not a GeoJSON file: it has something that isn't a GeoJSON shape".into()),
            }
            Ok(())
        }
    }
}

fn position(v: &Value, system: System) -> Result<LatLon, String> {
    let n = |i: usize| v.get(i).and_then(Value::as_f64).ok_or("not a GeoJSON file: a position isn't two numbers");
    system.place(n(0)?, n(1)?)
}

fn positions(v: &Value, system: System) -> Result<Vec<LatLon>, String> {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|p| position(p, system))
        .collect()
}

/// The first ring is the outside, any others are holes (3.1.6).
fn rings(name: &str, v: &Value, system: System) -> Result<Option<Shape>, String> {
    let all: Vec<Vec<LatLon>> = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|r| positions(r, system))
        .collect::<Result<_, _>>()?;
    let mut all = all.into_iter().map(open);
    let Some(outer) = all.next().flatten() else { return Ok(None) };
    Ok(Some(polygon(name, outer, all.flatten().collect())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_shape_is_read_longitude_first() {
        let text = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"NAME":" North field "},"geometry":{"type":"Polygon","coordinates":[
                [[-87.6,41.8],[-87.5,41.8],[-87.5,41.9],[-87.6,41.9],[-87.6,41.8]],
                [[-87.58,41.82],[-87.56,41.82],[-87.56,41.84],[-87.58,41.82]]]}},
            {"type":"Feature","properties":null,"geometry":{"type":"MultiPolygon","coordinates":[
                [[[1,2],[3,2],[3,4],[1,2]]],[[[5,6],[7,6],[7,8],[5,6]]]]}},
            {"type":"Feature","properties":{"name":"Road"},"geometry":{"type":"LineString","coordinates":[[1,2,300],[3,4,310]]}},
            {"type":"Feature","properties":{},"geometry":{"type":"GeometryCollection","geometries":[
                {"type":"Point","coordinates":[1,2]},{"type":"MultiPoint","coordinates":[[1,2],[3,4]]},
                {"type":"MultiLineString","coordinates":[[[1,2],[3,4]]]}]}},
            {"type":"Feature","properties":{},"geometry":null}]}"#;
        let s = parse(text).unwrap();
        assert_eq!(s.len(), 8);
        let Shape::Polygon { name, outer, holes, .. } = &s[0] else { panic!() };
        assert_eq!((name.as_str(), outer.len(), outer[0], holes[0].len()), ("North field", 4, [41.8, -87.6], 3));
        assert!(matches!(&s[3], Shape::Line { name, points, .. } if name == "Road" && points[1] == [4.0, 3.0]));
        // A shape on its own is a file too, with a byte order mark even.
        assert_eq!(parse("\u{feff}{\"type\":\"Point\",\"coordinates\":[1,2]}").unwrap().len(), 1);
    }

    #[test]
    fn another_coordinate_system_is_refused_by_name() {
        let with = |crs: &str, x: f64| {
            parse(&format!(
                r#"{{"type":"FeatureCollection","crs":{{"type":"name","properties":{{"name":"{crs}"}}}},
                "features":[{{"type":"Feature","properties":{{}},"geometry":{{"type":"Point","coordinates":[{x},2]}}}}]}}"#
            ))
        };
        for ok in ["urn:ogc:def:crs:OGC:1.3:CRS84", "urn:ogc:def:crs:EPSG::4326", "EPSG:4326"] {
            assert!(with(ok, 1.0).is_ok(), "{ok}");
        }
        assert!(with("urn:ogc:def:crs:EPSG::26916", 1.0).unwrap_err().contains("EPSG::26916"));
        // The number of another list isn't EPSG's.
        assert!(with("ESRI:32616", 1.0).unwrap_err().contains("ESRI:32616"));
        assert!(with("EPSG:4326", 447_953.0).unwrap_err().contains("EPSG:4326"), "UTM without a name");
    }

    #[test]
    fn utm_is_read_and_names_found() {
        let text = r#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32616"}},
            "features":[{"type":"Feature","properties":{"farm_name":"Hill","NAME":"","owner":"x"},
            "geometry":{"type":"Point","coordinates":[449494.589,4634344.729]}}]}"#;
        let s = parse(text).unwrap();
        let Shape::Point { name, lat, lon, .. } = &s[0] else { panic!() };
        assert!((lat - 41.8594).abs() < 1e-6 && (lon + 87.6085).abs() < 1e-6 && name == "Hill");
        assert!(parse(&text.replace("449494.589,4634344.729", "-87.6,41.8")).unwrap_err().contains("zone 16"));
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        for bad in [
            "",
            "{}",
            "[]",
            r#"{"type":"FeatureCollection"}"#,
            r#"{"type":"Point","coordinates":["a",1]}"#,
            r#"{"type":"Topology"}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for empty in [
            r#"{"type":"Polygon","coordinates":[]}"#,
            r#"{"type":"Polygon","coordinates":[[[1,2],[1,2]]]}"#,
            r#"{"type":"Point","coordinates":[]}"#,
        ] {
            assert!(parse(empty).unwrap().is_empty(), "{empty}");
        }
    }
}
