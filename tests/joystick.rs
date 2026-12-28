//! Joystick control against a fake vehicle on this PC (127.0.0.1) and fake game controllers: the
//! sticks reach it, and whatever ends it hands the channels back.

#[path = "../crates/mcs-vehicle/tests/common/mod.rs"]
mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{fake_vehicle, listen, wait_for};
use eframe::egui::{self, Context};
use mcs::actions::Commands;
use mcs::messages::Inbox;
use mcs::services::Env;
use mcs::services::joystick::{Joystick, Parts, Setups};
use mcs::transfer::Transfer;
use mcs_joystick::mapping::{ButtonAction, ButtonBinding, JoystickConfig, JoystickPreset};
use mcs_joystick::pad::{FakePads, PadState, gamepad_info};
use mcs_logic::runner::{Logic, LogicOptions};
use mcs_ui::draw::testing::Hand;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};

const SYSID: u8 = 1;
const PAD: &str = "xinput:0";
const SOON: Duration = Duration::from_secs(3);

struct Vehicle {
    heard: Receiver<MavMessage>,
    gone: Arc<AtomicBool>,
    /// The parameters it has; others get no answer.
    params: Arc<Mutex<Vec<(String, f32)>>>,
}

impl Drop for Vehicle {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Relaxed);
    }
}

fn vehicle(port: u16, mavtype: apm::MavType) -> Vehicle {
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: SYSID.into(),
        component_id: 1,
        sequence: 0,
    };
    let mut params: Vec<(String, f32)> = [("SYSID_MYGCS", 255.0), ("RC_OVERRIDE_TIME", 3.0), ("RC_OPTIONS", 32.0), ("FLTMODE_CH", 8.0)]
        .map(|(n, v)| (n.into(), v))
        .into();
    for n in 1..=4 {
        params.extend([("MIN", 1000.0), ("TRIM", 1500.0), ("MAX", 2000.0)].map(|(e, v)| (format!("RC{n}_{e}"), v)));
    }
    let params = Arc::new(Mutex::new(params));
    let gone = Arc::new(AtomicBool::new(false));
    let (beat, stop) = (conn.clone(), gone.clone());
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let _ = beat.send(
                &h,
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 0,
                    mavtype,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                }),
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let (tx, heard) = channel();
    let (has, stop) = (params.clone(), gone.clone());
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((_, msg)) = conn.recv() else { continue };
            if let MavMessage::PARAM_REQUEST_READ(r) = &msg {
                let name = r.param_id.to_str().unwrap_or_default().trim_end_matches('\0').to_string();
                let value = has.lock().unwrap().iter().find(|p| p.0 == name).map(|p| p.1);
                if let Some(v) = value {
                    let _ = conn.send(&h, &param_value(&name, v));
                }
            }
            if tx.send(msg).is_err() {
                return;
            }
        }
    });
    Vehicle { heard, gone, params }
}

fn param_value(name: &str, v: f32) -> MavMessage {
    MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
        param_value: v,
        param_count: 1,
        param_index: 0,
        param_id: name.into(),
        param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
    })
}

struct Rig {
    commands: Commands,
    _logic: Arc<Logic>,
    pads: FakePads,
    js: Joystick,
    vehicle: Vehicle,
    ctx: Context,
}

fn rig() -> Rig {
    rig_of(apm::MavType::MAV_TYPE_FIXED_WING)
}

fn rig_of(mavtype: apm::MavType) -> Rig {
    let hub = Arc::new(Hub::new(|_| {}));
    let commands = Commands {
        hub: hub.clone(),
        inbox: Inbox::default(),
        transfer: Transfer::default(),
    };
    let options = LogicOptions {
        store: None,
        mission_busy: commands.transfer.flag(),
    };
    let logic = Arc::new(Logic::start(hub.clone(), options, |_| {}));
    let (pads, ctx) = (FakePads::gamepad(), Context::default());
    let mut setup = JoystickConfig::preset(JoystickPreset::Plane, &[gamepad_info(0)]);
    setup.buttons.push(ButtonBinding {
        device: PAD.into(),
        button: 0,
        action: ButtonAction::Bank { item: "mode:Loiter".into() },
    });
    let mut setups = Setups::default();
    setups.set(JoystickPreset::Plane, &setup);
    let parts = Parts {
        pads: Box::new(pads.clone()),
        setups,
        save: |_| {},
        speak: |_, _| {},
    };
    let js = Joystick::start_with(&commands, &logic, parts, &ctx);
    let vehicle = vehicle(listen(&hub), mavtype);
    assert!(wait_for(SOON, || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");
    let mut r = Rig {
        commands,
        _logic: logic,
        pads,
        js,
        vehicle,
        ctx,
    };
    r.poll();
    r
}

fn sticks(throttle: f32, held: &[u16]) -> PadState {
    PadState::gamepad([0.0, throttle, 0.0, 0.0], [0.0; 2], held)
}

impl Rig {
    /// One frame of the window: only here does it see anything drawn.
    fn poll(&mut self) {
        let snapshot = self.commands.hub.snapshot();
        let env = Env {
            commands: &self.commands,
            snapshot: Some(&snapshot),
            v: snapshot.vehicles.first(),
        };
        self.js.poll(env, &self.ctx);
    }

    fn on(&mut self) {
        self.js.handle().turn_on(SYSID);
        // Reading what isn't there takes its time.
        assert!(wait_for(Duration::from_secs(15), || self.js.handle().is_on()), "not turned on");
    }

    fn channels(&self, want: impl Fn([u16; 4]) -> bool) -> bool {
        self.heard(|m| match m {
            MavMessage::RC_CHANNELS_OVERRIDE(o) => want([o.chan1_raw, o.chan2_raw, o.chan3_raw, o.chan4_raw]),
            _ => false,
        })
    }

    fn heard(&self, want: impl Fn(&MavMessage) -> bool) -> bool {
        let end = Instant::now() + SOON;
        while let Ok(m) = self.vehicle.heard.recv_timeout(end.saturating_duration_since(Instant::now())) {
            assert!(!matches!(m, MavMessage::PARAM_REQUEST_LIST(_)), "the full list was asked for");
            if want(&m) {
                return true;
            }
        }
        false
    }

    /// Draw the panel, clicking somewhere first: where its On button is, and the texts on it.
    fn draw(&mut self, click: Option<egui::Pos2>) -> (Option<egui::Pos2>, Vec<String>) {
        self.poll();
        let snapshot = self.commands.hub.snapshot();
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                let env = Env {
                    commands: &self.commands,
                    snapshot: Some(&snapshot),
                    v: snapshot.vehicles.first(),
                };
                self.js.ui(ui, env);
            });
            out.textures_delta.clear();
            out.shapes
        };
        if let Some(pos) = click {
            frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        }
        let (mut at, mut texts) = (None, Vec::new());
        for s in frame(vec![]) {
            if let egui::Shape::Text(t) = s.shape {
                let text = t.galley.text().to_string();
                if text == "Turn joystick on" {
                    at = Some(t.visual_bounding_rect().center());
                }
                texts.push(text);
            }
        }
        (at, texts)
    }

    /// Flying with the throttle up.
    fn driving() -> Self {
        let mut r = rig();
        r.on();
        r.pads.set(PAD, sticks(1.0, &[]));
        assert!(r.channels(|c| c == [1500, 1500, 2000, 1500]), "no throttle at the vehicle");
        r
    }

    /// Released, and nothing but releases after.
    fn assert_released(&self) {
        assert!(self.channels(|c| c == [0; 4]), "not released");
        std::thread::sleep(Duration::from_millis(300));
        while let Ok(m) = self.vehicle.heard.try_recv() {
            if let MavMessage::RC_CHANNELS_OVERRIDE(o) = m {
                assert_eq!((o.chan1_raw, o.chan3_raw), (0, 0), "sticks after the release");
            }
        }
        assert!(!self.js.handle().is_on());
    }
}

#[test]
fn sticks_reach_the_vehicle_and_turning_off_releases_them() {
    let mut r = Rig::driving();
    assert_eq!(r.js.handle().driving(), Some(SYSID));
    // A device button sets its mode, with nothing drawn.
    r.pads.set(PAD, sticks(1.0, &[0]));
    let mode = |m: &MavMessage| matches!(m, MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_MODE && c.param2 == 12.0);
    assert!(r.heard(mode), "Loiter not set");
    r.js.handle().turn_off();
    r.assert_released();
    assert_eq!(r.js.handle().last_stop(), None, "the user did it");
    // Off: neither the sticks nor the buttons do anything.
    r.pads.set(PAD, sticks(0.0, &[]));
    r.on();
    r.pads.set(PAD, sticks(0.0, &[6]));
    r.assert_released();
    assert_eq!(r.js.handle().last_stop(), Some("turned off by a joystick button"));
}

#[test]
fn closing_the_link_releases_first() {
    let r = Rig::driving();
    r.commands.hub.disconnect();
    r.assert_released();
}

#[test]
fn closing_the_window_releases_first() {
    let mut r = Rig::driving();
    let start = Instant::now();
    r.js.stop();
    assert!(start.elapsed() < Duration::from_secs(1));
    r.assert_released();
    r.pads.set(PAD, sticks(0.0, &[]));
    r.js.handle().turn_on(SYSID);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!r.js.handle().is_on(), "not again while it closes");
}

#[test]
fn a_device_unplugged_releases() {
    let r = Rig::driving();
    r.pads.unplug(PAD);
    r.assert_released();
    assert_eq!(r.js.handle().last_stop(), Some("the game controller was unplugged"));
}

#[test]
fn another_range_or_vehicle_releases() {
    let mut r = Rig::driving();
    // The range is set elsewhere: the vehicle says its new value.
    r.vehicle.params.lock().unwrap().iter_mut().find(|p| p.0 == "RC3_MAX").unwrap().1 = 1900.0;
    let hub = r.commands.hub.clone();
    assert_eq!(mcs_vehicle::params::read_one(&hub, SYSID, "RC3_MAX").unwrap().0, 1900.0);
    r.assert_released();
    assert_eq!(r.js.handle().last_stop(), Some("the setup changed"));

    r.pads.set(PAD, sticks(0.0, &[]));
    r.on();
    let (commands, ctx) = (r.commands.clone(), r.ctx.clone());
    r.js.poll(
        Env {
            commands: &commands,
            snapshot: None,
            v: None,
        },
        &ctx,
    );
    r.assert_released();
}

/// Two subs on one link have the same setup: only the vehicle itself tells them apart.
#[test]
fn another_sub_selected_releases_the_first() {
    let mut r = rig_of(apm::MavType::MAV_TYPE_SUBMARINE);
    r.on();
    let neutral = |m: &MavMessage| matches!(m, MavMessage::MANUAL_CONTROL(c) if (c.target, c.x, c.y, c.z, c.r) == (SYSID, 0, 0, 500, 0));
    let driven = |m: &MavMessage| matches!(m, MavMessage::MANUAL_CONTROL(c) if c.target == SYSID && c.z > 900);
    r.pads.set(PAD, sticks(1.0, &[]));
    assert!(r.heard(driven), "no stick at the vehicle");
    let snapshot = r.commands.hub.snapshot();
    let mut other = snapshot.vehicles.first().unwrap().clone();
    other.sysid = 2;
    let commands = r.commands.clone();
    let env = Env {
        commands: &commands,
        snapshot: Some(&snapshot),
        v: Some(&other),
    };
    r.js.poll(env, &r.ctx.clone());
    assert!(r.heard(neutral), "not released");
    std::thread::sleep(Duration::from_millis(300));
    while let Ok(m) = r.vehicle.heard.try_recv() {
        assert!(!driven(&m), "the first sub is still driven");
    }
    assert!(!r.js.handle().is_on());
    assert_eq!(r.js.handle().last_stop(), Some("another vehicle was selected"));
}

/// The panel as a user works it: two clicks turn it on, one turns it off.
#[test]
fn the_panel_turns_it_on_and_off() {
    let mut r = rig();
    mcs::theme::set_fonts(&r.ctx);
    let mut at = None;
    let on = "Turn joystick on";
    assert!(wait_for(Duration::from_secs(15), || {
        r.draw(None);
        // Drawn enabled once the ranges are read and the sticks are at rest.
        at = r.draw(None).0;
        at.is_some() && r.js.handle().blocked().is_none()
    }));
    let at = at.unwrap();
    r.draw(Some(at));
    let (_, texts) = r.draw(None);
    assert!(texts.iter().any(|t| t == "Drive with the joystick?") && !texts.iter().any(|t| t == on));
    assert!(!r.js.handle().is_on(), "one click only asks");
    r.draw(Some(at));
    assert!(wait_for(Duration::from_secs(15), || r.js.handle().is_on()));
    let (_, texts) = r.draw(None);
    assert!(texts.iter().any(|t| t.starts_with("Driving vehicle 1.")), "{texts:?}");
    r.draw(Some(at));
    r.assert_released();
}

/// A profile added, named and deleted on the panel, with a rate of its own.
#[test]
fn profiles_on_the_panel() {
    let mut r = rig();
    let js = r.js.handle();
    let (commands, snapshot) = (r.commands.clone(), r.commands.hub.snapshot());
    let mut panel = |ui: &mut egui::Ui| {
        let env = Env {
            commands: &commands,
            snapshot: Some(&snapshot),
            v: snapshot.vehicles.first(),
        };
        r.js.ui(ui, env);
    };
    let left = egui::PointerButton::Primary;
    let rate = || js.view(JoystickPreset::Plane).setup.rate_hz;
    let mut hand = Hand::new(1300.0, 800.0);
    hand.frame(vec![], &mut panel);
    hand.frame(vec![], &mut panel);
    assert_eq!(js.profile_shown(JoystickPreset::Plane), None, "only one");
    hand.click("+ New profile", left, &mut panel);
    assert_eq!(js.profile_shown(JoystickPreset::Plane).as_deref(), Some("Profile 2"));
    // The rate: typed over the old one, taken on leaving the field.
    hand.click("25", left, &mut panel);
    hand.write("10", &mut panel);
    hand.click("Send rate", left, &mut panel);
    assert_eq!(rate(), 10);
    hand.click("10", left, &mut panel);
    hand.write("500", &mut panel);
    hand.click("Send rate", left, &mut panel);
    assert_eq!(rate(), 10, "out of range: the old one stays");
    hand.click("Delete", left, &mut panel);
    hand.click("Delete it?", left, &mut panel);
    assert_eq!(js.profile_shown(JoystickPreset::Plane), None);
    assert_eq!(rate(), 25, "the first profile kept its own");
}

#[test]
fn it_does_not_start_against_the_rules() {
    let mut r = rig();
    let refused = |r: &Rig| {
        r.js.handle().turn_on(SYSID);
        !wait_for(Duration::from_secs(6), || r.js.handle().is_on())
    };
    r.pads.set(PAD, sticks(0.5, &[]));
    assert!(refused(&r), "sticks not at rest");
    r.pads.set(PAD, sticks(0.0, &[]));
    r.vehicle.params.lock().unwrap().iter_mut().find(|p| p.0 == "RC_OPTIONS").unwrap().1 = 2.0;
    mcs_vehicle::params::read_one(&r.commands.hub, SYSID, "RC_OPTIONS").unwrap();
    assert!(refused(&r), "the vehicle ignores overrides");
    while let Ok(m) = r.vehicle.heard.try_recv() {
        assert!(!matches!(m, MavMessage::RC_CHANNELS_OVERRIDE(_)), "nothing is sent while off");
    }
    r.poll();
    // Turned off while it reads: it doesn't start after all.
    let mut r = rig();
    r.js.handle().turn_on(SYSID);
    r.js.handle().turn_off();
    std::thread::sleep(Duration::from_secs(2));
    assert!(!r.js.handle().is_on());
    r.poll();
}
