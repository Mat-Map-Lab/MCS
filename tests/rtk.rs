//! RTK corrections from a fake TCP base and a fake NTRIP caster reach a fake vehicle as
//! GPS_RTCM_DATA, all on 127.0.0.1; with sending off nothing goes out.

#[path = "../crates/mcs-vehicle/tests/common/mod.rs"]
mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use eframe::egui::Context;
use mcs::actions::Commands;
use mcs::messages::Inbox;
use mcs::services::Env;
use mcs::services::rtk::RtkInject;
use mcs::services::transfer::Transfer;
use mcs_rtk::packets::rtcm_frame;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};

const SYSID: u8 = 4;

/// Sends heartbeats and positions; passes on the corrections it gets (flags, length).
fn run_fake_vehicle(port: u16) -> Receiver<(u8, u8)> {
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: SYSID.into(),
        component_id: 1,
        sequence: 0,
    };
    let beat = conn.clone();
    std::thread::spawn(move || {
        loop {
            let _ = beat.send(
                &h,
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 0,
                    mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                }),
            );
            let _ = beat.send(
                &h,
                &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                    lat: 418_586_000,
                    lon: -876_081_000,
                    alt: 180_000,
                    ..Default::default()
                }),
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        loop {
            if let Ok((_, MavMessage::GPS_RTCM_DATA(d))) = conn.recv()
                && tx.send((d.flags, d.len)).is_err()
            {
                return;
            }
        }
    });
    rx
}

fn frame(number: u16, len: usize) -> Vec<u8> {
    let mut p = vec![0u8; len];
    p[0] = (number >> 4) as u8;
    p[1] = ((number & 0x0f) << 4) as u8;
    rtcm_frame(&p)
}

/// A base (TCP) or, for a client that asks, a caster: a short and a long frame for each `()`. The
/// lines a caster is sent come back.
fn run_fake_base(caster: bool) -> (u16, Sender<()>, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (go, wait_go) = channel::<()>();
    let (line, lines) = channel();
    std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        if caster {
            let mut r = BufReader::new(sock.try_clone().unwrap());
            loop {
                let mut l = String::new();
                r.read_line(&mut l).unwrap();
                if l == "\r\n" {
                    break;
                }
                let _ = line.send(l);
            }
            sock.write_all(b"ICY 200 OK\r\n").unwrap();
            std::thread::spawn(move || {
                for l in r.lines().map_while(Result::ok) {
                    let _ = line.send(l);
                }
            });
        }
        while wait_go.recv().is_ok() {
            sock.write_all(&frame(1005, 19)).unwrap();
            sock.write_all(&frame(1074, 400)).unwrap();
        }
    });
    (port, go, lines)
}

#[test]
fn corrections_reach_the_vehicle_only_while_sending_is_on() {
    let dir = std::env::temp_dir().join(format!("mcs-native-rtk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: this program's only test, before any other thread.
    unsafe { std::env::set_var("MCS_SERVICES_DIR", &dir) };
    let hub = Arc::new(Hub::new(|_| {}));
    let commands = Commands {
        hub: hub.clone(),
        inbox: Inbox::default(),
        transfer: Transfer::default(),
    };
    let got = run_fake_vehicle(listen(&hub));
    assert!(wait_for(Duration::from_secs(5), || hub
        .vehicle_snapshot(SYSID)
        .is_some_and(|v| v.position_fresh)));
    let ctx = Context::default();

    for caster in [false, true] {
        let (port, go, lines) = run_fake_base(caster);
        let settings = format!(
            r#"{{"kind":"{}","tcp":{{"host":"127.0.0.1","port":{port}}},
                "ntrip":{{"caster":{{"host":"127.0.0.1","port":{port}}},"mountpoint":"M","sendPosition":true}}}}"#,
            if caster { "ntrip" } else { "tcp" }
        );
        std::fs::write(dir.join("rtk.settings.v1.json"), settings).unwrap();
        let mut rtk = RtkInject::start(&commands, &ctx);
        assert!(!rtk.is_connected(), "never opened at start");
        rtk.connect(&ctx);
        // The window draws for this only: the corrections themselves don't wait for a frame.
        let until = |rtk: &mut RtkInject, what: &str, ok: &dyn Fn(&RtkInject) -> bool| {
            let env = Env {
                commands: &commands,
                snapshot: None,
                v: None,
            };
            let done = wait_for(Duration::from_secs(8), || {
                rtk.poll(env, &ctx);
                ok(rtk)
            });
            assert!(done, "{what}: {:?}", rtk.status());
        };
        until(&mut rtk, "connected", &|r| r.status().state == mcs_rtk::RtkState::Connected);

        go.send(()).unwrap();
        // 25 bytes: one message; 406 bytes: 180 + 180 + 46 in fragments with one sequence id.
        let parts: Vec<(u8, u8)> = (0..4).map(|_| got.recv_timeout(Duration::from_secs(5)).expect("GPS_RTCM_DATA")).collect();
        assert_eq!(parts.iter().map(|p| p.1).collect::<Vec<_>>(), [25, 180, 180, 46]);
        assert_eq!(parts.iter().map(|p| p.0 & 1).collect::<Vec<_>>(), [0, 1, 1, 1]);
        until(&mut rtk, "counted", &|r| (r.status().frames, r.status().sent) == (2, 2));

        rtk.set_inject(false);
        go.send(()).unwrap();
        until(&mut rtk, "counted, not sent", &|r| (r.status().frames, r.status().sent) == (4, 2));
        assert!(got.recv_timeout(Duration::from_millis(300)).is_err(), "sent although off");

        if caster {
            let lines: Vec<String> = std::iter::from_fn(|| lines.recv_timeout(Duration::from_millis(300)).ok()).collect();
            assert!(lines[0].starts_with("GET /M "), "{lines:?}");
            assert!(
                lines.iter().any(|l| l.starts_with("$GPGGA,") && l.contains(",4151.516")),
                "the vehicle's position: {lines:?}"
            );
        }
        rtk.stop();
        mcs::services::store::flush();
    }
    let _ = std::fs::remove_dir_all(&dir);
}
