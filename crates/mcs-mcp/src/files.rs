//! Missions in files. Each call reads the file, and one that changes it writes it whole again: nothing
//! is kept between calls.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use mcs_mission::MissionKind;
use mcs_mission::convert::{self, Format, KmlAs};
use mcs_mission::mission_commands::{COPTER, PLANE, ROVER, SUB};
use mcs_mission::missionfile::{self, PlanFile};
use mcs_mission::qgcplan::{QgcFamily, QgcVehicle};
use mcs_planner::plan::Plan;
use mcs_util::file::write_synced;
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

fn write(path: &Path, text: &str) -> Result<(), String> {
    write_synced(path, text.as_bytes()).map_err(|e| format!("{} was not saved: {e}", path.display()))
}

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
    let was = text(path)?;
    let file = missionfile::parse(&was).map_err(|e| format!("{}: {e}", path.display()))?;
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
        write(path, &new)?;
        now = revision(&new);
    }
    out["revision"] = json!(now);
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
        return Err(format!("{} exists already.", a.path.display()));
    }
    let file = PlanFile {
        name: a.name.clone(),
        ..Default::default()
    };
    let new = missionfile::write(&file, GENERATOR)?;
    write(&a.path, &new)?;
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
    let format = Format::of(&a.to).ok_or("to: the file's name must end in .mission, .plan, .waypoints, .fence, .rally or .kml.")?;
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
        let (plan, lost) = match Format::of(&a.from) {
            Some(Format::Kml) => {
                let name = a.from.file_name().unwrap_or_default().to_string_lossy();
                convert::read_kml(&bytes(&a.from)?, &name, KmlAs::Overlay).map_err(bad)?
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
    write(&a.to, &text)?;
    lost.extend(more);
    let counts = [&plan.mission, &plan.fence, &plan.rally].map(Vec::len);
    let written = |k: MissionKind, n: usize| if matches!(format, Format::Waypoints(of) if of != k) { 0 } else { n };
    Ok(json!({
        "written": a.to,
        "items": {
            "mission": written(MissionKind::Mission, counts[0]),
            "fence": written(MissionKind::Fence, counts[1]),
            "rally": written(MissionKind::Rally, counts[2]),
        },
        "lost": lost,
    }))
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
