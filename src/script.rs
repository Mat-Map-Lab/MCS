//! `--do STEPS`: clicks and typing given on the command line, to try the window and take pictures
//! of it without touching this PC's mouse. Steps, a third of a second apart, separated by spaces:
//! `click:X,Y`, `hold:X,Y,MS`, `right:X,Y`, `double:X,Y`,
//! `drag:X,Y,X2,Y2`, `pan:X,Y,X2,Y2` (with the right button), `move:X,Y`, `scroll:X,Y,DOWN`, `type:text_with_underscores`,
//! `key:Enter`, `wait:MS`; `grab:X,Y,X2,Y2` is a drag that never lets go. X and Y in points.
//! `see:text_with_underscores` waits until exactly that text is on screen, `press:text` clicks on it
//! then; one that doesn't come within a minute is an error in the log, and the steps go on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, TouchPhase, pos2, vec2};

use crate::on_screen::OnScreen;

/// How long a text may take to appear.
const PATIENCE: Duration = Duration::from_secs(60);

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
    matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. })
}

pub struct Script {
    /// Each with the wait before it, ms.
    steps: VecDeque<(u64, Step)>,
    last: Instant,
    /// Given, but not read by the UI yet.
    unread: Option<Event>,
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
                "double" => {
                    let (p, b) = (at(0)?, PointerButton::Primary);
                    steps.push_back((first, Event::PointerMoved(p)));
                    steps.extend([true, false, true, false].map(|down| (40, button(p, b, down))));
                }
                "hold" => {
                    let (p, b, ms) = (at(0)?, PointerButton::Primary, *n.get(2)? as u64);
                    steps.extend([(first, Event::PointerMoved(p)), (60, button(p, b, true)), (ms, button(p, b, false))]);
                }
                "drag" | "pan" | "grab" => {
                    let which = if what == "pan" { PointerButton::Secondary } else { PointerButton::Primary };
                    let (a, b) = (at(0)?, at(2)?);
                    steps.extend([(first, Event::PointerMoved(a)), (60, button(a, which, true))]);
                    steps.extend((1..=8).map(|i| (40, Event::PointerMoved(a.lerp(b, i as f32 / 8.0)))));
                    if what != "grab" {
                        steps.push_back((60, button(b, which, false)));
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
    pub fn feed(&mut self, input: &mut RawInput, screen: &OnScreen) {
        // Keys count too while the user works in another window.
        input.focused = true;
        input.events.retain(|e| !is_pointer(e));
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
            self.unread = Some(e.clone()).filter(is_pointer);
            input.events.push(e);
        }
        self.last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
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
            s.feed(&mut input, &screen);
            assert_eq!(input.events, [Event::PointerMoved(pos2(5.0, 6.0))]);
        }
        for down in [true, false] {
            s.was_read();
            input = RawInput::default();
            s.feed(&mut input, &screen);
            assert_eq!(input.events, [button(pos2(5.0, 6.0), PointerButton::Primary, down)]);
        }
    }
}
