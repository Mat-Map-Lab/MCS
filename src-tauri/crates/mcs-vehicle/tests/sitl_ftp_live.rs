//! MAVLink FTP against real ArduPlane SITL (downloads SITL on first run): listing, burst reads
//! of real and virtual files, writes checked by the vehicle's CRC32, folders, rename, delete.
//! Ignored by default:  cargo test -p mcs-vehicle --test sitl_ftp_live -- --ignored --nocapture
//!
//! Runs SITL as instance 3 (TCP 5790), so MCS can keep its own SITL on 5760. `MCS_SITL_ROOT`
//! picks the SITL folder (default %LOCALAPPDATA%\MCS\sitl).

use std::time::{Duration, Instant};

use mcs_vehicle::ftp::{self, Ftp, FtpEntryKind};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::sitl::{SITL_TCP_PORT, Sitl, SitlChannel, SitlOptions, SitlVehicle};

const INSTANCE: u16 = 3;

#[test]
#[ignore]
fn real_arduplane_files() {
    let root = std::env::var_os("MCS_SITL_ROOT").map(Into::into).unwrap_or_else(Sitl::default_root);
    let sitl = Sitl::new(root);
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        channel: SitlChannel::Stable,
        home_lat: -35.363261,
        home_lon: 149.165230,
        home_alt: Some(584.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        extra_args: format!("-I{INSTANCE}"),
    };
    sitl.start(&opts, &|_, _| None, &|_| {}).expect("start sitl");
    let hub = Hub::new(|_| {});
    let cfg = LinkConfig::TcpOut { host: "127.0.0.1".into(), port: SITL_TCP_PORT + 10 * INSTANCE };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(Instant::now() < deadline, "SITL never listened");
        std::thread::sleep(Duration::from_millis(500));
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.vehicle_target(1).map(|(_, fw)| fw) != Ok(Firmware::ArduPlane) {
        assert!(Instant::now() < deadline, "no ArduPlane heartbeat");
        std::thread::sleep(Duration::from_millis(200));
    }
    let (compid, _) = hub.vehicle_target(1).unwrap();
    let mut ftp = Ftp::new(&hub, 1, compid);

    // "/" has ArduPilot's virtual folders; on SITL the SD card is the run folder, ".".
    let root = ftp.list("/").expect("list /");
    println!("/: {:?}", root.iter().map(|e| &e.name).collect::<Vec<_>>());
    assert!(root.iter().any(|e| e.name == "@SYS" && e.kind == FtpEntryKind::Dir));
    let run = ftp.list(".").expect("list .");
    assert!(run.iter().any(|e| e.name == "eeprom.bin" && e.size > 0), "run folder: {run:?}");

    // Virtual files, sizes unknown up front (SITL lists some @SYS files it can't open).
    let storage = ftp.read("@SYS/storage.bin", &|_, _| {}).expect("read storage.bin");
    assert_eq!(storage.len(), 16384);
    let uarts = ftp.read("@SYS/uarts.txt", &|_, _| {}).expect("read uarts.txt");
    println!("uarts.txt: {}", String::from_utf8_lossy(&uarts).lines().next().unwrap_or(""));
    assert!(!uarts.is_empty());

    // The packed parameters, in bursts.
    let t = Instant::now();
    let pck = ftp.read("@PARAM/param.pck", &|_, _| {}).expect("read param.pck");
    println!("param.pck: {} bytes in {:.2} s", pck.len(), t.elapsed().as_secs_f32());
    assert!(pck.len() > 5000);

    // Our own folder: write, read back, CRC, rename, delete.
    let dir = "mcs_ftp_test";
    let _ = ftp.remove_file(&ftp::join(dir, "renamed.bin"));
    let _ = ftp.remove_file(&ftp::join(dir, "data.bin"));
    let _ = ftp.remove_dir(dir);
    ftp.create_dir(dir).expect("mkdir");
    let data: Vec<u8> = (0..20_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
    let path = ftp::join(dir, "data.bin");
    let t = Instant::now();
    ftp.write(&path, &data, &|_, _| {}).expect("write (checked by the vehicle's CRC32)");
    println!("wrote {} bytes in {:.2} s", data.len(), t.elapsed().as_secs_f32());
    assert_eq!(ftp.crc(&path).unwrap(), Some(ftp::crc32(0, &data)), "MCS's CRC32 is ArduPilot's");
    let t = Instant::now();
    assert_eq!(ftp.read(&path, &|_, _| {}).expect("read back"), data);
    println!("read {} bytes in {:.2} s", data.len(), t.elapsed().as_secs_f32());
    let listed = ftp.list(dir).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].kind, listed[0].size), (FtpEntryKind::File, 20_000));
    let renamed = ftp::join(dir, "renamed.bin");
    ftp.rename(&path, &renamed).expect("rename");
    assert_eq!(ftp.list(dir).unwrap()[0].name, "renamed.bin");
    assert!(ftp.remove_dir(dir).is_err(), "a folder with a file in it stays");
    ftp.remove_file(&renamed).expect("delete");
    ftp.remove_dir(dir).expect("rmdir");
    assert!(!ftp.list(".").unwrap().iter().any(|e| e.name == "mcs_ftp_test"));
    assert!(ftp.read("no_such_file", &|_, _| {}).unwrap_err().contains("not found"));
    drop(ftp);
    sitl.stop();
}
