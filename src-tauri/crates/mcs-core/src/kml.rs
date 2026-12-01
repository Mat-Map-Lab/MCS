//! Shapes from Google Earth `.kml` / `.kmz` files, for importing geofences (polygons) and
//! points. A `.kmz` is a zip holding a `.kml` (usually `doc.kml`).

use std::io::Read;

use serde::Serialize;

/// A position as (latitude, longitude) in degrees.
pub type LatLon = [f64; 2];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Shape {
    /// A closed area. The closing point (repeat of the first) is removed.
    #[serde(rename_all = "camelCase")]
    Polygon { name: String, outer: Vec<LatLon>, holes: Vec<Vec<LatLon>> },
    #[serde(rename_all = "camelCase")]
    Line { name: String, points: Vec<LatLon> },
    #[serde(rename_all = "camelCase")]
    Point { name: String, lat: f64, lon: f64, alt: f64 },
}

/// Read every polygon, line and point in a `.kml` or `.kmz` file.
pub fn read_file(path: &str) -> Result<Vec<Shape>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = if bytes.starts_with(b"PK\x03\x04") {
        kml_from_zip(&bytes)?
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    parse(&text)
}

pub fn parse(text: &str) -> Result<Vec<Shape>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("not a KML file: {e}"))?;

    let coords_of = |n: roxmltree::Node| -> Vec<LatLon> {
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
                        .collect();
                    if outer.len() >= 3 {
                        shapes.push(Shape::Polygon { name: name.clone(), outer, holes });
                    }
                }
                "LineString" => {
                    let points = coords_of(g);
                    if points.len() >= 2 {
                        shapes.push(Shape::Line { name: name.clone(), points });
                    }
                }
                "Point" => {
                    let text = g.descendants().find(|c| c.tag_name().name() == "coordinates").and_then(|c| c.text());
                    if let Some([lon, lat, alt]) = text.and_then(|t| t.split_whitespace().next()).map(parse_tuple) {
                        shapes.push(Shape::Point { name: name.clone(), lat, lon, alt });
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

/// "lon,lat[,alt] lon,lat[,alt] ..." → [(lat, lon)].
fn parse_coordinates(text: &str) -> Vec<LatLon> {
    text.split_whitespace()
        .map(parse_tuple)
        .filter(|[lon, lat, _]| lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0)
        .map(|[lon, lat, _]| [lat, lon])
        .collect()
}

/// "lon,lat[,alt]" → [lon, lat, alt]; NaN for a missing/bad lon or lat, 0 for a missing alt.
fn parse_tuple(t: &str) -> [f64; 3] {
    let v: Vec<f64> = t.split(',').map(|v| v.trim().parse::<f64>().unwrap_or(f64::NAN)).collect();
    let get = |i: usize| v.get(i).copied();
    [get(0).unwrap_or(f64::NAN), get(1).unwrap_or(f64::NAN), get(2).filter(|a| a.is_finite()).unwrap_or(0.0)]
}

/// KML rings repeat the first point at the end; a fence polygon doesn't.
fn close_ring(mut ring: Vec<LatLon>) -> Vec<LatLon> {
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    ring
}

/// The first `.kml` file in a zip (KMZ). Reads the zip's central directory, so entries written
/// with data descriptors (sizes after the data) work too. Stored and deflated entries only.
fn kml_from_zip(zip: &[u8]) -> Result<String, String> {
    let bad = || "damaged KMZ (zip) file".to_string();
    let u16_at = |o: usize| zip.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(bad);
    let u32_at = |o: usize| zip.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(bad);

    // End of central directory: last occurrence of its signature.
    let eocd = (0..zip.len().saturating_sub(21)).rev().find(|&i| zip[i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
    let entries = u16_at(eocd + 10)?;
    let mut p = u32_at(eocd + 16)?;
    for _ in 0..entries {
        if !zip.get(p..).is_some_and(|z| z.starts_with(b"PK\x01\x02")) {
            return Err(bad());
        }
        let method = u16_at(p + 10)?;
        let csize = u32_at(p + 20)?;
        let (nlen, xlen, clen) = (u16_at(p + 28)?, u16_at(p + 30)?, u16_at(p + 32)?);
        let local = u32_at(p + 42)?;
        let name = String::from_utf8_lossy(zip.get(p + 46..p + 46 + nlen).ok_or_else(bad)?).to_string();
        p += 46 + nlen + xlen + clen;
        if !name.to_ascii_lowercase().ends_with(".kml") {
            continue;
        }
        let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let data = zip.get(start..start + csize).ok_or_else(bad)?;
        let mut out = Vec::new();
        match method {
            0 => out.extend_from_slice(data),
            8 => {
                flate2::read::DeflateDecoder::new(data).read_to_end(&mut out).map_err(|e| format!("KMZ: {e}"))?;
            }
            m => return Err(format!("KMZ uses an unsupported compression method ({m})")),
        }
        return Ok(String::from_utf8_lossy(&out).into_owned());
    }
    Err("no .kml file inside the KMZ".into())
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
        let Shape::Polygon { name, outer, holes } = &shapes[0] else { panic!("{shapes:?}") };
        assert_eq!(name, "Stadium");
        assert_eq!(outer.len(), 4, "closing point removed");
        assert_eq!(outer[0], [41.86175524928638, -87.6090877829796], "lat, lon order");
        assert!(holes.is_empty());
        assert_eq!(shapes[1], Shape::Point { name: "Pin".into(), lat: 41.86, lon: -87.6, alt: 12.0 });
    }

    #[test]
    fn reads_kml_inside_kmz() {
        // A zip with one deflated doc.kml, built by hand.
        let mut deflated = Vec::new();
        {
            use std::io::Write;
            let mut enc = flate2::write::DeflateEncoder::new(&mut deflated, flate2::Compression::default());
            enc.write_all(SAMPLE.as_bytes()).unwrap();
            enc.finish().unwrap();
        }
        let name = b"doc.kml";
        let mut zip = Vec::new();
        let local = |zip: &mut Vec<u8>| {
            zip.extend_from_slice(b"PK\x03\x04");
            zip.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            zip.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(SAMPLE.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
            zip.extend_from_slice(&[0, 0]);
            zip.extend_from_slice(name);
            zip.extend_from_slice(&deflated);
        };
        local(&mut zip);
        let cd = zip.len();
        zip.extend_from_slice(b"PK\x01\x02");
        zip.extend_from_slice(&[20, 0, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        zip.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(SAMPLE.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&[0; 12]);
        zip.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        zip.extend_from_slice(name);
        let cd_len = zip.len() - cd;
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
        zip.extend_from_slice(&(cd_len as u32).to_le_bytes());
        zip.extend_from_slice(&(cd as u32).to_le_bytes());
        zip.extend_from_slice(&[0, 0]);

        assert_eq!(parse(&kml_from_zip(&zip).unwrap()).unwrap(), parse(SAMPLE).unwrap());
    }
}
