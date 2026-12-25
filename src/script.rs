//! `--do STEPS`: clicks and typing given on the command line, to try the window and take pictures
//! of it without touching this PC's mouse. Steps, a third of a second apart, separated by spaces:
//! `click:X,Y`, `hold:X,Y,MS`, `right:X,Y`, `double:X,Y`,
//! `drag:X,Y,X2,Y2`, `pan:X,Y,X2,Y2` (with the right button), `move:X,Y`, `scroll:X,Y,DOWN`, `type:text_with_underscores`,
//! `key:Enter`, `wait:MS`; `grab:X,Y,X2,Y2` is a drag that never lets go. X and Y in points.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, RawInput, TouchPhase, pos2, vec2};

pub struct Script {
    /// Each with the wait before it, ms.
    steps: VecDeque<(u64, Event)>,
    last: Instant,
}

impl Script {
    pub fn parse(s: &str) -> Option<Self> {
        let mut steps = VecDeque::new();
        // Time to start.
        let mut wait = 2500;
        for step in s.split_whitespace() {
            let (what, arg) = step.split_once(':')?;
            let n: Vec<f32> = arg.split(',').filter_map(|n| n.parse().ok()).collect();
            let at = |i: usize| Some(pos2(*n.get(i)?, *n.get(i + 1)?));
            let button = |pos, button, pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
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
                "wait" => wait = first + arg.parse::<u64>().ok()?,
                _ => return None,
            }
        }
        Some(Self { steps, last: Instant::now() })
    }

    /// And what it did has settled.
    pub fn is_done(&self) -> bool {
        self.steps.is_empty() && self.last.elapsed() > Duration::from_millis(1500)
    }

    /// What is due now, in place of the real pointer.
    pub fn feed(&mut self, input: &mut RawInput) {
        // Keys count too while the user works in another window.
        input.focused = true;
        input
            .events
            .retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. }));
        if let Some((wait, _)) = self.steps.front()
            && self.last.elapsed() >= Duration::from_millis(*wait)
            && let Some((_, e)) = self.steps.pop_front()
        {
            self.last = Instant::now();
            input.events.push(e);
        }
    }
}
