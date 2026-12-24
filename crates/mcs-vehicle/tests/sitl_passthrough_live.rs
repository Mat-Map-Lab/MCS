//! Serial passthrough on real ArduPlane SITL (downloads SITL on first run): SERIAL2 is a "device"
//! (a TCP server of this test). SITL's SERIAL0 (TCP 5760) stands in for the autopilot's USB port,
//! behind a [`cable`] that stays plugged in while MCS and the other program take turns on it (SITL
//! ends when that connection closes during passthrough; a USB port has no such thing).
//! Ignored by default:  cargo test -p mcs-vehicle --test sitl_passthrough_live -- --ignored --nocapture

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::params;
use mcs_vehicle::serial_passthrough::{PassthroughOptions, restore, start};
use mcs_vehicle::sitl::{SITL_TCP_PORT, Sitl, SitlChannel, SitlOptions, SitlVehicle};

fn wait(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Read until `want` has come (other bytes may come before it); false: the connection closed first.
fn comes(s: &mut TcpStream, want: &[u8]) -> bool {
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let (mut got, mut buf) = (Vec::new(), [0u8; 256]);
    while !got.windows(want.len()).any(|w| w == want) {
        match s.read(&mut buf) {
            Ok(n @ 1..) => got.extend_from_slice(&buf[..n]),
            _ => return false,
        }
    }
    true
}

/// SITL's SERIAL0 kept open, joined to whoever is connected to the returned port.
fn cable(sitl: TcpStream) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = Arc::new(Mutex::new(None::<TcpStream>));
    let (mut from, to) = (sitl.try_clone().unwrap(), sitl);
    let c = client.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            if let Some(s) = c.lock().unwrap().as_mut() {
                let _ = s.write_all(&buf[..n]);
            }
        }
        println!("cable: SITL closed SERIAL0");
    });
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            *client.lock().unwrap() = Some(s.try_clone().unwrap());
            let mut to = to.try_clone().unwrap();
            let mut buf = [0u8; 2048];
            while let Ok(n @ 1..) = s.read(&mut buf) {
                to.write_all(&buf[..n]).unwrap();
            }
            *client.lock().unwrap() = None;
        }
    });
    port
}

#[test]
#[ignore]
fn real_arduplane_passthrough() {
    let device = TcpListener::bind("127.0.0.1:0").unwrap();
    let sitl = Sitl::new(Sitl::default_root());
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: -35.363261,
        home_lon: 149.165230,
        home_alt: Some(584.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: format!("--serial2 tcpclient:127.0.0.1:{}", device.local_addr().unwrap().port()),
    };
    sitl.start(&opts, &|_, _| None, &|_| {}).expect("start sitl");
    let hub = Hub::new(|_| {});
    let mut serial0 = None;
    wait("SITL never listened on 5760", 60, || {
        serial0 = TcpStream::connect(("127.0.0.1", SITL_TCP_PORT)).ok();
        serial0.is_some()
    });
    let usb = cable(serial0.unwrap());
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: usb,
    };
    hub.connect(cfg.clone()).unwrap();
    wait("no ArduPlane heartbeat", 60, || {
        hub.vehicle_target(1).map(|(_, fw)| fw) == Ok(Firmware::ArduPlane)
    });
    // The device: answers a line that reaches it. SITL may open its connection again when it sets the
    // port's baud rate, so every connection is served.
    std::thread::spawn(move || {
        for s in device.incoming().flatten() {
            println!("device: SITL connected");
            std::thread::spawn(move || {
                let mut s = s;
                if comes(&mut s, b"+++ATI from the PC") {
                    s.write_all(b"RFD900 answers").unwrap();
                    std::thread::sleep(Duration::from_secs(5));
                }
            });
        }
    });

    let o = PassthroughOptions {
        sysid: 1,
        port: 2,
        baud: 115,
        timeout_s: 10,
        second_usb: None,
    };
    let before = params::read_one(&hub, 1, "SERIAL2_BAUD").unwrap().0;
    let mut changes = Vec::new();
    start(&hub, &o, &mut |c| {
        changes = c.to_vec();
        Ok(())
    })
    .expect("start passthrough");
    println!("on; changed {changes:?}");
    hub.disconnect();

    // The other program: bytes both ways.
    let mut program = TcpStream::connect(("127.0.0.1", usb)).unwrap();
    program.write_all(b"+++ATI from the PC").unwrap();
    assert!(comes(&mut program, b"RFD900 answers"));
    drop(program);

    // Quiet for the timeout: MAVLink again, SERIAL_PASS2 -1.
    std::thread::sleep(Duration::from_secs(12));
    hub.connect(cfg).unwrap();
    wait("MAVLink never came back", 10, || hub.vehicle_target(1).is_ok());
    assert_eq!(params::read_one(&hub, 1, "SERIAL_PASS2").unwrap().0, -1.0);
    let done = restore(&hub, hub.link_id(), 1, &changes);
    println!("{done:?}");
    assert!(done.left.is_empty());
    assert_eq!(params::read_one(&hub, 1, "SERIAL2_BAUD").unwrap().0, before);
    sitl.stop();
}
