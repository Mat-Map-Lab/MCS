//! VEHICLE > Accelerometer (src/vehicle/AccelCalibration.tsx, accelCal.ts): the six-position
//! calibration the autopilot drives, with a picture of each position and a live check that the
//! vehicle is in it; board level, the one-position calibration, gyros and barometer.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Context, FontId, Margin, Painter, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use mcs_vehicle::calibration::{AccelCalStep, AccelPosition, SetupCommand};

use super::kit::{Look, button, live, wide, wrap};
use crate::settings::Key;
use crate::setup_screen::Cx;
use crate::theme::{self, Theme};
use crate::vehicle::kit::{self, Field, Runner};
use crate::vehicle::status;

const AUTO: Key<bool> = Key::new("setup.accel.autoContinue", || false);

/// How far from the ideal attitude (degrees) still counts as "in position". The autopilot only
/// needs the vehicle roughly there and still.
const TOLERANCE: f32 = 30.0;
/// Held still: roll and pitch moved less than this (degrees) for [`HOLD`].
const STILL: f32 = 3.0;
const HOLD: Duration = Duration::from_millis(2000);

fn label(p: AccelPosition) -> &'static str {
    match p {
        AccelPosition::Level => "Level",
        AccelPosition::Left => "Left side",
        AccelPosition::Right => "Right side",
        AccelPosition::NoseDown => "Nose down",
        AccelPosition::NoseUp => "Nose up",
        AccelPosition::Back => "Upside down",
    }
}

fn how(p: AccelPosition) -> &'static str {
    match p {
        AccelPosition::Level => "Put the vehicle level on a flat surface, the right way up.",
        AccelPosition::Left => "Put the vehicle on its LEFT side (left wing / arms down).",
        AccelPosition::Right => "Put the vehicle on its RIGHT side (right wing / arms down).",
        AccelPosition::NoseDown => "Stand the vehicle on its nose (nose pointing straight down).",
        AccelPosition::NoseUp => "Stand the vehicle on its tail (nose pointing straight up).",
        AccelPosition::Back => "Turn the vehicle upside down (on its back).",
    }
}

/// Whether roll / pitch (degrees, ArduPilot: roll + = right side down, pitch + = nose up) look
/// like `p`. Near nose up / down roll means nothing (gimbal lock), so only pitch is checked.
fn in_position(p: AccelPosition, roll: f32, pitch: f32) -> bool {
    let near = |a: f32, b: f32| ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs() < TOLERANCE;
    match p {
        AccelPosition::Level => near(roll, 0.0) && near(pitch, 0.0),
        AccelPosition::Left => near(roll, -90.0) && near(pitch, 0.0),
        AccelPosition::Right => near(roll, 90.0) && near(pitch, 0.0),
        AccelPosition::NoseDown => pitch < TOLERANCE - 90.0,
        AccelPosition::NoseUp => pitch > 90.0 - TOLERANCE,
        AccelPosition::Back => near(roll, 180.0) && near(pitch, 0.0),
    }
}

/// The attitude lately: when, roll, pitch.
#[derive(Default)]
struct Held(Vec<(Instant, f32, f32)>);

impl Held {
    fn add(&mut self, now: Instant, roll: f32, pitch: f32) {
        self.0.retain(|s| now - s.0 <= HOLD);
        self.0.push((now, roll, pitch));
    }

    /// Still for the whole time: the samples cover it and stay together.
    fn still(&self, now: Instant) -> bool {
        let last: Vec<_> = self.0.iter().filter(|s| now - s.0 <= HOLD).collect();
        let span = |of: fn(&(Instant, f32, f32)) -> f32| {
            let (lo, hi) = last.iter().fold((f32::MAX, f32::MIN), |(lo, hi), s| (lo.min(of(s)), hi.max(of(s))));
            hi - lo
        };
        last.first().is_some_and(|s| now - s.0 >= HOLD.mul_f32(0.8)) && span(|s| s.1) < STILL && span(|s| s.2) < STILL
    }
}

#[derive(Default)]
pub struct Accel {
    run: Runner,
    /// The first command: the messages from then on are shown.
    since: Option<Instant>,
    held: Held,
    /// The telemetry `held` last took.
    version: u64,
    /// "Done" was sent by itself for this position: once each time it is asked for.
    sent: Option<AccelPosition>,
    /// Vehicles whose success was noted as needing a restart: their state still says so after it.
    noted: BTreeSet<u8>,
}

impl Accel {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, _ctx: &Context, cx: &Cx<'_>) {
        let Some(v) = live(cx) else { return };
        // ArduPilot won't arm after the six-position calibration until it has restarted (the
        // one-position, level, gyro and barometer ones need no restart).
        if v.accel_cal != Some(AccelCalStep::Success) {
            self.noted.remove(&v.sysid);
        } else if self.noted.insert(v.sysid) {
            cx.params.note_reboot(v.sysid, "Accelerometer calibration");
        }
    }

    fn start(&mut self, cx: &Cx<'_>, command: SetupCommand, label: &str) {
        let Some(v) = cx.vehicle else { return };
        self.since.get_or_insert_with(Instant::now);
        self.run.run(cx.params, v.sysid, command, label, |_| {});
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if kit::px4_note(ui, cx, "Accelerometer calibration") {
            return;
        }
        wide(ui);
        let step = live(cx).and_then(|v| v.accel_cal);
        let running = step.is_some_and(|s| !matches!(s, AccelCalStep::Success | AccelCalStep::Failed));
        let blocked = kit::blocked(cx);
        kit::toolbar(ui, cx, "accelerometers", |ui| self.run.ui(ui));
        self.run.banner(ui, cx);

        let mut auto = AUTO.get();
        let beside = |ui: &mut Ui| {
            let hint = "Send \"done\" by itself once the vehicle has been in the asked position and still for 2 s";
            if ui
                .checkbox(&mut auto, "Continue by itself when in position and still")
                .on_hover_text(hint)
                .changed()
            {
                AUTO.set(&auto);
            }
        };
        kit::section_with(ui, "Accelerometer calibration (6 positions)", beside, |ui| {
            kit::help(
                ui,
                "Calibrates every accelerometer: the autopilot asks for six positions in turn. Hold the vehicle still in each one, then click Done (or let it continue by itself). Do this with the autopilot mounted in the vehicle.",
            );
            if let Some(step) = step {
                self.steps(ui, cx, step);
            }
            if running {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("ArduPilot waits for each position as long as it takes, and can't be stopped: to abandon the calibration, reboot the autopilot.");
                    wrap(ui, 150.0);
                    self.run.reboot_button(ui, cx);
                });
            }
            let why = blocked.or((running || self.run.is_busy()).then_some(""));
            ui.horizontal_wrapped(|ui| {
                let again = matches!(step, Some(AccelCalStep::Success | AccelCalStep::Failed));
                let text = if again { "Calibrate again" } else { "Calibrate Accel" };
                if button(ui, text, Look::Primary, why, "Start the six-position calibration") {
                    self.start(cx, SetupCommand::AccelFull, "Calibrate accelerometers");
                }
                let t = theme::of(ui.ctx());
                for i in status::imus(&|n| cx.p.get(n)) {
                    let (text, color) = if i.calibrated { ("calibrated", t.accent) } else { ("not calibrated", t.warn) };
                    let [x, y, z] = i.offsets;
                    kit::chip(ui, &format!("IMU {}: {text}", i.n), Some(color)).on_hover_text(format!("Offsets {x:.3}, {y:.3}, {z:.3}"));
                }
            });
        });

        let why = blocked.or((running || self.run.is_busy()).then_some(""));
        kit::section(ui, "Level (board orientation)", |ui| {
            kit::help(
                ui,
                "Sets the attitude the autopilot calls level (AHRS_TRIM). Put the vehicle as it flies level (a plane at its cruise angle of attack, a multicopter flat), hold it still, then click.",
            );
            ui.horizontal_wrapped(|ui| {
                if button(ui, "Calibrate Level", Look::Plain, why, "Take the attitude now as level") {
                    self.start(cx, SetupCommand::Level, "Calibrate level");
                }
                Field::new("AHRS_TRIM_X").label("Trim roll").ui(ui, cx.params, cx.p);
                Field::new("AHRS_TRIM_Y").label("Trim pitch").ui(ui, cx.params, cx.p);
                if let Some(v) = live(cx) {
                    ui.weak(format!("Now: roll {:.1}°, pitch {:.1}°", v.roll, v.pitch));
                }
            });
        });

        kit::section(ui, "Other sensors", |ui| {
            for (text, command, label, hint, help) in OTHERS {
                if button(ui, text, Look::Plain, why, hint) {
                    self.start(cx, command, label);
                }
                kit::help(ui, help);
            }
        });
        if let Some(since) = self.since {
            kit::messages(ui, cx, since);
        }
    }

    /// Where the six-position calibration is: the positions done, the one asked for (picture,
    /// live check, Done), or the result.
    fn steps(&mut self, ui: &mut Ui, cx: &Cx<'_>, step: AccelCalStep) {
        let t = theme::of(ui.ctx());
        let Some(v) = live(cx) else { return };
        let current = match step {
            AccelCalStep::Place { position } | AccelCalStep::Sampling { position } => Some(position),
            _ => None,
        };
        let now = Instant::now();
        let version = cx.snapshot.map_or(0, |s| s.version);
        if version != self.version {
            self.version = version;
            self.held.add(now, v.roll, v.pitch);
        }
        let matched = current.is_some_and(|p| in_position(p, v.roll, v.pitch));
        let still = self.held.still(now);

        let index = current.and_then(|c| AccelPosition::ALL.iter().position(|p| *p == c));
        let done = if step == AccelCalStep::Success { 6 } else { index.unwrap_or(0) };
        ui.horizontal_wrapped(|ui| {
            for (i, p) in AccelPosition::ALL.into_iter().enumerate() {
                let (border, text, fill) = if i < done {
                    (t.accent_dim, t.accent, Color32::TRANSPARENT)
                } else if Some(i) == index {
                    (t.warn, t.text, t.warn.gamma_multiply(0.1))
                } else {
                    (t.border, t.text_muted, Color32::TRANSPARENT)
                };
                let (r, _) = ui.allocate_exact_size(vec2(90.0, 62.0), Sense::hover());
                let line = Stroke::new(1.0, border);
                ui.painter().rect(r, 4.0, fill, line, egui::StrokeKind::Inside);
                picture(
                    ui.painter(),
                    Rect::from_min_size(pos2(r.center().x - 22.0, r.top() + 4.0), vec2(44.0, 35.2)),
                    p,
                    false,
                    &t,
                );
                let at = pos2(r.center().x, r.bottom() - 4.0);
                ui.painter().text(at, Align2::CENTER_BOTTOM, label(p), theme::semibold(11.0), text);
            }
        });
        ui.add_space(4.0);
        let mut send = None;
        let frame = egui::Frame::new().fill(t.bg_input).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
        frame.inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(p) = current else {
                let (text, color) = match step {
                    AccelCalStep::Success => ("✓ Accelerometer calibration successful.", t.accent),
                    AccelCalStep::Failed => (
                        "✗ Calibration failed: see the messages below, then try again (hold the vehicle still in each position).",
                        t.danger_text,
                    ),
                    _ => ("Starting… waiting for the autopilot to ask for the first position.", t.text_muted),
                };
                ui.colored_label(color, text);
                return;
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (r, _) = ui.allocate_exact_size(vec2(150.0, 120.0), Sense::hover());
                picture(ui.painter(), r, p, matched, &t);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.label(RichText::new(format!("{} / 6: {}", index.unwrap_or(0) + 1, label(p))).font(theme::bold(16.0)));
                    ui.label(how(p));
                    if matches!(step, AccelCalStep::Sampling { .. }) {
                        ui.colored_label(t.warn, "Hold still: the autopilot is measuring…");
                        return;
                    }
                    ui.horizontal(|ui| {
                        let (color, text) = match (matched, still) {
                            (true, true) => (t.accent, "✓ In position and still"),
                            (true, false) => (t.accent, "✓ In position: hold it still"),
                            _ => (t.warn, "Not in this position yet"),
                        };
                        let hint = "From the vehicle's attitude estimate: a guide, the autopilot checks for itself";
                        ui.colored_label(color, text).on_hover_text(hint);
                        ui.weak(format!("(roll {:.0}°, pitch {:.0}°)", v.roll, v.pitch));
                    });
                    let text = format!("Done: vehicle is {}", label(p).to_lowercase());
                    if button(ui, &text, Look::Primary, self.run.is_busy().then_some(""), "") {
                        send = Some(p);
                    }
                    if AUTO.get() {
                        ui.weak("Continues by itself once in position and still for 2 s.");
                    }
                });
            });
        });
        ui.add_space(4.0);
        match step {
            AccelCalStep::Place { position } if AUTO.get() && matched && still && !self.run.is_busy() && self.sent != Some(position) => {
                self.sent = Some(position);
                send = Some(position);
            }
            AccelCalStep::Place { .. } => {}
            _ => self.sent = None,
        }
        if let Some(position) = send {
            self.start(cx, SetupCommand::AccelPosition { position }, &format!("{} done", label(position)));
        }
    }
}

/// Button, command, what it is called, hint, explanation.
const OTHERS: [(&str, SetupCommand, &str, &str, &str); 3] = [
    (
        "Simple Accel Cal",
        SetupCommand::AccelSimple,
        "Simple accel calibration",
        "One position only: for vehicles too large to turn over",
        "For vehicles too large to turn over: the vehicle level, one position only (less accurate).",
    ),
    (
        "Calibrate Gyros",
        SetupCommand::Gyro,
        "Calibrate gyros",
        "Measure the gyro offsets: keep the vehicle still",
        "Keep the vehicle perfectly still. ArduPilot also does this at every boot (INS_GYR_CAL).",
    ),
    (
        "Calibrate Baro",
        SetupCommand::Baro,
        "Calibrate barometer",
        "Take the air pressure now as the ground's",
        "Resets the barometer's ground pressure (altitude 0 here). Shade the board from wind and sun.",
    ),
];

/// The vehicle in a calibration position: from behind for level / sides / back, from its left for
/// nose up / down. The top is marked in the accent color, the nose with an arrow.
fn picture(painter: &Painter, r: Rect, p: AccelPosition, matched: bool, t: &Theme) {
    use AccelPosition::{Back, Left, Level, NoseDown, NoseUp, Right};
    let angle: f32 = match p {
        Level => 0.0,
        Left | NoseUp => -90.0,
        Right | NoseDown => 90.0,
        Back => 180.0,
    };
    // Turned about a point that keeps it in the frame, resting near the ground line. Drawn 100 by 80.
    let (cx, cy) = match p {
        Back => (50.0, 61.0),
        Level => (50.0, 56.0),
        _ => (50.0, 40.0),
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    let k = r.width() / 100.0;
    let flat = |x: f32, y: f32| pos2(r.left() + x * k, r.top() + y * k);
    let turned = |x: f32, y: f32| flat(cx + (x - cx) * cos - (y - cy) * sin, cy + (x - cx) * sin + (y - cy) * cos);
    let shape = |points: &[(f32, f32)], fill, line| {
        let points = points.iter().map(|(x, y)| turned(*x, *y)).collect();
        painter.add(Shape::convex_polygon(points, fill, line));
    };
    let slab = |x: f32, y: f32, w: f32, h: f32, fill, line| shape(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], fill, line);
    let edge = Stroke::new(1.5 * k.max(0.6), if matched { t.accent } else { t.text });
    painter.line_segment([flat(5.0, 76.0), flat(95.0, 76.0)], Stroke::new(1.5 * k.max(0.6), t.text_muted));
    if matches!(p, NoseDown | NoseUp) {
        // From the left: nose on the right.
        slab(22.0, 40.0, 52.0, 12.0, t.bg_raised, edge);
        slab(22.0, 40.0, 52.0, 3.0, t.accent, Stroke::NONE);
        shape(&[(74.0, 40.0), (86.0, 46.0), (74.0, 52.0)], t.warn, Stroke::NONE);
        return;
    }
    // From behind: arms / wings left and right, top up.
    slab(15.0, 52.0, 70.0, 8.0, t.bg_raised, edge);
    slab(40.0, 46.0, 20.0, 14.0, t.bg_raised, edge);
    slab(40.0, 46.0, 20.0, 3.0, t.accent, Stroke::NONE);
    for (x, side) in [(23.0, "L"), (77.0, "R")] {
        painter.text(turned(x, 67.0), Align2::CENTER_CENTER, side, FontId::proportional(10.0 * k), t.text_muted);
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::Bench;
    use super::super::{Page, fake_vehicle::World};
    use super::*;

    #[test]
    fn positions_from_the_attitude() {
        use AccelPosition::*;
        let at = [
            (Level, 5.0, -8.0),
            (Left, -85.0, 3.0),
            (Right, 100.0, 0.0),
            (NoseDown, 40.0, -80.0),
            (NoseUp, -120.0, 75.0),
            (Back, -175.0, 4.0),
        ];
        for (p, roll, pitch) in at {
            let is: Vec<_> = AccelPosition::ALL.into_iter().filter(|p| in_position(*p, roll, pitch)).collect();
            assert_eq!(is, [p]);
        }
    }

    #[test]
    fn still_needs_the_whole_time() {
        let now = Instant::now() + Duration::from_secs(60);
        let ago = |ms| now - Duration::from_millis(ms);
        let of = |s: &[(u64, f32)]| Held(s.iter().map(|(ms, roll)| (ago(*ms), *roll, 0.0)).collect()).still(now);
        assert!(of(&[(1900, 0.0), (900, 2.0), (0, 1.0)]));
        assert!(!of(&[(900, 0.0), (0, 0.0)]), "too short");
        assert!(!of(&[(1900, 0.0), (900, 4.0), (0, 0.0)]), "moved");
        assert!(!of(&[]));
    }

    #[test]
    fn calibrates_in_six_steps_and_asks_for_a_restart() {
        let mut b = Bench::new(true, "AHRS_TRIM_X 0.0\nESC_CALIBRATION 0");
        b.open(Page::Accel);
        b.click("Calibrate Accel");
        for (n, p) in AccelPosition::ALL.into_iter().enumerate() {
            b.until(|b| b.shows(&format!("{} / 6: {}", n + 1, label(p))));
            // Never on by itself unless asked to.
            b.click(&format!("Done: vehicle is {}", label(p).to_lowercase()));
        }
        b.until(|b| b.shows("✓ Accelerometer calibration successful."));
        b.until(|b| b.shows("Accelerometer calibration takes effect after the autopilot restarts."));
        assert!(b.shows("⟳ Reboot autopilot"));
    }

    #[test]
    fn nothing_starts_while_armed() {
        let mut b = Bench::new(true, "AHRS_TRIM_X 0.0");
        b.world(|w: &mut World| w.armed = true);
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        b.open(Page::Accel);
        for x in ["Calibrate Accel", "Calibrate Level", "Simple Accel Cal", "Calibrate Gyros", "Calibrate Baro"] {
            b.click(x);
        }
        b.wait(200);
        assert_eq!(b.commands(), []);
    }
}
