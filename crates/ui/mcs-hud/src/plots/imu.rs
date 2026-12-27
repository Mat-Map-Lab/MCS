//! The Gyro / Accel panel (src/panels/tuning/ImuPanel.tsx, imu.ts): every onboard gyro and
//! accelerometer together, one graph per axis, with how far each is from the others.
//!
//! "ArduPilot check" compares them by ArduPilot's own pre-arm rule ("Gyros inconsistent" / "Accels
//! inconsistent"): each sample, not an average, against the primary IMU's as one vector; gyros
//! within 5 °/s; accelerometers within ARMING_ACCTHRESH, three times that for the third IMU, the Z
//! part of the difference halved; it passes once every sample has agreed for 10 s.
//! <https://ardupilot.org/plane/docs/parameters.html#arming-accthresh>

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::Arc;

use egui::{self, Color32, Rect, RichText, Sense, TextWrapMode, Ui, vec2};
use mcs_vehicle::hub::Hub;

use super::{Buffer, Feed, GAP, Line, View, controls, key, line_color, note, plot};
use mcs_platform::settings::Key;
use mcs_ui::theme;

/// As many as MAVLink has messages for (RAW_IMU, SCALED_IMU2, SCALED_IMU3).
const IMUS: usize = 3;
const AXES: [&str; 3] = ["X", "Y", "Z"];
const LANE: f32 = 96.0;
/// The numbers are averages over this long, ms: vibration shakes every sensor differently.
const AVERAGE: f64 = 5000.0;
/// The Differences graph's averaging, ms.
const SMOOTH: f64 = 1000.0;
/// How long every sample must agree before ArduPilot's check passes, ms.
const CONSISTENT: f64 = 10_000.0;
/// ARMING_ACCTHRESH's default, m/s².
const ACC_THRESH: f64 = 0.75;

#[derive(Clone, Copy, PartialEq)]
enum Sensor {
    Gyro,
    Acc,
}

use Sensor::{Acc, Gyro};

impl Sensor {
    const ALL: [Self; 2] = [Gyro, Acc];

    fn name(self) -> &'static str {
        if self == Gyro { tr!("Gyro") } else { tr!("Accel") }
    }

    fn unit(self) -> &'static str {
        if self == Gyro { "°/s" } else { "m/s²" }
    }

    /// The smallest range a graph spans.
    fn least(self) -> f64 {
        if self == Gyro { 0.5 } else { 0.2 }
    }

    /// A steady difference worth a look: about what ArduPilot allows.
    fn limit(self) -> f64 {
        if self == Gyro { 5.0 } else { ACC_THRESH }
    }

    /// ArduPilot's limit for IMU `i`; `acc`: ARMING_ACCTHRESH.
    fn check_limit(self, i: usize, acc: f64) -> f64 {
        match self {
            Gyro => self.limit(),
            Acc if i >= 2 => acc * 3.0,
            Acc => acc,
        }
    }

    /// A value's id in the crate's sources.rs.
    fn id(self, imu: usize, axis: usize) -> String {
        let sensor = if self == Gyro { "Gyro" } else { "Acc" };
        format!("imu{}{sensor}{}", imu + 1, AXES.get(axis).unwrap_or(&"?"))
    }

    /// This one's of what is kept for gyros then accelerometers.
    fn of<T>(self, both: &[T; 2]) -> &T {
        if self == Gyro { &both[0] } else { &both[1] }
    }

    fn of_mut<T>(self, both: &mut [T; 2]) -> &mut T {
        if self == Gyro { &mut both[0] } else { &mut both[1] }
    }

    /// The parameter that names the sensor: ArduPilot sets it to 0 at start when there is none.
    fn id_param(self, imu: usize) -> String {
        let sensor = if self == Gyro { "GYR" } else { "ACC" };
        let n = if imu == 0 { String::new() } else { (imu + 1).to_string() };
        format!("INS_{sensor}{n}_ID")
    }
}

/// Which IMUs there are, gyros then accelerometers.
type Fitted = [[bool; IMUS]; 2];

/// ArduPilot sends SCALED_IMU3 for a third compass alone too, with zeros for the IMU that isn't
/// there. Only zeros, then: the vehicle's sensor ids tell. Not read: a still gyro can read zero,
/// but an accelerometer measures gravity.
fn fitted(feed: &Feed, param: &dyn Fn(&str) -> Option<f64>) -> Fitted {
    let measures = |s: Sensor, imu| (0..3).any(|a| feed.get(&s.id(imu, a)).is_some_and(|b| b.v.iter().any(|v| *v != 0.0)));
    Sensor::ALL.map(|s| {
        std::array::from_fn(|imu| {
            measures(s, imu)
                || match param(&s.id_param(imu)) {
                    Some(id) => id != 0.0,
                    None => s == Gyro && measures(Acc, imu),
                }
        })
    })
}

/// One axis' samples, by IMU.
type Three<'a> = [Option<&'a Buffer>; IMUS];

struct Compared {
    /// Each IMU's average; None: it sends none.
    means: [Option<f64>; IMUS],
    /// Each one's difference from the middle one.
    off: [Option<f64>; IMUS],
    /// Between the highest and the lowest.
    spread: Option<f64>,
    /// The one that disagrees most, when it can be told: that takes three.
    odd: Option<usize>,
}

/// The middle value: one bad sensor of three doesn't move it, as it would an average. Of two,
/// halfway between. They are sorted.
fn median(v: &mut [f64]) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let (low, high) = (v.get(v.len().checked_sub(1)? / 2)?, v.get(v.len() / 2)?);
    Some((low + high) / 2.0)
}

fn compare(axis: Three, at: f64) -> Compared {
    let means = axis.map(|b| b?.mean(at, AVERAGE));
    let mut known: Vec<f64> = means.iter().flatten().copied().collect();
    let (Some(middle), [lowest, .., highest]) = (median(&mut known), &known[..]) else {
        let none = [None; IMUS];
        return Compared {
            means,
            off: none,
            spread: None,
            odd: None,
        };
    };
    let off = means.map(|m| Some(m? - middle));
    let sizes = off.iter().map(|off| off.map_or(-1.0, f64::abs)).enumerate();
    let (most, _) = sizes.fold((0, -1.0), |a, b| if b.1 > a.1 { b } else { a });
    Compared {
        means,
        off,
        spread: Some(highest - lowest),
        odd: (known.len() > 2).then_some(most),
    }
}

/// The IMU ArduPilot compares the others with: its first usable one, taken to be the first that
/// sends (MAVLink doesn't say).
fn primary(axis: Three) -> Option<usize> {
    axis.iter().position(Option::is_some)
}

/// Each IMU's difference from the primary after `from`, sample by sample, as the length ArduPilot
/// measures. The primary, and an IMU that sends nothing, get none.
fn check_differences(axes: [Three; 3], sensor: Sensor, from: f64) -> [Buffer; IMUS] {
    let primary = primary(axes[0]);
    std::array::from_fn(|me| {
        let mut out = Buffer::default();
        let Some(p) = primary.filter(|p| *p != me) else { return out };
        let pair = axes.map(|a| Some(((*a.get(me)?)?, (*a.get(p)?)?)));
        let [Some(x), Some(y), Some(z)] = pair else { return out };
        let pair = [x, y, z];
        let mut at = pair.map(|(_, theirs)| theirs.after(from - GAP));
        for (k, &t) in x.0.t.iter().enumerate().skip(x.0.after(from)) {
            // None: a sample is missing on an axis.
            let mut sum = Some(0.0);
            for (a, ((mine, theirs), at)) in pair.into_iter().zip(&mut at).enumerate() {
                // The three axes come in one message, so they share their times.
                let j = if mine.t.get(k) == Some(&t) {
                    k
                } else {
                    mine.nearest(t, mine.after(t).saturating_sub(1))
                };
                *at = theirs.nearest(t, (*at).min(theirs.t.len().saturating_sub(1)));
                let near = |b: &Buffer, i: usize| b.sample(i).filter(|s| (s.0 - t).abs() <= GAP);
                sum = sum.zip(near(mine, j)).zip(near(theirs, *at)).map(|((sum, mine), theirs)| {
                    let d = mine.1 - theirs.1;
                    let d = if sensor == Acc && a == 2 { d / 2.0 } else { d };
                    sum + d * d
                });
            }
            if let Some(sum) = sum {
                out.push(t, sum.sqrt());
            }
        }
        out
    })
}

/// A moment, the limit used, the samples' epoch.
type Moment = (f64, f64, Option<u32>);

struct Check {
    /// Each IMU's largest difference in the 10 s before the moment; None: not compared.
    peak: [Option<f64>; IMUS],
    /// While failing: ms until it passes if every sample agrees from now on.
    passes_in: Option<f64>,
}

/// What ArduPilot's check says at `at`.
fn check_at(differences: &[Buffer; IMUS], sensor: Sensor, acc: f64, at: f64) -> Check {
    let mut last_fail: Option<f64> = None;
    let peak = std::array::from_fn(|i| {
        let b = differences.get(i)?;
        let mut most = None;
        for (t, v) in b.since(b.after(at - CONSISTENT)).take_while(|s| s.0 <= at) {
            most = Some(v.max(most.unwrap_or(0.0)));
            if v > sensor.check_limit(i, acc) {
                last_fail = Some(t.max(last_fail.unwrap_or(f64::MIN)));
            }
        }
        most
    });
    Check {
        peak,
        passes_in: last_fail.map(|t| CONSISTENT - (at - t)),
    }
}

/// Each sample's difference from the primary on one axis, after `from` (the primary: zero).
fn from_primary(axis: Three, from: f64) -> [Buffer; IMUS] {
    let theirs = primary(axis).and_then(|p| *axis.get(p)?);
    axis.map(|mine| {
        let mut out = Buffer::default();
        let (Some(mine), Some(theirs)) = (mine, theirs) else { return out };
        let mut j = theirs.after(from - GAP).min(theirs.t.len().saturating_sub(1));
        for (t, v) in mine.since(mine.after(from)) {
            j = theirs.nearest(t, j);
            if let Some((_, their)) = theirs.sample(j).filter(|s| (s.0 - t).abs() <= GAP) {
                out.push(t, v - their);
            }
        }
        out
    })
}

/// Each sample after `from`, averaged with the second before it.
fn smooth(b: &Buffer, from: f64) -> Buffer {
    let mut out = Buffer::default();
    let start = b.after(from - SMOOTH);
    // Those in the sum, from the oldest on.
    let mut summed = b.since(start).peekable();
    let (mut sum, mut n) = (0.0, 0u32);
    for (t, v) in b.since(start) {
        sum += v;
        n += 1;
        while let Some((_, old)) = summed.next_if(|s| s.0 <= t - SMOOTH) {
            sum -= old;
            n -= 1;
        }
        if t > from {
            out.push(t, sum / f64::from(n));
        }
    }
    out
}

/// Each sensor's difference from the middle one, after `from`.
fn from_middle(axis: Three, from: f64) -> [Buffer; IMUS] {
    // The others' samples nearest in time may be a little older.
    let all = axis.map(|b| b.map(|b| smooth(b, from - GAP)).unwrap_or_default());
    std::array::from_fn(|me| {
        let mut out = Buffer::default();
        let mut others: Vec<(&Buffer, usize)> = Vec::new();
        others.extend(all.iter().enumerate().filter(|(i, b)| *i != me && !b.is_empty()).map(|(_, b)| (b, 0)));
        let Some(mine) = all.get(me) else { return out };
        for (t, v) in mine.since(mine.after(from)) {
            let mut values = vec![v];
            for (b, i) in &mut others {
                *i = b.nearest(t, *i);
                values.extend(b.sample(*i).filter(|s| (s.0 - t).abs() <= GAP).map(|s| s.1));
            }
            if let Some(middle) = median(&mut values).filter(|_| values.len() > 1) {
                out.push(t, v - middle);
            }
        }
        out
    })
}

/// One axis' differences over time. Only the newest are worked out anew at each drawing.
#[derive(Default)]
struct Differences {
    /// What they were worked out for: the samples' epoch, the way, the primary.
    of: (Option<u32>, bool, Option<usize>),
    lines: [Buffer; IMUS],
    now: f64,
}

impl Differences {
    fn update(&mut self, axis: Three, check: bool, feed: &Feed) {
        let of = (feed.epoch, check, primary(axis));
        if self.of != of {
            *self = Self {
                of,
                now: f64::NEG_INFINITY,
                ..Self::default()
            };
        }
        if self.now == feed.now {
            return;
        }
        // A sample nearer in time may have come for the last ones.
        let from = self.now - GAP;
        self.now = feed.now;
        let new = if check { from_primary(axis, from) } else { from_middle(axis, from) };
        for (line, new) in self.lines.iter_mut().zip(new) {
            line.cut_after(from);
            new.t.into_iter().zip(new.v).for_each(|(t, v)| line.push(t, v));
            line.trim(feed.now - super::HISTORY);
        }
    }
}

const WINDOW: Key<u32> = Key::new("imu.window", || 30);
const RATE: Key<u16> = Key::new("imu.rate", || 0);
/// "readings" or "differences"
const VIEW: Key<String> = Key::new("imu.view", || "readings".into());
const CHECK: Key<bool> = Key::new("imu.apCheck", || true);

struct Kept {
    seconds: u32,
    rate: u16,
    /// Graph each one's difference, not its readings.
    differences: bool,
    check: bool,
}

const CHECK_HINT: Msg = msg!("Compare the IMUs the way ArduPilot's pre-arm check does (\"Gyros inconsistent\", \"Accels inconsistent\").

Unticked (MCS's own view, to find a sensor that drifts or reads wrong): each axis on its own; each IMU's 5 s average against the middle one; ⚠ when the highest and lowest are more than 5 °/s or 0.75 m/s² apart. Averaging hides short spikes.

Ticked (ArduPilot's rule): every sample, no averaging; each IMU against the primary one (IMU 1 unless it has failed) as one difference of all three axes together; the accelerometers' Z part of that difference is halved; limits 5 °/s for gyros, ARMING_ACCTHRESH (0.75 m/s² by default) for accelerometers and three times that for IMU 3. One sample over the limit fails the check, and it stays failed until every sample has agreed for 10 s, so a bump or vibration shows the message for at least that long. After a reboot ArduPilot reports it for about that long even when the IMUs agree.

MCS sees only the samples the vehicle sends (at most 50 a second; raise the message rate), while the board checks every one, so a spike that falls between them shows only in the board's own log.");

#[derive(Default)]
pub struct Imu {
    feed: Feed,
    view: View,
    /// Gyros then accelerometers, by axis.
    differences: [[Differences; 3]; 2],
    /// As of this moment and with this ARMING_ACCTHRESH, gyros then accelerometers.
    checked: Option<(Moment, [Check; 2])>,
    /// The others are neither drawn nor compared.
    fitted: Fitted,
}

fn signed(v: f64, decimals: usize) -> String {
    let size = format!("{:.decimals$}", v.abs());
    let zero = size.bytes().all(|b| matches!(b, b'0' | b'.'));
    let sign = if zero {
        ""
    } else if v < 0.0 {
        "−"
    } else {
        "+"
    };
    format!("{sign}{size}")
}

fn axis_of(feed: &Feed, fitted: Fitted, sensor: Sensor, axis: usize) -> Three<'_> {
    let [a, b, c] = *sensor.of(&fitted);
    [(0, a), (1, b), (2, c)].map(|(imu, fitted)| feed.get(&sensor.id(imu, axis)).filter(|_| fitted))
}

impl Imu {
    /// `param`: the vehicle's parameters, when they were read.
    pub fn ui(&mut self, ui: &mut Ui, hub: &Arc<Hub>, sysid: Option<u8>, param: &dyn Fn(&str) -> Option<f64>, copy: &str) {
        let (window, rate, view, check) = (WINDOW.at(copy), RATE.at(copy), VIEW.at(copy), CHECK.at(copy));
        let mut kept = Kept {
            seconds: window.get(),
            rate: rate.get(),
            differences: view.get() == "differences",
            check: check.get(),
        };
        self.draw(ui, hub, sysid, param, &mut kept);
        window.set(&kept.seconds);
        rate.set(&kept.rate);
        view.set(&if kept.differences { "differences" } else { "readings" }.into());
        check.set(&kept.check);
    }

    fn draw(&mut self, ui: &mut Ui, hub: &Arc<Hub>, sysid: Option<u8>, param: &dyn Fn(&str) -> Option<f64>, kept: &mut Kept) {
        ui.horizontal_wrapped(|ui| {
            let hint = if kept.check {
                tr!("Readings: what each sensor measures. Differences: each sample's difference from the primary IMU's, not averaged")
            } else {
                tr!("Readings: what each sensor measures. Differences: how far each is from the middle one (of two: from halfway between them), averaged over 1 s, which shows drift")
            };
            let name = |d: bool| if d { tr!("Differences") } else { tr!("Readings") };
            let list = egui::ComboBox::from_id_salt("graphed").width(96.0).selected_text(name(kept.differences));
            let r = list.show_ui(ui, |ui| {
                for d in [false, true] {
                    ui.selectable_value(&mut kept.differences, d, name(d));
                }
            });
            r.response.on_hover_text(hint);
            ui.checkbox(&mut kept.check, tr!("ArduPilot check")).on_hover_text(CHECK_HINT.tr());
            controls(ui, &mut kept.seconds, &mut kept.rate, hub.playback().is_some(), &mut self.view);
        });
        ui.separator();
        let ids: Vec<String> = (0..IMUS)
            .flat_map(|n| Sensor::ALL.into_iter().flat_map(move |s| (0..3).map(move |a| s.id(n, a))))
            .collect();
        self.feed.read(ui.ctx(), hub, sysid, &ids, kept.rate);
        self.look(param);
        self.view.begin(&self.feed, kept.seconds);
        if kept.check {
            self.check_line(ui, param("ARMING_ACCTHRESH"));
        }
        let rest = ui.available_rect_before_wrap();
        let (body, foot) = rest.split_top_bottom_at_y(rest.bottom() - 20.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| self.grid(ui, kept));
        note(ui, foot, &self.note(kept.check, hub.is_connected()));
        self.view.end(ui.ctx());
    }

    /// Which IMUs there are now. When that changes, what was worked out for the others goes.
    fn look(&mut self, param: &dyn Fn(&str) -> Option<f64>) {
        let fitted = fitted(&self.feed, param);
        if self.fitted != fitted {
            (self.fitted, self.checked) = (fitted, None);
            self.differences = Default::default();
        }
    }

    fn grid(&mut self, ui: &mut Ui, kept: &Kept) {
        let height = (ui.available_height() / 3.0).max(LANE);
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for axis in AXES.into_iter().enumerate() {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let (left, right) = row.split_left_right_at_fraction(0.5);
                for (sensor, rect) in Sensor::ALL.into_iter().zip([left, right]) {
                    self.graph(ui, kept, sensor, axis, rect);
                }
            }
        });
    }

    /// One axis of the gyros, or of the accelerometers.
    fn graph(&mut self, ui: &mut Ui, kept: &Kept, sensor: Sensor, (axis, axis_name): (usize, &str), rect: Rect) {
        let t = theme::of(ui.ctx());
        let samples = axis_of(&self.feed, self.fitted, sensor, axis);
        let Some(differences) = sensor.of_mut(&mut self.differences).get_mut(axis) else {
            return;
        };
        if kept.differences {
            differences.update(samples, kept.check, &self.feed);
        }
        let at = self.view.moment();
        // Ticked: the sample at the moment, not an average, and its difference from the primary's.
        let compared = (!kept.check).then(|| compare(samples, at));
        let theirs = primary(samples).and_then(|p| (*samples.get(p)?)?.at(at));
        let (values, off) = match &compared {
            Some(c) => (c.means, c.off),
            None => {
                let values = samples.map(|b| b?.at(at));
                (values, values.map(|v| Some(v? - theirs?)))
            }
        };
        let (name, unit) = (sensor.name(), sensor.unit());
        let builder = egui::UiBuilder::new().max_rect(rect).id_salt((name, axis));
        // Not allocated: one too narrow for its texts doesn't widen the rows below it.
        let mut child = ui.new_child(builder);
        child.shrink_clip_rect(rect);
        {
            let ui = &mut child;
            // On as many lines as it takes.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().interact_size.y = 18.0;
                let mut title = egui::text::LayoutJob::default();
                let normal = egui::FontId::proportional(t.font_size);
                let format = |font, color| egui::TextFormat::simple(font, color);
                title.append(&format!("{name} {axis_name}"), 0.0, format(theme::semibold(t.font_size), t.text));
                title.append(unit, 6.0, format(normal, t.text_muted));
                ui.add(egui::Label::new(title).extend());
                for (i, (value, from)) in values.into_iter().zip(off).enumerate() {
                    let Some(value) = value else { continue };
                    let shown = match (kept.differences, from) {
                        (false, _) => format!("{value:.2}"),
                        (true, Some(d)) => signed(d, 2),
                        (true, None) => "--".into(),
                    };
                    let (n, value) = (i + 1, format!("{value:.3} {unit}"));
                    let hint = match from.map(|d| signed(d, 3)) {
                        None => tr!("IMU {n}: {value}", n, value),
                        Some(difference) if kept.check => tr!("IMU {n}: {value}, {difference} from the primary", n, value, difference),
                        Some(difference) => tr!("IMU {n}: {value}, {difference} from the middle", n, value, difference),
                    };
                    key(ui, line_color(t, i), &(i + 1).to_string(), &shown, "").on_hover_text(hint);
                }
                let Some((spread, odd)) = compared.as_ref().and_then(|c| Some((c.spread?, c.odd))) else {
                    return;
                };
                let high = spread > sensor.limit();
                let spread = format!("{spread:.2}");
                let text = match odd.filter(|_| high) {
                    Some(i) => tr!("spread {spread} (IMU {odd})", spread, odd = i + 1),
                    None => tr!("spread {spread}", spread),
                };
                let text = if high { format!("⚠ {text}") } else { text };
                let text = RichText::new(text).color(if high { t.warn } else { t.text_muted });
                let hint = tr!(
                    "Between the highest and the lowest. ⚠ above {limit}",
                    limit = format!("{} {unit}", sensor.limit())
                );
                // At the right where it fits.
                let text = egui::WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
                let left = ui.available_size_before_wrap().x - text.size().x - ui.spacing().item_spacing.x;
                if left > 0.0 {
                    ui.add_space(left);
                }
                ui.add(egui::Label::new(text)).on_hover_text(hint);
            });
            let lines: [Line; IMUS] = std::array::from_fn(|i| Line {
                samples: if kept.differences {
                    differences.lines.get(i)
                } else {
                    samples.get(i).copied().flatten()
                },
                color: line_color(t, i),
                factor: 1.0,
            });
            plot(ui, &mut self.view, &lines, sensor.least(), axis == 2);
        }
    }

    /// What ArduPilot's pre-arm check would say at the moment shown.
    fn check_line(&mut self, ui: &mut Ui, known: Option<f64>) {
        let at = self.view.moment();
        let acc = known.unwrap_or(ACC_THRESH);
        let of = (at, acc, self.feed.epoch);
        if self.checked.as_ref().is_none_or(|(was, _)| *was != of) {
            let results = Sensor::ALL.map(|s| {
                let axes = std::array::from_fn(|a| axis_of(&self.feed, self.fitted, s, a));
                check_at(&check_differences(axes, s, at - CONSISTENT), s, acc, at)
            });
            self.checked = Some((of, results));
        }
        let Some((_, results)) = &self.checked else { return };
        let t = theme::of(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (sensor, r) in Sensor::ALL.into_iter().zip(results) {
                let (nothing, inconsistent, consistent) = if sensor == Gyro {
                    (tr!("Gyros: nothing to compare"), tr!("Gyros inconsistent"), tr!("Gyros consistent"))
                } else {
                    (tr!("Accels: nothing to compare"), tr!("Accels inconsistent"), tr!("Accels consistent"))
                };
                if r.peak.iter().all(Option::is_none) {
                    ui.weak(nothing);
                    continue;
                }
                let first = primary(axis_of(&self.feed, self.fitted, sensor, 0)).map_or("?".into(), |p| (p + 1).to_string());
                let mut hint = tr!(
                    "Each IMU's largest difference from the primary (IMU {imu}) in the last {seconds} s, against ArduPilot's limit, {unit}.",
                    imu = first,
                    seconds = 10,
                    unit = sensor.unit()
                );
                if sensor == Acc {
                    hint.push(' ');
                    hint += &match known {
                        Some(v) => tr!("ARMING_ACCTHRESH {threshold} m/s², from the vehicle.", threshold = v),
                        None => tr!(
                            "ARMING_ACCTHRESH not read from the vehicle: its default, {defaultThreshold} m/s², is used.",
                            defaultThreshold = ACC_THRESH
                        ),
                    };
                }
                let font = |high: bool| {
                    if high {
                        theme::semibold(t.font_size)
                    } else {
                        egui::FontId::proportional(t.font_size)
                    }
                };
                let color = |high: bool| if high { t.warn } else { t.text };
                let mut job = egui::text::LayoutJob::default();
                let mut add = |text: &str, font, c: Color32| {
                    let space = if job.is_empty() { 0.0 } else { 10.0 };
                    job.append(text, space, egui::TextFormat::simple(font, c));
                };
                let failing = r.passes_in.is_some();
                let word = if failing {
                    format!("⚠ {inconsistent}")
                } else {
                    format!("✓ {consistent}")
                };
                add(&word, theme::bold(t.font_size), color(failing));
                for (i, p) in r.peak.iter().enumerate() {
                    let Some(p) = p else { continue };
                    let limit = sensor.check_limit(i, acc);
                    let high = *p > limit;
                    add(&format!("{}: {p:.2} / {limit:.2}", i + 1), font(high), color(high));
                }
                if let Some(ms) = r.passes_in {
                    let text = tr!("passes {seconds} s after they agree", seconds = (ms / 1000.0).ceil());
                    add(&text, font(false), t.text_muted);
                }
                // Each sensor's on a line of its own rather than broken in two, where it fits on one.
                let full = ui.max_rect().width();
                let galley = ui.painter().layout_job(job.clone());
                let label = if galley.size().x <= full {
                    egui::Label::new(galley)
                } else {
                    egui::Label::new(job)
                };
                ui.add(label).on_hover_text(hint);
            }
        });
        ui.separator();
    }

    /// What the numbers are, and what can't be told.
    fn note(&self, check: bool, connected: bool) -> String {
        if !connected {
            return tr!("Not connected.").into();
        }
        let gyros = axis_of(&self.feed, self.fitted, Gyro, 0);
        let heard: Vec<usize> = gyros.iter().enumerate().filter(|(_, b)| b.is_some()).map(|(i, _)| i).collect();
        let averages = tr!("1, 2, 3: the IMUs. Numbers are averages over {averageS} s.", averageS = 5);
        match heard[..] {
            [] => tr!("No gyro or accelerometer values received from the vehicle yet.").into(),
            [only] => tr!("The vehicle reports only IMU {only}: nothing to compare it with.", only = only + 1),
            _ if check => tr!("1, 2, 3: the IMUs. Numbers are single samples, compared as ArduPilot's pre-arm check does.").into(),
            [_, _] => format!("{averages} {}", tr!("With two, which one is wrong can't be told from this alone.")),
            _ => averages,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady(v: f64, from: i32, to: i32, every: usize) -> Buffer {
        let mut b = Buffer::default();
        (from..=to).step_by(every).for_each(|t| b.push(t.into(), v));
        b
    }

    fn all(v: f64) -> Buffer {
        steady(v, 0, 20_000, 100)
    }

    #[test]
    fn tells_which_of_three_disagrees() {
        let [a, b, c] = [1.0, 1.2, 7.0].map(all);
        let r = compare([Some(&a), Some(&b), Some(&c)], 10_000.0);
        assert!((r.spread.unwrap() - 6.0).abs() < 1e-9 && r.odd == Some(2));
        assert!((r.off[2].unwrap() - 5.8).abs() < 1e-9 && (r.off[0].unwrap() + 0.2).abs() < 1e-9);
        let r = compare([Some(&a), Some(&c), None], 10_000.0);
        assert_eq!((r.off, r.odd), ([Some(-3.0), Some(3.0), None], None));
        assert!(compare([Some(&a), None, None], 10_000.0).spread.is_none());
    }

    #[test]
    fn the_check_halves_z_and_holds_a_failure_for_10_s() {
        let (zero, one, mut spike) = (all(0.0), all(1.0), Buffer::default());
        for i in 0..=200 {
            spike.push(f64::from(i) * 100.0, if i == 100 { 6.0 } else { 0.0 });
        }
        // Accelerometers 1 m/s² apart on Z alone: half of it counts.
        let same = [Some(&zero), Some(&zero), None];
        let d = check_differences([same, same, [Some(&zero), Some(&one), None]], Acc, 0.0);
        let r = check_at(&d, Acc, ACC_THRESH, 20_000.0);
        assert!(r.peak == [None, Some(0.5), None] && r.passes_in.is_none());
        let d = check_differences([[Some(&zero), Some(&spike), None], same, same], Gyro, 0.0);
        assert!(check_at(&d, Gyro, ACC_THRESH, 9_900.0).passes_in.is_none());
        assert_eq!(check_at(&d, Gyro, ACC_THRESH, 12_000.0).passes_in, Some(8_000.0));
        assert!(check_at(&d, Gyro, ACC_THRESH, 20_001.0).passes_in.is_none());
        assert_eq!(Acc.check_limit(2, ACC_THRESH), 2.25);
    }

    /// Its samples all went out of the history, after the last one it sent.
    #[test]
    fn a_primary_without_samples_is_nothing_to_compare_with() {
        let (gone, still) = (Buffer::default(), all(1.0));
        let axis = [Some(&gone), Some(&still), None];
        assert!(from_primary(axis, 0.0).iter().all(Buffer::is_empty));
        assert!(check_differences([axis; 3], Gyro, 0.0).iter().all(Buffer::is_empty));
    }

    /// Two IMUs at rest and, for a third compass, a message with zeros for the third.
    fn two_imus() -> Imu {
        let mut imu = Imu::default();
        for n in 0..IMUS {
            for (axis, g) in [0.0, 0.0, -9.8].into_iter().enumerate() {
                imu.feed.buffers.insert(Gyro.id(n, axis), all(0.0));
                imu.feed.buffers.insert(Acc.id(n, axis), all(if n < 2 { g } else { 0.0 }));
            }
        }
        imu
    }

    #[test]
    fn an_imu_that_isnt_there_is_neither_drawn_nor_checked() {
        let mut imu = two_imus();
        let ids = |third: f64| {
            move |name: &str| match name {
                "INS_GYR_ID" | "INS_GYR2_ID" | "INS_ACC_ID" | "INS_ACC2_ID" => Some(2_753_028.0),
                "INS_GYR3_ID" | "INS_ACC3_ID" => Some(third),
                _ => None,
            }
        };
        let accels = |imu: &Imu| {
            let axes = std::array::from_fn(|a| axis_of(&imu.feed, imu.fitted, Acc, a));
            check_at(&check_differences(axes, Acc, 10_000.0), Acc, ACC_THRESH, 20_000.0)
        };
        // Its id says so, and without the parameters its accelerometer does. The gyros of the
        // other two read zero too: they are at rest.
        for param in [&ids(0.0) as &dyn Fn(&str) -> Option<f64>, &|_: &str| None] {
            imu.look(param);
            assert_eq!(imu.fitted, [[true, true, false]; 2]);
            let r = accels(&imu);
            assert!(r.peak == [None, Some(0.0), None] && r.passes_in.is_none());
            assert!(imu.note(false, true).contains("With two"));
        }
        // One that is there and reads only zeros is broken: that must show.
        imu.look(&ids(2_753_028.0));
        assert_eq!(imu.fitted, [[true; IMUS]; 2]);
        assert!(accels(&imu).passes_in.is_some());
        // What it measures counts for more than an id of 0.
        imu.feed.buffers.insert(Acc.id(2, 2), all(-9.8));
        imu.look(&ids(0.0));
        assert_eq!(imu.fitted, [[true, true, false], [true; IMUS]]);
    }

    /// Worked out a little at a time, they are what they are when worked out at once.
    #[test]
    fn differences_grow_as_if_made_at_once() {
        let wave = |every: usize, by: f64| {
            let mut b = Buffer::default();
            (0..60_000).step_by(every).for_each(|t| b.push(t as f64, (t as f64 / 900.0).sin() * by));
            b
        };
        let whole = [wave(100, 1.0), wave(70, 2.0), wave(330, 3.0)];
        let until = |end: f64| {
            let mut b = whole.clone();
            b.iter_mut().for_each(|b| b.cut_after(end));
            b
        };
        for check in [true, false] {
            let mut grown = Differences::default();
            for step in 1..=60 {
                let now = f64::from(step) * 1000.0;
                let part = until(now);
                let mut feed = Feed::default();
                (feed.now, feed.epoch) = (now, Some(1));
                grown.update(part.each_ref().map(Some), check, &feed);
            }
            let axis = whole.each_ref().map(Some);
            let once = if check { from_primary(axis, -1e9) } else { from_middle(axis, -1e9) };
            for (a, b) in grown.lines.iter().zip(&once) {
                assert_eq!(a.t, b.t);
                assert!(a.v.iter().zip(&b.v).all(|(a, b)| (a - b).abs() < 1e-9));
            }
        }
    }

    #[test]
    fn signs() {
        assert_eq!([signed(-0.004, 2), signed(1.0, 2), signed(-1.0, 1)], ["0.00", "+1.00", "−1.0"]);
    }
}
