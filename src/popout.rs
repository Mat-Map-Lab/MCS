//! Panels in windows of their own: real OS windows, for another monitor (never floating panes).
//!
//! The panels stay in their screen's layout, hidden, so the screen keeps their place and a saved
//! layout has them there; the window arranges them its own way until it is closed.
//!
//! The window has MCS's own title bar (`popout_bar`), and a tab bar only for more than one panel. Windows
//! kept on top stay in the order they were popped out, the newest above the others.

use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel, vec2};
use egui_tiles::{Container, Tabs, Tile, TileId, Tree};

use crate::dock::{Dock, Pane, Panel, Place, Screen};
use crate::popout_bar::{self, Bar};
use crate::tiling::{self, Act, Behavior};
use crate::window_drag::{self, Carried};
use mcs_ui::fit::{self, Fit};

/// A panel is still settling for this long after it, or another layout of it, first shows.
const FITTING: Duration = Duration::from_secs(1);
const LEAST: Vec2 = vec2(260.0, 112.0);

pub struct Popout {
    pub(crate) id: u64,
    pub(crate) screen: Screen,
    /// Its tabs in the screen's layout, hidden there.
    slot: TileId,
    /// Popped out as one tab of these: goes back there.
    home: Option<TileId>,
    pub(crate) tree: Tree<Pane>,
    size: Vec2,
    /// Where its panels were in the main window: it opens there.
    from: egui::Pos2,
    /// Its first place on the desktop, once it has one.
    at: Option<egui::Pos2>,
    /// Stays above the main window.
    pub(crate) on_top: bool,
    focused: bool,
    /// Its inside on the desktop, in pixels.
    pub(crate) inside: Option<Rect>,
    fitting: Fitting,
    /// Bring it forward once.
    pub(crate) focus: bool,
}

/// The window is made to fit a panel that has a size of its own, for a moment: from then on it is the
/// user's to resize.
#[derive(Default)]
struct Fitting {
    layout: Option<u8>,
    until: Option<Instant>,
}

impl Fitting {
    /// Whether to fit it now.
    fn is_due(&mut self, layout: u8, now: Instant) -> bool {
        if self.layout != Some(layout) {
            *self = Self {
                layout: Some(layout),
                until: Some(now + FITTING),
            };
        }
        self.until.is_some_and(|u| now < u)
    }

    fn fit(&mut self, ui: &egui::Ui, told: Fit) {
        let (now, frame, maximized, ppp) = ui.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), i.pixels_per_point())
        });
        let (Some(now), Some(frame)) = (now, frame) else { return };
        if maximized || !self.is_due(told.layout, Instant::now()) {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        let around = frame.size() - now.size();
        let mut want = (now.size() + told.short).max(LEAST);
        let mut at = frame.min;
        if let Some(desk) = crate::window::work_area(frame * ppp) {
            let r = kept_on(desk / ppp, Rect::from_min_size(at, want + around));
            (at, want) = (r.min, r.size() - around);
        }
        if (want - now.size()).abs().max_elem() > 1.0 {
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(want));
        }
        if (at - frame.min).abs().max_elem() > 1.0 {
            ui.ctx().send_viewport_cmd(ViewportCommand::OuterPosition(at));
        }
    }
}

/// No larger than the desk, and moved left or up where it would hang over.
fn kept_on(desk: Rect, r: Rect) -> Rect {
    let size = r.size().min(desk.size());
    let at: Pos2 = r.min.min(desk.max - size).max(desk.min);
    Rect::from_min_size(at, size)
}

impl Popout {
    fn viewport(&self) -> ViewportId {
        ViewportId::from_hash_of(("popout", self.id))
    }

    /// Give the screen's layout the panels this window has now.
    pub(crate) fn sync(&self, screen: &mut Tree<Pane>) {
        let now: Vec<Pane> = tiling::panes(&self.tree).into_iter().map(|p| p.1).collect();
        let Some(Tile::Container(Container::Tabs(t))) = screen.tiles.get(self.slot) else {
            return;
        };
        let old = t.children.clone();
        let there: Vec<_> = old.iter().filter_map(|c| screen.tiles.get_pane(c).cloned()).collect();
        if there == now {
            return;
        }
        for c in old {
            screen.tiles.remove(c);
        }
        let new = now.into_iter().map(|p| screen.tiles.insert_pane(p)).collect();
        screen.tiles.insert(self.slot, Tile::Container(Container::Tabs(Tabs::new(new))));
    }

    /// Put the panels back where they were.
    pub(crate) fn back(&self, screen: &mut Tree<Pane>) {
        self.sync(screen);
        screen.tiles.set_visible(self.slot, true);
        let home = self.home.filter(|h| matches!(screen.tiles.get(*h), Some(Tile::Container(Container::Tabs(_)))));
        if let Some(home) = home {
            for c in screen.tiles.get_container(self.slot).map(Container::children_vec).unwrap_or_default() {
                screen.move_tile_to_container(c, home, usize::MAX, false);
                tiling::activate(screen, c);
            }
            screen.remove_recursively(self.slot);
        }
    }
}

impl Dock {
    /// `tile`: a group of tabs, or one of its tabs.
    pub(crate) fn pop_out(&mut self, s: Screen, tile: TileId) {
        let grid = self.sizes.get(&s).copied().unwrap_or(vec2(1200.0, 800.0));
        let tree = self.tree_of(s);
        let alone = tree.tiles.get_pane(&tile).is_some();
        let group = if alone { tree.tiles.parent_of(tile) } else { Some(tile) };
        let Some(group) = group else { return };
        let count = tree.tiles.get_container(group).map_or(0, Container::num_children);
        let size = tree.tiles.rect(group).map_or(grid / 2.0, |r| r.size());
        let from = tree.tiles.rect(group).map_or(egui::Pos2::ZERO, |r| r.min);
        let (slot, home) = if alone && count > 1 {
            // A group of its own beside it, for its place.
            let slot = tiling::split_off(tree, tile, group);
            (slot, Some(group))
        } else {
            (group, None)
        };
        let active = match tree.tiles.get(slot) {
            Some(Tile::Container(Container::Tabs(t))) => t.active.and_then(|a| tree.tiles.get_pane(&a)).cloned(),
            _ => None,
        };
        let children = tree.tiles.get_container(slot).map(Container::children_vec).unwrap_or_default();
        let panes: Vec<Pane> = children.iter().filter_map(|c| tree.tiles.get_pane(c).cloned()).collect();
        tree.tiles.set_visible(slot, false);
        // One of a kind: not in two windows.
        let only = |p: &Pane| !p.panel.is_multi();
        let taken: Vec<u64> = self
            .popouts
            .iter()
            .filter(|o| tiling::panes(&o.tree).iter().any(|(_, p)| only(p) && panes.contains(p)))
            .map(|o| o.id)
            .collect();
        for id in taken {
            self.close_window(id);
        }
        let id = self.popouts.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let mut tree = Tree::new_tabs(egui::Id::unique("popout").with(id), panes);
        tree.make_active(|_, t| matches!(t, Tile::Pane(p) if Some(p) == active.as_ref()));
        self.popouts.push(Popout {
            id,
            screen: s,
            slot,
            home,
            tree,
            // Three quarters of what it had.
            size: (size * 0.75).max(vec2(360.0, 260.0)) + vec2(0.0, popout_bar::HEIGHT),
            from,
            at: None,
            on_top: true,
            focused: false,
            inside: None,
            fitting: Fitting::default(),
            focus: false,
        });
    }

    pub(crate) fn close_window(&mut self, id: u64) {
        let Some(i) = self.popouts.iter().position(|p| p.id == id) else { return };
        let p = self.popouts.remove(i);
        p.back(self.tree_of(p.screen));
    }

    /// The window a panel of the screen shown is in, if it is popped out.
    pub(crate) fn window_of(&mut self, tile: TileId) -> Option<&mut Popout> {
        let screen = self.screen;
        let pane = self.tree().tiles.get_pane(&tile)?.clone();
        let mut windows = self.popouts.iter_mut().filter(|p| p.screen == screen);
        windows.find(|p| tiling::panes(&p.tree).iter().any(|q| q.1 == pane))
    }

    /// Panels of which there is one, shown in a window.
    pub(crate) fn elsewhere(&self) -> Vec<Panel> {
        let all = self.popouts.iter().flat_map(|p| tiling::panes(&p.tree));
        all.map(|p| p.1.panel).filter(|p| !p.is_multi()).collect()
    }

    /// Do what was asked in a window; its id when it is to close.
    pub(crate) fn in_window(&mut self, i: usize, a: Act) -> Option<u64> {
        let screen = self.popouts.get(i)?.screen;
        // One of a kind: from where it is.
        let elsewhere = match a {
            Act::Add(p, _) if !p.is_multi() => {
                let tree = &mut self.popouts.get_mut(i)?.tree;
                let mine = tiling::panes(tree).into_iter().find(|q| q.1.panel == p);
                if let Some((tile, _)) = mine {
                    tiling::activate(tree, tile);
                    return None;
                }
                tiling::panes(self.tree_of(screen)).into_iter().find(|q| q.1.panel == p)
            }
            _ => None,
        };
        if let Some((tile, pane)) = elsewhere {
            self.tree_of(screen).remove_recursively(tile);
            let there = self.popouts.iter_mut().filter(|o| o.screen == screen);
            for o in there {
                let tile = tiling::panes(&o.tree).into_iter().find(|q| q.1 == pane);
                tile.map(|t| o.tree.remove_recursively(t.0));
            }
        }
        let open: Vec<Pane> = tiling::panes(self.tree_of(screen)).into_iter().map(|q| q.1).collect();
        let beside = tiling::map_beside(&self.popouts.get(i)?.tree, None).or_else(|| tiling::map_beside(self.tree_of(screen), None));
        let mut opened = None;
        let p = self.popouts.get_mut(i)?;
        match a {
            Act::Return => return Some(p.id),
            Act::Pin => {
                p.on_top = !p.on_top;
                let id = p.id;
                self.pinned = p.on_top.then_some(id);
                return None;
            }
            Act::Close(t) => {
                let gone = p.tree.remove_recursively(t);
                crate::screens::forget(&gone);
            }
            Act::CloseOthers(t) => {
                let gone = tiling::close_others(&mut p.tree, t);
                crate::screens::forget(&gone);
            }
            Act::Settled(t) => tiling::activate(&mut p.tree, t),
            Act::Add(panel, group) => {
                let first = !open.contains(&panel.into());
                let pane = if first { panel.into() } else { crate::screens::another(panel, "") };
                opened = Some((pane.clone(), beside));
                tiling::insert(&mut p.tree, pane, group);
            }
            Act::Copy(t) => {
                let group = p.tree.tiles.parent_of(t);
                if let Some(from) = p.tree.tiles.get_pane(&t).cloned() {
                    let pane = crate::screens::another(from.panel, &from.copy);
                    opened = Some((pane.clone(), Some(from)));
                    tiling::insert(&mut p.tree, pane, group);
                }
            }
            Act::Become(t, to) => {
                if let Some((was, now)) = tiling::turn(&mut p.tree, t, to, &open) {
                    opened = Some((now, Some(was)));
                }
            }
            Act::PopOut(_) | Act::Reset => {}
        }
        if let Some((p, t)) = self.popouts.get(i).zip(self.trees.get_mut(&screen)) {
            p.sync(t);
        }
        if let Some((new, of)) = opened {
            self.map_opened(screen, &new, of);
        }
        None
    }

    pub(crate) fn close_windows(&mut self) {
        while let Some(id) = self.popouts.first().map(|p| p.id) {
            self.close_window(id);
        }
    }

    pub(crate) fn windows(&mut self, ctx: &egui::Context, mut draw: impl FnMut(&mut egui::Ui, &Place)) {
        let mut closed = Vec::new();
        // Where the main window's inside is; not known everywhere (Wayland).
        let main = ctx.input(|i| i.viewport().inner_rect).map(|r| r.min);
        // Windows raises the one that is clicked or pinned above all others.
        let mut raised = self.pinned.take();
        let windows = self.seen();
        for i in 0..self.popouts.len() {
            let Some(screen) = self.popouts.get(i).map(|p| p.screen) else { break };
            let (kind, label) = (self.kind_of(screen), self.label(screen).to_string());
            let titles = tiling::titles(self.tree_of(screen));
            let Some(p) = self.popouts.get_mut(i) else { break };
            let shown: Vec<String> = p
                .tree
                .active_tiles()
                .iter()
                .filter_map(|t| titles.get(p.tree.tiles.get_pane(t)?).cloned())
                .collect();
            let level = if p.on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
            p.at = p.at.or_else(|| Some(main? + p.from.to_vec2() + vec2(30.0, 30.0)));
            let title = format!("{} ({label}) - MCS", shown.join(", "));
            let mut builder = ViewportBuilder::default()
                .with_title(mcs_ui::bidi::unmarked(&title))
                .with_decorations(false)
                .with_inner_size(p.size)
                .with_min_inner_size(LEAST)
                .with_window_level(level);
            if let Some(at) = p.at {
                builder = builder.with_position(at);
            }
            let id = p.viewport();
            if std::mem::take(&mut p.focus) {
                ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
            }
            let locked = self.locked;
            let drag = &mut self.carried;
            let acts = ctx.show_viewport_immediate(id, builder, |ui, _| {
                // Caught in here: past this, a panic would leave egui in the middle of two windows.
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut b = Behavior::new(ui.ctx(), &mut draw, (kind, screen), &titles, locked);
                    let own = ui.ctx().viewport_id() != ViewportId::ROOT;
                    if own {
                        let focused = ui.input(|i| i.viewport().focused == Some(true));
                        if focused && !p.focused && p.on_top {
                            raised = Some(p.id);
                        } else if p.on_top && raised.is_some_and(|r| r < p.id) {
                            // On top of the others kept on top, without taking the focus.
                            for level in [WindowLevel::Normal, WindowLevel::AlwaysOnTop] {
                                ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                            }
                        }
                        p.focused = focused;
                    }
                    let me = Some(p.id);
                    p.inside = window_drag::inside(ui, false);
                    let at = p.inside.and_then(|r| window_drag::pointer(ui, r));
                    let over = at.and_then(|at| window_drag::over(&windows, at));
                    let guest = drag.as_ref().and_then(|c| c.carried.local(me, ui, p.inside));
                    b.away = over.is_some_and(|o| o != me);
                    b.window = true;
                    b.groups = tiling::groups(&p.tree);
                    let panes = tiling::panes(&p.tree);
                    let only = panes.first().filter(|_| panes.len() == 1);
                    // What is dragged here can land beside the only panel, or its tab.
                    b.tabs = only.is_none() || guest.is_some();
                    let whole = ui.max_rect();
                    let (top, below) = whole.split_top_bottom_at_y(whole.top() + popout_bar::HEIGHT);
                    let bar = Bar {
                        title: &title,
                        on_top: p.on_top,
                        returns: !locked && b.groups.len() < 2,
                    };
                    let (bar, back) = bar.ui(ui, top, &mut b.acts);
                    if let Some((back, all)) = back.zip(p.tree.root()) {
                        b.return_button(ui, &back, all);
                    }
                    if let Some((tile, pane)) = only.filter(|_| !locked) {
                        bar.context_menu(|ui| b.title_menu(ui, *tile, pane));
                    }
                    ui.scope_builder(UiBuilder::new().max_rect(below), |ui| {
                        crate::tile_drop::show(&mut p.tree, &mut b, ui);
                    });
                    let told = Carried::told(ui, &b, &p.tree, me, over, at);
                    let title = drag.as_ref().map_or(String::new(), |c| c.carried.title.clone());
                    let to = guest.map(|at| window_drag::guest(&p.tree, ui, tiling::TAB_BAR, at, &title));
                    window_drag::note(drag, told, to);
                    popout_bar::edges(ui, whole);
                    if let Some(told) = fit::take(ui).filter(|_| own && only.is_some()) {
                        p.fitting.fit(ui, told);
                    }
                    if ui.input(|i| i.viewport().close_requested()) {
                        b.acts.push(Act::Return);
                    }
                    if own {
                        crate::toast::ui(ui.ctx());
                    }
                    crate::edit_menu::ui(ui.ctx());
                    crate::guard::break_window();
                    b.acts
                }));
                drawn.ok()
            });
            if self.popouts.get(i).is_some_and(|p| p.focused) {
                self.note_focus(self.popouts.get(i).map(|p| p.id));
            }
            if acts.is_none() {
                self.window_broke = true;
            }
            let acts = acts.unwrap_or_else(|| vec![Act::Return]);
            for a in acts {
                closed.extend(self.in_window(i, a));
            }
            if let Some(p) = self.popouts.get(i).filter(|p| tiling::panes(&p.tree).is_empty()) {
                closed.push(p.id);
            }
        }
        for id in closed {
            self.close_window(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fitted_window_stays_on_its_monitor() {
        let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(egui::pos2(x, y), vec2(w, h));
        let desk = r(1920.0, 0.0, 1000.0, 700.0);
        assert_eq!(kept_on(desk, r(2000.0, 50.0, 300.0, 200.0)), r(2000.0, 50.0, 300.0, 200.0));
        assert_eq!(kept_on(desk, r(2800.0, 600.0, 300.0, 200.0)), r(2620.0, 500.0, 300.0, 200.0));
        assert_eq!(kept_on(desk, r(1900.0, -5.0, 300.0, 900.0)), r(1920.0, 0.0, 300.0, 700.0));
    }

    /// Afterwards its size is the user's, until the panel shows another layout.
    #[test]
    fn a_window_is_fitted_at_first_and_for_another_layout() {
        let (mut f, start) = (Fitting::default(), Instant::now());
        let later = |ms| start + Duration::from_millis(ms);
        assert!(f.is_due(0, start) && f.is_due(0, later(900)));
        assert!(!f.is_due(0, later(1100)) && !f.is_due(0, later(9000)));
        assert!(f.is_due(1, later(9000)) && !f.is_due(1, later(10_100)));
    }

    /// Alone in its window a panel has no tab; the next one makes tabs of both.
    #[test]
    fn the_tab_bar_comes_with_the_second_panel() {
        let mut d = Dock::new(None);
        let quick = d.find(Panel::Quick).unwrap();
        d.pop_out(Screen::Flight, quick);
        d.popouts[0].tree.simplify(&egui_tiles::SimplificationOptions::default());
        let root = d.popouts[0].tree.root().unwrap();
        assert!(d.popouts[0].tree.tiles.get_pane(&root).is_some(), "only the panel");
        d.in_window(0, Act::Add(Panel::Status, None));
        let t = &d.popouts[0].tree;
        let tabs = t.tiles.get_container(t.root().unwrap()).unwrap();
        assert!(matches!(tabs, Container::Tabs(_)) && tabs.num_children() == 2);
    }

    #[test]
    fn a_popped_out_tab_goes_back_to_its_tabs() {
        let mut d = Dock::new(None);
        let quick = d.find(Panel::Quick).unwrap();
        let group = d.tree().tiles.parent_of(quick).unwrap();
        let count = |d: &mut Dock| d.tree().tiles.get_container(group).unwrap().num_children();
        let before = count(&mut d);
        d.pop_out(Screen::Flight, quick);
        assert_eq!((count(&mut d), d.popouts.len()), (before - 1, 1));
        assert!(d.is_open(Panel::Quick), "still this screen's");
        // Closed in its window: gone from the screen too.
        let id = d.popouts[0].id;
        d.close_window(id);
        assert_eq!((count(&mut d), d.popouts.len()), (before, 0));
        d.add(Panel::Joystick, None);
        let joystick = d.find(Panel::Joystick).unwrap();
        d.pop_out(Screen::Flight, joystick);
        assert_eq!(d.elsewhere(), [Panel::Joystick]);
        let joystick = tiling::panes(&d.popouts[0].tree)[0].0;
        d.popouts[0].tree.remove_recursively(joystick);
        let id = d.popouts[0].id;
        d.close_window(id);
        assert!(!d.is_open(Panel::Joystick));
    }
}
