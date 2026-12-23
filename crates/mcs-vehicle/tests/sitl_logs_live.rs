//! Onboard log downloads against real ArduPlane SITL: records a log on the ground, downloads it with
//! MAVLink's log messages and over MAVLink FTP, compares the copies and prints both speeds.
//! Ignored by default:
//!   cargo test --release -p mcs-vehicle --test sitl_logs_live -- --ignored --nocapture
//!
//! Runs SITL as instance 3 (TCP 5790) in a folder of its own, removed afterwards; the simulator
//! comes from MCS's SITL folder (`MCS_SITL_ROOT`, default %LOCALAPPDATA%\MCS\sitl), else downloaded.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use mcs_vehicle::ftp::{self, Ftp};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::log_download::{LogDownload, VehicleLog};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::params;
use mcs_vehicle::sitl::{SITL_TCP_PORT, Sitl, SitlChannel, SitlOptions, SitlVehicle};

const INSTANCE: u16 = 3;
/// Log enough to time.
const ENOUGH: u32 = 8_000_000;

/// A folder of the test's own, removed when it ends.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    let Ok(entries) = std::fs::read_dir(from) else { return };
    std::fs::create_dir_all(to).unwrap();
    for e in entries.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst)
        } else {
            let _ = std::fs::copy(&src, &dst).unwrap();
        }
    }
}

fn set(hub: &Hub, name: &str, value: f64) {
    let (_, ptype) = params::read_one(hub, 1, name).expect(name);
    params::set(hub, hub.link_id(), 1, None, name, value, ptype).expect(name);
}

/// The latest log, as listed now.
fn latest(hub: &Hub) -> Option<VehicleLog> {
    let cancel = AtomicBool::new(false);
    LogDownload::new(hub, hub.link_id(), 1, &cancel).unwrap().list().unwrap().first().copied()
}

#[test]
#[ignore]
fn real_arduplane_logs() {
    let shared: PathBuf = std::env::var_os("MCS_SITL_ROOT").map(Into::into).unwrap_or_else(Sitl::default_root);
    let scratch = Scratch(std::env::temp_dir().join(format!("mcs-sitl-logs-{}", std::process::id())));
    copy_dir(&shared.join("params"), &scratch.0.join("params"));
    let sitl = Sitl::new(scratch.0.clone()).with_bundled(shared.join("PlaneStable"));
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        // Meigs Field, Chicago.
        home_lat: 41.8586,
        home_lon: -87.6086,
        home_alt: Some(181.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: format!("-I{INSTANCE}"),
    };
    let port = SITL_TCP_PORT + 10 * INSTANCE;
    drop(std::net::TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|_| panic!("TCP {port} is in use: stop the other simulator first")));
    sitl.start(&opts, &|_, _| None, &|_| {}).expect("start sitl");
    let hub = Hub::new(|_| {});
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub
        .connect(LinkConfig::TcpOut {
            host: "127.0.0.1".into(),
            port,
        })
        .is_err()
    {
        assert!(Instant::now() < deadline && sitl.is_running(), "SITL never listened");
        std::thread::sleep(Duration::from_millis(250));
    }
    while hub.vehicle_target(1).map(|(_, fw)| fw) != Ok(Firmware::ArduPlane) {
        assert!(Instant::now() < deadline, "no ArduPlane heartbeat");
        std::thread::sleep(Duration::from_millis(100));
    }

    // A log on the ground, recorded faster than real time until it is big enough.
    set(&hub, "LOG_DISARMED", 1.0);
    set(&hub, "SIM_SPEEDUP", 20.0);
    let deadline = Instant::now() + Duration::from_secs(120);
    while latest(&hub).is_none_or(|l| l.size < ENOUGH) {
        assert!(Instant::now() < deadline, "no log recorded: {:?}", latest(&hub));
        std::thread::sleep(Duration::from_millis(500));
    }
    set(&hub, "SIM_SPEEDUP", 1.0);
    // Still being written: at least what is listed now has to come.
    let log = latest(&hub).unwrap();

    let rate = |n: usize, t: Duration| n as f64 / 1e6 / t.as_secs_f64();
    let cancel = AtomicBool::new(false);
    let mut out = Cursor::new(Vec::new());
    let t = Instant::now();
    LogDownload::new(&hub, hub.link_id(), 1, &cancel)
        .unwrap()
        .download(&log, &mut out, &|_, _| {})
        .expect("download");
    let (by_log, took) = (out.into_inner(), t.elapsed());
    println!("log messages: {} bytes in {took:.2?} = {:.2} MB/s", by_log.len(), rate(by_log.len(), took));
    assert!(by_log.len() >= log.size as usize, "{} of {} bytes", by_log.len(), log.size);
    assert_eq!(by_log[..2], [0xA3, 0x95], "a DataFlash log");

    let (compid, _) = hub.vehicle_target(1).unwrap();
    let mut client = Ftp::new(&hub, 1, compid);
    // The same log: its file is named by its number (`00000012.BIN`).
    let name = client
        .list("logs")
        .expect("list logs")
        .into_iter()
        .find(|e| e.name.strip_suffix(".BIN").and_then(|n| n.parse::<u16>().ok()) == Some(log.id))
        .unwrap_or_else(|| panic!("no .BIN for log {}", log.id))
        .name;
    let t = Instant::now();
    let by_ftp = client.read(&ftp::join("logs", &name), &|_, _| {}).expect("read over FTP");
    let took = t.elapsed();
    println!("MAVLink FTP:  {} bytes in {took:.2?} = {:.2} MB/s", by_ftp.len(), rate(by_ftp.len(), took));
    assert!(by_ftp.starts_with(&by_log), "both copies are the same (the later one longer)");
    drop(client);
    sitl.stop();
}
