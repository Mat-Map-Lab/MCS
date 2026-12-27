//! Log Playback (src/panels/tlog): the log played as if the vehicle were connected.

use mcs_ui::tr;
use std::path::Path;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat};
use egui::{self, Align, Align2, Button, ComboBox, FontId, Frame, Label, Layout, Rect, RichText, ScrollArea, Sense, Slider, Stroke, Ui, pos2, vec2};
use mcs_vehicle::playback::PlaybackStatus;

use super::Review;
use super::start::{date_time, page, recording, tools};
use super::state::message_count;
use super::summary::file_name;
use mcs_pages::playback::PAUSE_IN_PLAYBACK;
use mcs_pages::playback::PLAYBACK_SMOOTHING;
use mcs_ui::theme::{self, Theme};

const SPEEDS: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 25.0, 50.0];
const SKIP_BACK: f64 = 10.0;
/// How often the time and the slider move while it plays.
const EVERY: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct PlaybackPanel {
    /// The slider's position while it is dragged: each move in the log builds the vehicle's state
    /// anew, so it is asked for when let go.
    dragging: Option<f64>,
    /// Asked for in this run (epoch) of the player, and when: shown until the player is there.
    asked: Option<(f64, u32, Instant)>,
}

impl PlaybackPanel {
    pub fn ui(&mut self, ui: &mut Ui, r: &mut Review) {
        let Some(s) = r.playback.clone() else {
            *self = Self::default();
            page(ui, r, true);
            return;
        };
        if s.playing {
            ui.ctx().request_repaint_after(EVERY);
        }
        let t = theme::of(ui.ctx());
        self.asked = self.asked.filter(|(_, epoch, at)| *epoch == s.epoch && at.elapsed() < Duration::from_secs(2));
        let position = self.dragging.or(self.asked.map(|a| a.0)).unwrap_or(s.position);
        Frame::new().inner_margin(8.0).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                ui.horizontal(|ui| {
                    tools(ui, r, true);
                    recording(ui, r);
                });
                file(ui, t, &s);
                self.bar(ui, t, r, &s, position);
                self.slider(ui, t, r, &s, position);
                self.bookmarks(ui, t, r, &s);
                if s.ended {
                    let text = tr!("End of the log. Play starts it over; drag the slider to see another moment.");
                    ui.add(Label::new(RichText::new(text).size(11.0).color(t.text_muted)).wrap());
                }
            });
        });
    }

    fn seek(&mut self, r: &Review, s: &PlaybackStatus, to: f64) {
        let to = to.clamp(0.0, s.duration.max(0.0));
        if let Some(p) = r.player() {
            p.seek(to);
            self.asked = Some((to, s.epoch, Instant::now()));
            r.ctx.request_repaint();
        }
    }

    /// src/panels/tlog/PlaybackControls.tsx
    fn bar(&mut self, ui: &mut Ui, t: Theme, r: &mut Review, s: &PlaybackStatus, position: f64) {
        ui.horizontal_wrapped(|ui| {
            let button = |text: &str| Button::new(text).min_size(vec2(0.0, 24.0));
            if ui.add(button("⏮")).on_hover_text(tr!("Back to the start of the log")).clicked() {
                self.seek(r, s, 0.0);
            }
            if ui.add(button("⟲ 10 s")).on_hover_text(tr!("Back {n} second" | "Back {n} seconds" % SKIP_BACK)).clicked() {
                self.seek(r, s, position - SKIP_BACK);
            }
            let (text, hint) = match (s.playing, s.ended) {
                (true, _) => (format!("⏸ {}", tr!("Pause")), tr!("Pause")),
                (false, true) => (format!("▶ {}", tr!("Play")), tr!("Play again from the start")),
                (false, false) => (format!("▶ {}", tr!("Play")), tr!("Play")),
            };
            // One size for both.
            let mut play = button(&text).min_size(vec2(76.0, 24.0));
            if s.playing {
                play = play.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
            }
            if ui.add(play).on_hover_text(hint).clicked()
                && let Some(p) = r.player()
            {
                p.set_playing(!s.playing);
                r.ctx.request_repaint();
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(tr!("Speed")).on_hover_text(tr!("Playback speed (1× = as recorded)"));
                let mut speed = s.speed;
                ComboBox::from_id_salt("speed")
                    .width(66.0)
                    .height(300.0)
                    .selected_text(format!("{speed}×"))
                    .show_ui(ui, |ui| {
                        for v in speeds(s.speed) {
                            ui.selectable_value(&mut speed, v, format!("{v}×"));
                        }
                    });
                if speed != s.speed
                    && let Some(p) = r.player()
                {
                    p.set_speed(speed);
                }
            });
            let time = format!("{} / {}", clock(position), clock(s.duration));
            ui.allocate_ui_with_layout(vec2(117.0, 24.0), Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                ui.set_min_size(vec2(117.0, 24.0));
                ui.label(time).on_hover_text(tr!("Position / length of the log"));
            });
            let hint = tr!("Bookmark the moment shown, to come back to it (kept while this log is open on REVIEW or playing)");
            if ui.add(button(&format!("+ {}", tr!("add a bookmark" => "Bookmark")))).on_hover_text(hint).clicked() {
                r.add_bookmark(&s.path, s.position);
            }
            if ui.add(button(&format!("■ {}", tr!("stop playing the log" => "Stop")))).on_hover_text(tr!("Stop playing this log (as DISCONNECT does)")).clicked() {
                // It waits for the player's thread.
                let hub = r.hub.clone();
                r.away("stop-log", move || {
                    hub.disconnect();
                    |_: &mut Review| {}
                });
            }
            let mut pause = PAUSE_IN_PLAYBACK.get();
            let hint = tr!("Logic functions don't act on the recorded flight (no questions, nothing sent, no sounds or HUD texts from them). Untick to watch them run on the log as they would live; vehicle commands are still never sent.");
            if ui.checkbox(&mut pause, tr!("Pause logic functions")).on_hover_text(hint).changed() {
                PAUSE_IN_PLAYBACK.set(&pause);
            }
            let mut smooth = PLAYBACK_SMOOTHING.get();
            let hint = tr!("The HUD glides between the logged values of the attitude (horizon, heading), instead of stepping at each one. Untick to see each value as logged.");
            if ui.checkbox(&mut smooth, tr!("Smooth playback")).on_hover_text(hint).changed() {
                PLAYBACK_SMOOTHING.set(&smooth);
            }
        });
    }

    fn slider(&mut self, ui: &mut Ui, t: Theme, r: &mut Review, s: &PlaybackStatus, position: f64) {
        let end = s.duration.max(0.001);
        let marks = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover()).0;
        ui.add_space(-8.0);
        let mut to = position.min(end);
        let bar = ui
            .scope(|ui| {
                ui.spacing_mut().slider_width = ui.available_width();
                ui.visuals_mut().selection.bg_fill = t.accent;
                ui.add(Slider::new(&mut to, 0.0..=end).step_by(0.1).show_value(false).trailing_fill(true))
            })
            .inner
            .on_hover_text(tr!("Drag to move in the log"));
        if bar.dragged() {
            self.dragging = Some(to);
        } else if let Some(to) = self.dragging.take() {
            self.seek(r, s, to);
        } else if bar.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowRight)) {
            // Not whenever it `changed`: it does by itself, rounding the position to its step.
            self.seek(r, s, to);
        }
        if s.duration <= 0.0 {
            return;
        }
        // Over where the handle would be: its center travels from its radius in from each end.
        let track = bar.rect.x_range().shrink(bar.rect.height() / 2.5);
        let mut go = None;
        for b in r.bookmarks_of(&s.path) {
            let x = egui::lerp(track, (b.time / end).clamp(0.0, 1.0) as f32);
            let font = FontId::proportional(10.0);
            let n = ui.painter().layout_no_wrap(b.n.to_string(), font, t.bg_panel);
            let width = (n.size().x + 6.0).max(16.0);
            let mark = Rect::from_center_size(pos2(x, marks.top() + 7.0), vec2(width, 14.0));
            let m = ui.interact(mark, ui.scope_id().with(("mark", b.n)), Sense::click());
            m.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Bookmark {n}", n = b.n)));
            ui.painter().rect_filled(mark, 2.0, t.warn);
            ui.painter()
                .galley(Align2::CENTER_CENTER.align_size_within_rect(n.size(), mark).min, n, t.bg_panel);
            if m.on_hover_text(tr!("Bookmark {n} ({at}): play from here", n = b.n, at = clock(b.time)))
                .clicked()
            {
                go = Some(b.time);
            }
        }
        if let Some(time) = go {
            self.seek(r, s, time);
        }
    }

    fn bookmarks(&mut self, ui: &mut Ui, t: Theme, r: &mut Review, s: &PlaybackStatus) {
        let (mut go, mut remove) = (None, None);
        if r.bookmarks_of(&s.path).is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for b in r.bookmarks_of(&s.path) {
                let at = clock(b.time);
                let mut text = LayoutJob::default();
                text.append(&b.n.to_string(), 0.0, TextFormat::simple(theme::bold(t.font_size), t.warn));
                text.append(&at, 7.0, TextFormat::simple(FontId::proportional(t.font_size), t.text));
                // Both on one line.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let hint = tr!("Play from bookmark {n} ({at})", n = b.n, at);
                    if ui.add(Button::new(text).min_size(vec2(0.0, 24.0))).on_hover_text(hint).clicked() {
                        go = Some(b.time);
                    }
                    let x = Button::new(RichText::new("✕").size(11.0));
                    if ui.add_sized([22.0, 20.0], x).on_hover_text(tr!("Remove this bookmark")).clicked() {
                        remove = Some(b.n);
                    }
                });
            }
        });
        if let Some(time) = go {
            self.seek(r, s, time);
        }
        if let Some(n) = remove {
            r.remove_bookmark(&s.path, n);
        }
    }
}

fn file(ui: &mut Ui, t: Theme, s: &PlaybackStatus) {
    let mut text = LayoutJob::default();
    text.append(&file_name(Path::new(&s.path)), 0.0, TextFormat::simple(theme::bold(t.font_size), t.text));
    let small = TextFormat {
        valign: Align::BOTTOM,
        ..TextFormat::simple(FontId::proportional(11.0), t.text_muted)
    };
    let recorded = format!(
        "{} · {}",
        tr!("recorded {when}", when = date_time(s.start_time)),
        message_count(s.messages.into())
    );
    text.append(&recorded, 4.0, small);
    ui.add(Label::new(text).truncate()).on_hover_text(&s.path);
}

/// Those offered, and the one set some other way.
fn speeds(now: f64) -> Vec<f64> {
    let mut all = SPEEDS.to_vec();
    if !all.contains(&now) {
        all.push(now);
        all.sort_by(f64::total_cmp);
    }
    all
}

/// "1:02:03", "2:03".
fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Shape};
    use mcs_vehicle::hub::Hub;

    use super::*;
    use crate::synth;
    use mcs_pages::messages::Inbox;

    #[test]
    fn times_and_speeds() {
        assert_eq!([clock(123.9), clock(3723.0), clock(-1.0)], ["2:03", "1:02:03", "0:00"]);
        assert_eq!(speeds(1.0), SPEEDS);
        assert_eq!(speeds(3.0)[4], 3.0);
    }

    struct Bench {
        ctx: egui::Context,
        r: Review,
        panel: PlaybackPanel,
        /// Every text drawn last, and where.
        texts: Vec<(String, Rect)>,
        /// Of the slider: under the bookmarks' strip.
        size: egui::Vec2,
    }

    fn collect(s: &Shape, to: &mut Vec<(String, Rect)>) {
        match s {
            Shape::Text(t) => to.push((t.galley.text().into(), t.visual_bounding_rect())),
            Shape::Vec(all) => all.iter().for_each(|s| collect(s, to)),
            _ => {}
        }
    }

    impl Bench {
        fn frame(&mut self, events: Vec<Event>) {
            self.r.poll();
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                ..Default::default()
            };
            let (panel, r) = (&mut self.panel, &mut self.r);
            let mut out = self.ctx.run_ui(input, |ui| panel.ui(ui, r));
            out.textures_delta.clear();
            self.texts.clear();
            out.shapes.iter().for_each(|s| collect(&s.shape, &mut self.texts));
        }

        fn find(&self, text: &str) -> Pos2 {
            let found = self.texts.iter().find(|(s, _)| s == text);
            found.unwrap_or_else(|| panic!("{text:?} not among {:?}", self.texts)).1.center()
        }

        fn button(pos: Pos2, pressed: bool) -> Event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }
        }

        fn click(&mut self, text: &str) {
            self.frame(vec![]);
            let at = self.find(text);
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![Self::button(at, true)]);
            self.frame(vec![Self::button(at, false)]);
        }

        fn wait(&mut self, what: &str, ok: impl Fn(&Review) -> bool) {
            let from = Instant::now();
            while !ok(&self.r) {
                assert!(from.elapsed() < Duration::from_secs(20), "{what}: {:?}", self.r.playback);
                std::thread::sleep(Duration::from_millis(5));
                self.frame(vec![]);
            }
        }
    }

    #[test]
    fn a_log_is_played_moved_in_bookmarked_and_stopped() {
        let dir = std::env::temp_dir().join(format!("mcs-native-playback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("a.bin");
        std::fs::write(&log, synth::log(60.0, 10)).unwrap();
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let hub = Arc::new(Hub::new(|_| {}));
        hub.play_log(&log, 0.0, false).unwrap();
        let mut b = Bench {
            r: Review::new(hub, Inbox::default(), &ctx),
            ctx,
            panel: PlaybackPanel::default(),
            texts: Vec::new(),
            size: vec2(900.0, 500.0),
        };
        let status = |r: &Review| r.playback.clone().unwrap();
        b.wait("loaded", |r| r.playback.is_some());
        b.click("▶ Play");
        b.wait("playing", |r| status(r).playing && status(r).position > 0.05);
        b.click("⏸ Pause");
        b.wait("paused", |r| !status(r).playing);

        // The slider: nothing is asked of the player until it is let go.
        let (before, end) = (status(&b.r), status(&b.r).duration);
        let bar = b.find("+ Bookmark").y + 12.0 + 8.0 + 16.0 + 10.0;
        let (from, to) = (pos2(20.0, bar), pos2(450.0, bar));
        b.frame(vec![Event::PointerMoved(from)]);
        b.frame(vec![Bench::button(from, true)]);
        b.frame(vec![Event::PointerMoved(to)]);
        assert!(b.panel.dragging.is_some(), "the slider is at {bar}");
        std::thread::sleep(Duration::from_millis(50));
        b.frame(vec![]);
        assert_eq!(status(&b.r).epoch, before.epoch);
        b.frame(vec![Bench::button(to, false)]);
        b.wait("moved", |r| status(r).epoch != before.epoch && (status(r).position - end / 2.0).abs() < 1.0);

        b.click("+ Bookmark");
        assert_eq!(b.r.bookmarks_of(&log.display().to_string()).len(), 1);
        b.click("⟲ 10 s");
        b.wait("back", |r| (status(r).position - (end / 2.0 - 10.0)).abs() < 1.0);
        b.click("⏮");
        b.wait("at the start", |r| status(r).position < 0.5);
        // Its mark over the slider.
        b.click("1");
        b.wait("at the bookmark", |r| (status(r).position - end / 2.0).abs() < 1.0);
        b.click("✕");
        assert!(b.r.bookmarks_of(&log.display().to_string()).is_empty());

        // On unless unticked.
        assert!(PAUSE_IN_PLAYBACK.get());
        b.click("Pause logic functions");
        assert!(!PAUSE_IN_PLAYBACK.get());
        PAUSE_IN_PLAYBACK.reset();

        b.click("■ Stop");
        b.wait("stopped", |r| r.playback.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
