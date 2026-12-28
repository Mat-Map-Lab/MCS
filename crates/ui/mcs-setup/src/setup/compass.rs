//! VEHICLE > Compass (src/vehicle/CompassCalibration.tsx, compass.ts): the compasses in priority
//! order, onboard calibration with each one's progress and result judged against the autopilot's
//! own limit, and the large-vehicle calibration from a known heading.

use mcs_ui::tr;
use std::time::Instant;

use egui::{self, Align2, Context, Margin, Rect, RichText, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use mcs_vehicle::calibration::{MagCal, MagCalStatus, SetupCommand};

use super::kit::{Look, button, live, wide};
use super::sensor_ids::describe_compass;
use crate::vehicle::kit::{self, Field, Runner};
use crate::vehicle::status::{self, Compass as Slot, LARGE_OFFSET};
use mcs_pages::setup_screen::Cx;
use mcs_platform::settings::Key;
use mcs_ui::theme::{self, Theme};

const AUTOSAVE: Key<bool> = Key::new("setup.compass.autosave", || true);

/// Earth's field is about 250-650 mG; outside this the compass or its surroundings look wrong.
const FIELD_OK: std::ops::RangeInclusive<f32> = 200.0..=800.0;

fn text(s: MagCalStatus) -> &'static str {
    match s {
        MagCalStatus::NotStarted => tr!("Not started"),
        MagCalStatus::WaitingToStart => tr!("Waiting to start"),
        MagCalStatus::RunningStepOne => tr!("Collecting (step 1)"),
        MagCalStatus::RunningStepTwo => tr!("Collecting (step 2)"),
        MagCalStatus::Success => tr!("Done"),
        MagCalStatus::Failed => tr!("compass calibration status" => "Failed"),
        MagCalStatus::FailedOrientation => tr!("Failed: orientation (COMPASS_ORIENT looks wrong)"),
        MagCalStatus::FailedRadius => tr!("Failed: field strength far from expected here"),
        MagCalStatus::FailedOffsets => tr!("Failed: offsets too large (interference)"),
        MagCalStatus::FailedDiagScaling => tr!("Failed: scaling out of range"),
        MagCalStatus::FailedResidualsHigh => tr!("Failed: fit too poor (interference, or not turned enough)"),
    }
}

fn is_running(s: MagCalStatus) -> bool {
    use MagCalStatus::{RunningStepOne, RunningStepTwo, WaitingToStart};
    matches!(s, WaitingToStart | RunningStepOne | RunningStepTwo)
}

fn is_failed(s: MagCalStatus) -> bool {
    !is_running(s) && !matches!(s, MagCalStatus::NotStarted | MagCalStatus::Success)
}

/// The autopilot saved every result itself.
fn all_saved(cals: &[MagCal]) -> bool {
    let saved = |c: &MagCal| c.status == MagCalStatus::Success && c.report.is_some_and(|r| r.autosaved);
    !cals.is_empty() && cals.iter().all(saved)
}

/// Compasses found at boot that have no priority slot (ArduPilot uses three at most).
fn unused(get: status::Get, slots: &[Slot]) -> Vec<u32> {
    if get("COMPASS_PRIO1_ID").is_none() {
        return Vec::new();
    }
    let mut ids = status::compass_ids(get);
    ids.retain(|id| slots.iter().all(|s| s.dev_id != *id));
    ids
}

/// A true heading, 0 to 359.99°.
fn heading(text: &str) -> Option<f32> {
    let v: f32 = text.trim().replace(',', ".").parse().ok()?;
    (0.0..360.0).contains(&v).then_some(v)
}

#[derive(Default)]
pub struct Compass {
    run: Runner,
    since: Option<Instant>,
    heading: String,
    /// The vehicle whose saved results were noted as needing a restart.
    noted: Option<u8>,
}

impl Compass {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, _ctx: &Context, cx: &Cx<'_>) {
        // The autopilot loads new offsets when it starts.
        let saved = live(cx).filter(|v| all_saved(&v.mag_cal)).map(|v| v.sysid);
        if saved != self.noted {
            self.noted = saved;
            if let Some(sysid) = saved {
                cx.params.note_reboot(sysid, tr!("Compass calibration"));
            }
        }
    }

    fn start(&mut self, cx: &Cx<'_>, command: SetupCommand, label: &str) {
        let Some(sysid) = cx.vehicle.map(|v| v.sysid) else { return };
        self.since.get_or_insert_with(Instant::now);
        let restart = matches!(command, SetupCommand::CompassAccept | SetupCommand::CompassFromHeading { .. });
        let params = cx.params.clone();
        self.run.run(cx.params, sysid, command, label, move |answer| {
            if restart && answer.is_ok() {
                params.note_reboot(sysid, tr!("Compass calibration"));
            }
        });
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Compass calibration")) {
            return;
        }
        wide(ui);
        let t = theme::of(ui.ctx());
        let get = |n: &str| cx.p.value(n);
        let slots = status::compasses(&get);
        let v = live(cx);
        let cals: &[MagCal] = v.map_or(&[], |v| &v.mag_cal);
        let running = cals.iter().any(|c| is_running(c.status));
        let blocked = kit::blocked(cx);
        let busy = self.run.is_busy();

        kit::toolbar(ui, cx, tr!("compasses"), |ui| self.run.ui(ui));
        self.run.banner(ui, cx);

        let enable = |ui: &mut Ui| {
            Field::new("COMPASS_ENABLE")
                .label(tr!("COMPASS_ENABLE field: compasses on or off" => "Compasses"))
                .ui(ui, cx.params, cx.p)
        };
        kit::section_with(ui, tr!("Compasses (in priority order)"), enable, |ui| {
            if slots.is_empty() {
                ui.weak(if cx.p.list.params.is_empty() {
                    tr!("Read the parameters to see the compasses.")
                } else {
                    tr!("No compass in the parameter list.")
                });
            } else {
                egui::ScrollArea::horizontal().show(ui, |ui| table(ui, cx, &slots, &t));
            }
            let more: Vec<_> = unused(&get, &slots).into_iter().map(describe_compass).collect();
            if !more.is_empty() {
                kit::help(
                    ui,
                    &tr!(
                        "Also found, not used (ArduPilot uses three): {unusedList}. Move one up by changing the priorities in VEHICLE › Full Parameter Tree (COMPASS_PRIOn_ID).",
                        unusedList = more.join("; ")
                    ),
                );
            }
        });

        let beside = |ui: &mut Ui| {
            Field::new("COMPASS_CAL_FIT")
                .label(tr!("compass calibration fitness limit field" => "Fitness"))
                .ui(ui, cx.params, cx.p);
            Field::new("COMPASS_AUTO_ROT").label(tr!("Fix orientation")).ui(ui, cx.params, cx.p);
        };
        kit::section_with(ui, tr!("Onboard calibration"), beside, |ui| {
            kit::help(
                ui,
                tr!(
                    "Start, then turn the vehicle slowly through every orientation (each side down, nose up and down, round and round) until each bar is full. Away from metal, cars and power lines. The autopilot judges the result."
                ),
            );
            ui.horizontal_wrapped(|ui| {
                let mut autosave = AUTOSAVE.get();
                let hint = tr!("Start calibrating every compass");
                if button(
                    ui,
                    tr!("button: start compass calibration" => "Start"),
                    Look::Primary,
                    blocked.or((running || busy).then_some(hint)),
                    hint,
                ) {
                    let command = SetupCommand::CompassStart {
                        autosave,
                        retry: true,
                        delay: 0,
                    };
                    self.start(cx, command, tr!("Start compass calibration"));
                }
                let unsaved = |c: &MagCal| c.status == MagCalStatus::Success && c.report.is_some_and(|r| !r.autosaved);
                let waits = !running && cals.iter().any(unsaved);
                let why = if waits {
                    busy.then_some(tr!("Save the result"))
                } else {
                    Some(tr!("After a successful calibration that wasn't saved by itself"))
                };
                if button(
                    ui,
                    tr!("button: accept compass calibration result" => "Accept"),
                    Look::Primary,
                    why,
                    tr!("Save the result"),
                ) {
                    self.start(cx, SetupCommand::CompassAccept, tr!("accept compass calibration result" => "Accept"));
                }
                if button(ui, tr!("Cancel"), Look::Plain, (!running || busy).then_some(""), "") {
                    self.start(cx, SetupCommand::CompassCancel, tr!("Cancel calibration"));
                }
                let r = ui.checkbox(&mut autosave, tr!("Save automatically when done"));
                if r.on_hover_text(tr!("Save a successful result without Accept")).changed() {
                    AUTOSAVE.set(&autosave);
                }
            });
            if !cals.is_empty() {
                ui.add_space(4.0);
                let columns = ((ui.available_width() / 330.0) as usize).clamp(1, 3);
                for row in cals.chunks(columns) {
                    ui.columns(columns, |ui| {
                        for (ui, c) in ui.iter_mut().zip(row) {
                            let slot = slots.iter().find(|s| s.n == c.compass + 1);
                            calibration(ui, cx, c, slot, &t);
                        }
                    });
                }
            }
        });

        kit::section(ui, tr!("Large vehicle calibration (from a known heading)"), |ui| {
            kit::help(
                ui,
                tr!(
                    "For vehicles too large to turn: point the vehicle at a known true heading (not magnetic), enter it and click. Uses the field expected at the GPS position, so it needs a 3D fix. Less thorough than turning the vehicle."
                ),
            );
            ui.horizontal_wrapped(|ui| {
                let to = heading(&self.heading);
                ui.colored_label(t.text_muted, tr!("True heading"));
                ui.scope(|ui| {
                    if to.is_none() && !self.heading.is_empty() {
                        let line = Stroke::new(1.0, t.danger);
                        let w = &mut ui.visuals_mut().widgets;
                        (w.inactive.bg_stroke, w.hovered.bg_stroke) = (line, line);
                    }
                    ui.add(TextEdit::singleline(&mut self.heading).hint_text("0-359").desired_width(64.0));
                });
                ui.weak("°");
                let fix = v.is_some_and(|v| v.gps_fix >= 3);
                let hint = tr!("Calibrate every compass from this heading");
                let why = blocked
                    .or((!fix).then_some(tr!("Needs a 3D GPS fix")))
                    .or(to.is_none().then_some(tr!("Enter the heading, 0 to 359°")))
                    .or((running || busy).then_some(hint));
                if button(ui, tr!("Calibrate from heading"), Look::Plain, why, hint)
                    && let Some(heading) = to
                {
                    self.start(cx, SetupCommand::CompassFromHeading { heading }, tr!("Large vehicle calibration"));
                }
                if let Some(v) = v {
                    let mut text = tr!("Compass heading now: {heading}°", heading = format!("{:.0}", v.heading));
                    if !fix {
                        text = format!("{text} · {}", tr!("no 3D fix"));
                    }
                    ui.weak(text);
                }
            });
        });
        if let Some(since) = self.since {
            kit::messages(ui, cx, since);
        }
    }
}

fn table(ui: &mut Ui, cx: &Cx<'_>, slots: &[Slot], t: &Theme) {
    let grid = egui::Grid::new("compasses")
        .num_columns(8)
        .spacing(vec2(16.0, 6.0))
        .min_col_width(18.0)
        .striped(true);
    grid.show(ui, |ui| {
        let head = |ui: &mut Ui, text: &str, hint: &str| {
            let r = ui.label(RichText::new(text).font(theme::semibold(12.0)).color(t.text_muted));
            if !hint.is_empty() {
                r.on_hover_text(hint);
            }
        };
        head(ui, "#", "");
        head(ui, tr!("compass table column: priority order" => "Order"), "");
        head(ui, tr!("Compass"), "");
        head(
            ui,
            tr!("compass table column: use for navigation" => "Use"),
            tr!("Use this compass for navigation"),
        );
        head(
            ui,
            tr!("compass table column: external compass" => "External"),
            tr!("Mounted outside the autopilot (e.g. in the GPS module)"),
        );
        head(ui, tr!("Orientation"), "");
        head(ui, tr!("Field now"), tr!("Field strength now (Earth's field: about 250-650 mG)"));
        head(ui, tr!("Offsets"), tr!("Calibration offsets (COMPASS_OFS*), milligauss"));
        ui.end_row();
        for (i, c) in slots.iter().enumerate() {
            row(ui, cx, slots, i, c, t);
            ui.end_row();
        }
    });
}

fn row(ui: &mut Ui, cx: &Cx<'_>, slots: &[Slot], i: usize, c: &Slot, t: &Theme) {
    ui.label(RichText::new(c.n.to_string()).font(theme::bold(t.font_size)));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let can = cx.p.editable() && c.priority.is_some();
        let up = i.checked_sub(1).and_then(|i| slots.get(i));
        for (mark, other, hint) in [
            ("▲", up, tr!("Higher priority (reboot to apply)")),
            ("▼", slots.get(i + 1), tr!("Lower priority (reboot to apply)")),
        ] {
            let b = ui.add_enabled(can && other.is_some(), egui::Button::new(mark).min_size(vec2(22.0, 22.0)));
            if b.on_hover_text(hint).clicked()
                && let Some(other) = other
            {
                swap(cx, c, other);
            }
        }
    });
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // A grid gives a column its heading's width: the name would wrap in it.
        ui.add(egui::Label::new(describe_compass(c.dev_id)).extend());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("id {id}", id = c.dev_id)).size(11.0).color(t.text_muted));
            if c.detected == Some(false) {
                ui.label(RichText::new(format!("· {}", tr!("not found at the last boot"))).size(11.0).color(t.warn));
            }
        });
    });
    check(ui, cx, &c.used);
    check(ui, cx, &c.external);
    Field::new(&c.orientation).ui(ui, cx.params, cx.p);

    let field = live(cx).and_then(|v| v.mag_field.get(usize::from(c.n) - 1).copied()).unwrap_or(0.0) * 1e7;
    if field <= 0.0 {
        ui.weak("–");
    } else if FIELD_OK.contains(&field) {
        ui.label(format!("{field:.0} mG"));
    } else {
        ui.colored_label(t.warn, format!("{field:.0} mG"))
            .on_hover_text(tr!("Unusual for Earth's field: interference, or a compass problem"));
    }
    let [Some(x), Some(y), Some(z)] = c.offsets.each_ref().map(|n| cx.p.value(n)) else {
        ui.label("–");
        return;
    };
    let text = format!("{x:.0}, {y:.0}, {z:.0}");
    if [x, y, z] == [0.0; 3] {
        ui.weak(tr!("not calibrated")).on_hover_text(tr!("Not calibrated"));
    } else if [x, y, z].iter().any(|v| v.abs() > LARGE_OFFSET) {
        let hint = tr!("Above 600 mG: metal, magnets or current-carrying wires near this compass?");
        ui.colored_label(t.warn, text).on_hover_text(hint);
    } else {
        ui.label(text);
    }
}

/// Swap two compasses' priorities; the second is written only if the first was.
fn swap(cx: &Cx<'_>, a: &Slot, b: &Slot) {
    let (Some(pa), Some(pb)) = (a.priority.clone(), b.priority.clone()) else {
        return;
    };
    let (a, b) = (f64::from(a.dev_id), f64::from(b.dev_id));
    super::write_in_turn(cx, vec![(pa, b), (pb, a)]);
}

/// A 0 / 1 parameter as a check box, written straight away.
fn check(ui: &mut Ui, cx: &Cx<'_>, name: &str) {
    super::kit::param_check(ui, cx, name, name);
}

/// One compass's calibration: progress, the sphere sections covered, then the result.
fn calibration(ui: &mut Ui, cx: &Cx<'_>, c: &MagCal, slot: Option<&Slot>, t: &Theme) {
    let (done, failed) = (c.status == MagCalStatus::Success, is_failed(c.status));
    let (border, color) = match (done, failed) {
        (true, _) => (t.accent_dim, t.accent),
        (_, true) => (t.danger, t.danger_text),
        _ => (t.border, t.text),
    };
    let frame = egui::Frame::new().fill(t.bg_input).stroke(Stroke::new(1.0, border)).corner_radius(4.0);
    frame.inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr!("Compass {n}", n = c.compass + 1)).font(theme::bold(t.font_size)));
            if let Some(s) = slot {
                ui.weak(describe_compass(s.dev_id));
            }
            ui.colored_label(color, text(c.status));
            if c.attempt > 1 {
                ui.weak(tr!("attempt {attempt}", attempt = c.attempt));
            }
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 3.0, t.bg);
        p.rect_filled(r.with_max_x(r.left() + r.width() * f32::from(c.percent) / 100.0), 3.0, t.accent_dim);
        p.rect_stroke(r, 3.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        p.text(r.center(), Align2::CENTER_CENTER, format!("{} %", c.percent), theme::semibold(11.0), t.text);
        sections(ui, &c.sections, t);
        let Some(r) = &c.report else { return };
        ui.horizontal_wrapped(|ui| {
            // Against the autopilot's limit: good below half of it.
            let limit = cx.p.value("COMPASS_CAL_FIT").filter(|v| *v > 0.0).unwrap_or(16.0);
            let color = match f64::from(r.fitness) {
                f if f <= limit / 2.0 => t.accent,
                f if f <= limit => t.warn,
                _ => t.danger_text,
            };
            kit::chip(ui, &tr!("Fitness {fitness}", fitness = format!("{:.1}", r.fitness)), Some(color)).on_hover_text(tr!(
                "RMS of the fit, lower is better; the autopilot's limit is {limit} (COMPASS_CAL_FIT)",
                limit
            ));
            let [x, y, z] = r.offsets;
            let large = r.offsets.iter().any(|o| f64::from(o.abs()) > LARGE_OFFSET);
            ui.colored_label(
                if large { t.warn } else { t.text },
                tr!("Offsets {offsets}", offsets = format!("{x:.0}, {y:.0}, {z:.0}")),
            )
            .on_hover_text(tr!("New offsets (milligauss)"));
            if r.scale_factor > 0.0 {
                ui.weak(tr!("Scale {scale}", scale = format!("{:.2}", r.scale_factor)));
            }
            if r.old_orientation != r.new_orientation {
                let name = |n: u8| {
                    let known = cx.p.meta("COMPASS_ORIENT").and_then(|m| m.values.iter().find(|v| v.0 == f64::from(n)));
                    known.map_or_else(|| n.to_string(), |v| v.1.clone())
                };
                ui.colored_label(
                    t.warn,
                    tr!(
                        "Orientation {oldOrientation} → {newOrientation}",
                        oldOrientation = name(r.old_orientation),
                        newOrientation = name(r.new_orientation)
                    ),
                )
                .on_hover_text(tr!("Confidence {confidence}", confidence = format!("{:.1}", r.orientation_confidence)));
            }
            if done && r.autosaved {
                ui.colored_label(t.accent, tr!("Saved"));
            } else if done {
                ui.colored_label(t.warn, tr!("Not saved yet: Accept"));
            }
        });
    });
}

/// A square per section of the sphere around the vehicle, lit when it has samples.
fn sections(ui: &mut Ui, mask: &[u8], t: &Theme) {
    const ACROSS: usize = 20;
    const DOWN: usize = 4;
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), DOWN as f32 * 10.0 - 2.0), Sense::hover());
    let w = (r.width() + 2.0) / ACROSS as f32;
    let on = |i: usize| mask.get(i / 8).is_some_and(|b| b & 1 << (i % 8) != 0);
    for i in 0..ACROSS * DOWN {
        let at = pos2(r.left() + (i % ACROSS) as f32 * w, r.top() + (i / ACROSS) as f32 * 10.0);
        let color = if on(i) { t.accent } else { t.led_off };
        ui.painter().rect_filled(Rect::from_min_size(at, vec2(w - 2.0, 8.0)), 1.0, color);
    }
    let filled = (0..ACROSS * DOWN).filter(|i| on(*i)).count();
    response.on_hover_text(tr!(
        "Sphere sections with samples: {filled} / 80 (each square is one direction around the vehicle)",
        filled
    ));
}

#[cfg(test)]
mod tests {
    use super::super::Page;
    use super::super::bench::Bench;
    use super::*;
    use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;

    const TWO: &str = "COMPASS_ENABLE 1\nCOMPASS_PRIO1_ID 658945\nCOMPASS_PRIO2_ID 97539\nCOMPASS_DEV_ID 658945\nCOMPASS_DEV_ID2 97539\n\
        COMPASS_DEV_ID3 131874\nCOMPASS_USE 1\nCOMPASS_USE2 1\nCOMPASS_EXTERNAL 1\nCOMPASS_EXTERN2 0\nCOMPASS_ORIENT 0\nCOMPASS_ORIENT2 0\n\
        COMPASS_OFS_X 700.0\nCOMPASS_OFS_Y 1.0\nCOMPASS_OFS_Z 1.0\nCOMPASS_OFS2_X 0.0\nCOMPASS_OFS2_Y 0.0\nCOMPASS_OFS2_Z 0.0\nCOMPASS_CAL_FIT 16.0";

    #[test]
    fn headings() {
        assert_eq!(
            [heading("0"), heading(" 359,5 "), heading("360"), heading("-1"), heading("")],
            [Some(0.0), Some(359.5), None, None, None]
        );
    }

    #[test]
    fn accept_saves_what_was_not_saved_by_itself() {
        let mut b = Bench::new(true, TWO);
        b.open(Page::Compass);
        assert!(b.shows("not calibrated") && b.shows("700, 1, 1") && b.shows("Also found, not used"));
        b.click("Accept");
        assert_eq!(b.commands(), [], "nothing to accept");
        // As if "Save automatically" were off, without changing the setting all tests share.
        b.world(|w| w.mag = Some((60.0, false)));
        b.until(|b| b.shows("Collecting (step 1)"));
        b.click("Start");
        assert_eq!(b.commands(), [], "it runs already");
        b.until(|b| b.shows("Not saved yet: Accept"));
        assert!(b.shows("Fitness 6.2") && !b.shows("Reboot needed:"));
        b.click("Accept");
        b.until(|b| b.shows("Compass calibration takes effect after the autopilot restarts."));
        assert_eq!(b.commands()[0].0, MavCmd::MAV_CMD_DO_ACCEPT_MAG_CAL);
    }

    #[test]
    fn saved_by_itself_it_asks_for_a_restart() {
        let mut b = Bench::new(true, TWO);
        b.open(Page::Compass);
        b.click("Start");
        b.until(|b| b.shows("Saved"));
        b.until(|b| b.shows("Compass calibration takes effect after the autopilot restarts."));
    }

    #[test]
    fn two_compasses_swap_priorities() {
        let mut b = Bench::new(true, TWO);
        b.open(Page::Compass);
        b.click("▼");
        b.until(|b| b.world(|w| [w.param("COMPASS_PRIO1_ID"), w.param("COMPASS_PRIO2_ID")] == [Some(97539.0), Some(658945.0)]));
    }

    #[test]
    fn nothing_starts_while_armed() {
        let mut b = Bench::new(true, TWO);
        b.world(|w| w.armed = true);
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        b.open(Page::Compass);
        b.setup.compass.heading = "90".into();
        b.click("Start");
        b.click("Calibrate from heading");
        b.wait(200);
        assert_eq!(b.commands(), []);
    }
}
