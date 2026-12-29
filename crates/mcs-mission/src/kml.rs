//! Shapes from Google Earth `.kml` / `.kmz` files, for importing geofences (polygons) and
//! points, and for the map overlays (drawn at their altitudes on the 3D Flight Map). A `.kmz` is
//! a zip holding a `.kml` (usually `doc.kml`). Also the plan written as a `.kml` file
//! ([`write`]), to look at in Google Earth.
//!
//! Altitudes follow the KML reference (https://developers.google.com/kml/documentation/altitudemode):
//! `clampToGround` (the default when no mode is given) ignores the altitude and follows the terrain;
//! `relativeToGround` measures it from the ground below each point; `absolute` from sea level.
//! `gx:altitudeMode` adds `clampToSeaFloor` / `relativeToSeaFloor`, which on land act as
//! `clampToGround` / `relativeToGround` (https://developers.google.com/kml/documentation/kmlreference#gxaltitudemode);
//! MCS has no sea floor heights, so it reads them as those two everywhere.

use mcs_geo::EQUATOR_M_PER_DEG;
use serde::{Deserialize, Serialize};

/// A position as (latitude, longitude) in degrees.
pub type LatLon = [f64; 2];

/// How a shape's altitudes are measured (KML `altitudeMode`, see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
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

impl AltitudeMode {
    fn is_ground(&self) -> bool {
        *self == AltitudeMode::ClampToGround
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
// The altitudes and modes are optional (`.mission` files from before they were kept, and a
// plan's file stays the same when they say nothing): none read as KML's default, on the ground.
pub enum Shape {
    /// A closed area. The closing point (repeat of the first) is removed. `outer_alts`: the outer
    /// ring's altitudes (m), one per point; `hole_alts`: each hole's, as `holes`.
    #[serde(rename_all = "camelCase")]
    Polygon {
        name: String,
        outer: Vec<LatLon>,
        holes: Vec<Vec<LatLon>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        outer_alts: Vec<f64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hole_alts: Vec<Vec<f64>>,
        #[serde(default, skip_serializing_if = "AltitudeMode::is_ground")]
        altitude_mode: AltitudeMode,
    },
    /// `alts`: the altitudes (m), one per point.
    #[serde(rename_all = "camelCase")]
    Line {
        name: String,
        points: Vec<LatLon>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        alts: Vec<f64>,
        #[serde(default, skip_serializing_if = "AltitudeMode::is_ground")]
        altitude_mode: AltitudeMode,
    },
    #[serde(rename_all = "camelCase")]
    Point {
        name: String,
        lat: f64,
        lon: f64,
        alt: f64,
        #[serde(default, skip_serializing_if = "AltitudeMode::is_ground")]
        altitude_mode: AltitudeMode,
    },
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
                    let rings: Vec<Vec<[f64; 3]>> = g
                        .children()
                        .filter(|c| c.tag_name().name() == "innerBoundaryIs")
                        .map(ring)
                        .filter(|r| r.len() >= 3)
                        .collect();
                    if outer.len() >= 3 {
                        let holes = rings.iter().map(|r| lat_lon(r)).collect();
                        let hole_alts = rings.iter().map(|r| alts(r)).collect();
                        // The polygon's mode applies to its rings.
                        let altitude_mode = altitude_mode(g);
                        let outer_alts = alts(&outer);
                        shapes.push(Shape::Polygon {
                            name: name.clone(),
                            outer: lat_lon(&outer),
                            holes,
                            outer_alts,
                            hole_alts,
                            altitude_mode,
                        });
                    }
                }
                "LineString" => {
                    let points = coords_of(g);
                    if points.len() >= 2 {
                        let alts = alts(&points);
                        shapes.push(Shape::Line {
                            name: name.clone(),
                            points: lat_lon(&points),
                            alts,
                            altitude_mode: altitude_mode(g),
                        });
                    }
                }
                "Point" => {
                    let text = g.descendants().find(|c| c.tag_name().name() == "coordinates").and_then(|c| c.text());
                    if let Some([lat, lon, alt]) = text.and_then(|t| t.split_whitespace().next()).and_then(position) {
                        shapes.push(Shape::Point {
                            name: name.clone(),
                            lat,
                            lon,
                            alt,
                            altitude_mode: altitude_mode(g),
                        });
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
    text.split_whitespace().filter_map(position).collect()
}

/// "lon,lat[,alt]" → [lat, lon, alt]; `None` when lat or lon is missing, bad or out of range.
fn position(t: &str) -> Option<[f64; 3]> {
    let [lon, lat, alt] = parse_tuple(t);
    (lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some([lat, lon, alt])
}

fn lat_lon(points: &[[f64; 3]]) -> Vec<LatLon> {
    points.iter().map(|p| [p[0], p[1]]).collect()
}

fn alts(points: &[[f64; 3]]) -> Vec<f64> {
    points.iter().map(|p| p[2]).collect()
}

/// "lon,lat[,alt]" → [lon, lat, alt]; NaN for a missing/bad lon or lat, 0 for a missing alt.
fn parse_tuple(t: &str) -> [f64; 3] {
    let v: Vec<f64> = t.split(',').map(|v| v.trim().parse::<f64>().unwrap_or(f64::NAN)).collect();
    let get = |i: usize| v.get(i).copied();
    [
        get(0).unwrap_or(f64::NAN),
        get(1).unwrap_or(f64::NAN),
        get(2).filter(|a| a.is_finite()).unwrap_or(0.0),
    ]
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

// ---------------------------------------------------------------- writing
/// Text for XML (element content and attribute values).
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// "lon,lat" pairs, KML's order (clamped to the ground: a mission's altitudes are relative to
/// home or terrain, which KML can't say).
fn coords(points: &[(f64, f64)]) -> String {
    points.iter().map(|(lat, lon)| format!("{lon},{lat}")).collect::<Vec<_>>().join(" ")
}

fn placemark(name: &str, style: &str, geometry: &str) -> String {
    format!("<Placemark><name>{}</name><styleUrl>#{style}</styleUrl>{geometry}</Placemark>\n", esc(name))
}

fn polygon(ring: &[(f64, f64)]) -> String {
    let mut closed = ring.to_vec();
    if let Some(&first) = ring.first() {
        closed.push(first);
    }
    format!(
        "<Polygon><outerBoundaryIs><LinearRing><coordinates>{}</coordinates></LinearRing></outerBoundaryIs></Polygon>",
        coords(&closed)
    )
}

/// A circle as a 72-sided ring (KML has no circle), on a flat local frame (fine for a fence).
fn circle(lat: f64, lon: f64, radius_m: f64) -> Vec<(f64, f64)> {
    (0..72)
        .map(|k| {
            let a = (k as f64) * 5.0_f64.to_radians();
            (
                lat + radius_m * a.cos() / EQUATOR_M_PER_DEG,
                lon + radius_m * a.sin() / (EQUATOR_M_PER_DEG * lat.to_radians().cos()),
            )
        })
        .collect()
}

/// An overlay's shape, at its own altitudes: read back, it is the same.
fn geometry(s: &Shape) -> String {
    let mode = |m: &AltitudeMode| match m {
        AltitudeMode::ClampToGround => "",
        AltitudeMode::RelativeToGround => "<altitudeMode>relativeToGround</altitudeMode>",
        AltitudeMode::Absolute => "<altitudeMode>absolute</altitudeMode>",
    };
    let all = |points: &[LatLon], alts: &[f64], close: bool| {
        let one = |(i, p): (usize, &LatLon)| match alts.get(i) {
            Some(z) => format!("{},{},{z}", p[1], p[0]),
            None => format!("{},{}", p[1], p[0]),
        };
        let mut all: Vec<String> = points.iter().enumerate().map(one).collect();
        all.extend(all.first().cloned().filter(|_| close));
        format!("<coordinates>{}</coordinates>", all.join(" "))
    };
    match s {
        Shape::Polygon {
            outer,
            holes,
            outer_alts,
            hole_alts,
            altitude_mode,
            ..
        } => {
            let ring = |tag: &str, points: &[LatLon], alts: &[f64]| format!("<{tag}><LinearRing>{}</LinearRing></{tag}>", all(points, alts, true));
            let holes = holes.iter().enumerate();
            let holes: String = holes
                .map(|(i, h)| ring("innerBoundaryIs", h, hole_alts.get(i).map_or(&[], Vec::as_slice)))
                .collect();
            format!(
                "<Polygon>{}{}{holes}</Polygon>",
                mode(altitude_mode),
                ring("outerBoundaryIs", outer, outer_alts)
            )
        }
        Shape::Line {
            points, alts, altitude_mode, ..
        } => {
            let along = if altitude_mode.is_ground() { "<tessellate>1</tessellate>" } else { "" };
            format!("<LineString>{along}{}{}</LineString>", mode(altitude_mode), all(points, alts, false))
        }
        Shape::Point {
            lat, lon, alt, altitude_mode, ..
        } => format!("<Point>{}{}</Point>", mode(altitude_mode), all(&[[*lat, *lon]], &[*alt], false)),
    }
}

/// "#rrggbb" as KML has it, "aabbggrr".
fn color(css: &str) -> Option<String> {
    let hex = css.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some(format!("ff{}{}{}", hex.get(4..6)?, hex.get(2..4)?, hex.get(0..2)?).to_ascii_lowercase())
}

fn style(id: &str, color: &str) -> String {
    format!(
        "<Style id=\"{id}\"><LineStyle><color>{color}</color><width>2</width></LineStyle><PolyStyle><fill>0</fill></PolyStyle><IconStyle><color>{color}</color></IconStyle></Style>\n"
    )
}

/// The plan as a `.kml` file: the mission's path and waypoints, fence polygons and circles,
/// rally points, each list in its folder, clamped to the ground; and the overlays, a folder each, as they
/// are. Parameters aren't in it.
pub fn write(plan: &crate::missionfile::PlanFile, name: &str) -> String {
    use crate::mission_commands::command;
    let positional = |it: &crate::MissionItem| command(it.command).is_some_and(|c| c.has_location) && (it.x != 0.0 || it.y != 0.0);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n");
    out += &format!("<name>{}</name>\n", esc(name));
    for (id, color) in [("mission", "ff00ffff"), ("fence", "ff00ff00"), ("exclusion", "ff0000ff"), ("rally", "ffff00ff")] {
        out += &style(id, color);
    }
    for o in &plan.overlays {
        out += &style(&format!("overlay{}", o.id), &color(&o.color).unwrap_or_else(|| "ffffff00".into()));
    }

    out += "<Folder><name>Mission</name>\n";
    let mut path = Vec::new();
    if let Some(h) = &plan.home {
        path.push((h.item.x, h.item.y));
        out += &placemark(
            "Home",
            "mission",
            &format!("<Point><coordinates>{}</coordinates></Point>", coords(&[(h.item.x, h.item.y)])),
        );
    }
    for (i, r) in plan.mission.iter().enumerate() {
        if !positional(&r.item) {
            continue;
        }
        path.push((r.item.x, r.item.y));
        let label = command(r.item.command).map(|c| c.name).unwrap_or("item");
        out += &placemark(
            &format!("{} {label}", i + 1),
            "mission",
            &format!("<Point><coordinates>{}</coordinates></Point>", coords(&[(r.item.x, r.item.y)])),
        );
    }
    if path.len() > 1 {
        out += &placemark(
            "Path",
            "mission",
            &format!(
                "<LineString><tessellate>1</tessellate><coordinates>{}</coordinates></LineString>",
                coords(&path)
            ),
        );
    }
    out += "</Folder>\n<Folder><name>Fence</name>\n";
    let f: Vec<&crate::MissionItem> = plan.fence.iter().map(|r| &r.item).collect();
    let mut i = 0;
    while let Some(&it) = f.get(i) {
        let style = if matches!(it.command, 5002 | 5004) { "exclusion" } else { "fence" };
        match it.command {
            5001 | 5002 => {
                let n = (it.param1 as usize).max(1);
                let ring: Vec<(f64, f64)> = f.iter().skip(i).take(n).take_while(|v| v.command == it.command).map(|v| (v.x, v.y)).collect();
                i += ring.len().max(1);
                out += &placemark(if style == "fence" { "Inclusion polygon" } else { "Exclusion polygon" }, style, &polygon(&ring));
            }
            5003 | 5004 => {
                i += 1;
                out += &placemark(
                    if style == "fence" { "Inclusion circle" } else { "Exclusion circle" },
                    style,
                    &polygon(&circle(it.x, it.y, it.param1)),
                );
            }
            _ => {
                i += 1;
                out += &placemark(
                    "Return point",
                    "fence",
                    &format!("<Point><coordinates>{}</coordinates></Point>", coords(&[(it.x, it.y)])),
                );
            }
        }
    }
    out += "</Folder>\n<Folder><name>Rally points</name>\n";
    for (k, r) in plan.rally.iter().enumerate() {
        out += &placemark(
            &format!("Rally {}", k + 1),
            "rally",
            &format!("<Point><coordinates>{}</coordinates></Point>", coords(&[(r.item.x, r.item.y)])),
        );
    }
    out += "</Folder>\n";
    for o in &plan.overlays {
        out += &format!("<Folder><name>{}</name>\n", esc(&o.name));
        for s in &o.shapes {
            let (Shape::Polygon { name, .. } | Shape::Line { name, .. } | Shape::Point { name, .. }) = s;
            out += &placemark(name, &format!("overlay{}", o.id), &geometry(s));
        }
        out += "</Folder>\n";
    }
    out += "</Document>\n</kml>\n";
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlay_reads_back_the_same() {
        use crate::missionfile::{MapOverlay, PlanFile};
        let square = |a: f64| vec![[a, a], [a, 9.5], [9.5, 9.5]];
        let shapes = vec![
            Shape::Polygon {
                name: "A & B".into(),
                outer: square(1.0),
                holes: vec![square(2.0), square(3.0)],
                outer_alts: vec![10.0, 20.0, 30.0],
                hole_alts: vec![vec![1.0; 3], vec![2.5; 3]],
                altitude_mode: AltitudeMode::Absolute,
            },
            Shape::Line {
                name: String::new(),
                points: vec![[1.0, 2.0], [-3.25, 4.0]],
                alts: vec![0.0, 0.0],
                altitude_mode: AltitudeMode::ClampToGround,
            },
            Shape::Point {
                name: "P".into(),
                lat: 1.0,
                lon: -2.0,
                alt: 7.0,
                altitude_mode: AltitudeMode::RelativeToGround,
            },
        ];
        let overlay = MapOverlay {
            id: 3,
            name: "Farm <1>".into(),
            file: String::new(),
            color: "#12ABef".into(),
            visible: true,
            shapes: shapes.clone(),
        };
        let plan = PlanFile {
            overlays: vec![overlay],
            ..Default::default()
        };
        let text = write(&plan, "x");
        assert!(text.contains("Farm &lt;1&gt;") && text.contains("<color>ffefab12</color>") && text.contains("#overlay3"));
        assert_eq!(parse(&text).unwrap(), shapes);
        assert_eq!((color("red"), color("#12é45")), (None, None));
    }

    #[test]
    fn a_written_plan_reads_back_as_kml() {
        use crate::missionfile::{PlanFile, PlanRow};
        let it = |command: u16, p1: f64, x: f64, y: f64| {
            PlanRow::plain(crate::MissionItem {
                command,
                frame: 0,
                param1: p1,
                param2: 0.0,
                param3: 0.0,
                param4: 0.0,
                x,
                y,
                z: 0.0,
                autocontinue: true,
            })
        };
        let plan = PlanFile {
            home: Some(it(16, 0.0, 40.0, -87.0)),
            mission: vec![it(16, 0.0, 40.1, -87.0), it(178, 0.0, 0.0, 0.0), it(16, 0.0, 40.2, -87.0)],
            fence: vec![
                it(5001, 3.0, 40.0, -87.1),
                it(5001, 3.0, 40.3, -87.1),
                it(5001, 3.0, 40.3, -86.9),
                it(5004, 50.0, 40.1, -87.0),
            ],
            rally: vec![it(5100, 0.0, 40.05, -87.05)],
            ..Default::default()
        };
        let text = write(&plan, "Field <3> & co");
        assert!(text.contains("<name>Field &lt;3&gt; &amp; co</name>"));
        let shapes = parse(&text).unwrap();
        let lines: Vec<_> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Line { points, .. } => Some(points.len()),
                _ => None,
            })
            .collect();
        assert_eq!(lines, [3]); // home + the two waypoints; DO_CHANGE_SPEED has no place
        let polys: Vec<_> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Polygon { outer, .. } => Some(outer.len()),
                _ => None,
            })
            .collect();
        assert_eq!(polys, [3, 72]);
        let points = shapes.iter().filter(|s| matches!(s, Shape::Point { .. })).count();
        assert_eq!(points, 1 + 2 + 1); // home, two waypoints, a rally point
    }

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
        let Shape::Polygon {
            name,
            outer,
            holes,
            outer_alts,
            altitude_mode,
            ..
        } = &shapes[0]
        else {
            panic!("{shapes:?}")
        };
        assert_eq!(name, "Stadium");
        assert_eq!(outer.len(), 4, "closing point removed");
        assert_eq!(outer[0], [41.86175524928638, -87.6090877829796], "lat, lon order");
        assert!(holes.is_empty());
        assert_eq!(outer_alts, &vec![0.0; 4]);
        assert_eq!(*altitude_mode, AltitudeMode::ClampToGround, "KML's default");
        assert_eq!(
            shapes[1],
            Shape::Point {
                name: "Pin".into(),
                lat: 41.86,
                lon: -87.6,
                alt: 12.0,
                altitude_mode: AltitudeMode::ClampToGround
            }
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
        let Shape::Line {
            alts, altitude_mode, points, ..
        } = &shapes[0]
        else {
            panic!("{shapes:?}")
        };
        assert_eq!((alts.clone(), *altitude_mode), (vec![100.0, 150.0], AltitudeMode::RelativeToGround));
        assert_eq!(points[1], [41.87, -87.61]);
        let Shape::Polygon { outer_alts, altitude_mode, .. } = &shapes[1] else {
            panic!("{shapes:?}")
        };
        assert_eq!((outer_alts.clone(), *altitude_mode), (vec![500.0, 510.0, 520.0], AltitudeMode::Absolute));
        let Shape::Point { altitude_mode, alt, .. } = &shapes[2] else {
            panic!("{shapes:?}")
        };
        assert_eq!(
            (*alt, *altitude_mode),
            (3.0, AltitudeMode::RelativeToGround),
            "sea floor modes read as ground on land"
        );
        let Shape::Line { alts, altitude_mode, .. } = &shapes[3] else {
            panic!("{shapes:?}")
        };
        assert_eq!((alts.clone(), *altitude_mode), (vec![0.0, 0.0], AltitudeMode::ClampToGround));
    }

    #[test]
    fn a_hole_keeps_its_own_altitudes() {
        let kml = r#"<kml><Placemark><Polygon><altitudeMode>absolute</altitudeMode>
  <outerBoundaryIs><LinearRing><coordinates>0,0,100 1,0,100 1,1,100 0,0,100</coordinates></LinearRing></outerBoundaryIs>
  <innerBoundaryIs><LinearRing><coordinates>0.2,0.1,300 0.5,0.1,310 0.5,0.4,320 0.2,0.1,300</coordinates></LinearRing></innerBoundaryIs>
</Polygon></Placemark></kml>"#;
        let shapes = parse(kml).unwrap();
        let Shape::Polygon { holes, hole_alts, .. } = &shapes[0] else {
            panic!("{shapes:?}")
        };
        assert_eq!(holes[0].len(), 3);
        assert_eq!(hole_alts, &vec![vec![300.0, 310.0, 320.0]]);
    }

    #[test]
    fn a_point_out_of_range_is_left_out() {
        let kml = r#"<kml><Document>
  <Placemark><Point><coordinates>200,10</coordinates></Point></Placemark>
  <Placemark><Point><coordinates>10,-95</coordinates></Point></Placemark>
  <Placemark><Point><coordinates>nan,10</coordinates></Point></Placemark>
  <Placemark><Point><coordinates>10</coordinates></Point></Placemark>
</Document></kml>"#;
        assert_eq!(parse(kml).unwrap(), vec![]);
    }

    #[test]
    fn a_stored_shape_without_altitudes_is_on_the_ground() {
        let s: Shape = serde_json::from_str(r#"{"type":"polygon","name":"A","outer":[[1,2],[1,3],[2,3]],"holes":[]}"#).unwrap();
        let Shape::Polygon {
            outer_alts,
            hole_alts,
            altitude_mode,
            ..
        } = s
        else {
            panic!()
        };
        assert!(outer_alts.is_empty() && hole_alts.is_empty());
        assert_eq!(altitude_mode, AltitudeMode::ClampToGround);
        let s: Shape = serde_json::from_str(r#"{"type":"line","name":"L","points":[[1,2],[1,3]]}"#).unwrap();
        assert!(matches!(
            s,
            Shape::Line {
                altitude_mode: AltitudeMode::ClampToGround,
                ..
            }
        ));
    }

    #[test]
    fn reads_kml_inside_kmz() {
        let zip = mcs_util::zip::build("doc.kml", SAMPLE.as_bytes());
        assert_eq!(parse_bytes(&zip).unwrap(), parse(SAMPLE).unwrap());
        assert_eq!(parse_bytes(SAMPLE.as_bytes()).unwrap(), parse(SAMPLE).unwrap());
    }
}
