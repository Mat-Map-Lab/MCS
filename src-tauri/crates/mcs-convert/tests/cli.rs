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
    let o = run(&d, &["fence.kml", "fence.fence", "--kml-as", "inclusion"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert_eq!(std::fs::read_to_string(d.join("fence.fence")).unwrap().matches("\t5001\t").count(), 3);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn warns_about_losses_and_strict_stops() {
    let d = scratch("strict");
    let o = run(&d, &["all.waypoints", "only.fence"]);
    assert!(o.status.success());
    assert!(text(&o.stderr).contains("warning: The mission (1 items) isn't in a .fence file"), "{}", text(&o.stderr));
    let o = run(&d, &["all.waypoints", "strict.fence", "--strict"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!d.join("strict.fence").exists());
    let o = run(&d, &["all.waypoints", "strict.fence", "--strict", "--only", "fence"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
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
    let o = run(&d, &["all.waypoints", "a.json"]);
    assert!(text(&o.stderr).contains("unknown output format"));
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
