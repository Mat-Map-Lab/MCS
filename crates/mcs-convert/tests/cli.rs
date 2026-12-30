//! mcs-convert as a user runs it: files in a scratch folder, exit codes, messages.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WPL: &str = "QGC WPL 110\n\
    0\t1\t0\t16\t0\t0\t0\t0\t-35.3632621\t149.1652374\t584.090000\t1\n\
    1\t0\t3\t16\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.35900000\t149.16400000\t100.000000\t1\n\
    2\t0\t0\t5001\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.35000000\t149.16000000\t0.000000\t1\n\
    3\t0\t0\t5001\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.36000000\t149.16000000\t0.000000\t1\n\
    4\t0\t0\t5001\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.36000000\t149.17000000\t0.000000\t1\n\
    5\t0\t3\t5100\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.37000000\t149.17000000\t80.000000\t1\n";

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mcs-convert-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("all.waypoints"), WPL).unwrap();
    d
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcs-convert")).current_dir(dir).args(args).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn waypoints_to_mission_and_back_is_lossless() {
    let d = scratch("roundtrip");
    let o = run(&d, &["all.waypoints", "plan.mission"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = run(&d, &["plan.mission", "back.waypoints", "--split"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    for ext in ["waypoints", "fence", "rally"] {
        assert!(d.join(format!("back.{ext}")).exists(), "{ext}");
    }
    let o = run(&d, &["info", "plan.mission"]);
    assert!(text(&o.stdout).contains("1 mission, 3 fence, 1 rally item(s)"), "{}", text(&o.stdout));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn qgc_plan_and_kml_out() {
    let d = scratch("qgc");
    let o = run(&d, &["all.waypoints", "out.plan", "--vehicle", "copter", "--px4"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let plan = std::fs::read_to_string(d.join("out.plan")).unwrap();
    assert!(plan.contains("\"firmwareType\": 12") && plan.contains("\"vehicleType\": 2"), "{plan}");
    let o = run(&d, &["out.plan", "fence.kml", "--only", "fence"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = run(&d, &["out.plan", "fence.geojson", "--only", "fence"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    for from in ["fence.kml", "fence.geojson"] {
        let o = run(&d, &[from, "fence.fence", "--kml-as", "inclusion", "--force"]);
        assert!(o.status.success(), "{}", text(&o.stderr));
        assert_eq!(std::fs::read_to_string(d.join("fence.fence")).unwrap().matches("\t5001\t").count(), 3, "{from}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn geojson_areas_make_a_fence() {
    let d = scratch("geojson");
    let area = r#"{"type":"Polygon","coordinates":[[[-87,41],[-86,41],[-86,42],[-87,41]]]}"#;
    std::fs::write(d.join("area.geojson"), area).unwrap();
    let o = run(&d, &["area.geojson", "area.fence", "--kml-as", "inclusion"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert_eq!(std::fs::read_to_string(d.join("area.fence")).unwrap().matches("\t5001\t").count(), 3);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_gpx_track_becomes_an_overlay() {
    let d = scratch("gpx");
    let track = r#"<gpx><trk><name>Walk</name><trkseg><trkpt lat="41" lon="-87"/><trkpt lat="41.1" lon="-87"/></trkseg></trk></gpx>"#;
    std::fs::write(d.join("walk.gpx"), track).unwrap();
    let o = run(&d, &["walk.gpx", "walk.mission"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(std::fs::read_to_string(d.join("walk.mission")).unwrap().contains("Walk"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn warns_about_losses_and_strict_stops() {
    let d = scratch("strict");
    let o = run(&d, &["all.waypoints", "only.fence"]);
    assert!(o.status.success());
    assert!(
        text(&o.stderr).contains("warning: The mission (1 items) isn't in a .fence file"),
        "{}",
        text(&o.stderr)
    );
    let o = run(&d, &["all.waypoints", "strict.fence", "--strict"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!d.join("strict.fence").exists());
    let o = run(&d, &["all.waypoints", "strict.fence", "--strict", "--only", "fence"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn split_output_warns_about_the_same_losses() {
    use mcs_vehicle::missionfile::{self, LockAttr};
    let d = scratch("split-locks");
    assert!(run(&d, &["all.waypoints", "plan.mission"]).status.success());
    // A locked waypoint: .waypoints files have no locks.
    let mut plan = missionfile::parse(&std::fs::read_to_string(d.join("plan.mission")).unwrap()).unwrap();
    plan.mission[0].locks = vec![LockAttr::Alt];
    std::fs::write(d.join("plan.mission"), missionfile::write(&plan, "test").unwrap()).unwrap();
    let o = run(&d, &["plan.mission", "set.waypoints", "--split", "--strict"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    assert!(text(&o.stderr).contains("Locks aren't in .waypoints files"), "{}", text(&o.stderr));
    assert!(!d.join("set.waypoints").exists());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_telemetry_log_gives_its_transfers() {
    use mcs_vehicle::mission::MissionItem;
    // A log as MCS records one: a ground station uploading home + 1 waypoint.
    let d = scratch("tlog");
    let h = mcs_vehicle::mavlink::MavHeader {
        system_id: 255,
        component_id: 190,
        sequence: 0,
    };
    let mut log = Vec::new();
    let mission = mcs_vehicle::mission::Mission {
        home: Some(MissionItem::home(-35.0, 149.0, 500.0)),
        items: vec![MissionItem {
            command: 16,
            frame: 3,
            param1: 0.0,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x: -35.1,
            y: 149.1,
            z: 80.0,
            autocontinue: true,
        }],
    };
    for (t, msg) in mcs_vehicle::mission::transfer_messages(&mission, mcs_vehicle::mission::MissionKind::Mission)
        .unwrap()
        .into_iter()
        .enumerate()
    {
        log.extend(mcs_vehicle::tlog::encode(t as u64 * 1000, &h, &msg));
    }
    std::fs::write(d.join("flight.tlog"), log).unwrap();
    let o = run(&d, &["flight.tlog", "flight.waypoints"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let wpl = std::fs::read_to_string(d.join("flight.waypoints")).unwrap();
    assert_eq!(wpl.lines().count(), 3, "{wpl}"); // header, home, the waypoint
    let o = run(&d, &["flight.waypoints", "out.tlog"]);
    assert!(text(&o.stderr).contains("read, not written"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn refuses_to_overwrite_and_explains_bad_input() {
    let d = scratch("errors");
    assert!(run(&d, &["all.waypoints", "a.mission"]).status.success());
    let o = run(&d, &["all.waypoints", "a.mission"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("--force"));
    assert!(run(&d, &["all.waypoints", "a.mission", "--force"]).status.success());
    let o = run(&d, &["all.waypoints", "a.xyz"]);
    assert!(text(&o.stderr).contains("unknown output format"));
    let o = run(&d, &["all.waypoints", "a.gpx"]);
    assert!(text(&o.stderr).contains("read, not written") && !d.join("a.gpx").exists());
    let o = run(&d, &["all.waypoints", "a.kmz"]);
    assert!(text(&o.stderr).contains("write a .kml") && !d.join("a.kmz").exists());
    let o = run(&d, &["all.waypoints", "a.mission", "--only", "boats"]);
    assert!(text(&o.stderr).contains("unknown list"));
    std::fs::write(d.join("bad.txt"), "hello").unwrap();
    let o = run(&d, &["validate", "bad.txt"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("bad.txt"), "{}", text(&o.stderr));
    let o = run(&d, &["--help"]);
    assert!(o.status.success() && text(&o.stdout).contains("Usage:"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_newer_files_unknown_parts_are_said_and_never_written_over() {
    let d = scratch("newer");
    assert!(run(&d, &["all.waypoints", "a.mission"]).status.success());
    let newer = std::fs::read_to_string(d.join("a.mission"))
        .unwrap()
        .replacen('{', "{\"weather\":{\"wind\":5},", 1);
    std::fs::write(d.join("a.mission"), &newer).unwrap();
    let o = run(&d, &["a.mission", "a.mission", "--force"]);
    assert!(!o.status.success() && text(&o.stderr).contains("another file"), "{}", text(&o.stderr));
    assert_eq!(std::fs::read_to_string(d.join("a.mission")).unwrap(), newer);
    // Nor with a byte that isn't text in it, or a byte order mark.
    let mut bad = newer.replacen("\"name\": \"", "\"name\": \"~", 1).into_bytes();
    bad.iter_mut().filter(|b| **b == b'~').for_each(|b| *b = 0xff);
    for odd in [bad, format!("\u{feff}{newer}").into_bytes()] {
        std::fs::write(d.join("odd.mission"), &odd).unwrap();
        let o = run(&d, &["odd.mission", "odd.mission", "--force"]);
        assert!(!o.status.success() && text(&o.stderr).contains("another file"), "{}", text(&o.stderr));
        assert_eq!(std::fs::read(d.join("odd.mission")).unwrap(), odd);
    }
    let o = run(&d, &["a.mission", "b.mission"]);
    assert!(o.status.success() && text(&o.stderr).contains("weather"), "{}", text(&o.stderr));
    let _ = std::fs::remove_dir_all(d);
}
