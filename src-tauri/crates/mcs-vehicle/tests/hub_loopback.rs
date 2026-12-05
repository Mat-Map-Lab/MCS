#![allow(deprecated)] // REQUEST_DATA_STREAM is deprecated upstream but is what ArduPilot uses

//! End-to-end check of the hub over a real UDP socket: a fake vehicle sends heartbeats and
//! attitude, the hub must discover it, request streams, decode telemetry and deliver commands.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod common;

use common::{fake_vehicle, gcs_config, listen, wait_for};
use mcs_vehicle::hub::{Hub, HubEvent};
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::modes::Firmware;

#[test]
fn hub_discovers_vehicle_and_sends_commands() {
    let events: Arc<Mutex<Vec<HubEvent>>> = Arc::default();
    let ev = events.clone();
    let hub = Hub::new(move |e| ev.lock().unwrap().push(e));
    let port = listen(&hub);

    let vehicle = Arc::new(fake_vehicle(port));
    let h = MavHeader { system_id: 7, component_id: 1, sequence: 0 };

    // Vehicle side: record what the GCS sends us.
    let received: Arc<Mutex<Vec<MavMessage>>> = Arc::default();
    {
        let vehicle = vehicle.clone();
        let received = received.clone();
        std::thread::spawn(move || {
            loop {
                match vehicle.recv() {
                    Ok((_, m)) => received.lock().unwrap().push(m),
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
    }

    let send_burst = || {
        vehicle
            .send(&h, &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                custom_mode: 10, // Auto
                mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                system_status: apm::MavState::MAV_STATE_STANDBY,
                mavlink_version: 3,
            }))
            .unwrap();
        vehicle
            .send(&h, &MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                roll: 10f32.to_radians(),
                ..Default::default()
            }))
            .unwrap();
    };

    assert!(
        wait_for(Duration::from_secs(3), || {
            send_burst();
            hub.snapshot().vehicles.iter().any(|v| v.sysid == 7 && (v.roll - 10.0).abs() < 0.01)
        }),
        "hub never saw the vehicle's attitude"
    );
    let v = hub.snapshot().vehicles.into_iter().find(|v| v.sysid == 7).unwrap();
    assert_eq!(v.firmware, Firmware::ArduPlane);
    assert_eq!(v.mode_name, "Auto");
    assert!(v.connected);
    assert!(events.lock().unwrap().iter().any(|e| matches!(e, HubEvent::VehicleFound { sysid: 7 })));

    // The hub must have asked for telemetry streams after the first heartbeat.
    assert!(
        wait_for(Duration::from_secs(2), || {
            received.lock().unwrap().iter().any(|m| matches!(m, MavMessage::REQUEST_DATA_STREAM(_)))
        }),
        "no stream request sent"
    );

    // Commands reach the vehicle with the right target.
    hub.arm(7, true, false).unwrap();
    assert!(
        wait_for(Duration::from_secs(2), || {
            received.lock().unwrap().iter().any(|m| matches!(m,
                MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM
                    && c.target_system == 7 && c.param1 == 1.0))
        }),
        "arm command not received"
    );

    // Status text arrives as an event.
    vehicle
        .send(&h, &MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
            severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
            text: "Hello GCS".into(),
            ..Default::default()
        }))
        .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        events.lock().unwrap().iter().any(
            |e| matches!(e, HubEvent::StatusText(s) if s.text == "Hello GCS" && s.severity == 4),
        )
    }));

    // ADS-B traffic the vehicle forwards (from another component, its receiver) is kept per
    // aircraft, in SI.
    let adsb = MavHeader { system_id: 7, component_id: 156, sequence: 0 };
    vehicle
        .send(&adsb, &MavMessage::ADSB_VEHICLE(apm::ADSB_VEHICLE_DATA {
            ICAO_address: 0xA46D4E,
            lat: 398_000_000,
            lon: -760_500_000,
            altitude: 3_048_000,
            flags: apm::AdsbFlags::ADSB_FLAGS_VALID_COORDS | apm::AdsbFlags::ADSB_FLAGS_VALID_ALTITUDE,
            ..Default::default()
        }))
        .unwrap();
    assert!(
        wait_for(Duration::from_secs(2), || hub.traffic().iter().any(|a| a.icao == 0xA46D4E && a.altitude == Some(3048.0))),
        "ADS-B aircraft not in the hub's traffic"
    );

    // Disconnect stops promptly (reader thread must notice the stop flag).
    let t = Instant::now();
    hub.disconnect();
    assert!(t.elapsed() < Duration::from_secs(2), "disconnect took {:?}", t.elapsed());
    assert!(hub.snapshot().vehicles.is_empty());
    assert!(hub.traffic().is_empty(), "traffic is forgotten with the link");
}

#[test]
fn port_in_use_gives_a_clear_error() {
    // Another program (e.g. Mission Planner) already listening on the port.
    let blocker = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = blocker.local_addr().unwrap().port();
    let hub = Hub::new(|_| {});
    let err = hub.connect(gcs_config(port)).expect_err("port should be busy");
    assert!(err.contains("already in use"), "unexpected error: {err}");
    assert!(!hub.link_status().connected);
}
