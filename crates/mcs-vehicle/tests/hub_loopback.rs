#![allow(deprecated)] // REQUEST_DATA_STREAM is deprecated upstream but is what ArduPilot uses

//! End-to-end check of the hub over a real UDP socket: a fake vehicle sends heartbeats and
//! attitude, the hub must discover it, request streams, decode telemetry and deliver commands.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod common;

use common::{fake_vehicle, gcs_config, listen, wait_for};
use mcs_vehicle::graphs::GraphRequest;
use mcs_vehicle::hub::{Hub, HubEvent};
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::readouts::ReadoutValue;
use mcs_vehicle::vehicle::AirspeedSource;

#[test]
fn hub_discovers_vehicle_and_sends_commands() {
    let events: Arc<Mutex<Vec<HubEvent>>> = Arc::default();
    let ev = events.clone();
    let hub = Hub::new(move |e| ev.lock().unwrap().push(e));
    let port = listen(&hub);

    let vehicle = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: 7,
        component_id: 1,
        sequence: 0,
    };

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
            .send(
                &h,
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 10, // Auto
                    mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                }),
            )
            .unwrap();
        vehicle
            .send(
                &h,
                &MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                    roll: 10f32.to_radians(),
                    ..Default::default()
                }),
            )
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

    // An ArduPlane is asked for TECS_SYNAIRSPEED alone (HUD airspeed source), never the list;
    // with its answer and no airspeed sensor in use, TECS flies on synthetic airspeed.
    assert!(
        wait_for(Duration::from_secs(3), || {
            send_burst();
            received.lock().unwrap().iter().any(|m| {
                matches!(m,
                MavMessage::PARAM_REQUEST_READ(r) if r.target_system == 7 && r.param_index == -1
                    && r.param_id.to_str().is_ok_and(|s| s == "TECS_SYNAIRSPEED"))
            })
        }),
        "TECS_SYNAIRSPEED not asked for"
    );
    assert!(!received.lock().unwrap().iter().any(|m| matches!(m, MavMessage::PARAM_REQUEST_LIST(_))));
    let read_started = Instant::now(); // a MAVFTP read begun before the vehicle answers
    vehicle
        .send(
            &h,
            &MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                param_id: "TECS_SYNAIRSPEED".into(),
                param_value: 1.0,
                param_type: apm::MavParamType::MAV_PARAM_TYPE_INT8,
                ..Default::default()
            }),
        )
        .unwrap();
    vehicle.send(&h, &MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA::default())).unwrap();
    assert!(
        wait_for(Duration::from_secs(2), || {
            hub.snapshot()
                .vehicles
                .iter()
                .any(|v| v.sysid == 7 && v.airspeed_source == Some(AirspeedSource::Synthetic))
        }),
        "airspeed source never became synthetic"
    );

    // A bulk read (MAVFTP) sets TECS_SYNAIRSPEED without a PARAM_VALUE, from the current link and autopilot only.
    let bulk_value = || {
        vec![apm::PARAM_VALUE_DATA {
            param_id: "TECS_SYNAIRSPEED".into(),
            param_value: 0.0,
            param_type: apm::MavParamType::MAV_PARAM_TYPE_INT8,
            ..Default::default()
        }]
    };
    let link = hub.link_status().link;
    let source = || hub.snapshot().vehicles.into_iter().find(|v| v.sysid == 7).unwrap().airspeed_source;
    hub.remember_params(link, read_started, 7, 1, bulk_value());
    assert_eq!(
        source(),
        Some(AirspeedSource::Synthetic),
        "a read started before the vehicle reported keeps the newer value"
    );
    hub.remember_params(link + 1, Instant::now(), 7, 1, bulk_value());
    assert_eq!(source(), Some(AirspeedSource::Synthetic), "stale link");
    hub.remember_params(link, Instant::now(), 7, 2, bulk_value());
    assert_eq!(source(), Some(AirspeedSource::Synthetic), "non-autopilot component");
    let version = hub.snapshot().version;
    hub.remember_params(link, Instant::now(), 7, 1, bulk_value());
    assert_eq!(source(), Some(AirspeedSource::None), "current link and component");
    assert!(hub.snapshot().version > version, "version-gated consumers (plugins) see the change");

    // Commands reach the vehicle with the right target.
    hub.arm(7, true, false).unwrap();
    assert!(
        wait_for(Duration::from_secs(2), || {
            received.lock().unwrap().iter().any(|m| {
                matches!(m,
                MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM
                    && c.target_system == 7 && c.param1 == 1.0)
            })
        }),
        "arm command not received"
    );

    // Status text arrives as an event.
    vehicle
        .send(
            &h,
            &MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
                text: "Hello GCS".into(),
                ..Default::default()
            }),
        )
        .unwrap();
    assert!(wait_for(Duration::from_secs(2), || {
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, HubEvent::StatusText(s) if s.text == "Hello GCS" && s.severity == 4))
    }));

    // ADS-B traffic the vehicle forwards (from another component, its receiver) is kept per
    // aircraft, in SI.
    let adsb = MavHeader {
        system_id: 7,
        component_id: 156,
        sequence: 0,
    };
    vehicle
        .send(
            &adsb,
            &MavMessage::ADSB_VEHICLE(apm::ADSB_VEHICLE_DATA {
                ICAO_address: 0xA46D4E,
                lat: 398_000_000,
                lon: -760_500_000,
                altitude: 3_048_000,
                flags: apm::AdsbFlags::ADSB_FLAGS_VALID_COORDS | apm::AdsbFlags::ADSB_FLAGS_VALID_ALTITUDE,
                ..Default::default()
            }),
        )
        .unwrap();
    assert!(
        wait_for(Duration::from_secs(2), || hub
            .traffic()
            .iter()
            .any(|a| a.icao == 0xA46D4E && a.altitude == Some(3048.0))),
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
/// Force has two values: ArduPilot up to 4.5 skips the arming checks only for 2989 and the
/// disarming checks only for 21196; PX4 knows only 21196.
#[test]
fn force_arm_sends_the_value_the_firmware_takes() {
    let hub = Hub::new(|_| {});
    let vehicle = fake_vehicle(listen(&hub));
    for (sysid, autopilot, firmware, force_arm) in [
        (7, apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA, Firmware::ArduPlane, 2989.0),
        (8, apm::MavAutopilot::MAV_AUTOPILOT_PX4, Firmware::Px4, 21196.0),
    ] {
        let h = MavHeader {
            system_id: sysid.into(),
            component_id: 1,
            sequence: 0,
        };
        let heartbeat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            autopilot,
            base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
            mavlink_version: 3,
            ..Default::default()
        });
        assert!(wait_for(Duration::from_secs(3), || {
            let _ = vehicle.send(&h, &heartbeat);
            hub.firmware_of(sysid) == firmware
        }));
        for (arm, force, expected) in [(true, true, force_arm), (false, true, 21196.0), (true, false, 0.0), (false, false, 0.0)] {
            hub.arm(sysid, arm, force).unwrap();
            let mut sent = None;
            assert!(wait_for(Duration::from_secs(3), || {
                if let Ok((_, MavMessage::COMMAND_LONG(c))) = vehicle.recv() {
                    if c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM && c.target_system == sysid {
                        sent = Some((c.param1, c.param2));
                    }
                }
                sent.is_some()
            }));
            assert_eq!(sent, Some((if arm { 1.0 } else { 0.0 }, expected)), "{firmware:?} arm {arm} force {force}");
        }
    }
}

#[test]
fn hub_lists_components_and_targets_their_parameters() {
    let hub = Arc::new(Hub::new(|_| {}));
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));
    let autopilot = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    let adsb = MavHeader {
        system_id: 1,
        component_id: 0,
        sequence: 0,
    };
    let radio = MavHeader {
        system_id: 51,
        component_id: 68,
        sequence: 0,
    };
    let other_gcs = MavHeader {
        system_id: 255,
        component_id: 190,
        sequence: 0,
    };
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
        hub.snapshot()
            .components
            .into_iter()
            .map(|c| (c.sysid, c.compid, c.name, c.autopilot))
            .collect()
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
        std::thread::spawn(move || mcs_vehicle::params::set(&hub, hub.link_id(), 1, Some(0), "ADSB_SQUAWK", 1200.0, 6))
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

    // A write started on a link that has gone since isn't sent on the one open now.
    let old_link = hub.link_id() - 1;
    assert_eq!(
        mcs_vehicle::params::set(&hub, old_link, 1, Some(0), "ADSB_SQUAWK", 1300.0, 6),
        Err("the link changed".into())
    );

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
/// and no answer (sent once more, with `confirmation` 1, before giving up). An answer to another
/// ground station is none.
#[test]
fn command_long_ack_reports_the_vehicles_answer() {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: 9,
        component_id: 1,
        sequence: 0,
    };
    let seen: Arc<Mutex<Vec<(MavCmd, u8)>>> = Arc::default();
    {
        let vehicle = vehicle.clone();
        let seen = seen.clone();
        std::thread::spawn(move || {
            loop {
                let Ok((_, MavMessage::COMMAND_LONG(c))) = vehicle.recv() else { continue };
                seen.lock().unwrap().push((c.command, c.confirmation));
                let ack_to = |target_system, result| {
                    let _ = vehicle.send(
                        &h,
                        &MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                            command: c.command,
                            result,
                            target_system,
                            ..Default::default()
                        }),
                    );
                };
                let ack = |result| ack_to(0, result);
                // To another ground station that sent the same: never taken for ours.
                ack_to(200, apm::MavResult::MAV_RESULT_DENIED);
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
            let _ = vehicle.send(
                &h,
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    mavlink_version: 3,
                    ..Default::default()
                }),
            );
            hub.snapshot().vehicles.iter().any(|v| v.sysid == 9)
        }),
        "hub never saw the vehicle"
    );

    let t = Duration::from_millis(800);
    let (cmd, p) = hub.mode_command(9, 5);
    assert_eq!(hub.command_long_ack(9, cmd, p, t), Ok("accepted".into()));
    let reboot = [1., 0., 0., 0., 0., 0., 0.];
    assert_eq!(
        hub.command_long_ack(9, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN, reboot, t),
        Err("failed".into())
    );
    assert_eq!(
        hub.command_long_ack(9, MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION, [0.; 7], t),
        Ok("accepted".into())
    );

    let start = Instant::now();
    assert_eq!(
        hub.command_long_ack(9, MavCmd::MAV_CMD_DO_SET_SERVO, [9., 1900., 0., 0., 0., 0., 0.], t),
        Err("no answer".into())
    );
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

/// VEHICLE setup calibrations against a fake ArduCopter: the six-position accelerometer calibration it
/// drives (ACCELCAL_VEHICLE_POS both ways), a compass calibration's progress and report, battery
/// and compass readings, and commands refused while armed.
#[test]
fn setup_calibrations() {
    use mcs_vehicle::calibration::{AccelCalStep, AccelPosition, DsmProtocol, MagCalStatus, SetupCommand};
    use std::sync::atomic::{AtomicBool, Ordering};

    let hub = Arc::new(Hub::new(|_| {}));
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: 3,
        component_id: 1,
        sequence: 0,
    };
    let armed = Arc::new(AtomicBool::new(false));
    // Positions the GCS confirmed, in order.
    let confirmed: Arc<Mutex<Vec<f32>>> = Arc::default();
    {
        let (vehicle, armed) = (vehicle.clone(), armed.clone());
        std::thread::spawn(move || {
            loop {
                let base_mode = if armed.load(Ordering::Relaxed) {
                    MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                } else {
                    MavModeFlag::empty()
                };
                let _ = vehicle.send(
                    &h,
                    &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                        mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                        base_mode,
                        mavlink_version: 3,
                        ..Default::default()
                    }),
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    {
        let (vehicle, confirmed) = (vehicle.clone(), confirmed.clone());
        std::thread::spawn(move || {
            let pos = |p: f32| {
                MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
                    command: MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS,
                    param1: p,
                    ..Default::default()
                })
            };
            loop {
                let Ok((_, MavMessage::COMMAND_LONG(c))) = vehicle.recv() else { continue };
                if c.command == MavCmd::MAV_CMD_START_RX_PAIR {
                    std::thread::sleep(Duration::from_millis(500)); // a slow answer
                }
                let _ = vehicle.send(
                    &h,
                    &MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                        command: c.command,
                        result: apm::MavResult::MAV_RESULT_ACCEPTED,
                        ..Default::default()
                    }),
                );
                match c.command {
                    MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION if c.param5 == 1.0 => {
                        let _ = vehicle.send(&h, &pos(1.0));
                    }
                    MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS => {
                        confirmed.lock().unwrap().push(c.param1);
                        std::thread::sleep(Duration::from_millis(50)); // sampling
                        let _ = vehicle.send(&h, &pos(if c.param1 >= 6.0 { 16_777_215.0 } else { c.param1 + 1.0 }));
                    }
                    MavCmd::MAV_CMD_DO_START_MAG_CAL => {
                        for id in [0, 1] {
                            let _ = vehicle.send(
                                &h,
                                &MavMessage::MAG_CAL_PROGRESS(apm::MAG_CAL_PROGRESS_DATA {
                                    compass_id: id,
                                    cal_status: apm::MagCalStatus::MAG_CAL_RUNNING_STEP_ONE,
                                    completion_pct: 30,
                                    ..Default::default()
                                }),
                            );
                        }
                        let _ = vehicle.send(
                            &h,
                            &MavMessage::MAG_CAL_REPORT(apm::MAG_CAL_REPORT_DATA {
                                compass_id: 1,
                                cal_status: apm::MagCalStatus::MAG_CAL_SUCCESS,
                                fitness: 4.0,
                                ..Default::default()
                            }),
                        );
                    }
                    _ => {}
                }
            }
        });
    }
    assert!(
        wait_for(Duration::from_secs(3), || hub.snapshot().vehicles.iter().any(|v| v.sysid == 3)),
        "hub never saw the vehicle"
    );
    let state = || hub.vehicle_snapshot(3).unwrap();

    // Six positions, each confirmed by the GCS once the autopilot asked for it.
    assert_eq!(hub.setup_command(3, SetupCommand::AccelFull), Ok("accepted".into()));
    for p in AccelPosition::ALL {
        assert!(
            wait_for(Duration::from_secs(2), || state().accel_cal == Some(AccelCalStep::Place { position: p })),
            "never asked for {p:?}: {:?}",
            state().accel_cal
        );
        assert_eq!(hub.setup_command(3, SetupCommand::AccelPosition { position: p }), Ok("accepted".into()));
    }
    assert!(wait_for(Duration::from_secs(2), || state().accel_cal == Some(AccelCalStep::Success)));
    assert_eq!(*confirmed.lock().unwrap(), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);

    // Compass: progress for both, the result for the second.
    assert_eq!(
        hub.setup_command(
            3,
            SetupCommand::CompassStart {
                autosave: true,
                retry: true,
                delay: 0
            }
        ),
        Ok("accepted".into())
    );
    assert!(wait_for(Duration::from_secs(2), || {
        let m = state().mag_cal;
        m.len() == 2 && m[0].status == MagCalStatus::RunningStepOne && m[1].status == MagCalStatus::Success
    }));
    assert_eq!(state().mag_cal[1].report.unwrap().fitness, 4.0);
    // Canceling forgets the calibration shown.
    assert_eq!(hub.setup_command(3, SetupCommand::CompassCancel), Ok("accepted".into()));
    assert!(state().mag_cal.is_empty());

    // Spektrum bind: a second one while the first waits is refused (it would share its answer),
    // and goes through once the first has its answer.
    let bind = SetupCommand::SpektrumBind { protocol: DsmProtocol::Dsmx };
    std::thread::scope(|s| {
        let first = s.spawn(|| hub.setup_command(3, bind));
        std::thread::sleep(Duration::from_millis(150));
        assert!(hub.setup_command(3, bind).unwrap_err().contains("still waiting"));
        assert_eq!(first.join().unwrap(), Ok("accepted".into()));
    });
    assert_eq!(hub.setup_command(3, bind), Ok("accepted".into()));

    // Battery and compass readings.
    let mut voltages = [u16::MAX; 10];
    voltages[0] = 16_800;
    let _ = vehicle.send(
        &h,
        &MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA {
            id: 1,
            voltages,
            current_battery: 550,
            current_consumed: 10,
            ..Default::default()
        }),
    );
    let _ = vehicle.send(
        &h,
        &MavMessage::RAW_IMU(apm::RAW_IMU_DATA {
            xmag: 300,
            ymag: 0,
            zmag: 400,
            ..Default::default()
        }),
    );
    assert!(wait_for(Duration::from_secs(2), || {
        let v = state();
        v.batteries.len() == 1 && !v.mag_field.is_empty()
    }));
    let v = state();
    assert_eq!((v.batteries[0].id, v.batteries[0].current), (1, Some(5.5)));
    assert!((v.batteries[0].voltage - 16.8).abs() < 1e-4);
    assert!((v.mag_field[0] - 500e-7).abs() < 1e-9, "{}", v.mag_field[0]); // 500 mG

    // Armed: calibrations and reboot are refused before anything is sent.
    armed.store(true, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(2), || state().armed));
    let sent_before = confirmed.lock().unwrap().len();
    assert!(hub.setup_command(3, SetupCommand::Reboot).unwrap_err().contains("armed"));
    assert!(
        hub.setup_command(
            3,
            SetupCommand::AccelPosition {
                position: AccelPosition::Level
            }
        )
        .unwrap_err()
        .contains("armed")
    );
    assert_eq!(confirmed.lock().unwrap().len(), sent_before);
    assert_eq!(hub.setup_command(3, SetupCommand::RcFast { fast: true }), Ok("accepted".into()));
}

/// A graph that wants a faster rate: the vehicle is asked for the message behind its value, and
/// told to go back to its own rate when the link closes.
#[test]
fn graphs_raise_a_message_rate_and_put_it_back() {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let vehicle = fake_vehicle(port);
    let h = MavHeader {
        system_id: 7,
        component_id: 1,
        sequence: 0,
    };
    let heartbeat = || {
        let hb = apm::HEARTBEAT_DATA {
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            ..Default::default()
        };
        vehicle.send(&h, &MavMessage::HEARTBEAT(hb)).unwrap();
        vehicle
            .send(
                &h,
                &MavMessage::RAW_IMU(apm::RAW_IMU_DATA {
                    xgyro: 1000,
                    ..Default::default()
                }),
            )
            .unwrap();
    };
    let request = |hz| GraphRequest {
        sysid: 7,
        ids: vec!["imu1GyroX".into(), "imu1GyroY".into()],
        after: 0,
        hz,
    };
    // The intervals asked of the vehicle so far (message id, µs), each accepted.
    let intervals = || {
        let mut out = Vec::new();
        while let Ok((_, m)) = vehicle.recv() {
            if let MavMessage::COMMAND_LONG(c) = m
                && c.command == MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL
            {
                out.push((c.param1 as u32, c.param2));
                vehicle
                    .send(
                        &h,
                        &MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                            command: c.command,
                            ..Default::default()
                        }),
                    )
                    .unwrap();
            }
        }
        out
    };
    assert!(wait_for(Duration::from_secs(3), || {
        heartbeat();
        !hub.graph_samples(&request(None)).series[0].v.is_empty()
    }));
    assert_eq!(intervals(), [], "no rate wanted");

    let mut asked = Vec::new();
    assert!(wait_for(Duration::from_secs(3), || {
        hub.graph_samples(&request(Some(25)));
        heartbeat();
        asked.extend(intervals());
        !asked.is_empty()
    }));
    for _ in 0..3 {
        heartbeat();
        asked.extend(intervals());
    }
    assert_eq!(asked, [(27, 40_000.0)], "RAW_IMU, once");

    hub.disconnect();
    assert_eq!(intervals(), [(27, 0.0)], "its own rate again");
}

/// A log is read before the link changes: one that can't be read leaves the open link open.
#[test]
fn a_log_that_cannot_be_read_leaves_the_link_open() {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let conn = fake_vehicle(port);
    let h = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    let heartbeat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        ..Default::default()
    });
    let _ = conn.send(&h, &heartbeat);
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(1).is_ok()));
    let missing = std::env::temp_dir().join(format!("mcs-no-such-log-{}.bin", std::process::id()));
    let err = hub
        .connect(mcs_vehicle::link::LinkConfig::Tlog {
            path: missing.display().to_string(),
        })
        .unwrap_err();
    assert!(err.contains("mcs-no-such-log"), "{err}");
    let status = hub.link_status();
    assert!(status.connected && !status.playback, "{status:?}");
    hub.disconnect();
}

/// A text longer than one STATUSTEXT reaches the Messages, the readouts, the logic functions and
/// the banner whole and once; one whose last piece is lost comes out as far as it was heard, also
/// when the vehicle says nothing more.
#[test]
fn a_long_text_arrives_whole() {
    let events: Arc<Mutex<Vec<HubEvent>>> = Arc::default();
    let ev = events.clone();
    let hub = Hub::new(move |e| ev.lock().unwrap().push(e));
    let vehicle = fake_vehicle(listen(&hub));
    let h = MavHeader {
        system_id: 7,
        component_id: 1,
        sequence: 0,
    };
    let heartbeat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        ..Default::default()
    });
    hub.watch_sources(vec!["lastMessage".into()]);
    assert!(wait_for(Duration::from_secs(5), || {
        vehicle.send(&h, &heartbeat).unwrap();
        !hub.vehicle_ids().is_empty()
    }));
    let say = |id: u16, pieces: &[&str]| {
        for (i, p) in pieces.iter().enumerate() {
            let text = apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
                text: (*p).into(),
                id,
                chunk_seq: i as u8,
            };
            vehicle.send(&h, &MavMessage::STATUSTEXT(text)).unwrap();
        }
    };
    let heard = || -> Vec<String> {
        let texts = events.lock().unwrap();
        texts
            .iter()
            .filter_map(|e| if let HubEvent::StatusText(s) = e { Some(s.text.clone()) } else { None })
            .collect()
    };
    let last = || match hub.vehicle_snapshot(7).unwrap().sources.get("lastMessage") {
        Some(ReadoutValue::Text(t)) => t.clone(),
        _ => String::new(),
    };

    // The board's id is cut in two.
    let banner = "A-Flight-Controller-With-A-Long-Name 0035003B 34395106 35333839";
    say(3, &[&banner[..50], &banner[50..]]);
    assert!(wait_for(Duration::from_secs(5), || heard().len() == 1), "{:?}", heard());
    assert_eq!(heard(), [banner]);
    assert_eq!(last(), banner);
    assert_eq!(hub.vehicle_snapshot(7).unwrap().board.as_deref(), Some(banner));
    assert_eq!(hub.recent_texts(7, Duration::from_secs(10)), [banner]);

    let long = "PreArm: ".to_string() + &"x".repeat(100);
    say(4, &[&long[..50], &long[50..100], &long[100..]]);
    say(0, &["Hello GCS"]);
    assert!(wait_for(Duration::from_secs(5), || heard().len() == 3), "{:?}", heard());
    assert_eq!(heard()[1..], [long.clone(), "Hello GCS".into()]);

    // Its last piece never comes, nor anything else.
    say(5, &[&long[..50]]);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(heard().len(), 3, "it waits for the rest");
    assert!(wait_for(Duration::from_secs(6), || heard().len() == 4), "{:?}", heard());
    assert_eq!((heard()[3].as_str(), last().as_str()), (&long[..50], &long[..50]));
}
