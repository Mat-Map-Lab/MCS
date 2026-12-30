//! The mission's files: what each kind holds and what is made of it. Reading and writing them is off the UI thread, in `crate::mission_ui`.

use mcs_ui::tr;
use std::path::{Path, PathBuf};

use mcs_mission::convert::{self, Format, LogKind};
use mcs_mission::gis;
use mcs_mission::kml::Shape;
use mcs_mission::missionfile::{self, LoadedFile, PlanFile};
use mcs_mission::newer::Unknown;
use mcs_mission::qgcplan::QgcVehicle;
use mcs_mission::{Mission, MissionKind};
use mcs_vehicle::mission as protocol;

use super::overlay_ui::plural;
use crate::plan::{KINDS, Plan, ShapesTaken};

pub const GENERATOR: &str = concat!("MCS ", env!("CARGO_PKG_VERSION"));

/// A mission, a list or a flight log with one in it.
fn read(path: &Path) -> Result<LoadedFile, String> {
    match convert::log_kind(path) {
        Some(LogKind::DataFlash) => {
            let (mission, warnings) = mcs_dataflash::log::Log::open(path)?.mission_items();
            Ok(LoadedFile::Log { mission, warnings })
        }
        Some(LogKind::Telemetry) => {
            let lists = protocol::from_tlog(&std::fs::read(path).map_err(|e| e.to_string())?);
            let lists = [lists.mission, lists.fence, lists.rally];
            let none = lists.iter().all(Option::is_none);
            let warning = "The log holds no complete mission, fence or rally point transfer.";
            Ok(LoadedFile::Log {
                mission: convert::join_lists(lists),
                warnings: none.then(|| warning.to_string()).into_iter().collect(),
            })
        }
        None => missionfile::parse_any(&std::fs::read_to_string(path).map_err(|e| e.to_string())?),
    }
}

/// What a file has for a mission.
pub enum Contents {
    /// `unknown`: what was left out of a .mission file, as this MCS doesn't know it.
    Parts {
        file: Box<PlanFile>,
        warnings: Vec<String>,
        unknown: Unknown,
    },
    Shapes(Vec<Shape>),
}

/// A whole mission, to open, and what in it this MCS doesn't know.
pub fn read_mission(path: &Path) -> Result<(PlanFile, Unknown), String> {
    if convert::log_kind(path).is_some() {
        return Err("a flight log: open it on REVIEW, or use File > Import into mission".into());
    }
    match read(path)? {
        LoadedFile::Plan { plan, unknown } => Ok((plan, unknown)),
        _ => Err("not a .mission file: use File > Import into mission".into()),
    }
}

/// Any file with parts of a mission, to import.
pub fn read_parts(path: &Path) -> Result<Contents, String> {
    if Format::of(path).is_some_and(Format::has_shapes) {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        // A .json can be a mission.
        let Some(format) = Format::of_file(path, &bytes).filter(|f| f.has_shapes()) else {
            return parts(read(path)?);
        };
        let beside = gis::Beside::read(|ending| std::fs::read(path.with_extension(ending)).ok());
        return gis::read(format, &bytes, &beside).map(Contents::Shapes);
    }
    parts(read(path)?)
}

fn parts(file: LoadedFile) -> Result<Contents, String> {
    let mut left_out = Unknown::default();
    let (file, warnings) = match file {
        LoadedFile::Plan { plan, unknown } => {
            left_out = unknown;
            (plan, Vec::new())
        }
        LoadedFile::Qgc { plan, warnings } => (plan, warnings),
        LoadedFile::Waypoints { mission } => (sorted(&mission), Vec::new()),
        LoadedFile::Log { mission, warnings } => (sorted(&mission), warnings),
    };
    if counts(&file) == [0; 3] && elements(&file) == 0 {
        return Err(warnings
            .into_iter()
            .chain(left_out.warning())
            .next()
            .unwrap_or_else(|| "there is nothing in it".into()));
    }
    Ok(Contents::Parts {
        file: Box::new(file),
        warnings,
        unknown: left_out,
    })
}

/// By [`KINDS`].
pub fn counts(f: &PlanFile) -> [usize; 3] {
    [f.mission.len(), f.fence.len(), f.rally.len()]
}

/// Runways, ground stations and overlays; the surveys go with the commands.
pub fn elements(f: &PlanFile) -> usize {
    f.runways.len() + f.gcs.points.len() + f.overlays.len()
}

pub fn format_name(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mission") => tr!("MCS mission"),
        Some("plan") => tr!("QGroundControl plan"),
        Some("kml" | "kmz") => "Google Earth",
        Some("geojson" | "json") => "GeoJSON",
        Some("gpx") => "GPX",
        Some("shp" | "zip") => tr!("file format: ESRI shapefile" => "shapefile"),
        Some("bin" | "log" | "tlog") => tr!("flight log"),
        _ => tr!("waypoint file (Mission Planner)"),
    }
}

pub fn shape_name(s: &Shape) -> &str {
    match s {
        Shape::Polygon { name, .. } | Shape::Line { name, .. } | Shape::Point { name, .. } => name,
    }
}

/// "2 fence zones, 1 hole made an exclusion zone, 3 shapes in an overlay".
pub fn taken(t: &ShapesTaken) -> String {
    let parts = [
        (t.zones, tr!("{n} fence zone" | "{n} fence zones" % t.zones)),
        (t.holes, tr!("{n} hole made an exclusion zone" | "{n} holes made exclusion zones" % t.holes)),
        (t.surveys, tr!("{n} survey" | "{n} surveys" % t.surveys)),
        (
            t.survey_holes,
            tr!("{n} hole that its survey flies over" | "{n} holes that their surveys fly over" % t.survey_holes),
        ),
        (
            t.simplified.0,
            tr!("{from} points of long lines simplified to {to}", from = t.simplified.0, to = t.simplified.1),
        ),
        (t.overlay, tr!("{n} shape in an overlay" | "{n} shapes in an overlay" % t.overlay)),
        (t.left, tr!("{n} shape left out" | "{n} shapes left out" % t.left)),
    ];
    parts.into_iter().filter(|p| p.0 > 0).map(|p| p.1).collect::<Vec<_>>().join(", ")
}

/// The same for the Messages panel.
pub fn taken_in_english(t: &ShapesTaken) -> String {
    let parts = [
        (t.zones, plural(t.zones, "fence zone", "fence zones")),
        (t.holes, plural(t.holes, "hole made an exclusion zone", "holes made exclusion zones")),
        (t.surveys, plural(t.surveys, "survey", "surveys")),
        (
            t.survey_holes,
            plural(t.survey_holes, "hole that its survey flies over", "holes that their surveys fly over"),
        ),
        (
            t.simplified.0,
            format!("{} points of long lines simplified to {}", t.simplified.0, t.simplified.1),
        ),
        (t.overlay, plural(t.overlay, "shape in an overlay", "shapes in an overlay")),
        (t.left, plural(t.left, "shape left out", "shapes left out")),
    ];
    parts.into_iter().filter(|p| p.0 > 0).map(|p| p.1).collect::<Vec<_>>().join(", ")
}

/// What is written where.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Save {
    /// The whole plan (.mission).
    Plan,
    /// One list (.waypoints).
    List(MissionKind),
    /// Three files with one name (.waypoints, .fence, .rally).
    Set,
    Qgc,
    Kml,
    GeoJson,
}

/// The name offered for a copy beside a mission's file: "field copy.mission".
pub fn copy_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem} copy.mission"))
}

/// So many earlier versions are kept of the files with one name.
const VERSIONS: usize = 20;

/// Keep what a mission's file has in it, before it is written over: "field 2026-12-08 14-03-22.mission"
/// in this folder.
pub fn keep_version(dir: &Path, file: &Path, there: &[u8]) -> std::io::Result<()> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stamp = mcs_util::local_time::now().file_stamp();
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{stem} {stamp}.mission")
        } else {
            format!("{stem} {stamp} {n}.mission")
        };
        match mcs_util::file::write_new(&dir.join(name), there) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            r => break r?,
        }
    }
    let mut old: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| is_version(&n.to_string_lossy(), &stem)))
        .collect();
    old.sort();
    for p in old.iter().rev().skip(VERSIONS) {
        // One more than wanted does no harm.
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

/// Whether [`keep_version`] made this name for a file with that stem ("field", not "field 2").
fn is_version(name: &str, stem: &str) -> bool {
    let stamp = name
        .strip_prefix(stem)
        .and_then(|n| n.strip_prefix(' '))
        .and_then(|n| n.strip_suffix(".mission"));
    stamp.is_some_and(|s| {
        let (time, n) = (s.get(..19), s.get(19..).unwrap_or_default());
        let shape = |t: &str| {
            t.bytes()
                .zip(b"0000-00-00 00-00-00")
                .all(|(c, as_in)| if *as_in == b'0' { c.is_ascii_digit() } else { c == *as_in })
        };
        time.is_some_and(shape) && (n.is_empty() || n.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()))
    })
}

impl Save {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Plan => "mission",
            Self::List(_) | Self::Set => "waypoints",
            Self::Qgc => "plan",
            Self::Kml => "kml",
            Self::GeoJson => "geojson",
        }
    }

    /// The name offered. `plan`: the plan's own file.
    pub fn name(self, plan: Option<&Path>) -> String {
        let list = |k| match k {
            MissionKind::Mission => "mission",
            MissionKind::Fence => "fence",
            MissionKind::Rally => "rally",
        };
        let own = plan.and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned());
        let stem = match self {
            Self::List(k) => list(k).to_string(),
            Self::Set => own.unwrap_or_else(|| "mission".into()),
            _ => own.unwrap_or_else(|| "mission".into()),
        };
        format!("{stem}.{}", self.extension())
    }

    /// The files written when `path` was picked, by [`KINDS`] for a set.
    pub fn paths(self, path: &Path) -> Vec<PathBuf> {
        if self != Self::Set {
            return vec![path.to_path_buf()];
        }
        let base = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("waypoints" | "txt" | "fence" | "rally") => path.with_extension(""),
            _ => path.to_path_buf(),
        };
        let with = |ext: &str| {
            let mut name = base.as_os_str().to_owned();
            name.push(ext);
            PathBuf::from(name)
        };
        [".waypoints", ".fence", ".rally"].map(with).to_vec()
    }

    /// Write them; what the format couldn't hold.
    pub fn write(self, path: &Path, plan: &PlanFile, vehicle: QgcVehicle) -> Result<Vec<String>, String> {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let whole = |format| convert::write(plan, format, &name, vehicle, GENERATOR);
        let put = |path: &Path, text: &str| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            mcs_util::file::write_synced(path, text.as_bytes()).map_err(|e| format!("{name}: {e}"))
        };
        let (text, warnings) = match self {
            Self::Plan => whole(Format::Mission)?,
            Self::Qgc => whole(Format::Qgc)?,
            Self::Kml => whole(Format::Kml)?,
            Self::GeoJson => whole(Format::GeoJson)?,
            Self::List(k) => (convert::list_as_waypoints(plan, k), convert::waypoints_losses(plan, &[k])),
            Self::Set => {
                for (k, path) in KINDS.into_iter().zip(self.paths(path)) {
                    put(&path, &convert::list_as_waypoints(plan, k))?;
                }
                return Ok(convert::waypoints_losses(plan, &KINDS));
            }
        };
        put(path, &text)?;
        Ok(warnings)
    }
}

/// Which list a command belongs in (unknown ones: the mission).
fn kind_of(command: u16) -> MissionKind {
    mcs_mission::mission_commands::command(command).map_or(MissionKind::Mission, |c| c.kind)
}

fn items(m: &Mission, k: MissionKind) -> Vec<mcs_mission::MissionItem> {
    m.items.iter().filter(|i| kind_of(i.command) == k).cloned().collect()
}

/// Mission Planner saves missions, fences and rally points in one format: each item to its list. The
/// home line of a fence or rally file is Mission Planner's home, not the mission's.
fn sorted(m: &Mission) -> PlanFile {
    let mut p = Plan::default();
    for k in KINDS {
        let items = items(m, k);
        if !items.is_empty() {
            let home = m.home.clone().filter(|_| k == MissionKind::Mission);
            p.replace(k, Mission { home, items });
        }
    }
    p.file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_versions_of_a_file_are_kept() {
        let dir = std::env::temp_dir().join(format!("mcs-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let others = ["field 2 2020-01-01 00-00-00.mission", "field notes.mission", "field.mission"];
        for name in others {
            std::fs::write(dir.join(name), "other").unwrap();
        }
        for day in 1..=VERSIONS {
            std::fs::write(dir.join(format!("field 2020-01-{day:02} 00-00-00.mission")), "old").unwrap();
        }
        keep_version(&dir, Path::new("C:/plans/field.mission"), b"new").unwrap();
        assert!(!dir.join("field 2020-01-01 00-00-00.mission").exists(), "the oldest goes");
        assert!(dir.join("field 2020-01-02 00-00-00.mission").exists());
        assert!(others.iter().all(|n| dir.join(n).exists()), "of other files, or not made here");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), VERSIONS + others.len());
        std::fs::remove_dir_all(dir).unwrap();
    }

    use mcs_mission::qgcplan::QgcFamily;

    const PLANE: QgcVehicle = QgcVehicle {
        family: QgcFamily::Plane,
        px4: false,
    };

    fn full() -> Plan {
        let mut p = Plan::default();
        p.set_home(41.0, -87.0, Some(180.0), None);
        p.add_waypoint(41.01, -87.0, true);
        p.add_waypoint(41.02, -87.01, true);
        p.add_circle(41.01, -87.0, true);
        p.add_rally(41.03, -87.0);
        p
    }

    fn at(p: &Plan) -> Vec<Vec<(u16, f64, f64, f64)>> {
        let of = |k| p.doc(k).rows().iter().map(|r| (r.item.command, r.item.x, r.item.y, r.item.z)).collect();
        KINDS.map(of).to_vec()
    }

    /// All of a file in place of what there is.
    fn put(plan: &mut Plan, path: &Path) {
        use crate::plan::{Parts, Take};
        let Contents::Parts { file, .. } = read_parts(path).unwrap() else { panic!() };
        let take = |n: usize| if n > 0 { Take::Replace } else { Take::Leave };
        let parts = Parts {
            lists: counts(&file).map(take),
            elements: take(elements(&file)),
        };
        plan.import(*file, parts, "x");
    }

    #[test]
    fn a_file_comes_back_as_saved_and_only_a_mission_is_opened() {
        let (dir, p) = (tempfile(), full());
        for how in [Save::Plan, Save::Qgc, Save::Set] {
            let path = dir.join(how.name(None));
            how.write(&path, &p.file(), PLANE).unwrap();
            let mut back = Plan::default();
            for f in how.paths(&path) {
                put(&mut back, &f);
            }
            assert_eq!(at(&back), at(&p), "{how:?}");
            assert_eq!(read_mission(&path).is_ok(), how == Save::Plan);
            assert!(back.path.is_none(), "an import is not the mission's file");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A shapefile's coordinate system is in the .prj beside it, its names in the .dbf.
    #[test]
    fn areas_come_from_gis_files() {
        let dir = std::env::temp_dir().join(format!("mcs-gis-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut shp = vec![0u8; 100];
        shp[..4].copy_from_slice(&9994i32.to_be_bytes());
        shp.extend([1i32.to_be_bytes(), 10i32.to_be_bytes(), 1i32.to_le_bytes()].concat());
        shp.extend([(-87.0f64).to_le_bytes(), 41.0f64.to_le_bytes()].concat());
        let path = dir.join("spot.shp");
        std::fs::write(&path, shp).unwrap();
        assert!(read_parts(&path).is_err_and(|e| e.contains(".prj")));
        std::fs::write(
            dir.join("spot.prj"),
            r#"GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]]]"#,
        )
        .unwrap();
        let Ok(Contents::Shapes(s)) = read_parts(&path) else { panic!() };
        assert!(matches!(&s[..], [Shape::Point { lat: 41.0, lon: -87.0, name, .. }] if name.is_empty()));
        // One field, NAME, of 4 letters, and one record.
        let mut dbf = vec![0u8; 64];
        (dbf[4], dbf[8], dbf[10]) = (1, 65, 5);
        dbf[32..36].copy_from_slice(b"NAME");
        (dbf[43], dbf[48]) = (b'C', 4);
        dbf.extend(b"\r Spot");
        std::fs::write(dir.join("spot.dbf"), dbf).unwrap();
        assert!(matches!(read_parts(&path), Ok(Contents::Shapes(s)) if matches!(&s[..], [Shape::Point { name, .. }] if name == "Spot")));
        let path = dir.join("spot.geojson");
        std::fs::write(&path, r#"{"type":"Point","coordinates":[-87,41]}"#).unwrap();
        assert!(matches!(read_parts(&path), Ok(Contents::Shapes(s)) if s.len() == 1));
        let path = dir.join("walk.gpx");
        std::fs::write(&path, r#"<gpx><wpt lat="41" lon="-87"/></gpx>"#).unwrap();
        assert!(matches!(read_parts(&path), Ok(Contents::Shapes(s)) if s.len() == 1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn tempfile() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcs-native-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_list_goes_where_it_belongs_and_an_empty_file_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("mcs-lists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = full();
        let path = dir.join("fence.waypoints");
        Save::List(MissionKind::Fence).write(&path, &p.file(), PLANE).unwrap();
        p.clear(MissionKind::Fence);
        put(&mut p, &path);
        assert_eq!(p.active(), MissionKind::Fence);
        assert_eq!(at(&p), at(&full()));
        assert_eq!(p.home().unwrap().z, 180.0);
        std::fs::write(&path, "QGC WPL 110\n").unwrap();
        assert!(read_parts(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
