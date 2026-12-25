//! The plan's files (src/mission/planFile.ts, kmlImport.ts): what each kind holds and what is made
//! of it. Reading and writing them is off the UI thread, in `crate::mission_ui`.

use std::path::{Path, PathBuf};

use mcs_mission::convert::{self, Format, LogKind};
use mcs_mission::kml::{self, Shape};
use mcs_mission::missionfile::{self, LoadedFile, PlanFile};
use mcs_mission::qgcplan::QgcVehicle;
use mcs_mission::{Mission, MissionKind};
use mcs_vehicle::mission as protocol;

use super::overlay_ui::plural;
use crate::plan::{KINDS, Mode, Plan};

pub(super) const GENERATOR: &str = concat!("MCS ", env!("CARGO_PKG_VERSION"));

/// A plan, a list or a flight log with one in it.
pub fn read(path: &Path) -> Result<LoadedFile, String> {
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

pub fn read_kml(path: &Path) -> Result<Vec<Shape>, String> {
    let shapes = kml::parse_bytes(&std::fs::read(path).map_err(|e| e.to_string())?)?;
    if shapes.is_empty() {
        return Err("no polygons, lines or points in it".into());
    }
    Ok(shapes)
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
}

impl Save {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Plan => "mission",
            Self::List(_) | Self::Set => "waypoints",
            Self::Qgc => "plan",
            Self::Kml => "kml",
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
            _ => own.unwrap_or_else(|| "plan".into()),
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
            Self::Plan => whole(Format::Mission),
            Self::Qgc => whole(Format::Qgc),
            Self::Kml => whole(Format::Kml),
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

/// Put a file's contents in the plan. What it held, and what to know about it.
pub fn open(plan: &mut Plan, path: &Path, file: LoadedFile) -> (String, Vec<String>) {
    let count = |m: usize, f: usize, r: usize| {
        let parts = [
            (m, plural(m, "mission item", "mission items")),
            (f, plural(f, "fence item", "fence items")),
            (r, plural(r, "rally point", "rally points")),
        ];
        let some: Vec<String> = parts.into_iter().filter(|p| p.0 > 0).map(|p| p.1).collect();
        if some.is_empty() { "nothing in it".into() } else { some.join(", ") }
    };
    match file {
        LoadedFile::Plan { plan: p } => {
            let what = count(p.mission.len(), p.fence.len(), p.rally.len());
            plan.open(p, Some(path.to_path_buf()));
            (what, Vec::new())
        }
        LoadedFile::Qgc { plan: p, warnings } => {
            let what = count(p.mission.len(), p.fence.len(), p.rally.len());
            // Save asks where: this isn't a file it can write.
            plan.open(p, None);
            (what, warnings)
        }
        LoadedFile::Waypoints { mission } => (lists(plan, mission, &count), Vec::new()),
        LoadedFile::Log { mission, warnings } => (lists(plan, mission, &count), warnings),
    }
}

/// Mission Planner saves missions, fences and rally points in one format: each kind found replaces
/// that list, and the panel shows the first of them.
fn lists(plan: &mut Plan, m: Mission, count: &dyn Fn(usize, usize, usize) -> String) -> String {
    let all = KINDS.map(|k| items(&m, k));
    let mut targets: Vec<usize> = (0..3).filter(|i| !all[*i].is_empty()).collect();
    let what = count(all[0].len(), all[1].len(), all[2].len());
    if targets.is_empty() {
        // An empty file (or only home) clears the list shown.
        targets = vec![KINDS.iter().position(|k| *k == plan.active()).unwrap_or(0)];
    }
    let shown = plan.mode().list().and_then(|k| KINDS.iter().position(|x| *x == k));
    for (i, items) in all.into_iter().enumerate().filter(|(i, _)| targets.contains(i)) {
        // The home line of a fence or rally file is Mission Planner's home: the mission keeps its own.
        let home = m.home.clone().filter(|_| i == 0);
        plan.replace(KINDS[i], Mission { home, items });
    }
    if !shown.is_some_and(|s| targets.contains(&s)) {
        plan.set_mode(Mode::from(KINDS[targets[0]]));
    }
    plan.fit = Some(Vec::new());
    what
}

/// "2 polygons, 1 line".
pub fn describe(shapes: &[Shape]) -> String {
    let mut n = [0usize; 3];
    for s in shapes {
        n[match s {
            Shape::Polygon { .. } => 0,
            Shape::Line { .. } => 1,
            Shape::Point { .. } => 2,
        }] += 1;
    }
    let parts = [
        (n[0], plural(n[0], "polygon", "polygons")),
        (n[1], plural(n[1], "line", "lines")),
        (n[2], plural(n[2], "point", "points")),
    ];
    parts.into_iter().filter(|p| p.0 > 0).map(|p| p.1).collect::<Vec<_>>().join(", ")
}

pub fn polygons(shapes: &[Shape]) -> usize {
    shapes.iter().filter(|s| matches!(s, Shape::Polygon { .. })).count()
}

/// The polygons as fence zones, one undo step. What was made.
pub fn kml_as_fence(plan: &mut Plan, shapes: &[Shape], inclusion: bool) -> String {
    let (mut rows, mut zones, mut gaps) = (Vec::new(), 0, 0);
    for s in shapes {
        let Shape::Polygon { outer, holes, .. } = s else { continue };
        rows.extend(plan.new_polygon_rows(outer, inclusion));
        zones += 1;
        // A hole in an inclusion zone is somewhere the vehicle must not go. One in an exclusion zone
        // can't be said with a fence: left out.
        if inclusion {
            for h in holes {
                rows.extend(plan.new_polygon_rows(h, false));
                gaps += 1;
            }
        }
    }
    let corners = rows.len();
    plan.append(MissionKind::Fence, rows);
    plan.set_mode(Mode::Fence);
    plan.fit = Some(crate::plan::shape_points(shapes));
    let kind = if inclusion { "inclusion" } else { "exclusion" };
    let zones = plural(zones, &format!("{kind} zone"), &format!("{kind} zones"));
    let mut text = format!("added {zones} to the fence ({corners} corners)");
    if gaps > 0 {
        text += &format!("; {}", plural(gaps, "hole made an exclusion zone", "holes made exclusion zones"));
    }
    let left = shapes.len() - polygons(shapes);
    if left > 0 {
        let what = plural(left, "line / point shape left out", "line / point shapes left out");
        text += &format!("; {what} (load as an overlay to see them)");
    }
    text
}

pub fn kml_as_overlay(plan: &mut Plan, path: &Path, shapes: Vec<Shape>) {
    plan.fit = Some(crate::plan::shape_points(&shapes));
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    plan.add_overlay(name, path.to_string_lossy().into_owned(), shapes);
    plan.set_mode(Mode::Overlay);
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn a_plan_file_comes_back_as_saved() {
        let (dir, p) = (tempfile(), full());
        for (how, whole) in [(Save::Plan, true), (Save::Qgc, true), (Save::Set, false)] {
            let path = dir.join(how.name(None));
            how.write(&path, &p.file(), PLANE).unwrap();
            let mut back = Plan::default();
            for f in how.paths(&path) {
                open(&mut back, &f, read(&f).unwrap());
            }
            assert_eq!(at(&back), at(&p), "{how:?}");
            assert_eq!(back.path.is_some(), how == Save::Plan, "{whole}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn tempfile() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcs-native-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A fence file loaded in Mission mode lands in the fence, and the mission stays.
    #[test]
    fn a_list_goes_where_it_belongs() {
        let mut p = full();
        let fence = missionfile::parse_any(&convert::list_as_waypoints(&p.file(), MissionKind::Fence)).unwrap();
        p.clear(MissionKind::Fence);
        let (what, _) = open(&mut p, Path::new("x.waypoints"), fence);
        assert_eq!((what.as_str(), p.mode()), ("1 fence item", Mode::Fence));
        assert_eq!(at(&p), at(&full()));
        assert_eq!(p.home().unwrap().z, 180.0);
    }

    #[test]
    fn a_kml_becomes_fence_zones() {
        let ring = |d: f64| vec![[41.0, -87.0], [41.0 + d, -87.0], [41.0, -87.0 + d]];
        let shapes = [
            Shape::Polygon {
                name: "a".into(),
                outer: ring(0.1),
                holes: vec![ring(0.01)],
                outer_alts: Vec::new(),
                hole_alts: Vec::new(),
                altitude_mode: Default::default(),
            },
            Shape::Point {
                name: "b".into(),
                lat: 41.0,
                lon: -87.0,
                alt: 0.0,
                altitude_mode: Default::default(),
            },
        ];
        let mut p = Plan::default();
        let text = kml_as_fence(&mut p, &shapes, true);
        assert_eq!(p.doc(MissionKind::Fence).rows().len(), 6);
        assert!(
            text.contains("1 inclusion zone") && text.contains("1 hole made") && text.contains("1 line / point"),
            "{text}"
        );
        p.undo(MissionKind::Fence);
        assert!(p.doc(MissionKind::Fence).rows().is_empty());
        assert_eq!(describe(&shapes), "1 polygon, 1 point");
    }
}
