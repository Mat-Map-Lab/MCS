//! `--do STEPS`: clicks and typing given on the command line, to try the window and take pictures
//! of it without touching this PC's mouse. Steps, a third of a second apart, separated by spaces:
//! `click:X,Y`, `touch:X,Y` (a finger), `hold:X,Y,MS`, `right:X,Y`, `double:X,Y`,
//! `drag:X,Y,X2,Y2`, `pan:X,Y,X2,Y2` (with the right button), `move:X,Y`, `scroll:X,Y,DOWN`, `type:text_with_underscores`,
//! `key:Enter`, `wait:MS`; `grab:X,Y,X2,Y2` is a drag that never lets go; `shift-drag` and `shift-grab` hold
//! Shift too. X and Y in points.
//! `see:text_with_underscores` waits until exactly that text is on screen, `press:text` clicks on it
//! then; one that doesn't come within a minute is an error in the log, and the steps go on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{
    Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase, pos2, vec2,
};

use crate::on_screen::OnScreen;

/// How long a text may take to appear.
const PATIENCE: Duration = Duration::from_secs(60);

/// Up to this long between press and release is meant as a click (`hold` steps take longer).
const CLICK: Duration = Duration::from_millis(800);

#[derive(Clone)]
enum Step {
    Do(Event),
    See(String),
    Press(String),
}

#[derive(Default)]
struct Steps(VecDeque<(u64, Step)>);

impl Steps {
    fn push_back(&mut self, (wait, e): (u64, Event)) {
        self.0.push_back((wait, Step::Do(e)));
    }

    fn extend(&mut self, all: impl IntoIterator<Item = (u64, Event)>) {
        all.into_iter().for_each(|e| self.push_back(e));
    }
}

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn is_pointer(e: &Event) -> bool {
    matches!(
        e,
        Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. } | Event::Touch { .. }
    )
}

fn finger(pos: Pos2, phase: TouchPhase) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(0),
        phase,
        pos,
        force: None,
    }
}

#[derive(Clone)]
pub struct Script {
    /// Each with the wait before it, ms.
    steps: VecDeque<(u64, Step)>,
    last: Instant,
    /// Given, but not read by the UI yet.
    unread: Option<Event>,
    /// Held (Shift): given again in every frame, as losing the focus lets go of it.
    held: Modifiers,
}

impl Script {
    pub fn parse(s: &str) -> Option<Self> {
        let mut steps = Steps::default();
        // Time to start.
        let mut wait = 2500;
        for step in s.split_whitespace() {
            let (what, arg) = step.split_once(':')?;
            let n: Vec<f32> = arg.split(',').filter_map(|n| n.parse().ok()).collect();
            let at = |i: usize| Some(pos2(*n.get(i)?, *n.get(i + 1)?));
            let first = std::mem::replace(&mut wait, 350);
            match what {
                "click" | "right" => {
                    let b = if what == "right" { PointerButton::Secondary } else { PointerButton::Primary };
                    let p = at(0)?;
                    steps.extend([(first, Event::PointerMoved(p)), (60, button(p, b, true)), (60, button(p, b, false))]);
                }
                "touch" => {
                    let (p, b) = (at(0)?, PointerButton::Primary);
                    steps.extend([
                        (first, finger(p, TouchPhase::Start)),
                        (0, Event::PointerMoved(p)),
                        (0, button(p, b, true)),
                        (60, finger(p, TouchPhase::End)),
                        (0, button(p, b, false)),
                        (0, Event::PointerGone),
                    ]);
                }
                "double" => {
                    let (p, b) = (at(0)?, PointerButton::Primary);
                    steps.push_back((first, Event::PointerMoved(p)));
                    steps.extend([true, false, true, false].map(|down| (40, button(p, b, down))));
                }
                "hold" => {
                    let (p, b, ms) = (at(0)?, PointerButton::Primary, *n.get(2)? as u64);
                    steps.extend([(first, Event::PointerMoved(p)), (60, button(p, b, true)), (ms, button(p, b, false))]);
                }
                "drag" | "pan" | "grab" | "shift-drag" | "shift-grab" => {
                    let shift = what.starts_with("shift");
                    if shift {
                        steps.push_back((0, Event::ModifiersChanged(Modifiers::SHIFT)));
                    }
                    let which = if what == "pan" { PointerButton::Secondary } else { PointerButton::Primary };
                    let (a, b) = (at(0)?, at(2)?);
                    steps.extend([(first, Event::PointerMoved(a)), (60, button(a, which, true))]);
                    steps.extend((1..=8).map(|i| (40, Event::PointerMoved(a.lerp(b, i as f32 / 8.0)))));
                    if !what.ends_with("grab") {
                        steps.push_back((60, button(b, which, false)));
                        if shift {
                            steps.push_back((60, Event::ModifiersChanged(Modifiers::NONE)));
                        }
                    }
                }
                "move" => steps.push_back((first, Event::PointerMoved(at(0)?))),
                "scroll" => {
                    let wheel = Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -*n.get(2)?),
                        phase: TouchPhase::Move,
                        source: MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    };
                    steps.extend([(first, Event::PointerMoved(at(0)?)), (60, wheel)]);
                }
                "type" => steps.push_back((first, Event::Text(arg.replace('_', " ")))),
                "key" => {
                    let key = Key::from_name(arg)?;
                    let press = |pressed| Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    };
                    steps.extend([(first, press(true)), (60, press(false))]);
                }
                "see" => steps.0.push_back((first, Step::See(arg.replace('_', " ")))),
                "press" => steps.0.push_back((first, Step::Press(arg.replace('_', " ")))),
                "wait" => wait = first + arg.parse::<u64>().ok()?,
                _ => return None,
            }
        }
        Some(Self {
            steps: steps.0,
            last: Instant::now(),
            unread: None,
            held: Modifiers::NONE,
        })
    }

    /// And what it did has settled.
    pub fn is_done(&self) -> bool {
        self.steps.is_empty() && self.last.elapsed() > Duration::from_millis(1500)
    }

    /// The UI is being drawn: it has what was given.
    pub fn was_read(&mut self) {
        self.unread = None;
    }

    /// What is due now, in place of the real pointer.
    pub fn feed(&mut self, ctx: &Context, input: &mut RawInput, screen: &OnScreen) {
        // Keys count too while the user works in another window.
        input.focused = true;
        input.events.retain(|e| !is_pointer(e));
        if self.held.any() {
            input.events.push(Event::ModifiersChanged(self.held));
        }
        // When a redraw comes late eframe draws nothing and gives the input again, and the script's own
        // was just taken out of it with the real pointer's.
        if let Some(e) = &self.unread {
            input.events.push(e.clone());
            return;
        }
        let waited = self.last.elapsed();
        let Some((wait, step)) = self.steps.front() else { return };
        let wait = Duration::from_millis(*wait);
        if waited < wait {
            return;
        }
        if let Step::See(text) | Step::Press(text) = step {
            let found = screen.find(text);
            if found.is_none() {
                if waited < wait + PATIENCE {
                    return;
                }
                log::error!("--do: no {text:?} on screen within {} s", PATIENCE.as_secs());
            }
            let press = matches!(step, Step::Press(_));
            self.steps.pop_front();
            if let Some(p) = found.filter(|_| press) {
                let click = |down| Step::Do(button(p, PointerButton::Primary, down));
                self.steps.push_front((60, click(false)));
                self.steps.push_front((60, click(true)));
                self.steps.push_front((0, Step::Do(Event::PointerMoved(p))));
            }
        } else if let Some((_, Step::Do(e))) = self.steps.pop_front() {
            if let Event::PointerButton { pressed: false, .. } = e {
                // egui takes a click by the time between press and release, and a slow PC may need longer
                // for the one frame between them.
                let longest = if wait <= CLICK { f64::INFINITY } else { CLICK.as_secs_f64() };
                ctx.options_mut(|o| o.input_options.max_click_duration = longest);
            }
            if let Event::ModifiersChanged(m) = e {
                self.held = m;
            }
            self.unread = Some(e.clone()).filter(is_pointer);
            input.events.push(e);
        }
        self.last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Rect, Sense};

    use super::*;

    #[test]
    fn a_click_is_given_until_the_ui_has_read_it() {
        let mut s = Script::parse("click:5,6").unwrap();
        s.steps.iter_mut().for_each(|s| s.0 = 0);
        let screen = OnScreen::default();
        let real = Event::PointerMoved(pos2(90.0, 90.0));
        let mut input = RawInput::default();
        // Twice without drawing: the input comes back, with what the real pointer did meanwhile.
        for _ in 0..2 {
            input.events.push(real.clone());
            s.feed(&Context::default(), &mut input, &screen);
            assert_eq!(input.events, [Event::PointerMoved(pos2(5.0, 6.0))]);
        }
        for down in [true, false] {
            s.was_read();
            input = RawInput::default();
            s.feed(&Context::default(), &mut input, &screen);
            assert_eq!(input.events, [button(pos2(5.0, 6.0), PointerButton::Primary, down)]);
        }
    }

    #[test]
    fn a_click_counts_however_slow_the_frames_and_a_hold_does_not() {
        for (steps, clicks) in [("click:20,20", 1), ("hold:20,20,900", 0)] {
            let ctx = Context::default();
            let mut s = Script::parse(steps).unwrap();
            let (screen, mut clicked) = (OnScreen::default(), 0);
            for frame in 0..8 {
                // Every step is due, and each frame takes a second.
                s.last = Instant::now() - Duration::from_secs(3);
                let mut input = RawInput {
                    time: Some(f64::from(frame)),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0))),
                    ..Default::default()
                };
                s.feed(&ctx, &mut input, &screen);
                let mut out = ctx.run_ui(input, |ui| {
                    s.was_read();
                    let r = ui.interact(ui.max_rect(), ui.scope_id().with("all"), Sense::click());
                    clicked += u32::from(r.clicked());
                });
                out.textures_delta.clear();
            }
            assert!(s.steps.is_empty());
            assert_eq!(clicked, clicks, "{steps}");
        }
    }
}
