//! MAVLink FTP against a fake vehicle on loopback (`ftp_fake`): every operation, burst reads
//! with lost packets, vehicles without burst mode or file sizes, cancel.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::ftp::{self, Ftp, FtpEntry, FtpEntryKind};
use mcs_vehicle::ftp_fake::FakeFtp;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};

const SYSID: u8 = 4;
const COMPID: u8 = 1;

type Fs = Arc<Mutex<FakeFtp>>;

fn heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
        system_status: apm::MavState::MAV_STATE_STANDBY,
        mavlink_version: 3,
    })
}

/// A vehicle serving `fs`; drops every `drop_every`-th packet it sends (0: none).
fn start(fs: FakeFtp, drop_every: usize) -> (Hub, Fs) {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let fs = Arc::new(Mutex::new(fs));
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader { system_id: SYSID as u32, component_id: COMPID, sequence: 0 };
    {
        let conn = conn.clone();
        std::thread::spawn(move || {
            loop {
                if conn.send(&h, &heartbeat()).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
    }
    {
        let fs = fs.clone();
        std::thread::spawn(move || {
            let sent = AtomicUsize::new(0);
            loop {
                let Ok((_, msg)) = conn.recv() else { continue };
                let MavMessage::FILE_TRANSFER_PROTOCOL(f) = msg else { continue };
                if f.target_system != SYSID || f.target_component != COMPID {
                    continue;
                }
                let replies = fs.lock().unwrap().handle(&f.payload);
                for payload in replies {
                    let n = sent.fetch_add(1, Ordering::Relaxed) + 1;
                    if drop_every > 0 && n.is_multiple_of(drop_every) {
                        continue;
                    }
                    let reply = MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                        target_network: 0,
                        target_system: 255,
                        target_component: 190,
                        payload,
                    });
                    let _ = conn.send(&h, &reply);
                }
            }
        });
    }
    assert!(wait_for(Duration::from_secs(5), || hub.vehicle_target(SYSID).is_ok()), "vehicle heard");
    (hub, fs)
}

fn bytes(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn names(list: &[FtpEntry]) -> Vec<String> {
    list.iter().map(|e| format!("{}{}", e.name, if e.kind == FtpEntryKind::Dir { "/" } else { "" })).collect()
}

#[test]
fn every_operation() {
    let mut fs = FakeFtp::default();
    fs.put("/APM/LOGS/00000001.BIN", bytes(3000, 1));
    fs.put("/APM/notes.txt", b"hello".to_vec());
    let (hub, fs) = start(fs, 0);
    let mut ftp = Ftp::new(&hub, SYSID, COMPID);

    assert_eq!(names(&ftp.list("/").unwrap()), ["APM/"]);
    let apm = ftp.list("/APM").unwrap();
    assert_eq!(names(&apm), ["LOGS/", "notes.txt"], "folders first");
    assert_eq!(apm[1].size, 5);

    // Read (burst), several packets.
    let got = ftp.read("/APM/LOGS/00000001.BIN", &|_, _| {}).unwrap();
    assert_eq!(got, bytes(3000, 1));

    // Write a new file, read it back, CRC agrees.
    let data = bytes(5000, 2);
    let last = Mutex::new((0, 0));
    ftp.write("/APM/new.bin", &data, &|d, t| *last.lock().unwrap() = (d, t)).unwrap();
    assert_eq!(*last.lock().unwrap(), (5000, 5000), "progress reaches the end");
    assert_eq!(fs.lock().unwrap().file("/APM/new.bin"), Some(&data));
    assert_eq!(ftp.crc("/APM/new.bin").unwrap(), Some(ftp::crc32(0, &data)));

    // Replace an existing file with a shorter one.
    ftp.write("/APM/new.bin", b"short", &|_, _| {}).unwrap();
    assert_eq!(ftp.read("/APM/new.bin", &|_, _| {}).unwrap(), b"short");

    // An empty file.
    ftp.write("/APM/empty", b"", &|_, _| {}).unwrap();
    assert_eq!(ftp.read("/APM/empty", &|_, _| {}).unwrap(), b"");

    // Folders, rename, delete.
    ftp.create_dir("/APM/scripts").unwrap();
    assert!(ftp.create_dir("/APM/scripts").unwrap_err().contains("already exists"));
    ftp.rename("/APM/new.bin", "/APM/scripts/moved.bin").unwrap();
    assert_eq!(names(&ftp.list("/APM/scripts").unwrap()), ["moved.bin"]);
    assert!(ftp.remove_dir("/APM/scripts").unwrap_err().contains("failed"), "not empty");
    ftp.remove_file("/APM/scripts/moved.bin").unwrap();
    ftp.remove_dir("/APM/scripts").unwrap();
    assert_eq!(names(&ftp.list("/APM").unwrap()), ["LOGS/", "empty", "notes.txt"]);

    // Errors name what failed.
    assert_eq!(ftp.read("/APM/none", &|_, _| {}).unwrap_err(), "open /APM/none: not found");
    assert_eq!(ftp.list("/nowhere").unwrap_err(), "list /nowhere: not found");
    assert_eq!(ftp.remove_file("/APM/none").unwrap_err(), "delete /APM/none: not found");
}

#[test]
fn large_listing_takes_several_replies() {
    let mut fs = FakeFtp::default();
    for i in 0..60 {
        fs.put(&format!("/LOGS/{i:08}.BIN"), vec![0; i]);
    }
    let (hub, _fs) = start(fs, 0);
    let list = Ftp::new(&hub, SYSID, COMPID).list("/LOGS").unwrap();
    assert_eq!(list.len(), 60);
    assert_eq!(list[59], FtpEntry { name: "00000059.BIN".into(), kind: FtpEntryKind::File, size: 59 });
}

#[test]
fn lossy_link() {
    let mut fs = FakeFtp::default();
    let big = bytes(40_000, 3);
    fs.put("/big.bin", big.clone());
    let (hub, fs) = start(fs, 7);
    let mut ftp = Ftp::new(&hub, SYSID, COMPID);
    assert_eq!(ftp.read("/big.bin", &|_, _| {}).unwrap(), big, "burst holes filled");
    let up = bytes(4000, 4);
    ftp.write("/up.bin", &up, &|_, _| {}).unwrap();
    assert_eq!(fs.lock().unwrap().file("/up.bin"), Some(&up));
    assert_eq!(ftp.list("/").unwrap().len(), 2);
}

#[test]
fn short_bursts_and_no_sizes() {
    let mut fs = FakeFtp::default();
    let data = bytes(10_000, 5);
    fs.put("/f", data.clone());
    fs.burst_max = 4;
    fs.sizes_on_open = false;
    let (hub, _fs) = start(fs, 0);
    assert_eq!(Ftp::new(&hub, SYSID, COMPID).read("/f", &|_, _| {}).unwrap(), data);
}

#[test]
fn vehicle_without_burst_mode() {
    let mut fs = FakeFtp::default();
    let data = bytes(2000, 6);
    fs.put("/f", data.clone());
    fs.burst = false;
    let (hub, _fs) = start(fs, 0);
    assert_eq!(Ftp::new(&hub, SYSID, COMPID).read("/f", &|_, _| {}).unwrap(), data);
}

#[test]
fn cancel_stops_and_removes_a_partial_upload() {
    let (hub, fs) = start(FakeFtp::default(), 0);
    let cancel = AtomicBool::new(false);
    let mut ftp = Ftp::new(&hub, SYSID, COMPID).cancel_on(&cancel);
    let err = ftp
        .write("/big", &bytes(20_000, 7), &|done, _| {
            if done > 2000 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap_err();
    assert_eq!(err, "cancelled");
    assert_eq!(fs.lock().unwrap().file("/big"), None, "partial file removed");
}

#[test]
fn parameter_read_does_not_wait_for_a_transfer() {
    let mut fs = FakeFtp::default();
    fs.put("/f", b"x".to_vec());
    let (hub, _fs) = start(fs, 0);
    let held = Ftp::new(&hub, SYSID, COMPID);
    assert_eq!(ftp::read_file(&hub, SYSID, COMPID, "/f", &|_, _| {}).unwrap_err(), "a file transfer is running");
    drop(held);
    assert_eq!(ftp::read_file(&hub, SYSID, COMPID, "/f", &|_, _| {}).unwrap(), b"x");
}
