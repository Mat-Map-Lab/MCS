//! Which coordinate system a well-known text (.prj) describes: OGC 01-009 and what ESRI writes
//! (`PROJCS`, `GEOGCS`), and the newer ISO 19162 (`PROJCRS`, `GEOGCRS`). Goes by the numbers in it, not
//! by its name: a file can be called UTM and be in feet.

use super::{System, elsewhere};

/// `KEY["text", 1.0, OTHER[…]]`.
#[derive(Default)]
struct Node {
    /// In capitals.
    key: String,
    texts: Vec<String>,
    numbers: Vec<f64>,
    nodes: Vec<Node>,
}

/// No coordinate system goes deeper than about 6.
const DEEPEST: usize = 20;

impl Node {
    /// From the start of `text`, and what follows it.
    fn read(text: &str, depth: usize) -> Option<(Node, &str)> {
        let (key, mut rest) = text.split_once(['[', '('])?;
        let key = key.trim().to_ascii_uppercase();
        if depth > DEEPEST || key.is_empty() || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return None;
        }
        let mut node = Node { key, ..Node::default() };
        loop {
            rest = rest.trim_start_matches(|c: char| c == ',' || c.is_whitespace());
            if let Some(after) = rest.strip_prefix([']', ')']) {
                return Some((node, after));
            } else if let Some(after) = rest.strip_prefix('"') {
                let (text, after) = after.split_once('"')?;
                node.texts.push(text.into());
                rest = after;
            } else {
                let word = rest.get(..rest.find(['[', '(', ']', ')', ',', '"'])?)?;
                let after = rest.get(word.len()..)?;
                if after.starts_with(['[', '(']) {
                    let (inner, after) = Node::read(rest, depth + 1)?;
                    node.nodes.push(inner);
                    rest = after;
                } else {
                    // Else a word, such as an axis's EAST.
                    node.numbers.extend(word.trim().parse::<f64>());
                    rest = after;
                }
            }
        }
    }

    fn child(&self, keys: &[&str]) -> Option<&Node> {
        self.nodes.iter().find(|n| keys.contains(&n.key.as_str()))
    }

    /// Its name in capitals, only the letters and digits of it.
    fn name(&self) -> String {
        plain(self.texts.first().map_or("", String::as_str))
    }

    /// The sizes of its units of angles, in radians. An older `UNIT` is one only in a geographic system.
    fn angles(&self, out: &mut Vec<f64>) {
        for n in &self.nodes {
            let own = n.key == "ANGLEUNIT" || (n.key == "UNIT" && GEOGRAPHIC.contains(&self.key.as_str()));
            if own {
                out.push(n.numbers.first().copied().unwrap_or(f64::NAN));
            }
            n.angles(out);
        }
    }

    /// Every angle in it is in degrees (which a system that says no unit is taken to be in).
    fn in_degrees(&self) -> bool {
        let mut all = Vec::new();
        self.angles(&mut all);
        // Written with 6 digits or more.
        all.iter().all(|a| (a - 1f64.to_radians()).abs() < 1e-7)
    }

    /// The lengths its units are of, m, but for those of the coordinate system it is based on.
    fn meters(&self, out: &mut Vec<f64>) {
        for n in self.nodes.iter().filter(|n| !GEOGRAPHIC.contains(&n.key.as_str())) {
            if matches!(n.key.as_str(), "UNIT" | "LENGTHUNIT") {
                out.push(n.numbers.first().copied().unwrap_or(f64::NAN));
            }
            n.meters(out);
        }
    }
}

const GEOGRAPHIC: [&str; 6] = ["GEOGCS", "GEOGCRS", "GEODCRS", "GEOGRAPHICCRS", "BASEGEOGCRS", "BASEGEODCRS"];

fn plain(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase()
}

/// By the datum's own name: others name WGS 84 too, in how to get to it (TOWGS84). Longitudes from Greenwich.
fn is_wgs84(geographic: &Node) -> bool {
    let datum = geographic.child(&["DATUM", "ENSEMBLE"]).map(Node::name).unwrap_or_default();
    let known = ["WGS84", "WGS1984", "DWGS1984", "WORLDGEODETICSYSTEM1984"];
    // "D_WGS_1984_Major_Auxiliary_Sphere" isn't the ellipsoid.
    let greenwich = geographic.child(&["PRIMEM", "PRIMEMERIDIAN"]).is_none_or(|p| p.numbers.first() == Some(&0.0));
    known.iter().any(|k| datum.starts_with(k)) && !datum.contains("SPHERE") && greenwich
}

/// The UTM zone, by the numbers that make it one (EPSG:32616 and :32733, <https://epsg.io/32616>).
fn utm(projected: &Node) -> Option<System> {
    let of = projected.child(&["CONVERSION"]).unwrap_or(projected);
    let method = of.child(&["PROJECTION", "METHOD"])?.name();
    let mut meters = Vec::new();
    projected.meters(&mut meters);
    // A parameter's own unit, the ISO's: `meters` and `in_degrees` have looked at lengths and angles.
    let scaled = |n: &Node| n.child(&["SCALEUNIT"]).is_some_and(|u| u.numbers.first() != Some(&1.0));
    let units = !meters.is_empty() && meters.iter().all(|m| *m == 1.0) && projected.in_degrees() && !of.nodes.iter().any(scaled);
    if method != "TRANSVERSEMERCATOR" || !units || !is_wgs84(projected.child(&GEOGRAPHIC)?) {
        return None;
    }
    let value = |names: [&str; 2]| {
        let named = |n: &&Node| n.key == "PARAMETER" && names.contains(&n.name().as_str());
        of.nodes.iter().find(named).and_then(|n| n.numbers.first().copied())
    };
    let is = |v: Option<f64>, want: f64| v.is_some_and(|v| (v - want).abs() < 1e-9);
    let meridian = value(["CENTRALMERIDIAN", "LONGITUDEOFNATURALORIGIN"])?;
    let north = value(["FALSENORTHING", "FALSENORTHING"]);
    let made = is(value(["SCALEFACTOR", "SCALEFACTORATNATURALORIGIN"]), 0.9996)
        && is(value(["FALSEEASTING", "FALSEEASTING"]), 500_000.0)
        && is(Some(value(["LATITUDEOFORIGIN", "LATITUDEOFNATURALORIGIN"]).unwrap_or(0.0)), 0.0)
        && (is(north, 0.0) || is(north, 10_000_000.0));
    let zone = (meridian + 183.0) / 6.0;
    (made && zone.fract() == 0.0 && (1.0..=60.0).contains(&zone)).then_some(System::Utm {
        zone: zone as u32,
        north: is(north, 0.0),
    })
}

pub(super) fn system(text: &str) -> Result<System, String> {
    let found = Node::read(text.trim_start_matches('\u{feff}').trim(), 0).and_then(|(root, _)| match root.key.as_str() {
        k if GEOGRAPHIC.contains(&k) => (is_wgs84(&root) && root.in_degrees()).then_some(System::Degrees),
        "PROJCS" | "PROJCRS" | "PROJECTEDCRS" => utm(&root),
        _ => None,
    });
    found.ok_or_else(|| elsewhere(text.split('"').nth(1).unwrap_or("another coordinate system")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ESRI: &str = r#"PROJCS["WGS_1984_UTM_Zone_16N",GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",-87.0],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#;
    const OGC: &str = r#"PROJCS["WGS 84 / UTM zone 33S",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563,AUTHORITY["EPSG","7030"]],AUTHORITY["EPSG","6326"]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433],AUTHORITY["EPSG","4326"]],
        PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",15],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],PARAMETER["false_northing",10000000],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Easting",EAST],AXIS["Northing",NORTH],AUTHORITY["EPSG","32733"]]"#;
    const ISO: &str = r#"PROJCRS["WGS 84 / UTM zone 16N",BASEGEOGCRS["WGS 84",ENSEMBLE["World Geodetic System 1984 ensemble",MEMBER["World Geodetic System 1984 (G2296)"],ELLIPSOID["WGS 84",6378137,298.257223563,LENGTHUNIT["metre",1]],ENSEMBLEACCURACY[2.0]],PRIMEM["Greenwich",0,ANGLEUNIT["degree",0.0174532925199433]],ID["EPSG",4326]],
        CONVERSION["UTM zone 16N",METHOD["Transverse Mercator",ID["EPSG",9807]],PARAMETER["Latitude of natural origin",0,ANGLEUNIT["degree",0.0174532925199433]],PARAMETER["Longitude of natural origin",-87,ANGLEUNIT["degree",0.0174532925199433]],PARAMETER["Scale factor at natural origin",0.9996,SCALEUNIT["unity",1]],PARAMETER["False easting",500000,LENGTHUNIT["metre",1]],PARAMETER["False northing",0,LENGTHUNIT["metre",1]]],
        CS[Cartesian,2],AXIS["(E)",east,ORDER[1],LENGTHUNIT["metre",1]],AXIS["(N)",north,ORDER[2],LENGTHUNIT["metre",1]],ID["EPSG",32616]]"#;

    #[test]
    fn utm_is_known_however_it_is_written() {
        let north = System::Utm { zone: 16, north: true };
        assert_eq!(system(ESRI).unwrap(), north);
        assert_eq!(system(ISO).unwrap(), north);
        assert_eq!(system(OGC).unwrap(), System::Utm { zone: 33, north: false });
    }

    /// Each would put a survey somewhere else, whatever its name says.
    #[test]
    fn what_is_only_nearly_utm_is_refused() {
        for (was, now) in [
            ("D_WGS_1984", "D_North_American_1983"),
            ("D_WGS_1984", "D_WGS_1984_Major_Auxiliary_Sphere"),
            (r#"UNIT["Meter",1.0]"#, r#"UNIT["US survey foot",0.304800609601219]"#),
            (r#",UNIT["Meter",1.0]"#, ""),
            ("0.9996", "1.0"),
            ("-87.0", "-86.0"),
            ("-87.0", "-189.0"),
            (r#"Easting",500000.0"#, r#"Easting",0.0"#),
            (r#"Northing",0.0"#, r#"Northing",1000.0"#),
            (r#"Origin",0.0"#, r#"Origin",40.0"#),
            ("Transverse_Mercator", "Lambert_Conformal_Conic"),
            (r#"PRIMEM["Greenwich",0.0]"#, r#"PRIMEM["Paris",2.33722917]"#),
            (r#"UNIT["Degree",0.0174532925199433]"#, r#"UNIT["Radian",1.0]"#),
        ] {
            assert!(ESRI.contains(was));
            let e = system(&ESRI.replace(was, now)).unwrap_err();
            assert!(e.contains("WGS_1984_UTM_Zone_16N") && e.contains("EPSG:4326"), "{now}: {e}");
        }
    }

    #[test]
    fn units_of_angles_are_looked_at() {
        let degrees = r#"GEOGCS["WGS 84",DATUM["WGS_1984"],PRIMEM["Greenwich",0],UNIT["degree",0.0174533]]"#;
        assert_eq!(system(degrees).unwrap(), System::Degrees);
        for (was, now) in [("0.0174533", "1"), ("0.0174533", "0.015707963"), (r#""Greenwich",0"#, r#""Paris",2.33722917"#)] {
            assert!(system(&degrees.replace(was, now)).is_err(), "{now}");
        }
        // Three radians aren't zone 31's three degrees.
        let zone_31 = ISO.replace("-87", "3");
        assert_eq!(system(&zone_31).unwrap(), System::Utm { zone: 31, north: true });
        assert!(system(&zone_31.replace(r#"3,ANGLEUNIT["degree",0.0174532925199433]"#, r#"3,ANGLEUNIT["radian",1]"#)).is_err());
        assert!(system(&ISO.replace(r#"["unity",1]"#, r#"["ppm",0.000001]"#)).is_err());
    }

    #[test]
    fn damaged_texts_are_errors_not_panics() {
        for (i, _) in ESRI.char_indices() {
            assert!(system(&ESRI[..i]).is_err(), "{i}");
        }
        assert!(system(&"A[".repeat(100_000)).is_err());
        assert!(system("GEOGCS[\"é\",DATUM[é]]").is_err());
    }
}
