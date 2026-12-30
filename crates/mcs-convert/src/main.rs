//! mcs-convert: plan files from one format to another on the command line, with the same code
//! the app uses (mcs-mission's `convert`). This file only reads arguments and files.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use mcs_mission::MissionKind;
use mcs_mission::convert::{self, Format, KmlAs, LogKind};
use mcs_mission::gis;
use mcs_mission::missionfile;
use mcs_mission::qgcplan::{QgcFamily, QgcVehicle};

const USAGE: &str = "\
mcs-convert: convert plan files (mission, fence, rally points, surveys, overlays)

Usage:
  mcs-convert <input> <output> [options]
  mcs-convert info <file>
  mcs-convert validate <file>

Formats (by extension; --from / --to override):
  mission    .mission   MCS plan: everything, lossless
  plan       .plan      QGroundControl plan
  waypoints  .waypoints .txt   QGC WPL 110 (Mission Planner); input: all three lists,
                        output: the mission (see --split)
  fence      .fence     QGC WPL 110, the geofence
  rally      .rally     QGC WPL 110, the rally points
  kml        .kml .kmz  Google Earth (input: see --kml-as)
  geojson    .geojson .json  GeoJSON (input: see --kml-as)
  (input only) .shp .zip  shapefile, with its .prj; WGS 84, also UTM (see --kml-as)
  (input only) .gpx       tracks, routes and points of a GPS receiver (see --kml-as)
  (input only) .bin .log  DataFlash log: the mission as the vehicle stored it
  (input only) .tlog      telemetry log: the last complete mission / fence / rally transfer

Options:
  --only <lists>     keep only these lists: mission,fence,rally
  --split            .waypoints output: also write NAME.fence and NAME.rally
  --kml-as <how>     KML, GeoJSON, shapefile, GPX input as: overlay (default), inclusion, exclusion
  --vehicle <kind>   .plan output: plane (default), copter, rover, sub
  --px4              .plan output: for PX4 (default ArduPilot)
  --strict           fail (exit 2) instead of warning when something would be lost
  --force            overwrite existing output files
  --from <fmt>, --to <fmt>

Exit: 0 done, 1 error, 2 stopped by --strict.";

struct Opts {
    only: Option<Vec<MissionKind>>,
    split: bool,
    kml_as: KmlAs,
    vehicle: QgcVehicle,
    strict: bool,
    force: bool,
    from: Option<Format>,
    to: Option<Format>,
}

/// An error for the user, and the exit code.
struct Fail(String, u8);

impl<T: std::fmt::Display> From<T> for Fail {
    fn from(e: T) -> Self {
        Fail(e.to_string(), 1)
    }
}

fn format_named(s: &str) -> Result<Format, String> {
    Ok(match s {
        "mission" => Format::Mission,
        "plan" | "qgc" => Format::Qgc,
        "kml" => Format::Kml,
        "geojson" => Format::GeoJson,
        "shapefile" => Format::Shapefile,
        "gpx" => Format::Gpx,
        "waypoints" => Format::Waypoints(MissionKind::Mission),
        "fence" => Format::Waypoints(MissionKind::Fence),
        "rally" => Format::Waypoints(MissionKind::Rally),
        _ => return Err(format!("unknown format {s:?}: mission, plan, waypoints, fence, rally, kml or geojson")),
    })
}

fn parse_args(args: &[String]) -> Result<(Vec<String>, Opts), String> {
    let mut pos = Vec::new();
    let mut o = Opts {
        only: None,
        split: false,
        kml_as: KmlAs::Overlay,
        vehicle: QgcVehicle {
            family: QgcFamily::Plane,
            px4: false,
        },
        strict: false,
        force: false,
        from: None,
        to: None,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--only" => {
                let v = value("--only")?;
                let lists = v
                    .split(',')
                    .map(|s| match s.trim() {
                        "mission" => Ok(MissionKind::Mission),
                        "fence" => Ok(MissionKind::Fence),
                        "rally" => Ok(MissionKind::Rally),
                        x => Err(format!("--only: unknown list {x:?} (mission, fence, rally)")),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                o.only = Some(lists);
            }
            "--split" => o.split = true,
            "--kml-as" => {
                o.kml_as = match value("--kml-as")?.as_str() {
                    "overlay" => KmlAs::Overlay,
                    "inclusion" => KmlAs::Inclusion,
                    "exclusion" => KmlAs::Exclusion,
                    x => return Err(format!("--kml-as: {x:?} is not overlay, inclusion or exclusion")),
                }
            }
            "--vehicle" => {
                o.vehicle.family = match value("--vehicle")?.as_str() {
                    "plane" => QgcFamily::Plane,
                    "copter" => QgcFamily::Copter,
                    "rover" => QgcFamily::Rover,
                    "sub" => QgcFamily::Sub,
                    x => return Err(format!("--vehicle: {x:?} is not plane, copter, rover or sub")),
                }
            }
            "--px4" => o.vehicle.px4 = true,
            "--strict" => o.strict = true,
            "--force" => o.force = true,
            "--from" => o.from = Some(format_named(&value("--from")?)?),
            "--to" => o.to = Some(format_named(&value("--to")?)?),
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => pos.push(a.clone()),
        }
    }
    Ok((pos, o))
}

/// Read any supported file as a plan, with what didn't come over.
fn read(path: &Path, from: Option<Format>, kml_as: KmlAs) -> Result<(missionfile::PlanFile, Vec<String>), Fail> {
    if from.is_none()
        && let Some(kind) = convert::log_kind(path)
    {
        let at = |e: String| Fail(format!("{}: {e}", path.display()), 1);
        let (mission, mut warn) = match kind {
            LogKind::DataFlash => mcs_dataflash::Log::open(path).map_err(at)?.mission_items(),
            LogKind::Telemetry => {
                let data = std::fs::read(path).map_err(|e| at(e.to_string()))?;
                let t = mcs_vehicle::mission::from_tlog(&data);
                let none = t.mission.is_none() && t.fence.is_none() && t.rally.is_none();
                let warn = if none {
                    vec!["The log holds no complete mission, fence or rally point transfer.".to_string()]
                } else {
                    Vec::new()
                };
                (convert::join_lists([t.mission, t.fence, t.rally]), warn)
            }
        };
        let plan = convert::plan_from_waypoints(mission);
        if plan.home.is_none() && plan.mission.is_empty() && plan.fence.is_empty() && plan.rally.is_empty() {
            warn.push("Nothing to convert.".into());
        }
        return Ok((plan, warn));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let at = |e: String| Fail(format!("{}: {e}", path.display()), 1);
    let looks_kml = bytes.starts_with(b"PK\x03\x04") || String::from_utf8_lossy(bytes.get(..64).unwrap_or(&bytes)).trim_start().starts_with('<');
    let format = from
        .or_else(|| Format::of_file(path, &bytes).filter(|f| f.has_shapes()))
        .or(looks_kml.then_some(Format::Kml));
    if let Some(format) = format.filter(|f| f.has_shapes()) {
        let beside = gis::Beside::read(|ending| std::fs::read(path.with_extension(ending)).ok());
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return convert::read_shapes(format, &bytes, &beside, &name, kml_as).map_err(at);
    }
    convert::read_text(&String::from_utf8_lossy(&bytes)).map_err(at)
}

/// A whole write's temporary file, made new (fails if anything is there, a link too), readable
/// by its owner only until it has the old file's permissions (Windows has no mode bits: a new
/// file there takes its folder's ACL).
fn create_temp(tmp: &Path) -> std::io::Result<std::fs::File> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(tmp)
}

/// Write a file whole: a new file beside it, renamed over it, so a write that fails (--force over
/// an existing plan, disk full) leaves the old file as it was.
fn write_file(path: &Path, text: &str) -> Result<(), Fail> {
    let bytes = text.as_bytes();
    let err = |e: std::io::Error| Fail(format!("{}: {e}", path.display()), 1);
    // A file of this write's own, made new (never one that is there, nor what a link there points
    // to), with the old file's permissions, renamed over the old one.
    let perms = std::fs::metadata(path).ok().map(|m| m.permissions());
    for n in 0..100u32 {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{}-{n}.new", std::process::id()));
        let tmp = PathBuf::from(name);
        let mut f = match create_temp(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        };
        let written = (|| {
            use std::io::Write;
            f.write_all(bytes)?;
            f.sync_all()?;
            if let Some(p) = &perms {
                f.set_permissions(p.clone())?;
            }
            drop(f);
            std::fs::rename(&tmp, path)
        })();
        if written.is_err() {
            std::fs::remove_file(&tmp).ok();
        }
        return written.map_err(err);
    }
    Err(err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free name for a temporary file")))
}

fn run(args: &[String]) -> Result<(), Fail> {
    let (pos, o) = parse_args(args).map_err(|e| {
        Fail(
            if e.is_empty() { USAGE.into() } else { format!("{e}\n\n{USAGE}") },
            if e.is_empty() { 0 } else { 1 },
        )
    })?;
    match pos.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["info", file] => {
            let (p, warn) = read(Path::new(file), o.from, o.kml_as)?;
            println!("{file}: {}", convert::summary(&p));
            for w in warn {
                println!("  note: {w}");
            }
            Ok(())
        }
        ["validate", file] => {
            let (p, warn) = read(Path::new(file), o.from, o.kml_as)?;
            for w in &warn {
                eprintln!("warning: {w}");
            }
            println!("{file}: OK ({})", convert::summary(&p));
            Ok(())
        }
        [input, output] => convert_file(Path::new(input), Path::new(output), &o),
        _ => Err(Fail(USAGE.into(), 1)),
    }
}

fn convert_file(input: &Path, output: &Path, o: &Opts) -> Result<(), Fail> {
    if convert::log_kind(output).is_some() && o.to.is_none() {
        return Err(Fail(format!("{}: flight logs are read, not written", output.display()), 1));
    }
    let to =
        o.to.or_else(|| Format::of(output))
            .ok_or_else(|| Fail(format!("{}: unknown output format (use --to)", output.display()), 1))?;
    // KML is written as plain text; a .kmz (zipped KML) is only read.
    if to == Format::Kml && output.extension().is_some_and(|e| e.eq_ignore_ascii_case("kmz")) {
        return Err(Fail(format!("{}: .kmz files are read, not written: write a .kml", output.display()), 1));
    }
    let (mut plan, mut warn) = read(input, o.from, o.kml_as)?;
    if let Some(lists) = &o.only {
        plan = convert::keep_only(plan, lists);
    }
    let name = output.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let generator = concat!("mcs-convert ", env!("CARGO_PKG_VERSION"));

    // What to write: one file, or the Mission Planner set (--split).
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    if o.split {
        let Format::Waypoints(_) = to else {
            return Err(Fail("--split needs a .waypoints / .fence / .rally output".into(), 1));
        };
        for (kind, ext) in [
            (MissionKind::Mission, "waypoints"),
            (MissionKind::Fence, "fence"),
            (MissionKind::Rally, "rally"),
        ] {
            files.push((output.with_extension(ext), convert::list_as_waypoints(&plan, kind)));
        }
        warn.extend(convert::waypoints_losses(
            &plan,
            &[MissionKind::Mission, MissionKind::Fence, MissionKind::Rally],
        ));
    } else {
        let (text, w) = convert::write(&plan, to, &name, o.vehicle, generator).map_err(|e| Fail(e, 1))?;
        warn.extend(w);
        files.push((output.to_path_buf(), text));
    }

    for w in &warn {
        eprintln!("warning: {w}");
    }
    if o.strict && !warn.is_empty() {
        return Err(Fail(format!("stopped (--strict): {} warning(s), nothing written", warn.len()), 2));
    }
    if !o.force
        && let Some((p, _)) = files.iter().find(|(p, _)| p.exists())
    {
        return Err(Fail(format!("{} exists (--force to overwrite)", p.display()), 1));
    }
    // Over itself it would lose for good what this version doesn't know. (Whatever else --force names
    // is there to be replaced.)
    let itself = |p: &Path| p.canonicalize().is_ok_and(|p| input.canonicalize().is_ok_and(|i| i == p));
    if let Some((p, _)) = files.iter().find(|(p, _)| itself(p)) {
        let there = std::fs::read(p).map_err(|e| Fail(format!("{}: {e}", p.display()), 1))?;
        if missionfile::has_more(&there) {
            return Err(Fail(
                format!("{} has parts this version doesn't know: write to another file, or update MCS", p.display()),
                1,
            ));
        }
    }
    for (path, text) in &files {
        write_file(path, text)?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(msg, code)) => {
            if code == 0 {
                println!("{msg}");
            } else {
                eprintln!("{msg}");
            }
            ExitCode::from(code)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_whole_write_is_private_while_written_and_keeps_the_old_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mcs-whole-perms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // The temporary file, before anything is written to it: its owner's only, whatever the umask.
        let tmp = dir.join("t.new");
        drop(create_temp(&tmp).unwrap());
        assert_eq!(mode(&tmp), 0o600);
        assert!(create_temp(&tmp).is_err(), "never one that is there");
        // The file replaced keeps its permissions.
        let f = dir.join("plan.mission");
        std::fs::write(&f, "old").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(write_file(&f, "new").is_ok());
        assert_eq!(mode(&f), 0o640);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        let _ = std::fs::remove_dir_all(dir);
    }
}
