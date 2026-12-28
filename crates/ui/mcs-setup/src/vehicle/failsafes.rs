//! VEHICLE > Failsafes (src/vehicle/Failsafes.tsx): every failsafe drawn as what trips it and what
//! the vehicle then does, with how close it is now, a rehearsal of a lost link, and their
//! parameters. The battery's are Battery Monitor's own editor.

use mcs_ui::tr;
use std::time::{Duration, Instant};

use egui::{self, Align, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::battery;
use super::failsafe_flow::{self as flow, GROUPS, Lane, Live, Part};
use super::kit::{self, Field, Runner, Writes};
use super::status::Get;
use mcs_pages::params::{number, same_value};
use mcs_pages::setup_screen::{Body, Cx, Level};
use mcs_ui::theme::{self, Theme};

/// Seconds of a rehearsal per second.
const SPEED: f64 = 4.0;
/// How long a section jumped to is marked.
const FLASH: Duration = Duration::from_millis(1200);

#[derive(Default)]
pub struct Failsafes {
    reboot: Runner,
    /// Seconds since the link was lost, in the rehearsal.
    time: Option<f64>,
    playing: bool,
    jump: Option<Part>,
    flash: Option<(Part, Instant)>,
}

impl Body for Failsafes {
    fn status(&self, cx: &Cx<'_>) -> Option<(Level, String)> {
        kit::mark(cx, flow::summary)
    }

    fn scrolls(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Failsafe setup")) {
            return;
        }
        kit::bar(ui, cx, tr!("failsafes"), Writes::AtOnce, |_| {});
        kit::scroll(ui, |ui| {
            self.reboot.banner(ui, cx);
            let p = cx.p;
            if p.list.params.is_empty() {
                ui.weak(tr!("Read the parameters to see the failsafes."));
                return;
            }
            // What the vehicle will do: only values it has confirmed.
            let get = |n: &str| p.param(n).map(|x| x.value);
            let label = |n: &str, v: f64| {
                let known = p.meta(n).and_then(|m| m.values.iter().find(|x| same_value(x.0, v)));
                known.map_or_else(|| format!("{n} = {}", number(v, false)), |x| x.1.clone())
            };
            let lanes = flow::lanes(&get, &label);
            let groups: Vec<_> = GROUPS.iter().filter(|g| g.fields.iter().any(|f| get(f.0).is_some())).collect();
            if lanes.is_empty() && groups.is_empty() {
                ui.weak(tr!("No failsafe parameters in this vehicle's list."));
                return;
            }
            self.flow(ui, cx, &lanes, &get);
            let first = |part| matches!(part, Part::Radio | Part::Gcs | Part::Ekf);
            for g in groups.iter().filter(|g| first(g.part)) {
                self.group(ui, cx, g);
            }
            self.batteries(ui, cx);
            for g in groups.iter().filter(|g| !first(g.part)) {
                self.group(ui, cx, g);
            }
        });
    }
}

impl Failsafes {
    /// A section that can be jumped to.
    fn part(&mut self, ui: &mut Ui, part: Part, draw: impl FnOnce(&mut Ui)) {
        let r = ui.scope(draw).response.rect;
        // Without the room under it.
        let r = r.with_max_y(r.bottom() - 10.0);
        if self.jump == Some(part) {
            self.jump = None;
            self.flash = Some((part, Instant::now()));
            ui.scroll_to_rect(r.expand(8.0), Some(Align::Min));
        }
        if let Some((_, at)) = self.flash.filter(|f| f.0 == part) {
            if at.elapsed() < FLASH {
                let line = Stroke::new(2.0, theme::of(ui.ctx()).accent);
                ui.painter().rect_stroke(r, 4.0, line, StrokeKind::Outside);
                ui.ctx().request_repaint_after(FLASH.saturating_sub(at.elapsed()));
            } else {
                self.flash = None;
            }
        }
    }

    fn group(&mut self, ui: &mut Ui, cx: &Cx<'_>, g: &flow::Group) {
        let p = cx.p;
        let hub = &cx.commands.hub;
        let live = hub.is_connected() && hub.playback().is_none();
        self.part(ui, g.part, |ui| {
            kit::section(ui, g.title.tr(), |ui| {
                kit::help(ui, g.about.tr());
                let has = g.fields.iter().filter(|f| p.param(f.0).is_some());
                let (bits, plain): (Vec<_>, Vec<_>) = has.partition(|f| flow::is_bits(f.0) && kit::is_bitmask(p, f.0));
                kit::columns(ui, 320.0, plain.len(), |ui, i| {
                    let Some((name, label)) = plain.get(i) else { return };
                    Field::new(name).label(label.tr()).label_width(battery::LABEL).ui(ui, cx.params, p);
                });
                for (name, label) in bits {
                    Field::new(name).label(label.tr()).bits().ui(ui, cx.params, p);
                }
                // It changes the open link: only beside the connected vehicle's list. Not in the page of a
                // PC's MCS, which gives the page its id: the vehicle counts the PC's heartbeats.
                if g.part == Part::Gcs && p.editable() && !is_pcs_page() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(tr!("This GCS ID")).font(theme::bold(theme::of(ui.ctx()).font_size)));
                    crate::gcs_id::ui(ui, p, live);
                }
            });
        });
    }

    fn batteries(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let p = cx.p;
        let all = battery::monitors(&|n| p.param(n).and_then(|_| p.value(n)));
        if all.is_empty() {
            return;
        }
        let mut open = false;
        let more = cx.pages.contains(&"battery");
        self.part(ui, Part::Battery, |ui| {
            let link = |ui: &mut Ui| {
                let hint = tr!("Monitor type, sensor scaling and calibration");
                open = more && ui.button(tr!("Battery Monitor ›")).on_hover_text(hint).clicked();
            };
            kit::section_with(ui, tr!("failsafe section: battery" => "Battery"), link, |ui| {
                kit::help(
                    ui,
                    tr!("Each monitor's low and critical levels and what the vehicle does at each (the same settings as on Battery Monitor)."),
                );
                if all.iter().any(|m| m.index == 0 && m.kind == 0.0) {
                    let text = tr!("Battery 1 has no monitor: the battery failsafe can't work. Set it up on Battery Monitor.");
                    ui.colored_label(theme::of(ui.ctx()).warn, text);
                }
                let on: Vec<_> = all.iter().filter(|m| m.kind != 0.0).collect();
                kit::columns(ui, 330.0, on.len(), |ui, i| {
                    let Some(m) = on.get(i) else { return };
                    let b = battery::reading(cx.vehicle, m.index);
                    ui.label(RichText::new(m.name()).font(theme::bold(13.0)));
                    let cells = battery::cells(&m.prefix, b.as_ref()).map(|c| c.0);
                    battery::failsafe(ui, cx.params, p, &m.prefix, b.as_ref(), cells);
                });
            });
        });
        if open {
            cx.open = Some("battery");
        }
    }

    fn flow(&mut self, ui: &mut Ui, cx: &Cx<'_>, lanes: &[Lane], get: Get) {
        let t = theme::of(ui.ctx());
        if lanes.is_empty() {
            return;
        }
        let span = flow::span(lanes);
        if self.playing {
            let dt = f64::from(ui.input(|i| i.stable_dt)).min(0.1);
            let now = (self.time.unwrap_or(0.0) + dt * SPEED).min(span);
            self.time = Some(now);
            self.playing = now < span;
            ui.ctx().request_repaint();
        }
        let timed = lanes.iter().any(|l| l.timed && l.on);
        let mut jump = None;
        let mut next = (self.time, self.playing);
        let time = self.time;
        let controls = |ui: &mut Ui| controls(ui, &mut next, span, timed);
        kit::section_with(ui, tr!("Failsafe flow"), controls, |ui| {
            kit::help(
                ui,
                if time.is_some() {
                    tr!("Rehearsal: the radio and the GCS link were lost at T+0. Lit: what the vehicle would be doing now (armed and flying).")
                } else {
                    tr!(
                        "What trips each failsafe, then what the vehicle does. A dashed lane is a gap: nothing happens. Click a failsafe to go to its settings."
                    )
                },
            );
            let p = cx.p;
            if p.is_writing() {
                ui.colored_label(t.warn, tr!("Writing to the vehicle: the flow shows its values until it confirms the new ones."));
            }
            if !p.editable() {
                ui.colored_label(t.warn, tr!("These parameters aren't the connected vehicle's: no live checks."));
            }
            // A browser's page doesn't know the id of the PC, whose heartbeats count: no word on it.
            let theirs = p.first(&["MAV_GCS_SYSID", "SYSID_MYGCS"]).map(|x| x.value as u8);
            let gcs = theirs.filter(|_| is_pcs_page()).unwrap_or_else(mcs_vehicle::link::gcs_sysid);
            let said = cx.vehicle.and_then(|v| cx.messages.gcs_failsafe(v.sysid));
            for (i, l) in lanes.iter().enumerate() {
                let live = if p.editable() {
                    flow::check(l, get, cx.vehicle, (gcs, said))
                } else {
                    Live {
                        text: tr!("Not this vehicle's parameters").into(),
                        tripped: None,
                    }
                };
                if ui.push_id(i, |ui| lane(ui, &t, l, &live, time, span)).inner {
                    jump = Some(l.part);
                }
                ui.add_space(2.0);
            }
        });
        (self.time, self.playing) = next;
        self.jump = jump.or(self.jump);
    }
}

/// This is the page of an MCS on a PC, in a browser.
fn is_pcs_page() -> bool {
    mcs_platform::edition() == mcs_platform::Edition::Remote
}

/// Rehearse, its time and back to live. `now`: the time, and whether it runs.
fn controls(ui: &mut Ui, now: &mut (Option<f64>, bool), span: f64, timed: bool) {
    ui.spacing_mut().item_spacing.x = 8.0;
    ui.add_enabled_ui(timed, |ui| {
        let text = if now.1 { tr!("■ Pause") } else { tr!("▶ Rehearse lost link") };
        let hint = if timed {
            tr!("Play a lost link at 4× speed: watch which action the radio and GCS failsafes take, and when")
        } else {
            tr!("No radio or GCS failsafe is on")
        };
        let r = ui.add(egui::Button::new(text).min_size(vec2(170.0, 24.0)));
        if r.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
            now.1 = !now.1;
            if now.1 && now.0.is_none_or(|t| t >= span) {
                now.0 = Some(0.0);
            }
        }
        ui.spacing_mut().slider_width = 180.0;
        let mut time = now.0.unwrap_or(0.0);
        let slider = egui::Slider::new(&mut time, 0.0..=span).show_value(false);
        if ui.add(slider).on_hover_text(tr!("Seconds since the link was lost")).changed() {
            *now = (Some(time), false);
        }
    });
    let (r, _) = ui.allocate_exact_size(vec2(64.0, 20.0), Sense::hover());
    if let Some(time) = now.0 {
        let color = theme::of(ui.ctx()).text;
        let text = format!("T+{time:.1} s");
        ui.painter()
            .text(r.right_center(), Align2::RIGHT_CENTER, text, FontId::proportional(13.0), color);
    }
    let live = ui.add_enabled(now.0.is_some(), egui::Button::new(tr!("button: back to the live view" => "Live")));
    if live.on_hover_text(tr!("Back to the live view")).clicked() {
        *now = (None, false);
    }
}

/// One failsafe. True: clicked, to go to its settings.
fn lane(ui: &mut Ui, t: &Theme, l: &Lane, live: &Live, time: Option<f64>, span: f64) -> bool {
    const LEFT: f32 = 240.0;
    let time_here = time.filter(|_| l.timed);
    let now = time_here.and_then(|x| l.stage_at(x));
    let tripped = live.tripped == Some(true) && time.is_none();
    let back = ui.painter().add(Shape::Noop);
    let top = ui.available_rect_before_wrap();
    let inside = top.shrink2(vec2(8.0, 6.0));
    let small = |text: &str, color: Color32| egui::Label::new(RichText::new(text).size(11.0).color(color)).selectable(false);

    let mut body = ui.new_child(UiBuilder::new().max_rect(inside));
    if time.is_some() && !l.timed {
        body.multiply_opacity(0.35);
    }
    let trigger = UiBuilder::new().id_salt("trigger").max_rect(inside.with_max_x(inside.left() + LEFT));
    let head = body.scope_builder(trigger.sense(Sense::click()), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.set_width(LEFT);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
            let fill = match live.tripped {
                _ if time_here.is_some() => t.danger,
                Some(true) => t.danger,
                Some(false) => t.accent,
                None => t.led_off,
            };
            if l.on {
                ui.painter().circle_filled(r.center(), 4.5, fill);
            } else {
                ui.painter().circle_stroke(r.center(), 4.0, Stroke::new(1.0, t.warn));
            }
            ui.add(egui::Label::new(RichText::new(&l.title).font(theme::bold(13.0))).selectable(false));
        });
        ui.add(small(&l.trigger, t.text_muted));
        let text = match time_here {
            Some(_) if l.on => tr!("lost at T+0"),
            Some(_) => "",
            None => &live.text,
        };
        ui.add(small(text, if tripped { t.danger_text } else { t.text }));
    });
    if head.response.hovered() {
        body.painter().rect_filled(head.response.rect.expand(2.0), 4.0, t.hover());
    }
    let left = head.response.rect;
    let clicked = head.response.on_hover_text(tr!("Go to its settings")).clicked();

    // The chain, in the middle of the trigger's height (as it was drawn last).
    let id = body.scope_id().with("chain");
    let height: f32 = body.data(|d| d.get_temp(id)).unwrap_or(26.0);
    let from = pos2(inside.left() + LEFT + 12.0, left.top() + ((left.height() - height) / 2.0).max(0.0));
    let chain = Rect::from_min_max(from, inside.max);
    let r = body.scope_builder(UiBuilder::new().id_salt("chain").max_rect(chain), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
            if !l.on {
                arrow(ui, t, tr!("failsafe lane: this failsafe is off" => "off"), t.warn, true);
                pill(ui, tr!("Nothing happens"), Color32::TRANSPARENT, t.warn, t.warn, false);
            }
            for (i, s) in l.stages.iter().enumerate() {
                let (past, on) = (now.is_some_and(|n| i < n), now == Some(i));
                arrow(ui, t, &s.when, if past || on { t.warn } else { t.border }, false);
                let border = if on {
                    t.warn
                } else if i + 1 == l.stages.len() {
                    t.border.lerp_to_gamma(t.danger, 0.6)
                } else {
                    t.border
                };
                let (fill, color) = match (on, past) {
                    (true, _) => (t.warn, t.bg),
                    (_, true) => (t.bg_raised, t.text_muted),
                    _ => (t.bg_raised, t.text),
                };
                pill(ui, &s.action, fill, border, color, past);
            }
            let wait = (time_here.is_some() && l.on && now.is_none()).then_some(tr!("still flying as before…"));
            for text in wait.into_iter().chain(l.note.as_deref()) {
                ui.add_space(12.0);
                ui.add(small(text, t.text_muted));
            }
        });
    });
    let drawn = r.response.rect;
    if (drawn.height() - height).abs() > 0.5 {
        body.data_mut(|d| d.insert_temp(id, drawn.height()));
        body.ctx().request_repaint();
    }

    let bottom = left.bottom().max(drawn.bottom()) + 8.0;
    let all = Rect::from_min_max(top.min, pos2(top.right(), bottom));
    if let Some(x) = time_here.filter(|_| l.on) {
        let line = Rect::from_x_y_ranges(chain.left()..=inside.right(), bottom - 6.0..=bottom - 3.0);
        let at = |s: f64| line.left() + line.width() * (s / span).clamp(0.0, 1.0) as f32;
        let paint = ui.painter();
        paint.rect_filled(line, 2.0, t.border);
        paint.rect_filled(line.with_max_x(at(x)), 2.0, t.warn);
        for s in &l.stages {
            let color = if x >= s.at { t.warn } else { t.text_muted };
            paint.vline(at(s.at), line.top() - 3.0..=line.bottom() + 3.0, Stroke::new(2.0, color));
        }
    }
    let (fill, edge) = match (l.on, tripped) {
        (false, _) => (Color32::TRANSPARENT, t.warn),
        (_, true) => (t.bg_input.lerp_to_gamma(t.danger, 0.12), t.danger),
        _ => (t.bg_input, t.accent),
    };
    let mut shapes = vec![Shape::rect_filled(all, 4.0, fill)];
    let line = Stroke::new(1.0, if tripped { t.danger } else { t.border });
    if l.on {
        shapes.push(egui::epaint::RectShape::stroke(all, 4.0, line, StrokeKind::Inside).into());
    } else {
        let r = all.shrink(0.5);
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        shapes.extend(Shape::dashed_line(&corners, line, 4.0, 3.0));
    }
    let round = CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 };
    shapes.push(Shape::rect_filled(all.with_max_x(all.left() + 4.0), round, edge));
    ui.painter().set(back, Shape::Vec(shapes));
    ui.advance_cursor_after_rect(all);
    clicked
}

/// An arrow with its condition written over the shaft.
fn arrow(ui: &mut Ui, t: &Theme, text: &str, color: Color32, dashed: bool) {
    let words = if color == t.warn && !dashed { t.text } else { t.text_muted };
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(11.0), words);
    let (r, _) = ui.allocate_exact_size(vec2((g.size().x + 20.0).max(72.0), 26.0), Sense::hover());
    let paint = ui.painter();
    paint.galley(pos2(r.center().x - 4.0 - g.size().x / 2.0, r.top() + 1.0), g, words);
    let y = r.bottom() - 6.0;
    let ends = [pos2(r.left(), y), pos2(r.right() - 6.0, y)];
    let line = Stroke::new(2.0, color);
    if dashed {
        paint.extend(Shape::dashed_line(&ends, line, 4.0, 3.0));
    } else {
        paint.line_segment(ends, line);
    }
    let tip = vec![pos2(r.right() - 7.0, y - 5.0), pos2(r.right(), y), pos2(r.right() - 7.0, y + 5.0)];
    paint.add(Shape::convex_polygon(tip, color, Stroke::NONE));
}

fn pill(ui: &mut Ui, text: &str, fill: Color32, border: Color32, color: Color32, struck: bool) {
    let mut text = RichText::new(text).font(theme::semibold(13.0)).color(color);
    if struck {
        text = text.strikethrough();
    }
    let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(12.0);
    let label = egui::Label::new(text).selectable(false).wrap_mode(egui::TextWrapMode::Extend);
    frame.inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| ui.add(label));
}
