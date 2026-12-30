//! GPX, what handheld GPS receivers and phones record: waypoints, routes and tracks. By the GPX 1.1
//! schema (<https://www.topografix.com/GPX/1/1/>): "all coordinates are relative to the WGS84 datum".
//! 1.0 has the same elements for these (<https://www.topografix.com/GPX/1/0/gpx.xsd>).
//!
//! A track's segments are lines of their own: a new one begins where reception was lost or the
//! receiver was off, and nothing says how it went from one to the next.

use roxmltree::Node;

use super::{degrees, line, point};
use crate::kml::{LatLon, Shape};

pub(super) fn parse(text: &str) -> Result<Vec<Shape>, String> {
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| format!("not a GPX file: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "gpx" {
        return Err("not a GPX file".into());
    }
    let mut out = Vec::new();
    for n in root.children() {
        match n.tag_name().name() {
            "wpt" => out.push(point(name_of(n), position(n)?)),
            "rte" => out.extend(line(name_of(n), positions(n, "rtept")?)),
            "trk" => {
                for part in all(n, "trkseg") {
                    out.extend(line(name_of(n), positions(part, "trkpt")?));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn all<'a, 'i>(n: Node<'a, 'i>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.tag_name().name() == tag)
}

fn name_of<'a>(n: Node<'a, '_>) -> &'a str {
    all(n, "name").next().and_then(|n| n.text()).unwrap_or_default().trim()
}

fn position(n: Node) -> Result<LatLon, String> {
    let of = |name| n.attribute(name).and_then(|v| v.trim().parse::<f64>().ok());
    let (Some(lat), Some(lon)) = (of("lat"), of("lon")) else {
        return Err("this GPX file is damaged: a point has no latitude and longitude".into());
    };
    degrees(lon, lat)
}

fn positions(n: Node, tag: &'static str) -> Result<Vec<LatLon>, String> {
    all(n, tag).map(position).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waypoints_routes_and_each_part_of_a_track_are_read() {
        let text = r#"<?xml version="1.0"?>
            <gpx version="1.1" creator="t" xmlns="http://www.topografix.com/GPX/1/1">
            <metadata><name>Sunday</name></metadata>
            <wpt lat="46.1" lon="8.1"><ele>1200</ele><name> Car </name></wpt>
            <rte><name>Plan</name><rtept lat="46" lon="8"><name>Start</name></rtept><rtept lat="46.01" lon="8"/></rte>
            <trk><name>Walk</name>
              <trkseg><trkpt lat="46" lon="8"/><trkpt lat="46" lon="8"/><trkpt lat="46.02" lon="8.01"/></trkseg>
              <trkseg><trkpt lat="46.05" lon="8"/></trkseg>
              <trkseg><trkpt lat="46.1" lon="8"/><trkpt lat="46.2" lon="8"/></trkseg></trk></gpx>"#;
        for text in [text.to_string(), text.replace("GPX/1/1", "GPX/1/0")] {
            let s = parse(&text).unwrap();
            assert_eq!(s.len(), 4);
            assert!(matches!(&s[0], Shape::Point { name, lat: 46.1, lon: 8.1, .. } if name == "Car"));
            assert!(matches!(&s[1], Shape::Line { name, points, .. } if name == "Plan" && points.len() == 2));
            // Standing still is one place; a part of one place is no line.
            assert!(matches!(&s[2], Shape::Line { name, points, .. } if name == "Walk" && *points == [[46.0, 8.0], [46.02, 8.01]]));
            assert!(matches!(&s[3], Shape::Line { points, .. } if points[0] == [46.1, 8.0]));
        }
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        for bad in [
            "",
            "<kml/>",
            "<gpx>",
            r#"<gpx><wpt lat="1"/></gpx>"#,
            r#"<gpx><wpt lat="x" lon="1"/></gpx>"#,
            r#"<gpx><wpt lat="91" lon="1"/></gpx>"#,
            r#"<gpx><wpt lat="NaN" lon="1"/></gpx>"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse("<gpx/>").unwrap().is_empty());
    }
}
