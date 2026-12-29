//! Which crate may depend on which (RFC #323): dependencies point down only, and a crate that
//! only calculates never needs the UI. Crates with UI code are in crates/ui/, tools for developing MCS,
//! which nothing shipped may use, in crates/dev/, the rest in crates/.
//! A new dependency between our crates is a decision: it goes in `ALLOWED` and in the table in
//! docs/architecture.md, instead of slipping in.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

mod common;
use common::{dependencies, workspace};

/// Each library crate and tool, with all it depends on of our crates and of `UI`. Not in it: the app
/// (`mcs`), which may use everything, and `mcs-web-std`, which any crate may use.
const ALLOWED: &[(&str, &[&str])] = &[
    ("mcs-convert", &["mcs-dataflash", "mcs-mission", "mcs-vehicle"]),
    ("mcs-dataflash", &["mcs-mission"]),
    ("mcs-dronecan", &["mcs-firmware", "mcs-net", "mcs-vehicle"]),
    ("mcs-firmware", &["mcs-net"]),
    ("mcs-flash", &["mcs-firmware"]),
    ("mcs-geo", &[]),
    (
        "mcs-hud",
        &[
            "egui",
            "mcs-pages",
            "mcs-platform",
            "mcs-setup",
            "mcs-ui",
            "mcs-util",
            "mcs-vehicle",
            "mcs-video-ui",
        ],
    ),
    ("mcs-joystick", &[]),
    ("mcs-logic", &["mcs-vehicle"]),
    ("mcs-map", &["mcs-geo", "mcs-net", "mcs-util"]),
    ("mcs-mcp", &["mcs-mission", "mcs-planner", "mcs-util"]),
    ("mcs-mission", &["mcs-geo", "mcs-util"]),
    ("mcs-net", &[]),
    (
        "mcs-pages",
        &[
            "egui",
            "mcs-geo",
            "mcs-net",
            "mcs-param-docs",
            "mcs-platform",
            "mcs-ui",
            "mcs-util",
            "mcs-vehicle",
        ],
    ),
    ("mcs-param-docs", &["mcs-net", "mcs-util", "mcs-vehicle"]),
    ("mcs-planner", &["mcs-geo", "mcs-map", "mcs-mission", "mcs-platform", "mcs-util"]),
    ("mcs-platform", &["mcs-util"]),
    ("mcs-plugin", &["mcs-util"]),
    ("mcs-relay", &["mcs-util", "mcs-vehicle"]),
    (
        "mcs-render",
        &["egui", "egui-wgpu", "mcs-geo", "mcs-map", "mcs-net", "mcs-platform", "mcs-ui", "mcs-vehicle"],
    ),
    (
        "mcs-review",
        &[
            "egui",
            "mcs-dataflash",
            "mcs-mission",
            "mcs-pages",
            "mcs-param-docs",
            "mcs-platform",
            "mcs-setup",
            "mcs-ui",
            "mcs-ulog",
            "mcs-util",
            "mcs-vehicle",
        ],
    ),
    ("mcs-rtk", &["mcs-geo", "mcs-net"]),
    ("mcs-serve", &[]),
    (
        "mcs-services",
        &[
            "egui",
            "egui_extras",
            "mcs-geo",
            "mcs-joystick",
            "mcs-logic",
            "mcs-map",
            "mcs-mcp",
            "mcs-mission",
            "mcs-pages",
            "mcs-planner",
            "mcs-platform",
            "mcs-plugin",
            "mcs-relay",
            "mcs-rtk",
            "mcs-sitl",
            "mcs-ui",
            "mcs-util",
            "mcs-vehicle",
        ],
    ),
    (
        "mcs-setup",
        &[
            "egui",
            "egui_extras",
            "mcs-dronecan",
            "mcs-firmware",
            "mcs-net",
            "mcs-pages",
            "mcs-platform",
            "mcs-ui",
            "mcs-util",
            "mcs-vehicle",
        ],
    ),
    ("mcs-size", &[]),
    ("mcs-sitl", &["mcs-net", "mcs-util", "mcs-vehicle"]),
    ("mcs-ui", &["egui", "mcs-geo", "mcs-platform", "mcs-vehicle"]),
    ("mcs-ulog", &["mcs-dataflash"]),
    ("mcs-util", &[]),
    ("mcs-vehicle", &["mcs-dataflash", "mcs-geo", "mcs-mission", "mcs-ulog", "mcs-util"]),
    ("mcs-video", &["mcs-net"]),
    ("mcs-video-ui", &["egui", "egui-wgpu", "mcs-net", "mcs-platform", "mcs-ui", "mcs-video"]),
    ("mcs-web-std", &[]),
];

/// The window and the graphics card. A crate that depends on one of these is a UI crate: it goes in crates/ui/.
const UI: &[&str] = &["eframe", "egui", "egui-wgpu", "egui-winit", "egui_extras", "egui_tiles", "wgpu", "winit"];

/// Pairs that never depend on each other, not even through a third crate.
const APART: &[(&str, &str)] = &[("mcs-vehicle", "mcs-map")];

fn ours(dep: &str) -> bool {
    dep == "mcs" || UI.contains(&dep) || (dep.starts_with("mcs-") && dep != "mcs-web-std")
}

/// Each crate in `dir`, with what it depends on of ours and of `UI`. None where there is no such folder.
fn crates_in(dir: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut all = BTreeMap::new();
    for e in fs::read_dir(workspace().join(dir)).into_iter().flatten().flatten() {
        let Ok(toml) = fs::read_to_string(e.path().join("Cargo.toml")) else {
            continue;
        };
        let deps = dependencies(&toml).into_iter().filter(|d| ours(d)).collect();
        all.insert(e.file_name().to_string_lossy().into_owned(), deps);
    }
    all
}

fn crates() -> BTreeMap<String, BTreeSet<String>> {
    let mut all = crates_in("crates");
    all.extend(crates_in("crates/ui"));
    all.extend(crates_in("crates/dev"));
    all
}

/// All that `from` depends on, through other crates too.
fn reach<'a>(all: &'a BTreeMap<String, BTreeSet<String>>, from: &'a str) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut next = vec![from];
    while let Some(c) = next.pop() {
        for d in all.get(c).into_iter().flatten() {
            if seen.insert(d.as_str()) {
                next.push(d);
            }
        }
    }
    seen
}

#[test]
fn crates_depend_only_on_what_is_listed() {
    let found = crates();
    let listed: BTreeMap<String, BTreeSet<String>> = ALLOWED
        .iter()
        .map(|(c, deps)| (c.to_string(), deps.iter().map(|d| d.to_string()).collect()))
        .collect();
    let mut wrong = Vec::new();
    for (name, deps) in &found {
        let Some(allowed) = listed.get(name) else {
            wrong.push(format!("{name}: a new crate, not in ALLOWED"));
            continue;
        };
        wrong.extend(deps.difference(allowed).map(|d| format!("{name}: depends on {d}, which isn't allowed")));
        wrong.extend(
            allowed
                .difference(deps)
                .map(|d| format!("{name}: no longer depends on {d}: take it out of ALLOWED")),
        );
    }
    wrong.extend(
        listed
            .keys()
            .filter(|c| !found.contains_key(*c))
            .map(|c| format!("{c}: in ALLOWED, but there is no such crate")),
    );
    assert!(wrong.is_empty(), "crate dependencies (docs/architecture.md):\n{}", wrong.join("\n"));
}

#[test]
fn ui_crates_are_in_their_folder() {
    let is_ui = |deps: &BTreeSet<String>| deps.iter().any(|d| UI.contains(&d.as_str()));
    let mut wrong = Vec::new();
    for (name, deps) in crates_in("crates") {
        if is_ui(&deps) {
            wrong.push(format!("{name} has UI code: it goes in crates/ui/"));
        }
    }
    for (name, deps) in crates_in("crates/ui") {
        if !is_ui(&deps) {
            wrong.push(format!("{name} has no UI code: it goes in crates/"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn nothing_shipped_uses_a_dev_crate() {
    let dev = crates_in("crates/dev");
    let mut shipped = crates_in("crates");
    shipped.extend(crates_in("crates/ui"));
    let app = fs::read_to_string(workspace().join("Cargo.toml")).unwrap();
    shipped.insert("mcs".into(), dependencies(&app).into_iter().collect());
    for (name, deps) in shipped {
        let wrong: Vec<_> = deps.iter().filter(|d| dev.contains_key(*d)).collect();
        assert!(wrong.is_empty(), "{name} depends on {wrong:?}, only for developing MCS (crates/dev/)");
    }
}

#[test]
fn some_crates_stay_apart() {
    let all = crates();
    for (a, b) in APART {
        assert!(all.contains_key(*a) && all.contains_key(*b), "{a} and {b} exist");
        assert!(!reach(&all, a).contains(b), "{a} depends on {b}, perhaps through another crate");
        assert!(!reach(&all, b).contains(a), "{b} depends on {a}, perhaps through another crate");
    }
}
