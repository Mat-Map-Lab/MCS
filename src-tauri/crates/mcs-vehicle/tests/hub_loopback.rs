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

/// The connection bar's vehicle list: every component on the link but ground stations, named by
/// its heartbeat type (else its component id), and parameters written to the one picked.
#[test]
fn hub_lists_components_and_targets_their_parameters() {
    let hub = Arc::new(Hub::new(|_| {}));
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));
    let autopilot = MavHeader { system_id: 1, component_id: 1, sequence: 0 };
    let adsb = MavHeader { system_id: 1, component_id: 0, sequence: 0 };
    let radio = MavHeader { system_id: 51, component_id: 68, sequence: 0 };
    let other_gcs = MavHeader { system_id: 255, component_id: 190, sequence: 0 };
    let heartbeat = |mavtype, autopilot| {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            mavtype,
            autopilot,
            base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
            system_status: apm::MavState::MAV_STATE_STANDBY,
            mavlink_version: 3,
            ..Default::default()
        })
    };
    let send_all = || {
        let ap = apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA;
        let none = apm::MavAutopilot::MAV_AUTOPILOT_INVALID;
        vehicle.send(&autopilot, &heartbeat(apm::MavType::MAV_TYPE_QUADROTOR, ap)).unwrap();
        vehicle.send(&adsb, &heartbeat(apm::MavType::MAV_TYPE_ADSB, none)).unwrap();
        vehicle.send(&other_gcs, &heartbeat(apm::MavType::MAV_TYPE_GCS, none)).unwrap();
        // A radio that never sends a heartbeat: named by its component id.
        vehicle.send(&radio, &MavMessage::RADIO_STATUS(apm::RADIO_STATUS_DATA::default())).unwrap();
    };
    let names = || -> Vec<(u8, u8, String, bool)> {
        hub.snapshot().components.into_iter().map(|c| (c.sysid, c.compid, c.name, c.autopilot)).collect()
    };
    let want = vec![
        (1, 0, "ADSB".to_string(), false),
        (1, 1, "QUADROTOR".to_string(), true),
        (51, 68, "TELEMETRY_RADIO".to_string(), false),
    ];
    assert!(
        wait_for(Duration::from_secs(3), || {
            send_all();
            names() == want
        }),
        "components: {:?}",
        names()
    );
    assert_eq!(hub.component_target(1, None).unwrap().0, 1);
    assert_eq!(hub.component_target(1, Some(0)).unwrap(), (0, Firmware::Unknown));
    assert!(hub.component_target(1, Some(42)).is_err(), "a component never heard");

    // A write to the ADS-B receiver goes to component 0 and only its echo completes it: the
    // autopilot answering with a parameter of the same name doesn't count.
    let setter = {
        let hub = hub.clone();
        std::thread::spawn(move || mcs_vehicle::params::set(&hub, 1, Some(0), "ADSB_SQUAWK", 1200.0, 6))
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut target = None;
    while Instant::now() < deadline && target.is_none() {
        if let Ok((_, MavMessage::PARAM_SET(p))) = vehicle.recv() {
            target = Some((p.target_system, p.target_component));
        }
    }
    assert_eq!(target, Some((1, 0)), "PARAM_SET not sent to the ADS-B component");
    let echo = |value| {
        MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_value: value,
            param_count: 1,
            param_index: 0,
            param_id: "ADSB_SQUAWK".into(),
            param_type: apm::MavParamType::MAV_PARAM_TYPE_INT32,
        })
    };
    vehicle.send(&autopilot, &echo(7000.0)).unwrap();
    vehicle.send(&adsb, &echo(1200.0)).unwrap();
    assert_eq!(setter.join().unwrap(), Ok(1200.0));

    hub.disconnect();
    assert!(hub.snapshot().components.is_empty(), "the list is forgotten with the link");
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

/// A command that waits for the vehicle's answer: accepted, refused, "in progress" then accepted,
/// and no answer (sent once more, with `confirmation` 1, before giving up).
#[test]
fn command_long_ack_reports_the_vehicles_answer() {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));
    let h = MavHeader { system_id: 9, component_id: 1, sequence: 0 };
    let seen: Arc<Mutex<Vec<(MavCmd, u8)>>> = Arc::default();
    {
        let vehicle = vehicle.clone();
        let seen = seen.clone();
        std::thread::spawn(move || {
            loop {
                let Ok((_, MavMessage::COMMAND_LONG(c))) = vehicle.recv() else { continue };
                seen.lock().unwrap().push((c.command, c.confirmation));
                let ack = |result| {
                    let _ = vehicle.send(&h, &MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA { command: c.command, result, ..Default::default() }));
                };
                match c.command {
                    MavCmd::MAV_CMD_DO_SET_MODE => ack(apm::MavResult::MAV_RESULT_ACCEPTED),
                    MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN => ack(apm::MavResult::MAV_RESULT_FAILED),
                    MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION => {
                        ack(apm::MavResult::MAV_RESULT_IN_PROGRESS);
                        std::thread::sleep(Duration::from_millis(100));
                        ack(apm::MavResult::MAV_RESULT_ACCEPTED);
                    }
                    _ => {} // silent
                }
            }
        });
    }
    assert!(
        wait_for(Duration::from_secs(3), || {
            let _ = vehicle.send(&h, &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                mavlink_version: 3,
                ..Default::default()
            }));
            hub.snapshot().vehicles.iter().any(|v| v.sysid == 9)
        }),
        "hub never saw the vehicle"
    );

    let t = Duration::from_millis(800);
    let (cmd, p) = hub.mode_command(9, 5);
    assert_eq!(hub.command_long_ack(9, cmd, p, t), Ok("accepted".into()));
    let reboot = [1., 0., 0., 0., 0., 0., 0.];
    assert_eq!(hub.command_long_ack(9, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN, reboot, t), Err("failed".into()));
    assert_eq!(hub.command_long_ack(9, MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, [0.; 7], t), Ok("accepted".into()));

    let start = Instant::now();
    assert_eq!(hub.command_long_ack(9, MavCmd::MAV_CMD_DO_SET_SERVO, [9., 1900., 0., 0., 0., 0., 0.], t), Err("no answer".into()));
    assert!(start.elapsed() >= t, "gave up early");
    assert!(
        wait_for(Duration::from_secs(1), || {
            let s = seen.lock().unwrap();
            s.contains(&(MavCmd::MAV_CMD_DO_SET_SERVO, 0)) && s.contains(&(MavCmd::MAV_CMD_DO_SET_SERVO, 1))
        }),
        "the silent command was not sent a second time with confirmation 1"
    );
    // A vehicle that isn't on the link.
    assert!(hub.command_long_ack(42, cmd, p, t).is_err());
}
