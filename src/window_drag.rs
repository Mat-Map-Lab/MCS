//! A tab or a group dragged from one MCS window into another. While a button is held the system gives
//! the pointer to the window it was pressed in, also outside of it: that one says where on the desktop
//! the pointer is ([`Carried`]), and the window there shades the place and takes the panels.

use eframe::egui::{self, Pos2, Rect, Ui, ViewportId};
use egui_tiles::{Container, Tabs, Tile, TileId, Tree};

use crate::dock::{Dock, Pane, Screen};
use crate::popout::Popout;
use crate::tile_drop::{self, Drop};
use crate::tiling::{self, Behavior};

/// The main window (None), or a panel's.
pub type WindowId = Option<u64>;

pub struct Carried {
    pub from: WindowId,
    /// In that window's tree.
    pub tile: TileId,
    pub over: WindowId,
    /// On the desktop, in pixels.
    pub at: Pos2,
    pub title: String,
    pub released: bool,
    /// Frames since its window last told.
    pub age: u8,
}

/// A window on the desktop, its inside in pixels.
#[derive(Clone, Copy)]
pub struct Seen {
    pub id: WindowId,
    pub rect: Rect,
    /// The highest is in front.
    pub height: (bool, u64),
}

/// This window's inside in pixels, when it is one of its own and its place is known (not on Wayland).
pub fn inside(ui: &Ui, main: bool) -> Option<Rect> {
    if !main && ui.ctx().viewport_id() == ViewportId::ROOT {
        return None;
    }
    ui.input(|i| {
        let v = i.viewport();
        v.inner_rect.filter(|_| v.minimized != Some(true)).map(|r| r * i.pixels_per_point())
    })
}

/// The window in front there.
pub fn over(windows: &[Seen], at: Pos2) -> Option<WindowId> {
    let there = windows.iter().filter(|w| w.rect.contains(at));
    there.max_by_key(|w| w.height).map(|w| w.id)
}

/// Where the pointer is on the desktop, while something is dragged with it.
pub fn pointer(ui: &Ui, inside: Rect) -> Option<Pos2> {
    ui.input(|i| {
        let held = i.pointer.any_down() || i.pointer.any_released();
        let at = i.pointer.interact_pos().filter(|_| held)?;
        Some(inside.min + at.to_vec2() * i.pixels_per_point())
    })
}

impl Carried {
    /// What was dragged in this window's frame, if it is over another one.
    pub fn told<F: FnMut(&mut Ui, &crate::dock::Place)>(
        ui: &Ui,
        b: &Behavior<'_, F>,
        tree: &Tree<Pane>,
        from: WindowId,
        over: Option<WindowId>,
        at: Option<Pos2>,
    ) -> Option<Self> {
        let (tile, over) = b.carried.zip(over.filter(|o| *o != from))?;
        let first = inside_of(tree, tile).0;
        Some(Self {
            from,
            tile,
            over,
            at: at?,
            title: first.first().map(|p| b.title(p)).unwrap_or_default(),
            released: ui.input(|i| i.pointer.any_released()),
            age: 0,
        })
    }

    /// In the window it is over, in its points.
    pub fn local(&self, me: WindowId, ui: &Ui, inside: Option<Rect>) -> Option<Pos2> {
        let inside = inside.filter(|_| self.over == me)?;
        Some(((self.at - inside.min) / ui.pixels_per_point()).to_pos2())
    }
}

/// The panels of a tile, and the one in front.
fn inside_of(tree: &Tree<Pane>, tile: TileId) -> (Vec<Pane>, Option<Pane>) {
    match tree.tiles.get(tile) {
        Some(Tile::Pane(p)) => (vec![p.clone()], Some(p.clone())),
        Some(Tile::Container(c)) => {
            let front = if let Container::Tabs(t) = c { t.active } else { None };
            let panes = tiling::panes(tree).into_iter();
            let mine = panes.filter(|(id, _)| tile_drop::is_in(tree, *id, tile)).map(|p| p.1);
            (mine.collect(), front.and_then(|f| tree.tiles.get_pane(&f)).cloned())
        }
        None => (Vec::new(), None),
    }
}

impl Dock {
    /// Where MCS's windows are, as last drawn.
    pub(crate) fn seen(&self) -> Vec<Seen> {
        let focused = |id: WindowId| self.focused.iter().position(|f| *f == id).map_or(0, |i| i as u64 + 1);
        let main = self.inside.map(|rect| Seen {
            id: None,
            rect,
            height: (false, focused(None)),
        });
        let window = |p: &Popout| {
            // Those kept on top are in the order they were popped out.
            let height = if p.on_top { (true, p.id) } else { (false, focused(Some(p.id))) };
            Some(Seen {
                id: Some(p.id),
                rect: p.inside?,
                height,
            })
        };
        main.into_iter().chain(self.popouts.iter().filter_map(window)).collect()
    }

    /// This window has the focus now: the last of [`Dock::focused`].
    pub(crate) fn note_focus(&mut self, id: WindowId) {
        if self.focused.last() != Some(&id) {
            self.focused.retain(|f| *f != id && f.is_none_or(|f| self.popouts.iter().any(|p| p.id == f)));
            self.focused.push(id);
        }
    }

    /// At the end of a frame.
    pub(crate) fn settle_drag(&mut self) {
        let Some(d) = &mut self.carried else { return };
        if d.landing.is_none() && d.carried.age == 0 {
            d.carried.age = 1;
            return;
        }
        // Let go here, or its window tells no more.
        if let Some(Drag { carried, landing: Some(to) }) = self.carried.take() {
            self.land(&carried, to);
        }
    }

    fn window(&mut self, id: WindowId) -> Option<&mut Popout> {
        self.popouts.iter_mut().find(|p| Some(p.id) == id)
    }

    fn screen_in(&self, id: WindowId) -> Option<Screen> {
        match id {
            None => Some(self.screen),
            Some(id) => self.popouts.iter().find(|p| p.id == id).map(|p| p.screen),
        }
    }

    /// The screen's own layout gets what its window has now.
    fn sync_window(&mut self, id: WindowId) {
        if let Some(p) = self.popouts.iter().find(|p| Some(p.id) == id)
            && let Some(t) = self.trees.get_mut(&p.screen)
        {
            p.sync(t);
        }
    }

    /// Move the panels carried to the window they were let go over; None: no place there yet.
    fn land(&mut self, c: &Carried, to: Option<Drop>) {
        let Some((from, into)) = self.screen_in(c.from).zip(self.screen_in(c.over)) else {
            return;
        };
        let source = match self.window(c.from) {
            Some(p) => &mut p.tree,
            None => self.tree_of(from),
        };
        let (panes, front) = inside_of(source, c.tile);
        if panes.is_empty() {
            return;
        }
        source.remove_recursively(c.tile);
        self.sync_window(c.from);

        let mut moved = Vec::new();
        let mut active = None;
        for old in panes {
            let new = if from == into { old.clone() } else { self.settle_on(into, &old, c.over) };
            if from != into && crate::maps::is_map(old.panel) {
                self.opened.push(((into, new.clone()), Some((from, old.clone()))));
            }
            if front.as_ref() == Some(&old) {
                active = Some(new.clone());
            }
            moved.push(new);
        }
        let target = match self.window(c.over) {
            Some(p) => &mut p.tree,
            None => self.tree_of(into),
        };
        place(target, moved, to);
        target.make_active(|_, t| matches!(t, Tile::Pane(p) if Some(p) == active.as_ref()));
        self.sync_window(c.over);
        self.hud_shape.remove(&from);
        self.hud_shape.remove(&into);
    }

    /// Make room for a panel of another screen: which copy it is there.
    fn settle_on(&mut self, screen: Screen, pane: &Pane, window: WindowId) -> Pane {
        if pane.panel.is_multi() {
            let taken = self.holds_on(screen, pane);
            return if taken {
                crate::screens::another(pane.panel, &pane.copy)
            } else {
                pane.clone()
            };
        }
        // One of a kind: from where it is there, and not in two windows.
        let others = self.popouts.iter().filter(|p| Some(p.id) != window && p.screen != screen);
        let elsewhere: Vec<u64> = others.filter(|p| tiling::panes(&p.tree).iter().any(|q| q.1 == *pane)).map(|p| p.id).collect();
        elsewhere.into_iter().filter(|_| window.is_some()).for_each(|id| self.close_window(id));
        let remove = |t: &mut Tree<Pane>| {
            let there = tiling::panes(t).into_iter().find(|q| q.1 == *pane);
            there.map(|q| t.remove_recursively(q.0));
        };
        self.popouts.iter_mut().filter(|p| p.screen == screen).for_each(|p| remove(&mut p.tree));
        remove(self.tree_of(screen));
        pane.clone()
    }
}

/// `to`'s tile may be gone: a panel of a kind was taken from there.
fn place(tree: &mut Tree<Pane>, panes: Vec<Pane>, to: Option<Drop>) {
    let Some(to) = to.filter(|t| tree.tiles.get(t.host()).is_some_and(|t| matches!(t, Tile::Container(_)))) else {
        panes.into_iter().for_each(|p| tiling::insert(tree, p, None));
        return;
    };
    let tiles: Vec<TileId> = panes.into_iter().map(|p| tree.tiles.insert_pane(p)).collect();
    let tile = match tiles.as_slice() {
        [one] => *one,
        _ => tree.tiles.insert_container(Container::Tabs(Tabs::new(tiles))),
    };
    tile_drop::drop_at(tree, tile, to);
    tree.simplify(&egui_tiles::SimplificationOptions {
        all_panes_must_have_tabs: true,
        flatten_tabs_in_tabs: true,
        ..Default::default()
    });
}

/// What another window's drag is doing in this one, once this one is drawn.
pub fn guest(tree: &Tree<Pane>, ui: &Ui, bar: f32, at: Pos2, title: &str) -> Option<Drop> {
    let to = tile_drop::guest(tree, ui, bar, at);
    ui.set_cursor_icon(egui::CursorIcon::Grabbing);
    let t = crate::theme::of(ui.ctx());
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carried")));
    let text = p.layout_no_wrap(title.into(), egui::FontId::proportional(t.font_size), t.text);
    let r = Rect::from_center_size(at, text.size() + egui::vec2(12.0, 8.0));
    p.rect(r, 4.0, t.bg_raised, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    p.galley(r.min + egui::vec2(6.0, 4.0), text, t.text);
    to
}

/// [`Carried`], and where it lands once it was let go (None in it: a window without panels).
pub struct Drag {
    pub carried: Carried,
    pub landing: Option<Option<Drop>>,
}

/// After a window was drawn: what it told of its own drag, and where in it another's would land.
pub fn note(drag: &mut Option<Drag>, told: Option<Carried>, to: Option<Option<Drop>>) {
    if let Some(carried) = told {
        *drag = Some(Drag { carried, landing: None });
    } else if let Some((d, to)) = drag.as_mut().zip(to)
        && d.carried.released
    {
        d.landing = Some(to);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{pos2, vec2};
    use egui_tiles::LinearDir;

    use super::*;
    use crate::dock::Panel;

    fn count(d: &mut Dock, s: Screen, p: Panel) -> usize {
        tiling::panes(d.tree_of(s)).iter().filter(|q| q.1.panel == p).count()
    }

    fn carry(from: WindowId, tile: TileId, over: WindowId) -> Carried {
        Carried {
            from,
            tile,
            over,
            at: Pos2::ZERO,
            title: String::new(),
            released: true,
            age: 0,
        }
    }

    fn tile(t: &Tree<Pane>, p: Panel) -> TileId {
        tiling::panes(t).into_iter().find(|q| q.1.panel == p).unwrap().0
    }

    #[test]
    fn the_window_in_front_takes_it() {
        let r = |x: f32| Rect::from_min_size(pos2(x, 0.0), vec2(100.0, 100.0));
        let seen = |id, rect, height| Seen { id, rect, height };
        let all = [
            seen(None, r(0.0), (false, 3)),
            seen(Some(1), r(50.0), (false, 2)),
            seen(Some(2), r(80.0), (true, 2)),
            seen(Some(3), r(85.0), (true, 3)),
        ];
        assert_eq!(over(&all, pos2(60.0, 5.0)), Some(None), "the main window was used last");
        assert_eq!(over(&all, pos2(82.0, 5.0)), Some(Some(2)), "kept on top");
        assert_eq!(over(&all, pos2(90.0, 5.0)), Some(Some(3)), "the newest of those");
        assert_eq!(over(&all, pos2(120.0, 5.0)), Some(Some(3)));
        assert_eq!(over(&all, pos2(300.0, 5.0)), None);
    }

    #[test]
    fn a_panel_goes_to_a_window_and_back() {
        let mut d = Dock::new(None);
        let quick = d.find(Panel::Quick).unwrap();
        d.pop_out(Screen::Flight, quick);
        let id = Some(d.popouts[0].id);
        let status = d.find(Panel::Status).unwrap();
        let group = d.popouts[0].tree.root().unwrap();
        let beside = Drop::Beside(group, LinearDir::Horizontal, true);
        d.land(&carry(None, status, id), Some(beside));
        assert_eq!(tiling::panes(&d.popouts[0].tree).len(), 2);
        assert_eq!(count(&mut d, Screen::Flight, Panel::Status), 1, "still this screen's");
        // Back, beside the map: a tab there, and seen.
        let status = tile(&d.popouts[0].tree, Panel::Status);
        let map = d.find(Panel::Map).unwrap();
        let group = d.tree().tiles.parent_of(map).unwrap();
        d.land(&carry(id, status, None), Some(Drop::Into(group, 0)));
        assert_eq!(tiling::panes(&d.popouts[0].tree).len(), 1);
        assert_eq!(count(&mut d, Screen::Flight, Panel::Status), 1);
        assert!(d.shows_here(Panel::Status));
        // The window's last one: with it the window goes.
        let quick = tile(&d.popouts[0].tree, Panel::Quick);
        d.land(&carry(id, quick, None), Some(Drop::Into(group, 0)));
        assert!(tiling::panes(&d.popouts[0].tree).is_empty() && d.shows_here(Panel::Quick));
        d.close_windows();
        assert_eq!(count(&mut d, Screen::Flight, Panel::Quick), 1);
    }

    #[test]
    fn a_panel_goes_to_another_screen() {
        let mut d = Dock::new(None);
        d.add(Panel::Joystick, None);
        for p in [Panel::Hud, Panel::Joystick] {
            let t = d.find(p).unwrap();
            d.pop_out(Screen::Flight, t);
        }
        let (hud, joystick) = (Some(d.popouts[0].id), Some(d.popouts[1].id));
        d.screen = Screen::Simulate;
        let group = |d: &mut Dock| {
            let map = d.find(Panel::Map).unwrap();
            d.tree().tiles.parent_of(map).unwrap()
        };
        // SIMULATE has one of each. A HUD may be there twice, the Joystick once.
        let (to, t) = (group(&mut d), tile(&d.popouts[0].tree, Panel::Hud));
        d.land(&carry(hud, t, None), Some(Drop::Into(to, 0)));
        assert_eq!(count(&mut d, Screen::Simulate, Panel::Hud), 2);
        let names = tiling::titles(d.tree());
        assert!(names.values().any(|n| n == "HUD 2"), "{names:?}");
        let (to, t) = (group(&mut d), tile(&d.popouts[1].tree, Panel::Joystick));
        d.land(&carry(joystick, t, None), Some(Drop::Into(to, 0)));
        assert_eq!(count(&mut d, Screen::Simulate, Panel::Joystick), 1);
        assert!(d.shows_here(Panel::Joystick));
        for p in [Panel::Hud, Panel::Joystick] {
            assert_eq!(count(&mut d, Screen::Flight, p), 0, "{p:?} was moved");
        }
    }

    #[test]
    fn a_group_joins_the_tabs_it_is_dropped_on() {
        let mut d = Dock::new(None);
        let quick = d.find(Panel::Quick).unwrap();
        let group = d.tree().tiles.parent_of(quick).unwrap();
        let tabs = d.tree().tiles.get_container(group).unwrap().num_children();
        d.pop_out(Screen::Flight, group);
        let id = Some(d.popouts[0].id);
        let root = d.popouts[0].tree.root().unwrap();
        let map = d.find(Panel::Map).unwrap();
        let to = d.tree().tiles.parent_of(map).unwrap();
        let had = d.tree().tiles.get_container(to).unwrap().num_children();
        d.land(&carry(id, root, None), Some(Drop::Into(to, had)));
        assert_eq!(d.tree().tiles.get_container(to).unwrap().num_children(), had + tabs);
        assert!(d.shows_here(Panel::Quick), "the tab that was in front still is");
    }
}
