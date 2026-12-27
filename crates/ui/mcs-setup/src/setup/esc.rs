//! VEHICLE > ESC Calibration (src/vehicle/EscCalibration.tsx), ArduPilot: teach PWM ESCs the
//! throttle range. Made of the parameters the vehicle has: Copter's calibration at the next start
//! (ESC_CALIBRATION), a QuadPlane's VTOL motors (Q_ESC_CAL), and by hand for a plane's throttle and
//! Rover. What each value does: esc_cal.rs.
//!
//! MCS never restarts the autopilot into a calibration: Copter's needs the ESCs to power up with
//! it, and with the battery already in, a restart runs every motor at full throttle. The reboot
//! buttons refuse while it is set (params::write::reboot).

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::time::Instant;

use egui::{self, RichText, Stroke, Ui, vec2};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::VehicleState;

use super::esc_cal::{
    COPTER_CAL_AUTO, COPTER_CAL_DISABLED, COPTER_CAL_NONE, End, Live, MANUAL_MODE, NoCal, Progress, PwmKind, QUAD_CAL_FULL, QUAD_CAL_STICK, Step, advance,
    is_throttle, pwm_end, pwm_kind, step, uncalibrated_output,
};
use super::kit::{Look, ask_as, banner as colored, button, live, wide};
use crate::vehicle::kit::{self, Field, Runner};
use crate::vehicle::status::{self, esc_calibration, quad_calibration};
use mcs_pages::setup_screen::{Cx, Level};
use mcs_ui::theme;

/// ArduPlane's mode number: https://ardupilot.org/plane/docs/parameters.html#fltmode1
const QSTABILIZE: u32 = 17;

#[derive(Default)]
pub struct EscCalibration {
    reboot: Runner,
    /// When each calibration was set: the vehicle's messages since show under it.
    copter: Option<Instant>,
    quad: Option<Instant>,
    hand: Hand,
    /// Whose this is: another vehicle starts afresh.
    of: Option<u8>,
}

/// The by-hand calibration.
#[derive(Default)]
struct Hand {
    progress: Progress,
    aborted: bool,
    since: Option<Instant>,
}

/// Why this kind of output isn't calibrated.
fn no_need(kind: PwmKind) -> Option<&'static str> {
    Some(match kind {
        PwmKind::Digital => tr!("These motors use DShot, a digital protocol: its ESCs need no calibration."),
        PwmKind::Brushed => tr!("These motors are set as brushed: there is no ESC range to calibrate."),
        PwmKind::Fixed => tr!("This output type is for ESCs that can't be calibrated: set each output's Min and Max on Servo Output instead."),
        PwmKind::Pwm | PwmKind::Unknown => return None,
    })
}

/// Why a calibration can't be set now.
fn blocked(cx: &Cx<'_>, kind: PwmKind) -> Option<&'static str> {
    kit::blocked(cx)
        .or((!cx.p.editable()).then_some(tr!("Read this vehicle's parameters first (Refresh Params)")))
        .or(no_need(kind))
}

fn numbered(ui: &mut Ui, steps: &[&str]) {
    ui.add_space(4.0);
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(900.0));
        for (n, text) in (1..).zip(steps) {
            ui.horizontal_top(|ui| {
                ui.allocate_ui(vec2(20.0, 18.0), |ui| ui.label(format!("{n}.")));
                ui.add(egui::Label::new(*text).wrap());
            });
        }
    });
    ui.add_space(4.0);
}

/// To another page, once it is there.
fn link(ui: &mut Ui, cx: &mut Cx<'_>, id: &'static str, label: &str) {
    if cx.pages.contains(&id) && button(ui, label, Look::Plain, None, "") {
        cx.open = Some(id);
    }
}

/// The motor outputs' type and range: MOT_… on Copter, Q_M_… on a QuadPlane.
fn motor_fields(ui: &mut Ui, cx: &Cx<'_>, prefix: &str) {
    let all = [
        ("PWM_TYPE", tr!("Output type")),
        ("PWM_MIN", tr!("PWM minimum")),
        ("PWM_MAX", tr!("PWM maximum")),
        ("SPIN_ARM", tr!("Spin when armed")),
        ("SPIN_MIN", tr!("Spin minimum")),
        ("SPIN_MAX", tr!("Spin maximum")),
    ];
    let columns = ((ui.available_width() / 340.0) as usize).clamp(1, 3);
    egui::Grid::new(("esc fields", prefix)).spacing(vec2(24.0, 4.0)).show(ui, |ui| {
        for (i, (name, label)) in all.into_iter().enumerate() {
            let name = format!("{prefix}_{name}");
            let f = Field::new(&name).label(label).label_width(128.0);
            if i > 2 { f.number() } else { f }.ui(ui, cx.params, cx.p);
            if (i + 1) % columns == 0 {
                ui.end_row();
            }
        }
    });
}

impl EscCalibration {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, _ctx: &egui::Context, cx: &Cx<'_>) {
        let of = cx.vehicle.map(|v| v.sysid);
        if of.is_some() && self.of != of {
            *self = Self { of, ..Self::default() };
        }
        // Also while another page shows (Radio, Servo Output): a vehicle that disarmed meanwhile
        // didn't finish.
        if let Some(live) = live(cx).map(|v| reading(cx, v, &throttles(cx)))
            && advance(&live, &mut self.hand.progress)
        {
            self.hand.aborted = true;
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("ESC calibration")) {
            return;
        }
        wide(ui);
        let t = theme::of(ui.ctx());
        let p = cx.p;
        let get = |n: &str| p.value(n);
        kit::toolbar(ui, cx, tr!("ESC settings"), |_| {});
        colored(ui, t.danger, |ui| {
            let title = tr!("⚠ Remove all propellers before calibrating ESCs.");
            ui.label(RichText::new(title).font(theme::bold(t.font_size)).color(t.danger_text));
            ui.label(tr!(
                "Calibrating sends full throttle to the motors. An ESC that doesn't enter calibration spins its motor at full speed."
            ));
        });
        // Not while a calibration waits for the next start: its button would run it.
        if esc_calibration(&get).is_none() {
            self.reboot.banner(ui, cx);
        }
        if p.list.params.is_empty() {
            ui.weak(tr!("Read the parameters to see how this vehicle's ESCs are calibrated."));
            return;
        }
        kit::help(
            ui,
            tr!(
                "Only ESCs driven by PWM (normal, OneShot, OneShot125) are calibrated; DShot and CAN ESCs don't need it. Calibrate the radio first. Beeps differ between ESCs: follow your ESC's manual where it says otherwise."
            ),
        );
        // ArduCopter's helicopters (H_…) have the parameter, but their start-up ignores it.
        let heli = get("H_RSC_MODE").is_some() && p.firmware() != Some(Firmware::ArduPlane);
        let (copter, quad) = (get("ESC_CALIBRATION").is_some() && !heli, get("Q_ESC_CAL").is_some());
        let rows = throttles(cx);
        if !copter && !quad && rows.is_empty() {
            ui.weak(if heli {
                tr!("ArduPilot has no ESC calibration for helicopters: follow the ESC's manual.")
            } else {
                tr!("No ESC to calibrate in these parameters: no output is set to a throttle or motor function.")
            });
        }
        if copter {
            kit::section(ui, tr!("Copter motors: all ESCs at once"), |ui| self.copter(ui, cx));
        }
        if quad {
            kit::section(ui, tr!("QuadPlane VTOL motors"), |ui| self.quad(ui, cx));
        }
        if !rows.is_empty() {
            let rover = p.firmware() == Some(Firmware::ArduRover);
            let title = if rover {
                tr!("Rover motors: by hand")
            } else {
                tr!("Throttle (forward motor): by hand")
            };
            kit::section(ui, title, |ui| self.hand.ui(ui, cx, &rows, rover));
        }
    }

    fn copter(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let t = theme::of(ui.ctx());
        let p = cx.p;
        let get = |n: &str| p.value(n);
        let kind = pwm_kind(get("MOT_PWM_TYPE"), p.firmware());
        let (pending, why, none) = (esc_calibration(&get), blocked(cx, kind), no_need(kind));
        motor_fields(ui, cx, "MOT");
        if let Some(none) = none {
            colored(ui, t.border, |ui| ui.label(none));
        }
        if (1..=3).any(|d| get(&format!("CAN_D{d}_UC_ESC_BM")).is_some_and(|m| m != 0.0)) {
            kit::help(
                ui,
                tr!("Some outputs are sent over DroneCAN (CAN_Dn_UC_ESC_BM): those ESCs need no calibration."),
            );
        }
        if let Some(pending) = pending {
            colored(ui, t.danger, |ui| {
                let title = tr!(
                    "ESC calibration is set (ESC_CALIBRATION = {pending}): it runs the next time the autopilot starts.",
                    pending
                );
                ui.label(RichText::new(title).font(theme::bold(t.font_size)).color(t.danger_text));
                ui.label(tr!("Never restart the autopilot with the battery connected now: the motors could run at full throttle. If the calibration is done already, Refresh Params shows the parameter back at 0."));
            });
        }
        if none.is_none() && status::radio(&get).is_some_and(|s| s.0 == Level::Warn) {
            kit::banner(ui, |ui| {
                ui.label(tr!("The radio isn't calibrated: ArduCopter then skips the ESC calibration."));
                link(ui, cx, "radio", tr!("Radio Calibration ›"));
            });
        }
        numbered(
            ui,
            &[
                tr!("Propellers off, battery disconnected: the autopilot runs on USB only."),
                tr!("Press \"Calibrate at next start\". It only sets ESC_CALIBRATION to 3: nothing moves yet."),
                tr!("Unplug USB too, so the autopilot powers down."),
                tr!("Connect the battery (not USB). If there is a safety switch, press it until its light is solid."),
                tr!(
                    "The ESCs play a tone and two beeps (full throttle learned). A few seconds later come beeps for the battery's cells and one long beep: done."
                ),
                tr!("Disconnect the battery, then power up normally and Refresh Params: ESC_CALIBRATION is back at 0."),
                tr!("Still without propellers, check on Motor Test that every motor starts at the same throttle."),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            let off = why.or(pending.map(|_| tr!("Already set")));
            let hint = tr!("Set ESC_CALIBRATION to 3; the calibration runs when you power the autopilot off and on");
            let id = ("escCalibration", "copter", self.of);
            if ask_as(
                ui,
                "escCalibration",
                id,
                tr!("Calibrate at next start"),
                tr!("Props off? Set it?"),
                Look::Danger,
                off,
                hint,
            ) {
                self.copter = Some(Instant::now());
                cx.params.write("ESC_CALIBRATION", COPTER_CAL_AUTO);
            }
            let hint = tr!("Set ESC_CALIBRATION back to 0: the next start is a normal one");
            let off = (!p.editable() || pending.is_none()).then_some(hint);
            if button(ui, tr!("Cancel calibration"), Look::Plain, off, hint) {
                cx.params.write("ESC_CALIBRATION", COPTER_CAL_NONE);
            }
            link(ui, cx, "motors", tr!("Motor Test ›"));
            if let Some(why) = why.filter(|_| none.is_none()) {
                ui.colored_label(t.warn, why);
            }
        });
        if get("ESC_CALIBRATION") == Some(COPTER_CAL_DISABLED) {
            kit::help(
                ui,
                tr!(
                    "ESC_CALIBRATION is 9 (off, also for a start with the throttle stick high). The calibration leaves it at 0: set it to 9 again afterwards if you want it off."
                ),
            );
        }
        if let Some(since) = self.copter {
            kit::messages(ui, cx, since);
        }
    }

    fn quad(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let t = theme::of(ui.ctx());
        let p = cx.p;
        let get = |n: &str| p.value(n);
        let kind = pwm_kind(get("Q_M_PWM_TYPE"), p.firmware());
        let (set, why, none) = (quad_calibration(&get), blocked(cx, kind), no_need(kind));
        let v = live(cx);
        motor_fields(ui, cx, "Q_M");
        if let Some(none) = none {
            colored(ui, t.border, |ui| ui.label(none));
        }
        if let Some(set) = set {
            colored(ui, t.danger, |ui| {
                let title = tr!("ESC calibration is on (Q_ESC_CAL = {set}): don't fly.", set);
                ui.label(RichText::new(title).font(theme::bold(t.font_size)).color(t.danger_text));
                ui.label(if set == QUAD_CAL_FULL {
                    tr!("Armed in QSTABILIZE, every VTOL motor runs at full throttle.")
                } else {
                    tr!("Armed in QSTABILIZE, every VTOL motor follows the throttle stick directly, with no stabilization.")
                });
                let hint = tr!("Set Q_ESC_CAL to 0");
                let off = (!p.editable()).then_some(hint);
                if button(ui, tr!("Turn calibration off"), Look::Plain, off, hint) {
                    cx.params.write("Q_ESC_CAL", 0.0);
                }
            });
        }
        numbered(
            ui,
            &[
                tr!("Propellers off. Power the autopilot only (USB), not the ESCs: battery disconnected."),
                tr!(
                    "Turn calibration on with one of the buttons below: \"Throttle stick\" (you move the stick) or \"Full throttle\" (arming sends full throttle, disarming zero)."
                ),
                tr!("Switch to QSTABILIZE, turn the safety switch off and arm."),
                tr!("With \"Throttle stick\": move the throttle stick to maximum."),
                tr!("Connect the battery and wait for the beeps that say full throttle is learned."),
                tr!("Lower the throttle stick to zero and disarm. The ESCs beep again: done."),
                tr!("Turn calibration off (Q_ESC_CAL back to 0). The autopilot also does that at every start."),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            for (value, label, hint) in [
                (
                    QUAD_CAL_STICK,
                    tr!("Throttle stick"),
                    tr!("Set Q_ESC_CAL to 1: the motors follow the throttle stick while armed in QSTABILIZE"),
                ),
                (
                    QUAD_CAL_FULL,
                    tr!("ESC calibration method: button" => "Full throttle"),
                    tr!("Set Q_ESC_CAL to 2: the motors run at full throttle while armed in QSTABILIZE"),
                ),
            ] {
                let off = why.or((set == Some(value)).then_some(hint));
                let id = ("escCalibration", label, self.of);
                if ask_as(ui, "escCalibration", id, label, tr!("Props off?"), Look::Danger, off, hint) {
                    self.quad = Some(Instant::now());
                    cx.params.write("Q_ESC_CAL", value);
                }
            }
            let calibrating = set.is_some() && v.is_some_and(|v| v.armed);
            if let Some(why) = why.filter(|_| none.is_none() && !calibrating) {
                ui.colored_label(t.warn, why);
            }
        });
        if let Some(v) = v.filter(|_| set.is_some()) {
            ui.horizontal_wrapped(|ui| {
                let color = |ok: bool| Some(if ok { t.accent } else { t.warn });
                kit::chip(ui, &tr!("Mode: {mode}", mode = v.mode_name), color(v.mode_num == QSTABILIZE));
                let (text, ok) = match v.outputs_active {
                    None => (tr!("Safety switch: not reported"), None),
                    Some(true) => (tr!("Safety switch: off (outputs live)"), color(true)),
                    Some(false) => (tr!("Safety switch: on (press it)"), color(false)),
                };
                kit::chip(ui, text, ok);
                kit::chip(ui, if v.armed { "ARMED" } else { "DISARMED" }, None);
            });
        }
        if let Some(since) = self.quad {
            kit::messages(ui, cx, since);
        }
    }
}

/// The outputs set to a throttle that is calibrated by hand.
fn throttles(cx: &Cx<'_>) -> Vec<u8> {
    let fw = cx.p.firmware();
    let of = |n: &u8| is_throttle(cx.p.value(&format!("SERVO{n}_FUNCTION")), fw);
    (1..=32).filter(of).collect()
}

fn throttle_channel(cx: &Cx<'_>) -> u8 {
    status::rc_map(&|n: &str| cx.p.value(n))[2]
}

fn reading(cx: &Cx<'_>, v: &VehicleState, rows: &[u8]) -> Live {
    let end = |us: Option<u16>, of: String| {
        let get = |what: &str| cx.p.value(&format!("{of}_{what}"));
        pwm_end(us, get("MIN"), get("MAX"), get("REVERSED") == Some(1.0))
    };
    let ch = throttle_channel(cx);
    Live {
        mode: v.mode_num,
        outputs_active: v.outputs_active,
        armed: v.armed,
        stick: end(at(&v.rc_channels, ch), format!("RC{ch}")),
        outputs: rows.iter().map(|n| end(at(&v.servo_outputs, *n), format!("SERVO{n}"))).collect(),
    }
}

fn at(pwm: &[u16], n: u8) -> Option<u16> {
    pwm.get(usize::from(n) - 1).copied().filter(|us| *us > 0)
}

const STEPS: [(Step, Msg); 8] = [
    (
        Step::Prep,
        msg!("Propeller off. Power the autopilot from USB only: the battery (the ESC's power) stays disconnected."),
    ),
    (Step::Manual, msg!("Switch to MANUAL.")),
    (Step::Safety, msg!("Turn the safety switch off: press it until its light is solid.")),
    (Step::Arm, msg!("Arm. If the vehicle refuses, its reason (PreArm: …) shows below.")),
    (Step::StickHigh, msg!("Move the throttle stick to maximum.")),
    (
        Step::Battery,
        msg!("Connect the battery. The ESC beeps two or three times, and the motor doesn't turn."),
    ),
    (
        Step::StickLow,
        msg!("Lower the throttle stick quickly to zero. The ESC beeps: the range is learned."),
    ),
    (Step::Check, msg!("Raise the throttle slowly and check that the motor follows, then disarm.")),
];

impl Hand {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, rows: &[u8], rover: bool) {
        let t = theme::of(ui.ctx());
        let p = cx.p;
        let get = |n: &str| p.value(n);
        if let Some(none) = no_need(pwm_kind(get("MOT_PWM_TYPE"), p.firmware())).filter(|_| rover) {
            colored(ui, t.border, |ui| ui.label(none));
        }
        for n in rows {
            let text = match uncalibrated_output(*n, &get) {
                Some(NoCal::Can) => tr!("Output {n} is sent over DroneCAN: its ESC needs no calibration.", n),
                Some(NoCal::DShot) => tr!("Output {n} uses DShot: its ESC needs no calibration.", n),
                None => continue,
            };
            colored(ui, t.border, |ui| ui.label(text));
        }
        kit::help(
            ui,
            tr!(
                "Nothing is set here for this method: the throttle stick does it, and the ESC must get its power apart from the autopilot. Each step below ticks itself off when the vehicle shows it done."
            ),
        );
        self.wizard(ui, cx, rows);
        ui.add_space(6.0);
        let title = tr!("If the ESC can't be calibrated: fit the output to it");
        ui.label(RichText::new(title).font(theme::bold(t.font_size)));
        kit::help(
            ui,
            tr!(
                "Raise the output's Min until just below where the motor starts (about 20 µs below), then, at full throttle stick, set Max where the motor reaches its highest speed. Reversing and brushed ESCs often have a fixed range: set Min and Max to it, and Trim to where the motor stops. These are the same settings as on Servo Output."
            ),
        );
        link(ui, cx, "servo", tr!("Servo Output ›"));
        egui::Grid::new("esc outputs").spacing(vec2(18.0, 5.0)).striped(true).show(ui, |ui| {
            for head in [
                "#",
                tr!("servo output table column: SERVOn_FUNCTION" => "Function"),
                tr!("Now"),
                tr!("radio table column: reversed" => "Rev"),
                tr!("servo output table column: SERVOn_MIN" => "Min"),
                tr!("servo output table column: SERVOn_TRIM" => "Trim"),
                tr!("servo output table column: SERVOn_MAX" => "Max"),
            ] {
                ui.label(RichText::new(head).font(theme::semibold(12.0)).color(t.text_muted));
            }
            ui.end_row();
            for n in rows {
                ui.label(n.to_string());
                Field::new(&format!("SERVO{n}_FUNCTION")).ui(ui, cx.params, cx.p);
                let us = live(cx).and_then(|v| at(&v.servo_outputs, *n));
                ui.label(us.map_or("–".into(), |us| format!("{us} µs")));
                super::kit::param_check(ui, cx, &format!("SERVO{n}_REVERSED"), &tr!("Reverse output {n}", n));
                for what in ["MIN", "TRIM", "MAX"] {
                    Field::new(&format!("SERVO{n}_{what}")).unit("").width(64.0).ui(ui, cx.params, cx.p);
                }
                ui.end_row();
            }
        });
    }

    /// Each step ticks itself off from the vehicle's mode, safety switch, arming, throttle stick
    /// (RC_CHANNELS) and throttle outputs (SERVO_OUTPUT_RAW). The user says only what MCS can't
    /// see: propeller off, battery in, the ESC's beeps.
    fn wizard(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, rows: &[u8]) {
        let t = theme::of(ui.ctx());
        let v = live(cx);
        let now = v.map(|v| reading(cx, v, rows));
        if v.is_none() {
            let text = tr!("Connect the vehicle over USB: each step then ticks itself off from what the vehicle reports.");
            colored(ui, t.border, |ui| ui.label(text));
        }
        if self.aborted {
            kit::banner(ui, |ui| {
                _ = ui.label(tr!("The vehicle disarmed before the throttle stick reached zero: the ESC may not have learned its range. Disconnect the battery and start again."));
            });
        }
        let step = match &now {
            Some(l) => Some(step(l, &self.progress)),
            None => (!self.progress.props_off).then_some(Step::Prep),
        };
        for (n, (id, text)) in (1..).zip(STEPS) {
            let (done, current) = (step.is_some_and(|s| id < s), step == Some(id));
            let frame = egui::Frame::new()
                .fill(if current { t.accent.gamma_multiply(0.1) } else { egui::Color32::TRANSPARENT })
                .inner_margin(egui::Margin::symmetric(8, 3));
            let r = frame.show(ui, |ui| {
                ui.set_width(ui.available_width().min(900.0));
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(vec2(16.0, 18.0), |ui| {
                        let mark = if done {
                            "✓"
                        } else if current {
                            "›"
                        } else {
                            ""
                        };
                        ui.label(RichText::new(mark).font(theme::bold(t.font_size)).color(t.accent));
                    });
                    let mut text = RichText::new(format!("{n}. {}", text.tr()));
                    if done {
                        text = text.color(t.text_muted);
                    } else if !current {
                        text = text.color(t.text.gamma_multiply(0.6));
                    }
                    ui.add(egui::Label::new(text).wrap());
                });
                if current {
                    ui.horizontal_top(|ui| {
                        ui.add_space(24.0);
                        ui.vertical(|ui| self.current(ui, cx, id, v, now.as_ref(), rows));
                    });
                }
            });
            if current {
                let r = r.response.rect;
                ui.painter().vline(r.left() + 1.5, r.y_range(), Stroke::new(3.0, t.accent));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if step == Some(Step::Done) {
                ui.colored_label(t.accent, tr!("Calibration finished."));
            }
            let off = (!self.progress.props_off && !self.aborted).then_some("");
            if button(ui, tr!("Start again"), Look::Plain, off, "") {
                *self = Self::default();
            }
        });
        if let Some(since) = self.since {
            kit::messages(ui, cx, since);
        }
    }

    /// What to do and see at the step that is on.
    fn current(&mut self, ui: &mut Ui, cx: &Cx<'_>, id: Step, v: Option<&VehicleState>, now: Option<&Live>, rows: &[u8]) {
        let t = theme::of(ui.ctx());
        if id == Step::Prep {
            if button(ui, tr!("Done: propeller off, battery out"), Look::Plain, None, "") {
                *self = Self {
                    progress: Progress {
                        props_off: true,
                        ..Progress::default()
                    },
                    aborted: false,
                    since: Some(Instant::now()),
                };
            }
            return;
        }
        let (Some(v), Some(now)) = (v, now) else { return };
        let (c, sysid) = (cx.commands, v.sysid);
        ui.horizontal_wrapped(|ui| match id {
            Step::Manual => {
                if button(ui, tr!("Switch to MANUAL"), Look::Plain, None, "") {
                    c.run("Set mode MANUAL", move |hub| hub.set_mode(sysid, MANUAL_MODE));
                }
                ui.weak(tr!("Mode now: {mode}", mode = v.mode_name));
            }
            Step::Safety => {
                let hint = tr!("Or press the safety switch on the vehicle");
                if ask_as(
                    ui,
                    "servosLive",
                    ("servosLive", sysid),
                    tr!("Make servos live"),
                    tr!("Make servos live?"),
                    Look::Plain,
                    None,
                    hint,
                ) {
                    c.run("Servos active (safety off)", move |hub| {
                        hub.command_by_number(sysid, 176, [128.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
                    });
                }
            }
            Step::Arm => {
                if ask_as(
                    ui,
                    "arm",
                    ("arm", sysid),
                    tr!("button: arm the vehicle" => "Arm"),
                    tr!("Confirm Arm?"),
                    Look::Danger,
                    None,
                    "",
                ) {
                    c.run("Arm", move |hub| hub.arm(sysid, true, false));
                }
            }
            Step::Battery => {
                if button(ui, tr!("Beeps heard"), Look::Plain, None, "") {
                    self.progress.battery = true;
                }
            }
            Step::Check
                if ask_as(
                    ui,
                    "disarm",
                    ("disarm", sysid),
                    tr!("button: disarm the vehicle" => "Disarm"),
                    tr!("Confirm Disarm?"),
                    Look::Plain,
                    None,
                    "",
                ) =>
            {
                c.run("Disarm", move |hub| hub.arm(sysid, false, false));
            }
            _ => {}
        });
        let us = |us: Option<u16>| us.map_or("–".into(), |us| format!("{us} µs"));
        if id >= Step::StickHigh {
            let ch = throttle_channel(cx);
            let mut text = tr!("Throttle stick (RC{ch}): {pwm}", ch, pwm = us(at(&v.rc_channels, ch)));
            for n in rows {
                text += " · ";
                text += &tr!("Output {n}: {pwm}", n, pwm = us(at(&v.servo_outputs, *n)));
            }
            ui.weak(text);
        }
        if id == Step::Safety && now.outputs_active.is_none() {
            ui.weak(tr!("This vehicle doesn't report a safety switch."));
        }
        // The stick at full but an output short of its Max: the ESC wouldn't learn full throttle.
        if matches!(id, Step::StickHigh | Step::Battery) && now.stick == Some(End::High) {
            for (n, _) in rows.iter().zip(&now.outputs).filter(|(_, o)| o.is_some_and(|o| o != End::High)) {
                let max = cx.p.value(&format!("SERVO{n}_MAX")).unwrap_or_default();
                ui.colored_label(
                    t.warn,
                    tr!("The stick is at maximum but output {n} isn't near its Max ({max} µs): the ESC won't learn full throttle. Check THR_MAX and the output's Max.", n, max),
                );
            }
        }
        if id == Step::Battery {
            ui.weak(tr!(
                "If the motor turns instead, the ESC didn't enter calibration: lower the stick, disarm and disconnect the battery."
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;

    use super::super::Page;
    use super::super::bench::Bench;

    #[test]
    fn copter_is_only_set_and_never_restarted_into_it() {
        let mut b = Bench::new(true, "ESC_CALIBRATION 0\nMOT_PWM_TYPE 0");
        b.open(Page::Esc);
        b.click("Calibrate at next start");
        b.wait(100);
        assert_eq!(b.world(|w| w.param("ESC_CALIBRATION")), Some(0.0), "not at the first click");
        b.click("Props off? Set it?");
        b.until(|b| b.world(|w| w.param("ESC_CALIBRATION")) == Some(3.0));
        b.until(|b| b.shows("ESC calibration is set (ESC_CALIBRATION = 3)"));
        assert!(!b.shows("Reboot needed:") && b.commands().is_empty());
        assert!(b.params.reboot(1).is_err(), "no restart while it is set");
        assert!(b.commands().is_empty());
        b.click("Cancel calibration");
        b.until(|b| b.world(|w| w.param("ESC_CALIBRATION")) == Some(0.0));
    }

    #[test]
    fn not_with_dshot_nor_armed() {
        let mut b = Bench::new(true, "ESC_CALIBRATION 0\nMOT_PWM_TYPE 5");
        b.open(Page::Esc);
        b.click("Calibrate at next start");
        assert!(b.shows("These motors use DShot") && !b.shows("Props off? Set it?"));
        let mut b = Bench::new(false, "Q_ESC_CAL 0\nQ_M_PWM_TYPE 0");
        b.world(|w| w.armed = true);
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        b.open(Page::Esc);
        b.click("Full throttle");
        assert!(!b.shows("Props off?"));
    }

    #[test]
    fn by_hand_step_by_step() {
        let list = "SERVO3_FUNCTION 70\nSERVO3_MIN 1100\nSERVO3_MAX 1900\nSERVO3_TRIM 1100\nSERVO3_REVERSED 0\nRC3_MIN 1000\nRC3_MAX 2000\nRC3_TRIM 1000";
        let mut b = Bench::new(false, list);
        let stick = |b: &Bench, rc, out| b.world(|w| (w.rc[2], w.servo[2]) = (rc, out));
        stick(&b, 1000, 1100);
        b.open(Page::Esc);
        b.click("Done: propeller off, battery out");
        b.click("Arm");
        b.wait(100);
        assert!(b.commands().is_empty());
        b.click("Confirm Arm?");
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        assert_eq!(b.commands()[0].0, MavCmd::MAV_CMD_COMPONENT_ARM_DISARM);
        stick(&b, 2000, 1700);
        b.until(|b| b.shows("output 3 isn't near its Max (1900 µs)"));
        assert!(!b.shows("Beeps heard"));
        stick(&b, 2000, 1900);
        b.until(|b| b.shows("Beeps heard"));
        b.click("Beeps heard");
        stick(&b, 1000, 1100);
        b.until(|b| b.shows("Confirm Disarm?") || b.shows("Disarm"));
        b.click("Disarm");
        b.click("Confirm Disarm?");
        b.until(|b| b.shows("Calibration finished."));
    }
}
