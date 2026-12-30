//! Missions in files. Each call reads the file, and one that changes it writes it whole again: nothing
//! is kept between calls.

#[cfg(not(target_arch = "wasm32"))]
use std::fs::File;
#[cfg(unix)]
use std::fs::TryLockError;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use mcs_mission::convert::{self, Format, KmlAs};
use mcs_mission::gis;
use mcs_mission::mission_commands::{COPTER, PLANE, ROVER, SUB, command};
use mcs_mission::missionfile::{self, PlanFile};
use mcs_mission::qgcplan::{QgcFamily, QgcVehicle};
use mcs_mission::{MissionItem, MissionKind};
use mcs_planner::plan::{Plan, has_position, is_circle, is_vertex};
use mcs_util::file::{write_new, write_synced};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ops::{self, Call, Ground, only_reads};
use crate::{LIVE, live};

const GENERATOR: &str = concat!("mcs-mcp ", env!("CARGO_PKG_VERSION"));
/// A larger file is no mission.
const MAX_FILE: u64 = 64 << 20;

/// Changes with the file's contents.
fn revision(text: &str) -> String {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// A path that means the same wherever the assistant started this program.
fn absolute(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        return Ok(());
    }
    Err(format!("{}: give the file's full path.", path.display()))
}

fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    absolute(path)?;
    let bad = |e: std::io::Error| format!("{}: {e}", path.display());
    let about = std::fs::metadata(path).map_err(bad)?;
    if !about.is_file() || about.len() > MAX_FILE {
        return Err(format!("{}: not a mission file.", path.display()));
    }
    std::fs::read(path).map_err(bad)
}

fn text(path: &Path) -> Result<String, String> {
    String::from_utf8(bytes(path)?).map_err(|_| format!("{}: not a text file.", path.display()))
}

fn write(path: &Path, text: &str, replace: bool) -> Result<(), String> {
    let done = if replace {
        write_synced(path, text.as_bytes())
    } else {
        write_new(path, text.as_bytes())
    };
    done.map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => exists(path),
        _ => format!("{} was not saved: {e}", path.display()),
    })
}

fn exists(path: &Path) -> String {
    format!("{} exists already.", path.display())
}

/// How long another `mcs-mcp` is waited for: a change takes far less.
#[cfg(not(target_arch = "wasm32"))]
const LOCK_WAIT: Duration = Duration::from_secs(10);

/// One `mcs-mcp` at a time changes the files of a folder, so that two assistants never save over each
/// other's change. The lock is the folder's own: whatever a program was started with, and by whichever
/// name it knows the file, it meets the same one. Held until dropped. None: this folder can't be
/// locked (some network drives).
#[cfg(not(target_arch = "wasm32"))]
fn changing(path: &Path) -> Result<Option<File>, String> {
    let folder = path.parent().ok_or_else(|| format!("{}: not a file's path.", path.display()))?;
    let (end, denied) = (Instant::now() + LOCK_WAIT, Instant::now() + Duration::from_millis(500));
    loop {
        match try_lock(folder) {
            Ok(lock) => return Ok(lock),
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            // On Windows also for a moment while the last one's lock goes away.
            Err(e) if e.kind() == ErrorKind::PermissionDenied && Instant::now() < denied => std::thread::sleep(Duration::from_millis(20)),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                return Err("Another assistant is changing a file there, so nothing was saved: try again.".into());
            }
            Err(e) => return Err(format!("Nothing was saved: {}: {e}", folder.display())),
        }
    }
}

/// The folder itself is locked.
#[cfg(unix)]
fn try_lock(folder: &Path) -> std::io::Result<Option<File>> {
    let dir = File::open(folder)?;
    match dir.try_lock() {
        Ok(()) => Ok(Some(dir)),
        Err(TryLockError::WouldBlock) => Err(ErrorKind::WouldBlock.into()),
        Err(TryLockError::Error(_)) => Ok(None),
    }
}

/// A folder can't be locked: a file in it that only one program can have open, and that Windows takes
/// away when it is closed, even by a crash.
#[cfg(windows)]
fn try_lock(folder: &Path) -> std::io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let mut how = File::options();
    how.write(true).create(true).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    match how.open(folder.join(".mcs-mcp.lock")) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Err(ErrorKind::WouldBlock.into()),
        Err(e) => Err(e),
    }
}

/// No other program changes a browser's files.
#[cfg(target_arch = "wasm32")]
fn changing(_: &Path) -> Result<Alone, String> {
    Ok(Alone)
}

#[cfg(target_arch = "wasm32")]
struct Alone;

/// One call on a `.mission` file.
pub fn run(path: &Path, call: &Call) -> Result<Value, String> {
    if Format::of(path) != Some(Format::Mission) {
        return Err(format!(
            "{}: only .mission files are edited, which hold everything. Make one of it with convert_mission.",
            path.display()
        ));
    }
    let family = call
        .vehicle
        .ok_or("vehicle is needed: a .mission file doesn't say what it is for. Ask the user if you don't know.")?;
    // From the reading to the writing.
    let _changing = if only_reads(&call.tool) { None } else { Some(changing(path)?) };
    let was = text(path)?;
    let (file, unknown) = missionfile::open(&was).map_err(|e| format!("{}: {e}", path.display()))?;
    let warning = unknown.warning();
    if let Some(w) = warning.as_ref().filter(|_| !only_reads(&call.tool)) {
        return Err(format!(
            "{}: {w} So the file is not changed: tell the user, who can update MCS, or have you make a copy without those parts with convert_mission and work on that.",
            path.display()
        ));
    }
    let mut plan = Plan::default();
    plan.family = family;
    plan.restore(file, Some(path.into()), false);
    let mut now = revision(&was);
    let mut out = ops::run(&mut plan, call, &now, false, &Ground::Unknown)?;
    if !only_reads(&call.tool) && plan.is_unsaved() {
        let new = missionfile::write(&plan.file(), GENERATOR)?;
        if text(path)? != was {
            return Err("The file was changed by something else meanwhile, so nothing was saved: read it again.".into());
        }
        write(path, &new, true)?;
        now = revision(&new);
    }
    crate::put(&mut out, "revision", json!(now));
    if let Some(w) = warning {
        crate::put(&mut out, "warning", json!(w));
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Create {
    path: PathBuf,
    #[serde(default)]
    name: String,
}

pub fn create(a: &Create) -> Result<Value, String> {
    absolute(&a.path)?;
    if Format::of(&a.path) != Some(Format::Mission) {
        return Err("The file's name must end in .mission.".into());
    }
    if a.path.exists() {
        return Err(exists(&a.path));
    }
    let file = PlanFile {
        name: a.name.clone(),
        ..Default::default()
    };
    let new = missionfile::write(&file, GENERATOR)?;
    write(&a.path, &new, false)?;
    Ok(json!({ "mission": a.path, "revision": revision(&new) }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Convert {
    from: PathBuf,
    to: PathBuf,
    #[serde(default)]
    overwrite: bool,
}

pub fn convert(a: &Convert, vehicle: Option<u8>) -> Result<Value, String> {
    absolute(&a.to)?;
    let format = Format::of(&a.to).ok_or("to: the file's name must end in .mission, .plan, .waypoints, .fence, .rally, .kml or .geojson.")?;
    if a.to.extension().is_some_and(|e| e.eq_ignore_ascii_case("kmz")) {
        return Err("to: a .kmz file can't be written, a .kml can.".into());
    }
    if a.to.exists() && !a.overwrite {
        return Err(format!("{} exists already: ask the user before giving overwrite.", a.to.display()));
    }
    let (plan, mut lost, vehicle) = if a.from.as_os_str() == LIVE {
        let (plan, family) = live::document()?;
        (plan, Vec::new(), Some(family))
    } else {
        let bad = |e: String| format!("{}: {e}", a.from.display());
        let all = bytes(&a.from)?;
        let (plan, lost) = match Format::of_file(&a.from, &all) {
            Some(f) if f.has_shapes() => {
                let beside = gis::Beside::read(|ending| std::fs::read(a.from.with_extension(ending)).ok());
                let name = a.from.file_name().unwrap_or_default().to_string_lossy();
                convert::read_shapes(f, &all, &beside, &name, KmlAs::Overlay).map_err(bad)?
            }
            _ => convert::read_text(&text(&a.from)?).map_err(bad)?,
        };
        (plan, lost, vehicle)
    };
    let family = match (vehicle, format) {
        (Some(v), _) => v,
        (None, Format::Qgc) => return Err("vehicle is needed: a .plan file says what it is for.".into()),
        (None, _) => PLANE,
    };
    let name = a.to.file_stem().unwrap_or_default().to_string_lossy();
    let (text, more) = convert::write(&plan, format, &name, qgc(family), GENERATOR)?;
    {
        if let Some(folder) = a.to.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let _changing = changing(&a.to)?;
        match std::fs::read(&a.to) {
            Ok(there) if a.overwrite && missionfile::has_more(&there) => {
                return Err(format!(
                    "{} has parts this version doesn't know, which would be lost: give another name.",
                    a.to.display()
                ));
            }
            Err(e) if a.overwrite && e.kind() != ErrorKind::NotFound => return Err(format!("{}: {e}", a.to.display())),
            _ => {}
        }
        write(&a.to, &text, a.overwrite)?;
    }
    lost.extend(more);
    let written = |k: MissionKind| written(&plan, format, k);
    let mission = written(MissionKind::Mission);
    let shapes = match format {
        Format::Kml => Some(".kml"),
        Format::GeoJson => Some(".geojson"),
        _ => None,
    };
    if let Some(ending) = shapes {
        if !plan.mission.is_empty() || !plan.rally.is_empty() {
            lost.push(format!(
                "Altitudes, what they are measured from, and the commands' own values aren't in the {ending} file: it shows positions only."
            ));
        }
        if mission < plan.mission.len() {
            lost.push(format!(
                "{} commands without a position aren't in the {ending} file.",
                plan.mission.len() - mission
            ));
        }
    }
    Ok(json!({
        "written": a.to,
        "items": { "mission": mission, "fence": written(MissionKind::Fence), "rally": written(MissionKind::Rally) },
        "lost": lost,
    }))
}

/// How many items of a list are in a file of this format.
fn written(plan: &PlanFile, format: Format, k: MissionKind) -> usize {
    let rows = match k {
        MissionKind::Mission => &plan.mission,
        MissionKind::Fence => &plan.fence,
        MissionKind::Rally => &plan.rally,
    };
    let holds = |it: &MissionItem| match (format, k) {
        (Format::Waypoints(of), _) => of == k,
        // A point on the map each.
        (Format::Kml | Format::GeoJson, MissionKind::Mission) => command(it.command).is_some() && has_position(it),
        // It has no return point.
        (Format::Qgc, MissionKind::Fence) => is_vertex(it.command) || is_circle(it.command),
        _ => true,
    };
    rows.iter().filter(|r| holds(&r.item)).count()
}

fn qgc(family: u8) -> QgcVehicle {
    let family = match family {
        COPTER => QgcFamily::Copter,
        ROVER => QgcFamily::Rover,
        SUB => QgcFamily::Sub,
        _ => QgcFamily::Plane,
    };
    QgcVehicle { family, px4: false }
}
