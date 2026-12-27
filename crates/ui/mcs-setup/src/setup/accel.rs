//! VEHICLE > Accelerometer (src/vehicle/AccelCalibration.tsx, accelCal.ts): the six-position
//! calibration the autopilot drives, with a picture of each position and a live check that the
//! vehicle is in it; board level, the one-position calibration, gyros and barometer.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use egui::{self, Align2, Color32, Context, FontId, Margin, Painter, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use mcs_vehicle::calibration::{AccelCalStep, AccelPosition, SetupCommand};

use super::kit::{Look, button, live, wide, wrap};
use crate::vehicle::kit::{self, Field, Runner};
use crate::vehicle::status;
use mcs_pages::setup_screen::Cx;
use mcs_platform::settings::Key;
use mcs_ui::theme::{self, Theme};

const AUTO: Key<bool> = Key::new("setup.accel.autoContinue", || false);

/// How far from the ideal attitude (degrees) still counts as "in position". The autopilot only
/// needs the vehicle roughly there and still.
const TOLERANCE: f32 = 30.0;
/// Held still: tilted less than this (degrees) for [`HOLD`].
const STILL: f32 = 3.0;
const HOLD: Duration = Duration::from_millis(2000);
/// Without a new attitude for longer than this, nobody knows whether it is still. A slow link
/// (one a second) may lose a message.
const SILENT: Duration = Duration::from_millis(2500);

fn label(p: AccelPosition) -> &'static str {
    match p {
        AccelPosition::Level => tr!("accelerometer calibration position" => "Level"),
        AccelPosition::Left => tr!("Left side"),
        AccelPosition::Right => tr!("Right side"),
        AccelPosition::NoseDown => tr!("Nose down"),
        AccelPosition::NoseUp => tr!("Nose up"),
        AccelPosition::Back => tr!("Upside down"),
    }
}

fn how(p: AccelPosition) -> &'static str {
    match p {
        AccelPosition::Level => tr!("Put the vehicle level on a flat surface, the right way up."),
        AccelPosition::Left => tr!("Put the vehicle on its LEFT side (left wing / arms down)."),
        AccelPosition::Right => tr!("Put the vehicle on its RIGHT side (right wing / arms down)."),
        AccelPosition::NoseDown => tr!("Stand the vehicle on its nose (nose pointing straight down)."),
        AccelPosition::NoseUp => tr!("Stand the vehicle on its tail (nose pointing straight up)."),
        AccelPosition::Back => tr!("Turn the vehicle upside down (on its back)."),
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

/// Which way is down, seen from the vehicle, for a roll and pitch in degrees. Unlike the two
/// angles it doesn't jump: not where roll goes from 180 to -180 (upside down), nor where roll
/// means nothing (nose up / down).
fn down(roll: f32, pitch: f32) -> [f32; 3] {
    let ((sr, cr), (sp, cp)) = (roll.to_radians().sin_cos(), pitch.to_radians().sin_cos());
    [-sp, sr * cp, cr * cp]
}

/// The attitude lately, as the messages brought it: the vehicle, and for each when it arrived
/// and [`down`].
#[derive(Default)]
struct Held {
    sysid: u8,
    samples: Vec<(Instant, [f32; 3])>,
}

impl Held {
    /// The attitude that arrived at `at`; the same one again changes nothing.
    fn add(&mut self, sysid: u8, at: Instant, roll: f32, pitch: f32) {
        let last = self.samples.last().map(|s| s.0);
        if self.sysid == sysid && last == Some(at) {
            return;
        }
        // Another vehicle, or nothing known of the time between: from the start.
        if self.sysid != sysid || last.is_some_and(|last| at - last > SILENT) {
            self.samples.clear();
        }
        self.sysid = sysid;
        self.samples.push((at, down(roll, pitch)));
        // One at least [`HOLD`] old stays, however far apart they arrive.
        while self.samples.get(1).is_some_and(|s| at - s.0 >= HOLD) {
            self.samples.remove(0);
        }
    }

    /// Still from the first message to the last, at least [`HOLD`] apart, and the last is recent.
    fn still(&self, now: Instant) -> bool {
        let (Some(first), Some(last)) = (self.samples.first(), self.samples.last()) else {
            return false;
        };
        let near = STILL.to_radians().cos();
        let together = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() > near;
        now - last.0 <= SILENT
            && last.0 - first.0 >= HOLD
            && self
                .samples
                .iter()
                .enumerate()
                .all(|(i, a)| self.samples.iter().skip(i + 1).all(|b| together(&a.1, &b.1)))
    }
}

#[derive(Default)]
pub struct Accel {
    run: Runner,
    /// The first command: the messages from then on are shown.
    since: Option<Instant>,
    held: Held,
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
            cx.params.note_reboot(v.sysid, tr!("Accelerometer calibration"));
        }
    }

    fn start(&mut self, cx: &Cx<'_>, command: SetupCommand, label: &str) {
        let Some(v) = cx.vehicle else { return };
        self.since.get_or_insert_with(Instant::now);
        self.run.run(cx.params, v.sysid, command, label, |_| {});
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Accelerometer calibration")) {
            return;
        }
        wide(ui);
        let step = live(cx).and_then(|v| v.accel_cal);
        let running = step.is_some_and(|s| !matches!(s, AccelCalStep::Success | AccelCalStep::Failed));
        let blocked = kit::blocked(cx);
        kit::toolbar(ui, cx, tr!("accelerometers"), |ui| self.run.ui(ui));
        self.run.banner(ui, cx);

        let mut auto = AUTO.get();
        let beside = |ui: &mut Ui| {
            let hint = tr!("Send \"done\" by itself once the vehicle has been in the asked position and still for 2 s");
            if ui
                .checkbox(&mut auto, tr!("Continue by itself when in position and still"))
                .on_hover_text(hint)
                .changed()
            {
                AUTO.set(&auto);
            }
        };
        kit::section_with(ui, tr!("Accelerometer calibration (6 positions)"), beside, |ui| {
            kit::help(
                ui,
                tr!(
                    "Calibrates every accelerometer: the autopilot asks for six positions in turn. Hold the vehicle still in each one, then click Done (or let it continue by itself). Do this with the autopilot mounted in the vehicle."
                ),
            );
            if let Some(step) = step {
                self.steps(ui, cx, step);
            }
            if running {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(tr!(
                        "ArduPilot waits for each position as long as it takes, and can't be stopped: to abandon the calibration, reboot the autopilot."
                    ));
                    wrap(ui, 150.0);
                    self.run.reboot_button(ui, cx);
                });
            }
            let why = blocked.or((running || self.run.is_busy()).then_some(""));
            ui.horizontal_wrapped(|ui| {
                let again = matches!(step, Some(AccelCalStep::Success | AccelCalStep::Failed));
                let text = if again { tr!("Calibrate again") } else { tr!("Calibrate Accel") };
                if button(ui, text, Look::Primary, why, tr!("Start the six-position calibration")) {
                    self.start(cx, SetupCommand::AccelFull, tr!("Calibrate accelerometers"));
                }
                let t = theme::of(ui.ctx());
                for i in status::imus(&|n| cx.p.get(n)) {
                    let (text, color) = if i.calibrated {
                        (tr!("calibrated"), t.accent)
                    } else {
                        (tr!("not calibrated"), t.warn)
                    };
                    let [x, y, z] = i.offsets;
                    kit::chip(ui, &tr!("IMU {n}: {value}", n = i.n, value = text), Some(color))
                        .on_hover_text(tr!("Offsets {offsets}", offsets = format!("{x:.3}, {y:.3}, {z:.3}")));
                }
            });
        });

        let why = blocked.or((running || self.run.is_busy()).then_some(""));
        kit::section(ui, tr!("Level (board orientation)"), |ui| {
            kit::help(
                ui,
                tr!(
                    "Sets the attitude the autopilot calls level (AHRS_TRIM). Put the vehicle as it flies level (a plane at its cruise angle of attack, a multicopter flat), hold it still, then click."
                ),
            );
            ui.horizontal_wrapped(|ui| {
                if button(ui, tr!("Calibrate Level"), Look::Plain, why, tr!("Take the attitude now as level")) {
                    self.start(cx, SetupCommand::Level, tr!("Calibrate level"));
                }
                Field::new("AHRS_TRIM_X").label(tr!("Trim roll")).ui(ui, cx.params, cx.p);
                Field::new("AHRS_TRIM_Y").label(tr!("Trim pitch")).ui(ui, cx.params, cx.p);
                if let Some(v) = live(cx) {
                    ui.weak(tr!(
                        "Now: roll {roll}°, pitch {pitch}°",
                        roll = format!("{:.1}", v.roll),
                        pitch = format!("{:.1}", v.pitch)
                    ));
                }
            });
        });

        kit::section(ui, tr!("Other sensors"), |ui| {
            for (text, command, label, hint, help) in OTHERS {
                if button(ui, text.tr(), Look::Plain, why, hint.tr()) {
                    self.start(cx, command, label.tr());
                }
                kit::help(ui, help.tr());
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
        if let Some(at) = v.attitude_at() {
            self.held.add(v.sysid, at, v.roll, v.pitch);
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
                    AccelCalStep::Success => (tr!("✓ Accelerometer calibration successful."), t.accent),
                    AccelCalStep::Failed => (
                        tr!("✗ Calibration failed: see the messages below, then try again (hold the vehicle still in each position)."),
                        t.danger_text,
                    ),
                    _ => (tr!("Starting… waiting for the autopilot to ask for the first position."), t.text_muted),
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
                        ui.colored_label(t.warn, tr!("Hold still: the autopilot is measuring…"));
                        return;
                    }
                    ui.horizontal(|ui| {
                        let (color, text) = match (matched, still) {
                            (true, true) => (t.accent, tr!("✓ In position and still")),
                            (true, false) => (t.accent, tr!("✓ In position: hold it still")),
                            _ => (t.warn, tr!("Not in this position yet")),
                        };
                        let hint = tr!("From the vehicle's attitude estimate: a guide, the autopilot checks for itself");
                        ui.colored_label(color, text).on_hover_text(hint);
                        ui.weak(tr!(
                            "(roll {roll}°, pitch {pitch}°)",
                            roll = format!("{:.0}", v.roll),
                            pitch = format!("{:.0}", v.pitch)
                        ));
                    });
                    let text = tr!("Done: vehicle is {lower}", lower = label(p).to_lowercase());
                    if button(ui, &text, Look::Primary, self.run.is_busy().then_some(""), "") {
                        send = Some(p);
                    }
                    if AUTO.get() {
                        ui.weak(tr!("Continues by itself once in position and still for 2 s."));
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
            self.start(
                cx,
                SetupCommand::AccelPosition { position },
                &tr!("{position} done", position = label(position)),
            );
        }
    }
}

/// Button, command, what it is called, hint, explanation.
const OTHERS: [(Msg, SetupCommand, Msg, Msg, Msg); 3] = [
    (
        msg!("Simple Accel Cal"),
        SetupCommand::AccelSimple,
        msg!("Simple accel calibration"),
        msg!("One position only: for vehicles too large to turn over"),
        msg!("For vehicles too large to turn over: the vehicle level, one position only (less accurate)."),
    ),
    (
        msg!("Calibrate Gyros"),
        SetupCommand::Gyro,
        msg!("Calibrate gyros"),
        msg!("Measure the gyro offsets: keep the vehicle still"),
        msg!("Keep the vehicle perfectly still. ArduPilot also does this at every boot (INS_GYR_CAL)."),
    ),
    (
        msg!("Calibrate Baro"),
        SetupCommand::Baro,
        msg!("Calibrate barometer"),
        msg!("Take the air pressure now as the ground's"),
        msg!("Resets the barometer's ground pressure (altitude 0 here). Shade the board from wind and sun."),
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

    /// Attitudes (ms, roll, pitch) from one vehicle; still at `now` ms?
    fn still(samples: &[(u64, f32, f32)], now: u64) -> bool {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut held = Held::default();
        samples.iter().for_each(|(ms, roll, pitch)| held.add(1, at(*ms), *roll, *pitch));
        held.still(at(now))
    }

    #[test]
    fn still_needs_the_whole_time() {
        assert!(still(&[(0, 0.0, 0.0), (1000, 2.0, 0.0), (2000, 1.0, 0.0)], 2000));
        assert!(!still(&[(0, 0.0, 0.0), (1900, 0.0, 0.0)], 2100), "too short, and waiting adds nothing");
        assert!(!still(&[(0, 0.0, 0.0), (1000, 4.0, 0.0), (2000, 0.0, 0.0)], 2000), "rolled");
        assert!(!still(&[(0, 0.0, 0.0), (1000, 0.0, 4.0), (2000, 0.0, 0.0)], 2000), "pitched");
        assert!(
            still(&[(0, 9.0, 0.0), (1000, 0.0, 0.0), (2000, 0.0, 0.0), (3000, 0.0, 0.0)], 3000),
            "moved before"
        );
        assert!(!still(&[], 0));
    }

    #[test]
    fn slow_attitude_is_enough_and_none_is_not() {
        // One a second, a little late, one lost: still all along.
        let slow = [(0, 0.0, 0.0), (1100, 0.0, 0.0), (2050, 0.0, 0.0), (4200, 0.0, 0.0), (5100, 0.0, 0.0)];
        for now in (2050..7600).step_by(50) {
            let heard: Vec<_> = slow.into_iter().filter(|s| s.0 <= now).collect();
            assert!(still(&heard, now), "at {now} ms");
        }
        assert!(!still(&slow, 7700), "none for too long");
        assert!(!still(&[(0, 0.0, 0.0), (2000, 0.0, 0.0), (6000, 0.0, 0.0)], 6000), "unknown between");
        // The same message seen in many frames counts once; another vehicle's don't count.
        let now = Instant::now();
        let mut held = Held::default();
        (0..100).for_each(|_| held.add(1, now, 0.0, 0.0));
        assert_eq!(held.samples.len(), 1);
        held.add(2, now + HOLD, 0.0, 0.0);
        assert!(!held.still(now + HOLD));
    }

    #[test]
    fn still_where_roll_jumps() {
        assert!(still(&[(0, 179.8, 0.0), (1000, -179.9, 0.0), (2000, 179.9, 0.0)], 2000), "upside down");
        assert!(still(&[(0, 10.0, 89.5), (1000, -120.0, 89.6), (2000, 90.0, 89.5)], 2000), "nose up");
        assert!(!still(&[(0, 178.0, 0.0), (1000, -178.0, 0.0), (2000, 178.0, 0.0)], 2000), "4 degrees");
    }

    #[test]
    fn without_new_attitude_it_isnt_still() {
        let mut b = Bench::new(true, "AHRS_TRIM_X 0.0");
        b.open(Page::Accel);
        b.click("Calibrate Accel");
        b.until(|b| b.shows("✓ In position and still"));
        // Everything else goes on arriving.
        b.world(|w: &mut World| w.no_attitude = true);
        b.until(|b| b.shows("✓ In position: hold it still"));
        b.world(|w: &mut World| w.no_attitude = false);
        b.until(|b| b.shows("✓ In position and still"));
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
