//! Serial passthrough against a fake autopilot on loopback UDP: the parameters in order, the port
//! seen to go silent, what is put back afterwards or when it fails.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::passthrough_fake::FakePassthrough;
use mcs_vehicle::serial_passthrough::{PassthroughChange, PassthroughOptions, restore, start, still_changed};

struct Rig {
    hub: Arc<Hub>,
    fake: Arc<Mutex<FakePassthrough>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn rig(change: impl FnOnce(&mut FakePassthrough)) -> Rig {
    let hub = Arc::new(Hub::new(|_| {}));
    let conn = Arc::new(fake_vehicle(listen(&hub)));
    let mut f = FakePassthrough::new(Duration::from_millis(100));
    change(&mut f);
    let (fake, stop) = (Arc::new(Mutex::new(f)), Arc::new(AtomicBool::new(false)));
    let h = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    {
        let (conn, fake, stop) = (conn.clone(), fake.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if let Ok((_, m)) = conn.recv() {
                    let out = fake.lock().unwrap().handle(&m);
                    out.iter().for_each(|m| drop(conn.send(&h, m)));
                }
            }
        });
    }
    {
        let (fake, stop) = (fake.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let out = fake.lock().unwrap().tick();
                out.iter().for_each(|m| drop(conn.send(&h, m)));
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(1).is_ok()));
    Rig { hub, fake, stop }
}

const OPTIONS: PassthroughOptions = PassthroughOptions {
    sysid: 1,
    port: 2,
    baud: 57,
    timeout_s: 60,
    second_usb: None,
};

fn run(r: &Rig, o: PassthroughOptions) -> (Result<(), String>, Vec<Vec<PassthroughChange>>) {
    let mut kept = Vec::new();
    let result = start(&r.hub, &o, &mut |c| {
        kept.push(c.to_vec());
        Ok(())
    });
    (result, kept)
}

fn names(c: &[PassthroughChange]) -> Vec<&str> {
    c.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn starts_on_the_port_mcs_is_on_and_is_put_back_after_the_timeout() {
    let r = rig(|_| {});
    let (result, kept) = run(&r, OPTIONS);
    assert_eq!(result, Ok(()));
    assert_eq!(kept.len(), 1, "noted once, before the writes");
    // SERIAL_PASS1 was 0 already: not touched.
    assert_eq!(names(&kept[0]), ["SERIAL2_BAUD", "SERIAL_PASSTIMO", "SERIAL_PASS2"]);
    {
        let f = r.fake.lock().unwrap();
        assert!(f.taken());
        assert_eq!((f.get("SERIAL2_BAUD"), f.get("SERIAL_PASSTIMO"), f.get("SERIAL_PASS2")), (57.0, 60.0, 2.0));
    }

    // It ended by itself (restart or timeout): PASS2 is -1 already, the rest is put back.
    r.fake.lock().unwrap().restart();
    assert!(wait_for(Duration::from_secs(3), || r.hub.vehicle_snapshot(1).is_some_and(|v| v.connected)));
    assert_eq!(names(&still_changed(&r.hub, 1, &kept[0])), ["SERIAL2_BAUD", "SERIAL_PASSTIMO"]);
    let done = restore(&r.hub, r.hub.link_id(), 1, &kept[0]);
    assert!(done.left.is_empty() && done.reboot, "{done:?}");
    let f = r.fake.lock().unwrap();
    assert_eq!((f.get("SERIAL2_BAUD"), f.get("SERIAL_PASSTIMO"), f.get("SERIAL_PASS2")), (921.0, 15.0, -1.0));
}

/// MCS's heartbeats count as data from the PC: with the link open passthrough never times out.
#[test]
fn an_open_link_keeps_passthrough_alive() {
    let r = rig(|_| {});
    // 3 s with the fake's short seconds; heartbeats come every second.
    assert_eq!(run(&r, PassthroughOptions { timeout_s: 30, ..OPTIONS }).0, Ok(()));
    std::thread::sleep(Duration::from_millis(4500));
    assert!(r.fake.lock().unwrap().taken());
    r.hub.disconnect();
    assert!(wait_for(Duration::from_secs(6), || !r.fake.lock().unwrap().taken()));
}

#[test]
fn the_second_usb_port_keeps_mcs_connected() {
    let r = rig(|_| {});
    let (result, kept) = run(
        &r,
        PassthroughOptions {
            second_usb: Some(7),
            ..OPTIONS
        },
    );
    assert_eq!(result, Ok(()));
    assert_eq!(r.fake.lock().unwrap().get("SERIAL_PASS1"), 7.0);
    let done = restore(&r.hub, r.hub.link_id(), 1, &kept[0]);
    // Ended by MCS after the baud rate was put back: the autopilot sets the port itself.
    assert!(done.left.is_empty() && !done.reboot, "{done:?}");
    let f = r.fake.lock().unwrap();
    assert_eq!((f.get("SERIAL_PASS1"), f.get("SERIAL_PASS2"), f.get("SERIAL2_BAUD")), (0.0, -1.0, 921.0));
    drop(f);
    // A port that isn't SLCAN can't be told to be the second USB port.
    let e = run(
        &r,
        PassthroughOptions {
            second_usb: Some(1),
            ..OPTIONS
        },
    );
    assert!(e.0.unwrap_err().contains("SLCAN") && e.1.is_empty());
}

#[test]
fn a_failure_puts_everything_back() {
    // MCS turns out to be connected on another port.
    let r = rig(|f| f.elsewhere = true);
    let (result, kept) = run(&r, OPTIONS);
    let e = result.unwrap_err();
    assert!(e.contains("main USB port") && e.contains("every setting is as it was"), "{e}");
    assert_eq!(kept.last().unwrap(), &[], "nothing left to note");
    let f = r.fake.lock().unwrap();
    assert_eq!((f.get("SERIAL2_BAUD"), f.get("SERIAL_PASSTIMO"), f.get("SERIAL_PASS2")), (921.0, 15.0, -1.0));
    drop(f);

    // A write the autopilot doesn't take.
    let r = rig(|f| f.refuse = Some("SERIAL_PASSTIMO"));
    let e = run(&r, OPTIONS).0.unwrap_err();
    assert!(e.contains("kept SERIAL_PASSTIMO at 15"), "{e}");
    assert_eq!(r.fake.lock().unwrap().get("SERIAL2_BAUD"), 921.0);
}

#[test]
fn refused_before_anything_is_written() {
    let r = rig(|f| f.armed = true);
    assert!(wait_for(Duration::from_secs(3), || r.hub.is_armed(1)));
    let (result, kept) = run(&r, OPTIONS);
    assert!(result.unwrap_err().contains("armed") && kept.is_empty());
    r.fake.lock().unwrap().armed = false;
    assert!(wait_for(Duration::from_secs(3), || !r.hub.is_armed(1)));

    for bad in [
        PassthroughOptions { port: 0, ..OPTIONS },
        PassthroughOptions { port: 5, ..OPTIONS }, // not on this board
        PassthroughOptions { timeout_s: 5, ..OPTIONS },
        PassthroughOptions { timeout_s: 121, ..OPTIONS },
        PassthroughOptions {
            second_usb: Some(2),
            ..OPTIONS
        },
    ] {
        let (result, kept) = run(&r, bad);
        assert!(result.is_err() && kept.is_empty(), "{bad:?}");
    }
    r.fake.lock().unwrap().params.insert("SERIAL_PASS2".into(), 1.0);
    assert!(run(&r, OPTIONS).0.unwrap_err().contains("already on"));
}

/// The user changed a parameter since: it is theirs, not put back.
#[test]
fn a_value_changed_since_is_left_alone() {
    let r = rig(|_| {});
    let changes = [PassthroughChange {
        name: "SERIAL2_BAUD".into(),
        was: 921.0,
        set: 57.0,
        ptype: 6,
    }];
    r.fake.lock().unwrap().params.insert("SERIAL2_BAUD".into(), 115.0);
    assert_eq!(still_changed(&r.hub, 1, &changes), []);
    assert!(restore(&r.hub, r.hub.link_id(), 1, &changes).left.is_empty());
    assert_eq!(r.fake.lock().unwrap().get("SERIAL2_BAUD"), 115.0);
}
