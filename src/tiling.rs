//! How a screen's panels are tiled and what its tab bars offer (src/shell/Workspace.tsx): tabs and
//! splits dragged into place, the menus of a tab and of a window, and who gets the room when the
//! window is resized.

use mcs_ui::tr;
use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Button, Color32, RichText, Stroke, Ui, Vec2, Visuals, vec2};
use egui_tiles::{Container, EditAction, LinearDir, SimplificationOptions, TabState, Tabs, Tile, TileId, Tiles, Tree, UiResponse};

use crate::dock::{Arranged, Dock, Pane, Panel, Place, Screen};
use crate::guard::Part;
use crate::maps::is_map;
use crate::platform;
use crate::registry::{Group, Room};
use crate::theme::{self, Theme};
use crate::window_drag;

pub fn panes(t: &Tree<Pane>) -> Vec<(TileId, Pane)> {
    // Only what is reachable: a removed group's panels wait for the next frame's cleaning.
    let mut out = Vec::new();
    let mut open: Vec<TileId> = t.root().into_iter().collect();
    while let Some(id) = open.pop() {
        match t.tiles.get(id) {
            Some(Tile::Pane(p)) => out.push((id, p.clone())),
            Some(Tile::Container(c)) => open.extend(c.children_vec().into_iter().rev()),
            None => {}
        }
    }
    out
}

/// A tab of it is the one in front.
pub fn shows(t: &Tree<Pane>, p: Panel) -> bool {
    let shown = |id: &TileId| t.tiles.get_pane(id).is_some_and(|q| q.panel == p);
    t.root().is_some_and(|r| t.tiles.is_visible_in_layout(r)) && t.active_tiles().iter().any(shown)
}

/// The tabs of every group. (While a group is drawn, the tree doesn't have it.)
pub fn groups(t: &Tree<Pane>) -> HashMap<TileId, Vec<(TileId, Panel)>> {
    let mut out: HashMap<TileId, Vec<(TileId, Panel)>> = HashMap::new();
    for (id, p) in panes(t) {
        if let Some(g) = t.tiles.parent_of(id) {
            out.entry(g).or_default().push((id, p.panel));
        }
    }
    out
}

/// A tree is known by its id: a copy needs its own.
pub fn with_id(t: Tree<Pane>, id: egui::Id) -> Tree<Pane> {
    match t.root() {
        Some(root) => Tree::new(id, root, t.tiles),
        None => Tree::empty(id),
    }
}

/// A name no other copy has; later ones sort later.
pub fn new_copy() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("{ms:012x}{:03x}", NEXT.fetch_add(1, Ordering::Relaxed) % 4096)
}

/// "Quick", and its copies in the order they were made: "Quick 2", "Quick 3".
pub fn titles(t: &Tree<Pane>) -> BTreeMap<Pane, String> {
    let mut all: Vec<Pane> = panes(t).into_iter().map(|p| p.1).collect();
    all.sort();
    let mut out = BTreeMap::new();
    for of in all.chunk_by(|a, b| a.panel == b.panel) {
        // Maps of the earlier app are all copies.
        let first = usize::from(of.first().is_some_and(|p| !p.copy.is_empty() && !is_map(p.panel)));
        for (i, p) in of.iter().enumerate() {
            // A plugin's, by its name: which one tells copies apart.
            if let Some(name) = (p.panel == Panel::Plugin).then(|| crate::services::plugins::panel::title(&p.copy)).flatten() {
                out.insert(p.clone(), name);
                continue;
            }
            let title = p.panel.shown();
            let n = i + first + 1;
            out.insert(p.clone(), if n == 1 { title.into() } else { format!("{title} {n}") });
        }
    }
    out
}

pub fn activate(t: &mut Tree<Pane>, tile: TileId) {
    t.make_active(|id, _| id == tile);
}

pub fn close_others(t: &mut Tree<Pane>, tile: TileId) -> Vec<Tile<Pane>> {
    let group = t.tiles.parent_of(tile).and_then(|g| t.tiles.get_container(g));
    let mut others = group.map(Container::children_vec).unwrap_or_default();
    others.retain(|o| *o != tile);
    others.into_iter().flat_map(|o| t.remove_recursively(o)).collect()
}

/// Take one tab out of its group into a new group beside it.
pub fn split_off(t: &mut Tree<Pane>, tile: TileId, group: TileId) -> TileId {
    if let Some(Tile::Container(c)) = t.tiles.get_mut(group) {
        c.remove_child(tile);
    }
    let own = t.tiles.insert_tab_tile(vec![tile]);
    let parent = t.tiles.parent_of(group);
    let both = t.tiles.insert_horizontal_tile(vec![group, own]);
    crate::tile_drop::swap(t, parent, group, both);
    own
}

const MAPS: [Panel; 3] = [Panel::Map, Panel::PlanMap, Panel::LogMap];

/// What a tab bar was asked for: done once it is drawn.
pub enum Act {
    Close(TileId),
    CloseOthers(TileId),
    /// A group of tabs, or one tab.
    PopOut(TileId),
    /// The window's panels back to the screen.
    Return,
    /// Keep the window on top, or not.
    Pin,
    /// Into this group.
    Add(Panel, Option<TileId>),
    /// Another copy of this tab, beside it.
    Copy(TileId),
    /// A map of this kind in its place.
    Become(TileId, Panel),
    /// A tab dragged into place shows.
    Settled(TileId),
    Reset,
}

pub struct Behavior<'a, F> {
    draw: &'a mut F,
    /// What it is for, and the screen itself.
    kind: (Screen, Screen),
    titles: &'a BTreeMap<Pane, String>,
    pub groups: HashMap<TileId, Vec<(TileId, Panel)>>,
    locked: bool,
    /// In a window of its own, whose title bar has its buttons (`crate::popout_bar`).
    pub window: bool,
    /// Shown in a window of another screen now.
    pub elsewhere: Vec<Panel>,
    pub tabs: bool,
    /// The screen's name when its layout can be reset.
    pub reset: Option<String>,
    pub acts: Vec<Act>,
    /// The tab or group being dragged, also by the ⇲ of a window.
    pub carried: Option<TileId>,
    /// The pointer is over another window of MCS.
    pub away: bool,
    /// A divider or a tab was moved.
    pub moved: bool,
    /// Where the bar being drawn keeps its [`Scrolled`].
    bar: Option<egui::Id>,
    theme: Theme,
}

impl<'a, F: FnMut(&mut Ui, &Place)> Behavior<'a, F> {
    pub fn new(ctx: &egui::Context, draw: &'a mut F, kind: (Screen, Screen), titles: &'a BTreeMap<Pane, String>, locked: bool) -> Self {
        Self {
            draw,
            kind,
            titles,
            groups: HashMap::new(),
            locked,
            window: false,
            elsewhere: Vec::new(),
            tabs: true,
            reset: None,
            acts: Vec::new(),
            carried: None,
            away: false,
            moved: false,
            bar: None,
            theme: theme::of(ctx),
        }
    }

    pub fn title(&self, p: &Pane) -> String {
        self.titles.get(p).cloned().unwrap_or_else(|| p.panel.shown().into())
    }

    /// The menu of a group of tabs (▾, or a right-click on its bar), or of an empty screen.
    pub fn window_menu(&mut self, ui: &mut Ui, group: Option<TileId>) {
        let t = self.theme;
        let heading = |ui: &mut Ui, s: &str| ui.label(RichText::new(s.to_uppercase()).font(theme::bold(11.0)).color(t.text_muted));
        if let Some(g) = group.filter(|_| platform::DESKTOP) {
            heading(ui, tr!("OS window" => "Window"));
            let (text, hint, act) = if self.window {
                (tr!("Return to MCS"), tr!("Closing the window does the same"), Act::Return)
            } else {
                (tr!("Pop out"), tr!("Its own OS window: any monitor, Windows Snap"), Act::PopOut(g))
            };
            if ui.button(text).on_hover_text(hint).clicked() {
                self.acts.push(act);
                ui.close();
            }
            ui.separator();
        }
        heading(ui, if group.is_some() { tr!("Add panel here") } else { tr!("Add panel") });
        let here: Vec<Panel> = group.and_then(|g| self.groups.get(&g)).into_iter().flatten().map(|p| p.1).collect();
        // A panel's window can be smaller than the menu.
        let most = ui.ctx().content_rect().size() - vec2(40.0, 60.0);
        // egui makes a menu no wider than 600 on its own.
        let columns = Group::columns().len() as f32;
        ui.set_max_width((columns * (COLUMN + COLUMN_GAP) - COLUMN_GAP).min(most.x));
        egui::ScrollArea::both()
            .max_width(most.x)
            .max_height(most.y)
            .show(ui, |ui| self.panel_columns(ui, group, &here));
        if let Some(name) = &self.reset {
            ui.separator();
            let hint = tr!("Put this screen's panels back in their default places");
            if ui.button(tr!("Reset {screenName} layout", screenName = name)).on_hover_text(hint).clicked() {
                self.acts.push(Act::Reset);
                ui.close();
            }
        }
    }

    fn panel_columns(&mut self, ui: &mut Ui, group: Option<TileId>, here: &[Panel]) {
        let t = self.theme;
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        ui.horizontal_top(|ui| {
            for column in Group::columns() {
                ui.vertical(|ui| {
                    ui.set_width(COLUMN);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for g in column {
                        let title = RichText::new(g.title().to_uppercase()).font(theme::bold(11.0));
                        ui.label(title.color(g.color(&t)));
                        let line = ui.allocate_exact_size(vec2(COLUMN, 3.0), egui::Sense::hover()).0;
                        ui.painter().hline(line.x_range(), line.top() + 1.0, Stroke::new(1.0, t.border));
                        for p in g.panels() {
                            self.panel_row(ui, p, group, here.contains(&p));
                        }
                        ui.add_space(8.0);
                    }
                });
            }
        });
    }

    fn panel_row(&mut self, ui: &mut Ui, p: Panel, group: Option<TileId>, here: bool) {
        let t = self.theme;
        let open = self.titles.keys().filter(|k| k.panel == p).count();
        let title = p.shown();
        let badge = match (open, p.is_multi()) {
            (0, _) => String::new(),
            (n, true) => tr!("panels open on this screen" => "{count} open", count = n),
            _ if here => tr!("panel is in this group" => "here").into(),
            _ => tr!("panel is open on this screen" => "open").into(),
        };
        let hint = match (open, p.is_multi()) {
            (0, _) => tr!("Add {title} here", title),
            (_, true) => tr!("Add another {title} here (each copy has its own settings)", title),
            _ if here => tr!("{title} is in this group: show it", title),
            _ => tr!("Move {title} here (only one per screen)", title),
        };
        let r = ui.add(Button::new(title).min_size(vec2(COLUMN, 0.0)).right_text("")).on_hover_text(hint);
        if !badge.is_empty() {
            let (fill, text) = if here { (t.accent, Color32::BLACK) } else { (t.bg_raised, t.text_muted) };
            let g = ui.painter().layout_no_wrap(badge, egui::FontId::proportional(10.0), text);
            let size = g.size() + vec2(10.0, 2.0);
            let at = egui::Rect::from_center_size(r.rect.right_center() - vec2(size.x / 2.0 + 4.0, 0.0), size);
            ui.painter().rect_filled(at, 8.0, fill);
            ui.painter().galley(at.min + vec2(5.0, 1.0), g, text);
        }
        if r.clicked() {
            self.acts.push(Act::Add(p, group));
            ui.close();
        }
    }

    fn tab_menu(&mut self, ui: &mut Ui, tile: TileId, title: &str, multi: bool, alone: bool) {
        let mut item = |ui: &mut Ui, on: bool, text: &str, hint: &str, act: Act| {
            let r = ui.add_enabled(on, Button::new(text));
            if hint.is_empty() { r } else { r.on_hover_text(hint) }.clicked().then(|| {
                self.acts.push(act);
                ui.close();
            });
        };
        item(ui, true, tr!("Close"), "", Act::Close(tile));
        item(ui, !alone, tr!("Close other tabs"), "", Act::CloseOthers(tile));
        ui.separator();
        if self.window {
            item(ui, true, tr!("Return window to MCS"), tr!("Closing the window does the same"), Act::Return);
        } else if platform::DESKTOP {
            item(ui, true, tr!("Pop out this tab"), tr!("This tab in its own OS window"), Act::PopOut(tile));
        }
        if multi {
            item(ui, true, &tr!("Add another {tabBase}", tabBase = title), "", Act::Copy(tile));
        }
    }

    /// All a tab's menu has. `alone`: no other tabs are with it.
    fn whole_tab_menu(&mut self, ui: &mut Ui, tile: TileId, pane: &Pane, alone: bool) {
        self.tab_menu(ui, tile, pane.panel.shown(), pane.panel.is_multi(), alone);
        if pane.panel == Panel::Hud {
            ui.separator();
            crate::hud::background::menu(ui, &pane.copy);
        }
        if pane.panel == Panel::Actions {
            ui.separator();
            crate::actions::grid::menu(ui, &pane.copy);
        }
        let kinds = MAPS.into_iter().filter(|p| p.is_in(platform::edition()));
        if MAPS.contains(&pane.panel) && kinds.clone().count() > 1 {
            ui.separator();
            ui.menu_button(tr!("Map type"), |ui| {
                for p in kinds {
                    if ui.radio(p == pane.panel, p.shown()).clicked() {
                        if p != pane.panel {
                            self.acts.push(Act::Become(tile, p));
                        }
                        ui.close();
                    }
                }
            });
        }
    }

    /// The menu of a window's title bar, which stands in for the tab of its only panel.
    pub fn title_menu(&mut self, ui: &mut Ui, tile: TileId, pane: &Pane) {
        self.whole_tab_menu(ui, tile, pane, true);
        ui.separator();
        ui.menu_button(tr!("Add panel"), |ui| self.window_menu(ui, None));
    }

    /// ⇲: click to return the window, drag to put the tile somewhere in another one.
    pub fn return_button(&mut self, ui: &Ui, r: &egui::Response, tile: TileId) {
        if r.clicked() {
            self.acts.push(Act::Return);
        }
        if r.dragged() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.stop_dragging();
        } else if r.dragged() || r.drag_stopped() {
            self.carried = Some(tile);
            ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let hint = tr!("Return to MCS (closing this window does the same), or drag it to a place in another MCS window");
        r.clone().on_hover_text(hint);
    }

    /// ▾ and ⇱ right of the tabs. A window has them in its title bar; one split into several groups
    /// has ⇲ on each.
    fn window_buttons(&mut self, ui: &mut Ui, id: TileId) {
        if self.locked {
            return;
        }
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(4.0);
        let flat = |s: &str| Button::new(s.to_string()).frame_when_inactive(false).min_size(vec2(24.0, 22.0));
        if self.window {
            if self.groups.len() > 1 {
                let r = ui.add(flat("⇲").sense(egui::Sense::click_and_drag()));
                self.return_button(ui, &r, id);
            }
            return;
        }
        let hint = tr!("Window: pop out, add panels here");
        let (r, _) = egui::containers::menu::MenuButton::from_button(flat("▾")).ui(ui, |ui| self.window_menu(ui, Some(id)));
        r.on_hover_text(hint);
        if !platform::DESKTOP {
            return;
        }
        let hint = tr!("Pop out into its own window (drag it anywhere, even to another monitor)");
        if ui.add(flat("⇱")).on_hover_text(hint).clicked() {
            self.acts.push(Act::PopOut(id));
        }
    }
}

/// egui_tiles' own, in points per second.
const SCROLL_SPEED: f32 = 500.0;
/// Frames a tab is brought into view for ([`Scrolled::reveal`]).
const REVEAL: u8 = 4;
/// The add-panel menu's columns, and the room between them.
const COLUMN: f32 = 150.0;
const COLUMN_GAP: f32 = 14.0;
pub const TAB_BAR: f32 = 34.0;

/// How far a tab bar was scrolled when last drawn.
#[derive(Clone, Copy, Default)]
struct Scrolled {
    /// The width of all its tabs.
    content: f32,
    /// How far the tabs have moved, whether or not the left arrow takes room.
    moved: f32,
    left_arrow: bool,
    /// The tab in front.
    front: Option<TileId>,
    /// It came to the front, perhaps from elsewhere (the HUD opens panels): for how many more frames
    /// it is brought into view. More than one: an arrow that comes takes room.
    reveal: u8,
}

impl Scrolled {
    /// egui_tiles scrolls in steps, past either end and back again: its last step ends there instead.
    /// `room` is for the tabs and arrows, `arrow` the width of one.
    fn arrive(self, scroll: &mut f32, room: f32, arrow: f32, step: f32) -> Self {
        // It shows the left arrow from here on, and counts its width as scrolled.
        let has_left = |scroll: f32| scroll > TAB_BAR;
        let moved = *scroll - if self.left_arrow { arrow } else { 0.0 };
        let end = self.content - room;
        if end > 0.0 && moved > self.moved + 0.1 && moved + step >= end {
            *scroll = if self.left_arrow || has_left(end) { end + arrow } else { end };
        } else if self.left_arrow && moved < self.moved - 0.1 && moved <= step {
            *scroll = 0.0;
        }
        Self {
            moved,
            left_arrow: has_left(*scroll),
            ..self
        }
    }
}

impl<F> Behavior<'_, F> {
    /// Bring the tab just come to the front into view.
    fn reveal(&self, id: TileId, tab: &egui::Response) {
        let Some(bar) = self.bar else { return };
        let ctx = &tab.ctx;
        let left = ctx.data_mut(|d| {
            let s = d.get_temp_mut_or_default::<Scrolled>(bar);
            if s.front != Some(id) || s.reveal == 0 {
                return false;
            }
            s.reveal -= 1;
            true
        });
        if left {
            tab.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
            ctx.request_repaint();
        }
    }
}

impl<F: FnMut(&mut Ui, &Place)> egui_tiles::Behavior<Pane> for Behavior<'_, F> {
    fn pane_ui(&mut self, ui: &mut Ui, _id: TileId, p: &mut Pane) -> UiResponse {
        if self.elsewhere.contains(&p.panel) {
            ui.painter().rect_filled(ui.max_rect(), 0.0, self.theme.bg_panel);
            ui.centered_and_justified(|ui| ui.weak(tr!("{panel} is shown in its own window.", panel = p.panel.shown())));
            return UiResponse::None;
        }
        let at = Place {
            panel: p.panel,
            copy: p.copy.clone(),
            kind: self.kind.0,
            screen: self.kind.1,
        };
        (self.draw)(ui, &at);
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, p: &Pane) -> egui::WidgetText {
        self.title(p).into()
    }

    /// No ✕ on any tab: easy to hit by accident (they close from their menu, or a middle click).
    fn is_tab_closable(&self, _tiles: &Tiles<Pane>, _id: TileId) -> bool {
        false
    }

    fn on_tab_button(&mut self, tiles: &mut Tiles<Pane>, id: TileId, r: egui::Response) -> egui::Response {
        self.reveal(id, &r);
        if self.locked {
            return r;
        }
        if r.clicked_by(egui::PointerButton::Middle) {
            self.acts.push(Act::Close(id));
        }
        let pane = tiles.get_pane(&id).cloned();
        let siblings = self.groups.values().find(|g| g.iter().any(|t| t.0 == id)).map_or(1, Vec::len);
        r.context_menu(|ui| {
            if let Some(p) = &pane {
                self.whole_tab_menu(ui, id, p, siblings < 2);
            }
        });
        r
    }

    fn top_bar_right_ui(&mut self, _tiles: &Tiles<Pane>, ui: &mut Ui, id: TileId, tabs: &Tabs, scroll: &mut f32) {
        // The tabs scroll in this `ui`. egui_tiles moves them along as an arrow comes or goes; egui would
        // take that for a pull past the end, spring back, and leave the last tab under the arrow.
        ui.spacing_mut().scroll.kinetic.rubber_band = false;
        self.window_buttons(ui, id);
        let bar = ui.make_persistent_id((id, "scrolled"));
        self.bar = Some(bar);
        let mut before = ui.data(|d| d.get_temp::<Scrolled>(bar)).unwrap_or_default();
        if before.front != tabs.active {
            (before.front, before.reveal) = (tabs.active, REVEAL);
        }
        let step = ui.input(|i| i.stable_dt).min(0.1) * SCROLL_SPEED;
        let arrow = TAB_BAR + ui.spacing().item_spacing.x;
        let now = before.arrive(scroll, ui.available_width(), arrow, step);
        ui.data_mut(|d| d.insert_temp(bar, now));
    }

    fn tab_bar_trailing_ui(&mut self, _tiles: &Tiles<Pane>, ui: &mut Ui, id: TileId, _tabs: &Tabs) {
        let width = ui.min_size().x;
        if let Some(bar) = self.bar {
            ui.data_mut(|d| d.get_temp_mut_or_default::<Scrolled>(bar).content = width);
        }
        // The bar behind the tabs (egui_tiles makes it, to drag the group by).
        if let Some(bar) = ui.ctx().read_response(ui.scope_id().with("background")).filter(|_| !self.locked) {
            bar.context_menu(|ui| self.window_menu(ui, Some(id)));
        }
    }

    fn on_edit(&mut self, edit: EditAction) {
        self.moved |= edit != EditAction::TabSelected;
    }

    fn is_tile_draggable(&self, _tiles: &Tiles<Pane>, _id: TileId) -> bool {
        !self.locked
    }

    /// The usual arrow: Windows shows egui_tiles' own choice, `Grab`, as the four-way move arrow.
    fn tab_hover_cursor_icon(&self) -> egui::CursorIcon {
        egui::CursorIcon::Default
    }

    fn tab_bar_height(&self, _style: &egui::Style) -> f32 {
        TAB_BAR
    }

    fn tab_title_spacing(&self, _visuals: &Visuals) -> f32 {
        8.0
    }

    fn gap_width(&self, _style: &egui::Style) -> f32 {
        GAP
    }

    fn tab_bar_color(&self, _visuals: &Visuals) -> Color32 {
        self.theme.bg_bar
    }

    fn tab_outline_stroke(&self, _: &Visuals, _: &Tiles<Pane>, _: TileId, _: &TabState) -> Stroke {
        Stroke::NONE
    }

    fn tab_bar_hline_stroke(&self, _visuals: &Visuals) -> Stroke {
        Stroke::NONE
    }

    fn tab_text_color(&self, _: &Visuals, _: &Tiles<Pane>, _: TileId, s: &TabState) -> Color32 {
        if s.active { self.theme.text } else { self.theme.text_muted }
    }

    /// [`crate::tile_drop`] draws where it will land.
    fn paint_drag_preview(&self, _: &Visuals, _: &egui::Painter, _: Option<egui::Rect>, _: egui::Rect) {}

    fn drag_preview_stroke(&self, _visuals: &Visuals) -> Stroke {
        Stroke::new(1.0, self.theme.accent)
    }

    fn drag_preview_color(&self, _visuals: &Visuals) -> Color32 {
        self.theme.accent.gamma_multiply(0.3)
    }

    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions {
            // Every panel keeps its tab: what it is dragged by.
            all_panes_must_have_tabs: self.tabs,
            // A group dropped on another joins its tabs.
            flatten_tabs_in_tabs: true,
            ..Default::default()
        }
    }
}

const GAP: f32 = 1.0;

/// How much a tile wants the room of a growing window: its panels' most.
pub(crate) fn stretch(tiles: &Tiles<Pane>, id: TileId) -> Room {
    match tiles.get(id) {
        Some(Tile::Pane(p)) => p.panel.room(),
        Some(Tile::Container(c)) => c.children().map(|c| stretch(tiles, *c)).max().unwrap_or(Room::Rest),
        None => Room::Rest,
    }
}

/// The window was resized. Side by side, maps take it up and the HUD keeps its width longest; what is
/// stacked keeps its shares of the height, so the HUD keeps its shape ([`keep_hud_shape`]).
pub fn resized(tiles: &mut Tiles<Pane>, id: TileId, old: Vec2, new: Vec2) {
    let Some(Tile::Container(Container::Linear(l))) = tiles.get(id) else {
        return;
    };
    let (dir, shares) = (l.dir, l.shares.clone());
    let shown: Vec<TileId> = l.children.iter().copied().filter(|c| tiles.is_visible_in_layout(*c)).collect();
    let along = |v: Vec2| if dir == LinearDir::Horizontal { v.x } else { v.y };
    let gaps = GAP * shown.len().saturating_sub(1) as f32;
    let (was, is) = ((along(old) - gaps).max(1.0), (along(new) - gaps).max(1.0));
    let before = shares.split(&shown, was);
    let mut after = if dir == LinearDir::Horizontal {
        before.clone()
    } else {
        shares.split(&shown, is)
    };
    let mut left = if dir == LinearDir::Horizontal { is - was } else { 0.0 };
    let rooms: Vec<Room> = shown.iter().map(|c| stretch(tiles, *c)).collect();
    for level in [Room::First, Room::Rest, Room::Last] {
        const LEAST: f32 = 120.0;
        let count = rooms.iter().filter(|r| **r == level).count();
        let all: f32 = rooms.iter().zip(&after).filter(|(r, _)| **r == level).map(|(_, w)| *w).sum();
        if count == 0 || all <= 0.0 {
            continue;
        }
        let give = if left < 0.0 { left.max((LEAST * count as f32 - all).min(0.0)) } else { left };
        for (_, w) in rooms.iter().zip(&mut after).filter(|(r, _)| **r == level) {
            *w += give * *w / all;
        }
        left -= give;
    }
    if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(id) {
        // Hidden ones (popped out) keep their part of the whole.
        for c in l.children.clone() {
            let share = shares[c] * is / shown.iter().map(|s| shares[*s]).sum::<f32>().max(1e-6);
            l.shares.set_share(c, share);
        }
        shown.iter().zip(&after).for_each(|(c, s)| l.shares.set_share(*c, *s));
    }
    for ((c, a), b) in shown.into_iter().zip(before).zip(after) {
        let with = |v: Vec2, s: f32| if dir == LinearDir::Horizontal { vec2(s, v.y) } else { vec2(v.x, s) };
        resized(tiles, c, with(old, a), with(new, b));
    }
}

/// The columns in view, and which has the first HUD.
struct HudColumn {
    columns: Vec<TileId>,
    widths: Vec<f32>,
    at: usize,
}

/// None: the HUD isn't there, or isn't in a column beside others.
fn hud_column(tiles: &Tiles<Pane>, root: TileId, width: f32) -> Option<HudColumn> {
    let Some(Tile::Container(Container::Linear(l))) = tiles.get(root) else {
        return None;
    };
    let columns: Vec<TileId> = l.children.iter().copied().filter(|c| tiles.is_visible_in_layout(*c)).collect();
    if l.dir != LinearDir::Horizontal || columns.len() < 2 {
        return None;
    }
    let at = columns.iter().position(|c| holds(tiles, *c, &Panel::Hud.into()))?;
    let widths = l.shares.split(&columns, (width - GAP * (columns.len() - 1) as f32).max(1.0));
    Some(HudColumn { columns, widths, at })
}

fn holds(tiles: &Tiles<Pane>, id: TileId, p: &Pane) -> bool {
    match tiles.get(id) {
        Some(Tile::Pane(q)) => q == p && tiles.is_visible(id),
        Some(Tile::Container(c)) => c.children().any(|c| holds(tiles, *c, p)),
        None => false,
    }
}

/// The HUD's column is as wide as its shape says, whatever the window's height; the others make up
/// for it, maps first.
fn keep_hud_shape(tiles: &mut Tiles<Pane>, root: TileId, size: Vec2, shape: f32) {
    const MOST: f32 = 0.7;
    let Some(HudColumn { columns, widths, at }) = hud_column(tiles, root, size.x) else {
        return;
    };
    let to = (shape * size.y).min(size.x * MOST);
    // None: the HUD's own.
    let room = |(i, c): (usize, &TileId)| (i != at).then(|| stretch(tiles, *c));
    let rooms: Vec<Option<Room>> = columns.iter().enumerate().map(room).collect();
    let give = [Room::First, Room::Rest, Room::Last].map(Some).into_iter().find(|r| rooms.contains(r));
    let (Some(give), Some(hud)) = (give, widths.get(at)) else { return };
    let had: f32 = rooms.iter().zip(&widths).filter(|(r, _)| **r == give).map(|(_, w)| *w).sum();
    let left = had + hud - to;
    if left <= 0.0 || had <= 0.0 {
        return;
    }
    let width = |(r, w): (&Option<Room>, &f32)| match r {
        None => to,
        r if *r == give => w * (left / had),
        _ => *w,
    };
    let now: Vec<f32> = rooms.iter().zip(&widths).map(width).collect();
    if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(root) {
        // Hidden ones keep their part of the whole.
        let k = columns.iter().map(|c| l.shares[*c]).sum::<f32>().max(1e-6) / now.iter().sum::<f32>();
        columns.iter().zip(&now).for_each(|(c, w)| l.shares.set_share(*c, w * k));
    }
    for ((c, was), is) in columns.into_iter().zip(widths).zip(now) {
        resized(tiles, c, vec2(was, size.y), vec2(is, size.y));
    }
}

impl Dock {
    /// Draw the screen's panels, each in its place, and the windows of all screens, with `draw`.
    pub fn ui(&mut self, ui: &mut Ui, mut draw: impl FnMut(&mut Ui, &Place)) {
        let screen = self.screen;
        if self.rests == Some(screen) {
            let text = tr!("{screen}'s layout stopped working. The other screens still work.", screen = self.label(screen));
            ui.centered_and_justified(|ui| ui.label(text));
        } else if screen.is_tiled() && crate::guard::catch(Part::Layout(screen), || self.screen_ui(ui, &mut draw)).is_none() {
            self.broke = Some(screen);
        }
        self.inside = window_drag::inside(ui, true);
        if ui.input(|i| i.viewport().focused == Some(true)) {
            self.note_focus(None);
        }
        self.windows(ui.ctx(), draw);
        self.settle_drag();
    }

    fn screen_ui(&mut self, ui: &mut Ui, draw: &mut impl FnMut(&mut Ui, &Place)) {
        let (screen, kind) = (self.screen, self.kind());
        let resettable = !matches!(screen, Screen::User(_));
        let label = self.label(screen).to_string();
        let elsewhere = self.elsewhere();
        let (inside, windows) = (window_drag::inside(ui, true), self.seen());
        let at = inside.and_then(|r| window_drag::pointer(ui, r));
        let over = at.and_then(|at| window_drag::over(&windows, at));
        let guest = self.carried.as_ref().and_then(|c| c.carried.local(None, ui, inside));
        let size = ui.available_size();
        let old = self.sizes.insert(screen, size);
        if old.is_none() {
            // Another layout than before.
            self.hud_shape.remove(&screen);
        }
        let old = old.filter(|old| (*old - size).length() > 0.5);
        let shape = self.hud_shape.get(&screen).copied();
        let tree = self.tree_of(screen);
        if let Some((old, root)) = old.zip(tree.root()) {
            let shape = shape.or_else(|| hud_column(&tree.tiles, root, old.x).and_then(|c| Some(c.widths.get(c.at)? / old.y.max(1.0))));
            resized(&mut tree.tiles, root, old, size);
            if let Some(shape) = shape.filter(|_| (old.y - size.y).abs() > 0.5) {
                keep_hud_shape(&mut tree.tiles, root, size, shape);
            }
            if let Some(shape) = shape {
                self.hud_shape.insert(screen, shape);
            }
        }
        let tree = self.tree_of(screen);
        let titles = titles(tree);
        // Not `tree`: what the panels keep is drawn with.
        let mut tree = std::mem::replace(tree, Tree::empty(screen.tree_id()));
        let mut b = Behavior::new(ui.ctx(), draw, (kind, screen), &titles, self.locked);
        b.elsewhere = elsewhere;
        b.groups = groups(&tree);
        b.tabs = self.tabs;
        b.away = over.is_some_and(|o| o.is_some());
        b.reset = resettable.then(|| label.clone());
        let shown = tree.root().is_some_and(|r| tree.tiles.is_visible_in_layout(r));
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            if shown {
                crate::tile_drop::show(&mut tree, &mut b, ui);
            } else {
                empty(ui, &mut b, &label, tree.root().is_some());
            }
            guest.map(|at| window_drag::guest(&tree, ui, TAB_BAR, at, self.carried.as_ref().map_or("", |c| &c.carried.title)))
        }));
        let told = window_drag::Carried::told(ui, &b, &tree, None, over, at);
        let (acts, moved) = (b.acts, b.moved);
        // Also when it panicked: the user's layout is never lost with it.
        self.trees.insert(screen, tree);
        match drawn {
            Ok(to) => window_drag::note(&mut self.carried, told, to),
            Err(e) => resume_unwind(e),
        }
        if moved || !acts.is_empty() {
            self.hud_shape.remove(&screen);
        }
        for a in acts {
            self.act(screen, a);
        }
    }

    fn act(&mut self, s: Screen, a: Act) {
        match a {
            Act::Close(t) => self.close(s, t),
            Act::CloseOthers(t) => {
                let gone = close_others(self.tree_of(s), t);
                crate::screens::forget(&gone);
            }
            Act::PopOut(t) => self.pop_out(s, t),
            Act::Add(p, group) => self.add(p, group),
            Act::Copy(t) => {
                let tree = self.tree_of(s);
                let (pane, group) = (tree.tiles.get_pane(&t).cloned(), tree.tiles.parent_of(t));
                if let Some(p) = pane {
                    self.add_copy(p.panel, &p.copy, group, Some(p.clone()));
                }
            }
            Act::Become(t, to) => {
                let turned = turn(self.tree_of(s), t, to, &[]);
                if let Some((was, now)) = turned {
                    self.map_opened(s, &now, Some(was));
                }
            }
            Act::Settled(t) => activate(self.tree_of(s), t),
            Act::Reset => self.reset_layout(s),
            Act::Return | Act::Pin => {}
        }
    }

    pub(crate) fn close(&mut self, s: Screen, tile: TileId) {
        let gone = self.tree_of(s).remove_recursively(tile);
        crate::screens::forget(&gone);
    }

    /// Show a tab of the screen shown, in its window if it is popped out.
    pub(crate) fn bring_forward(&mut self, tile: TileId) {
        let pane = self.tree().tiles.get_pane(&tile).cloned();
        if let Some(w) = self.window_of(tile) {
            w.focus = true;
            w.tree.make_active(|_, t| matches!(t, Tile::Pane(p) if Some(p) == pane.as_ref()));
        } else {
            activate(self.tree(), tile);
        }
    }

    /// Add a panel to the screen shown as a tab of `group` (else of the first one there). One
    /// that can be open only once is moved there.
    pub fn add(&mut self, p: Panel, group: Option<TileId>) {
        if let Some(open) = self.find(p).filter(|_| !p.is_multi()) {
            if self.window_of(open).is_none()
                && let Some(g) = group
            {
                self.tree().move_tile_to_container(open, g, usize::MAX, false);
            }
            return self.bring_forward(open);
        }
        let first = panes(self.tree()).iter().any(|q| q.1 == p.into());
        if first {
            return self.add_copy(p, "", group, None);
        }
        self.insert(p.into(), group, None);
    }

    /// Another copy, with the settings `from` has.
    fn add_copy(&mut self, p: Panel, from: &str, group: Option<TileId>, of: Option<Pane>) {
        let pane = crate::screens::another(p, from);
        self.insert(pane, group, of);
    }

    /// `of`: the panel it is a copy of.
    fn insert(&mut self, pane: Pane, group: Option<TileId>, of: Option<Pane>) {
        let screen = self.screen;
        let beside = of.or_else(|| map_beside(self.tree(), group));
        self.map_opened(screen, &pane, beside);
        insert(self.tree(), pane, group);
    }

    /// A map opened beside another starts with what that one shows.
    pub(crate) fn map_opened(&mut self, screen: Screen, new: &Pane, beside: Option<Pane>) {
        if is_map(new.panel) && beside.as_ref().is_some_and(|b| is_map(b.panel) && b != new) {
            self.opened.push(((screen, new.clone()), beside.map(|b| (screen, b))));
        }
    }
}

/// The map a new one in `group` is beside: in the same place, else anywhere in this tree.
pub(crate) fn map_beside(tree: &Tree<Pane>, group: Option<TileId>) -> Option<Pane> {
    let shown = tree.active_tiles();
    let maps = panes(tree).into_iter().filter(|(_, p)| is_map(p.panel));
    maps.max_by_key(|(id, _)| (group.is_some() && tree.tiles.parent_of(*id) == group, shown.contains(id)))
        .map(|m| m.1)
}

/// Another kind of map in a tile: what it was, and is. It keeps its settings' name unless one of that
/// kind has it, here or in `open`.
pub(crate) fn turn(tree: &mut Tree<Pane>, tile: TileId, to: Panel, open: &[Pane]) -> Option<(Pane, Pane)> {
    let was = tree.tiles.get_pane(&tile)?.clone();
    let same = Pane {
        panel: to,
        copy: was.copy.clone(),
    };
    let taken = open.contains(&same) || panes(tree).iter().any(|p| p.1 == same);
    let now = if taken { crate::screens::another(to, &was.copy) } else { same };
    if let Some(Tile::Pane(p)) = tree.tiles.get_mut(tile) {
        p.clone_from(&now);
    }
    Some((was, now))
}

/// As a tab of `group`, else of the first group there.
pub fn insert(tree: &mut Tree<Pane>, pane: Pane, group: Option<TileId>) {
    // A window's only panel has no tab until it gets company.
    if let Some(only) = tree.root().filter(|r| tree.tiles.get_pane(r).is_some()) {
        tree.root = Some(tree.tiles.insert_tab_tile(vec![only]));
    }
    let new = tree.tiles.insert_pane(pane);
    let is_tabs = |id: &TileId| matches!(tree.tiles.get(*id), Some(Tile::Container(Container::Tabs(_)))) && tree.tiles.is_visible(*id);
    let first = || panes(tree).iter().filter_map(|p| tree.tiles.parent_of(p.0)).find(is_tabs);
    if let Some(Tile::Container(c)) = group.filter(is_tabs).or_else(first).and_then(|g| tree.tiles.get_mut(g)) {
        c.add_child(new);
        return activate(tree, new);
    }
    let own = tree.tiles.insert_tab_tile(vec![new]);
    tree.root = Some(match tree.root() {
        Some(root) => tree.tiles.insert_horizontal_tile(vec![root, own]),
        None => own,
    });
}

/// A screen without panels, or with all of them in windows.
fn empty<F: FnMut(&mut Ui, &Place)>(ui: &mut Ui, b: &mut Behavior<'_, F>, label: &str, away: bool) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, b.theme.bg);
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.4);
        ui.label(RichText::new(label).font(theme::bold(20.0)));
        if away {
            ui.label(tr!("This screen's panels are in their own windows."));
            return;
        }
        ui.label(tr!("This screen has no panels yet."));
        ui.add_space(8.0);
        if b.locked {
            ui.weak(tr!("Screens are locked (🔒 under ⚙ at the top right): unlock to add panels."));
        } else {
            ui.menu_button(tr!("Add panel…"), |ui| b.window_menu(ui, None));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_numbered_and_have_their_own_settings() {
        let mut d = Dock::new(None);
        d.add(Panel::Quick, None);
        d.add(Panel::Quick, None);
        let named = titles(d.tree());
        let quick: Vec<(&Pane, &String)> = named.iter().filter(|p| p.0.panel == Panel::Quick).collect();
        assert_eq!(quick.iter().map(|q| q.1.as_str()).collect::<Vec<_>>(), ["Quick", "Quick 2", "Quick 3"]);
        let second = quick[1].0.copy.clone();
        let of = |copy: &str| crate::settings::Key::<u32>::new("quick.test", || 2).at(copy);
        of(&second).set(&5);
        let third = crate::screens::another(Panel::Quick, &second).copy;
        assert_eq!((of(&second).get(), of(&third).get()), (5, 5));
        let tile = panes(d.tree()).into_iter().find(|p| p.1.copy == second).unwrap().0;
        d.close(Screen::Flight, tile);
        assert!(!of(&second).is_saved() && of(&third).is_saved());
        crate::settings::forget_panel(&third);
        (0..2).for_each(|_| d.add(Panel::Joystick, None));
        assert_eq!(panes(d.tree()).iter().filter(|p| p.1.panel == Panel::Joystick).count(), 1, "one of a kind");
    }

    #[test]
    fn a_new_map_is_told_what_it_was_opened_beside() {
        let mut d = Dock::new(None);
        let first = d.find(Panel::Map).unwrap();
        let group = d.tree().tiles.parent_of(first);
        d.add(Panel::Map, group);
        d.add(Panel::PlanMap, None);
        let maps = panes(d.tree()).into_iter().filter(|p| is_map(p.1.panel)).count();
        assert_eq!((maps, d.opened.len()), (3, 2));
        let first = (Screen::Flight, Pane::from(Panel::Map));
        assert_eq!(d.opened[0].1.as_ref(), Some(&first));
        assert!(d.opened[0].0 != first && d.opened[1].1.is_some());
    }

    /// With any number of copies, of any panel that may have them: every one its own, in the
    /// screen, in a window and back.
    #[test]
    fn many_copies_come_and_go() {
        for p in Group::columns().into_iter().flatten().flat_map(Group::panels).filter(|p| p.is_multi()) {
            let mut d = Dock::new(None);
            let copies = |d: &mut Dock| -> Vec<(TileId, Pane)> { panes(d.tree()).into_iter().filter(|q| q.1.panel == p).collect() };
            let start = copies(&mut d).len();
            (0..4).for_each(|_| d.add(p, None));
            let all = copies(&mut d);
            let names: std::collections::BTreeSet<&Pane> = all.iter().map(|c| &c.1).collect();
            assert_eq!((all.len(), names.len()), (start + 4, start + 4), "{p:?}");
            // The menu's "Add another", from a copy.
            d.act(Screen::Flight, Act::Copy(all[2].0));
            assert_eq!(copies(&mut d).len(), start + 5);
            // Two in windows, one of them closed there.
            d.pop_out(Screen::Flight, all[1].0);
            d.pop_out(Screen::Flight, all[3].0);
            assert_eq!((d.popouts.len(), copies(&mut d).len()), (2, start + 5));
            let gone = panes(&d.popouts[0].tree)[0].0;
            d.in_window(0, Act::Close(gone));
            assert!(d.in_window(1, Act::Add(p, None)).is_none(), "one more, in the window");
            d.close_windows();
            let left = copies(&mut d);
            assert_eq!((d.popouts.len(), left.len()), (0, start + 5), "{p:?}");
            assert!(left.iter().all(|c| c.1 != all[1].1) && left.iter().any(|c| c.1 == all[3].1));
            // Closed for good: the others stay.
            d.act(Screen::Flight, Act::Close(left[0].0));
            assert_eq!(copies(&mut d).len(), start + 4);
            // A duplicated screen has copies of its own.
            let screen = d.add_screen(crate::screens::Start::CopyOf(Screen::Flight));
            assert!(d.screen == screen && copies(&mut d).len() == start + 4);
        }
    }

    /// One of a kind is moved into the window it is added to.
    #[test]
    fn a_single_panel_moves_to_the_window() {
        let mut d = Dock::new(None);
        d.add(Panel::Joystick, None);
        let quick = d.find(Panel::Quick).unwrap();
        d.pop_out(Screen::Flight, quick);
        d.in_window(0, Act::Add(Panel::Joystick, None));
        assert_eq!(panes(&d.popouts[0].tree).len(), 2);
        assert_eq!(panes(d.tree()).iter().filter(|p| p.1.panel == Panel::Joystick).count(), 1);
        d.close_windows();
        assert_eq!(panes(d.tree()).iter().filter(|p| p.1.panel == Panel::Joystick).count(), 1);
    }

    /// A map of another kind in the same place, in the screen and in a window.
    #[test]
    fn a_map_turns_into_another_kind() {
        let mut d = Dock::new(None);
        let count = |d: &mut Dock, p: Panel| panes(d.tree()).iter().filter(|q| q.1.panel == p).count();
        let tile = d.find(Panel::Map).unwrap();
        d.act(Screen::Flight, Act::Become(tile, Panel::PlanMap));
        assert_eq!((count(&mut d, Panel::Map), d.find(Panel::PlanMap)), (0, Some(tile)));
        let was = (Screen::Flight, Pane::from(Panel::Map));
        assert_eq!(d.opened, [((Screen::Flight, Panel::PlanMap.into()), Some(was))], "it starts with the same view");
        // Its first copy is taken: another one.
        d.add(Panel::Map, None);
        let second = d.find(Panel::Map).unwrap();
        d.pop_out(Screen::Flight, second);
        let there = panes(&d.popouts[0].tree)[0].0;
        d.in_window(0, Act::Become(there, Panel::PlanMap));
        assert!(!panes(&d.popouts[0].tree)[0].1.copy.is_empty());
        d.close_windows();
        assert_eq!((count(&mut d, Panel::Map), count(&mut d, Panel::PlanMap)), (0, 2));
    }

    #[test]
    fn the_huds_column_keeps_its_shape() {
        let mut d = Dock::new(None);
        let root = d.tree().root().unwrap();
        let hud = |d: &mut Dock, w: f32| hud_column(&d.tree().tiles, root, w).map(|c| c.widths[c.at]).unwrap();
        let was = hud(&mut d, 1600.0);
        let shape = was / 800.0;
        let go = |d: &mut Dock, from: Vec2, to: Vec2| {
            resized(&mut d.tree().tiles, root, from, to);
            keep_hud_shape(&mut d.tree().tiles, root, to, shape);
        };
        let (start, low, tall) = (vec2(1600.0, 800.0), vec2(1600.0, 400.0), vec2(700.0, 2000.0));
        go(&mut d, start, low);
        assert!((hud(&mut d, 1600.0) - was / 2.0).abs() < 0.5);
        // Not over all of a narrow window; and back from there it is as it was.
        go(&mut d, low, tall);
        assert!((hud(&mut d, 700.0) - 490.0).abs() < 0.5);
        // What is under it keeps its share of the height.
        let hud_high = |d: &mut Dock, h: f32| {
            let c = hud_column(&d.tree().tiles, root, 1600.0).unwrap();
            let Some(Tile::Container(Container::Linear(l))) = d.tree().tiles.get(c.columns[c.at]) else {
                panic!("the HUD is over other panels")
            };
            l.shares.split(&l.children, h - GAP)[0] / (h - GAP)
        };
        let high = hud_high(&mut d, 2000.0);
        go(&mut d, tall, start);
        assert!((hud_high(&mut d, 800.0) - high).abs() < 1e-3);
        assert!((hud(&mut d, 1600.0) - was).abs() < 0.5);
    }

    #[test]
    fn the_map_takes_up_a_resize() {
        let mut d = Dock::new(None);
        let root = d.tree().root().unwrap();
        let sizes = |d: &mut Dock, w: f32| {
            let Some(Tile::Container(Container::Linear(l))) = d.tree().tiles.get(root) else {
                panic!("the root is a split")
            };
            l.shares.split(&l.children, w - GAP)
        };
        let old = vec2(1601.0, 800.0);
        let before = sizes(&mut d, old.x);
        resized(&mut d.tree().tiles, root, old, vec2(2001.0, 800.0));
        let after = sizes(&mut d, 2001.0);
        assert!(
            (after[0] - before[0]).abs() < 0.5 && (after[1] - before[1] - 400.0).abs() < 0.5,
            "{before:?} {after:?}"
        );
        resized(&mut d.tree().tiles, root, vec2(2001.0, 800.0), old);
        assert!((sizes(&mut d, old.x)[0] - before[0]).abs() < 0.5);
    }

    /// The arrows of a tab bar too narrow for its tabs: a click moves them one way only, and the last
    /// one can be brought out from under the arrow.
    #[test]
    fn the_arrow_reaches_the_last_tab() {
        use egui::{Event, Modifiers, PointerButton, Shape, pos2};
        let all = [Panel::Quick, Panel::Actions, Panel::DataGraph, Panel::Imu];
        let last = Panel::Imu.title();
        let mut bad = Vec::new();
        // Wide enough for some of a tab between the arrows.
        for (width, locked) in (185..420).step_by(7).flat_map(|w| [(w, false), (w, true)]) {
            let mut tiles = Tiles::default();
            let tabs = all.iter().map(|p| tiles.insert_pane(Pane::from(*p))).collect();
            let root = tiles.insert_tab_tile(tabs);
            let mut tree = Tree::new(egui::Id::unique("arrow"), root, tiles);
            let names = titles(&tree);
            let ctx = egui::Context::default();
            theme::set_fonts(&ctx);
            theme::apply(&ctx, theme::DEFAULT);
            let (mut frame, mut seen) = (0, Vec::new());
            let mut go = |events: Vec<Event>, seen: &mut Vec<(f32, f32)>| {
                frame += 1;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width as f32, 200.0))),
                    time: Some(f64::from(frame) / 60.0),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let mut draw = |_: &mut Ui, _: &Place| {};
                    let mut b = Behavior::new(ui.ctx(), &mut draw, (Screen::Flight, Screen::Flight), &names, locked);
                    tree.ui(&mut b, ui);
                });
                out.textures_delta.clear();
                for s in &out.shapes {
                    if let Shape::Text(t) = &s.shape
                        && t.galley.text() == last
                    {
                        let r = t.galley.rect.translate(t.pos.to_vec2());
                        seen.push((r.left(), s.clip_rect.right() - r.right()));
                    }
                }
            };
            (0..5).for_each(|_| go(Vec::new(), &mut seen));
            // Left of the bar's own two buttons, which a locked one doesn't have.
            let right = width as f32 - if locked { 17.0 } else { 80.0 };
            let mut turned = 0;
            for (x, clicks) in [(right, 8), (17.0, 8)] {
                let pos = pos2(x, 17.0);
                for _ in 0..clicks {
                    go(vec![Event::PointerMoved(pos)], &mut seen);
                    for pressed in [true, false] {
                        let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
                        let e = Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers,
                        };
                        go(vec![e], &mut seen);
                    }
                    (0..30).for_each(|_| go(Vec::new(), &mut seen));
                }
                if x == right {
                    turned = seen.len();
                }
            }
            let (there, back) = seen.split_at(turned);
            let most = |s: &[(f32, f32)], way: f32| s.windows(2).map(|w| (w[1].0 - w[0].0) * way).fold(0.0, f32::max);
            let wrong_way = (most(there, 1.0), most(back, -1.0));
            let room = there.last().map(|s| s.1);
            // Tabs that nearly fit are past the end with the first step, before it can be told.
            let nearly_fit = there.first().is_some_and(|s| s.1 > -1.0);
            let limit = if nearly_fit { SCROLL_SPEED / 60.0 } else { 1.0 };
            if wrong_way.0 > limit || wrong_way.1 > 1.0 || room.is_none_or(|r| r < 0.0) {
                bad.push((width, locked, wrong_way, room));
            }
        }
        assert!(
            bad.is_empty(),
            "(width, locked, moved the wrong way going right and left, room right of the last tab): {bad:?}"
        );
    }
}
