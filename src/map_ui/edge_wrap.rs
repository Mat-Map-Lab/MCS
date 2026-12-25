//! A map is dragged on without end: at its edge the mouse pointer jumps to the opposite one. The
//! rest of the app never sees the jump: for it the pointer went on, past the edge, until the button
//! is let go.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use eframe::egui::{Context, Event, Pos2, RawInput, Rect, Response, Vec2, ViewportCommand, ViewportId, pos2};

/// The pointer lands this far (points) inside the edge, clear of where it would jump back.
const INSIDE: f32 = 8.0;
/// Smaller maps (points): no jumps.
const LEAST: f32 = 100.0;
/// A pointer that didn't move after this time (s) can't be moved here (Wayland).
const GIVE_UP: f64 = 0.5;

/// Never move the PC's pointer: a script plays the mouse.
pub static OFF: AtomicBool = AtomicBool::new(false);

struct Jump {
    from: Pos2,
    to: Pos2,
    at: f64,
}

struct Drag {
    window: ViewportId,
    /// Where the pointer really is, and how far from there the app takes it to be.
    real: Pos2,
    ahead: Vec2,
    /// Asked for, not seen yet: movements from before it may still come.
    jump: Option<Jump>,
    /// The pointer can't be moved.
    stuck: bool,
    /// The map was still dragged in the last frame.
    going: bool,
}

#[derive(Default)]
struct EdgeWrap {
    drag: Option<Drag>,
    /// Where the pointer really is, for the frame after the one it is let go in.
    after: Option<(ViewportId, Pos2)>,
}

/// Where the pointer goes on from at an edge of `map`.
fn across(map: Rect, p: Pos2) -> Option<Pos2> {
    let axis = |v: f32, min: f32, max: f32| {
        if max - min < LEAST {
            v
        } else if v <= min + 1.0 {
            max - INSIDE
        } else if v >= max - 2.0 {
            min + INSIDE
        } else {
            v
        }
    };
    let to = pos2(axis(p.x, map.left(), map.right()), axis(p.y, map.top(), map.bottom()));
    (to != p).then_some(to)
}

/// `map` is being moved or turned with the mouse: call it in every frame of that.
pub fn on(map: &Response) {
    let ctx = &map.ctx;
    let (pointer, touch, time) = ctx.input(|i| (i.pointer.latest_pos(), i.any_touches(), i.time));
    let Some(pointer) = pointer.filter(|_| !touch && !OFF.load(Relaxed)) else {
        return;
    };
    let window = ctx.viewport_id();
    let plugin = ctx.plugin_or_default::<EdgeWrap>();
    let mut wrap = plugin.lock();
    let d = wrap.drag.get_or_insert(Drag {
        window,
        real: pointer,
        ahead: Vec2::ZERO,
        jump: None,
        stuck: false,
        going: true,
    });
    if d.window != window {
        return;
    }
    d.going = true;
    if d.jump.is_some() || d.stuck {
        return;
    }
    if let Some(to) = across(map.rect, d.real) {
        d.jump = Some(Jump { from: d.real, to, at: time });
        drop(wrap);
        ctx.send_viewport_cmd(ViewportCommand::CursorPosition(to));
    }
}

impl Drag {
    /// Where the app takes the pointer to be that really went to `p`.
    fn moved(&mut self, p: Pos2, time: f64) -> Pos2 {
        if let Some(j) = &self.jump {
            if p.distance(j.to) < p.distance(j.from) {
                self.ahead += j.from - j.to;
                self.jump = None;
            } else if time - j.at > GIVE_UP {
                (self.jump, self.stuck) = (None, true);
            }
        }
        self.real = p;
        p + self.ahead
    }
}

impl eframe::egui::Plugin for EdgeWrap {
    fn debug_name(&self) -> &'static str {
        "edge wrap"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let (window, Some(time)) = (input.viewport_id, input.time) else { return };
        let mut events = Vec::with_capacity(input.events.len() + 1);
        if let Some((_, p)) = self.after.take_if(|a| a.0 == window) {
            events.push(Event::PointerMoved(p));
        }
        // Over without a release (Escape).
        if let Some(d) = self.drag.take_if(|d| d.window == window && !std::mem::take(&mut d.going)) {
            events.push(Event::PointerMoved(d.real));
        }
        for mut e in input.events.drain(..) {
            let drag = self.drag.as_mut().filter(|d| d.window == window);
            match (&mut e, drag) {
                (Event::PointerMoved(p), Some(d)) => *p = d.moved(*p, time),
                (Event::PointerMoved(p), None) if self.after.is_some_and(|a| a.0 == window) => {
                    self.after = Some((window, *p));
                    continue;
                }
                (Event::PointerButton { pos, pressed, .. }, Some(d)) => {
                    let real = *pos;
                    *pos = d.moved(real, time);
                    if !*pressed {
                        self.after = (d.ahead != Vec2::ZERO).then_some((window, real));
                        self.drag = None;
                    }
                }
                (Event::PointerButton { .. }, None) => drop(self.after.take_if(|a| a.0 == window)),
                (Event::PointerGone | Event::WindowFocused(false), Some(_)) => self.drag = None,
                _ => {}
            }
            events.push(e);
        }
        input.events = events;
        if self.after.is_some_and(|a| a.0 == window) {
            ctx.request_repaint_of(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Modifiers, PointerButton, Sense, vec2};

    /// A map of 400 × 300 points at 100, 50 in a window, and the PC's pointer.
    struct Pc {
        ctx: Context,
        time: f64,
        pointer: Pos2,
        /// The pointer obeys.
        moves: bool,
        dragged: Vec2,
        jumps: usize,
    }

    const MAP: Rect = Rect {
        min: pos2(100.0, 50.0),
        max: pos2(500.0, 350.0),
    };

    impl Pc {
        fn new(moves: bool) -> Self {
            let mut pc = Self {
                ctx: Context::default(),
                time: 0.0,
                pointer: pos2(300.0, 200.0),
                moves,
                dragged: Vec2::ZERO,
                jumps: 0,
            };
            pc.by(Vec2::ZERO);
            pc.by(Vec2::ZERO);
            pc.button(true);
            pc
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.02;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let dragged = &mut self.dragged;
            let mut out = self.ctx.clone().run_ui(input, |ui| {
                let r = ui.allocate_rect(MAP, Sense::click_and_drag());
                if r.dragged() {
                    *dragged += r.drag_delta();
                    on(&r);
                }
            });
            out.textures_delta.clear();
            for c in out.viewport_output.values().flat_map(|v| &v.commands) {
                if let ViewportCommand::CursorPosition(p) = c {
                    self.jumps += 1;
                    if self.moves {
                        self.pointer = *p;
                    }
                }
            }
        }

        /// The hand moves the mouse.
        fn by(&mut self, d: Vec2) {
            self.pointer += d;
            self.frame(vec![Event::PointerMoved(self.pointer)]);
        }

        fn button(&mut self, pressed: bool) {
            self.frame(vec![Event::PointerButton {
                pos: self.pointer,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    #[test]
    fn a_drag_goes_on_past_every_edge() {
        for way in [vec2(-20.0, 0.0), vec2(20.0, 0.0), vec2(0.0, -20.0), vec2(0.0, 20.0), vec2(20.0, 20.0)] {
            let mut pc = Pc::new(true);
            (0..60).for_each(|_| pc.by(way));
            assert_eq!(pc.dragged, way * 60.0);
            assert!(pc.jumps >= 2 && MAP.expand(20.0).contains(pc.pointer), "{} jumps, at {}", pc.jumps, pc.pointer);
            // Let go, the app knows where it really is, and nothing moves.
            pc.button(false);
            pc.frame(vec![]);
            pc.by(vec2(1.0, 1.0));
            assert_eq!(pc.dragged, way * 60.0);
            assert_eq!(pc.ctx.input(|i| i.pointer.latest_pos()), Some(pc.pointer));
        }
    }

    /// Movements made before the jump arrive after it was asked for.
    #[test]
    fn late_movements_do_not_move_the_map_back() {
        let mut pc = Pc::new(true);
        (0..10).for_each(|_| pc.by(vec2(-20.0, 0.0)));
        assert_eq!((pc.jumps, pc.dragged.x), (1, -200.0));
        pc.frame(vec![Event::PointerMoved(pos2(95.0, 200.0))]);
        assert_eq!(pc.dragged.x, -205.0);
        pc.frame(vec![Event::PointerMoved(pc.pointer)]);
        assert_eq!((pc.jumps, pc.dragged.x), (1, -200.0));
        pc.by(vec2(-20.0, 0.0));
        assert_eq!(pc.dragged.x, -220.0);
    }

    #[test]
    fn where_the_pointer_cannot_be_moved_a_drag_is_as_ever() {
        let mut pc = Pc::new(false);
        (0..60).for_each(|_| pc.by(vec2(-10.0, 0.0)));
        assert_eq!((pc.jumps, pc.dragged.x), (1, -600.0));
    }
}
