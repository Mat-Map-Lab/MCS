//! VEHICLE > Radio Calibration (src/vehicle/RadioCalibration.tsx): every RC input's live PWM
//! against its calibrated range, the calibration that records each stick's and switch's range and
//! then the centers, the flight mode switch, channel options, and Spektrum bind.

use mcs_ui::tr;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use egui::{self, Align2, Color32, Context, Margin, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use mcs_vehicle::calibration::{DsmProtocol, SetupCommand};
use mcs_vehicle::modes::Firmware;

use super::kit::{Look, ask_as, button, live, param_check, wide};
use super::radio_cal::{AXES, Capture, DIRECTION, MAX_RC, RCMAP, Row, SLOTS, mode_params, plan, pwm_of, remap, slot, stick, throttle_failsafe};
use crate::vehicle::kit::{self, Field, Runner};
use crate::vehicle::status;
use mcs_pages::setup_screen::Cx;
use mcs_platform::settings::Key;
use mcs_ui::job::Job;
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

/// 1: throttle on the right stick; 2: on the left.
const STICK_MODE: Key<u8> = Key::new("setup.radio.stickMode", || 2);

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    /// Recording the ranges.
    Capture,
    Center,
    Writing {
        rows: Vec<Row>,
        done: Arc<AtomicUsize>,
        total: usize,
        job: Job<usize>,
    },
}

#[derive(Default)]
pub struct Radio {
    phase: Phase,
    seen: Capture,
    /// Channels unticked.
    skip: BTreeSet<u8>,
    result: Option<(bool, String)>,
    /// To mark the channels moving now: each one's last value, and when it last changed.
    last: [(u16, Option<Instant>); MAX_RC],
    /// RC_CHANNELS comes fast for this vehicle on this link; and the request on its way.
    fast: Option<(u8, u64)>,
    asking: Job<()>,
    bind: Runner,
    /// What the bind asked, until its answer is told.
    binding: Option<&'static str>,
    drawn: bool,
}

impl Radio {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx<'_>) {
        let shown = std::mem::take(&mut self.drawn);
        self.rate(ctx, cx, shown);
        if let Phase::Writing { rows, total, job, .. } = &mut self.phase
            && let Some(answer) = job.take()
        {
            let list: Vec<_> = rows.iter().map(|r| r.ch.to_string()).collect();
            self.result = Some(match answer {
                Ok(0) => {
                    let list = list.join(", ");
                    (
                        true,
                        tr!("Calibrated {n} channel ({list})." | "Calibrated {n} channels ({list})." % rows.len(), list),
                    )
                }
                Ok(failed) => (
                    false,
                    tr!("{failed} of {total} parameters weren't written: see the error above.", failed, total),
                ),
                Err(e) => (false, e),
            });
            self.phase = Phase::Idle;
        }
        // Left half way: what was recorded is worth nothing later.
        if !shown && matches!(self.phase, Phase::Capture | Phase::Center) {
            self.phase = Phase::Idle;
        }
        if let Some(what) = self.binding.filter(|_| !self.bind.is_busy()) {
            self.binding = None;
            match self.bind.result() {
                Some((true, words)) if words.ends_with(": accepted") => {
                    toast::info(ctx, tr!("{label}: the receiver is in bind mode. Bind the transmitter now.", label = what));
                }
                // Started but not confirmed: say so, so the operator checks the receiver first.
                Some((true, words)) => {
                    let answer = words.rsplit(": ").next().unwrap_or_default();
                    toast::warn(
                        ctx,
                        tr!(
                            "{label}: the autopilot has started bind mode but hasn't confirmed it ({answer}). Check the receiver before binding the transmitter.",
                            label = what,
                            answer
                        ),
                    );
                }
                Some((false, words)) => toast::bad(ctx, words),
                None => {}
            }
        }
    }

    /// RC_CHANNELS at 10 Hz while the page is open, 2 Hz otherwise.
    fn rate(&mut self, ctx: &Context, cx: &Cx<'_>, shown: bool) {
        if self.asking.busy() {
            _ = self.asking.take();
            return;
        }
        let v = live(cx).filter(|v| shown && v.firmware != Firmware::Px4);
        let want = v.zip(cx.snapshot).map(|(v, s)| (v.sysid, s.link));
        if want == self.fast {
            return;
        }
        // One at a time, so they arrive in order: the old one off, then the new one on.
        let hub = cx.commands.hub.clone();
        let (vehicle, fast) = match (self.fast.take(), want) {
            (Some(old), _) if old.1 == hub.link_id() => (old, false),
            (_, Some(new)) => (new, true),
            _ => return,
        };
        self.fast = fast.then_some(vehicle);
        let command = SetupCommand::RcFast { fast };
        self.asking.start(ctx, "rc rate", move || hub.setup_command(vehicle.0, command).map(drop));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Radio calibration")) {
            return;
        }
        self.drawn = true;
        wide(ui);
        let t = theme::of(ui.ctx());
        let get = |n: &str| cx.p.value(n);
        let pwm: &[u16] = live(cx).map_or(&[], |v| &v.rc_channels);
        let now = Instant::now();
        for (last, v) in self.last.iter_mut().zip(pwm) {
            if last.0 != 0 && last.0.abs_diff(*v) > 15 {
                last.1 = Some(now);
            }
            last.0 = *v;
        }
        if matches!(self.phase, Phase::Capture) {
            self.seen.add(pwm);
        }
        let channels: Vec<u8> = (1..=MAX_RC as u8).filter(|n| get(&format!("RC{n}_MIN")).is_some()).collect();
        let map = status::rc_map(&get);
        let mode = mode_params(&get);
        let plan = match &self.phase {
            Phase::Center => Some(plan(&self.seen, pwm, &channels, map, throttle_failsafe(&get))),
            Phase::Writing { rows, .. } => Some(rows.clone()),
            _ => None,
        };

        kit::toolbar(ui, cx, tr!("radio channels"), |ui| {
            ui.weak(tr!("transmitter sticks" => "Sticks"));
            let chosen = STICK_MODE.get();
            for (m, hint) in [(1, tr!("Throttle and roll on the right stick")), (2, tr!("Throttle and yaw on the left stick"))] {
                if ui
                    .selectable_label(chosen == m, tr!("transmitter stick mode (Mode 1 / Mode 2)" => "Mode {m}", m))
                    .on_hover_text(hint)
                    .clicked()
                {
                    STICK_MODE.set(&m);
                }
            }
        });
        self.bind.banner(ui, cx);

        const STICKS: f32 = 316.0;
        const STEP: f32 = 330.0;
        let boxes = 2 + usize::from(mode.is_some());
        let room = ui.available_width();
        let beside = room > STICKS + STEP;
        let columns = (((if beside { room - STICKS } else { room }) / STEP) as usize).clamp(1, boxes);
        let mut body = |ui: &mut Ui| {
            ui.set_max_width((columns as f32 * 480.0).min(ui.available_width()));
            ui.columns(columns, |c| {
                if let Some(ui) = c.first_mut() {
                    self.steps(ui, cx, &t, pwm, plan.as_deref());
                }
                if let Some(ui) = c.get_mut(1 % columns) {
                    self.spektrum(ui, cx, &t);
                }
                if let (Some(mode), Some(ui)) = (mode, c.get_mut(2 % columns)) {
                    modes(ui, cx, &t, mode, pwm);
                }
            });
        };
        if beside {
            ui.horizontal_top(|ui| {
                sticks(ui, &t, map, pwm, &get);
                ui.vertical(&mut body);
            });
        } else {
            sticks(ui, &t, map, pwm, &get);
            body(ui);
        }
        ui.add_space(4.0);
        kit::section(ui, tr!("Channels"), |ui| {
            if channels.is_empty() {
                ui.weak(if cx.p.list.params.is_empty() {
                    tr!("Read the parameters to see the channels.")
                } else {
                    tr!("No RC channel parameters (RC1_MIN …).")
                });
                return;
            }
            let mode = mode.and_then(|m| get(m.0));
            egui::ScrollArea::horizontal().show(ui, |ui| {
                self.table(ui, cx, &t, &channels, map, mode, pwm, plan.as_deref());
            });
        });
    }

    fn steps(&mut self, ui: &mut Ui, cx: &Cx<'_>, t: &Theme, pwm: &[u16], plan: Option<&[Row]>) {
        let blocked = kit::blocked(cx).or((!cx.p.editable()).then_some(tr!("Read this vehicle's parameters first")));
        match &self.phase {
            Phase::Idle => step(ui, t, tr!("Calibration"), |ui| {
                kit::help(
                    ui,
                    tr!(
                        "Records the lowest and highest PWM of every stick and switch, then the center of each. Props off: the motors may respond to the sticks."
                    ),
                );
                let no_rc = !(1..=MAX_RC as u8).any(|ch| pwm_of(pwm, ch).is_some());
                if no_rc && live(cx).is_some() {
                    ui.colored_label(t.warn, tr!("No RC input: is the transmitter on and the receiver bound?"));
                }
                let why = blocked.or(no_rc.then_some(tr!("Start recording")));
                if button(ui, tr!("Calibrate Radio"), Look::Primary, why, tr!("Start recording")) {
                    (self.seen, self.result) = Default::default();
                    self.skip.clear();
                    self.seen.add(pwm);
                    self.phase = Phase::Capture;
                }
                if let Some((ok, text)) = &self.result {
                    ui.colored_label(if *ok { t.accent } else { t.danger_text }, text);
                }
            }),
            Phase::Capture => step(ui, t, tr!("1 / 2 · Move everything to both ends"), |ui| {
                ui.label(tr!(
                    "Move both sticks all the way round their edges, and every switch and knob to each end, a few times. The ranges fill in below."
                ));
                ui.horizontal_wrapped(|ui| {
                    if button(ui, tr!("Next: center the sticks"), Look::Primary, None, "") {
                        self.phase = Phase::Center;
                    }
                    if button(ui, tr!("Cancel"), Look::Plain, None, "") {
                        self.phase = Phase::Idle;
                    }
                });
            }),
            Phase::Center | Phase::Writing { .. } => step(ui, t, tr!("2 / 2 · Center the sticks"), |ui| {
                let writing = match &self.phase {
                    Phase::Writing { done, total, .. } => Some(tr!(
                        "Writing {writtenSoFar} / {writeTotal}",
                        writtenSoFar = done.load(Ordering::Relaxed),
                        writeTotal = total
                    )),
                    _ => None,
                };
                ui.label(tr!(
                    "Center roll, pitch and yaw, put the throttle all the way down and the switches in their normal position. Then Save."
                ));
                let rows = plan.unwrap_or_default();
                for w in rows.iter().filter(|r| !self.skip.contains(&r.ch)).flat_map(|r| &r.warnings) {
                    ui.colored_label(t.warn, format!("• {w}"));
                }
                let rows: Vec<Row> = rows.iter().filter(|r| r.moved && !self.skip.contains(&r.ch)).cloned().collect();
                ui.horizontal_wrapped(|ui| {
                    let hint = tr!("Write RCn_MIN, RCn_TRIM and RCn_MAX of the ticked channels");
                    let off = writing.is_some() || rows.is_empty();
                    let save = theme::colored(writing.as_deref().unwrap_or(tr!("Save calibration")), t.accent_dim, t.accent);
                    let save = save.min_size(vec2(140.0, 0.0));
                    let save = ui.add_enabled(blocked.is_none() && !off, save).on_hover_text(hint);
                    if save.on_disabled_hover_text(blocked.unwrap_or(hint)).clicked() {
                        self.save(ui.ctx(), cx, rows);
                    }
                    if button(ui, tr!("Cancel"), Look::Plain, writing.is_some().then_some(""), "") {
                        self.phase = Phase::Idle;
                    }
                });
            }),
        }
    }

    fn save(&mut self, ctx: &Context, cx: &Cx<'_>, rows: Vec<Row>) {
        let of = |r: &Row| {
            let named = |what: &str, v: u16| (format!("RC{}_{what}", r.ch), f64::from(v));
            [named("MIN", r.min), named("MAX", r.max), named("TRIM", r.trim)]
        };
        let writes: Vec<_> = rows.iter().flat_map(of).collect();
        let (total, done) = (writes.len(), Arc::new(AtomicUsize::new(0)));
        let (params, list) = (cx.params.clone(), cx.p.list.generation);
        let (progress, repaint) = (done.clone(), ctx.clone());
        let mut job = Job::default();
        job.start(ctx, "radio calibration", move || {
            Ok(super::write_all(&params, &writes, list, true, |i| {
                progress.store(i, Ordering::Relaxed);
                repaint.request_repaint();
            }))
        });
        self.phase = Phase::Writing { rows, done, total, job };
    }

    /// Spektrum satellite receivers have no bind button: the autopilot puts the one on its DSM port
    /// into bind mode (https://ardupilot.org/copter/docs/common-spektrum-rc.html).
    fn spektrum(&mut self, ui: &mut Ui, cx: &Cx<'_>, t: &Theme) {
        step(ui, t, tr!("Spektrum bind"), |ui| {
            kit::help(
                ui,
                tr!(
                    "For a Spektrum satellite receiver on the autopilot's SPKT / DSM port: puts it into bind mode, then bind the transmitter as usual with the same protocol."
                ),
            );
            ui.horizontal_wrapped(|ui| {
                let sysid = cx.vehicle.map(|v| v.sysid);
                for (protocol, label, hint) in [
                    (DsmProtocol::Dsm2, tr!("Bind DSM2"), tr!("Bind mode for a DSM2 transmitter")),
                    (DsmProtocol::Dsmx, tr!("Bind DSMX"), tr!("Bind mode for a DSMX transmitter")),
                    (
                        DsmProtocol::Dsmx8,
                        tr!("Bind DSM8"),
                        tr!("Bind mode for DSMX at 8 channels (MAVLink RC_SUB_TYPE_SPEKTRUM_DSMX8)"),
                    ),
                ] {
                    let why = kit::blocked(cx).or(self.bind.is_busy().then_some(hint));
                    let id = ("spektrumBind", sysid, label);
                    if ask_as(ui, "spektrumBind", id, label, tr!("Bind now?"), Look::Plain, why, hint)
                        && let Some(sysid) = sysid
                    {
                        self.binding = Some(label);
                        let command = SetupCommand::SpektrumBind { protocol };
                        self.bind.run(cx.params, sysid, command, label, |_| {});
                    }
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn table(&mut self, ui: &mut Ui, cx: &Cx<'_>, t: &Theme, channels: &[u8], map: [u8; 4], mode: Option<f64>, pwm: &[u16], plan: Option<&[Row]>) {
        let grid = egui::Grid::new("rc channels").spacing(vec2(14.0, 5.0)).min_col_width(20.0).striped(true);
        grid.show(ui, |ui| {
            let mut heads = vec![
                (tr!("radio table column: channel number" => "Ch"), ""),
                (
                    tr!("radio table column: the channel's function" => "Option"),
                    tr!("Sticks 1-4: which axis the channel is (RCMAP_*; picking one swaps the two channels). Others: what the channel does (RCn_OPTION)"),
                ),
                (tr!("Input now"), ""),
                (tr!("radio table column: reversed" => "Rev"), tr!("Reverse this input (RCn_REVERSED)")),
                (tr!("radio table column: RCn_MIN" => "Min"), "RCn_MIN"),
                (tr!("radio table column: RCn_TRIM" => "Trim"), tr!("RCn_TRIM: center / rest position")),
                (tr!("radio table column: RCn_MAX" => "Max"), "RCn_MAX"),
            ];
            if plan.is_some() {
                heads.push((tr!("radio table column: write the calibration" => "Calibrate"), ""));
            }
            for (text, hint) in heads {
                let r = ui.label(RichText::new(text).font(theme::semibold(12.0)).color(t.text_muted));
                if !hint.is_empty() {
                    r.on_hover_text(hint);
                }
            }
            ui.end_row();
            for &ch in channels {
                let moved_at = usize::from(ch).checked_sub(1).and_then(|i| self.last.get(i)?.1);
                let r = ui.label(RichText::new(ch.to_string()).font(theme::bold(t.font_size)));
                if moved_at.is_some_and(|at| at.elapsed() < Duration::from_millis(600)) {
                    let line = r.rect.expand2(vec2(5.0, 5.0));
                    ui.painter().vline(line.left(), line.y_range(), Stroke::new(3.0, t.accent));
                    ui.ctx().request_repaint_after(Duration::from_millis(300));
                }
                if let Some(axis) = map.iter().position(|c| *c == ch) {
                    axis_choice(ui, cx, map, ch, axis);
                } else if mode == Some(ch.into()) {
                    kit::chip(ui, tr!("Mode switch"), None).on_hover_text(tr!("The flight mode switch (set in Flight modes above)"));
                } else {
                    Field::new(&format!("RC{ch}_OPTION")).show_value().ui(ui, cx.params, cx.p);
                }
                let seen = (!matches!(self.phase, Phase::Idle)).then(|| self.seen.of(ch)).flatten();
                let marks = ["MIN", "TRIM", "MAX"].map(|w| cx.p.value(&format!("RC{ch}_{w}")));
                bar(ui, t, pwm_of(pwm, ch), marks, seen);
                param_check(ui, cx, &format!("RC{ch}_REVERSED"), &tr!("Reverse channel {ch}", ch));
                for what in ["MIN", "TRIM", "MAX"] {
                    Field::new(&format!("RC{ch}_{what}")).unit("").width(64.0).ui(ui, cx.params, cx.p);
                }
                match plan.and_then(|p| p.iter().find(|r| r.ch == ch)) {
                    Some(r) if r.moved => {
                        let mut on = !self.skip.contains(&ch);
                        let text = format!("{} · {} · {}", r.min, r.trim, r.max);
                        let still = !matches!(self.phase, Phase::Writing { .. });
                        let c = ui.add_enabled(still, egui::Checkbox::new(&mut on, text));
                        if c.on_hover_text(tr!("Write this channel's new range and trim")).changed() {
                            _ = if on { self.skip.remove(&ch) } else { self.skip.insert(ch) };
                        }
                    }
                    Some(_) => _ = ui.weak(tr!("not moved: unchanged")),
                    None => {}
                }
                ui.end_row();
            }
        });
    }
}

/// A box of the page's top row.
pub fn step(ui: &mut Ui, t: &Theme, title: &str, add: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
    frame.inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).font(theme::bold(t.font_size)));
        add(ui);
    });
    ui.add_space(4.0);
}

fn axis_choice(ui: &mut Ui, cx: &Cx<'_>, map: [u8; 4], ch: u8, axis: usize) {
    let Some((axis_name, direction)) = AXES.get(axis).zip(DIRECTION.get(axis)) else {
        return;
    };
    let on = cx.p.editable() && RCMAP.iter().all(|n| cx.p.param(n).is_some());
    let r = ui.add_enabled_ui(on, |ui| {
        let list = egui::ComboBox::from_id_salt(("rc axis", ch)).selected_text(axis_name.tr()).width(180.0);
        list.show_ui(ui, |ui| {
            for (a, name) in AXES.into_iter().enumerate() {
                if ui.selectable_label(a == axis, name.tr()).clicked() && a != axis {
                    super::write_in_turn(cx, remap(map, ch, a));
                }
            }
        });
    });
    r.response.on_hover_text(tr!(
        "{hint}. Picking another axis swaps it with the channel that has it now (RCMAP_*, reboot to apply).",
        hint = direction.tr()
    ));
}

/// The input now, on a scale of 800-2200 µs, with its MIN, TRIM and MAX and the range recorded.
fn bar(ui: &mut Ui, t: &Theme, now: Option<u16>, marks: [Option<f64>; 3], seen: Option<(u16, u16)>) {
    let (r, response) = ui.allocate_exact_size(vec2(280.0, 18.0), Sense::hover());
    let p = ui.painter_at(r);
    let x = |v: f64| r.left() + r.width() * ((v - 800.0) / 1400.0).clamp(0.0, 1.0) as f32;
    let inside = egui::StrokeKind::Inside;
    p.rect(r, 3.0, t.bg_input, Stroke::new(1.0, t.border), inside);
    if let Some((lo, hi)) = seen {
        let range = Rect::from_min_max(pos2(x(lo.into()), r.top() + 3.0), pos2(x(hi.into()), r.bottom() - 3.0));
        p.rect(range, 0.0, t.warn.gamma_multiply(0.35), Stroke::new(1.0, t.warn), inside);
    }
    if let Some(v) = now {
        p.vline(x(v.into()), r.y_range(), Stroke::new(3.0, t.accent));
    }
    for v in marks.into_iter().flatten().filter(|v| *v > 0.0) {
        p.vline(x(v), r.y_range(), Stroke::new(1.0, t.text_muted.gamma_multiply(0.7)));
    }
    let text = now.map_or("–".into(), |v| v.to_string());
    let at = pos2(r.right() - 6.0, r.center().y);
    p.text(at, Align2::RIGHT_CENTER, text, theme::semibold(12.0), t.text);
    response.on_hover_text(now.map_or(tr!("No signal").into(), |v| format!("{v} µs")));
}

/// Both sticks as the pilot holds them.
fn sticks(ui: &mut Ui, t: &Theme, map: [u8; 4], pwm: &[u16], get: status::Get) {
    let [roll, pitch, throttle, yaw] = map.map(|ch| stick(pwm, ch, get));
    // Up is stick forward / throttle up; pitch forward lowers its PWM.
    let both = if STICK_MODE.get() == 2 {
        [(yaw, -throttle, tr!("Throttle ↕ · Yaw ↔")), (roll, pitch, tr!("Pitch ↕ · Roll ↔"))]
    } else {
        [(yaw, pitch, tr!("Pitch ↕ · Yaw ↔")), (roll, -throttle, tr!("Throttle ↕ · Roll ↔"))]
    };
    let frame = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
    frame.inner_margin(Margin::same(8)).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            for (x, y, label) in both {
                let (r, _) = ui.allocate_exact_size(vec2(138.0, 154.0), Sense::hover());
                let (center, k) = (pos2(r.center().x, r.top() + 65.0), 130.0 / 120.0);
                let p = ui.painter_at(r);
                let g = Rect::from_center_size(center, vec2(100.0, 100.0) * k);
                let line = Stroke::new(1.0, t.border);
                p.rect(g, 8.0, t.bg_input, line, egui::StrokeKind::Middle);
                for ends in [[g.left_center(), g.right_center()], [g.center_top(), g.center_bottom()]] {
                    p.extend(Shape::dashed_line(&ends, line, 3.0, 3.0));
                }
                p.circle(center + vec2(x, y) * 44.0 * k, 8.0 * k, t.accent, Stroke::new(1.5, t.text));
                let at = pos2(r.center().x, r.bottom() - 4.0);
                p.text(at, Align2::CENTER_BOTTOM, label, egui::FontId::proportional(11.0), t.text_muted);
            }
        });
    });
}

/// The flight mode switch: its channel, the position it is in and the six modes.
fn modes(ui: &mut Ui, cx: &Cx<'_>, t: &Theme, (channel, slots): (&str, &str), pwm: &[u16]) {
    let now = cx.p.value(channel).and_then(|ch| pwm_of(pwm, ch as u8));
    step(ui, t, tr!("Flight modes"), |ui| {
        ui.horizontal_wrapped(|ui| {
            Field::new(channel).label(tr!("on channel")).number().width(48.0).ui(ui, cx.params, cx.p);
            ui.weak(now.map_or(tr!("no signal").into(), |v| format!("{v} µs")));
        });
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (range, _)) in SLOTS.iter().enumerate() {
            let (fill, line) = if now.map(slot) == Some(i) {
                (t.accent.gamma_multiply(0.12), t.accent)
            } else {
                (Color32::TRANSPARENT, Color32::TRANSPARENT)
            };
            let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, line)).corner_radius(3.0);
            frame.inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new((i + 1).to_string()).font(theme::bold(t.font_size)));
                    let mode = format!("{slots}{}", i + 1);
                    Field::new(&mode).show_value().ui(ui, cx.params, cx.p);
                    ui.label(RichText::new(*range).size(11.0).color(t.text_muted));
                });
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;

    use super::super::Page;
    use super::super::bench::Bench;

    fn page() -> Bench {
        let mut list = "RCMAP_ROLL 1\nRCMAP_PITCH 2\nRCMAP_THROTTLE 3\nRCMAP_YAW 4\nFLTMODE_CH 5\nFLTMODE1 0\nFLTMODE2 2\n".to_string();
        for n in 1..=6 {
            list += &format!("RC{n}_MIN 1100\nRC{n}_MAX 1900\nRC{n}_TRIM 1500\nRC{n}_REVERSED 0\nRC{n}_OPTION 0\n");
        }
        let mut b = Bench::new(true, &list);
        b.open(Page::Radio);
        b.until(|b| b.vehicle().is_some_and(|v| v.rc_channels.len() > 5));
        b
    }

    fn rc(b: &mut Bench, values: [u16; 6]) {
        b.world(|w| w.rc[..6].copy_from_slice(&values));
        b.until(|b| b.vehicle().is_some_and(|v| v.rc_channels[..6] == values));
        b.wait(30);
    }

    #[test]
    fn calibrates_the_channels_that_moved() {
        let mut b = page();
        b.click("Calibrate Radio");
        rc(&mut b, [1000, 1010, 990, 1005, 1300, 1000]);
        rc(&mut b, [2000, 2010, 1990, 2005, 1300, 1950]);
        b.click("Next: center the sticks");
        rc(&mut b, [1501, 1502, 991, 1503, 1300, 1000]);
        assert!(b.shows("not moved: unchanged") && b.shows("1000 · 1501 · 2000"));
        // Left out.
        b.click("1000 · 1000 · 1950");
        b.click("Save calibration");
        b.until(|b| b.shows("Calibrated 4 channels (1, 2, 3, 4)."));
        let p = |n: &str| b.world(|w| w.param(n)).unwrap();
        let first = ["RC1_MIN", "RC1_MAX", "RC1_TRIM", "RC3_TRIM"].map(p);
        assert_eq!(first, [1000.0, 2000.0, 1501.0, 991.0]);
        assert_eq!(["RC5_MIN", "RC6_MIN", "RC6_TRIM"].map(p), [1100.0, 1100.0, 1500.0]);
    }

    #[test]
    fn leaving_ends_it_and_slows_the_stream() {
        let mut b = page();
        b.click("Calibrate Radio");
        b.until(|b| b.world(|w| w.rc_rate.last() == Some(&10)));
        b.close();
        b.until(|b| b.world(|w| w.rc_rate.last() == Some(&2)));
        b.open(Page::Radio);
        assert!(b.shows("Calibrate Radio"));
        b.until(|b| b.world(|w| w.rc_rate.last() == Some(&10)));
    }

    #[test]
    fn binds_after_two_clicks_and_never_armed() {
        let mut b = page();
        b.click("Bind DSMX");
        b.wait(100);
        assert!(b.commands().is_empty());
        b.click("Bind now?");
        b.until(|b| b.said("Bind DSMX: the receiver is in bind mode. Bind the transmitter now."));
        let sent = b.commands();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, MavCmd::MAV_CMD_START_RX_PAIR);
        b.world(|w| w.armed = true);
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        b.click("Bind DSM2");
        b.click("Calibrate Radio");
        assert!(!b.shows("Bind now?") && !b.shows("1 / 2"));
    }
}
