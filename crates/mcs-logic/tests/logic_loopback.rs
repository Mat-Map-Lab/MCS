//! Logic functions end to end, on loopback: a fake ArduPlane on UDP, the Hub, and the logic
//! runner. What a function does must reach the vehicle as MAVLink, what it shows must reach the
//! UI as `LogicEvent`s, and questions / plan requests must round-trip.

use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod common;

use common::{fake_vehicle, listen, recv, wait_for};
use mcs_logic::model::*;
use mcs_logic::runner::{ActionOutcome, AskFrom, Logic, LogicEvent, LogicOptions, Request, SwitchState};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavMissionResult, MavModeFlag};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::mission::{Mission, MissionItem};

const SYSID: u8 = 1;

/// What the fake vehicle reports; tests change it while it runs.
#[derive(Default)]
struct Knobs {
    battery: AtomicI8,
    armed: AtomicBool,
    current_wp: AtomicU16,
    stop: AtomicBool,
}

struct Rig {
    hub: Arc<Hub>,
    /// The hub's UDP port (for a second vehicle).
    port: u16,
    knobs: Arc<Knobs>,
    /// Everything the vehicle received.
    got: Arc<Mutex<Vec<MavMessage>>>,
    /// Messages for the vehicle to send once (STATUSTEXT).
    say: Arc<Mutex<Vec<MavMessage>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.knobs.stop.store(true, Ordering::Relaxed);
    }
}

fn rig() -> Rig {
    let hub = Arc::new(Hub::new(|_| {}));
    let port = listen(&hub);
    let knobs = Arc::new(Knobs {
        battery: AtomicI8::new(80),
        ..Default::default()
    });
    let got: Arc<Mutex<Vec<MavMessage>>> = Arc::default();
    let say: Arc<Mutex<Vec<MavMessage>>> = Arc::default();
    let v = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };

    // Telemetry, 20 Hz.
    {
        let (v, knobs, say) = (v.clone(), knobs.clone(), say.clone());
        std::thread::spawn(move || {
            while !knobs.stop.load(Ordering::Relaxed) {
                let armed = if knobs.armed.load(Ordering::Relaxed) {
                    MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                } else {
                    MavModeFlag::empty()
                };
                let _ = v.send(
                    &h,
                    &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                        custom_mode: 10, // Auto
                        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED | armed,
                        system_status: apm::MavState::MAV_STATE_STANDBY,
                        mavlink_version: 3,
                    }),
                );
                let _ = v.send(
                    &h,
                    &MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                        voltage_battery: 12_600,
                        current_battery: 150,
                        battery_remaining: knobs.battery.load(Ordering::Relaxed),
                        ..Default::default()
                    }),
                );
                let _ = v.send(
                    &h,
                    &MavMessage::MISSION_CURRENT(apm::MISSION_CURRENT_DATA {
                        seq: knobs.current_wp.load(Ordering::Relaxed),
                        ..Default::default()
                    }),
                );
                for m in say.lock().unwrap().drain(..) {
                    let _ = v.send(&h, &m);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    // Replies: parameters (ARSPD_AUTOCAL), mission upload, and COMMAND_ACK (as ArduPilot: reboot
    // fails while armed unless P6 is the magic number; MAV_CMD_USER_1 isn't supported).
    {
        let (v, knobs, got) = (v.clone(), knobs.clone(), got.clone());
        std::thread::spawn(move || {
            let mut param = 0.0f32;
            let mut expecting: Option<(u16, u16)> = None; // (next seq, count)
            let pv = |value: f32| {
                MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                    param_value: value,
                    param_count: 1,
                    param_index: 0,
                    param_id: "ARSPD_AUTOCAL".into(),
                    param_type: apm::MavParamType::MAV_PARAM_TYPE_INT8,
                })
            };
            let request = |seq| {
                MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                    seq,
                    target_system: 255,
                    target_component: 190,
                    ..Default::default()
                })
            };
            while !knobs.stop.load(Ordering::Relaxed) {
                let Some(m) = recv(&v) else { continue };
                got.lock().unwrap().push(m.clone());
                let reply = match &m {
                    MavMessage::PARAM_REQUEST_READ(r) if r.param_id.to_str().unwrap_or("") == "ARSPD_AUTOCAL" => Some(pv(param)),
                    MavMessage::PARAM_SET(s) if s.param_id.to_str().unwrap_or("") == "ARSPD_AUTOCAL" => {
                        param = s.param_value;
                        Some(pv(param))
                    }
                    MavMessage::COMMAND_LONG(c) => {
                        use apm::MavResult::*;
                        let result = match c.command {
                            MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN if knobs.armed.load(Ordering::Relaxed) && c.param6 != 20190226.0 => MAV_RESULT_FAILED,
                            MavCmd::MAV_CMD_USER_1 => MAV_RESULT_UNSUPPORTED,
                            _ => MAV_RESULT_ACCEPTED,
                        };
                        Some(MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                            command: c.command,
                            result,
                            ..Default::default()
                        }))
                    }
                    MavMessage::MISSION_COUNT(c) => {
                        expecting = Some((0, c.count));
                        Some(request(0))
                    }
                    MavMessage::MISSION_ITEM_INT(i) => match expecting {
                        Some((seq, count)) if i.seq == seq && seq + 1 < count => {
                            expecting = Some((seq + 1, count));
                            Some(request(seq + 1))
                        }
                        Some((seq, count)) if i.seq == seq && seq + 1 == count => {
                            expecting = None;
                            Some(MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                                mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
                                ..Default::default()
                            }))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(r) = reply {
                    let _ = v.send(&h, &r);
                }
            }
        });
    }
    assert!(
        wait_for(Duration::from_secs(3), || hub.snapshot().vehicles.iter().any(|v| v.sysid == SYSID)),
        "no vehicle"
    );
    Rig { hub, port, knobs, got, say }
}

type Events = Arc<Mutex<Vec<LogicEvent>>>;

fn logic(r: &Rig, store: Option<std::path::PathBuf>) -> (Logic, Events) {
    let events: Events = Arc::default();
    let e = events.clone();
    let l = Logic::start(
        r.hub.clone(),
        LogicOptions {
            store,
            mission_busy: Arc::default(),
        },
        move |ev| e.lock().unwrap().push(ev),
    );
    (l, events)
}

static NEXT: AtomicU16 = AtomicU16::new(0);
fn id() -> String {
    format!("i{}", NEXT.fetch_add(1, Ordering::Relaxed))
}
fn cond(input: &str, op: Op, values: Vec<Scalar>) -> Condition {
    Condition {
        id: id(),
        input: input.into(),
        op,
        values,
        arg: None,
    }
}
fn act(kind: ActionKind, params: &[(&str, Scalar)]) -> Action {
    Action {
        id: id(),
        kind,
        when: When::Start,
        params: params.iter().map(|(k, v)| ((*k).into(), v.clone())).collect(),
    }
}
fn rule(confirm: bool, conditions: Vec<Condition>, actions: Vec<Action>) -> LogicRule {
    LogicRule {
        id: id(),
        name: "R".into(),
        enabled: true,
        confirm,
        match_: Match::All,
        conditions,
        hold_sec: 0.0,
        actions,
        vehicle: Default::default(),
        vehicle_kind: Default::default(),
    }
}
fn low() -> Condition {
    cond("field:batteryRemaining", Op::Lt, vec![Scalar::Number(20.0)])
}
fn servo(pwm: f64) -> Action {
    act(ActionKind::SetServo, &[("servo", Scalar::Number(9.0)), ("pwm", Scalar::Number(pwm))])
}

fn servo_cmds(r: &Rig) -> Vec<f32> {
    r.got
        .lock()
        .unwrap()
        .iter()
        .filter_map(|m| match m {
            MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_SERVO => Some(c.param2),
            _ => None,
        })
        .collect()
}

fn has(events: &Events, f: impl Fn(&LogicEvent) -> bool) -> bool {
    events.lock().unwrap().iter().any(f)
}
fn texts(events: &Events) -> Vec<String> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            LogicEvent::Message { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn low_battery_sends_once_and_shows_on_the_hud() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    let hud = act(
        ActionKind::HudText,
        &[("text", Scalar::Text("LOW".into())), ("color", Scalar::Text("red".into()))],
    );
    let f = rule(false, vec![low()], vec![servo(1900.0), hud]);
    l.set_rules(vec![f.clone()]).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(servo_cmds(&r).is_empty(), "battery 80 %: nothing");

    r.knobs.battery.store(15, Ordering::Relaxed);
    assert!(
        wait_for(Duration::from_secs(2), || servo_cmds(&r) == [1900.0]),
        "DO_SET_SERVO 9 1900 never arrived"
    );
    assert!(wait_for(Duration::from_secs(1), || texts(&ev)
        .iter()
        .any(|t| t == "Logic \"R\": sent: set servo 9 to 1900 µs")));
    assert!(has(
        &ev,
        |e| matches!(e, LogicEvent::State(s) if s.active.get(&f.id) == Some(&true) && s.hud.len() == 1 && s.hud[0].text == "LOW")
    ));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(servo_cmds(&r).len(), 1, "never repeated while active");
    assert!(l.snapshot().state.active[&f.id]);
}

#[test]
fn a_question_of_a_window_that_failed_is_never_sent() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    l.set_rules(vec![rule(true, vec![low()], vec![servo(1900.0)])]).unwrap();
    r.knobs.battery.store(15, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(2), || l.snapshot().state.asks.len() == 1));
    let id = l.snapshot().state.asks[0].id;
    l.drop_asks();
    assert!(l.snapshot().state.asks.is_empty());
    l.answer(id, true);
    std::thread::sleep(Duration::from_millis(300));
    assert!(servo_cmds(&r).is_empty());
    assert!(texts(&ev).iter().any(|t| t.contains("not sent (the MCS window failed)")));
}

#[test]
fn asks_first_and_sends_only_on_send() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    l.set_rules(vec![
        rule(true, vec![low()], vec![servo(1900.0)]),
        rule(false, vec![low()], vec![act(ActionKind::Arm, &[])]),
    ])
    .unwrap();
    r.knobs.battery.store(15, Ordering::Relaxed);
    assert!(
        wait_for(Duration::from_secs(2), || l.snapshot().state.asks.len() == 2),
        "two questions (arm always asks)"
    );
    std::thread::sleep(Duration::from_millis(200));
    assert!(servo_cmds(&r).is_empty());
    let asks = l.snapshot().state.asks;
    assert!(asks[0].seconds_left > 15 && asks[0].seconds_left <= 20);
    l.answer(asks[0].id, true);
    l.answer(asks[1].id, false);
    assert!(wait_for(Duration::from_secs(2), || servo_cmds(&r) == [1900.0]));
    assert!(l.snapshot().state.asks.is_empty());
    assert!(has(&ev, |e| matches!(e, LogicEvent::AskClosed { .. })));
    assert!(texts(&ev).iter().any(|t| t.contains("not sent: ARM the vehicle")));
    let arms = r
        .got
        .lock()
        .unwrap()
        .iter()
        .filter(|m| matches!(m, MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM))
        .count();
    assert_eq!(arms, 0);
}

#[test]
fn buttons_switches_and_ui_actions() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    l.set_controls(vec![
        LogicControl::new("b", "Drop", ControlType::Button),
        LogicControl::new("s", "Hold", ControlType::Switch),
    ])
    .unwrap();
    let pressed = cond("ctrl:b", Op::Is, vec![Scalar::Bool(true)]);
    let on = cond("ctrl:s", Op::Is, vec![Scalar::Bool(true)]);
    l.set_rules(vec![
        rule(false, vec![pressed], vec![servo(1900.0)]),
        rule(
            false,
            vec![on],
            vec![
                act(ActionKind::Say, &[("text", Scalar::Text("holding".into()))]),
                act(ActionKind::Screen, &[("screen", Scalar::Text("plan".into()))]),
            ],
        ),
    ])
    .unwrap();
    l.press("b");
    assert!(wait_for(Duration::from_secs(2), || servo_cmds(&r) == [1900.0]), "button press");
    std::thread::sleep(Duration::from_millis(500));
    l.press("b");
    assert!(wait_for(Duration::from_secs(2), || servo_cmds(&r).len() == 2), "pressed again: sent again");

    l.set_switch("s", SwitchState::On);
    assert!(wait_for(Duration::from_secs(1), || has(
        &ev,
        |e| matches!(e, LogicEvent::Say { text } if text == "holding")
    )));
    assert!(has(&ev, |e| matches!(e, LogicEvent::Screen { screen } if screen == "plan")));
    assert_eq!(l.snapshot().state.switches.get("s"), Some(&true));
}

fn commands(r: &Rig, cmd: MavCmd) -> Vec<[f32; 2]> {
    r.got
        .lock()
        .unwrap()
        .iter()
        .filter_map(|m| match m {
            MavMessage::COMMAND_LONG(c) if c.command == cmd => Some([c.param1, c.param2]),
            _ => None,
        })
        .collect()
}

#[test]
fn a_buttons_own_actions_report_the_vehicles_answer() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    let cmd = |n: f64, p1: f64| act(ActionKind::Command, &[("command", Scalar::Number(n)), ("p1", Scalar::Number(p1))]);
    let relay = |state: &str| act(ActionKind::SetRelay, &[("relay", Scalar::Number(0.0)), ("state", Scalar::Text(state.into()))]);
    let mut reboot = LogicControl::new("rb", "Reboot", ControlType::Button);
    reboot.actions = vec![cmd(246.0, 1.0)];
    let mut odd = LogicControl::new("odd", "Odd", ControlType::Button);
    odd.actions = vec![cmd(31010.0, 0.0), cmd(1.0, 0.0)];
    let mut lights = LogicControl::new("l", "Lights", ControlType::Switch);
    lights.actions = vec![relay("on")];
    lights.off_actions = vec![relay("off")];
    // Two switches the vehicle refuses (MAV_CMD_USER_1): one goes back off, one stays on.
    let mut back = LogicControl::new("back", "Goes back", ControlType::Switch);
    back.actions = vec![cmd(31010.0, 0.0)];
    back.revert_on_refusal = true;
    let mut stays = LogicControl::new("stays", "Stays", ControlType::Switch);
    stays.actions = vec![cmd(31010.0, 0.0)];
    l.set_controls(vec![reboot, odd, lights, back, stays]).unwrap();

    // Disarmed: the vehicle accepts the reboot.
    let out = l.press("rb");
    assert_eq!(out.len(), 1);
    assert!(out[0].ok && out[0].detail == "accepted", "{out:?}");
    assert_eq!(commands(&r, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN), [[1.0, 0.0]]);
    assert!(
        texts(&ev).iter().any(|t| t.starts_with("Button \"Reboot\": ") && t.ends_with(": accepted")),
        "{:?}",
        texts(&ev)
    );

    // Armed: MCS sends it (as Mission Planner does) and ArduPilot refuses; the answer says why.
    r.knobs.armed.store(true, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(2), || r
        .hub
        .snapshot()
        .vehicles
        .iter()
        .any(|v| v.sysid == SYSID && v.armed)));
    let out = l.press("rb");
    assert!(!out[0].ok && out[0].detail == "failed (the autopilot refuses to reboot while armed)", "{out:?}");
    assert_eq!(commands(&r, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN).len(), 2);

    // An unsupported command, then a number that isn't a MAVLink command: each gets its answer.
    let out = l.press("odd");
    assert_eq!(
        out.iter().map(|o| (o.ok, o.detail.as_str())).collect::<Vec<_>>(),
        [(false, "not supported by the vehicle"), (false, "1 is not a MAVLink command MCS knows")]
    );

    // A switch: its "on" actions, then its "off" ones; turning it on again while on does nothing.
    let out = l.set_switch("l", SwitchState::On);
    assert!(out.len() == 1 && out[0].ok, "{out:?}");
    assert!(l.set_switch("l", SwitchState::On).is_empty());
    let out = l.set_switch("l", SwitchState::Toggle);
    assert!(out.len() == 1 && out[0].ok, "{out:?}");
    assert_eq!(commands(&r, MavCmd::MAV_CMD_DO_SET_RELAY), [[0.0, 1.0], [0.0, 0.0]]);
    assert_eq!(l.snapshot().state.switches.get("l"), Some(&false));

    let out = l.set_switch("back", SwitchState::On);
    assert!(out.len() == 1 && !out[0].ok, "{out:?}");
    assert_eq!(l.snapshot().state.switches.get("back"), Some(&false), "refused: back off");
    assert!(texts(&ev).iter().any(|t| t == "Switch \"Goes back\": back off (the vehicle refused)"));
    let out = l.set_switch("stays", SwitchState::On);
    assert!(out.len() == 1 && !out[0].ok, "{out:?}");
    assert_eq!(l.snapshot().state.switches.get("stays"), Some(&true), "not asked to go back: stays on");
}

#[test]
fn a_vehicle_message_triggers_a_parameter_change() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    l.set_rules(vec![rule(
        false,
        vec![cond("message", Op::Contains, vec![Scalar::Text("airspeed 1 unhealthy".into())])],
        vec![act(
            ActionKind::SetParam,
            &[("name", Scalar::Text("arspd_autocal".into())), ("value", Scalar::Number(1.0))],
        )],
    )])
    .unwrap();
    r.say.lock().unwrap().push(MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
        severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
        text: "Airspeed 1 unhealthy".into(),
        ..Default::default()
    }));
    assert!(
        wait_for(Duration::from_secs(5), || has(
            &ev,
            |e| matches!(e, LogicEvent::ParamWritten { name, value, .. } if name == "ARSPD_AUTOCAL" && *value == 1.0)
        )),
        "{:?}",
        texts(&ev)
    );
    assert!(wait_for(Duration::from_secs(1), || texts(&ev)
        .iter()
        .any(|t| t.ends_with("sent: set parameter arspd_autocal to 1"))));
}

fn item(command: u16) -> MissionItem {
    MissionItem {
        command,
        frame: 3,
        param1: 0.0,
        param2: 0.0,
        param3: 0.0,
        param4: 0.0,
        x: 41.0,
        y: -87.0,
        z: 100.0,
        autocontinue: true,
    }
}

#[test]
fn write_mission_asks_the_ui_for_the_plan_then_mission_command_follows_it() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    let write = rule(false, vec![low()], vec![act(ActionKind::WriteMission, &[])]);
    let takeoff = rule(false, vec![cond("missionCommand", Op::Is, vec![Scalar::Number(22.0)])], vec![]);
    l.set_rules(vec![write, takeoff.clone()]).unwrap();
    let l = Arc::new(l);
    // The UI: answer plan requests with a two-item mission (takeoff, waypoint).
    {
        let (l, ev) = (l.clone(), ev.clone());
        std::thread::spawn(move || {
            for _ in 0..200 {
                let req = ev.lock().unwrap().iter().find_map(|e| match e {
                    LogicEvent::NeedPlan { request } => Some(*request),
                    _ => None,
                });
                if let Some(request) = req {
                    l.plan_reply(
                        request,
                        Some(Mission {
                            home: Some(item(16)),
                            items: vec![item(22), item(16)],
                        }),
                    );
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
    r.knobs.battery.store(15, Ordering::Relaxed);
    assert!(
        wait_for(Duration::from_secs(5), || has(
            &ev,
            |e| matches!(e, LogicEvent::MissionWritten { mission, .. } if mission.items.len() == 2)
        )),
        "{:?}",
        texts(&ev)
    );
    let count = r.got.lock().unwrap().iter().find_map(|m| match m {
        MavMessage::MISSION_COUNT(c) => Some(c.count),
        _ => None,
    });
    assert_eq!(count, Some(3), "home + 2 items");

    // Item 1 (vehicle numbering; home = 0) is the takeoff.
    r.knobs.current_wp.store(1, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(2), || l.snapshot().state.active.get(&takeoff.id) == Some(&true)));
    r.knobs.current_wp.store(2, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(2), || l.snapshot().state.active.get(&takeoff.id) == Some(&false)));
}

#[test]
fn write_mission_refuses_an_empty_plan_and_a_silent_ui() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    l.set_rules(vec![rule(false, vec![low()], vec![act(ActionKind::WriteMission, &[])])]).unwrap();
    let l = Arc::new(l);
    {
        let (l, ev) = (l.clone(), ev.clone());
        std::thread::spawn(move || {
            for _ in 0..200 {
                let req = ev.lock().unwrap().iter().find_map(|e| match e {
                    LogicEvent::NeedPlan { request } => Some(*request),
                    _ => None,
                });
                if let Some(request) = req {
                    l.plan_reply(request, Some(Mission { home: None, items: vec![] }));
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
    r.knobs.battery.store(15, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(3), || texts(&ev)
        .iter()
        .any(|t| t.ends_with("failed: the planned mission is empty"))));
    assert!(
        !r.got.lock().unwrap().iter().any(|m| matches!(m, MavMessage::MISSION_COUNT(_))),
        "nothing written"
    );
}

#[test]
fn functions_are_saved_and_come_back() {
    let r = rig();
    let dir = std::env::temp_dir().join(format!("mcs-logic-loopback-{}", std::process::id()));
    let path = dir.join("logic.json");
    let f = rule(false, vec![low()], vec![servo(1900.0)]);
    {
        let (l, _) = logic(&r, Some(path.clone()));
        assert!(!l.snapshot().stored, "nothing saved yet: the UI may migrate");
        l.set_rules(vec![f.clone()]).unwrap();
        assert!(l.snapshot().stored);
    }
    let (l, _) = logic(&r, Some(path));
    let s = l.snapshot();
    assert!(s.stored);
    assert_eq!(s.rules, vec![f]);
    drop(l);
    let _ = std::fs::remove_dir_all(dir);
}

/// A second vehicle on the same link: heartbeat + battery at 20 Hz; records what it receives.
/// Returns what it got (both vehicles' sockets may get commands: UDP replies go to the last
/// sender, so tests check the command's target system).
fn second_vehicle(r: &Rig, sysid: u8, mavtype: apm::MavType, battery: i8) -> Arc<Mutex<Vec<MavMessage>>> {
    let v = Arc::new(fake_vehicle(r.port));
    let got: Arc<Mutex<Vec<MavMessage>>> = Arc::default();
    let h = MavHeader {
        system_id: sysid as u32,
        component_id: 1,
        sequence: 0,
    };
    {
        let (v, knobs) = (v.clone(), r.knobs.clone());
        std::thread::spawn(move || {
            while !knobs.stop.load(Ordering::Relaxed) {
                let _ = v.send(
                    &h,
                    &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                        custom_mode: 0,
                        mavtype,
                        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                        system_status: apm::MavState::MAV_STATE_STANDBY,
                        mavlink_version: 3,
                    }),
                );
                let _ = v.send(
                    &h,
                    &MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                        battery_remaining: battery,
                        ..Default::default()
                    }),
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    {
        let (v, knobs, got) = (v.clone(), r.knobs.clone(), got.clone());
        std::thread::spawn(move || {
            while !knobs.stop.load(Ordering::Relaxed) {
                if let Some(m) = recv(&v) {
                    got.lock().unwrap().push(m);
                }
            }
        });
    }
    assert!(
        wait_for(Duration::from_secs(3), || r.hub.snapshot().vehicles.iter().any(|v| v.sysid == sysid)),
        "no vehicle {sysid}"
    );
    got
}

/// (target system, pwm) of every DO_SET_SERVO either vehicle received.
fn servo_targets(lists: &[&Arc<Mutex<Vec<MavMessage>>>]) -> Vec<(u8, f32)> {
    let mut out: Vec<(u8, f32)> = lists
        .iter()
        .flat_map(|l| l.lock().unwrap().clone())
        .filter_map(|m| match m {
            MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_SERVO => Some((c.target_system, c.param2)),
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

#[test]
fn each_function_watches_and_commands_its_own_vehicle() {
    let r = rig(); // vehicle 1: a plane at 80 %
    let copter = second_vehicle(&r, 2, apm::MavType::MAV_TYPE_QUADROTOR, 15);
    let (l, _ev) = logic(&r, None);
    l.select_vehicle(Some(1));
    let named = LogicRule {
        vehicle: VehicleTarget::Sysid { sysid: 2 },
        ..rule(false, vec![low()], vec![servo(1900.0)])
    };
    let plane = LogicRule {
        vehicle_kind: VehicleKind::FixedWing,
        ..rule(false, vec![low()], vec![servo(1500.0)])
    };
    let multirotor = LogicRule {
        vehicle_kind: VehicleKind::Multirotor,
        ..rule(false, vec![low()], vec![servo(1700.0)])
    };
    let selected = rule(false, vec![low()], vec![servo(1100.0)]);
    l.set_rules(vec![named.clone(), plane.clone(), multirotor.clone(), selected.clone()]).unwrap();

    assert!(
        wait_for(Duration::from_secs(2), || servo_targets(&[&r.got, &copter]) == [(2, 1700.0), (2, 1900.0)]),
        "got {:?}",
        servo_targets(&[&r.got, &copter])
    );
    let w = l.snapshot().state.watching;
    assert_eq!((w[&named.id], w[&plane.id], w[&multirotor.id], w[&selected.id]), (2, 1, 2, 1));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(servo_targets(&[&r.got, &copter]).len(), 2, "the plane isn't low; nothing else sent");

    // Selecting the copter: the "selected vehicle" function takes its state, sends nothing.
    l.select_vehicle(Some(2));
    assert!(wait_for(Duration::from_secs(1), || l.snapshot().state.active.get(&selected.id) == Some(&true)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(servo_targets(&[&r.got, &copter]).len(), 2, "a selection change runs no actions");
}

/// A plugin's request, and a place for its outcome.
fn request(l: &Logic, action: Action, ask: bool, mission: Option<Mission>) -> Arc<Mutex<Option<(ActionOutcome, Option<Mission>)>>> {
    request_armed(l, action, ask, false, mission)
}

fn request_armed(l: &Logic, action: Action, ask: bool, ask_when_armed: bool, mission: Option<Mission>) -> Arc<Mutex<Option<(ActionOutcome, Option<Mission>)>>> {
    let out: Arc<Mutex<Option<(ActionOutcome, Option<Mission>)>>> = Arc::default();
    let o = out.clone();
    l.request(
        Request {
            from: "Tracker".into(),
            action,
            sysid: None,
            ask,
            ask_when_armed,
            mission,
        },
        move |r, m| *o.lock().unwrap() = Some((r, m)),
    );
    out
}

fn outcome(out: &Arc<Mutex<Option<(ActionOutcome, Option<Mission>)>>>) -> Option<ActionOutcome> {
    out.lock().unwrap().as_ref().map(|(o, _)| o.clone())
}

#[test]
fn a_plugin_request_reports_the_vehicles_answer_and_asks_when_told() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    assert!(wait_for(Duration::from_secs(2), || r.hub.vehicle_snapshot(SYSID).is_some_and(|v| v.connected)));

    // Without asking: straight to the vehicle, its COMMAND_ACK reported.
    let out = request(&l, servo(1500.0), false, None);
    assert!(wait_for(Duration::from_secs(3), || outcome(&out).is_some()));
    assert_eq!(
        outcome(&out).unwrap(),
        ActionOutcome {
            what: "set servo 9 to 1500 µs".into(),
            ok: true,
            detail: "accepted".into()
        }
    );
    assert_eq!(servo_cmds(&r), [1500.0]);
    assert!(texts(&ev).iter().any(|t| t == "Plugin \"Tracker\": set servo 9 to 1500 µs: accepted"));

    // Refused by the vehicle: said so.
    let out = request(&l, act(ActionKind::Command, &[("command", Scalar::Number(31010.0))]), false, None);
    assert!(wait_for(Duration::from_secs(3), || outcome(&out).is_some()));
    assert!(!outcome(&out).unwrap().ok);

    // Asking: a question from the plugin; nothing sent until Send.
    let out = request(&l, servo(1700.0), true, None);
    assert!(wait_for(Duration::from_secs(2), || l.snapshot().state.asks.len() == 1));
    let ask = l.snapshot().state.asks[0].clone();
    assert_eq!((ask.from, ask.rule.as_str()), (AskFrom::Plugin, "Tracker"));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(servo_cmds(&r), [1500.0]);
    l.answer(ask.id, true);
    assert!(wait_for(Duration::from_secs(3), || outcome(&out).is_some_and(|o| o.ok)));
    assert_eq!(servo_cmds(&r), [1500.0, 1700.0]);

    // Arm always asks, even when the plugin may send without asking; Don't send = refused.
    let out = request(&l, act(ActionKind::Arm, &[]), false, None);
    assert!(wait_for(Duration::from_secs(2), || l.snapshot().state.asks.len() == 1));
    l.answer(l.snapshot().state.asks[0].id, false);
    assert!(wait_for(Duration::from_secs(2), || outcome(&out).is_some()));
    assert_eq!(outcome(&out).unwrap().detail, "not sent (the user said no)");
    assert!(
        !r.got
            .lock()
            .unwrap()
            .iter()
            .any(|m| matches!(m, MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM))
    );

    // Not a vehicle action, or a vehicle that isn't there: refused at once.
    let out = request(&l, act(ActionKind::Say, &[("text", Scalar::Text("hi".into()))]), false, None);
    assert_eq!(outcome(&out).unwrap().detail, "not a vehicle command");
    let out: Arc<Mutex<Option<(ActionOutcome, Option<Mission>)>>> = Arc::default();
    let o = out.clone();
    l.request(
        Request {
            from: "Tracker".into(),
            action: servo(1100.0),
            sysid: Some(42),
            ask: false,
            ask_when_armed: false,
            mission: None,
        },
        move |r, m| *o.lock().unwrap() = Some((r, m)),
    );
    assert_eq!(outcome(&out).unwrap().detail, "no vehicle 42");
}

#[test]
fn a_plugin_sent_without_asking_on_the_ground_asks_again_while_armed_unless_allowed() {
    let r = rig();
    let (l, _ev) = logic(&r, None);
    assert!(wait_for(Duration::from_secs(2), || r.hub.vehicle_snapshot(SYSID).is_some_and(|v| v.connected)));

    // Disarmed: "ask while armed" doesn't ask.
    let out = request_armed(&l, servo(1500.0), false, true, None);
    assert!(wait_for(Duration::from_secs(3), || outcome(&out).is_some_and(|o| o.ok)));
    assert!(l.snapshot().state.asks.is_empty());

    r.knobs.armed.store(true, Ordering::Relaxed);
    assert!(wait_for(Duration::from_secs(2), || r.hub.vehicle_snapshot(SYSID).is_some_and(|v| v.armed)));
    // Armed: it asks; nothing sent until Send.
    let out = request_armed(&l, servo(1600.0), false, true, None);
    assert!(wait_for(Duration::from_secs(2), || l.snapshot().state.asks.len() == 1));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(servo_cmds(&r), [1500.0]);
    l.answer(l.snapshot().state.asks[0].id, true);
    assert!(wait_for(Duration::from_secs(3), || outcome(&out).is_some_and(|o| o.ok)));
    // Allowed while armed too: straight to the vehicle.
    let out = request_armed(&l, servo(1700.0), false, false, None);
    assert!(wait_for(Duration::from_secs(3), || outcome(&out).is_some_and(|o| o.ok)));
    assert!(l.snapshot().state.asks.is_empty());
    assert_eq!(servo_cmds(&r), [1500.0, 1600.0, 1700.0]);
}

#[test]
fn a_plugin_writes_its_own_mission_never_an_empty_one_and_leaves_plan_alone() {
    let r = rig();
    let (l, ev) = logic(&r, None);
    assert!(wait_for(Duration::from_secs(2), || r.hub.vehicle_snapshot(SYSID).is_some_and(|v| v.connected)));

    let empty = request(&l, act(ActionKind::WriteMission, &[]), false, Some(Mission { home: None, items: vec![] }));
    assert!(wait_for(Duration::from_secs(2), || outcome(&empty).is_some()));
    assert_eq!(outcome(&empty).unwrap().detail, "the mission is empty");

    let m = Mission {
        home: Some(item(16)),
        items: vec![item(22), item(16), item(21)],
    };
    let out = request(&l, act(ActionKind::WriteMission, &[]), false, Some(m));
    assert!(wait_for(Duration::from_secs(5), || outcome(&out).is_some()), "{:?}", texts(&ev));
    let o = outcome(&out).unwrap();
    assert!(o.ok, "{o:?}");
    assert_eq!(o.what, "write a mission of 3 items to the vehicle");
    assert!(!has(&ev, |e| matches!(e, LogicEvent::NeedPlan { .. })), "the PLAN screen isn't asked");
    assert!(has(
        &ev,
        |e| matches!(e, LogicEvent::MissionWritten { plan: false, mission, .. } if mission.items.len() == 3)
    ));
    let count = r.got.lock().unwrap().iter().find_map(|m| match m {
        MavMessage::MISSION_COUNT(c) => Some(c.count),
        _ => None,
    });
    assert_eq!(count, Some(4), "home + 3 items");
}

/// While a telemetry log plays, the functions are paused (by default): recorded telemetry that
/// meets a function's conditions does nothing. Unpaused, they run on it.
#[test]
fn functions_pause_while_a_telemetry_log_plays() {
    use mcs_vehicle::tlog::{encode, now_us};
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };
    let t0 = now_us();
    let mut bytes = Vec::new();
    for i in 0..60u64 {
        let t = t0 + i * 100_000; // 6 s of log, 10 Hz
        bytes.extend(encode(
            t,
            &h,
            &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                custom_mode: 10,
                mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                system_status: apm::MavState::MAV_STATE_STANDBY,
                mavlink_version: 3,
            }),
        ));
        bytes.extend(encode(
            t,
            &h,
            &MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                battery_remaining: 15,
                ..Default::default()
            }),
        ));
    }
    let path = std::env::temp_dir().join(format!("mcs-logic-playback-{}.tlog", std::process::id()));
    std::fs::write(&path, bytes).unwrap();

    let hub = Arc::new(Hub::new(|_| {}));
    let events: Events = Arc::default();
    let e = events.clone();
    let l = Logic::start(
        hub.clone(),
        LogicOptions {
            store: None,
            mission_busy: Arc::default(),
        },
        move |ev| e.lock().unwrap().push(ev),
    );
    let hud = act(
        ActionKind::HudText,
        &[("text", Scalar::Text("LOW".into())), ("color", Scalar::Text("red".into()))],
    );
    let f = rule(false, vec![low()], vec![hud]);
    l.set_rules(vec![f.clone()]).unwrap();
    hub.connect(mcs_vehicle::link::LinkConfig::Tlog {
        path: path.display().to_string(),
    })
    .unwrap();

    assert!(wait_for(Duration::from_secs(2), || texts(&events)
        .iter()
        .any(|t| t == "Logic functions paused while a telemetry log plays")));
    assert!(wait_for(Duration::from_secs(2), || hub
        .vehicle_snapshot(SYSID)
        .is_some_and(|v| v.battery_remaining == 15)));
    std::thread::sleep(Duration::from_millis(300));
    assert_ne!(
        l.snapshot().state.active.get(&f.id),
        Some(&true),
        "paused: the low battery in the log does nothing"
    );

    l.set_hold_in_playback(false);
    assert!(
        wait_for(Duration::from_secs(2), || l.snapshot().state.active.get(&f.id) == Some(&true)),
        "unpaused: runs on the log"
    );
    assert!(texts(&events).iter().any(|t| t == "Logic functions running again"));
    hub.disconnect();
    let _ = std::fs::remove_file(&path);
}
