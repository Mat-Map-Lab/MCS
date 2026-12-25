//! What keeps one broken part of the window from ending MCS, and the vehicle's link with it: each
//! part of a frame outside the panels is caught when it panics, tried again at once, after 2 s and
//! after 5 s (as the earlier app reloaded its page), then left off.
//!
//! A part tried again starts from the next frame, which has none of this one's clicks and keys, and
//! what a part takes to do is taken before it is done: so nothing is sent or written twice.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Context, Layout, RichText, Ui, vec2};

use crate::App;
use crate::dock::{Panel, Screen};
use crate::theme;
use crate::toast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Look,
    Saved,
    Telemetry,
    Messages,
    Review,
    Link,
    Mission,
    Params,
    Hud,
    VehicleLists,
    VehiclePages,
    PlanChecks,
    PlanKept,
    Services,
    Keys,
    TopBar,
    /// The frame of VEHICLE or SETTINGS; their pages are caught in there.
    Pages(Screen),
    /// How a screen's panels are laid out; each panel is caught by itself.
    Layout(Screen),
    Panels,
    DebugBar,
    KmlQuestion,
    ParamQuestions,
    ServiceQuestions,
    Toasts,
    About,
    Report,
    EditMenu,
    NetQuestion,
    Closing,
    WindowPlace,
    /// Panels popped out: a window that breaks closes, and is never counted.
    Window,
}

impl Part {
    /// In plain words, to start a sentence; one thing or several.
    fn name(self) -> (String, bool) {
        let (name, many) = match self {
            Self::Look => ("The colors and units", true),
            Self::Saved => ("Loading a profile", false),
            Self::Telemetry => ("The vehicle's data on screen", false),
            Self::Messages => ("The list of messages", false),
            Self::Review => ("Log playback", false),
            Self::Link => ("The connection's messages", true),
            Self::Mission => ("Reading and writing missions", false),
            Self::Params => ("Following the vehicle's parameters", false),
            Self::Hud => ("The HUD's data", false),
            Self::VehicleLists => ("The vehicle's mission on the maps", false),
            Self::VehiclePages => ("The work of the VEHICLE pages", false),
            Self::PlanChecks => ("The plan's lines and checks", true),
            Self::PlanKept => ("Keeping the plan for the next start", false),
            Self::Services => ("The window's part of logic functions, joystick, RTK and plugins", false),
            Self::Keys => ("The planning keys (undo, delete)", true),
            Self::TopBar => ("The top bar", false),
            Self::Pages(s) => return (format!("The {} screen", s.title()), false),
            Self::Layout(s) => return (format!("The layout of the {} screen", s.title()), false),
            Self::Panels => ("The panels", true),
            Self::DebugBar => ("The debug bar", false),
            Self::KmlQuestion => ("Loading a KML file", false),
            Self::ParamQuestions => ("Questions about parameters", true),
            Self::ServiceQuestions => ("Questions of logic functions", true),
            Self::Toasts => ("Short messages like this one", true),
            Self::About => ("About MCS", false),
            Self::Report => ("Report an issue", false),
            Self::EditMenu => ("The right-click menu of text fields", false),
            Self::NetQuestion => ("Questions about downloads", true),
            Self::Closing => ("Asking before MCS closes", false),
            Self::Window => ("A window of its own", false),
            Self::WindowPlace => ("Keeping the window's layout", false),
        };
        (name.into(), many)
    }

    /// What it means while it is off, where that isn't plain.
    fn without(self) -> &'static str {
        match self {
            Self::Telemetry => " What the panels show of the vehicle is OLD.",
            Self::TopBar => " A plain one is in its place.",
            Self::Layout(_) => " The other screens still work, and RESET SCREENS may bring it back.",
            Self::Pages(_) => " The other screens still work.",
            Self::PlanKept => " Save the plan to a file.",
            Self::Services => " They go on by themselves; questions from the joystick are not shown.",
            Self::ParamQuestions => " What asks first can't be written.",
            _ => "",
        }
    }
}

/// Before the next try, by how often it failed; more often, and it is left off.
const WAITS: [Duration; 3] = [Duration::ZERO, Duration::from_secs(2), Duration::from_secs(5)];
/// Without a failure for this long, it counts from the start again.
const FORGET: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy)]
struct Failed {
    times: usize,
    last: Instant,
    /// Never twice in a frame: a frame drawn again has the same clicks.
    frame: u64,
    /// The line saying that it is off was closed.
    read: bool,
}

#[derive(Default)]
pub struct Guards {
    failed: BTreeMap<Part, Failed>,
}

impl Guards {
    pub fn may_run(&mut self, part: Part, now: Instant, frame: u64) -> bool {
        let Some(f) = self.failed.get(&part) else { return true };
        let since = now.saturating_duration_since(f.last);
        match WAITS.get(f.times - 1) {
            None => false,
            Some(_) if since >= FORGET => {
                self.failed.remove(&part);
                true
            }
            Some(wait) => f.frame != frame && since >= *wait,
        }
    }

    /// It panicked: what to say, and when it is tried again (never: None).
    fn note(&mut self, part: Part, now: Instant, frame: u64) -> (String, Option<Duration>) {
        let new = Failed {
            times: 0,
            last: now,
            frame,
            read: false,
        };
        let f = self.failed.entry(part).or_insert(new);
        (f.times, f.last, f.frame) = (f.times + 1, now, frame);
        let ((name, many), wait) = (part.name(), WAITS.get(f.times - 1).copied());
        let text = match wait {
            None => off_text(part),
            Some(Duration::ZERO) => {
                let was = if many { "were" } else { "was" };
                format!("{name} stopped working and {was} started again. If you just clicked something there, check whether it was done: it is not done again.")
            }
            Some(w) => format!("{name} stopped working again. Next try in {} s.", w.as_secs()),
        };
        (text, wait)
    }

    pub fn failed(&mut self, part: Part, ctx: &Context) {
        let (text, wait) = self.note(part, Instant::now(), ctx.cumulative_frame_nr());
        log::error!("caught a panic in {part:?}: {}", if wait.is_some() { "tried again" } else { "left off" });
        // What it had open may be what breaks it, and an answer half given is not to be used.
        egui::Popup::close_all(ctx);
        if let Some(w) = wait {
            toast::bad(ctx, text);
            ctx.request_repaint_after(w);
        } else {
            ctx.request_repaint();
        }
    }

    /// The layouts were reset: what broke may be gone.
    pub fn layouts_reset(&mut self) {
        self.failed.retain(|p, _| !matches!(p, Part::Layout(_)));
    }

    /// Those left off for good.
    pub fn off(&self) -> impl Iterator<Item = Part> + '_ {
        self.failed.iter().filter(|(_, f)| f.times > WAITS.len()).map(|(p, _)| *p)
    }

    /// Over the panels: what is off, until it is read. In colors of its own: the theme may be what broke.
    pub fn lines(&mut self, ui: &mut Ui) {
        let said: Vec<Part> = self.off().filter(|p| !self.failed[p].read).collect();
        for part in said {
            let frame = egui::Frame::new()
                .fill(Color32::from_rgb(0x5a, 0x1d, 0x1d))
                .inner_margin(egui::Margin::symmetric(10, 4));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let hide = ui.button("Hide").clicked();
                    ui.label(RichText::new(off_text(part)).color(Color32::WHITE));
                    if hide && let Some(f) = self.failed.get_mut(&part) {
                        f.read = true;
                    }
                });
            });
        }
    }
}

fn off_text(part: Part) -> String {
    let (name, many) = part.name();
    let (verb, it) = if many { ("are", "them") } else { ("is", "it") };
    format!("{name} stopped working and {verb} off.{} Restart MCS to use {it} again.", part.without())
}

/// To try this out, in a debug build: `MCS_BREAK=top_bar`, or `=top_bar:2` for the first two times
/// only; `layout` and `pages` are any screen's.
fn break_on_purpose(part: Part) {
    if !cfg!(debug_assertions) {
        return;
    }
    static LEFT: std::sync::Mutex<Option<(String, u32)>> = std::sync::Mutex::new(None);
    let mut left = LEFT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (name, times) = left.get_or_insert_with(|| {
        let v = std::env::var("MCS_BREAK").unwrap_or_default();
        let (name, times) = v.split_once(':').unwrap_or((&v, ""));
        (name.replace('_', "").to_lowercase(), times.parse().unwrap_or(u32::MAX))
    });
    let mine = format!("{part:?}").to_lowercase();
    if *times == 0 || name.is_empty() || mine.split('(').next() != Some(name.as_str()) {
        return;
    }
    *times -= 1;
    drop(left);
    panic!("broken on purpose: {part:?}");
}

/// In a popped-out window's frame.
pub fn break_window() {
    break_on_purpose(Part::Window);
}

/// Run `f`; None: it panicked.
pub fn catch<R>(part: Part, f: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(|| {
        let r = f();
        // After its work: what was clicked is under way by then.
        break_on_purpose(part);
        r
    }))
    .ok()
}

impl App {
    /// Do a part of the frame; None: it is off or waits, or it failed just now.
    pub(crate) fn part<R>(&mut self, ctx: &Context, part: Part, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if !self.guards.may_run(part, Instant::now(), ctx.cumulative_frame_nr()) {
            return None;
        }
        let r = catch(part, || f(self));
        if r.is_none() {
            self.guards.failed(part, ctx);
        }
        r
    }

    /// In place of the top bar: what is needed to fly on. It uses none of the top bar's code, and
    /// asks the link itself, not what the window last heard.
    pub(crate) fn plain_bar(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.bg_bar);
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let shown: Vec<Screen> = self.dock.screens.iter().filter(|e| !e.hidden).map(|e| e.screen).collect();
            egui::ScrollArea::horizontal()
                .id_salt("plain screens")
                .max_width((ui.available_width() - 200.0).max(100.0))
                .show(ui, |ui| {
                    for s in shown {
                        if ui.selectable_label(self.dock.screen == s, self.dock.label(s)).clicked() {
                            self.dock.screen = s;
                        }
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                self.connection.plain(ui, &self.commands.hub, &self.dock.kept.link);
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let now = self.commands.hub.snapshot();
            let v = crate::selected(Some(&now), self.selected).or(now.vehicles.first());
            let Some(v) = v else {
                ui.label("No vehicle");
                return;
            };
            let state = if !v.connected {
                "NO DATA"
            } else if v.armed {
                "ARMED"
            } else {
                "Disarmed"
            };
            ui.label(RichText::new(format!("Vehicle {}: {state}, {}", v.sysid, v.mode_name)).font(theme::bold(15.0)));
            if ui.button("Actions (RTL…)").on_hover_text("Go to the Actions panel").clicked() {
                let flight = self.guards.off().all(|p| p != Part::Layout(Screen::Flight));
                self.dock.screen = if flight { Screen::Flight } else { Screen::Simulate };
                self.dock.show(Panel::Actions, &[Panel::Quick, Panel::Status], Panel::Hud);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tried_again_at_once_after_2_and_5_seconds_then_left_off() {
        let mut g = Guards::default();
        let t = Instant::now();
        let at = |s: f32| t + Duration::from_secs_f32(s);
        let p = Part::TopBar;
        assert!(g.may_run(p, t, 1));
        assert!(g.note(p, t, 1).0.contains("started again"));
        assert!(!g.may_run(p, t, 1), "not in the same frame, drawn again with the same click");
        assert!(g.may_run(p, t, 2));
        assert_eq!(g.note(p, at(1.0), 2).1, Some(Duration::from_secs(2)));
        assert!(!g.may_run(p, at(2.9), 3) && g.may_run(p, at(3.1), 3));
        assert_eq!(g.note(p, at(3.1), 3).1, Some(Duration::from_secs(5)));
        assert!(!g.may_run(p, at(8.0), 4) && g.may_run(p, at(8.2), 4));
        let (text, wait) = g.note(p, at(8.2), 4);
        assert_eq!(
            text,
            "The top bar stopped working and is off. A plain one is in its place. Restart MCS to use it again."
        );
        assert!(wait.is_none() && !g.may_run(p, at(9000.0), 5), "for good");
        assert_eq!(g.off().collect::<Vec<_>>(), [p]);
    }

    #[test]
    fn each_part_has_its_own_count_and_five_good_minutes_clear_it() {
        let mut g = Guards::default();
        let t = Instant::now();
        for i in 0..4 {
            g.note(Part::Layout(Screen::Flight), t, i);
        }
        g.note(Part::Toasts, t, 9);
        g.note(Part::Toasts, t, 10);
        assert!(g.may_run(Part::Layout(Screen::Mission), t, 11) && g.may_run(Part::TopBar, t, 11));
        assert!(!g.may_run(Part::Toasts, t, 11));
        let later = t + FORGET;
        for i in 0..4 {
            g.note(Part::Layout(Screen::Flight), later, i);
        }
        g.layouts_reset();
        assert!(g.may_run(Part::Layout(Screen::Flight), later, 12));
        assert!(g.may_run(Part::Toasts, later, 12));
        assert_eq!(g.note(Part::Toasts, later, 12).1, Some(Duration::ZERO));
    }

    #[test]
    fn what_a_click_started_is_done_once() {
        let ctx = Context::default();
        let mut g = Guards::default();
        let (mut sent, mut runs) = (0, 0);
        let at = egui::pos2(20.0, 12.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let frames = [
            vec![],
            vec![egui::Event::PointerMoved(at)],
            vec![click(true)],
            vec![click(false)],
            vec![],
            vec![],
        ];
        for events in frames {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(200.0, 100.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                if !g.may_run(Part::TopBar, Instant::now(), ui.ctx().cumulative_frame_nr()) {
                    return;
                }
                runs += 1;
                let clicked = std::cell::Cell::new(false);
                let r = catch(Part::TopBar, || {
                    if ui
                        .put(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(80.0, 24.0)), egui::Button::new("RTL"))
                        .clicked()
                    {
                        clicked.set(true);
                        sent += 1;
                        panic!("made up");
                    }
                });
                if r.is_none() {
                    g.failed(Part::TopBar, ui.ctx());
                    // As the app does when the plan changed: the same frame, the same click.
                    ui.ctx().request_discard("test");
                }
            });
            out.textures_delta.clear();
        }
        assert_eq!(sent, 1);
        assert!(runs >= 6, "and it runs on: {runs}");
    }
}
