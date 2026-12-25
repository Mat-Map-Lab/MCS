//! The panels and how they are tiled: tabs and splits, dragged into place. No floating windows
//! (a rule of MCS). The arrangement is kept between runs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Vec2, vec2};
use egui_tiles::{Container, Linear, LinearDir, Tile, TileId, Tiles, Tree};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::connection::Chosen;
use crate::maps::MapId;
use crate::platform::{self, Edition};
use crate::popout::Popout;
pub use crate::registry::Panel;
use crate::screens::Entry;
use crate::tiling;

/// Goes up when saved layouts no longer fit; an older one is replaced by the default.
const VERSION: u32 = 2;

/// One open panel: which, and which copy of it ("" the first).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Pane {
    pub panel: Panel,
    pub copy: String,
}

impl From<Panel> for Pane {
    fn from(panel: Panel) -> Self {
        Self { panel, copy: String::new() }
    }
}

/// The copy's name given to a panel this version doesn't know: it is dropped, not the layout.
const UNKNOWN: &str = "?";
/// And to one saved by its name alone, before there were copies.
const OLD: &str = "old";

impl<'de> Deserialize<'de> for Pane {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let panel = Panel::deserialize(v.get("panel").unwrap_or(&v));
        let copy = if v.is_string() { Some(OLD) } else { v.get("copy").and_then(Value::as_str) };
        let copy = copy.unwrap_or_default();
        Ok(match panel {
            Ok(panel) => Self { panel, copy: copy.into() },
            Err(_) => Self {
                panel: Panel::Map,
                copy: UNKNOWN.into(),
            },
        })
    }
}

/// Where a panel is being drawn.
pub struct Place {
    pub panel: Panel,
    /// Which copy of it: for `settings::Key::at`.
    pub copy: String,
    /// What the screen is for: the built-in screen it is, or was made from.
    pub kind: Screen,
    pub screen: Screen,
}

/// The screens (src/shell/screens.ts), each with a layout of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Screen {
    Flight,
    Mission,
    Review,
    /// A fixed page, not panels.
    Vehicle,
    Simulate,
    /// A fixed page.
    Settings,
    /// One the user made; what it is for is its template's.
    User(u64),
}

impl From<Screen> for String {
    fn from(s: Screen) -> Self {
        match s {
            Screen::User(n) => format!("user-{n}"),
            s => format!("{s:?}"),
        }
    }
}

impl TryFrom<String> for Screen {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let user = s.strip_prefix("user-").and_then(|n| n.parse().ok()).map(Self::User);
        let known = Self::ALL.into_iter().find(|b| s == format!("{b:?}"));
        user.or(known).ok_or_else(|| format!("no screen {s}"))
    }
}

impl Screen {
    /// The built-in ones, in the app's order.
    pub const ALL: [Screen; 6] = [Self::Flight, Self::Mission, Self::Review, Self::Simulate, Self::Vehicle, Self::Settings];

    /// Those this MCS has.
    pub fn all() -> impl Iterator<Item = Screen> + Clone {
        Self::ALL.into_iter().filter(|s| s.is_in(platform::edition()))
    }

    fn is_in(self, e: Edition) -> bool {
        match e {
            Edition::Desktop => true,
            Edition::Planner => matches!(self, Self::Mission | Self::Settings),
            Edition::Demo => self != Self::Review,
        }
    }

    /// The one shown until another is chosen.
    pub fn first() -> Screen {
        Self::all().next().unwrap_or(Self::Mission)
    }

    /// Panels the user arranges; else a fixed page.
    pub fn is_tiled(self) -> bool {
        !matches!(self, Self::Vehicle | Self::Settings)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Flight => "FLIGHT",
            Self::Mission => "MISSION",
            Self::Review => "REVIEW",
            Self::Vehicle => "VEHICLE",
            Self::Simulate => "SIMULATE",
            Self::Settings => "SETTINGS",
            Self::User(_) => "SCREEN",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Flight => "✈",
            Self::Mission => "⌖",
            Self::Review => "∿",
            Self::Vehicle => "⚒",
            Self::Simulate => "◈",
            Self::Settings => "☰",
            Self::User(_) => "◫",
        }
    }

    pub(crate) fn default_tree(self) -> Tree<Pane> {
        let mut tiles = Tiles::default();
        let tabs = |tiles: &mut Tiles<Pane>, panels: &[Panel]| {
            let panes = {
                let here = panels.iter().filter(|p| p.is_in(platform::edition()));
                here.map(|p| tiles.insert_pane((*p).into())).collect()
            };
            tiles.insert_tab_tile(panes)
        };
        let root = match self {
            Self::Flight => {
                let hud = tabs(&mut tiles, &[Panel::Hud]);
                let below = tabs(&mut tiles, &BELOW_HUD);
                let left = split(&mut tiles, LinearDir::Vertical, (hud, 0.5), (below, 0.5));
                let map = tabs(&mut tiles, &[Panel::Map, Panel::Parameters, Panel::ParamGroups]);
                split(&mut tiles, LinearDir::Horizontal, (left, 0.33), (map, 0.67))
            }
            Self::Mission => {
                let map = tabs(&mut tiles, &[Panel::PlanMap]);
                let table = tabs(&mut tiles, &[Panel::Waypoints]);
                let graph = tabs(&mut tiles, &[Panel::MissionGraph]);
                let below = split(&mut tiles, LinearDir::Horizontal, (table, 0.5), (graph, 0.5));
                split(&mut tiles, LinearDir::Vertical, (map, 0.64), (below, 0.36))
            }
            // src/shell/ReviewView.tsx: the messages 400 wide, the playback 260 high.
            Self::Review => {
                let graph = tabs(&mut tiles, &[Panel::LogGraph]);
                let map = tabs(&mut tiles, &[Panel::LogMap]);
                let left = split(&mut tiles, LinearDir::Vertical, (graph, 0.5), (map, 0.5));
                let messages = tabs(&mut tiles, &[Panel::LogMessages]);
                let playback = tabs(&mut tiles, &[Panel::LogPlayback]);
                let right = split(&mut tiles, LinearDir::Vertical, (messages, 0.68), (playback, 0.32));
                split(&mut tiles, LinearDir::Horizontal, (left, 0.75), (right, 0.25))
            }
            // src/shell/SimView.tsx: the simulator's panels 360 wide, the log 220 high.
            Self::Simulate => {
                let hud = tabs(&mut tiles, &[Panel::Hud]);
                let below = tabs(&mut tiles, &[Panel::Actions, Panel::Waypoints, Panel::Messages]);
                let left = split(&mut tiles, LinearDir::Vertical, (hud, 0.5), (below, 0.5));
                let map = tabs(&mut tiles, &[Panel::Map]);
                let setup = tabs(&mut tiles, &[Panel::SimSetup]);
                let log = tabs(&mut tiles, &[Panel::SimLog]);
                let right = split(&mut tiles, LinearDir::Vertical, (setup, 0.73), (log, 0.27));
                let rest = split(&mut tiles, LinearDir::Horizontal, (map, 0.69), (right, 0.31));
                split(&mut tiles, LinearDir::Horizontal, (left, 0.27), (rest, 0.73))
            }
            Self::Vehicle | Self::Settings | Self::User(_) => return Tree::empty(self.tree_id()),
        };
        Tree::new(self.tree_id(), root, tiles)
    }

    pub(crate) fn tree_id(self) -> egui::Id {
        egui::Id::unique(String::from(self))
    }
}

/// FLIGHT's tabs below the HUD.
const BELOW_HUD: [Panel; 8] = [
    Panel::Quick,
    Panel::Actions,
    Panel::Messages,
    Panel::Status,
    Panel::Waypoints,
    Panel::LogPlayback,
    Panel::DataGraph,
    Panel::Imu,
];

fn split(tiles: &mut Tiles<Pane>, dir: LinearDir, a: (TileId, f32), b: (TileId, f32)) -> TileId {
    let mut l = Linear::new(dir, vec![a.0, b.0]);
    l.shares.set_share(a.0, a.1);
    l.shares.set_share(b.0, b.1);
    tiles.insert_container(Container::Linear(l))
}

/// What is kept beside the layouts.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub link: Chosen,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    screen: Screen,
    locked: bool,
    /// Each a `Tree<Pane>`: one that can't be read costs only itself.
    trees: BTreeMap<String, Value>,
    #[serde(default)]
    screens: Vec<Value>,
    /// What each layout was last laid out in.
    #[serde(default)]
    sizes: BTreeMap<String, Vec2>,
    #[serde(default)]
    window: Window,
    #[serde(default)]
    kept: Value,
    /// Panels added to the default layouts since, that this one was offered already.
    #[serde(default)]
    offered: u32,
}

/// 1: the Mission Graph beside the Mission panel. 2: Log Playback and the graphs on FLIGHT.
const OFFERED: u32 = 2;

/// The Mission Graph beside the table, where MISSION is still as it was before there was one.
fn offer_graph(tree: &mut Tree<Pane>) {
    let mut panes: Vec<Panel> = tiling::panes(tree).into_iter().map(|p| p.1.panel).collect();
    panes.sort();
    let table = tiling::panes(tree).into_iter().find(|p| p.1.panel == Panel::Waypoints);
    if panes == [Panel::PlanMap, Panel::Waypoints]
        && let Some(host) = table.and_then(|t| tree.tiles.parent_of(t.0))
    {
        let graph = tree.tiles.insert_pane(Panel::MissionGraph.into());
        split_off(tree, host, graph, LinearDir::Horizontal, 0.5);
    }
}

/// The last of [`BELOW_HUD`], hidden behind the tab shown, where FLIGHT has the others.
fn offer_graphs(tree: &mut Tree<Pane>) {
    let panes = tiling::panes(tree);
    let of = |p: Panel| panes.iter().find(|(_, pane)| pane.panel == p).map(|(tile, _)| *tile);
    let beside = [Panel::Status, Panel::Quick, Panel::Messages, Panel::Actions].into_iter().find_map(of);
    let Some(host) = beside.and_then(|t| tree.tiles.parent_of(t)) else { return };
    for p in [Panel::LogPlayback, Panel::DataGraph, Panel::Imu] {
        if of(p).is_none() && p.is_in(platform::edition()) {
            let pane = tree.tiles.insert_pane(p.into());
            if let Some(Tile::Container(c)) = tree.tiles.get_mut(host) {
                c.add_child(pane);
            }
        }
    }
}

/// Put a pane in a group of its own beside (or below) `host`, which keeps `share` of its place.
fn split_off(tree: &mut Tree<Pane>, host: TileId, pane: TileId, dir: LinearDir, share: f32) {
    let parent = tree.tiles.parent_of(host);
    let tabs = tree.tiles.insert_tab_tile(vec![pane]);
    let both = split(&mut tree.tiles, dir, (host, share), (tabs, 1.0 - share));
    match parent.and_then(|id| tree.tiles.get_mut(id)) {
        Some(Tile::Container(c)) => {
            let _ = c.replace_child(host, both);
            if let Container::Linear(l) = c {
                l.shares.replace_with(host, both);
            }
        }
        _ => tree.root = Some(both),
    }
}

/// The main window, as it was left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub size: Vec2,
    pub maximized: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            size: vec2(1600.0, 900.0),
            maximized: false,
        }
    }
}

impl Window {
    pub fn note(&mut self, ctx: &egui::Context) {
        let (rect, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if minimized {
            return;
        }
        self.maximized = maximized;
        if let Some(r) = rect.filter(|_| !maximized) {
            self.size = r.size();
        }
    }
}

pub struct Dock {
    pub(crate) trees: BTreeMap<Screen, Tree<Pane>>,
    pub(crate) sizes: BTreeMap<Screen, Vec2>,
    /// The HUD's column on each: its width to the screen's height, as the user last had it.
    pub(crate) hud_shape: BTreeMap<Screen, f32>,
    /// In the top bar's order, hidden ones too.
    pub screens: Vec<Entry>,
    pub screen: Screen,
    /// Nothing about the screens and panels can be changed (panels can still be resized).
    pub locked: bool,
    pub kept: Kept,
    pub window: Window,
    /// Maps opened since they were last drawn, and the one each was opened beside.
    pub opened: Vec<(MapId, Option<MapId>)>,
    pub(crate) popouts: Vec<Popout>,
    pub(crate) tabs: bool,
    file: Option<PathBuf>,
    /// As last saved.
    saved: String,
}

/// A layout as saved, made fit: no unknown panels, and each at most once unless it may have copies.
pub(crate) fn read_tree(id: egui::Id, v: Value, mission: bool) -> Option<Tree<Pane>> {
    let read: Tree<Pane> = serde_json::from_value(v).ok()?;
    let mut tree = Tree::new(id, read.root()?, read.tiles);
    for t in tree.tiles.tiles_mut() {
        if let Tile::Pane(p) = t
            && p.copy == OLD
        {
            p.copy.clear();
            // The Mission Map was the Map on MISSION.
            if p.panel == Panel::Map && mission {
                p.panel = Panel::PlanMap;
            }
        }
    }
    let mut panes = tiling::panes(&tree);
    // A pop-out is back in its place.
    let all: Vec<TileId> = tree.tiles.tile_ids().collect();
    all.into_iter().for_each(|t| tree.tiles.set_visible(t, true));
    panes.sort_by(|a, b| a.1.cmp(&b.1));
    for (i, (tile, p)) in panes.iter().enumerate() {
        let again = i > 0 && (panes[i - 1].1 == *p || (!p.panel.is_multi() && panes[i - 1].1.panel == p.panel));
        if again || p.copy == UNKNOWN || !p.panel.is_in(platform::edition()) {
            tree.remove_recursively(*tile);
        }
    }
    Some(tree)
}

impl Dock {
    /// The layouts saved in `file`, else the default ones.
    pub fn new(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let saved = serde_json::from_str::<Saved>(&text).ok().filter(|s| s.version == VERSION);
        let mut dock = Self {
            trees: BTreeMap::new(),
            sizes: BTreeMap::new(),
            hud_shape: BTreeMap::new(),
            screens: crate::screens::read(vec![]),
            screen: Screen::first(),
            locked: false,
            kept: Kept::default(),
            window: Window::default(),
            opened: Vec::new(),
            popouts: Vec::new(),
            tabs: true,
            file,
            saved: text,
        };
        if let Some(s) = saved {
            dock.screens = crate::screens::read(s.screens);
            for (name, tree) in s.trees {
                let Ok(screen) = Screen::try_from(name) else { continue };
                if let Some(mut tree) = read_tree(screen.tree_id(), tree, screen == Screen::Mission) {
                    if s.offered < 1 && screen == Screen::Mission {
                        offer_graph(&mut tree);
                    }
                    if s.offered < 2 && screen == Screen::Flight {
                        offer_graphs(&mut tree);
                    }
                    dock.trees.insert(screen, tree);
                }
            }
            dock.sizes = s.sizes.into_iter().filter_map(|(n, v)| Some((Screen::try_from(n).ok()?, v))).collect();
            if dock.screens.iter().any(|e| e.screen == s.screen) {
                dock.screen = s.screen;
            }
            (dock.locked, dock.window) = (s.locked, s.window);
            dock.kept = serde_json::from_value(s.kept).unwrap_or_default();
        }
        dock
    }

    /// Nothing was saved yet.
    pub(crate) fn is_new(&self) -> bool {
        self.saved.is_empty()
    }

    /// Only the map, filling the window (benchmarks and pictures).
    pub fn map_only() -> Self {
        let mut tiles = Tiles::default();
        let map = tiles.insert_pane(Panel::Map.into());
        let tree = Tree::new(egui::Id::unique("dock"), map, tiles);
        Self {
            trees: BTreeMap::from([(Screen::Flight, tree)]),
            screen: Screen::Flight,
            locked: true,
            tabs: false,
            ..Self::new(None)
        }
    }

    /// What the screen shown is for: the built-in screen it is, or was made from.
    pub fn kind(&self) -> Screen {
        self.kind_of(self.screen)
    }

    pub(crate) fn kind_of(&self, s: Screen) -> Screen {
        match s {
            Screen::User(_) => self.entry(s).and_then(|e| e.template).unwrap_or(Screen::Flight),
            s => s,
        }
    }

    pub(crate) fn tree(&mut self) -> &mut Tree<Pane> {
        self.tree_of(self.screen)
    }

    pub(crate) fn tree_of(&mut self, s: Screen) -> &mut Tree<Pane> {
        self.trees.entry(s).or_insert_with(|| s.default_tree())
    }

    /// Where a panel (any copy) is on the screen shown.
    pub(crate) fn find(&mut self, p: Panel) -> Option<TileId> {
        let found = tiling::panes(self.tree());
        found.into_iter().filter(|f| f.1.panel == p).min_by(|a, b| a.1.cmp(&b.1)).map(|f| f.0)
    }

    /// On any screen.
    pub fn holds(&self, p: &Pane) -> bool {
        self.trees.values().any(|t| tiling::panes(t).iter().any(|q| q.1 == *p))
    }

    pub fn holds_on(&self, s: Screen, p: &Pane) -> bool {
        self.trees.get(&s).is_some_and(|t| tiling::panes(t).iter().any(|q| q.1 == *p))
    }

    /// In view on the screen shown.
    pub fn shows_here(&self, p: Panel) -> bool {
        let shown = self.trees.get(&self.screen).filter(|_| self.screen.is_tiled());
        shown.is_some_and(|t| tiling::shows(t, p))
    }

    /// In view, there or in a window.
    pub fn shows(&self, p: Panel) -> bool {
        self.popouts.iter().any(|w| tiling::shows(&w.tree, p)) || self.shows_here(p)
    }

    /// On the screen shown.
    pub fn is_open(&mut self, p: Panel) -> bool {
        self.find(p).is_some()
    }

    /// Open a panel beside what is there, or close it.
    pub fn toggle(&mut self, p: Panel) {
        match self.find(p) {
            Some(id) => self.close(self.screen, id),
            None => self.add(p, None),
        }
    }

    /// [`Dock::show`] on a screen that may not be the one shown (a window's of its own).
    pub fn show_on(&mut self, screen: Screen, p: Panel, beside: &[Panel], below: Panel) {
        let shown = std::mem::replace(&mut self.screen, screen);
        self.show(p, beside, below);
        self.screen = shown;
    }

    /// Bring a panel to the front on the screen shown: where it is, else as a tab with the first
    /// of `beside` that is open, else below `below`.
    pub fn show(&mut self, p: Panel, beside: &[Panel], below: Panel) {
        if let Some(id) = self.find(p) {
            return self.bring_forward(id);
        }
        let group = beside.iter().find_map(|b| self.find(*b)).and_then(|id| self.tree().tiles.parent_of(id));
        if group.is_some() {
            return self.add(p, group);
        }
        let host = self.find(below);
        let tree = self.tree();
        let Some(host) = host.and_then(|id| tree.tiles.parent_of(id)) else {
            return self.add(p, None);
        };
        let pane = tree.tiles.insert_pane(p.into());
        split_off(tree, host, pane, LinearDir::Vertical, 0.6);
    }

    /// The layouts with their pop-outs back in place.
    pub(crate) fn whole_trees(&self) -> BTreeMap<Screen, Tree<Pane>> {
        let mut trees = self.trees.clone();
        for p in &self.popouts {
            if let Some(t) = trees.get_mut(&p.screen) {
                p.back(t);
            }
        }
        trees
    }

    /// Save the layouts if they changed. Call it when no drag is going on.
    pub fn save(&mut self) {
        let Some(file) = &self.file else { return };
        let trees = self.whole_trees();
        let value = |t| serde_json::to_value(t).unwrap_or_default();
        let now = Saved {
            version: VERSION,
            screen: self.screen,
            locked: self.locked,
            trees: trees.iter().map(|(s, t)| ((*s).into(), value(t))).collect(),
            screens: self.screens.iter().filter_map(|e| serde_json::to_value(e).ok()).collect(),
            sizes: self.sizes.iter().map(|(s, v)| ((*s).into(), *v)).collect(),
            window: self.window,
            kept: serde_json::to_value(&self.kept).unwrap_or_default(),
            offered: OFFERED,
        };
        let Ok(text) = serde_json::to_string(&now) else { return };
        if text != self.saved {
            if let Err(e) = write_whole(file, text.as_bytes()) {
                log::warn!("layout not saved in {}: {e}", file.display());
            }
            self.saved = text;
        }
    }
}

/// Write a file so that it is never left half written.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mcs-native-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn each_screen_keeps_a_layout_of_its_own() {
        let file = file("dock");
        let mut d = Dock::new(Some(file.clone()));
        assert!(d.screen == Screen::Flight && d.is_open(Panel::Hud) && d.is_open(Panel::Waypoints));
        assert!(!d.is_open(Panel::Inspector), "opened from the menu");
        d.toggle(Panel::Quick);
        d.screen = Screen::Mission;
        d.toggle(Panel::Quick);
        d.locked = true;
        d.kept.link.port = 7;
        d.save();
        let mut again = Dock::new(Some(file.clone()));
        assert!(again.screen == Screen::Mission && again.is_open(Panel::Quick) && again.locked);
        assert_eq!(again.kept.link.port, 7);
        again.screen = Screen::Flight;
        assert!(!again.is_open(Panel::Quick) && again.is_open(Panel::Hud));
        again.toggle(Panel::Quick);
        assert!(again.is_open(Panel::Quick));
        std::fs::write(&file, "{\"version\":1}").unwrap();
        assert!(Dock::new(Some(file.clone())).is_open(Panel::Quick), "an old layout: the default");
        std::fs::remove_file(file).unwrap();
    }

    /// A layout from before the Mission Graph gets it once; one the user arranged is left alone.
    #[test]
    fn the_graph_comes_once() {
        let file = file("graph");
        let mut d = Dock::new(Some(file.clone()));
        d.screen = Screen::Mission;
        assert!(d.is_open(Panel::MissionGraph));
        d.toggle(Panel::MissionGraph);
        d.save();
        assert!(!Dock::new(Some(file.clone())).is_open(Panel::MissionGraph), "closed by the user");
        let old = std::fs::read_to_string(&file).unwrap().replace("\"offered\":2", "\"offered\":0");
        std::fs::write(&file, old).unwrap();
        let mut d = Dock::new(Some(file.clone()));
        assert!(d.is_open(Panel::MissionGraph) && d.is_open(Panel::Waypoints) && d.is_open(Panel::PlanMap));
        std::fs::remove_file(file).unwrap();
        let mut own = Screen::Flight.default_tree();
        let was = tiling::panes(&own).len();
        offer_graph(&mut own);
        assert_eq!(tiling::panes(&own).len(), was);
    }

    /// A panel this version doesn't know goes, a panel saved by its name alone stays.
    #[test]
    fn a_layout_from_another_version_is_kept() {
        let tree = Screen::Mission.default_tree();
        let text = serde_json::to_string(&tree).unwrap();
        let text = text
            .replace("{\"panel\":\"PlanMap\",\"copy\":\"\"}", "\"Map\"")
            .replace("Waypoints", "Hologram");
        assert!(text.contains("Hologram"));
        let read = read_tree(tree.id(), serde_json::from_str(&text).unwrap(), true).unwrap();
        assert_eq!(
            tiling::panes(&read).into_iter().map(|p| p.1).collect::<Vec<_>>(),
            [Panel::PlanMap.into(), Panel::MissionGraph.into()]
        );
    }
}
