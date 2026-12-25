//! The list of screens in the top bar (src/shell/screens.ts): the built-in ones, which can be
//! renamed, moved and hidden, and the user's own, made as a copy of a screen or from a template.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::dock::{Dock, Panel, Screen};
use crate::tiling;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub screen: Screen,
    pub label: String,
    pub icon: String,
    #[serde(default)]
    pub hidden: bool,
    /// A user's screen: the built-in one whose layout it started from; none: empty.
    #[serde(default)]
    pub template: Option<Screen>,
}

pub const ICONS: [&str; 12] = ["✈", "⌖", "◫", "▣", "◉", "★", "⚑", "⬡", "◆", "☀", "⚙", "⌂"];
/// Longest name.
pub const NAME: usize = 24;

fn built_in(s: Screen) -> Entry {
    Entry {
        screen: s,
        label: s.title().into(),
        icon: s.icon().into(),
        hidden: false,
        template: None,
    }
}

impl Entry {
    pub fn is_built_in(&self) -> bool {
        !matches!(self.screen, Screen::User(_))
    }
}

/// The saved list with the built-in screens it lacks (new in this version), each after the one
/// before it. Pages keep their names.
pub fn read(saved: Vec<Value>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for e in saved.into_iter().filter_map(|v| serde_json::from_value::<Entry>(v).ok()) {
        if out.iter().any(|o| o.screen == e.screen) {
            continue;
        }
        let page = e.is_built_in() && !e.screen.is_tiled();
        out.push(if page {
            Entry {
                hidden: e.hidden,
                ..built_in(e.screen)
            }
        } else {
            e
        });
    }
    for (i, s) in Screen::ALL.into_iter().enumerate() {
        if out.iter().any(|e| e.screen == s) {
            continue;
        }
        let place = |p: &Screen| out.iter().position(|e| e.screen == *p);
        let at = Screen::ALL[..i].iter().rev().find_map(place).map_or(0, |p| p + 1);
        out.insert(at, built_in(s));
    }
    if out.iter().all(|e| e.hidden) {
        out.iter_mut().for_each(|e| e.hidden = false);
    }
    out
}

/// What a new screen starts as.
#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    CopyOf(Screen),
    From(Screen),
    Empty,
}

impl Dock {
    pub fn entry(&self, s: Screen) -> Option<&Entry> {
        self.screens.iter().find(|e| e.screen == s)
    }

    pub fn entry_mut(&mut self, s: Screen) -> Option<&mut Entry> {
        self.screens.iter_mut().find(|e| e.screen == s)
    }

    pub fn label(&self, s: Screen) -> &str {
        self.entry(s).map_or(s.title(), |e| &e.label)
    }

    /// "NAME", "NAME 2", …: one no other screen has.
    fn unused_label(&self, base: &str) -> String {
        let used = |l: &str| self.screens.iter().any(|e| e.label.eq_ignore_ascii_case(l));
        let numbered = (2..).map(|n| format!("{base} {n}"));
        std::iter::once(base.to_string()).chain(numbered).find(|l| !used(l)).unwrap_or_default()
    }

    /// Add a screen and show it.
    pub fn add_screen(&mut self, start: Start) -> Screen {
        let ids = self.screens.iter().filter_map(|e| if let Screen::User(n) = e.screen { Some(n) } else { None });
        let screen = Screen::User(ids.max().unwrap_or(0) + 1);
        let new = |label, icon: &str, template| Entry {
            screen,
            label,
            icon: icon.into(),
            hidden: false,
            template,
        };
        match start {
            Start::CopyOf(from) => {
                let mut tree = self.tree_of(from).clone();
                for p in self.popouts.iter().filter(|p| p.screen == from) {
                    p.back(&mut tree);
                }
                let mut tree = tiling::with_id(tree, screen.tree_id());
                // Copies of panels get settings of their own, started from these.
                for t in tree.tiles.tiles_mut() {
                    let egui_tiles::Tile::Pane(p) = t else { continue };
                    let old = p.clone();
                    if !p.copy.is_empty() {
                        *p = self.kept.another(p.panel, &p.copy);
                    }
                    if crate::maps::is_map(p.panel) {
                        self.opened.push(((screen, p.clone()), Some((from, old))));
                    }
                }
                self.trees.insert(screen, tree);
                if let Some(size) = self.sizes.get(&from).copied() {
                    self.sizes.insert(screen, size);
                }
                let e = self.entry(from).cloned().unwrap_or_else(|| built_in(from));
                let template = if e.is_built_in() { Some(e.screen) } else { e.template };
                let entry = new(self.unused_label(&e.label), &e.icon, template);
                let at = self.screens.iter().position(|e| e.screen == from).map_or(self.screens.len(), |i| i + 1);
                self.screens.insert(at, entry);
            }
            Start::From(from) => {
                self.trees.insert(screen, tiling::with_id(from.default_tree(), screen.tree_id()));
                let label = self.unused_label("SCREEN");
                self.screens.push(new(label, "◫", Some(from)));
            }
            Start::Empty => {
                let label = self.unused_label("SCREEN");
                self.screens.push(new(label, "◫", None));
            }
        }
        self.screen = screen;
        screen
    }

    /// To show instead of `s`: its nearest shown neighbor, left first.
    fn neighbor(&self, s: Screen) -> Screen {
        let Some(i) = self.screens.iter().position(|e| e.screen == s) else {
            return Screen::Flight;
        };
        let shown = |i: Option<usize>| self.screens.get(i?).filter(|e| !e.hidden).map(|e| e.screen);
        let near = (1..self.screens.len()).find_map(|d| shown(i.checked_sub(d)).or_else(|| shown(Some(i + d))));
        near.unwrap_or(Screen::Flight)
    }

    pub fn can_hide(&self) -> bool {
        self.screens.iter().filter(|e| !e.hidden).count() > 1
    }

    pub fn hide(&mut self, s: Screen, hidden: bool) {
        if hidden && !self.can_hide() {
            return;
        }
        if hidden && self.screen == s {
            self.screen = self.neighbor(s);
        }
        if let Some(e) = self.entry_mut(s) {
            e.hidden = hidden;
        }
    }

    /// Delete a user's screen, its layout and what its copies of panels kept.
    pub fn delete_screen(&mut self, s: Screen) {
        if !matches!(s, Screen::User(_)) {
            return;
        }
        if self.screen == s {
            self.screen = self.neighbor(s);
        }
        self.popouts.retain(|p| p.screen != s);
        if let Some(t) = self.trees.remove(&s) {
            for (_, p) in tiling::panes(&t).into_iter().filter(|p| !p.1.copy.is_empty()) {
                self.kept.forget_panel(&p.copy);
            }
        }
        // Its first maps' (map_view.rs).
        crate::settings::forget_panel(&String::from(s));
        self.sizes.remove(&s);
        self.screens.retain(|e| e.screen != s);
    }

    /// Put a screen before or after another.
    pub fn move_screen(&mut self, s: Screen, to: Screen, after: bool) {
        let Some(from) = self.screens.iter().position(|e| e.screen == s).filter(|_| s != to) else {
            return;
        };
        let e = self.screens.remove(from);
        let at = self.screens.iter().position(|e| e.screen == to).map_or(from, |i| i + usize::from(after));
        self.screens.insert(at, e);
    }

    /// A screen's panels in their default places; its pop-outs close. Not for the user's own:
    /// they only started from a template.
    pub fn reset_layout(&mut self, s: Screen) {
        if s.is_tiled() && !matches!(s, Screen::User(_)) {
            self.popouts.retain(|p| p.screen != s);
            self.trees.insert(s, s.default_tree());
            self.sizes.remove(&s);
        }
    }

    /// The built-in screens as they come, before the user's own, which stay as they are.
    pub fn reset_screens(&mut self) {
        let own: Vec<Entry> = self.screens.iter().filter(|e| !e.is_built_in()).cloned().collect();
        self.screens = Screen::ALL.into_iter().map(built_in).chain(own).collect();
        Screen::ALL.into_iter().for_each(|s| self.reset_layout(s));
    }

    /// The user's screens deleted too.
    pub fn reset_all(&mut self) {
        let own: Vec<Screen> = self.screens.iter().filter(|e| !e.is_built_in()).map(|e| e.screen).collect();
        own.into_iter().for_each(|s| self.delete_screen(s));
        self.reset_screens();
        self.screen = Screen::Flight;
    }
}

impl crate::dock::Kept {
    /// What a copy of a panel keeps, for another copy.
    pub(crate) fn copy_panel(&mut self, p: Panel, from: &str, to: &str) {
        if p == Panel::Quick {
            let q = self.quick(from).clone();
            self.quicks.insert(to.into(), q);
        }
        crate::settings::copy_panel(from, to);
    }

    /// A new copy, with the settings `from` has.
    pub(crate) fn another(&mut self, panel: Panel, from: &str) -> crate::dock::Pane {
        let copy = tiling::new_copy();
        self.copy_panel(panel, from, &copy);
        crate::dock::Pane { panel, copy }
    }

    /// These were closed: what their copies kept goes with them.
    pub(crate) fn forget(&mut self, gone: &[egui_tiles::Tile<crate::dock::Pane>]) {
        for t in gone {
            if let egui_tiles::Tile::Pane(p) = t
                && !p.copy.is_empty()
            {
                self.forget_panel(&p.copy);
            }
        }
    }

    fn forget_panel(&mut self, copy: &str) {
        self.quicks.remove(copy);
        crate::settings::forget_panel(copy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_are_added_moved_and_reset() {
        let mut d = Dock::new(None);
        d.toggle(Panel::Quick);
        let copy = d.add_screen(Start::CopyOf(Screen::Flight));
        assert!(d.screen == copy && d.kind() == Screen::Flight && !d.is_open(Panel::Quick) && d.is_open(Panel::Hud));
        assert_eq!((d.label(copy), d.screens[1].screen), ("FLIGHT 2", copy));
        let empty = d.add_screen(Start::Empty);
        assert!(!d.is_open(Panel::Map));
        d.move_screen(empty, Screen::Flight, false);
        assert_eq!(d.screens[0].screen, empty);
        d.delete_screen(empty);
        assert_eq!(d.screen, Screen::Flight);
        d.hide(Screen::Flight, true);
        assert_eq!(d.screen, copy);
        d.reset_screens();
        assert!(!d.screens[0].hidden && d.screens.last().unwrap().screen == copy);
        d.reset_all();
        assert!(d.screens.len() == Screen::ALL.len() && d.is_open(Panel::Quick));
    }

    #[test]
    fn a_saved_list_gets_the_new_screens() {
        let e = serde_json::json!({"screen": "Mission", "label": "PLAN IT", "icon": "★"});
        let gone = serde_json::json!({"screen": "Holodeck", "label": "X", "icon": "★"});
        let list = read(vec![gone, e]);
        assert_eq!(list.iter().map(|e| e.screen).collect::<Vec<_>>(), Screen::ALL);
        assert_eq!(list[1].label, "PLAN IT");
    }
}
