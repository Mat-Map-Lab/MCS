//! VEHICLE > Motor Test (src/vehicle/MotorTest.tsx; ArduCopter, QuadPlane): spin each motor on its
//! own to check that it is connected to the right output and turns the right way, with a diagram
//! of where each sits and which way it should turn.
//!
//! The autopilot tests by letter (A = the first motor clockwise from the front), spins one motor
//! at a time and stops by itself after the duration; "all in sequence" is its own sequence. It
//! arms the motors while a test runs and disarms them when it ends, so the vehicle's armed state is
//! the truth: armed = a test may be running (Stop), and a new test starts only from disarmed. The
//! page's own record of its test is only for the drawing; a disarmed report clears it. "Accepted"
//! is never proof of a stop: see [`MotorTest::stop`].

use mcs_ui::tr;
use std::time::{Duration, Instant};

use egui::{self, Align2, Color32, Context, FontId, Rect, RichText, Sense, Shape, Slider, Stroke, TextEdit, Ui, pos2, vec2};
use mcs_vehicle::calibration::SetupCommand;
use mcs_vehicle::modes::Firmware;

use super::kit::{Look, ask_as, ask_at, button, live, wide};
use super::motor_drive::{Drive, SETTLE, TIMEOUT};
use super::motor_layout::{Get, Layout, Spin, class_name, frame_params, layout, letter, motor_count};
use crate::vehicle::kit::{self, Writes};
use mcs_pages::setup_screen::Cx;
use mcs_ui::job::Job;
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

/// Longest test per motor, s: ArduCopter's (calibration.rs MOTOR_TEST_MAX_S), ArduPlane's
/// (QuadPlane, MOTOR_TEST_TIMEOUT_MS_MAX).
const MAX_COPTER: f64 = 600.0;
const MAX_PLANE: f64 = 30.0;
/// ArduPlane runs at most this many motors in one sequence.
const PLANE_SEQUENCE: u8 = 8;
/// Still armed this long after Stop: not confirmed.
const CONFIRM: Duration = Duration::from_millis(4000);

/// A test the page started: from which motor (test order), how many, for how long each.
#[derive(Debug, Clone, Copy)]
struct Test {
    first: u8,
    count: u8,
    /// s.
    each: f64,
    /// When the vehicle accepted it.
    start: Instant,
}

impl Test {
    /// Each motor runs `each`, then rests half that before the next.
    fn takes(&self) -> f64 {
        self.each * (f64::from(self.count) + 0.5 * f64::from(self.count.saturating_sub(1)))
    }

    /// The motor (test order) it spins after `t` s; None: it rests between two, or is over.
    fn spins(&self, t: f64) -> Option<u8> {
        if t < 0.0 || t >= self.takes() {
            return None;
        }
        let slot = self.each * 1.5;
        let i = (t / slot).floor();
        (t - i * slot < self.each).then_some(self.first + i as u8)
    }

    fn age(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
}

/// The µs range of the motor outputs: MOT_PWM_MIN / MAX (Q_M_… on a QuadPlane), where 0 =
/// RC3_MIN / RC3_MAX (https://ardupilot.org/copter/docs/parameters.html#mot-pwm-min); else 1000-2000.
fn pwm_range(get: Get, plane: bool) -> (u16, u16) {
    let p = if plane { "Q_M" } else { "MOT" };
    let set = |n: &str| get(n).filter(|v| *v > 0.0);
    let min = set(&format!("{p}_PWM_MIN")).or_else(|| set("RC3_MIN")).unwrap_or(1000.0);
    let max = set(&format!("{p}_PWM_MAX")).or_else(|| set("RC3_MAX")).unwrap_or(2000.0);
    if max > min { (min as u16, max as u16) } else { (1000, 2000) }
}

pub struct MotorTest {
    throttle: String,
    duration: String,
    running: Option<Test>,
    /// A start waiting for its answer, and what it was called.
    starting: Job<()>,
    start: Option<(Test, String)>,
    stopping: Job<()>,
    stop_label: &'static str,
    /// The stop waiting for its answer: when it was sent.
    stop_sent: Option<Instant>,
    /// A stop the vehicle accepted, waiting for it to report disarmed.
    watch: Option<Instant>,
    since: Option<Instant>,
    /// Manual throttle: the motor (0: all), the slider, and what drives them.
    motor: u8,
    pwm: u16,
    drive: Option<Drive>,
    /// The vehicle and link all of this is about.
    of: Option<(u8, u64)>,
    drawn: bool,
}

impl Default for MotorTest {
    fn default() -> Self {
        Self {
            throttle: "5".into(),
            duration: "2".into(),
            running: None,
            starting: Job::default(),
            start: None,
            stopping: Job::default(),
            stop_label: "",
            stop_sent: None,
            watch: None,
            since: None,
            motor: 0,
            pwm: 0,
            drive: None,
            of: None,
            drawn: false,
        }
    }
}

/// What the page shows this frame.
struct Now {
    t: Theme,
    plane: bool,
    layout: Option<Layout>,
    count: u8,
    range: (u16, u16),
    /// Why no test can start, but for one of ours running.
    blocked: Option<&'static str>,
}

impl Now {
    /// "A (Motor 1)".
    fn motor(&self, order: u8) -> String {
        let m = self.layout.iter().flat_map(|l| &l.motors).find(|m| m.order == order);
        m.map_or_else(|| letter(order).into(), |m| tr!("{letter} (Motor {n})", letter = letter(order), n = m.n))
    }
}

impl MotorTest {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx<'_>) {
        let shown = std::mem::take(&mut self.drawn);
        let of = cx.vehicle.zip(cx.snapshot).map(|(v, s)| (v.sysid, s.link));
        let other = of != self.of;
        // Another vehicle, or the page closed: stop what runs.
        if (other || !shown)
            && let Some(d) = self.drive.take()
        {
            d.stop();
        }
        if other {
            // Whatever ran there isn't ours to show.
            let (throttle, duration) = (std::mem::take(&mut self.throttle), std::mem::take(&mut self.duration));
            *self = Self {
                throttle,
                duration,
                of,
                ..Self::default()
            };
        }
        if let Some(say) = self.drive.as_ref().and_then(Drive::ended) {
            self.drive = None;
            if let Some(say) = say {
                toast::bad(ctx, say);
            }
        }
        if let Some(answer) = self.starting.take()
            && let Some((test, label)) = self.start.take()
        {
            match answer {
                Ok(()) => {
                    self.running = Some(Test { start: Instant::now(), ..test });
                }
                // No answer isn't "not sent": the vehicle may have the command and be running it.
                Err(e) if e == "no answer" => toast::bad(
                    ctx,
                    tr!(
                        "{what}: {error}. The test may have started: watch the motors and use Stop",
                        what = label,
                        error = e
                    ),
                ),
                Err(e) => toast::bad(ctx, format!("{label}: {e}")),
            }
        }
        if let Some(answer) = self.stopping.take()
            && let Some(sent) = self.stop_sent.take()
        {
            match answer {
                Ok(()) => self.watch = Some(sent),
                Err(e) => toast::bad(ctx, format!("{}: {e}", self.stop_label)),
            }
        }
        let armed = cx.vehicle.is_some_and(|v| v.armed);
        if let Some(sent) = self.watch {
            // The autopilot disarms the motors when a test ends.
            if sent.elapsed() >= SETTLE && !armed {
                (self.watch, self.running) = (None, None);
                toast::info(ctx, tr!("Motor test stopped"));
            } else if sent.elapsed() >= CONFIRM {
                self.watch = None;
                toast::warn(ctx, tr!("Stop not confirmed: the vehicle still reports armed. Press Stop again."));
            }
        }
        // The vehicle disarmed: no test runs, whatever the page's record says.
        let over = |r: &Test| r.age() >= r.takes() + 1.0 || (!armed && r.start.elapsed() >= SETTLE);
        if self.running.as_ref().is_some_and(over) {
            self.running = None;
        }
        if self.running.is_some() || self.watch.is_some() || self.drive.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn spin(&mut self, ctx: &Context, cx: &Cx<'_>, first: u8, count: u8, throttle: f64, each: f64) {
        let Some(v) = live(cx).filter(|v| !v.armed && !self.starting.busy()) else {
            return;
        };
        self.since.get_or_insert_with(Instant::now);
        let label = if count > 1 {
            tr!("Motor test (all in sequence)").to_string()
        } else {
            tr!("Motor test {letter}", letter = letter(first))
        };
        let start = Instant::now();
        self.start = Some((Test { first, count, each, start }, label));
        let command = SetupCommand::MotorTest {
            motor: first,
            throttle: throttle as f32,
            duration: each as f32,
            count,
        };
        let (hub, sysid) = (cx.commands.hub.clone(), v.sysid);
        self.starting.start(ctx, "motor test", move || hub.setup_command(sysid, command).map(drop));
    }

    /// Never waits for a start's answer: the motor may already turn. The vehicle's "accepted"
    /// isn't taken as proof: a start and a stop are the same command, so a late answer to the start
    /// can answer the stop too. Stopped = the vehicle reports disarmed afterwards (`watch`).
    fn stop(&mut self, ctx: &Context, cx: &Cx<'_>, plane: bool) {
        // First: nothing more is sent to the motors.
        self.drive = None;
        // A start answered after this isn't shown as running.
        self.starting.forget();
        self.start = None;
        let Some(v) = cx.vehicle else { return };
        self.since.get_or_insert_with(Instant::now);
        self.stop_label = if plane {
            tr!("Stop (ArduPlane 4.5 and older can't stop a running test: it ends by itself after the duration)")
        } else {
            tr!("Stop")
        };
        (self.stop_sent, self.watch) = (Some(Instant::now()), None);
        let (hub, sysid) = (cx.commands.hub.clone(), v.sysid);
        self.stopping
            .start(ctx, "motor stop", move || hub.setup_command(sysid, SetupCommand::MotorTestStop).map(drop));
    }

    fn ours(&self) -> bool {
        self.running.is_some()
    }

    fn waiting(&self) -> bool {
        self.starting.busy() || self.stopping.busy() || self.watch.is_some()
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        self.drawn = true;
        let editable = cx.p.editable();
        // Only the connected vehicle's own parameters: a list kept from another vehicle would
        // label its motors with the wrong frame.
        let get = |n: &str| editable.then(|| cx.p.value(n)).flatten();
        let firmware = cx.p.firmware();
        let which = frame_params(&get);
        let unsupported = match firmware {
            Some(Firmware::Px4) => Some(tr!(
                "Motor Test is for ArduPilot multicopters and QuadPlanes. On PX4 use QGroundControl's Actuators page."
            )),
            Some(Firmware::ArduRover | Firmware::ArduSub) => Some(tr!("Motor Test is for ArduPilot multicopters and QuadPlanes.")),
            Some(Firmware::ArduPlane) if editable && which.is_none() => Some(tr!(
                "Motor Test is for multicopters and QuadPlanes: this plane has no VTOL motors (Q_ENABLE is 0). Servo Output shows its outputs."
            )),
            _ if editable && which.is_none() => Some(tr!("Motor Test is for ArduPilot multicopters and QuadPlanes.")),
            _ => None,
        };
        if let Some(text) = unsupported {
            ui.weak(text);
            return;
        }
        wide(ui);
        let t = theme::of(ui.ctx());
        let plane = firmware == Some(Firmware::ArduPlane);
        let [class, kind] = which.map_or([None; 2], |w| w.map(get));
        let layout = layout(class, kind);
        let armed = cx.vehicle.is_some_and(|v| v.armed);
        let now = Now {
            t,
            plane,
            count: if editable { motor_count(layout.as_ref(), &get) } else { 0 },
            layout,
            range: pwm_range(&get, plane),
            blocked: match cx.vehicle {
                None => Some(tr!("Connect a vehicle first")),
                Some(v) if !v.connected => Some(tr!("The vehicle isn't connected (no heartbeat)")),
                Some(_) if !editable => Some(tr!("Read this vehicle's parameters first (Refresh Params): the frame comes from them")),
                Some(_) if armed && !self.ours() && self.watch.is_none() && self.drive.is_none() => {
                    Some(tr!("The vehicle is armed (a motor test arms it too): Stop, or disarm it first"))
                }
                _ => None,
            },
        };
        let spinning = self.running.and_then(|r| r.spins(r.age()));

        kit::toolbar_with(ui, cx, tr!("frame"), Writes::Never, |_| {});
        super::kit::banner(ui, t.danger, |ui| {
            let text = RichText::new(tr!("⚠ Remove all propellers before testing motors."));
            ui.label(text.font(theme::bold(t.font_size)).color(t.danger_text));
            ui.label(tr!(
                "A motor test spins the motor for real, even with the vehicle on the bench, and ignores the arming checks."
            ));
        });
        ui.add_space(4.0);
        if let Some(why) = now.blocked.filter(|_| !cx.p.list.params.is_empty()) {
            kit::banner(ui, |ui| _ = ui.label(format!("{why}.")));
        }
        let title = match (&now.layout, class, kind) {
            (Some(l), ..) => tr!("Frame: {frameName}", frameName = l.name),
            (None, Some(c), Some(k)) => tr!("Frame: {className}, type {type}", className = class_name(c), type = k),
            (None, Some(c), None) => tr!("Frame: {frameName}", frameName = class_name(c)),
            _ => tr!("Frame: unknown").into(),
        };
        let frame = |ui: &mut Ui| {
            kit::section(ui, &title, |ui| {
                if let Some(l) = &now.layout {
                    diagram(ui, l, spinning, &now.t);
                    legend(ui, l, &now.t);
                    return;
                }
                let why = which.map_or(tr!("Read the parameters to see the frame.").to_string(), |[c, k]| {
                    let v = |v: Option<f64>| v.map_or("–".into(), |v| v.to_string());
                    tr!(
                        "No diagram for this frame ({clsParam} {clsValue}, {typeParam} {typeValue}).",
                        clsParam = c,
                        clsValue = v(class),
                        typeParam = k,
                        typeValue = v(kind)
                    )
                });
                kit::help(
                    ui,
                    &format!(
                        "{why} {}",
                        tr!("Motors are still tested by letter: A is the first motor clockwise from the front.")
                    ),
                );
            });
        };
        if ui.available_width() < 700.0 {
            frame(ui);
            self.tests(ui, cx, &now, spinning);
            self.manual(ui, cx, &now);
            return;
        }
        // Side by side, the diagram as large as it gets.
        ui.set_max_width(ui.available_width().min(1200.0));
        ui.columns(2, |c| {
            let [left, right] = c else { return };
            frame(left);
            self.tests(right, cx, &now, spinning);
            self.manual(right, cx, &now);
        });
    }

    fn tests(&mut self, ui: &mut Ui, cx: &Cx<'_>, now: &Now, spinning: Option<u8>) {
        let t = now.t;
        let sysid = cx.vehicle.map(|v| v.sysid);
        let armed = cx.vehicle.is_some_and(|v| v.armed);
        let max = if now.plane { MAX_PLANE } else { MAX_COPTER };
        kit::section(ui, tr!("Test"), |ui| {
            let (throttle, each) = (number(&self.throttle), number(&self.duration));
            let throttle_ok = (0.0..=100.0).contains(&throttle);
            let each_ok = each > 0.0 && each <= max;
            ui.horizontal_wrapped(|ui| {
                entry(ui, &t, tr!("motor test throttle" => "Throttle"), &mut self.throttle, throttle_ok, "%");
                ui.add_space(10.0);
                entry(ui, &t, tr!("Duration"), &mut self.duration, each_ok, "s");
            });
            let bad = if !throttle_ok {
                Some(tr!("Throttle is 0 to 100 %"))
            } else if !each_ok && now.plane {
                Some(tr!("Duration is above 0 and at most 30 s on a QuadPlane"))
            } else {
                (!each_ok).then_some(tr!("Duration is above 0 and at most 600 s"))
            };
            if let Some(bad) = bad {
                ui.colored_label(t.danger_text, bad);
            }
            kit::help(
                ui,
                tr!(
                    "Throttle is a percent of the motor output range: start low (5 %) and raise it only if a motor doesn't turn. The autopilot stops each test by itself after the duration."
                ),
            );
            if now.plane {
                ui.colored_label(
                    t.warn,
                    tr!("QuadPlane: at most 30 s per motor and 8 motors in a sequence. ArduPlane 4.5 and older refuse Stop while a test runs: keep the duration short."),
                );
            }
            // A new test only from disarmed, with no start or stop still waiting for its answer.
            let busy = armed || self.waiting() || self.ours() || self.drive.is_some();
            let why = now
                .blocked
                .or(bad)
                .or(self.ours().then_some(tr!("A test is running: Stop it or wait for it to end")))
                .or(busy.then_some(""));
            let mut go = None;
            ui.horizontal_wrapped(|ui| {
                for order in 1..=now.count {
                    let l = letter(order);
                    // What is asked holds for this vehicle and these values only.
                    let id = ("motorTest", sysid, order, throttle.to_bits(), each.to_bits());
                    let hint = tr!("Spin motor {letter} at {throttle} % for {duration} s", letter = l, throttle, duration = each);
                    let (text, question) = (tr!("Spin {motor}", motor = now.motor(order)), tr!("Spin {letter}? Props off?", letter = l));
                    let (spin, at) = ask_at(ui, "motorTest", id, &text, &question, Look::Plain, why, &hint);
                    if spin {
                        go = Some((order, 1));
                    }
                    if spinning == Some(order) {
                        ui.painter().rect_stroke(at, 4.0, Stroke::new(2.0, t.danger), egui::StrokeKind::Inside);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let count = if now.plane { now.count.min(PLANE_SEQUENCE) } else { now.count };
                let why = why.or((count == 0).then_some(""));
                let id = ("motorTestAll", sysid, throttle.to_bits(), each.to_bits());
                let hint = tr!(
                    "Each motor in turn from A, {duration} s each (the autopilot spins one motor at a time)",
                    duration = each
                );
                if ask_as(
                    ui,
                    "motorTestAll",
                    id,
                    tr!("Spin all in sequence"),
                    tr!("Spin all? Props off?"),
                    Look::Danger,
                    why,
                    &hint,
                ) {
                    go = Some((1, count));
                }
                let off = live(cx).is_none() || self.stopping.busy();
                if button(ui, tr!("■ Stop"), Look::Primary, off.then_some(""), tr!("Stop the motor test now")) {
                    self.stop(ui.ctx(), cx, now.plane);
                }
                if self.watch.is_some() {
                    ui.weak(tr!("Stopping…"));
                } else if let Some(order) = spinning {
                    ui.colored_label(t.warn, tr!("Spinning {spinningLabel}…", spinningLabel = now.motor(order)));
                } else if self.running.is_some_and(|r| r.age() < r.takes()) {
                    ui.weak(tr!("Next motor…"));
                }
            });
            if let Some((first, count)) = go {
                self.spin(ui.ctx(), cx, first, count, throttle, each);
            }
            kit::help(
                ui,
                tr!(
                    "Check each motor turns the way the diagram shows. One in the wrong place: swap its output, or set the outputs' functions on Servo Output. One turning the wrong way: swap two of its three wires (or reverse it in the ESC's settings)."
                ),
            );
            if let Some(since) = self.since {
                kit::messages(ui, cx, since);
            }
        });
    }

    fn manual(&mut self, ui: &mut Ui, cx: &Cx<'_>, now: &Now) {
        let (min, max) = now.range;
        if self.drive.is_none() || self.pwm < min || self.pwm > max {
            self.pwm = min;
        }
        if self.motor > now.count {
            self.motor = 0;
        }
        let names = |m: u8| if m == 0 { tr!("all motors").to_string() } else { now.motor(m) };
        kit::section(ui, tr!("Manual throttle"), |ui| {
            kit::help(
                ui,
                &tr!(
                    "Drive the motors yourself, for as long as you need: all together, to see them start in unison, or one at a time. For an ESC with its own calibration: full throttle while its power comes on, then zero. The motors stop {MANUAL_TIMEOUT_S} s after MCS stops sending.",
                    MANUAL_TIMEOUT_S = TIMEOUT
                ),
            );
            let on = self.drive.is_some();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(now.t.text_muted, tr!("manual motor throttle: which motor" => "Motor"));
                ui.add_enabled_ui(!on, |ui| {
                    let label = |m: u8| {
                        if m == 0 { tr!("All motors (together)").into() } else { now.motor(m) }
                    };
                    let shown = if now.count == 0 { String::new() } else { label(self.motor) };
                    let list = egui::ComboBox::from_id_salt("manual motor").selected_text(shown).width(170.0);
                    list.show_ui(ui, |ui| {
                        for m in (0..=now.count).filter(|_| now.count > 0) {
                            ui.selectable_value(&mut self.motor, m, label(m));
                        }
                    });
                });
                if on {
                    if button(ui, tr!("■ Stop"), Look::Primary, None, tr!("Stop the motor now")) {
                        self.stop(ui.ctx(), cx, now.plane);
                    }
                    return;
                }
                let v = cx.vehicle;
                let busy = v.is_some_and(|v| v.armed) || self.ours() || self.waiting();
                let why = now
                    .blocked
                    .or(busy.then_some(tr!("A test is running: Stop it or wait for it to end")))
                    .or((now.count == 0).then_some(""));
                let id = ("manual throttle", v.map(|v| v.sysid), self.motor, min);
                let question = tr!("Drive {motorLabel}? Props off?", motorLabel = names(self.motor));
                let hint = tr!("Start at {rangeMin} µs; the slider then sets the motor's output", rangeMin = min);
                if ask_as(ui, "motorTest", id, tr!("Start manual throttle"), &question, Look::Danger, why, &hint)
                    && let Some(v) = v
                {
                    self.since.get_or_insert_with(Instant::now);
                    let motors = if self.motor == 0 { (1..=now.count).collect() } else { vec![self.motor] };
                    match Drive::start(ui.ctx(), cx.commands.hub.clone(), v.sysid, motors, min) {
                        Ok(d) => self.drive = Some(d),
                        Err(e) => toast::bad(ui.ctx(), tr!("Manual throttle: {error}", error = e)),
                    }
                }
            });
            ui.add_enabled_ui(self.drive.is_some(), |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(tr!("manual throttle: lowest output" => "Min"))
                        .on_hover_text(tr!("Minimum: {rangeMin} µs", rangeMin = min))
                        .clicked()
                    {
                        self.pwm = min;
                    }
                    ui.spacing_mut().slider_width = (ui.available_width() - 190.0).max(120.0);
                    let slider = Slider::new(&mut self.pwm, min..=max).step_by(10.0).show_value(false).trailing_fill(true);
                    ui.add(slider);
                    if ui
                        .button(tr!("manual throttle: highest output" => "Max"))
                        .on_hover_text(tr!("Maximum: {rangeMax} µs", rangeMax = max))
                        .clicked()
                    {
                        self.pwm = max;
                    }
                    let pct = 100.0 * f64::from(self.pwm - min) / f64::from(max - min);
                    ui.label(format!("{} µs ({pct:.0} %)", self.pwm));
                });
            });
            if let Some(d) = &self.drive {
                d.seen(self.pwm);
            }
        });
    }
}

/// NaN when it isn't one.
fn number(text: &str) -> f64 {
    text.trim().replace(',', ".").parse().unwrap_or(f64::NAN)
}

fn entry(ui: &mut Ui, t: &Theme, label: &str, text: &mut String, ok: bool, unit: &str) {
    ui.colored_label(t.text_muted, label);
    ui.scope(|ui| {
        if !ok {
            let line = Stroke::new(1.0, t.danger);
            let w = &mut ui.visuals_mut().widgets;
            (w.inactive.bg_stroke, w.hovered.bg_stroke) = (line, line);
        }
        ui.add(TextEdit::singleline(text).desired_width(56.0).align(Align2::RIGHT_CENTER));
    });
    ui.weak(unit);
}

fn legend(ui: &mut Ui, l: &Layout, t: &Theme) {
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: &str, color| {
        job.append(text, 0.0, egui::TextFormat::simple(FontId::proportional(12.0), color));
    };
    add(
        tr!(
            "Seen from above, nose up. Each motor shows its test letter and its output (Motor n = the output whose SERVOx_FUNCTION is \"Motor n\"), and the way its propeller must turn:"
        ),
        t.text_muted,
    );
    add(" ", t.text_muted);
    add(tr!("↻ clockwise"), t.accent);
    add(" ", t.accent);
    add(tr!("↺ counter-clockwise"), t.loiter);
    add(". ", t.text_muted);
    add(l.note, t.text_muted);
    ui.label(job);
}

/// The frame's radius in the drawing, and a propeller's.
const R: f32 = 100.0;
const PROP: f32 = 22.0;

/// Where each motor is drawn (the center is 0, 0; y down): of two at one place, side by side.
fn places(l: &Layout) -> Vec<egui::Vec2> {
    let mut at: Vec<egui::Vec2> = Vec::new();
    for m in &l.motors {
        let twin = at.iter_mut().zip(&l.motors).find(|(_, o)| (o.x - m.x).hypot(o.y - m.y) < 0.01);
        let mut here = vec2(m.x, -m.y) * R;
        if let Some((twin, _)) = twin {
            // Apart along the arm's perpendicular.
            let off = vec2(-m.y, -m.x) / m.x.hypot(m.y).max(0.01) * PROP * 1.05;
            *twin -= off;
            here += off;
        }
        at.push(here);
    }
    at
}

/// The frame from above: arms, each motor with its letter, output and spin direction.
fn diagram(ui: &mut Ui, l: &Layout, spinning: Option<u8>, t: &Theme) {
    let half = R + PROP * 2.6;
    let side = ui.available_width().min(420.0);
    let (r, _) = ui.vertical_centered(|ui| ui.allocate_exact_size(vec2(side, side), Sense::hover())).inner;
    let k = side / (2.0 * half);
    let p = ui.painter_at(r);
    let at = |v: egui::Vec2| r.center() + v * k;
    let top = -half + 6.0;
    let nose = [vec2(0.0, top), vec2(9.0, top + 16.0), vec2(-9.0, top + 16.0)].map(at);
    p.add(Shape::convex_polygon(nose.into(), t.warn, Stroke::NONE));
    let font = |size: f32| FontId::proportional(size * k);
    p.text(
        at(vec2(14.0, top + 9.0)),
        Align2::LEFT_CENTER,
        tr!("motor diagram: the vehicle's front" => "Front"),
        font(11.0),
        t.text_muted,
    );
    for m in &l.motors {
        p.line_segment([at(vec2(0.0, 0.0)), at(vec2(m.x, -m.y) * R)], Stroke::new(6.0 * k, t.border));
    }
    let body = Rect::from_center_size(r.center(), vec2(32.0, 44.0) * k);
    let edge = Stroke::new(1.5 * k, t.text_muted);
    p.rect(body, 6.0 * k, t.bg_raised, edge, egui::StrokeKind::Middle);
    for (m, place) in l.motors.iter().zip(places(l)) {
        let center = at(place);
        let (fill, line) = if spinning == Some(m.order) {
            (t.bg_input.lerp_to_gamma(t.danger, 0.35), Stroke::new(3.0 * k, t.danger))
        } else {
            (t.bg_input, edge)
        };
        p.circle(center, PROP * k, fill, line);
        if let Some(spin) = m.spin {
            let color = if spin == Spin::Cw { t.accent } else { t.loiter };
            arrow(&p, center, k, spin, color);
        }
        let middle = Align2::CENTER_CENTER;
        p.text(center - vec2(0.0, 5.0 * k), middle, letter(m.order), theme::bold(15.0 * k), t.text);
        p.text(center + vec2(0.0, 9.0 * k), middle, format!("M{}", m.n), font(9.0), t.text_muted);
    }
}

/// A three-quarter circle around the motor with an arrowhead the way it turns.
fn arrow(p: &egui::Painter, center: egui::Pos2, k: f32, spin: Spin, color: Color32) {
    use std::f32::consts::PI;
    let r = PROP + 5.0;
    // From the top (y points down: clockwise is a growing angle).
    let dir = if spin == Spin::Cw { 1.0 } else { -1.0 };
    let at = |turn: f32, r: f32| {
        let a = -PI / 2.0 + dir * turn;
        pos2(center.x + r * k * a.cos(), center.y + r * k * a.sin())
    };
    let end = PI * 1.5;
    let arc = (0..=36).map(|i| at(end * i as f32 / 36.0, r)).collect();
    p.add(Shape::line(arc, Stroke::new(2.5 * k, color)));
    let head = vec![at(end + 0.28, r), at(end, r - 5.0), at(end, r + 5.0)];
    p.add(Shape::convex_polygon(head, color, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::super::Page;
    use super::super::bench::Bench;
    use super::*;
    use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;

    const QUAD: &str = "FRAME_CLASS 1\nFRAME_TYPE 1\nMOT_PWM_MIN 1000\nMOT_PWM_MAX 2000";

    fn page(params: &str) -> Bench {
        let mut b = Bench::new(true, params);
        b.open(Page::Motors);
        b
    }

    /// Motor, throttle type, value, timeout, count of each motor test told.
    fn tests(b: &Bench) -> Vec<[f32; 5]> {
        let all = b.commands().into_iter();
        all.filter(|c| c.0 == MavCmd::MAV_CMD_DO_MOTOR_TEST)
            .map(|c| c.1[..5].try_into().unwrap())
            .collect()
    }

    const STOP: [f32; 5] = [1.0, 0.0, 0.0, 0.0, 1.0];

    fn drive(b: &mut Bench) {
        b.click("Start manual throttle");
        assert!(tests(b).is_empty(), "asked first");
        b.click("Drive all motors? Props off?");
        b.until(|b| b.world(|w| w.test.as_ref().is_some_and(|t| t.on.len() == 4)));
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
    }

    #[test]
    fn a_sequence_runs_and_rests() {
        let t = Test {
            first: 1,
            count: 3,
            each: 2.0,
            start: Instant::now(),
        };
        assert_eq!(t.takes(), 8.0);
        let at = [0.0, 1.9, 2.5, 3.0, 6.5, 8.0, -1.0].map(|s| t.spins(s));
        assert_eq!(at, [Some(1), Some(1), None, Some(2), Some(3), None, None]);
    }

    #[test]
    fn output_ranges() {
        let of = |list: &'static [(&str, f64)]| move |n: &str| list.iter().find(|p| p.0 == n).map(|p| p.1);
        assert_eq!(pwm_range(&of(&[]), false), (1000, 2000));
        assert_eq!(
            pwm_range(&of(&[("MOT_PWM_MIN", 0.0), ("RC3_MIN", 1100.0), ("MOT_PWM_MAX", 1950.0)]), false),
            (1100, 1950)
        );
        assert_eq!(pwm_range(&of(&[("Q_M_PWM_MIN", 1900.0), ("Q_M_PWM_MAX", 1000.0)]), true), (1000, 2000));
    }

    #[test]
    fn a_motor_spins_only_after_two_clicks_and_one_test_at_a_time() {
        let mut b = page(QUAD);
        assert!(b.shows("⚠ Remove all propellers before testing motors.") && b.shows("Frame: Quad X"));
        b.click("Spin B (Motor 4)");
        b.wait(200);
        assert!(tests(&b).is_empty());
        b.click("Spin B? Props off?");
        b.until(|b| b.shows("Spinning B (Motor 4)…"));
        assert_eq!(tests(&b), [[2.0, 0.0, 5.0, 2.0, 1.0]]);
        // Nothing else starts while it runs.
        for x in ["Spin A (Motor 1)", "Spin all in sequence", "Start manual throttle"] {
            b.click(x);
        }
        assert!(!b.shows("Props off?"));
        b.until(|b| !b.shows("Spinning"));
        // The test armed it; until it says it disarmed, nothing starts.
        b.until(|b| b.vehicle().is_some_and(|v| !v.armed));
        b.click("Spin all in sequence");
        b.click("Spin all? Props off?");
        b.until(|b| tests(b).len() == 2);
        assert_eq!(tests(&b)[1], [1.0, 0.0, 5.0, 2.0, 4.0]);
    }

    #[test]
    fn stopped_only_once_the_vehicle_is_disarmed() {
        let mut b = page(QUAD);
        b.click("Spin A (Motor 1)");
        b.click("Spin A? Props off?");
        b.until(|b| b.shows("Spinning A"));
        b.click("■ Stop");
        b.until(|b| b.said("Motor test stopped"));
        assert_eq!(tests(&b).last(), Some(&STOP));
        // It takes the command, but stays armed.
        b.world(|w| (w.stuck, w.armed) = (true, true));
        b.until(|b| b.shows("The vehicle is armed (a motor test arms it too): Stop, or disarm it first."));
        b.click("■ Stop");
        b.until(|b| b.said("Stop not confirmed: the vehicle still reports armed. Press Stop again."));
    }

    #[test]
    fn no_answer_is_not_a_test_that_did_not_start() {
        let mut b = page(QUAD);
        b.world(|w| w.mute = true);
        b.click("Spin A (Motor 1)");
        b.click("Spin A? Props off?");
        b.until(|b| b.said("The test may have started: watch the motors and use Stop"));
    }

    #[test]
    fn armed_or_unread_nothing_starts() {
        let mut b = page(QUAD);
        b.world(|w| w.armed = true);
        b.until(|b| b.shows("The vehicle is armed (a motor test arms it too)"));
        for x in ["Spin A (Motor 1)", "Spin all in sequence", "Start manual throttle"] {
            b.click(x);
            assert!(!b.shows("Props off?"), "{x}");
        }
        assert!(tests(&b).is_empty());
        let b = page("RTL_ALT 1500");
        assert!(b.shows("Motor Test is for ArduPilot multicopters and QuadPlanes."));
    }

    #[test]
    fn manual_throttle_follows_the_slider_until_stop() {
        let mut b = page(QUAD);
        drive(&mut b);
        assert_eq!(tests(&b)[..4], [1.0, 2.0, 3.0, 4.0].map(|m| [m, 1.0, 1000.0, 2.0, 1.0]));
        b.click("Max");
        b.until(|b| b.world(|w| w.test.as_ref().is_some_and(|t| t.on.iter().all(|m| m.1 == 2000.0))));
        // Kept on past the timeout.
        b.wait(2500);
        assert!(b.world(|w| w.test.is_some()));
        b.click_nth("■ Stop", 1);
        b.until(|b| b.world(|w| w.test.is_none() && !w.armed));
        b.until(|b| b.said("Motor test stopped"));
        let sent = tests(&b);
        b.wait(700);
        assert_eq!((tests(&b).len(), sent.last()), (sent.len(), Some(&STOP)), "nothing after the stop");
        assert!(b.shows("1000 µs (0 %)"));
    }

    #[test]
    fn manual_throttle_stops_with_the_page_closed() {
        let mut b = page(QUAD);
        drive(&mut b);
        b.close();
        b.until(|b| b.world(|w| w.test.is_none()));
        assert_eq!(tests(&b).last(), Some(&STOP));
        // Back on it, it stays off.
        b.open(Page::Motors);
        b.wait(300);
        assert_eq!(tests(&b).last(), Some(&STOP));
    }

    #[test]
    fn manual_throttle_stops_when_the_window_is_not_drawn() {
        let mut b = page(QUAD);
        drive(&mut b);
        // No frames: minimized, or stuck.
        let end = Instant::now() + Duration::from_secs(5);
        while tests(&b).last() != Some(&STOP) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
        b.until(|b| b.said("Manual throttle stopped: its page was no longer shown."));
    }

    #[test]
    fn manual_throttle_never_restarts_a_test_the_vehicle_ended() {
        let mut b = page(QUAD);
        drive(&mut b);
        b.wait(1600);
        b.world(|w| (w.test, w.armed) = (None, false));
        // One update may already be on its way; the vehicle's next word ends it.
        b.world(|w| w.refuses = true);
        b.until(|b| b.said("anual throttle"));
        let n = tests(&b).len();
        b.wait(800);
        assert_eq!(tests(&b).len(), n);
        assert!(b.shows("Start manual throttle"));
    }

    #[test]
    fn manual_throttle_ends_with_the_link() {
        let mut b = page(QUAD);
        drive(&mut b);
        b.hub.disconnect();
        b.until(|b| b.setup.motors.drive.is_none());
        let n = tests(&b).len();
        b.wait(800);
        assert_eq!(tests(&b).len(), n);
    }
}
