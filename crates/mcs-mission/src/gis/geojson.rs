//! GeoJSON, by RFC 7946 (<https://www.rfc-editor.org/rfc/rfc7946>): positions are longitude, then
//! latitude, in degrees of WGS 84 (3.1.1, 4), or as a "crs" of the 2008 format says. A ring's way round is not checked: "parsers SHOULD NOT
//! reject Polygons that do not follow the right-hand rule" (3.1.6).

use serde_json::{Value, json};

use super::{System, elsewhere, line, name_rank, open, point, polygon};
use crate::kml::{AltitudeMode, LatLon, Shape, layers, name_of as shape_name};
use crate::missionfile::PlanFile;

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

/// The plan as GeoJSON, with what the format couldn't hold: the shapes a `.kml` file has, each a feature with
/// its name and its list or overlay (`layer`). Altitudes would be "above or below the WGS 84 reference
/// ellipsoid" (4), and an overlay's are above the sea or the ground: they are left out. A line across the
/// 180th meridian isn't cut there (3.1.9 asks for it).
pub(crate) fn write(plan: &PlanFile) -> (String, Vec<String>) {
    let mut features = Vec::new();
    for l in layers(plan) {
        for (_, s) in &l.shapes {
            if let Some(geometry) = geometry(s) {
                let properties = json!({ "name": shape_name(s), "layer": l.name });
                features.push(json!({ "type": "Feature", "properties": properties, "geometry": geometry }).to_string());
            }
        }
    }
    let raised = |s: &Shape| {
        let (Shape::Polygon { altitude_mode, .. } | Shape::Line { altitude_mode, .. } | Shape::Point { altitude_mode, .. }) = s;
        *altitude_mode != AltitudeMode::ClampToGround
    };
    let mut warn = Vec::new();
    if !plan.overlays.is_empty() {
        warn.push("Overlays' colors aren't in the .geojson file.".into());
    }
    if plan.overlays.iter().flat_map(|o| &o.shapes).any(raised) {
        warn.push("Overlays' heights aren't in the .geojson file.".into());
    }
    let text = format!("{{\"type\":\"FeatureCollection\",\"features\":[\n{}\n]}}\n", features.join(",\n"));
    (text, warn)
}

/// None: too few points to be one yet (3.1.4, 3.1.6).
fn geometry(s: &Shape) -> Option<Value> {
    let place = |p: &LatLon| [mcs_geo::wrap_lon(p[1]), p[0]];
    let (kind, coordinates) = match s {
        Shape::Polygon { outer, holes, .. } if outer.len() >= 3 => {
            // "Exterior rings are counterclockwise, and holes are clockwise", closed by the first point (3.1.6).
            let ring = |r: &Vec<LatLon>, left: bool| {
                let mut r: Vec<_> = r.iter().map(place).collect();
                if is_counterclockwise(&r) != left {
                    r.reverse();
                }
                r.extend(r.first().copied());
                r
            };
            let holes = holes.iter().filter(|h| h.len() >= 3).map(|h| ring(h, false));
            ("Polygon", json!(std::iter::once(ring(outer, true)).chain(holes).collect::<Vec<_>>()))
        }
        Shape::Line { points, .. } if points.len() >= 2 => ("LineString", json!(points.iter().map(place).collect::<Vec<_>>())),
        Shape::Point { lat, lon, .. } => ("Point", json!(place(&[*lat, *lon]))),
        _ => return None,
    };
    Some(json!({ "type": kind, "coordinates": coordinates }))
}

/// Of a ring as [longitude, latitude].
fn is_counterclockwise(ring: &[[f64; 2]]) -> bool {
    let Some(&[x0, y0]) = ring.first() else { return true };
    let near = |p: &[f64; 2]| [mcs_geo::unwrap_lon(x0, p[0]) - x0, p[1] - y0];
    let next = ring.iter().cycle().skip(1);
    let twice: f64 = ring
        .iter()
        .zip(next)
        .map(|(a, b)| (near(a), near(b)))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice >= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::missionfile::MapOverlay;

    #[test]
    fn a_written_plan_reads_back_and_goes_round_as_the_standard_says() {
        let area = |outer: &[LatLon], holes: Vec<Vec<LatLon>>, altitude_mode| Shape::Polygon {
            name: "A \"1\"".into(),
            outer: outer.to_vec(),
            holes,
            outer_alts: vec![5.0; outer.len()],
            hole_alts: Vec::new(),
            altitude_mode,
        };
        // Counterclockwise, also across the 180th meridian; its hole is clockwise.
        let left = [[1.0, 179.0], [1.0, -179.0], [3.0, -179.0], [3.0, 179.0]];
        let right: Vec<_> = left.into_iter().rev().collect();
        let small = vec![[1.5, 179.5], [1.5, 179.8], [1.8, 179.8]];
        let unfinished = Shape::Line {
            name: String::new(),
            points: vec![[1.0, 1.0]],
            alts: Vec::new(),
            altitude_mode: AltitudeMode::ClampToGround,
        };
        let overlay = MapOverlay {
            id: 1,
            name: "Farm".into(),
            file: String::new(),
            color: "#00e5ff".into(),
            visible: true,
            shapes: vec![
                area(&left, vec![small.clone()], AltitudeMode::ClampToGround),
                area(&right, Vec::new(), AltitudeMode::ClampToGround),
                unfinished,
            ],
        };
        let mut plan = PlanFile {
            overlays: vec![overlay],
            ..Default::default()
        };
        let (text, warn) = write(&plan);
        assert_eq!(warn.len(), 1, "{warn:?}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["features"].as_array().unwrap().len(), 2, "one isn't a line yet");
        assert_eq!(v["features"][0]["properties"], json!({ "name": "A \"1\"", "layer": "Farm" }));
        assert_eq!(v["features"][0]["geometry"]["coordinates"][0][0], json!([179.0, 1.0]));
        for f in 0..2 {
            let ring = v["features"][f]["geometry"]["coordinates"][0].as_array().unwrap();
            assert_eq!((ring.len(), ring.first()), (5, ring.last()));
        }
        let read = parse(&text).unwrap();
        let hole: Vec<_> = small.into_iter().rev().collect();
        assert_eq!(read, [polygon("A \"1\"", left.to_vec(), vec![hole]), polygon("A \"1\"", left.to_vec(), vec![])]);
        plan.overlays[0].shapes = vec![area(&left, Vec::new(), AltitudeMode::Absolute)];
        assert!(write(&plan).1.iter().any(|w| w.contains("heights")));
        assert!(parse(&write(&PlanFile::default()).0).unwrap().is_empty());
    }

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
