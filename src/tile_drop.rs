//! Where a dragged tab lands. egui_tiles also offers to make tabs of a whole row or column (the
//! middle of the screen: a tab "Horizontal" or "Vertical" with the page in it) and can't be told not
//! to, so the place is chosen here: into a group of tabs, beside one, or between two.

use eframe::egui::{self, Pos2, Rect, Ui, pos2, vec2};
use egui_tiles::{Behavior as _, Container, Linear, LinearDir, Tile, TileId, Tree};

use crate::dock::{Pane, Place};
use crate::tiling::{Behavior, panes, stretch};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drop {
    /// At this place in a group of tabs, or in a row or column.
    Into(TileId, usize),
    /// Halve a tile's place with it: the second half, or the first.
    Beside(TileId, LinearDir, bool),
}

impl Drop {
    /// The tile it is a place of.
    pub fn host(self) -> TileId {
        match self {
            Self::Into(id, _) | Self::Beside(id, ..) => id,
        }
    }
}

/// How wide the shaded line between two tiles is, and between two tabs.
const LINE: f32 = 12.0;
const TAB_LINE: f32 = 6.0;

/// Draw the tree; a tab or group dragged in it is dropped where [`target`] says.
pub fn show<F: FnMut(&mut Ui, &Place)>(tree: &mut Tree<Pane>, b: &mut Behavior<'_, F>, ui: &mut Ui) {
    let dragged = tree.dragged_id(ui);
    let bar = b.tab_bar_height(ui.style());
    b.carried = b.carried.or(dragged);
    // Over another window it is that one's (`crate::window_drag`).
    let to = dragged
        .filter(|_| !b.away)
        .zip(ui.input(|i| i.pointer.interact_pos()))
        .and_then(|(d, at)| target(tree, ui, bar, d, at));
    let released = dragged.is_some() && ui.input(|i| i.pointer.any_released());
    // egui_tiles drops it too, its own way: that is undone.
    let before = released.then(|| tree.clone());
    let front = dragged.map(|_| fronts(tree));
    tree.ui(b, ui);
    if let Some(before) = before {
        *tree = before;
    }
    // egui_tiles brings every tab the pointer passes to the front; nothing can be dropped into a tab here.
    for (group, tab) in front.into_iter().flatten() {
        if let Some(Tile::Container(Container::Tabs(t))) = tree.tiles.get_mut(group) {
            t.active = tab;
        }
    }
    let Some((tile, (to, shade))) = dragged.zip(to) else { return };
    if released {
        drop_at(tree, tile, to);
        tree.simplify(&b.simplification_options());
        b.moved = true;
        return;
    }
    shade_place(tree, ui, tile, to, shade);
}

/// The tab each group shows.
fn fronts(tree: &Tree<Pane>) -> Vec<(TileId, Option<TileId>)> {
    let tabs = tree.tiles.iter().filter_map(|(id, t)| match t {
        Tile::Container(Container::Tabs(t)) => Some((*id, t.active)),
        _ => None,
    });
    tabs.collect()
}

/// Something dragged here from another window: where it would land.
pub fn guest(tree: &Tree<Pane>, ui: &Ui, bar: f32, at: Pos2) -> Option<Drop> {
    // No tile of this tree.
    let tile = TileId::from_u64(u64::MAX);
    let (to, shade) = target(tree, ui, bar, tile, at)?;
    shade_place(tree, ui, tile, to, shade);
    Some(to)
}

fn shade_place(tree: &Tree<Pane>, ui: &Ui, tile: TileId, to: Drop, shade: Rect) {
    let id = ui.scope_id().with((tile, "drop"));
    let glide = |i: u8, v: f32| ui.ctx().animate_value_with_time(id.with(i), v, 0.1);
    let shade = Rect::from_min_max(
        pos2(glide(0, shade.min.x), glide(1, shade.min.y)),
        pos2(glide(2, shade.max.x), glide(3, shade.max.y)),
    );
    let accent = crate::theme::of(ui.ctx()).accent;
    let (line, fill) = (egui::Stroke::new(1.0, accent), accent.gamma_multiply(0.3));
    if let Some(r) = tree.tiles.rect(to.host()) {
        ui.painter().rect_stroke(r, 1.0, line, egui::StrokeKind::Inside);
    }
    ui.painter().rect(shade, 1.0, fill, line, egui::StrokeKind::Inside);
}

/// The place whose shade has its middle nearest to the pointer.
fn target(tree: &Tree<Pane>, ctx: &egui::Context, tab_bar: f32, dragged: TileId, at: Pos2) -> Option<(Drop, Rect)> {
    let mut all: Vec<(Drop, Rect)> = Vec::new();
    let mut open: Vec<TileId> = tree.root().into_iter().collect();
    while let Some(id) = open.pop() {
        // Not into itself.
        let (Some(rect), Some(Tile::Container(c)), true) = (tree.tiles.rect(id), tree.tiles.get(id), id != dragged) else {
            continue;
        };
        let (left, right) = rect.split_left_right_at_fraction(0.5);
        let (top, bottom) = rect.split_top_bottom_at_fraction(0.5);
        let beside = |dir, first, second| [(Drop::Beside(id, dir, false), first), (Drop::Beside(id, dir, true), second)];
        let (across, below) = (beside(LinearDir::Horizontal, left, right), beside(LinearDir::Vertical, top, bottom));
        let children = c.children_vec();
        let into = |s: (usize, Rect)| (Drop::Into(id, s.0), s.1);
        match c {
            Container::Tabs(t) => {
                all.extend(across);
                all.extend(below);
                let inside = rect.split_top_bottom_at_y(rect.top() + tab_bar).1;
                all.push((Drop::Into(id, children.len()), inside));
                let button = |c: TileId| ctx.read_response(c.egui_id(tree.id())).map(|r| r.rect);
                let buttons = slots(&children, dragged, LinearDir::Horizontal, TAB_LINE, button);
                // Not the tabs scrolled out of the bar.
                all.extend(buttons.into_iter().filter(|s| rect.contains(s.1.center())).map(into));
                open.extend(t.active);
            }
            Container::Linear(l) => {
                all.extend(if l.dir == LinearDir::Horizontal { below } else { across });
                all.extend(slots(&children, dragged, l.dir, LINE, |c| tree.tiles.rect(c)).into_iter().map(into));
                open.extend(children);
            }
            Container::Grid(_) => open.extend(children),
        }
    }
    let far = |d: &(Drop, Rect)| d.1.center().distance_sq(at);
    all.into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// Before, between and after tiles in a row; where the dragged one is, its own place.
fn slots(children: &[TileId], dragged: TileId, dir: LinearDir, wide: f32, rect: impl Fn(TileId) -> Option<Rect>) -> Vec<(usize, Rect)> {
    let line = |a: Pos2, b: Pos2| {
        let half = if dir == LinearDir::Horizontal { vec2(wide, 0.0) } else { vec2(0.0, wide) } / 2.0;
        Rect::from_min_max(a - half, b + half)
    };
    let start = |r: Rect| {
        if dir == LinearDir::Horizontal {
            line(r.left_top(), r.left_bottom())
        } else {
            line(r.left_top(), r.right_top())
        }
    };
    let end = |r: Rect| {
        if dir == LinearDir::Horizontal {
            line(r.right_top(), r.right_bottom())
        } else {
            line(r.left_bottom(), r.right_bottom())
        }
    };
    let mut out = Vec::new();
    let mut last: Option<(TileId, Rect)> = None;
    for (i, &c) in children.iter().enumerate() {
        let Some(r) = rect(c) else { continue };
        if c == dragged {
            out.push((i, r));
        } else if last.is_none_or(|l| l.0 != dragged) {
            out.push((i, start(r)));
        }
        last = Some((c, r));
    }
    if let Some((_, r)) = last.filter(|l| l.0 != dragged) {
        out.push((children.len(), end(r)));
    }
    out
}

pub fn drop_at(tree: &mut Tree<Pane>, tile: TileId, to: Drop) {
    match to {
        Drop::Into(parent, at) => tree.move_tile_to_container(tile, parent, at, false),
        Drop::Beside(host, dir, after) => {
            let parent = tree.tiles.parent_of(host);
            let both = tree.tiles.insert_container(Container::Linear(Linear::new(dir, vec![host])));
            swap(tree, parent, host, both);
            tree.move_tile_to_container(tile, both, usize::from(after), false);
        }
    }
}

/// `new` takes the place and the share of `old` in `parent` (none: it is the whole tree).
pub fn swap(tree: &mut Tree<Pane>, parent: Option<TileId>, old: TileId, new: TileId) {
    match parent.and_then(|p| tree.tiles.get_mut(p)) {
        Some(Tile::Container(c)) => {
            let _ = c.replace_child(old, new);
            if let Container::Linear(l) = c {
                l.shares.replace_with(old, new);
            }
        }
        _ => tree.root = Some(new),
    }
}

/// Layouts saved with a row or column as a tab: it takes the place of those tabs, and the panels
/// beside it become tabs in it, of the map's group if it has one.
pub fn no_split_tabs(tree: &mut Tree<Pane>) {
    let mut open: Vec<TileId> = tree.root().into_iter().collect();
    while let Some(id) = open.pop() {
        let Some(Tile::Container(c)) = tree.tiles.get(id) else { continue };
        let children = c.children_vec();
        let is_split = |t: &TileId| matches!(tree.tiles.get_container(*t), Some(Container::Linear(_) | Container::Grid(_)));
        let shown = if let Container::Tabs(t) = c { t.active } else { None };
        let split = shown.filter(is_split).or_else(|| children.iter().copied().find(is_split));
        let Some(split) = split.filter(|_| matches!(c, Container::Tabs(_))) else {
            open.extend(children);
            continue;
        };
        let parent = tree.tiles.parent_of(id);
        let mut inside = panes(tree);
        let others: Vec<TileId> = children.iter().copied().filter(|c| *c != split).collect();
        let moved: Vec<TileId> = inside.iter().map(|p| p.0).filter(|p| others.iter().any(|o| is_in(tree, *p, *o))).collect();
        inside.retain(|p| is_in(tree, p.0, split));
        // The first of the roomiest.
        let host = inside.iter().rev().max_by_key(|p| stretch(&tree.tiles, p.0)).map(|p| p.0);
        let Some(host) = host else {
            // Nothing in it.
            tree.remove_recursively(split);
            open.push(id);
            continue;
        };
        let group = tree
            .tiles
            .parent_of(host)
            .filter(|g| matches!(tree.tiles.get_container(*g), Some(Container::Tabs(_))));
        let group = group.unwrap_or_else(|| {
            let above = tree.tiles.parent_of(host);
            let own = tree.tiles.insert_tab_tile(vec![host]);
            swap(tree, above, host, own);
            own
        });
        let front = tree.tiles.get_container(group).and_then(|g| g.active_children(&tree.tiles).next());
        for m in moved {
            tree.move_tile_to_container(m, group, usize::MAX, false);
        }
        if let (Some(front), Some(Tile::Container(Container::Tabs(t)))) = (front, tree.tiles.get_mut(group)) {
            t.set_active(front);
        }
        if let Some(Tile::Container(c)) = tree.tiles.get_mut(id) {
            c.remove_child(split);
        }
        swap(tree, parent, id, split);
        open.push(split);
    }
}

pub fn is_in(tree: &Tree<Pane>, tile: TileId, of: TileId) -> bool {
    std::iter::successors(Some(tile), |t| tree.tiles.parent_of(*t)).any(|t| t == of)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::dock::{Arranged, Panel, Screen};
    use crate::theme;

    /// The middle of a tab bar, from its top.
    const BAR: f32 = 17.0;

    fn split_tabs(t: &Tree<Pane>) -> usize {
        let in_tabs = |c: &Container| matches!(c, Container::Tabs(_)) && c.children().any(|c| t.tiles.get_container(*c).is_some());
        t.tiles.tiles().filter(|t| matches!(t, Tile::Container(c) if in_tabs(c))).count()
    }

    fn names(t: &Tree<Pane>) -> BTreeSet<Pane> {
        panes(t).into_iter().map(|p| p.1).collect()
    }

    /// Drag what is at `from` to `to` with the pointer, in a window of 1600 x 900.
    fn drag(tree: &mut Tree<Pane>, from: impl Fn(&Tree<Pane>, &egui::Context) -> Pos2, to: Pos2) {
        drag_by(tree, from, &[to], |_| {});
    }

    /// Past each of `stops`, let go at the last; `held` sees the tree on the way.
    fn drag_by(tree: &mut Tree<Pane>, from: impl Fn(&Tree<Pane>, &egui::Context) -> Pos2, stops: &[Pos2], held: impl Fn(&Tree<Pane>)) {
        use egui::{Event, Modifiers, PointerButton};
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        theme::apply(&ctx, theme::DEFAULT);
        let titles = crate::tiling::titles(tree);
        let mut frame = 0;
        let mut go = |tree: &mut Tree<Pane>, events: Vec<Event>| {
            frame += 1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(f64::from(frame) / 60.0),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let mut draw = |_: &mut Ui, _: &Place| {};
                let mut b = Behavior::new(ui.ctx(), &mut draw, (Screen::Flight, Screen::Flight), &titles, false);
                show(tree, &mut b, ui);
            });
            out.textures_delta.clear();
        };
        (0..3).for_each(|_| go(tree, vec![]));
        let at = from(tree, &ctx);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        go(tree, vec![Event::PointerMoved(at)]);
        go(tree, vec![press(at, true)]);
        let mut last = at;
        for &to in stops {
            for i in 1..=3 {
                go(tree, vec![Event::PointerMoved(last.lerp(to, i as f32 / 3.0))]);
                held(tree);
            }
            last = to;
        }
        go(tree, vec![press(last, false)]);
        (0..2).for_each(|_| go(tree, vec![]));
    }

    fn tab(p: Panel) -> impl Fn(&Tree<Pane>, &egui::Context) -> Pos2 {
        move |t, ctx| {
            let tile = panes(t).into_iter().find(|q| q.1.panel == p).unwrap().0;
            ctx.read_response(tile.egui_id(t.id())).unwrap().rect.center()
        }
    }

    /// Wherever a tab, or a whole group, is dropped: no row or column becomes a tab, nothing is lost.
    #[test]
    fn no_drop_makes_a_tab_of_the_page() {
        for screen in [Screen::Flight, Screen::Mission, Screen::Simulate] {
            for (x, y) in (0..9).flat_map(|x| (0..7).map(move |y| (x, y))) {
                let to = pos2(20.0 + x as f32 * 195.0, 20.0 + y as f32 * 143.0);
                let mut tree = screen.default_tree();
                let was = names(&tree);
                drag(&mut tree, tab(Panel::Waypoints), to);
                assert_eq!((split_tabs(&tree), names(&tree)), (0, was.clone()), "{screen:?}, a tab to {to:?}");
                let mut tree = screen.default_tree();
                let group = |t: &Tree<Pane>, _: &egui::Context| {
                    let tile = panes(t).into_iter().find(|q| q.1.panel == Panel::Waypoints).unwrap().0;
                    let bar = t.tiles.rect(t.tiles.parent_of(tile).unwrap()).unwrap();
                    pos2(bar.right() - 90.0, bar.top() + BAR)
                };
                drag(&mut tree, group, to);
                assert_eq!((split_tabs(&tree), names(&tree)), (0, was), "{screen:?}, a group to {to:?}");
            }
        }
    }

    #[test]
    fn a_tab_lands_where_it_is_dropped() {
        let find = |t: &Tree<Pane>, p: Panel| panes(t).into_iter().find(|q| q.1.panel == p).unwrap().0;
        let group = |t: &Tree<Pane>, p: Panel| t.tiles.parent_of(find(t, p)).unwrap();
        // The map is from 432 to about 1240 across.
        let (left, middle, right) = (pos2(640.0, 450.0), pos2(836.0, 467.0), pos2(1030.0, 450.0));
        let mut t = Screen::Simulate.default_tree();
        drag(&mut t, tab(Panel::Waypoints), middle);
        assert_eq!(group(&t, Panel::Waypoints), group(&t, Panel::Map), "a tab beside the map's");
        assert!(crate::tiling::shows(&t, Panel::Waypoints));
        for (to, after) in [(left, false), (right, true)] {
            let mut t = Screen::Simulate.default_tree();
            drag(&mut t, tab(Panel::Waypoints), to);
            let (map, table) = (group(&t, Panel::Map), group(&t, Panel::Waypoints));
            let (map, table) = (t.tiles.rect(map).unwrap(), t.tiles.rect(table).unwrap());
            assert!(map != table && (table.left() > map.left()) == after, "{map:?} {table:?}");
        }
        // Along its own bar.
        let mut t = Screen::Simulate.default_tree();
        let order = |t: &Tree<Pane>| -> Vec<Panel> {
            let tabs = t.tiles.get_container(group(t, Panel::Messages)).unwrap().children_vec();
            tabs.iter().map(|c| t.tiles.get_pane(c).unwrap().panel).collect()
        };
        let y = 450.0 + BAR;
        drag(&mut t, tab(Panel::Messages), pos2(1.0, y));
        assert_eq!(order(&t), [Panel::Messages, Panel::Actions, Panel::Waypoints, Panel::Joystick]);
    }

    /// Past other tabs on the way: their groups keep showing what they showed.
    #[test]
    fn dragging_a_tab_brings_no_other_to_the_front() {
        let mut t = Screen::Simulate.default_tree();
        let shown = |t: &Tree<Pane>, p: Panel| crate::tiling::shows(t, p);
        assert!(shown(&t, Panel::Actions) && !shown(&t, Panel::Messages));
        // Over the first tab of its own bar, then to a place beside the map.
        let bar = pos2(1.0, 450.0 + BAR);
        drag_by(&mut t, tab(Panel::Messages), &[bar, pos2(30.0, bar.y), pos2(1030.0, 450.0)], |t| {
            assert!(shown(t, Panel::Actions) && !shown(t, Panel::Waypoints) && !shown(t, Panel::Joystick));
        });
        assert!(shown(&t, Panel::Actions) && shown(&t, Panel::Messages), "the group left, and the tab dropped");
    }

    /// As it was saved after such a drop: the page is back, the panel a tab in it.
    #[test]
    fn a_saved_split_tab_is_undone() {
        let mut t = Screen::Simulate.default_tree();
        let was = names(&t);
        let table = panes(&t).into_iter().find(|q| q.1.panel == Panel::Waypoints).unwrap().0;
        let page = t.root().unwrap();
        let both = t.tiles.insert_tab_tile(vec![page]);
        t.root = Some(both);
        t.move_tile_to_container(table, both, 1, false);
        assert_eq!(split_tabs(&t), 1);
        let saved = serde_json::to_value(&t).unwrap();
        let t = crate::dock::read_tree(Screen::Simulate.tree_id(), saved, false).unwrap();
        assert_eq!((split_tabs(&t), names(&t), t.root()), (0, was, Some(page)));
        let map = panes(&t).into_iter().find(|q| q.1.panel == Panel::Map).unwrap().0;
        assert_eq!(t.tiles.parent_of(table), t.tiles.parent_of(map));
        assert!(crate::tiling::shows(&t, Panel::Map));
    }
}
