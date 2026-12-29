//! ESRI shapefiles, by the ESRI Shapefile Technical Description (white paper J-7855, July 1998;
//! pages below are its own). The .shp has the shapes, the .prj says which coordinate system they are
//! in, the .dbf has their names.

use super::{Beside, System, dbf, line, open, point, polygon, wkt};
use crate::kml::{LatLon, Shape};

/// The main file's header (page 4), and each record's (page 5).
const HEADER: usize = 100;
const RECORD: usize = 8;

pub(super) fn parse(shp: &[u8], beside: &Beside) -> Result<Vec<Shape>, String> {
    // Byte 0, big endian: 9994 (page 4).
    if big(shp, 0) != Some(9994) || shp.len() < HEADER {
        return Err("not a shapefile".into());
    }
    let system = system(beside.prj.as_deref())?;
    let mut records = Vec::new();
    let mut at = HEADER;
    // A record: its number and its contents' length in 16-bit words, big endian; then the contents.
    while let Some(words) = big(shp, at + 4) {
        let start = at + RECORD;
        let end = usize::try_from(words).ok().and_then(|w| w.checked_mul(2)).and_then(|n| start.checked_add(n));
        let of = end.and_then(|end| shp.get(start..end)).ok_or("this shapefile is damaged or cut short")?;
        records.push(of);
        at = start + of.len();
    }
    // One with no shape has a name too.
    let names = beside.dbf.as_ref().map(|d| dbf::names(d, records.len())).unwrap_or_default();
    let mut names = names.iter().map(String::as_str).chain(std::iter::repeat(""));
    let mut out = Vec::new();
    for of in records {
        shape(of, system, names.next().unwrap_or_default(), &mut out)?;
    }
    Ok(out)
}

/// The .prj says the coordinate system.
fn system(prj: Option<&str>) -> Result<System, String> {
    let Some(text) = prj.map(str::trim).filter(|t| !t.is_empty()) else {
        return Err("no .prj file with it, which says what its positions are measured in: \
                    keep the .prj beside the .shp, or import the .zip they came in"
            .into());
    };
    wkt::system(text)
}

fn four(b: &[u8], at: usize) -> Option<[u8; 4]> {
    b.get(at..)?.first_chunk().copied()
}

fn big(b: &[u8], at: usize) -> Option<i32> {
    four(b, at).map(i32::from_be_bytes)
}

fn little(b: &[u8], at: usize) -> Option<i32> {
    four(b, at).map(i32::from_le_bytes)
}

fn count(b: &[u8], at: usize) -> Option<usize> {
    little(b, at)?.try_into().ok()
}

fn number(b: &[u8], at: usize) -> Option<f64> {
    b.get(at..)?.first_chunk().map(|c| f64::from_le_bytes(*c))
}

/// `n` points from there: x and y, 16 bytes each.
fn points(b: &[u8], system: System, at: usize, n: usize) -> Option<Result<Vec<LatLon>, String>> {
    let all = b.get(at..at.checked_add(n.checked_mul(16)?)?)?;
    all.as_chunks::<16>()
        .0
        .iter()
        .map(|p| Some(system.place(number(p, 0)?, number(p, 8)?)))
        .collect()
}

/// One record's contents. The kinds with heights (Z) and measures (M) have the same fields first,
/// theirs after the points (pages 10 to 20).
fn shape(b: &[u8], system: System, name: &str, out: &mut Vec<Shape>) -> Result<(), String> {
    let damaged = || "this shapefile is damaged or cut short".to_string();
    match little(b, 0).ok_or_else(damaged)? {
        0 => {}
        1 | 11 | 21 => out.extend(points(b, system, 4, 1).ok_or_else(damaged)??.into_iter().map(|p| point(name, p))),
        8 | 18 | 28 => {
            let n = count(b, 36).ok_or_else(damaged)?;
            out.extend(points(b, system, 40, n).ok_or_else(damaged)??.into_iter().map(|p| point(name, p)));
        }
        kind @ (3 | 13 | 23 | 5 | 15 | 25) => {
            let parts = parts(b, system).ok_or_else(damaged)??;
            if matches!(kind, 3 | 13 | 23) {
                out.extend(parts.into_iter().filter_map(|p| line(name, p)));
            } else {
                polygons(name, parts, out);
            }
        }
        _ => return Err("this shapefile has 3D surfaces (MultiPatch), which can't be flown over as an area".into()),
    }
    Ok(())
}

/// The parts of a PolyLine or Polygon (tables 6 and 7): how many, how many points in all, where each
/// begins in them, the points.
fn parts(b: &[u8], system: System) -> Option<Result<Vec<Vec<LatLon>>, String>> {
    let (parts, n) = (count(b, 36)?, count(b, 40)?);
    // Not more than there is room for, before anything is made of that size.
    let first = 44usize.checked_add(parts.checked_mul(4)?)?;
    b.get(44..first)?;
    let all = match points(b, system, first, n)? {
        Ok(all) => all,
        Err(e) => return Some(Err(e)),
    };
    let start = |i: usize| if i == parts { Some(n) } else { count(b, 44 + 4 * i) };
    let part = |i: usize| all.get(start(i)?..start(i + 1)?).map(<[_]>::to_vec);
    (0..parts).map(part).collect::<Option<Vec<_>>>().map(Ok)
}

/// Twice a ring's area: positive counterclockwise.
fn turn(ring: &[LatLon]) -> f64 {
    let Some(&[lat0, lon0]) = ring.first() else { return 0.0 };
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .map(|(a, b)| (a[1] - lon0) * (b[0] - lat0) - (b[1] - lon0) * (a[0] - lat0))
        .sum()
}

fn inside(ring: &[LatLon], [lat, lon]: LatLon) -> bool {
    let sides = ring.iter().zip(ring.iter().cycle().skip(1));
    let crossed = sides.filter(|(a, b)| (a[0] > lat) != (b[0] > lat) && lon < (b[1] - a[1]) * (lat - a[0]) / (b[0] - a[0]) + a[1]);
    crossed.count() % 2 == 1
}

/// Outer rings run clockwise, holes counterclockwise, in any order (pages 8 and 9): each hole goes
/// with the ring around it.
fn polygons(name: &str, rings: Vec<Vec<LatLon>>, out: &mut Vec<Shape>) {
    let rings: Vec<_> = rings.into_iter().filter_map(open).collect();
    let (mut outer, mut holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|r| turn(r) <= 0.0);
    if outer.is_empty() {
        // Written the wrong way round, as some programs do.
        std::mem::swap(&mut outer, &mut holes);
    }
    let mut found: Vec<(Vec<LatLon>, Vec<Vec<LatLon>>)> = outer.into_iter().map(|r| (r, Vec::new())).collect();
    for h in holes {
        // A hole may touch the ring around it at corners: most of its corners are inside. Of rings in
        // rings, the smallest.
        let around = |ring: &[LatLon]| 2 * h.iter().filter(|p| inside(ring, **p)).count() > h.len();
        let ring = found
            .iter_mut()
            .filter(|f| around(&f.0))
            .min_by(|a, b| turn(&a.0).abs().total_cmp(&turn(&b.0).abs()));
        if let Some(f) = ring {
            f.1.push(h);
        }
    }
    out.extend(found.into_iter().map(|(r, holes)| polygon(name, r, holes)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const WGS84: &str =
        r#"GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]]"#;

    fn prj(text: &str) -> Beside {
        Beside {
            prj: Some(text.into()),
            dbf: None,
        }
    }

    /// A file of these records' contents.
    fn file(records: &[Vec<u8>]) -> Vec<u8> {
        let mut f = vec![0; HEADER];
        f[..4].copy_from_slice(&9994i32.to_be_bytes());
        for (i, r) in records.iter().enumerate() {
            f.extend((i as i32 + 1).to_be_bytes());
            f.extend((r.len() as i32 / 2).to_be_bytes());
            f.extend(r);
        }
        f
    }

    fn xy(p: &[(f64, f64)]) -> Vec<u8> {
        p.iter().flat_map(|p| [p.0.to_le_bytes(), p.1.to_le_bytes()].concat()).collect()
    }

    fn of_parts(kind: i32, parts: &[&[(f64, f64)]]) -> Vec<u8> {
        let mut b = kind.to_le_bytes().to_vec();
        b.extend([0; 32]);
        b.extend((parts.len() as i32).to_le_bytes());
        b.extend((parts.concat().len() as i32).to_le_bytes());
        let mut at = 0i32;
        for p in parts {
            b.extend(at.to_le_bytes());
            at += p.len() as i32;
        }
        b.extend(xy(&parts.concat()));
        b
    }

    const OUTER: [(f64, f64); 5] = [(-87.0, 41.0), (-87.0, 42.0), (-86.0, 42.0), (-86.0, 41.0), (-87.0, 41.0)];
    /// Counterclockwise, from a corner of the outer ring.
    const HOLE: [(f64, f64); 4] = [(-87.0, 41.0), (-86.5, 41.2), (-86.5, 41.5), (-87.0, 41.0)];
    const FAR: [(f64, f64); 4] = [(10.0, 50.0), (10.0, 51.0), (11.0, 51.0), (10.0, 50.0)];

    #[test]
    fn polygons_get_their_own_holes_and_lines_their_parts() {
        let mut with_z = of_parts(15, &[&FAR]);
        with_z.extend([0; 16 + 4 * 8]); // the heights, after the points
        let mut dot = 1i32.to_le_bytes().to_vec();
        dot.extend(xy(&[(-87.0, 41.0)]));
        let f = file(&[
            of_parts(5, &[&HOLE, &FAR, &OUTER]),
            0i32.to_le_bytes().to_vec(),
            with_z,
            of_parts(3, &[&HOLE, &FAR]),
            dot,
        ]);
        let s = parse(&f, &prj(WGS84)).unwrap();
        assert_eq!(s.len(), 6);
        let holes = |s: &Shape| match s {
            Shape::Polygon { outer, holes, .. } => (outer[0], outer.len(), holes.len()),
            _ => panic!(),
        };
        assert_eq!(holes(&s[0]), ([50.0, 10.0], 3, 0));
        assert_eq!(holes(&s[1]), ([41.0, -87.0], 4, 1));
        assert_eq!(holes(&s[2]), ([50.0, 10.0], 3, 0));
        assert!(matches!(&s[3], Shape::Line { points, .. } if points.len() == 4));
        assert!(matches!(&s[5], Shape::Point { lat: 41.0, lon: -87.0, .. }));
        // The wrong way round is an area all the same.
        let mut back = OUTER;
        back.reverse();
        assert_eq!(holes(&parse(&file(&[of_parts(5, &[&back])]), &prj(WGS84)).unwrap()[0]).1, 4);
    }

    #[test]
    fn only_wgs_84_is_taken() {
        let f = file(&[of_parts(5, &[&OUTER])]);
        assert!(parse(&f, &Beside::default()).unwrap_err().contains(".prj"));
        let utm = format!(r#"PROJCS["WGS_1984_UTM_Zone_16N",{WGS84},PROJECTION["Transverse_Mercator"]]"#);
        assert!(parse(&f, &prj(&utm)).unwrap_err().contains("WGS_1984_UTM_Zone_16N"));
        let nad27 = r#"GEOGCS["NAD27",DATUM["North_American_Datum_1927",SPHEROID["Clarke 1866",6378206.4,294.97],TOWGS84[0,0,0]]] WGS84"#;
        assert!(parse(&f, &prj(nad27)).unwrap_err().contains("NAD27"));
        let wkt2 = r#"GEOGCRS["WGS 84",DATUM["World Geodetic System 1984",ELLIPSOID["WGS 84",6378137,298.257]]]"#;
        assert!(parse(&f, &prj(wkt2)).is_ok());
        let meters = file(&[of_parts(5, &[&[(4e5, 4e6), (4e5, 5e6), (5e5, 5e6), (4e5, 4e6)]])]);
        assert!(parse(&meters, &prj(WGS84)).unwrap_err().contains("EPSG:4326"));
        let utm = format!(
            r#"PROJCS["WGS_1984_UTM_Zone_16N",{WGS84},PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",0.0],
            PARAMETER["Central_Meridian",-87.0],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#
        );
        let mut dot = 1i32.to_le_bytes().to_vec();
        dot.extend(xy(&[(449_494.589, 4_634_344.729)]));
        let s = parse(&file(&[dot]), &prj(&utm)).unwrap();
        assert!(matches!(s[0], Shape::Point { lat, lon, .. } if (lat - 41.8594).abs() < 1e-6 && (lon + 87.6085).abs() < 1e-6));
    }

    #[test]
    fn shapes_have_the_names_of_the_table_beside_them() {
        let f = file(&[of_parts(5, &[&FAR, &OUTER]), 0i32.to_le_bytes().to_vec(), of_parts(3, &[&HOLE])]);
        let dbf = dbf::tests::table(&[("NAME", 8)], &[&[b"Two"], &[b"Nowhere"], &[b"Road"]]);
        let beside = Beside { dbf: Some(dbf), ..prj(WGS84) };
        let names = |s: Vec<Shape>| -> Vec<String> {
            let name = |s| match s {
                Shape::Polygon { name, .. } | Shape::Line { name, .. } | Shape::Point { name, .. } => name,
            };
            s.into_iter().map(name).collect()
        };
        assert_eq!(names(parse(&f, &beside).unwrap()), ["Two", "Two", "Road"]);
        // Of other shapes: none rather than the wrong ones.
        let one = file(&[of_parts(5, &[&OUTER])]);
        assert_eq!(names(parse(&one, &beside).unwrap()), [""]);
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        let f = file(&[of_parts(5, &[&OUTER, &HOLE])]);
        assert!(parse(b"PK", &prj(WGS84)).is_err());
        for cut in HEADER + RECORD..f.len() {
            assert!(parse(&f[..cut], &prj(WGS84)).is_err(), "{cut}");
        }
        // Any one number replaced by a huge or negative one.
        for at in (HEADER..f.len() - 4).step_by(4) {
            for n in [i32::MAX, -1] {
                let mut bad = f.clone();
                bad[at..at + 4].copy_from_slice(&n.to_le_bytes());
                let _ = parse(&bad, &prj(WGS84));
            }
        }
    }
}
