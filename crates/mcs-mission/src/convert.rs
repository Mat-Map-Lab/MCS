//! Converting plans between file formats, without I/O (the `mcs-convert` command-line tool reads
//! and writes the files; the app has its own buttons for the same formats). Every format is read
//! into a [`PlanFile`] and written from one; what a format can't hold is reported, never dropped
//! silently.

use std::path::Path;

use crate::gis;
use crate::kml::Shape;
use crate::mission_commands::command;
use crate::missionfile::{self, ExportFormat, LoadedFile, MapOverlay, PlanFile, PlanRow};
use crate::qgcplan::QgcVehicle;
use crate::{Mission, MissionItem, MissionKind, wpfile};

/// A file format, by what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `.mission`: the whole plan.
    Mission,
    /// QGroundControl `.plan`.
    Qgc,
    /// Google Earth `.kml` (read: `.kmz` too).
    Kml,
    /// `.geojson` / `.json`.
    GeoJson,
    /// `.gpx`, from GPS receivers; only read.
    Gpx,
    /// A `.shp`, or a `.zip` with some in it; only read.
    Shapefile,
    /// QGC WPL 110 holding one list (`.waypoints` / `.txt`: the mission; `.fence`; `.rally`).
    Waypoints(MissionKind),
}

impl Format {
    /// The format a file name says, by its extension.
    pub fn of(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "mission" => Format::Mission,
            "plan" => Format::Qgc,
            "kml" | "kmz" => Format::Kml,
            "geojson" | "json" => Format::GeoJson,
            "gpx" => Format::Gpx,
            "shp" | "zip" => Format::Shapefile,
            "waypoints" | "txt" => Format::Waypoints(MissionKind::Mission),
            "fence" => Format::Waypoints(MissionKind::Fence),
            "rally" => Format::Waypoints(MissionKind::Rally),
            _ => return None,
        })
    }

    /// The same, but for a `.json` file, which can be a mission or a QGroundControl plan too: by what is in it.
    pub fn of_file(path: &Path, bytes: &[u8]) -> Option<Format> {
        let format = Format::of(path)?;
        if format != Format::GeoJson {
            return Some(format);
        }
        #[derive(serde::Deserialize)]
        struct Header {
            format: Option<serde_json::Value>,
            #[serde(rename = "fileType")]
            file_type: Option<serde_json::Value>,
        }
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let is = |v: &Option<serde_json::Value>, text: &str| v.as_ref().is_some_and(|v| v == text);
        // As `wpfile::parse` takes it.
        let waypoints = bytes.trim_ascii_start().get(..7).is_some_and(|b| b.eq_ignore_ascii_case(b"QGC WPL"));
        Some(match serde_json::from_slice::<Header>(bytes) {
            Ok(h) if is(&h.file_type, "Plan") => Format::Qgc,
            Ok(h) if is(&h.format, missionfile::FORMAT) => Format::Mission,
            Err(_) if waypoints => Format::Waypoints(MissionKind::Mission),
            _ => format,
        })
    }

    /// Areas, lines and points, not a plan's own parts: read with [`gis::read`].
    pub fn has_shapes(self) -> bool {
        matches!(self, Format::Kml | Format::GeoJson | Format::Shapefile | Format::Gpx)
    }

    /// Its name, for messages.
    pub fn name(self) -> &'static str {
        match self {
            Format::Mission => ".mission",
            Format::Qgc => "QGroundControl .plan",
            Format::Kml => "KML",
            Format::GeoJson => "GeoJSON",
            Format::Shapefile => "shapefile",
            Format::Gpx => "GPX",
            Format::Waypoints(MissionKind::Mission) => ".waypoints",
            Format::Waypoints(MissionKind::Fence) => ".fence",
            Format::Waypoints(MissionKind::Rally) => ".rally",
        }
    }
}

/// How the shapes of a file ([`Format::has_shapes`]) are taken into a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KmlAs {
    /// A map overlay (drawn for reference).
    Overlay,
    /// Fence inclusion polygons.
    Inclusion,
    /// Fence exclusion polygons.
    Exclusion,
}

/// Which list a command belongs in (unknown commands: the mission).
fn kind_of(it: &MissionItem) -> MissionKind {
    command(it.command).map(|c| c.kind).unwrap_or(MissionKind::Mission)
}

/// A `.waypoints` file's items sorted into the three lists (Mission Planner saves all three in
/// the same format); home stays the mission's.
pub fn plan_from_waypoints(m: Mission) -> PlanFile {
    let mut p = PlanFile {
        home: m.home.map(PlanRow::plain),
        ..Default::default()
    };
    for it in m.items {
        match kind_of(&it) {
            MissionKind::Mission => p.mission.push(PlanRow::plain(it)),
            MissionKind::Fence => p.fence.push(PlanRow::plain(it)),
            MissionKind::Rally => p.rally.push(PlanRow::plain(it)),
        }
    }
    p
}

/// A flight log, by its file name (its contents are binary, read by other crates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// ArduPilot DataFlash (`.bin`, `.log`): the mission as stored (CMD).
    DataFlash,
    /// Telemetry log (`.tlog`): the lists transferred while it was recorded.
    Telemetry,
}

/// The flight log a file name says, if it is one.
pub fn log_kind(path: &Path) -> Option<LogKind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "bin" | "log" => Some(LogKind::DataFlash),
        "tlog" => Some(LogKind::Telemetry),
        _ => None,
    }
}

/// Lists found in a flight log joined into one, as a combined `.waypoints` file holds them
/// (home first; [`plan_from_waypoints`] sorts them back out).
pub fn join_lists(lists: [Option<Mission>; 3]) -> Mission {
    let mut out = Mission::default();
    for m in lists.into_iter().flatten() {
        out.home = out.home.or(m.home);
        out.items.extend(m.items);
    }
    out
}

/// A file's text read as a plan, by its contents (`.mission`, `.plan` or `.waypoints`), with what
/// didn't come over.
pub fn read_text(text: &str) -> Result<(PlanFile, Vec<String>), String> {
    Ok(match missionfile::parse_any(text)? {
        LoadedFile::Plan { plan, unknown } => (plan, unknown.warning().into_iter().collect()),
        LoadedFile::Qgc { plan, warnings } => (plan, warnings),
        LoadedFile::Waypoints { mission } => (plan_from_waypoints(mission), Vec::new()),
        LoadedFile::Log { mission, warnings } => (plan_from_waypoints(mission), warnings),
    })
}

/// The shapes of a file ([`gis::read`]) as a plan: an overlay named `name`, or fence polygons (its
/// lines and points then can't be used, which is reported).
pub fn read_shapes(format: Format, bytes: &[u8], beside: &gis::Beside, name: &str, how: KmlAs) -> Result<(PlanFile, Vec<String>), String> {
    let shapes = gis::read(format, bytes, beside)?;
    let mut p = PlanFile::default();
    let mut warn = Vec::new();
    match how {
        KmlAs::Overlay => p.overlays.push(MapOverlay {
            id: 1,
            name: name.into(),
            file: name.into(),
            color: "#00e5ff".into(),
            visible: true,
            locked: false,
            shapes,
        }),
        KmlAs::Inclusion | KmlAs::Exclusion => {
            let cmd = if how == KmlAs::Inclusion { 5001 } else { 5002 };
            let mut skipped = 0;
            for s in shapes {
                match s {
                    Shape::Polygon { outer, holes, .. } if outer.len() >= 3 => {
                        if !holes.is_empty() {
                            warn.push("A polygon's holes were left out (a fence polygon has none).".into());
                        }
                        let n = outer.len() as f64;
                        p.fence.extend(outer.iter().map(|&[lat, lon]| {
                            PlanRow::plain(MissionItem {
                                command: cmd,
                                frame: 0,
                                param1: n,
                                param2: 0.0,
                                param3: 0.0,
                                param4: 0.0,
                                x: lat,
                                y: lon,
                                z: 0.0,
                                autocontinue: true,
                            })
                        }));
                    }
                    _ => skipped += 1,
                }
            }
            if skipped > 0 {
                warn.push(format!("{skipped} line(s) / point(s) were left out: only polygons make a fence."));
            }
        }
    }
    Ok((p, warn))
}

/// Only these lists of a plan (the others emptied; surveys go with the mission, overlays,
/// ground stations and runways too).
pub fn keep_only(mut p: PlanFile, lists: &[MissionKind]) -> PlanFile {
    if !lists.contains(&MissionKind::Mission) {
        p.mission.clear();
        p.surveys.clear();
        p.overlays.clear();
        p.gcs = Default::default();
        p.runways.clear();
    }
    if !lists.contains(&MissionKind::Fence) {
        p.fence.clear();
    }
    if !lists.contains(&MissionKind::Rally) {
        p.rally.clear();
    }
    p
}

/// One list as a `.waypoints` file (with the mission's home line, as Mission Planner writes it).
pub fn list_as_waypoints(p: &PlanFile, kind: MissionKind) -> String {
    let rows = match kind {
        MissionKind::Mission => &p.mission,
        MissionKind::Fence => &p.fence,
        MissionKind::Rally => &p.rally,
    };
    wpfile::write(&Mission {
        home: p.home.as_ref().map(|h| h.item.clone()),
        items: rows.iter().map(|r| r.item.clone()).collect(),
    })
}

/// What `.waypoints` files of `kinds` (one list, or the Mission Planner set) can't hold of the
/// plan: the same checks for one file and for the set.
pub fn waypoints_losses(p: &PlanFile, kinds: &[MissionKind]) -> Vec<String> {
    let mut warn = Vec::new();
    if kinds.contains(&MissionKind::Mission) && !p.surveys.is_empty() {
        warn.push("Surveys were written as their waypoints.".into());
    }
    if !p.overlays.is_empty() {
        warn.push("Map overlays aren't in .waypoints files.".into());
    }
    if !p.gcs.points.is_empty() {
        warn.push("Ground stations (Antenna LOS) aren't in .waypoints files.".into());
    }
    if !p.runways.is_empty() {
        warn.push("Runways aren't in .waypoints files.".into());
    }
    // Every .waypoints file carries home (list_as_waypoints), so its locks are lost with any list.
    let locked = |k: MissionKind| {
        let rows = match k {
            MissionKind::Mission => &p.mission,
            MissionKind::Fence => &p.fence,
            MissionKind::Rally => &p.rally,
        };
        rows.iter().any(|r| !r.locks.is_empty())
    };
    if p.home.as_ref().is_some_and(|h| !h.locks.is_empty()) || kinds.iter().any(|&k| locked(k)) {
        warn.push("Locks aren't in .waypoints files.".into());
    }
    warn
}

/// The plan as a file of `format`, with what it couldn't hold. `name`: the plan's title where
/// the format has one; `generator`: what wrote it (`.mission`).
pub fn write(p: &PlanFile, format: Format, name: &str, vehicle: QgcVehicle, generator: &str) -> Result<(String, Vec<String>), String> {
    Ok(match format {
        Format::Mission => (missionfile::write(p, generator)?, Vec::new()),
        Format::Qgc => missionfile::export(p, ExportFormat::Qgc, name, vehicle),
        Format::Kml => missionfile::export(p, ExportFormat::Kml, name, vehicle),
        Format::GeoJson => missionfile::export(p, ExportFormat::GeoJson, name, vehicle),
        Format::Shapefile | Format::Gpx => return Err(format!("a {} file is read, not written: write a .kml or .geojson", format.name())),
        Format::Waypoints(kind) => {
            let mut warn = Vec::new();
            let others = [
                (MissionKind::Mission, p.mission.len()),
                (MissionKind::Fence, p.fence.len()),
                (MissionKind::Rally, p.rally.len()),
            ];
            for (k, n) in others {
                if k != kind && n > 0 {
                    warn.push(format!(
                        "The {} ({n} items) isn't in a {} file: write it with its own (or use --split).",
                        k.noun(),
                        format.name()
                    ));
                }
            }
            warn.extend(waypoints_losses(p, &[kind]));
            (list_as_waypoints(p, kind), warn)
        }
    })
}

/// What a plan holds, in one line.
pub fn summary(p: &PlanFile) -> String {
    let home = match &p.home {
        Some(h) => format!("home {:.7}, {:.7} at {} m", h.item.x, h.item.y, h.item.z),
        None => "no home".into(),
    };
    format!(
        "{home}; {} mission, {} fence, {} rally item(s); {} survey(s); {} overlay(s)",
        p.mission.len(),
        p.fence.len(),
        p.rally.len(),
        p.surveys.len(),
        p.overlays.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qgcplan::QgcFamily;

    const PLANE: QgcVehicle = QgcVehicle {
        family: QgcFamily::Plane,
        px4: false,
    };
    const WPL: &str = "QGC WPL 110\n\
        0\t1\t0\t16\t0\t0\t0\t0\t-35.3632621\t149.1652374\t584.090000\t1\n\
        1\t0\t3\t16\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.35900000\t149.16400000\t100.000000\t1\n\
        2\t0\t0\t5001\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.35000000\t149.16000000\t0.000000\t1\n\
        3\t0\t0\t5001\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.36000000\t149.16000000\t0.000000\t1\n\
        4\t0\t0\t5001\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.36000000\t149.17000000\t0.000000\t1\n\
        5\t0\t3\t5100\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.37000000\t149.17000000\t80.000000\t1\n";

    #[test]
    fn formats_by_extension() {
        assert_eq!(Format::of(Path::new("a.MISSION")), Some(Format::Mission));
        assert_eq!(Format::of(Path::new("dir/a.plan")), Some(Format::Qgc));
        assert_eq!(Format::of(Path::new("a.kmz")), Some(Format::Kml));
        assert_eq!(Format::of(Path::new("a.txt")), Some(Format::Waypoints(MissionKind::Mission)));
        assert_eq!(Format::of(Path::new("a.rally")), Some(Format::Waypoints(MissionKind::Rally)));
        assert_eq!(Format::of(Path::new("a.json")), Some(Format::GeoJson));
        assert_eq!(Format::of(Path::new("noext")), None);
        // A .json is what is in it.
        let json = |text: &str| Format::of_file(Path::new("a.json"), text.as_bytes()).unwrap();
        assert_eq!(json(&missionfile::write(&PlanFile::default(), "MCS").unwrap()), Format::Mission);
        assert_eq!(json("\u{feff}{\"fileType\":\"Plan\",\"mission\":{}}"), Format::Qgc);
        assert_eq!(json(r#"{"fileType":"Plan","format":5}"#), Format::Qgc);
        for text in ["QGC WPL 110\n", "\n  qgc wpl 110\n"] {
            assert!(wpfile::parse(text).is_ok());
            assert_eq!(json(text), Format::Waypoints(MissionKind::Mission));
        }
        for shapes in [r#"{"type":"Point","coordinates":[1,2]}"#, "{", r#"{"format":5}"#] {
            assert_eq!(json(shapes), Format::GeoJson, "{shapes}");
        }
        assert_eq!(Format::of_file(Path::new("a.kml"), b"{\"fileType\":\"Plan\"}"), Some(Format::Kml));
    }

    #[test]
    fn a_combined_waypoints_file_is_sorted_into_lists() {
        let (p, warn) = read_text(WPL).unwrap();
        assert!(warn.is_empty());
        assert_eq!((p.mission.len(), p.fence.len(), p.rally.len()), (1, 3, 1));
        assert_eq!(
            summary(&p),
            "home -35.3632621, 149.1652374 at 584.09 m; 1 mission, 3 fence, 1 rally item(s); 0 survey(s); 0 overlay(s)"
        );
    }

    #[test]
    fn one_list_out_warns_about_the_others() {
        let (p, _) = read_text(WPL).unwrap();
        let (text, warn) = write(&p, Format::Waypoints(MissionKind::Fence), "x", PLANE, "test").unwrap();
        assert_eq!(read_text(&text).unwrap().0.fence.len(), 3);
        assert_eq!(warn.len(), 2, "{warn:?}"); // mission and rally aren't in it
        let only = keep_only(p, &[MissionKind::Fence]);
        let (_, warn) = write(&only, Format::Waypoints(MissionKind::Fence), "x", PLANE, "test").unwrap();
        assert!(warn.is_empty(), "{warn:?}");
        // Every .waypoints file carries home: its locks are lost with a fence file too.
        let mut locked = only;
        locked
            .home
            .get_or_insert_with(|| crate::missionfile::PlanRow::plain(crate::MissionItem::home(1.0, 2.0, 3.0)))
            .locks = vec![crate::missionfile::LockAttr::Bearing];
        let (_, warn) = write(&locked, Format::Waypoints(MissionKind::Fence), "x", PLANE, "test").unwrap();
        assert_eq!(warn, vec!["Locks aren't in .waypoints files.".to_string()]);
    }

    #[test]
    fn every_format_reads_back() {
        let (p, _) = read_text(WPL).unwrap();
        for f in [Format::Mission, Format::Qgc] {
            let (text, warn) = write(&p, f, "x", PLANE, "test").unwrap();
            assert!(warn.is_empty(), "{f:?}: {warn:?}");
            let back = read_text(&text).unwrap().0;
            assert_eq!((back.mission.len(), back.fence.len(), back.rally.len()), (1, 3, 1), "{f:?}");
        }
        let (kml_text, _) = write(&p, Format::Kml, "x", PLANE, "test").unwrap();
        let (fence, warn) = read_shapes(Format::Kml, kml_text.as_bytes(), &gis::Beside::default(), "x.kml", KmlAs::Exclusion).unwrap();
        assert_eq!(fence.fence.len(), 3);
        assert!(fence.fence.iter().all(|r| r.item.command == 5002));
        assert_eq!(warn.len(), 1); // the path and points
        let (ov, _) = read_shapes(Format::Kml, kml_text.as_bytes(), &gis::Beside::default(), "x.kml", KmlAs::Overlay).unwrap();
        assert_eq!(ov.overlays[0].name, "x.kml");
    }
}
