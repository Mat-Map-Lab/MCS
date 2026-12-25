//! A very fast click on a map is a click even when the mouse was already moving on to the next
//! place: it counts where the button went down, and the map isn't dragged. For that the pointer
//! stays where it was pressed for a moment; a drag then sets off gently and catches up with the
//! mouse, without a jump.

use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, Response, Vec2, ViewportId};

/// A press let go within this time (s) is a click.
const QUICK: f64 = 0.1;
/// Unless the pointer went further than this (points): a flick of the map.
const FAR: f32 = 60.0;
/// A drag has caught up with the mouse after this time (s).
const CATCH_UP: f64 = 0.12;

struct Hold {
    window: ViewportId,
    button: PointerButton,
    from: Pos2,
    since: f64,
    /// Where the pointer really is.
    now: Pos2,
}

/// A drag that began behind the mouse.
struct Behind {
    window: ViewportId,
    by: Vec2,
    since: f64,
    now: Pos2,
}

impl Behind {
    fn new(h: &Hold, now: Pos2, time: f64) -> Self {
        Self {
            window: h.window,
            by: now - h.from,
            since: time,
            now,
        }
    }

    /// Where the pointer is taken to be: slow at first and at the end.
    fn shown(&self, time: f64) -> Pos2 {
        let t = ((time - self.since) / CATCH_UP).clamp(0.0, 1.0) as f32;
        self.now - self.by * (1.0 - t * t * (3.0 - 2.0 * t))
    }
}

#[derive(Default)]
struct QuickClick {
    /// The window in which the pointer is over a map, as last drawn.
    over: Option<ViewportId>,
    hold: Option<Hold>,
    behind: Option<Behind>,
    /// Where the pointer went after a quick click, for the frame after the click's.
    after: Option<(ViewportId, Pos2)>,
}

/// `map`: this response is a map's. Call it whenever the map is drawn. `on_item`: the pointer is on
/// something that can be dragged itself, which then follows at once.
pub fn on(map: &Response, on_item: bool) {
    let plugin = map.ctx.plugin_or_default::<QuickClick>();
    if map.contains_pointer() && !on_item {
        plugin.lock().over = Some(map.ctx.viewport_id());
    }
}

impl eframe::egui::Plugin for QuickClick {
    fn debug_name(&self) -> &'static str {
        "quick click"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let (window, Some(time)) = (input.viewport_id, input.time) else { return };
        let over = self.over.take_if(|w| *w == window).is_some();
        let mut events = Vec::with_capacity(input.events.len() + 1);
        if let Some((_, p)) = self.after.take_if(|a| a.0 == window) {
            events.push(Event::PointerMoved(p));
        }
        // Held for longer: the drag begins.
        if let Some(h) = self.hold.take_if(|h| h.window == window && time - h.since >= QUICK) {
            self.behind = Some(Behind::new(&h, h.now, time));
        }
        if let Some(b) = self.behind.as_ref().filter(|b| b.window == window) {
            events.push(Event::PointerMoved(b.shown(time)));
        }
        for mut e in input.events.drain(..) {
            let hold = self.hold.as_mut().filter(|h| h.window == window);
            match (&mut e, hold) {
                (Event::PointerMoved(p), Some(h)) if h.from.distance(*p) <= FAR => {
                    h.now = *p;
                    continue;
                }
                (Event::PointerMoved(p), Some(_)) => {
                    let b = self.hold.take().map(|h| Behind::new(&h, *p, time));
                    *p = b.as_ref().map_or(*p, |b| b.shown(time));
                    self.behind = b;
                }
                (Event::PointerMoved(p), None) if self.behind.as_ref().is_some_and(|b| b.window == window) => {
                    if let Some(b) = &mut self.behind {
                        b.now = *p;
                        *p = b.shown(time);
                    }
                }
                (Event::PointerMoved(p), None) if self.after.is_some_and(|a| a.0 == window) => {
                    self.after = Some((window, *p));
                    continue;
                }
                (
                    Event::PointerButton {
                        pos, button, pressed: false, ..
                    },
                    Some(h),
                ) if *button == h.button => {
                    self.after = Some((window, std::mem::replace(pos, h.from)));
                    self.hold = None;
                }
                (
                    Event::PointerButton {
                        pos, button, pressed: true, ..
                    },
                    None,
                ) if over => {
                    self.after = None;
                    self.hold = Some(Hold {
                        window,
                        button: *button,
                        from: *pos,
                        since: time,
                        now: *pos,
                    });
                }
                (Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone | Event::WindowFocused(false), _) => {
                    self.hold.take_if(|h| h.window == window);
                    self.after.take_if(|a| a.0 == window);
                    self.behind.take_if(|b| b.window == window);
                }
                _ => {}
            }
            events.push(e);
        }
        input.events = events;
        self.behind.take_if(|b| b.window == window && time - b.since >= CATCH_UP);
        if self.behind.as_ref().is_some_and(|b| b.window == window) || self.after.is_some_and(|a| a.0 == window) {
            ctx.request_repaint_of(window);
        } else if let Some(h) = self.hold.as_ref().filter(|h| h.window == window) {
            let left = (QUICK - (time - h.since)).max(0.0);
            ctx.request_repaint_after_for(std::time::Duration::from_secs_f64(left), window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Modifiers, Rect, Sense, Vec2, pos2, vec2};

    /// A map that fills the window: where it was clicked, and how far it was dragged.
    struct Map {
        ctx: Context,
        time: f64,
        clicks: Vec<Pos2>,
        dragged: Vec2,
        /// The furthest it went in one frame.
        step: f32,
        on_item: bool,
    }

    impl Map {
        fn new() -> Self {
            let mut m = Self {
                ctx: Context::default(),
                time: 0.0,
                clicks: Vec::new(),
                dragged: Vec2::ZERO,
                step: 0.0,
                on_item: false,
            };
            m.frame(vec![Event::PointerMoved(pos2(100.0, 100.0))]);
            m.frame(vec![]);
            m
        }

        /// 10 ms later.
        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.01;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (clicks, dragged, step, on_item) = (&mut self.clicks, &mut self.dragged, &mut self.step, &self.on_item);
            let mut out = self.ctx.clone().run_ui(input, |ui| {
                let r = ui.allocate_rect(ui.max_rect(), Sense::click_and_drag());
                on(&r, *on_item);
                if r.clicked() {
                    clicks.extend(r.interact_pointer_pos());
                }
                if r.dragged() {
                    *dragged += r.drag_delta();
                    *step = step.max(r.drag_delta().length());
                }
            });
            out.textures_delta.clear();
        }

        fn button(&mut self, x: f32, pressed: bool) {
            self.frame(vec![Event::PointerButton {
                pos: pos2(x, 100.0),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn to(&mut self, x: f32) {
            self.frame(vec![Event::PointerMoved(pos2(x, 100.0))]);
        }
    }

    #[test]
    fn fast_clicks_on_the_way_are_clicks_where_they_were_pressed() {
        let mut m = Map::new();
        for x in [100.0, 200.0, 300.0] {
            m.to(x);
            m.button(x, true);
            (1..=5).for_each(|i| m.to(x + 9.0 * i as f32));
            m.button(x + 50.0, false);
        }
        m.frame(vec![]);
        assert_eq!(m.clicks, [100.0, 200.0, 300.0].map(|x| pos2(x, 100.0)));
        assert_eq!(m.dragged, Vec2::ZERO);
        // The pointer is where the mouse is again.
        assert_eq!(m.ctx.input(|i| i.pointer.latest_pos()), Some(pos2(350.0, 100.0)));
    }

    /// 2 points a frame, for 0.4 s: no jump at the start, and the map is with the mouse at the end.
    #[test]
    fn a_drag_starts_smoothly_and_catches_up() {
        let mut m = Map::new();
        m.button(100.0, true);
        (1..=40).for_each(|i| m.to(100.0 + 2.0 * i as f32));
        let pointer = m.ctx.input(|i| i.pointer.latest_pos());
        assert_eq!(pointer, Some(pos2(180.0, 100.0)));
        // egui itself keeps the first few points, until it is sure of a drag.
        assert!((70.0..=80.0).contains(&m.dragged.x), "{}", m.dragged.x);
        assert!(m.step < 9.0, "{}", m.step);
        m.button(180.0, false);
        assert!(m.clicks.is_empty());
    }

    /// Moved a little, then held still: the map follows without another movement.
    #[test]
    fn a_drag_held_still_catches_up() {
        let mut m = Map::new();
        m.button(100.0, true);
        m.to(130.0);
        assert_eq!(m.dragged, Vec2::ZERO);
        (0..30).for_each(|_| m.frame(vec![]));
        assert_eq!(m.ctx.input(|i| i.pointer.latest_pos()), Some(pos2(130.0, 100.0)));
        assert!(m.dragged.x > 20.0 && m.step < 9.0, "{} {}", m.dragged.x, m.step);
    }

    #[test]
    fn a_flick_is_a_drag() {
        let mut m = Map::new();
        m.button(100.0, true);
        m.to(140.0);
        m.to(180.0);
        m.to(200.0);
        m.button(200.0, false);
        m.frame(vec![]);
        assert!(m.clicks.is_empty());
        assert_eq!(m.ctx.input(|i| i.pointer.latest_pos()), Some(pos2(200.0, 100.0)));
    }

    #[test]
    fn an_item_follows_at_once() {
        let mut m = Map::new();
        m.on_item = true;
        m.frame(vec![]);
        m.button(100.0, true);
        m.to(110.0);
        assert_eq!(m.dragged, vec2(10.0, 0.0));
    }
}
