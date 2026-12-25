//! A screen's layout as the React app saved it (dockview's JSON), as one of ours.

use std::collections::BTreeSet;

use eframe::egui;
use egui_tiles::{Container, Linear, LinearDir, Tabs, TileId, Tiles, Tree};
use serde_json::Value;

use crate::dock::Pane;

/// A group of tabs, or a row / column of others.
enum Node {
    Tabs {
        id: String,
        views: Vec<String>,
        active: Option<String>,
        size: f32,
    },
    Split {
        children: Vec<Self>,
        size: f32,
    },
}

/// Layouts are files from anywhere: no deeper than anybody splits.
const DEEPEST: usize = 24;

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(String::from)
}

fn group(data: &Value, size: f32) -> Node {
    let views = data.get("views").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    Node::Tabs {
        id: text(data, "id").unwrap_or_default(),
        views: views.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        active: text(data, "activeView"),
        size,
    }
}

fn node(v: &Value, deep: usize) -> Option<Node> {
    let size = v.get("size").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 1e5) as f32;
    let data = v.get("data")?;
    match v.get("type")?.as_str()? {
        "leaf" => Some(group(data, size)),
        "branch" if deep < DEEPEST => {
            let children = data.as_array()?.iter().filter_map(|c| node(c, deep + 1)).collect();
            Some(Node::Split { children, size })
        }
        _ => None,
    }
}

impl Node {
    fn size(&self) -> f32 {
        match self {
            Self::Tabs { size, .. } | Self::Split { size, .. } => *size,
        }
    }

    fn each<'a>(&'a mut self, f: &mut dyn FnMut(&'a mut Vec<String>, &str)) {
        match self {
            Self::Tabs { id, views, .. } => f(views, id),
            Self::Split { children, .. } => children.iter_mut().for_each(|c| c.each(f)),
        }
    }

    /// The panels of a window go back where it was popped out of: that group stayed, hidden.
    fn put_back(&mut self, home: Option<&str>, views: &mut Vec<String>) {
        self.each(&mut |group, id| {
            if home.map_or(group.is_empty(), |h| h == id) {
                group.append(views);
            }
        });
    }
}

struct Build<'a> {
    tiles: Tiles<Pane>,
    pane: &'a dyn Fn(&str) -> Option<Pane>,
    unknown: BTreeSet<String>,
}

impl Build<'_> {
    /// Groups without a panel we have leave their room to the others.
    fn add(&mut self, n: &Node, dir: LinearDir) -> Option<TileId> {
        match n {
            Node::Tabs { views, active, .. } => {
                let mut tabs = Tabs::default();
                for v in views {
                    let Some(p) = (self.pane)(v) else {
                        self.unknown.insert(super::parts::module_of(v).into());
                        continue;
                    };
                    let id = self.tiles.insert_pane(p);
                    tabs.add_child(id);
                    if tabs.active.is_none() || active.as_ref() == Some(v) {
                        tabs.set_active(id);
                    }
                }
                (!tabs.children.is_empty()).then(|| self.tiles.insert_container(Container::Tabs(tabs)))
            }
            Node::Split { children, .. } => {
                let across = match dir {
                    LinearDir::Horizontal => LinearDir::Vertical,
                    LinearDir::Vertical => LinearDir::Horizontal,
                };
                let made: Vec<(TileId, f32)> = children.iter().filter_map(|c| Some((self.add(c, across)?, c.size()))).collect();
                if made.len() < 2 {
                    return made.first().map(|c| c.0);
                }
                let sum: f32 = made.iter().map(|c| c.1).sum();
                let mut l = Linear::new(dir, made.iter().map(|c| c.0).collect());
                for (id, size) in &made {
                    // One that says nothing, or next to nothing, can still be found.
                    let share = if sum > 0.0 { size / sum } else { 1.0 / made.len() as f32 };
                    l.shares.set_share(*id, share.max(0.05));
                }
                Some(self.tiles.insert_container(Container::Linear(l)))
            }
        }
    }
}

/// The panels' ids in a layout.
pub fn panels(layout: &Value) -> Vec<String> {
    layout
        .get("panels")
        .and_then(Value::as_object)
        .map_or_else(Vec::new, |p| p.keys().cloned().collect())
}

/// `pane`: ours for a panel's id. Returned with the modules there is none for. None: not a layout.
pub fn tree(id: egui::Id, layout: &Value, pane: &dyn Fn(&str) -> Option<Pane>) -> Option<(Tree<Pane>, BTreeSet<String>)> {
    let grid = layout.get("grid")?;
    let mut root = node(grid.get("root")?, 0)?;
    for list in ["popoutGroups", "floatingGroups"] {
        for w in layout.get(list).and_then(Value::as_array).into_iter().flatten() {
            let mut views = Vec::new();
            let inside = match (w.get("grid").and_then(|g| g.get("root")), w.get("data")) {
                (Some(g), _) => node(g, 0),
                (None, Some(d)) => Some(group(d, 0.0)),
                _ => None,
            };
            if let Some(mut n) = inside {
                n.each(&mut |v, _| views.append(v));
            }
            let home = text(w, "gridReferenceGroup");
            if home.is_some() {
                root.put_back(home.as_deref(), &mut views);
            }
            root.put_back(None, &mut views);
            if !views.is_empty() {
                // Nowhere to return to: beside the rest.
                if !matches!(root, Node::Split { .. }) {
                    let first = std::mem::replace(&mut root, Node::Split { children: vec![], size: 1.0 });
                    root = Node::Split {
                        children: vec![first],
                        size: 1.0,
                    };
                }
                if let Node::Split { children, .. } = &mut root {
                    let size = children.iter().map(Node::size).fold(0.0, f32::max) / 2.0;
                    children.push(Node::Tabs {
                        id: String::new(),
                        views,
                        active: None,
                        size,
                    });
                }
            }
        }
    }
    let dir = if text(grid, "orientation").as_deref() == Some("VERTICAL") {
        LinearDir::Vertical
    } else {
        LinearDir::Horizontal
    };
    let mut b = Build {
        tiles: Tiles::default(),
        pane,
        unknown: BTreeSet::new(),
    };
    let tree = match b.add(&root, dir) {
        Some(root) => Tree::new(id, root, b.tiles),
        None => Tree::empty(id),
    };
    Some((tree, b.unknown))
}
