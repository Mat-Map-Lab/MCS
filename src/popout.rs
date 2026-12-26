//! Panels in windows of their own: real OS windows, for another monitor (never floating panes).
//!
//! The panels stay in their screen's layout, hidden, so the screen keeps their place and a saved
//! layout has them there; the window arranges them its own way until it is closed.

use eframe::egui::{self, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel, vec2};
use egui_tiles::{Container, Tabs, Tile, TileId, Tree};

use crate::dock::{Dock, Pane, Panel, Place, Screen};
use crate::tiling::{self, Act, Behavior};

pub struct Popout {
    id: u64,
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
    on_top: bool,
    /// Bring it forward once.
    pub(crate) focus: bool,
}

impl Popout {
    fn viewport(&self) -> ViewportId {
        ViewportId::from_hash_of(("popout", self.id))
    }

    /// Give the screen's layout the panels this window has now.
    fn sync(&self, screen: &mut Tree<Pane>) {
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
            size: (size * 0.75).max(vec2(240.0, 160.0)),
            from,
            at: None,
            on_top: true,
            focus: false,
        });
    }

    fn close_window(&mut self, id: u64) {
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
            Act::Pin => p.on_top = !p.on_top,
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
            let mut builder = ViewportBuilder::default()
                .with_title(format!("{} ({label}) - MCS", shown.join(", ")))
                .with_inner_size(p.size)
                .with_min_inner_size([160.0, 80.0])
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
            let acts = ctx.show_viewport_immediate(id, builder, |ui, _| {
                // Caught in here: past this, a panic would leave egui in the middle of two windows.
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut b = Behavior::new(ui.ctx(), &mut draw, (kind, screen), &titles, locked);
                    b.window = Some(p.on_top);
                    b.groups = tiling::groups(&p.tree);
                    crate::tile_drop::show(&mut p.tree, &mut b, ui);
                    if ui.input(|i| i.viewport().close_requested()) {
                        b.acts.push(Act::Return);
                    }
                    crate::toast::ui(ui.ctx());
                    crate::edit_menu::ui(ui.ctx());
                    crate::guard::break_window();
                    b.acts
                }));
                drawn.ok()
            });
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
        let actions = d.find(Panel::Actions).unwrap();
        d.pop_out(Screen::Flight, actions);
        assert_eq!(d.elsewhere(), [Panel::Actions]);
        let actions = tiling::panes(&d.popouts[0].tree)[0].0;
        d.popouts[0].tree.remove_recursively(actions);
        let id = d.popouts[0].id;
        d.close_window(id);
        assert!(!d.is_open(Panel::Actions));
    }
}
