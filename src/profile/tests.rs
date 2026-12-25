use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::*;
use crate::dock::Dock;

fn all(p: &Profile) -> BTreeSet<String> {
    p.parts.iter().map(|x| x.id.clone()).collect()
}

/// This PC, with these settings and the screens as they come.
fn pc(values: Value) -> Here {
    let mut here = Here::now(&Dock::new(None), None);
    here.values.retain(|k, _| k == SCREENS);
    here.values.extend(values.as_object().unwrap().clone());
    here
}

/// The settings after a plan.
fn after(here: &Here, plan: &Plan) -> Settings {
    let mut v = here.values.clone();
    for (k, x) in &plan.writes {
        match x {
            Some(x) => v.insert(k.clone(), x.clone()),
            None => v.remove(k),
        };
    }
    v
}

fn read(parts: Value) -> Profile {
    let v = json!({ "format": FORMAT, "version": 3, "name": "made up", "app": { "version": "9.0.0" }, "parts": parts });
    Profile::parse(&v.to_string()).unwrap()
}

/// A layout as dockview saves it: one group of tabs for each list, side by side.
fn app_layout_of(groups: &[&[&str]]) -> Value {
    let leaf =
        |(i, views): (usize, &&[&str])| json!({ "type": "leaf", "size": 100, "data": { "id": i.to_string(), "views": views, "activeView": views.first() } });
    let leaves: Vec<Value> = groups.iter().enumerate().map(leaf).collect();
    json!({ "grid": { "root": { "type": "branch", "data": leaves, "size": 500 }, "orientation": "HORIZONTAL" }, "panels": {} })
}

fn flight(settings: Value) -> Value {
    json!({ "id": "screen:data", "label": "DATA screen", "settings": settings,
        "screen": { "id": "data", "label": "DATA", "icon": "✈", "kind": "workspace", "builtIn": true } })
}

fn titles(layout: &Value) -> Vec<&'static str> {
    let mut t: Vec<&str> = panes(Some(layout)).iter().map(|p| p.panel.title()).collect();
    t.sort_unstable();
    t
}

#[test]
fn each_setting_has_a_place() {
    fn scan(dir: &std::path::Path, keys: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                scan(&path, keys);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let code = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
                for after in code.split(concat!("Key::", "new(")).skip(1) {
                    let name = after.trim_start().strip_prefix('"').and_then(|s| s.split('"').next());
                    keys.extend(name.map(String::from));
                }
            }
        }
    }
    let mut keys = BTreeSet::new();
    // The crates too: a setting that moves into one is still checked.
    for dir in ["src", "crates"] {
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir), &mut keys);
    }
    assert!(keys.len() > 60, "the scan works");
    let placed: BTreeSet<&str> = CATEGORIES
        .iter()
        .flat_map(|c| c.keys)
        .copied()
        .chain(parts::all_panel_keys())
        .chain(parts::NOT_IN_PROFILES)
        .collect();
    // A new setting: into a category or a panel's settings in parts.rs, or NOT_IN_PROFILES.
    let lost: Vec<&String> = keys.iter().filter(|k| !placed.contains(k.as_str()) && !k.starts_with("test.")).collect();
    assert_eq!(lost, Vec::<&String>::new());
    // Logins and passwords stay here.
    for secret in ["video.streams.v1", "rtk.settings.v1", "relay.config.v1", "map.commercialTiles"] {
        assert!(CATEGORIES.iter().all(|c| !c.keys.contains(&secret)) && !parts::is_panel_key(secret));
    }
}

#[test]
fn every_panel_has_its_module() {
    for p in crate::registry::Group::columns().into_iter().flatten().flat_map(crate::registry::Group::panels) {
        assert!(parts::is_module(p), "{} has no line in parts.rs", p.title());
    }
}

#[test]
fn a_setup_goes_to_another_pc_whole() {
    let mut dock = Dock::new(None);
    dock.locked = true;
    dock.kept.link.tcp = 5999;
    let mut here = Here::now(&dock, None);
    // Not what other tests set meanwhile.
    here.values.retain(|k, _| [SCREENS, "ui.locked", "conn.tcpPort"].contains(&k.as_str()));
    let settings = json!({ "quick.columns": 4, "map.trackLength": 500, "units.v2": { "speed": "mph" },
        "theme.presets.v1": [{ "name": "Mine" }], "video.streams.v1": [{ "url": "rtsp://user:secret@127.0.0.1" }] });
    here.values.extend(settings.as_object().unwrap().clone());
    let chosen = choices(&here, true).into_iter().map(|c| c.id).collect();
    let made = build(&here, "Mine", &chosen, iso(0), this_app());
    assert!(!made.text().contains("secret"));
    let read = Profile::parse(&made.text()).unwrap();
    assert_eq!((read.name.as_str(), read.created_at.as_str()), ("Mine", "1970-01-01T00:00:00Z"));

    let there = pc(json!({ "motion.smoothing": true, "quick.rows": 9, "omniMap.orbit": 1 }));
    let plan = plan(&read, &all(&read), &there);
    assert_eq!(plan.warnings, Vec::<String>::new());
    here.values.remove("video.streams.v1");
    assert_eq!(after(&there, &plan), here.values, "and what it had set goes back to the default");
}

#[test]
fn only_the_chosen_parts() {
    let here = pc(json!({ "map.type": "a", "units.v2": { "speed": "kt" } }));
    let p = read(json!([
        { "id": "maps", "label": "Map settings", "settings": {}, "knows": ["map.type"] },
        { "id": "units", "label": "Units", "settings": { "units.v2": { "speed": "mph" } } },
    ]));
    let plan = plan(&p, &["maps".to_string()].into(), &here);
    assert_eq!(plan.writes, [("map.type".to_string(), None)].into(), "at its default there: so here");
    assert_eq!(plan.applied, ["Map settings"]);
}

#[test]
fn an_older_ones_items_merge() {
    let here = pc(json!({ "confirm.styles.v1": { "arm": 1, "rtl": 2, "disarm": 3 } }));
    let p = read(
        json!([{ "id": "confirm", "label": "Confirmations", "settings": { "confirm.styles.v1": { "arm": 9 } },
        "knows": ["confirm.styles.v1"], "knowsItems": { "confirm.styles.v1": ["arm", "rtl"] } }]),
    );
    let made = plan(&p, &all(&p), &here).writes["confirm.styles.v1"].clone();
    assert_eq!(made, Some(json!({ "arm": 9, "disarm": 3 })), "rtl was at its default there, disarm unknown");
    let p = read(json!([{ "id": "hud", "label": "HUD", "settings": { "hud.userItems.v1": [{ "id": "a", "n": 2 }] } }]));
    let here = pc(json!({ "hud.userItems.v1": [{ "id": "a", "n": 1 }, { "id": "b" }] }));
    let made = plan(&p, &all(&p), &here).writes["hud.userItems.v1"].clone();
    assert_eq!(made, Some(json!([{ "id": "a", "n": 2 }, { "id": "b" }])));
}

#[test]
fn a_newer_ones_unknown_things_are_named_and_the_rest_comes_in() {
    let p = read(json!([
        { "id": "radar", "label": "Weather radar", "settings": { "radar.colors": [1] } },
        { "id": "hud", "label": "HUD layout", "settings": { "hud.layout.v1": { "roll": {}, "warpGauge": {} }, "hud.sparkles": true } },
        { "id": "actions", "label": "Actions tab", "settings": { "actions.grid.v2": { "tiles": [{ "type": "arm" }, { "type": "teleport" }] } } },
        { "id": "confirm", "label": "Confirmations", "settings": { "confirm.styles.v1": { "arm": {}, "launchMissiles": {} } } },
        { "id": "units", "label": "Units", "settings": { "units.v2": { "speed": "machs", "alt": "ft" } } },
        flight(json!({ "layout.flightData.v3": app_layout_of(&[&["hud", "radarPanel"]]), "radar.zoom@radarPanel~1": 3 })),
        { "id": "screen:cockpit", "label": "COCKPIT screen", "settings": {},
          "screen": { "id": "cockpit", "label": "COCKPIT", "kind": "workspace", "builtIn": true } },
    ]));
    let here = pc(json!({ "units.v2": { "speed": "kt" } }));
    let plan = plan(&p, &all(&p), &here);
    assert_eq!(
        plan.warnings,
        [
            "\"Weather radar\" isn't in this version of MCS (it was made by MCS 9.0.0), so it was left out.",
            "HUD layout: 1 HUD element not in this version (\"warpGauge\") left out.",
            "HUD layout: setting \"hud.sparkles\" isn't in this version; left out.",
            "Actions tab: 1 Actions tile not in this version (\"teleport\") left out.",
            "Confirmations: 1 button not in this version (\"launchMissiles\") left out.",
            "Units: unit speed in \"machs\" isn't in this version; yours stay.",
            "DATA screen: 1 panel not in this version (\"radarPanel\") is left out of it.",
            "DATA screen: 1 setting this version doesn't have (\"radar.zoom@radarPanel~1\") left out.",
            "\"COCKPIT screen\" isn't in this version of MCS (it was made by MCS 9.0.0), so it was left out.",
        ]
    );
    let now = after(&here, &plan);
    assert_eq!(now["units.v2"], json!({ "speed": "kt", "alt": "ft" }));
    assert_eq!(titles(&now["layout.flightData.native.v1"]), ["HUD"]);
    assert_eq!(now[SCREENS].as_array().unwrap().len(), here.screens().len());
    assert!(!now.contains_key("radar.colors"));
}

#[test]
fn a_layout_in_another_format_keeps_the_one_here() {
    let ours = serde_json::to_value(Dock::new(None).tree_of(Screen::Flight)).unwrap();
    let here = pc(json!({ "layout.flightData.native.v1": ours, "actions.grid.v2": { "cols": 3 } }));
    let p = read(json!([
        { "id": "actions", "label": "Actions tab", "settings": { "actions.grid.v1": {} }, "knows": ["actions.grid.v2"] },
        flight(json!({ "layout.flightData.v2": app_layout_of(&[&["quick"]]) })),
    ]));
    let made = plan(&p, &all(&p), &here);
    assert_eq!(
        made.warnings,
        [
            "Actions tab: \"actions.grid.v1\" was saved in an older format this version can't read; yours is kept.",
            "DATA screen: its layout was saved in an older format this version can't read; the screen keeps its current layout.",
        ]
    );
    let now = after(&here, &made);
    assert_eq!((&now["layout.flightData.native.v1"], &now["actions.grid.v2"]), (&ours, &json!({ "cols": 3 })));
    let p = read(json!([flight(json!({ "layout.flightData.v3": "damaged" }))]));
    let made = plan(&p, &all(&p), &here);
    assert!(made.warnings[0].contains("a way this version can't read"), "{:?}", made.warnings);
}

#[test]
fn a_layout_of_the_app_with_a_window_and_copies() {
    let mut layout = app_layout_of(&[&["quick", "status"], &[], &["omniMap", "omniMap~b2"]]);
    layout["popoutGroups"] = json!([{ "gridReferenceGroup": "1", "data": { "id": "9", "views": ["hud"], "activeView": "hud" } }]);
    let p = read(json!([flight(json!({
        "layout.flightData.v3": layout, "omniMap.mode@omniMap~b2": "plan", "omniMap.view@omniMap~b2": [1, 2, 3], "quick.columns": 5,
    }))]));
    let here = pc(json!({ "quick.rows@quick~old": 1 }));
    let plan = plan(&p, &all(&p), &here);
    assert_eq!(plan.warnings, Vec::<String>::new());
    let now = after(&here, &plan);
    let made = &now["layout.flightData.native.v1"];
    assert_eq!(titles(made), ["Flight Map", "HUD", "Mission Map", "Quick", "Status"]);
    assert_eq!((&now["quick.columns"], &now["omniMap.planView@omniMap~b2"]), (&json!(5), &json!([1, 2, 3])));
    let tree = crate::dock::read_tree(Screen::Flight.tree_id(), made.clone(), false).expect("the dock reads it");
    assert_eq!(tree.tiles.iter().filter(|t| matches!(t.1, egui_tiles::Tile::Pane(_))).count(), 5);
}

#[test]
fn a_users_screen_comes_with_its_name_and_place() {
    let screen = json!({ "id": "slq3x8a", "label": "TUNE", "icon": "◆", "kind": "workspace", "template": "data" });
    let mut list = pc(json!({})).screens();
    list.insert(0, screen.clone());
    let p = read(json!([
        { "id": "screen:slq3x8a", "label": "TUNE screen", "screen": screen, "settings": { "layout.slq3x8a.v2": app_layout_of(&[&["pidTuning"]]) } },
        { "id": "screenList", "label": "Screen list", "settings": { "screens.v1": list } },
    ]));
    let here = pc(json!({}));
    let plan = plan(&p, &all(&p), &here);
    assert_eq!(plan.warnings, Vec::<String>::new());
    let mut dock = Dock::new(None);
    let writes = plan.writes.into_iter().filter(|w| w.0 == SCREENS || w.0.starts_with("layout.")).collect();
    here::write(&writes, &mut dock);
    let first = &dock.screens[0];
    assert_eq!(
        (first.label.as_str(), first.icon.as_str(), screen_id(first.screen).as_str()),
        ("TUNE", "◆", "slq3x8a")
    );
    assert!(dock.trees.contains_key(&first.screen));
}

#[test]
fn defaults_leave_what_the_user_made() {
    let own = json!({ "id": "sabc", "label": "MINE", "icon": "◫", "kind": "workspace", "template": "empty" });
    let mut here = pc(json!({ "theme.presets.v1": [1], "theme.current.v1": 2, "quick.columns": 7, "data.dir": "x", "layout.sabc.native.v1": 1 }));
    here.values.get_mut(SCREENS).unwrap().as_array_mut().unwrap().push(own);
    let p = defaults();
    let plan = plan(&p, &all(&p), &here);
    assert_eq!(plan.warnings, Vec::<String>::new());
    let now = after(&here, &plan);
    for stays in ["theme.presets.v1", "data.dir", "layout.sabc.native.v1"] {
        assert!(now.contains_key(stays), "{stays}");
    }
    assert!(!now.contains_key("theme.current.v1") && !now.contains_key("quick.columns"));
    assert_eq!(now[SCREENS].as_array().unwrap().last().unwrap()["label"], "MINE");
    assert!(plan.logic.is_none());
}

#[test]
fn logic_keeps_its_ids_and_the_actions_tab_misses_none() {
    let logic = json!({ "rules": [], "controls": [{ "id": "c1", "name": "Camera", "type": "button", "actions": [] }] });
    let grid = json!({ "actions.grid.v2": { "tiles": [{ "type": "control", "control": "c1" }] } });
    let p = read(json!([{ "id": "actions", "label": "Actions tab", "settings": grid }, { "id": "logic", "label": "Logic functions", "logic": logic }]));
    let both = plan(&p, &all(&p), &pc(json!({})));
    assert_eq!(both.warnings, Vec::<String>::new());
    assert_eq!(both.logic.unwrap().controls[0].id, "c1");
    let one = plan(&p, &["actions".to_string()].into(), &pc(json!({})));
    assert!(
        one.warnings[0].contains("(\"Camera\") comes with \"Logic functions\": tick it too"),
        "{:?}",
        one.warnings
    );
}

#[test]
fn what_isnt_a_profile_is_refused_and_what_is_damaged_left_out() {
    for bad in ["", "[]", "{}", "{\"format\":\"mcs-logic\",\"parts\":[]}", "{\"format\":\"mcs-ui-profile\"}"] {
        assert!(Profile::parse(bad).is_err(), "{bad}");
    }
    let p = read(json!([1, { "label": "no id" }, { "id": "units", "settings": 5, "knows": 3 }]));
    assert_eq!((p.parts.len(), p.parts[0].settings.clone()), (1, None));
}

#[test]
fn ten_presets() {
    let p = || read(json!([]));
    for n in 0..MAX_PRESETS {
        save_preset(&format!("  {n} "), p(), n as u64, None).unwrap();
    }
    assert!(save_preset("one more", p(), 99, None).is_err());
    save_preset("over", p(), 100, Some("p3")).unwrap();
    let now = presets();
    assert_eq!((now.len(), now[3].name.as_str(), now[3].saved_at), (MAX_PRESETS, "over", 100));
    assert_eq!(now[0].profile.name, "0");
    PRESETS.reset();
}

#[test]
fn profiles_know_every_hud_element() {
    use crate::hud::{items, layout};
    let mut ids = layout::element_ids();
    let mut known = parts::HUD_ELEMENTS.to_vec();
    ids.sort_unstable();
    known.sort_unstable();
    assert_eq!(ids, known);
    assert_eq!((layout::LAYOUT.name.as_ref(), parts::HUD_OWN), (parts::HUD_LAYOUT, items::PREFIX));
}
