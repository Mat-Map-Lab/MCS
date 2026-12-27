//! What the user keeps about parameters: favorites, and groups of their own
//! (src/vehicle/paramGroups.ts). By name only, so they work for any vehicle.

use mcs_ui::tr;
use serde::{Deserialize, Serialize};

use mcs_platform::settings::Key;

pub const MOST_GROUPS: usize = 20;
/// Groups a new user starts with.
const STARTERS: usize = 3;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    /// In the order they were added.
    pub params: Vec<String>,
}

/// As the app keeps them.
pub const FAVORITES: Key<Vec<String>> = Key::new("params.favourites", Vec::new);
pub const GROUPS: Key<Vec<Group>> = Key::new("params.groups", starters);

fn named(n: usize) -> Group {
    Group {
        name: tr!("Group {n}", n),
        params: Vec::new(),
    }
}

fn starters() -> Vec<Group> {
    (1..=STARTERS).map(named).collect()
}

pub fn toggle_favorite(name: &str) {
    let mut f = FAVORITES.get();
    toggle(&mut f, name);
    FAVORITES.set(&f);
}

/// Put it in the group, or take it out.
pub fn toggle_in(i: usize, name: &str) {
    change(i, |g| toggle(&mut g.params, name));
}

pub fn rename(i: usize, name: &str) {
    let name: String = name.trim().chars().take(40).collect();
    if !name.is_empty() {
        change(i, |g| g.name = name);
    }
}

fn change(i: usize, f: impl FnOnce(&mut Group)) {
    let mut all = GROUPS.get();
    if let Some(g) = all.get_mut(i) {
        f(g);
        GROUPS.set(&all);
    }
}

/// Add an empty group; its place, unless there are too many.
pub fn add() -> Option<usize> {
    let mut all = GROUPS.get();
    let new = next(&all)?;
    all.push(new);
    GROUPS.set(&all);
    Some(all.len() - 1)
}

/// Its parameters are untouched; only the list goes.
pub fn delete(i: usize) {
    let mut all = GROUPS.get();
    if i < all.len() {
        all.remove(i);
        GROUPS.set(&all);
    }
}

fn next(all: &[Group]) -> Option<Group> {
    let free = |g: &Group| !all.iter().any(|x| x.name == g.name);
    (all.len() < MOST_GROUPS).then(|| (all.len() + 1..).map(named).find(free)).flatten()
}

fn toggle(list: &mut Vec<String>, name: &str) {
    match list.iter().position(|n| n == name) {
        Some(i) => drop(list.remove(i)),
        None => list.push(name.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_group_never_takes_a_name_in_use() {
        let mut all = starters();
        all.remove(0);
        assert_eq!(next(&all).map(|g| g.name).as_deref(), Some("Group 4"));
        all.resize(MOST_GROUPS, Group::default());
        assert_eq!(next(&all), None);
    }
}
