//! IPC tests on Tauri's mock runtime (`tauri::test`, Tauri's recommended way to test commands
//! and events without a window): the path logic functions use. A fake vehicle on loopback UDP
//! talks to a real `Hub`; the tests invoke commands exactly as the WebView does and listen to the
//! events it receives.
//!
//!   cargo test -p mcs ipc_tests -- --nocapture      (from the repository root)

use std::net::UdpSocket;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mcs_map::srtm::Srtm;
use mcs_map::terrain_source::TerrainSources;
use mcs_map::terrain_tiles::TerrainTiles;
use mcs_map::tiles::TileStore;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{Connectable, Connection, MavConnection, MavHeader, UdpConfig, UdpMode};
use mcs_vehicle::sitl::Sitl;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

use super::AppState;

/// The app with a real Hub listening on a free loopback port, plus a webview to invoke from.
fn app() -> (App<MockRuntime>, WebviewWindow<MockRuntime>, Arc<Hub>, u16) {
    let hub = Arc::new(Hub::new(|_| {}));
    // A free port; another one if a test running in parallel took it meanwhile.
    let port = (0..20)
        .map(|_| UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port())
        .find(|&port| hub.connect(LinkConfig::UdpIn { port, local_only: true }).is_ok())
        .expect("listen on loopback");
    let scratch = std::env::temp_dir().join("mcs-ipc-tests");
    let _ = std::fs::remove_dir_all(plugin_home(port));
    let _ = std::fs::remove_file(passthrough_file(port));
    // Terrain folders of their own: tests running in parallel write the same fixture files.
    let terrain_dir = scratch.join(format!("terrain-{port}"));
    let _ = std::fs::remove_dir_all(&terrain_dir);
    let terrain = Arc::new(TerrainSources::new(
        Arc::new(Srtm::new(terrain_dir.join("srtm"))),
        Arc::new(TerrainTiles::new(terrain_dir.join("terrarium"))),
    ));
    let app = mock_builder()
        .manage(AppState {
            hub: hub.clone(),
            tiles: Arc::new(TileStore::new(scratch.join("tiles"), "en")),
            terrain: terrain.clone(),
            heatmap: Arc::new(mcs_map::terrain_heatmap::TerrainHeatmap::new(terrain)),
            sitl: Arc::new(Sitl::new(scratch.join("sitl"))),
            mission_busy: Arc::new(AtomicBool::new(false)),
            param_busy: Arc::new(AtomicBool::new(false)),
            ftp_cancel: Arc::default(),
            logs_cancel: Arc::default(),
            keep_awake: Arc::new(crate::keep_awake::KeepAwake::new()),
        })
        .invoke_handler(tauri::generate_handler![
            super::send_command,
            super::mavlink_inspector,
            super::link_stats,
            super::link_stats_reset,
            super::watch_sources,
            super::graph_samples,
            super::named_values,
            super::link_status,
            super::relay_configure,
            super::relay_status,
            super::arm,
            super::logic::logic_state,
            super::logic::logic_set_rules,
            super::logic::logic_set_controls,
            super::logic::logic_press,
            super::logic::logic_answer,
            super::tile_policy,
            super::set_commercial_tiles,
            super::set_custom_tile_servers,
            super::plan::terrain_range,
            super::plan::terrain_at,
            super::plan::terrain_elevations,
            super::set_terrain_settings,
            super::set_terrain_memory,
            super::config::param_read,
            super::ftp::ftp_list,
            super::ftp::ftp_download,
            super::ftp::ftp_upload,
            super::ftp::ftp_read_text,
            super::ftp::ftp_remove,
            super::ftp::ftp_create_dir,
            super::ftp::ftp_rename,
            super::ftp::ftp_crc,
            super::ftp::ftp_cancel,
            super::vehicle_logs::vehicle_logs,
            super::vehicle_logs::vehicle_log_download,
            super::vehicle_logs::vehicle_logs_cancel,
            super::plugins::plugins_list,
            super::plugins::plugin_add,
            super::plugins::plugin_set_enabled,
            super::plugins::plugin_set_values,
            super::plugins::plugin_run,
            super::plugins::plugin_set_granted,
            super::plugins::plugin_set_send_without_asking,
            super::plugins::plugin_set_send_without_asking_armed,
            super::plugin_commands::plugin_page_command,
            super::plugin_services::plugin_services,
            super::plugin_services::plugin_service_start,
            super::plugin_services::plugin_service_stop,
            super::plugin_services::plugins_mission,
            super::review::review_open,
            super::review::review_series,
            super::review::review_fit,
            super::review::review_close,
            super::joystick::joystick_preset,
            super::joystick::joystick_set_config,
            super::joystick::joystick_start,
            super::joystick::joystick_stop,
            super::joystick::joystick_state,
            super::rtk::rtk_connect,
            super::rtk::rtk_disconnect,
            super::rtk::rtk_set_inject,
            super::rtk::rtk_status,
            super::rtk::rtk_survey_in,
            super::video::video_open,
            super::video::video_take,
            super::video::video_close,
            super::firmware::firmware_file_info,
            super::firmware::firmware_flash,
            super::firmware::firmware_state,
            super::firmware::firmware_cancel,
            super::firmware::firmware_dfu_devices,
            super::firmware::firmware_install_bootloader,
            super::passthrough::passthrough_state,
            super::passthrough::passthrough_ports,
            super::passthrough::passthrough_start,
            super::passthrough::passthrough_finish,
            super::passthrough::passthrough_forget,
        ])
        .manage(Arc::new(super::passthrough::PassthroughHost::at(Some(passthrough_file(port)))))
        .manage(super::plugins::PluginHost::at(&plugin_home(port)))
        .manage(super::plugin_services::Services::default())
        .manage(super::plugin_commands::InFlight::default())
        .manage(super::review::OpenReview::default())
        .manage(super::video::VideoApp::default())
        .manage(Arc::new(super::firmware::FirmwareHost::default()))
        .build(mock_context(noop_assets()))
        .expect("mock app");
    // Logic functions as the app runs them (not saved to a file in tests).
    app.manage(super::logic::start(app.handle(), hub.clone(), Arc::new(AtomicBool::new(false)), None));
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default()).build().expect("webview");
    (app, webview, hub, port)
}

/// The plugin folder (plugins.json, plugin-runs) of the test app listening on `port`.
fn plugin_home(port: u16) -> std::path::PathBuf {
    std::env::temp_dir().join("mcs-ipc-tests").join(format!("plugins-{port}"))
}

fn passthrough_file(port: u16) -> std::path::PathBuf {
    std::env::temp_dir().join("mcs-ipc-tests").join(format!("passthrough-{port}.json"))
}

fn invoke(webview: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    get_ipc_response(
        webview,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            // The app's own origin (where the UI is served from), which the IPC allows.
            url: if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" }.parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|b| b.deserialize::<Value>().unwrap())
}

/// A fake ArduPlane (sysid 1) on loopback; incoming messages go to the returned channel.
fn vehicle(port: u16) -> (Arc<Connection<MavMessage>>, mpsc::Receiver<(MavMessage, Instant)>) {
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.connect(("127.0.0.1", port)).unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let conn = Arc::new(UdpConfig::from_socket(sock, UdpMode::Udpout).unwrap().connect::<MavMessage>().unwrap());
    let (tx, rx) = mpsc::channel();
    let c = conn.clone();
    std::thread::spawn(move || {
        loop {
            match c.recv() {
                Ok((_, m)) => {
                    if tx.send((m, Instant::now())).is_err() {
                        return;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    });
    (conn, rx)
}

const H: MavHeader = MavHeader {
    system_id: 1,
    component_id: 1,
    sequence: 0,
};

fn heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 10,
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
        system_status: apm::MavState::MAV_STATE_ACTIVE,
        mavlink_version: 3,
    })
}

fn battery(pct: i8) -> MavMessage {
    MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
        voltage_battery: 12_600,
        current_battery: 150,
        battery_remaining: pct,
        ..Default::default()
    })
}

fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn discovered(hub: &Hub, v: &Connection<MavMessage>) {
    assert!(
        wait_until(Duration::from_secs(3), || {
            let _ = v.send(&H, &heartbeat());
            hub.snapshot().vehicles.iter().any(|v| v.sysid == 1)
        }),
        "hub never saw the vehicle"
    );
}

#[test]
fn send_command_reaches_the_vehicle_as_command_long() {
    let (_app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);

    let r = invoke(
        &webview,
        "send_command",
        json!({ "sysid": 1, "command": 183, "params": [9, 1900, 0, 0, 0, 0, 0] }),
    );
    assert_eq!(r, Ok(Value::Null));
    let got = rx
        .iter()
        .take_while(|(_, at)| at.elapsed() < Duration::from_secs(3))
        .find_map(|(m, _)| match m {
            // (the Hub also sends its own commands, e.g. stream requests)
            MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_SERVO => Some(c),
            _ => None,
        })
        .expect("no DO_SET_SERVO at the vehicle");
    assert_eq!((got.param1, got.param2), (9.0, 1900.0));
    assert_eq!((got.target_system, got.target_component), (1, 1));
}

/// Onboard logs (DATA > Log Playback, REVIEW): listed, downloaded into the vehicle's folder in the
/// logs folder with `vehicle-log-progress`, never over a file there.
#[test]
fn vehicle_logs_are_listed_and_downloaded() {
    use mcs_vehicle::log_fake::{FakeLog, FakeLogs};
    let (app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);
    let data: Vec<u8> = (0..30_000u32).map(|i| (i * 7) as u8).collect();
    let mut logs = FakeLogs::new(vec![
        FakeLog {
            data: data.clone(),
            time_utc: 0,
        },
        FakeLog {
            data: vec![1; 500],
            time_utc: 1_796_738_602,
        },
    ]);
    let vv = v.clone();
    std::thread::spawn(move || {
        for (m, _) in rx {
            let mut answers = logs.handle(&m);
            answers.extend(std::iter::from_fn(|| logs.send()));
            for a in answers {
                let _ = vv.send(&H, &a);
            }
        }
    });
    let progress = Arc::new(Mutex::new(Vec::<Value>::new()));
    let p = progress.clone();
    app.listen("vehicle-log-progress", move |e| {
        p.lock().unwrap().push(serde_json::from_str(e.payload()).unwrap())
    });

    let link = hub.link_id();
    let list = invoke(&webview, "vehicle_logs", json!({ "sysid": 1, "link": link })).unwrap();
    assert_eq!(
        list,
        json!([{ "id": 2, "size": 500, "timeUtc": 1_796_738_602 }, { "id": 1, "size": 30_000, "timeUtc": null }])
    );
    assert_eq!(
        invoke(&webview, "vehicle_logs", json!({ "sysid": 1, "link": link + 1 })),
        Err(json!("the link changed"))
    );

    let dir = std::env::temp_dir().join(format!("mcs-ipc-tests/logs-{port}"));
    let _ = std::fs::remove_dir_all(&dir);
    let get = |i: usize| {
        invoke(
            &webview,
            "vehicle_log_download",
            json!({ "sysid": 1, "link": link, "log": list[i], "dir": dir }),
        )
    };
    let folder = dir.join("FIXED_WING").join("1");
    assert_eq!(get(1), Ok(json!(folder.join("log 1.bin"))));
    assert_eq!(std::fs::read(folder.join("log 1.bin")).unwrap(), data);
    assert_eq!(progress.lock().unwrap().last(), Some(&json!({ "id": 1, "done": 30_000, "total": 30_000 })));
    assert_eq!(get(1), Ok(json!(folder.join("log 1 (2).bin"))), "a file there is kept");
    let dated = get(0).unwrap();
    assert!(
        dated.as_str().unwrap().contains("2026-12-0") && dated.as_str().unwrap().ends_with(" log 2.bin"),
        "{dated}"
    );
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3, "no partial file left");
    let _ = std::fs::remove_dir_all(&dir);
}

/// VEHICLE > MAVFTP: listing, upload from a file, download to a file with `ftp-progress`, view,
/// rename, delete, all through the commands against a vehicle serving an in-memory file system.
#[test]
fn ftp_commands_move_files_both_ways() {
    let (app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);
    let mut fs = mcs_vehicle::ftp_fake::FakeFtp::default();
    fs.put("/APM/LOGS/1.BIN", (0..3000u32).map(|i| i as u8).collect::<Vec<_>>());
    fs.put(
        "@SYS/uarts.txt",
        b"UARTV1
SERIAL0 OTG1"
            .to_vec(),
    );
    let vv = v.clone();
    std::thread::spawn(move || {
        for (m, _) in rx {
            if let MavMessage::FILE_TRANSFER_PROTOCOL(f) = m {
                for payload in fs.handle(&f.payload) {
                    let reply = apm::FILE_TRANSFER_PROTOCOL_DATA {
                        target_network: 0,
                        target_system: 255,
                        target_component: 190,
                        payload,
                    };
                    let _ = vv.send(&H, &MavMessage::FILE_TRANSFER_PROTOCOL(reply));
                }
            }
        }
    });
    let progress = Arc::new(Mutex::new(Vec::<Value>::new()));
    let p = progress.clone();
    app.listen("ftp-progress", move |e| p.lock().unwrap().push(serde_json::from_str(e.payload()).unwrap()));
    let at = |sysid: u8, extra: Value| {
        let mut args = json!({ "sysid": sysid, "compid": null });
        args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        args
    };

    let list = invoke(&webview, "ftp_list", at(1, json!({ "path": "/APM" }))).unwrap();
    assert_eq!(list, json!([{ "name": "LOGS", "kind": "dir", "size": 0 }]));

    let dir = std::env::temp_dir().join(format!("mcs-ipc-tests/ftp-{port}"));
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("1.BIN");
    let n = invoke(
        &webview,
        "ftp_download",
        at(
            1,
            json!({ "path": "/APM/LOGS/1.BIN", "dest": dest.to_str().unwrap(), "replace": true, "within": null }),
        ),
    )
    .unwrap();
    assert_eq!(n, json!(3000));
    assert_eq!(std::fs::read(&dest).unwrap(), (0..3000u32).map(|i| i as u8).collect::<Vec<_>>());
    assert!(wait_until(Duration::from_secs(2), || progress
        .lock()
        .unwrap()
        .iter()
        .any(|e| e["done"] == 3000)));
    assert_eq!(progress.lock().unwrap()[0]["direction"], "download");
    assert_eq!(progress.lock().unwrap()[0]["path"], "/APM/LOGS/1.BIN");
    assert_eq!(progress.lock().unwrap()[0]["total"], 3000);

    // A folder download keeps files already there and writes nowhere but the folder picked.
    let folder = json!({ "path": "/APM/LOGS/1.BIN", "dest": dest.to_str().unwrap(), "replace": false, "within": dir.to_str().unwrap() });
    std::fs::write(&dest, b"mine").unwrap();
    assert_eq!(invoke(&webview, "ftp_download", at(1, folder)), Ok(json!(null)));
    assert_eq!(std::fs::read(&dest).unwrap(), b"mine");
    let outside = dir.join("..").join("escaped.BIN");
    let escape = json!({ "path": "/APM/LOGS/1.BIN", "dest": outside.to_str().unwrap(), "replace": false, "within": dir.to_str().unwrap() });
    assert!(invoke(&webview, "ftp_download", at(1, escape)).is_err());
    assert!(!outside.exists());

    let source = dir.join("script.lua");
    std::fs::write(
        &source,
        "-- hello
",
    )
    .unwrap();
    invoke(&webview, "ftp_create_dir", at(1, json!({ "path": "/APM/scripts" }))).unwrap();
    invoke(
        &webview,
        "ftp_upload",
        at(1, json!({ "source": source.to_str().unwrap(), "path": "/APM/scripts/hello.lua" })),
    )
    .unwrap();
    assert_eq!(
        invoke(&webview, "ftp_read_text", at(1, json!({ "path": "/APM/scripts/hello.lua" }))),
        Ok(json!(
            "-- hello
"
        ))
    );
    assert_eq!(
        invoke(&webview, "ftp_read_text", at(1, json!({ "path": "@SYS/uarts.txt" }))),
        Ok(json!(
            "UARTV1
SERIAL0 OTG1"
        ))
    );
    let crc = invoke(&webview, "ftp_crc", at(1, json!({ "path": "/APM/scripts/hello.lua" }))).unwrap();
    assert_eq!(
        crc,
        json!(mcs_vehicle::ftp::crc32(
            0,
            b"-- hello
"
        ))
    );

    invoke(
        &webview,
        "ftp_rename",
        at(1, json!({ "from": "/APM/scripts/hello.lua", "to": "/APM/scripts/bye.lua" })),
    )
    .unwrap();
    assert_eq!(
        invoke(&webview, "ftp_list", at(1, json!({ "path": "/APM/scripts" }))).unwrap()[0]["name"],
        "bye.lua"
    );
    let err = invoke(&webview, "ftp_remove", at(1, json!({ "path": "/APM/scripts", "kind": "dir" }))).unwrap_err();
    assert_eq!(err, json!("delete folder /APM/scripts: failed"), "a folder with files stays");
    invoke(&webview, "ftp_remove", at(1, json!({ "path": "/APM/scripts/bye.lua", "kind": "file" }))).unwrap();
    invoke(&webview, "ftp_remove", at(1, json!({ "path": "/APM/scripts", "kind": "dir" }))).unwrap();
    assert_eq!(
        invoke(&webview, "ftp_list", at(1, json!({ "path": "/APM" })))
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // A page that saw the files on another link gets nothing from this one.
    let stale = json!({ "path": "/APM", "link": hub.link_id() + 1 });
    assert_eq!(invoke(&webview, "ftp_list", at(1, stale)), Err(json!("the link changed")));
    assert!(invoke(&webview, "ftp_list", at(1, json!({ "path": "/APM", "link": hub.link_id() }))).is_ok());

    // No such vehicle: a readable error, no wait.
    assert_eq!(
        invoke(&webview, "ftp_list", at(9, json!({ "path": "/" }))),
        Err(json!("no vehicle with system id 9"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// One parameter read by name (the maps' fallback values): PARAM_REQUEST_READ for that name, the
/// vehicle's answer back as a number, and a readable error for a name the vehicle doesn't have.
#[test]
fn param_read_asks_for_one_parameter_by_name() {
    let (_app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);
    let vc = v.clone();
    std::thread::spawn(move || {
        for (m, _) in rx {
            if let MavMessage::PARAM_REQUEST_READ(r) = m {
                if r.param_id.to_str().unwrap_or("") == "WP_LOITER_RAD" && r.param_index == -1 {
                    let _ = vc.send(
                        &H,
                        &MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                            param_value: -80.0,
                            param_count: 1,
                            param_index: 0,
                            param_id: "WP_LOITER_RAD".into(),
                            param_type: apm::MavParamType::MAV_PARAM_TYPE_INT16,
                        }),
                    );
                }
            }
        }
    });
    assert_eq!(invoke(&webview, "param_read", json!({ "sysid": 1, "name": "WP_LOITER_RAD" })), Ok(json!(-80.0)));
    let r = invoke(&webview, "param_read", json!({ "sysid": 1, "name": "NOT_A_PARAM" }));
    assert!(matches!(&r, Err(Value::String(s)) if s.contains("NOT_A_PARAM")), "{r:?}");
}

#[test]
fn send_command_errors_reach_the_ui_as_text() {
    let (_app, webview, hub, port) = app();
    // No vehicle yet: the UI gets a readable error (the logic engine logs it).
    let r = invoke(
        &webview,
        "send_command",
        json!({ "sysid": 1, "command": 183, "params": [9, 1900, 0, 0, 0, 0, 0] }),
    );
    assert_eq!(r, Err(json!("no vehicle with system id 1")));
    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);
    let r = invoke(
        &webview,
        "send_command",
        json!({ "sysid": 1, "command": 65000, "params": [0, 0, 0, 0, 0, 0, 0] }),
    );
    assert!(r.is_err(), "unknown command number accepted: {r:?}");
    // Wrong argument shape (a UI bug): rejected, not sent.
    let r = invoke(&webview, "send_command", json!({ "sysid": 1, "command": 183, "params": [9, 1900] }));
    assert!(r.is_err());
}

/// Link Stats counts what the vehicle sent and what MCS sent; Reset starts over.
#[test]
fn link_stats_count_both_ways_and_reset() {
    let (_app, webview, hub, port) = app();
    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);
    let mut snap = Value::Null;
    let counted = wait_until(Duration::from_secs(4), || {
        snap = invoke(&webview, "link_stats", json!({})).unwrap();
        snap["rxPackets"].as_u64() > Some(0) && snap["txPackets"].as_u64() > Some(0) && !snap["history"].as_array().unwrap().is_empty()
    });
    assert!(counted, "link stats never counted both ways: {snap}");
    assert!(snap["rxBytes"].as_u64() > Some(0));
    assert_eq!(snap["senders"][0]["sysid"], 1);
    // A Reset of a counting that was replaced since: refused.
    let stale = snap["epoch"].as_u64().unwrap().wrapping_sub(1);
    assert_eq!(invoke(&webview, "link_stats_reset", json!({ "epoch": stale })).unwrap(), json!(false));
    assert_eq!(invoke(&webview, "link_stats_reset", json!({ "epoch": snap["epoch"] })).unwrap(), json!(true));
    let after = invoke(&webview, "link_stats", json!({})).unwrap();
    assert!(after["rxPackets"].as_u64() < snap["rxPackets"].as_u64(), "reset kept the counts: {after}");
}

/// The MAVLink Inspector lists what the vehicle sent and what MCS sent (its GCS identity), with
/// field values only for the messages the UI has open.
#[test]
fn mavlink_inspector_lists_messages_in_and_out() {
    let (_app, webview, hub, port) = app();
    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);
    let _ = v.send(&H, &battery(77));
    let open = json!([{ "sysid": 1, "compid": 1, "id": 1 }]);
    let mut snap = Value::Null;
    let found = wait_until(Duration::from_secs(3), || {
        snap = invoke(&webview, "mavlink_inspector", json!({ "open": open })).unwrap();
        let names = |sysid: u64| -> Vec<String> {
            snap["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["key"]["sysid"] == sysid)
                .map(|m| m["name"].as_str().unwrap().to_string())
                .collect()
        };
        names(1).contains(&"SYS_STATUS".to_string()) && names(255).contains(&"HEARTBEAT".to_string())
    });
    assert!(found, "inspector never showed both directions: {snap}");
    let msgs = snap["messages"].as_array().unwrap();
    let sys_status = msgs.iter().find(|m| m["name"] == "SYS_STATUS").unwrap();
    let remaining = sys_status["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "battery_remaining")
        .unwrap();
    assert_eq!(remaining["value"], "77");
    let hb = msgs.iter().find(|m| m["name"] == "HEARTBEAT" && m["key"]["sysid"] == 1).unwrap();
    assert!(hb["fields"].is_null(), "not open, so no fields");
    assert!(hb["count"].as_u64().unwrap() >= 1);
    let ours = snap["components"].as_array().unwrap().iter().find(|c| c["sysid"] == 255).unwrap();
    assert_eq!((&ours["ours"], &ours["gcs"]), (&json!(true), &json!(true)));
    let autopilot = snap["components"].as_array().unwrap().iter().find(|c| c["sysid"] == 1).unwrap();
    assert_eq!((&autopilot["component"], &autopilot["mavType"]), (&json!("AUTOPILOT1"), &json!("FIXED_WING")));
}

/// Telemetry carries only the extra sources the HUD's user items show.
#[test]
fn watched_sources_are_in_the_snapshot() {
    let (_app, webview, hub, port) = app();
    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);
    invoke(&webview, "watch_sources", json!({ "ids": ["cpuLoad", "gps2Sats", "named:tank"] })).unwrap();
    let found = wait_until(Duration::from_secs(3), || {
        let _ = v.send(&H, &battery(50));
        for name in ["other", "tank"] {
            let _ = v.send(
                &H,
                &MavMessage::NAMED_VALUE_FLOAT(apm::NAMED_VALUE_FLOAT_DATA {
                    time_boot_ms: 1,
                    value: 2.5,
                    name: name.into(),
                }),
            );
        }
        hub.snapshot().vehicles[0].sources.contains_key("named:tank") && hub.named_values(1).len() == 2
    });
    let sources = serde_json::to_value(&hub.snapshot().vehicles[0]).unwrap()["sources"].clone();
    assert!(found, "{sources}");
    assert_eq!(sources["named:tank"], json!(2.5));
    assert!(sources["cpuLoad"].is_number() && sources.get("gps2Sats").is_none(), "{sources}");
    assert!(sources.get("named:other").is_none(), "heard, not watched: {sources}");
    assert_eq!(invoke(&webview, "named_values", json!({ "sysid": 1 })).unwrap(), json!(["other", "tank"]));
}

/// A graph's value is recorded from its first request on; later ones get only what is new.
#[test]
fn graph_samples_are_recorded_once_asked_for() {
    let (_app, webview, hub, port) = app();
    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);
    let ask = |after: u64| {
        let request = json!({ "sysid": 1, "ids": ["batteryRemaining", "gpsFix"], "after": after, "hz": null });
        invoke(&webview, "graph_samples", json!({ "request": request })).unwrap()
    };
    assert_eq!(ask(0)["series"], json!([{ "t": [], "v": [] }, { "t": [], "v": [] }]));
    let count = |r: &Value| r["series"][0]["v"].as_array().unwrap().len();
    let found = wait_until(Duration::from_secs(3), || {
        let _ = v.send(&H, &battery(50));
        count(&ask(0)) >= 2
    });
    let all = ask(0);
    assert!(found, "{all}");
    assert_eq!(all["series"][0]["v"][0].as_f64(), Some(50.0));
    let last = all["series"][0]["t"].as_array().unwrap().last().unwrap().as_f64().unwrap();
    assert!(last <= all["now"].as_f64().unwrap() + 1.0);
    assert!(count(&ask(all["next"].as_u64().unwrap())) < count(&all), "only new ones");
}

#[test]
fn link_status_reports_the_connection() {
    let (_app, webview, _hub, _port) = app();
    let r = invoke(&webview, "link_status", json!({})).unwrap();
    assert_eq!(r["connected"], json!(true));
}

/// SYSTEM > GCS Relay: the settings as the UI sends them open an endpoint; a secondary on it gets
/// the vehicle's telemetry through the Hub, and with control its commands reach the vehicle.
#[test]
fn relay_shares_the_link_with_a_secondary_ground_station() {
    let (_app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);
    let endpoint = |access: &str| {
        json!({ "config": { "enabled": true, "endpoints": [{
            "id": "e1", "enabled": true, "access": access, "answerReads": true, "allowedIps": [],
            "transport": { "kind": "udpServer", "port": 0, "localOnly": true },
        }]}})
    };
    let status = invoke(&webview, "relay_configure", endpoint("monitor")).unwrap();
    assert_eq!(status["endpoints"][0]["running"], json!(true), "{status}");
    let relay_port = status["endpoints"][0]["localPort"].as_u64().unwrap() as u16;

    let gcs = UdpSocket::bind("127.0.0.1:0").unwrap();
    gcs.connect(("127.0.0.1", relay_port)).unwrap();
    gcs.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let gcs = UdpConfig::from_socket(gcs, UdpMode::Udpout).unwrap().connect::<MavMessage>().unwrap();
    let me = MavHeader {
        system_id: 200,
        component_id: 190,
        sequence: 0,
    };
    let _ = gcs.send(&me, &heartbeat());
    let heard = wait_until(Duration::from_secs(5), || {
        let _ = v.send(&H, &battery(77));
        matches!(gcs.recv(), Ok((h, MavMessage::SYS_STATUS(s))) if h.system_id == 1 && s.battery_remaining == 77)
    });
    assert!(heard, "the secondary never got the vehicle's telemetry");
    let clients = &invoke(&webview, "relay_status", json!({})).unwrap()["endpoints"][0]["clients"];
    assert_eq!(clients[0]["sysid"], json!(200));

    let arm = MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        command: MavCmd::MAV_CMD_COMPONENT_ARM_DISARM,
        param1: 1.0,
        target_system: 1,
        target_component: 1,
        ..Default::default()
    });
    let arm_at_vehicle = |rx: &mpsc::Receiver<(MavMessage, Instant)>| {
        rx.try_iter()
            .any(|(m, _)| matches!(m, MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM))
    };
    // Monitor: kept from the vehicle.
    let _ = gcs.send(&me, &arm);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!arm_at_vehicle(&rx));
    // Control: sent on.
    invoke(&webview, "relay_configure", endpoint("control")).unwrap();
    let _ = gcs.send(&me, &arm);
    assert!(
        wait_until(Duration::from_secs(3), || arm_at_vehicle(&rx)),
        "the secondary's command never reached the vehicle"
    );
    invoke(&webview, "relay_configure", json!({ "config": { "enabled": false, "endpoints": [] } })).unwrap();
}

/// The "telemetry" event is what the logic engine reads: its field names must match
/// src/core/types.ts (camelCase), and a new value must reach the UI within the pump period.
#[test]
fn telemetry_event_carries_what_logic_functions_read() {
    let (app, _webview, hub, port) = app();
    let frames: Arc<Mutex<Vec<(Value, Instant)>>> = Arc::default();
    let f = frames.clone();
    app.listen("telemetry", move |e| {
        f.lock().unwrap().push((serde_json::from_str(e.payload()).unwrap(), Instant::now()));
    });
    super::spawn_telemetry_pump(app.handle().clone(), hub.clone(), Arc::new(crate::keep_awake::KeepAwake::new()));
    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);

    let with = |pct: i64| {
        move |frames: &Vec<(Value, Instant)>| {
            frames
                .iter()
                .find(|(s, _)| s["vehicles"][0]["batteryRemaining"] == json!(pct))
                .map(|(s, at)| (s.clone(), *at))
        }
    };
    v.send(&H, &battery(80)).unwrap();
    assert!(wait_until(Duration::from_secs(2), || with(80)(&frames.lock().unwrap()).is_some()));

    // Latency of this stage: vehicle packet → Hub → pump → event (the UI adds its own on top).
    let mut lat = Vec::new();
    let mut heartbeat_at = Instant::now();
    for i in 0..40 {
        let pct = 10 + i;
        // A heartbeat a second, as a vehicle sends: on a host that oversleeps, the loop outlasts
        // the 3 s after which the vehicle would count as lost.
        if heartbeat_at.elapsed() >= Duration::from_secs(1) {
            heartbeat_at = Instant::now();
            v.send(&H, &heartbeat()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(7 * (i as u64 % 5) + 20)); // don't lock to the pump
        let t0 = Instant::now();
        v.send(&H, &battery(pct as i8)).unwrap();
        assert!(wait_until(Duration::from_secs(1), || with(pct)(&frames.lock().unwrap()).is_some()));
        let (_, at) = with(pct)(&frames.lock().unwrap()).unwrap();
        lat.push(at.duration_since(t0).as_secs_f64() * 1000.0);
    }
    lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // How long the pump's own sleep of one period takes on this host, printed beside the latency.
    let period = Duration::from_millis(1000 / super::TELEMETRY_HZ);
    let slept = (0..5)
        .map(|_| {
            let t = Instant::now();
            std::thread::sleep(period);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .fold(0.0, f64::max);
    let period_ms = period.as_secs_f64() * 1000.0;
    println!(
        "[ipc] vehicle packet -> telemetry event: median {:.1} ms, max {:.1} ms (pump period {period_ms:.1} ms, slept as {slept:.1} ms here)",
        lat[lat.len() / 2],
        lat[lat.len() - 1],
    );
    // Not asserted on macOS: GitHub's macOS runners oversleep a 33 ms sleep by 3-5x, and by a
    // different amount from one moment to the next (105 and 178 ms measured), so no bound there
    // tells MCS's latency from the host's. Windows and Linux runners keep the bound.
    if !cfg!(target_os = "macos") {
        assert!(lat[lat.len() - 1] < period_ms + 50.0, "slower than a pump period + 50 ms");
    }

    let (snap, _) = with(49)(&frames.lock().unwrap()).unwrap();
    let veh = &snap["vehicles"][0];
    for key in [
        "sysid",
        "connected",
        "armed",
        "modeName",
        "batteryRemaining",
        "batteryVoltage",
        "systemStatus",
        "rcChannels",
        "servoOutputs",
        "fenceBreached",
        "lastWpReached",
        "landedState",
        "currentWp",
        "hasPosition",
    ] {
        assert!(veh.get(key).is_some(), "telemetry has no `{key}` (src/core/types.ts expects it)");
    }
    assert_eq!(veh["connected"], json!(true));
    assert_eq!(veh["modeName"], json!("Auto"));
    // Readouts (Quick, Status, logic conditions) arrive computed by Rust, in step with the raw value.
    assert_eq!(veh["readouts"]["batteryRemaining"], json!(49.0));
    assert_eq!(veh["readouts"]["modeName"], json!("Auto"));
    assert!(veh["readouts"].get("batteryCurrent").is_some());
}

/// Logic functions through the commands the UI uses: rules sent as the editor sends them (JSON),
/// a low battery at the vehicle, the command back at the vehicle, and the "logic" events the UI
/// gets on the way (state, the question, the "sent" line).
#[test]
fn logic_functions_from_the_ui_to_the_vehicle_and_back() {
    let (app, webview, hub, port) = app();
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    let e = events.clone();
    app.listen("logic", move |ev| e.lock().unwrap().push(serde_json::from_str(ev.payload()).unwrap()));
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);

    let rule = json!({
        "id": "r1", "name": "Release", "enabled": true, "confirm": true, "match": "all", "holdSec": 0,
        "conditions": [{ "id": "c1", "input": "field:batteryRemaining", "op": "lt", "values": [20] }],
        "actions": [
            { "id": "a1", "kind": "setServo", "when": "start", "params": { "servo": 9, "pwm": 1900 } },
            { "id": "a2", "kind": "hudText", "when": "start", "params": { "text": "LOW", "color": "red", "size": "large" } }
        ]
    });
    assert_eq!(invoke(&webview, "logic_set_rules", json!({ "rules": [rule] })), Ok(Value::Null));
    let state = invoke(&webview, "logic_state", json!({})).unwrap();
    assert_eq!(state["rules"][0]["name"], json!("Release"));
    assert_eq!(state["rules"][0]["conditions"][0]["op"], json!("lt"));

    let _ = v.send(&H, &battery(15));
    let ask = |evs: &Vec<Value>| evs.iter().find(|e| e["type"] == json!("ask")).cloned();
    assert!(
        wait_until(Duration::from_secs(2), || ask(&events.lock().unwrap()).is_some()),
        "no question asked"
    );
    let ask = ask(&events.lock().unwrap()).unwrap();
    assert_eq!(ask["what"], json!("set servo 9 to 1900 µs"));
    // The state event with the HUD text may come after the question.
    assert!(
        wait_until(Duration::from_secs(2), || events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e["type"] == json!("state") && e["hud"][0]["text"] == json!("LOW"))),
        "no HUD text in the logic state"
    );

    assert_eq!(invoke(&webview, "logic_answer", json!({ "id": ask["id"], "send": true })), Ok(Value::Null));
    let got = rx
        .iter()
        .take_while(|(_, at)| at.elapsed() < Duration::from_secs(3))
        .find_map(|(m, _)| match m {
            MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_SERVO => Some(c),
            _ => None,
        })
        .expect("no DO_SET_SERVO at the vehicle");
    assert_eq!((got.param1, got.param2), (9.0, 1900.0));
    assert!(wait_until(Duration::from_secs(1), || events.lock().unwrap().iter().any(|e| e["type"]
        == json!("message")
        && e["text"] == json!("Logic \"Release\": sent: set servo 9 to 1900 µs"))));

    // A rule the UI got wrong (unknown operator) is refused, not half-applied.
    let bad = json!({ "rules": [{ "id": "x", "name": "x", "conditions": [{ "id": "c", "input": "armed", "op": "maybe", "values": [] }] }] });
    assert!(invoke(&webview, "logic_set_rules", bad).is_err());
    assert_eq!(invoke(&webview, "logic_state", json!({})).unwrap()["rules"][0]["id"], json!("r1"));
}

#[test]
fn google_bing_downloads_follow_the_user_and_the_pc_policy() {
    let (app, webview, _hub, _port) = app();
    let off = json!({ "commercialDownloads": false, "lockedOff": false });
    assert_eq!(invoke(&webview, "tile_policy", json!({})), Ok(off.clone()));
    assert_eq!(
        invoke(&webview, "set_commercial_tiles", json!({ "enabled": true })),
        Ok(json!({ "commercialDownloads": true, "lockedOff": false }))
    );
    assert_eq!(invoke(&webview, "set_commercial_tiles", json!({ "enabled": false })), Ok(off));
    // Locked off for the PC (registry policy): asking to turn them on changes nothing.
    app.state::<AppState>().tiles.lock_commercial_downloads();
    let locked = json!({ "commercialDownloads": false, "lockedOff": true });
    assert_eq!(invoke(&webview, "set_commercial_tiles", json!({ "enabled": true })), Ok(locked.clone()));
    assert_eq!(invoke(&webview, "tile_policy", json!({})), Ok(locked));
}

#[test]
fn terrain_overlay_range_comes_from_the_terrain_folder() {
    let (app, webview, _hub, _port) = app();
    app.state::<AppState>().terrain.set_online(false); // never download in a test
    let dir = app.state::<AppState>().terrain.srtm().dir();
    std::fs::create_dir_all(&dir).unwrap();
    let flat: Vec<u8> = (0..1201 * 1201).flat_map(|_| 250i16.to_be_bytes()).collect();
    std::fs::write(dir.join("S36E149.hgt"), flat).unwrap();
    let view = |west: f64, level: u32| json!({ "west": west, "south": -35.6, "east": west + 0.2, "north": -35.5, "level": level });
    let r = invoke(&webview, "terrain_range", view(149.1, 12)).unwrap();
    for end in ["min", "max"] {
        assert!((r[end].as_f64().unwrap() - 250.0).abs() < 1e-6, "{r}");
    }
    assert_eq!((&r["downloading"], &r["generation"]), (&json!(false), &json!(0)));
    // Nothing known there, or zoomed out further than the overlay draws: no range.
    assert_eq!(invoke(&webview, "terrain_range", view(-20.1, 12)).unwrap()["min"], Value::Null);
    assert_eq!(invoke(&webview, "terrain_range", view(149.1, 8)).unwrap()["min"], Value::Null);
}

#[test]
fn terrain_comes_from_the_chosen_dataset() {
    let (app, webview, _hub, _port) = app();
    let terrain = app.state::<AppState>().terrain.clone();
    terrain.set_online(false); // never download in a test
    // A flat SRTM square (S36E149, 250 m) and a Terrain Tile at 610 m over the same spot.
    let dir = terrain.srtm().dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("S36E149.hgt"),
        (0..1201 * 1201).flat_map(|_| 250i16.to_be_bytes()).collect::<Vec<u8>>(),
    )
    .unwrap();
    let p = mcs_map::terrain_tiles::pixel_of(mcs_map::terrain_tiles::LOOKUP_LEVEL, -35.3, 149.1).unwrap();
    let tile = terrain.tiles().dir().join(p.key.0.to_string()).join(p.key.1.to_string());
    std::fs::create_dir_all(&tile).unwrap();
    let v = 610.0 + 32768.0_f64;
    let px = [(v / 256.0).floor() as u8, (v as u32 % 256) as u8, 0];
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 256, 256);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&(0..256 * 256).flat_map(|_| px).collect::<Vec<u8>>())
            .unwrap();
    }
    std::fs::write(tile.join(format!("{}.png", p.key.2)), png_bytes).unwrap();

    let at = |lat: f64, purpose: &str| invoke(&webview, "terrain_at", json!({ "lat": lat, "lon": 149.1, "fetch": false, "purpose": purpose })).unwrap();
    // SRTM by default.
    assert_eq!(at(-35.3, "maps"), json!({ "elevation": 250.0, "status": "ok", "dataset": "srtm" }));
    // The least memory still answers.
    assert_eq!(invoke(&webview, "set_terrain_memory", json!({ "megabytes": 0 })), Ok(Value::Null));
    assert_eq!(at(-35.3, "maps")["elevation"], json!(250.0));
    // Terrain Tiles chosen: every use reads them.
    let settings = json!({ "dataset": "terrainTiles", "fillGaps": { "maps": false, "mission": false, "vehicle": false, "sitl": false } });
    assert_eq!(invoke(&webview, "set_terrain_settings", json!({ "settings": settings })), Ok(Value::Null));
    assert_eq!(at(-35.3, "mission"), json!({ "elevation": 610.0, "status": "ok", "dataset": "terrainTiles" }));
    let heights = invoke(&webview, "terrain_elevations", json!({ "points": [[-35.3, 149.1]], "purpose": "sitl" })).unwrap();
    assert_eq!(heights, json!([610.0]));
    // Another square of the SRTM file, outside the tile: only where the use may fill the gap.
    assert_eq!(at(-35.9, "maps")["status"], json!("missing"));
    let settings = json!({ "dataset": "terrainTiles", "fillGaps": { "maps": true, "mission": false, "vehicle": false, "sitl": false } });
    invoke(&webview, "set_terrain_settings", json!({ "settings": settings })).unwrap();
    assert_eq!(at(-35.9, "maps"), json!({ "elevation": 250.0, "status": "ok", "dataset": "srtm" }));
    assert_eq!(at(-35.9, "mission")["status"], json!("missing"));
}

#[test]
fn custom_tile_servers_are_checked_by_rust() {
    let (_app, webview, _hub, _port) = app();
    let ok = json!({ "servers": [{ "id": "org-1", "url": "https://tiles.example.org/{z}/{x}/{y}.png", "maxZoom": 18 }] });
    assert_eq!(invoke(&webview, "set_custom_tile_servers", ok), Ok(Value::Null));
    let bad = json!({ "servers": [{ "id": "x", "url": "ftp://tiles.example.org/{z}/{x}/{y}", "maxZoom": 18 }] });
    let err = invoke(&webview, "set_custom_tile_servers", bad).unwrap_err();
    assert!(err.as_str().unwrap().contains("https://"), "{err}");
}

/// A plugin as SYSTEM > Plugins and the Plugin panel use it: added from its folder, a setting
/// changed, run on a mission (MCS writes the mission and job.json, fills in the arguments, the
/// run's page comes back), refused without a mission or when turned off. The "plugin" is
/// cmd.exe copying job.json to its page.
#[cfg(windows)]
#[test]
fn a_plugin_is_added_configured_and_run() {
    let (_app, webview, _hub, port) = app();
    let dir = plugin_home(port).join("dev-tool");
    std::fs::create_dir_all(&dir).unwrap();
    let cmd = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    let manifest = json!({
        "protocol": 1, "id": "dev-tool", "name": "Dev tool", "exe": cmd,
        "args": ["/c", "copy", "/y", "{job}", "{run}\\out.html"],
        "inputs": ["mission"], "page": "out.html",
        "params": [{ "id": "height", "label": "Height", "type": "number", "quantity": "alt", "default": 2 }]
    });
    std::fs::write(dir.join("mcs-plugin.json"), manifest.to_string()).unwrap();
    let dir_s = dir.display().to_string();

    let added = invoke(&webview, "plugin_add", json!({ "dir": dir_s })).unwrap();
    assert_eq!(added["enabled"], json!(true));
    assert_eq!(added["error"], Value::Null, "{added}");
    assert_eq!(added["values"]["height"], json!(2.0));
    invoke(&webview, "plugin_set_values", json!({ "dir": dir_s, "values": { "height": 7.5 } })).unwrap();
    let bad = invoke(&webview, "plugin_set_values", json!({ "dir": dir_s, "values": { "height": "tall" } })).unwrap_err();
    assert!(bad.as_str().unwrap().contains("doesn't take this value for: Height"), "{bad}");

    let no_mission = invoke(&webview, "plugin_run", json!({ "id": "dev-tool", "mission": null })).unwrap_err();
    assert!(no_mission.as_str().unwrap().contains("needs a mission"), "{no_mission}");

    let item = |command: u16, frame: u8, x: f64, y: f64, z: f64| json!({ "command": command, "frame": frame, "param1": 0, "param2": 0, "param3": 0, "param4": 0, "x": x, "y": y, "z": z, "autocontinue": true });
    let mission = json!({ "home": item(16, 0, 41.858, -87.607, 180.0), "items": [item(16, 3, 41.87, -87.6, 100.0)] });
    let done = invoke(&webview, "plugin_run", json!({ "id": "dev-tool", "mission": mission })).unwrap();
    assert_eq!(done["page"], json!("dev-tool/out.html"));
    let run = plugin_home(port).join("plugin-runs").join("dev-tool");
    let job: Value = serde_json::from_str(&std::fs::read_to_string(run.join("out.html")).unwrap()).unwrap();
    assert_eq!(job["params"]["height"], json!(7.5));
    assert_eq!(job["home"]["lat"], json!(41.858));
    assert!(std::fs::read_to_string(run.join("mission.waypoints")).unwrap().starts_with("QGC WPL 110"));

    invoke(&webview, "plugin_set_enabled", json!({ "dir": dir_s, "enabled": false })).unwrap();
    let off = invoke(&webview, "plugin_run", json!({ "id": "dev-tool", "mission": mission })).unwrap_err();
    assert!(off.as_str().unwrap().contains("turned off"), "{off}");
    let listed = invoke(&webview, "plugins_list", json!({})).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
}

/// A service (a batch file reading its input line by line) is started, gets the mission it
/// subscribed to, is refused telemetry it wasn't granted, and stops.
#[cfg(windows)]
#[test]
fn a_plugin_service_gets_what_it_was_granted_and_stops() {
    let (_app, webview, _hub, port) = app();
    let dir = plugin_home(port).join("dev-service");
    std::fs::create_dir_all(&dir).unwrap();
    // set /p reads one line of input (nothing at its end); each line read is counted (its text
    // isn't echoed: cmd would act on characters in it).
    let script = [
        "@echo off",
        "set /p HELLO=",
        "echo {\"type\":\"subscribe\",\"topics\":[\"mission\",\"telemetry\"]}",
        "echo {\"type\":\"status\",\"text\":\"hello read\"}",
        "set N=0",
        ":loop",
        "set LINE=",
        "set /p LINE=",
        "if not defined LINE exit /b 0",
        "set /a N+=1",
        "echo {\"type\":\"status\",\"text\":\"line %N%\"}",
        "goto loop",
    ]
    .join("\r\n");
    std::fs::write(dir.join("svc.cmd"), script).unwrap();
    let cmd = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    let manifest = json!({
        "protocol": 1, "id": "dev-service", "name": "Dev service", "exe": cmd,
        "service": { "args": ["/q", "/c", "{plugin}\\svc.cmd"] },
        "permissions": ["telemetry", "mission"]
    });
    std::fs::write(dir.join("mcs-plugin.json"), manifest.to_string()).unwrap();
    let dir_s = dir.display().to_string();
    invoke(&webview, "plugin_add", json!({ "dir": dir_s })).unwrap();
    invoke(&webview, "plugin_set_granted", json!({ "dir": dir_s, "granted": ["mission"] })).unwrap();

    let status = || -> String {
        let list = invoke(&webview, "plugin_services", json!({})).unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .find(|s| s["plugin"] == "dev-service")
            .map_or(String::new(), |s| s["status"].as_str().unwrap().to_string())
    };
    let wait_for = |want: &str| {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let now = status();
            if now.contains(want) {
                return now;
            }
            assert!(Instant::now() < until, "waited for {want:?}, status {now:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    invoke(&webview, "plugin_service_start", json!({ "id": "dev-service" })).unwrap();
    // Subscribing to the mission sends the latest one at once (none yet), and telemetry (not
    // granted) is refused. (set /p drops the rest of what arrives at once, so one or two lines
    // are counted, depending on whether they arrive together.)
    wait_for("line ");
    std::thread::sleep(Duration::from_millis(300));
    let before = status();
    let item = |command: u16, frame: u8, x: f64, y: f64, z: f64| json!({ "command": command, "frame": frame, "param1": 0, "param2": 0, "param3": 0, "param4": 0, "x": x, "y": y, "z": z, "autocontinue": true });
    let mission = json!({ "home": item(16, 0, 41.858, -87.607, 180.0), "items": [item(16, 3, 41.87, -87.6, 100.0)] });
    invoke(&webview, "plugins_mission", json!({ "mission": mission })).unwrap();
    // Nothing else is sent to it: the next line is the mission it subscribed to.
    let until = Instant::now() + Duration::from_secs(10);
    while status() == before {
        assert!(Instant::now() < until, "the mission didn't reach it ({before})");
        std::thread::sleep(Duration::from_millis(50));
    }

    invoke(&webview, "plugin_service_stop", json!({ "id": "dev-service" })).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while !invoke(&webview, "plugin_services", json!({})).unwrap().as_array().unwrap().is_empty() {
        assert!(Instant::now() < until, "service still listed after stop");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A plugin page's vehicle command: refused without the permission, sent and answered with the
/// vehicle's COMMAND_ACK when the plugin may send without asking, and asked first otherwise.
#[test]
fn a_plugin_command_needs_its_permission_and_asks_unless_allowed_not_to() {
    let (_app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);
    let dir = plugin_home(port).join("dev-cmd");
    std::fs::create_dir_all(&dir).unwrap();
    let cmd = if cfg!(windows) {
        std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into())
    } else {
        "/bin/sh".into()
    };
    let manifest = json!({ "protocol": 1, "id": "dev-cmd", "name": "Dev cmd", "exe": cmd, "args": [], "permissions": ["command"] });
    std::fs::write(dir.join("mcs-plugin.json"), manifest.to_string()).unwrap();
    let dir_s = dir.display().to_string();
    invoke(&webview, "plugin_add", json!({ "dir": dir_s })).unwrap();
    let servo = |pwm: u16| json!({ "id": "dev-cmd", "command": { "id": "c1", "kind": "setServo", "params": { "servo": 9, "pwm": pwm } } });

    let refused = invoke(&webview, "plugin_page_command", servo(1600)).unwrap();
    assert_eq!(refused["ok"], json!(false));
    assert!(refused["detail"].as_str().unwrap().contains("permission isn't granted"), "{refused}");

    // Granted, without asking: the vehicle's answer comes back.
    invoke(&webview, "plugin_set_granted", json!({ "dir": dir_s, "granted": ["command"] })).unwrap();
    invoke(&webview, "plugin_set_send_without_asking", json!({ "dir": dir_s, "on": true })).unwrap();
    let w = webview.clone();
    let call = std::thread::spawn(move || invoke(&w, "plugin_page_command", servo(1600)).unwrap());
    let got = rx
        .iter()
        .take_while(|(_, at)| at.elapsed() < Duration::from_secs(3))
        .find_map(|(m, _)| match m {
            MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_SERVO => Some(c),
            _ => None,
        })
        .expect("no DO_SET_SERVO at the vehicle");
    assert_eq!(got.param2, 1600.0);
    let ack = MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
        command: MavCmd::MAV_CMD_DO_SET_SERVO,
        result: apm::MavResult::MAV_RESULT_ACCEPTED,
        ..Default::default()
    });
    v.send(&H, &ack).unwrap();
    let r = call.join().unwrap();
    assert_eq!(
        (r["id"].clone(), r["ok"].clone(), r["detail"].clone()),
        (json!("c1"), json!(true), json!("accepted")),
        "{r}"
    );
    assert_eq!(r["what"], json!("set servo 9 to 1600 µs"));

    // Asking again: a question from the plugin, answered "don't send".
    invoke(&webview, "plugin_set_send_without_asking", json!({ "dir": dir_s, "on": false })).unwrap();
    let w = webview.clone();
    let call = std::thread::spawn(move || invoke(&w, "plugin_page_command", servo(1700)).unwrap());
    let mut ask = Value::Null;
    assert!(wait_until(Duration::from_secs(3), || {
        ask = invoke(&webview, "logic_state", json!({})).unwrap()["state"]["asks"][0].clone();
        !ask.is_null()
    }));
    assert_eq!((ask["from"].clone(), ask["rule"].clone()), (json!("plugin"), json!("Dev cmd")));
    invoke(&webview, "logic_answer", json!({ "id": ask["id"], "send": false })).unwrap();
    let r = call.join().unwrap();
    assert_eq!(r["detail"], json!("not sent (the user said no)"), "{r}");
}

/// LOGS: a DataFlash log opened as the UI does, a field's values for a graph, a fit, closed.
#[test]
fn review_bin_open_series_fit_close() {
    use mcs_dataflash::synth::{Value as W, Writer};
    let (_app, webview, _hub, port) = app();
    let mut w = Writer::new();
    w.units();
    let att = w.format("ATT", "Qf", "TimeUS,Roll", Some(("sd", "F0")));
    let mode = w.format("MODE", "QMBB", "TimeUS,Mode,ModeNum,Rsn", None);
    let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
    let mise = w.format("MISE", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
    w.msg(msg, &[W::Q(1_000_000), W::Z("ArduCopter V4.6.0 (abc)")]);
    let f = W::F(0.0);
    w.msg(mise, &[W::Q(1_200_000), W::H(3), W::H(2), W::H(17), f, f, f, f, W::L(0), W::L(0), f, W::B(3)]);
    w.msg(mode, &[W::Q(1_000_000), W::B(5), W::B(5), W::B(1)]);
    for i in 0..100u64 {
        w.msg(att, &[W::Q(1_000_000 + i * 10_000), W::F(i as f32)]);
    }
    let path = std::env::temp_dir().join("mcs-ipc-tests").join(format!("log-{port}.bin"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, w.finish()).unwrap();

    let summary = invoke(&webview, "review_open", json!({ "path": path.display().to_string(), "seq": 1 })).unwrap();
    assert_eq!(summary["firmware"], "ArduCopter");
    assert_eq!(summary["modes"][0]["name"], "Loiter", "named for the log's firmware");
    assert_eq!(summary["missionEvents"][0]["name"], "LOITER_UNLIM", "named as PLAN names it");
    let att = summary["messages"].as_array().unwrap().iter().find(|m| m["name"] == "ATT").unwrap();
    assert_eq!(att["fields"], json!([{ "name": "Roll", "unit": "deg" }]));

    let series = invoke(
        &webview,
        "review_series",
        json!({ "ids": ["ATT.Roll", "NOPE.X"], "from": 0.1, "to": 0.2, "columns": 800 }),
    )
    .unwrap();
    assert_eq!(series.as_array().unwrap().len(), 1, "unknown fields left out");
    assert_eq!(series[0]["value"].as_array().unwrap().len(), 13, "the stretch, one past each edge");
    let fit = invoke(&webview, "review_fit", json!({ "ids": ["ATT.Roll"], "from": 0.0, "to": 1.0 })).unwrap();
    assert!((fit[0]["slope"].as_f64().unwrap() - 100.0).abs() < 1e-6, "{fit}");

    invoke(&webview, "review_close", json!({ "seq": 2 })).unwrap();
    let err = invoke(&webview, "review_series", json!({ "ids": ["ATT.Roll"], "from": 0.0, "to": 1.0, "columns": 10 })).unwrap_err();
    assert_eq!(err, "No log is open");
    let err = invoke(
        &webview,
        "review_open",
        json!({ "path": path.with_extension("missing").display().to_string(), "seq": 3 }),
    )
    .unwrap_err();
    assert!(err.as_str().unwrap().contains("log-"), "names the file: {err}");
    std::fs::remove_file(&path).ok();
}

/// REVIEW: a PX4 log opened, an array field's values.
#[test]
fn review_ulg_open_and_series() {
    use mcs_ulog::synth::{Value as V, Writer};
    let (_app, webview, _hub, port) = app();
    let mut w = Writer::new(1_000_000, 0, 0);
    w.info_text("sys_name", "PX4");
    w.info_u32("ver_sw_release", 0x010F_00FF);
    w.format("vehicle_status:uint64_t timestamp;uint8_t nav_state;uint8_t arming_state;");
    w.format("vehicle_attitude:uint64_t timestamp;float[4] q;");
    let (status, att) = (w.subscribe("vehicle_status", 0), w.subscribe("vehicle_attitude", 0));
    w.data(status, &[V::U64(1_000_000), V::U8(21), V::U8(2)]);
    w.text(4, 1_500_000, "Low battery");
    for i in 0..100u64 {
        w.data(att, &[V::U64(1_000_000 + i * 10_000), V::F(1.0), V::F(0.0), V::F(0.0), V::F(i as f32)]);
    }
    let path = std::env::temp_dir().join("mcs-ipc-tests").join(format!("log-{port}.ulg"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, w.finish()).unwrap();

    let s = invoke(&webview, "review_open", json!({ "path": path.display().to_string(), "seq": 1 })).unwrap();
    assert_eq!(
        (&s["format"], &s["firmware"], &s["banner"]),
        (&json!("ulg"), &json!("Px4"), &json!("PX4 V1.15.0"))
    );
    assert_eq!(s["modes"][0]["name"], "Orbit");
    assert_eq!(s["texts"][0]["severity"], 4);
    let series = invoke(
        &webview,
        "review_series",
        json!({ "ids": ["vehicle_attitude.q[3]", "vehicle_attitude.nope"], "from": 0.0, "to": 1.0, "columns": 800 }),
    )
    .unwrap();
    assert_eq!(series.as_array().unwrap().len(), 1, "unknown fields left out");
    assert_eq!(series[0]["value"].as_array().unwrap().len(), 100);
    invoke(&webview, "review_close", json!({ "seq": 2 })).unwrap();
    std::fs::remove_file(&path).ok();
}

/// The Joystick panel's path: the setup from the UI, turned on for the vehicle, the sticks reach
/// it as RC_CHANNELS_OVERRIDE (scaled to the RC ranges the UI filled in), and turning it off hands
/// every channel back to the radio (0); the UI hears both in the `joystick` event.
#[test]
fn joystick_sticks_reach_the_vehicle_and_turning_off_releases_them() {
    use mcs_joystick::pad::{FakePads, PadState};
    let (app, webview, hub, port) = app();
    let pads = FakePads::gamepad();
    app.manage(super::joystick::start(app.handle(), hub.clone(), Box::new(pads.clone())));
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    let e = events.clone();
    app.listen("joystick", move |ev| e.lock().unwrap().push(serde_json::from_str(ev.payload()).unwrap()));
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);

    let mut config = invoke(&webview, "joystick_preset", json!({ "firmware": "ArduPlane" })).unwrap();
    assert_eq!(config["output"], json!("rcOverride"));
    assert_eq!(config["axes"][0]["device"], json!("xinput:0"));
    // Without the vehicle's RC ranges it refuses.
    let refused = invoke(&webview, "joystick_start", json!({ "sysid": 1, "config": config })).unwrap_err();
    assert!(refused.as_str().unwrap().contains("RC1_MIN"), "{refused}");
    // It starts with the setup the UI checked, sent with the start.
    for b in config["axes"].as_array_mut().unwrap() {
        b["range"] = json!({ "min": 1000, "trim": 1500, "max": 2000 });
    }
    assert_eq!(invoke(&webview, "joystick_start", json!({ "sysid": 1, "config": config })), Ok(Value::Null));

    // Left stick full up: throttle (channel 3) to RC3_MAX.
    pads.set("xinput:0", PadState::gamepad([0.0, 1.0, 0.0, 0.0], [0.0; 2], &[]));
    // The first override that matches within 3 s (a real deadline: the Hub's heartbeats never
    // stop arriving, and the vehicle may hear nothing at all).
    let find_override = |want: &dyn Fn(&apm::RC_CHANNELS_OVERRIDE_DATA) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            match rx.recv_timeout(left).ok()? {
                (MavMessage::RC_CHANNELS_OVERRIDE(o), _) if want(&o) => return Some(o),
                _ => {}
            }
        }
    };
    let o = find_override(&|o| o.chan3_raw == 2000).expect("no throttle override at the vehicle");
    assert_eq!((o.target_system, o.target_component), (1, 1));
    assert_eq!((o.chan1_raw, o.chan2_raw, o.chan4_raw, o.chan5_raw), (1500, 1500, 1500, 0));

    assert_eq!(invoke(&webview, "joystick_stop", json!({})), Ok(Value::Null));
    let released = find_override(&|o| o.chan3_raw == 0).expect("no release at the vehicle");
    assert_eq!([released.chan1_raw, released.chan2_raw, released.chan4_raw], [0, 0, 0]);
    let state = invoke(&webview, "joystick_state", json!({})).unwrap();
    assert_eq!(state["active"], Value::Null);
    assert_eq!(state["lastStop"][0], json!("user"));
    assert!(wait_until(Duration::from_secs(2), || events.lock().unwrap().len() >= 2));
    let kinds: Vec<Value> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] != json!("devices"))
        .map(|e| e["kind"].clone())
        .collect();
    assert_eq!(kinds, vec![json!("started"), json!("stopped")]);

    // A "release" that isn't one is refused: only zeros (Sub: neutral) skip the heartbeat check.
    assert!(hub.rc_override(hub.link_id(), 1, [1500; 8], true).is_err());
    assert!(hub.manual_control(hub.link_id(), 1, [0, 0, 1000, 0], 0, true).is_err());
    assert!(hub.manual_control(hub.link_id(), 1, [0, 0, 500, 0], 1, true).is_err());

    // A takeover of the link's port (DroneCAN SLCAN): the joystick is released first, and no
    // start gets in until it is over. Here the takeover fails, so the link stays open.
    pads.set("xinput:0", PadState::gamepad([0.0; 4], [0.0; 2], &[]));
    assert_eq!(invoke(&webview, "joystick_start", json!({ "sysid": 1, "config": config })), Ok(Value::Null));
    // One whose check refuses (firmware: the link changed, or the vehicle armed) stops nothing.
    let refused: Result<(), String> = hub.take_over_link_if(|_| Err("the connection changed".into()), |_| unreachable!("refused"));
    assert!(refused.is_err());
    assert_ne!(
        invoke(&webview, "joystick_state", json!({})).unwrap()["active"],
        Value::Null,
        "still on after a refused takeover"
    );
    let taken: Result<(), String> = hub.take_over_link(|_| {
        assert_eq!(
            invoke(&webview, "joystick_state", json!({})).unwrap()["active"],
            Value::Null,
            "released before the takeover"
        );
        let refused = invoke(&webview, "joystick_start", json!({ "sysid": 1, "config": config })).unwrap_err();
        assert!(refused.as_str().unwrap().contains("opening or closing"), "{refused}");
        Err("the autopilot has no SLCAN".into())
    });
    assert!(taken.is_err());
    assert_eq!(invoke(&webview, "joystick_state", json!({})).unwrap()["active"], Value::Null);

    // Disconnecting while on: the Hub's closing hook sends the whole release on the link first.
    pads.set("xinput:0", PadState::gamepad([0.0; 4], [0.0; 2], &[]));
    assert_eq!(invoke(&webview, "joystick_start", json!({ "sysid": 1, "config": config })), Ok(Value::Null));
    pads.set("xinput:0", PadState::gamepad([0.0, 1.0, 0.0, 0.0], [0.0; 2], &[]));
    find_override(&|o| o.chan3_raw == 2000).expect("on again");
    hub.disconnect();
    let mut releases = 0;
    while let Some(o) = find_override(&|_| true) {
        if o.chan3_raw == 0 {
            releases += 1;
        }
    }
    assert_eq!(
        releases,
        mcs_joystick::runner::RELEASE_SENDS as usize,
        "the whole release before the link closed"
    );
    let state = invoke(&webview, "joystick_state", json!({})).unwrap();
    assert_eq!(state["active"], Value::Null);
}

/// An .apj file: the image zlib-wrapped as stored (uncompressed) blocks, base64-encoded.
fn apj_file(dir: &std::path::Path, board_id: u32, image: &[u8]) -> String {
    let mut z = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = image.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        z.push(u8::from(i + 1 == chunks.len()));
        let n = c.len() as u16;
        z.extend(n.to_le_bytes());
        z.extend((!n).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in image {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for c in z.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            b64.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    let path = dir.join(format!("fw-{board_id}.apj"));
    std::fs::write(
        &path,
        format!(r#"{{"board_id": {board_id}, "summary": "TestBoard", "version": "0.1", "image": "{b64}"}}"#),
    )
    .unwrap();
    path.to_string_lossy().into_owned()
}

/// VEHICLE > Install Firmware: what the page shows about a file, and the refusals it relies on
/// (armed, a link that is not USB), each before anything starts.
#[test]
fn firmware_commands_check_before_starting() {
    let (_app, webview, hub, port) = app();
    let dir = std::env::temp_dir().join("mcs-ipc-tests").join(format!("firmware-{port}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = apj_file(&dir, 140, &[0x5a; 5000]);

    let info = invoke(&webview, "firmware_file_info", json!({ "path": path })).unwrap();
    assert_eq!(
        (info["boardId"].clone(), info["size"].clone(), info["summary"].clone()),
        (json!(140), json!(5000), json!("TestBoard"))
    );
    let bad = dir.join("bad.apj");
    std::fs::write(&bad, "{}").unwrap();
    let e = invoke(&webview, "firmware_file_info", json!({ "path": bad.to_str().unwrap() })).unwrap_err();
    assert!(e.as_str().unwrap().contains("board_id"), "{e}");

    let (v, _rx) = vehicle(port);
    discovered(&hub, &v);
    let link = hub.link_id();
    assert_eq!(hub.snapshot().link, link, "the page pairs the vehicle with this link");
    // Chosen on another link: refused (it may have brought another vehicle with the same ID).
    let e = invoke(&webview, "firmware_flash", json!({ "path": path, "sysid": 1, "link": link + 1 })).unwrap_err();
    assert!(e.as_str().unwrap().contains("connection changed"), "{e}");
    let e = invoke(&webview, "firmware_flash", json!({ "path": path, "sysid": 1 })).unwrap_err();
    assert!(e.as_str().unwrap().contains("no link"), "{e}");
    // Connected over UDP: firmware goes over the board's USB cable.
    let e = invoke(&webview, "firmware_flash", json!({ "path": path, "sysid": 1, "link": link })).unwrap_err();
    assert!(e.as_str().unwrap().contains("USB"), "{e}");
    // Armed: refused first.
    let armed = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED | MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED,
        ..match heartbeat() {
            MavMessage::HEARTBEAT(h) => h,
            _ => unreachable!(),
        }
    });
    let header = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    assert!(wait_until(Duration::from_secs(3), || {
        v.send(&header, &armed).unwrap();
        hub.vehicle_snapshot(1).is_some_and(|s| s.armed)
    }));
    let e = invoke(&webview, "firmware_flash", json!({ "path": path, "sysid": 1, "link": link })).unwrap_err();
    assert!(e.as_str().unwrap().contains("armed"), "{e}");
    // A bootloader file is checked before anything waits for a board: a firmware file is not one.
    let e = invoke(&webview, "firmware_install_bootloader", json!({ "path": path, "platform": null })).unwrap_err();
    assert!(e.as_str().unwrap().contains(".apj"), "{e}");
    let e = invoke(&webview, "firmware_install_bootloader", json!({ "path": null, "platform": null })).unwrap_err();
    assert!(e.as_str().unwrap().contains("Choose"), "{e}");
    // Nothing started.
    let s = invoke(&webview, "firmware_state", json!({})).unwrap();
    assert_eq!((s["phase"].clone(), s["job"].clone()), (json!("idle"), json!("firmware")));
}

/// The Video panel's commands: a source as the UI sends it opens, its records come as raw bytes
/// (here: why nothing plays), and a closed stream says so.
#[test]
fn a_video_stream_opens_and_says_why_it_ended() {
    let (_app, webview, _hub, _port) = app();
    let address = json!({ "url": "ftp://127.0.0.1/x", "username": "", "password": "" });
    let id = invoke(
        &webview,
        "video_open",
        json!({ "source": { "kind": "web", "address": address, "stream": null } }),
    )
    .unwrap();
    let request = InvokeRequest {
        cmd: "video_take".into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" }.parse().unwrap(),
        body: InvokeBody::Json(json!({ "id": id })),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    let tauri::ipc::InvokeResponseBody::Raw(records) = get_ipc_response(&webview, request).unwrap() else {
        panic!("the records are not raw bytes")
    };
    assert_eq!(records[0], 4);
    let end: Value = serde_json::from_slice(&records[16..]).unwrap();
    assert_eq!(end["reason"], json!("unsupported"));
    let rtsp = json!({ "kind": "rtsp", "address": address, "transport": "udp" });
    invoke(&webview, "video_open", json!({ "source": rtsp })).unwrap();
    invoke(&webview, "video_close", json!({ "id": id })).unwrap();
    assert!(invoke(&webview, "video_take", json!({ "id": id })).is_err());
}

/// RTK / GPS Inject's path: corrections from a base on TCP reach the vehicle as GPS_RTCM_DATA (a
/// short frame whole, a long one in fragments with one sequence id); with sending off they are
/// counted but not sent; a TCP source can't be surveyed in.
#[test]
fn rtk_corrections_reach_the_vehicle() {
    use mcs_rtk::packets::rtcm_frame;
    use std::io::Write as _;
    let (app, webview, hub, port) = app();
    app.manage(super::rtk::start(hub.clone()));
    let (v, rx) = vehicle(port);
    discovered(&hub, &v);

    let base = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base_port = base.local_addr().unwrap().port();
    let (go, wait_go) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let (mut sock, _) = base.accept().unwrap();
        let frame = |number: u16, len: usize| {
            let mut p = vec![0u8; len];
            p[0] = (number >> 4) as u8;
            p[1] = ((number & 0x0f) << 4) as u8;
            rtcm_frame(&p)
        };
        // Each send waits for the test, so it knows whether sending was on.
        while wait_go.recv().is_ok() {
            sock.write_all(&frame(1005, 19)).unwrap();
            sock.write_all(&frame(1074, 400)).unwrap();
        }
    });
    let config =
        json!({ "source": { "kind": "tcp", "host": "127.0.0.1", "port": base_port }, "ubloxSetup": false, "surveyIn": { "accuracyM": 2.0, "durationS": 60 } });
    let s = invoke(&webview, "rtk_connect", json!({ "config": config, "inject": true })).unwrap();
    assert_eq!(s["source"], json!(format!("TCP 127.0.0.1:{base_port}")));
    assert!(wait_until(
        Duration::from_secs(5),
        || invoke(&webview, "rtk_status", json!({})).unwrap()["state"] == json!("connected")
    ));
    go.send(()).unwrap();

    // 25-byte frame: one message; 406-byte frame: 180 + 180 + 46, fragmented, one sequence id.
    let mut got: Vec<(u8, u8)> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while got.len() < 4 {
        let left = deadline.checked_duration_since(Instant::now()).expect("GPS_RTCM_DATA didn't reach the vehicle");
        if let Ok((MavMessage::GPS_RTCM_DATA(d), _)) = rx.recv_timeout(left) {
            got.push((d.flags, d.len));
        }
    }
    assert_eq!(got[0].0 & 1, 0, "not fragmented");
    assert_eq!(got[0].1, 25);
    assert_eq!(got[1..].iter().map(|g| g.1).collect::<Vec<_>>(), vec![180, 180, 46]);
    assert_eq!(got[1..].iter().map(|g| (g.0 >> 1) & 3).collect::<Vec<_>>(), vec![0, 1, 2]);
    assert!(got[1..].iter().all(|g| g.0 & 1 == 1 && g.0 >> 3 == got[1].0 >> 3));
    // The counters change after the frame is sent: wait for them, not only for the vehicle.
    assert!(wait_until(Duration::from_secs(5), || {
        let s = invoke(&webview, "rtk_status", json!({})).unwrap();
        (s["frames"].clone(), s["sent"].clone()) == (json!(2), json!(2))
    }));

    // Sending off: counted, not sent.
    assert_eq!(invoke(&webview, "rtk_set_inject", json!({ "on": false })).unwrap()["inject"], json!(false));
    go.send(()).unwrap();
    assert!(wait_until(
        Duration::from_secs(5),
        || invoke(&webview, "rtk_status", json!({})).unwrap()["frames"] == json!(4)
    ));
    assert_eq!(invoke(&webview, "rtk_status", json!({})).unwrap()["sent"], json!(2));

    let refused = invoke(&webview, "rtk_survey_in", json!({ "settings": { "accuracyM": 2.0, "durationS": 60 } })).unwrap_err();
    assert!(refused.as_str().unwrap().contains("serial port"), "{refused}");
    assert_eq!(invoke(&webview, "rtk_disconnect", json!({})).unwrap()["state"], json!("off"));
}

/// VEHICLE > Passthrough with ArduPilot before 4.7.4: after passthrough timed out the autopilot sends
/// heartbeats but takes nothing on the port. Finish doesn't keep sending into it: it lets the port go
/// and asks for a restart; after the restart, Finish puts the settings back.
#[test]
fn passthrough_asks_for_a_restart_when_the_autopilot_stops_reading() {
    use mcs_vehicle::passthrough_fake::FakePassthrough;
    let (_app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    let fake = Arc::new(Mutex::new(FakePassthrough::new(Duration::from_millis(50))));
    fake.lock().unwrap().deaf_after_timeout = true;
    let (f, vv) = (fake.clone(), v.clone());
    std::thread::spawn(move || {
        loop {
            let mut out = f.lock().unwrap().tick();
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok((m, _)) => out.extend(f.lock().unwrap().handle(&m)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(_) => {}
            }
            out.iter().for_each(|m| drop(vv.send(&H, m)));
        }
    });
    assert!(wait_until(Duration::from_secs(3), || hub.vehicle_target(1).is_ok()));
    let state = || invoke(&webview, "passthrough_state", json!({})).unwrap();
    let options = json!({ "options": { "sysid": 1, "port": 2, "baud": 57, "timeoutS": 60, "secondUsb": null } });
    assert_eq!(invoke(&webview, "passthrough_start", options).unwrap()["phase"], "ready");

    invoke(&webview, "passthrough_finish", json!({})).unwrap();
    assert!(wait_until(Duration::from_secs(30), || state()["phase"] == "leftover"), "{}", state());
    let error = state()["error"].as_str().unwrap_or_default().to_string();
    assert!(error.contains("4.7.4") && error.contains("Unplug USB"), "{error}");
    assert!(!hub.is_connected(), "MCS let the port go");
    assert_eq!(fake.lock().unwrap().get("SERIAL2_BAUD"), 57.0, "nothing put back yet");

    // The user power-cycles the autopilot, then presses Finish again.
    fake.lock().unwrap().restart();
    invoke(&webview, "passthrough_finish", json!({})).unwrap();
    assert!(wait_until(Duration::from_secs(30), || state()["phase"] == "idle"), "{}", state());
    let f = fake.lock().unwrap();
    assert_eq!([f.get("SERIAL2_BAUD"), f.get("SERIAL_PASSTIMO"), f.get("SERIAL_PASS2")], [921.0, 15.0, -1.0]);
}

/// VEHICLE > Passthrough: the port is handed over (MCS disconnects) with what was changed noted on
/// disk, and Finish connects again and puts it back; a note an earlier run of MCS left is told when
/// the vehicle appears, and put back when the user says so.
#[test]
fn passthrough_hands_the_port_over_and_puts_the_settings_back() {
    use mcs_vehicle::passthrough_fake::FakePassthrough;
    let (app, webview, hub, port) = app();
    let (v, rx) = vehicle(port);
    let fake = Arc::new(Mutex::new(FakePassthrough::new(Duration::from_millis(50))));
    let (f, vv) = (fake.clone(), v.clone());
    std::thread::spawn(move || {
        loop {
            let mut out = f.lock().unwrap().tick();
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok((m, _)) => out.extend(f.lock().unwrap().handle(&m)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(_) => {}
            }
            out.iter().for_each(|m| drop(vv.send(&H, m)));
        }
    });
    assert!(wait_until(Duration::from_secs(3), || hub.vehicle_target(1).is_ok()));
    let state = || invoke(&webview, "passthrough_state", json!({})).unwrap();
    assert_eq!(state()["phase"], "idle");
    assert!(invoke(&webview, "passthrough_finish", json!({})).is_err());

    let options = json!({ "options": { "sysid": 1, "port": 2, "baud": 57, "timeoutS": 60, "secondUsb": null } });
    let on = invoke(&webview, "passthrough_start", options.clone()).unwrap();
    assert_eq!((&on["phase"], &on["record"]["port"]), (&json!("ready"), &json!(2)));
    assert!(!hub.is_connected(), "the port is the other program's");
    assert!(fake.lock().unwrap().taken());
    std::thread::sleep(Duration::from_millis(100));
    let handed = fake.lock().unwrap().to_device;
    let kept = std::fs::read_to_string(passthrough_file(port)).unwrap();
    assert!(kept.contains("SERIAL2_BAUD") && kept.contains("921"), "{kept}");
    assert!(invoke(&webview, "passthrough_start", options).is_err(), "one at a time");

    assert_eq!(invoke(&webview, "passthrough_finish", json!({})).unwrap()["phase"], "waiting");
    assert!(wait_until(Duration::from_secs(20), || state()["phase"] == "idle"), "{}", state());
    let end = state();
    assert_eq!((&end["record"], &end["error"], &end["reboot"]), (&json!(null), &json!(null), &json!(1)));
    assert!(!passthrough_file(port).exists());
    let values = || {
        let f = fake.lock().unwrap();
        [f.get("SERIAL2_BAUD"), f.get("SERIAL_PASSTIMO"), f.get("SERIAL_PASS2")]
    };
    assert_eq!(values(), [921.0, 15.0, -1.0]);
    assert_eq!(fake.lock().unwrap().to_device, handed, "MCS left the port alone");

    // MCS closed during passthrough: the next run finds the note.
    std::fs::write(passthrough_file(port), kept).unwrap();
    fake.lock()
        .unwrap()
        .params
        .extend([("SERIAL2_BAUD".to_string(), 57.0), ("SERIAL_PASSTIMO".to_string(), 60.0)]);
    app.state::<Arc<super::passthrough::PassthroughHost>>().reload();
    assert_eq!(state()["phase"], "leftover");
    let (tx, told) = mpsc::channel();
    app.listen("gcs-message", move |e| drop(tx.send(e.payload().to_string())));
    super::passthrough::vehicle_found(app.handle(), 1);
    let text = told.recv_timeout(Duration::from_secs(5)).expect("told");
    assert!(text.contains("SERIAL2_BAUD = 57") && !text.contains("PASS2"), "{text}");
    invoke(&webview, "passthrough_finish", json!({})).unwrap();
    assert!(wait_until(Duration::from_secs(20), || state()["phase"] == "idle"), "{}", state());
    assert_eq!(values(), [921.0, 15.0, -1.0]);
}
