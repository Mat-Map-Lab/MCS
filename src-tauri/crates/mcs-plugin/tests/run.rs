//! A real plugin process (src/bin/fake_plugin.rs) run through `Supervisor::run`: its output, its
//! exit code, and that a hung one is killed at its time limit or on cancel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use mcs_plugin::run::{Ended, RunSpec, Stream, Supervisor};

fn spec(args: &[&str], timeout: Duration) -> RunSpec {
    RunSpec {
        exe: env!("CARGO_BIN_EXE_fake_plugin").into(),
        args: args.iter().map(|s| s.to_string()).collect(),
        cwd: std::env::temp_dir(),
        timeout,
        env: vec![("FAKE_PLUGIN_GREETING".into(), "hi from MCS".into())],
    }
}

fn run(args: &[&str], timeout: Duration, cancel: &AtomicBool) -> (Ended, Vec<(Stream, String)>) {
    let mut lines = Vec::new();
    let ended = Supervisor::new()
        .run(&spec(args, timeout), cancel, |s, l| lines.push((s, l.to_string())))
        .expect("plugin starts");
    (ended, lines)
}

#[test]
fn passes_on_output_and_exit_code() {
    let (ended, lines) = run(&["hello"], Duration::from_secs(30), &AtomicBool::new(false));
    assert_eq!(ended, Ended::Exited(Some(0)));
    let out: Vec<_> = lines.iter().filter(|(s, _)| *s == Stream::Stdout).map(|(_, l)| l.as_str()).collect();
    assert_eq!(out, ["step 1", "step 2", "hi from MCS"]);
    assert!(lines.contains(&(Stream::Stderr, "a warning".into())));

    let (ended, lines) = run(&["fail"], Duration::from_secs(30), &AtomicBool::new(false));
    assert_eq!(ended, Ended::Exited(Some(3)));
    assert_eq!(lines, [(Stream::Stderr, "ERROR: no terrain".to_string())]);
}

#[test]
fn a_hung_plugin_is_killed_at_its_time_limit() {
    let (ended, lines) = run(&["hang"], Duration::from_millis(500), &AtomicBool::new(false));
    assert_eq!(ended, Ended::TimedOut);
    assert_eq!(lines, [(Stream::Stdout, "waiting".to_string())]);
}

#[test]
fn cancel_kills_a_running_plugin() {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        flag.store(true, Ordering::SeqCst);
    });
    let (ended, _) = run(&["hang"], Duration::from_secs(60), &cancel);
    assert_eq!(ended, Ended::Cancelled);
}

#[test]
fn a_flood_of_output_arrives_complete() {
    let (ended, lines) = run(&["flood", "100000"], Duration::from_secs(60), &AtomicBool::new(false));
    assert_eq!(ended, Ended::Exited(Some(0)));
    assert_eq!(lines.len(), 100_000);
    assert_eq!(lines.last().unwrap().1, "line 99999");
}
