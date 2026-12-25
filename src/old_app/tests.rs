//! `fixture/`: the storage of a WebView2 page at Tauri's address, filled with made-up settings
//! over three runs: two tables (Snappy) and a log.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::*;
use crate::dock::Screen;
use crate::tiling;

const FILES: [(&str, &[u8]); 3] = [
    ("000005.ldb", include_bytes!("fixture/table-1.bin")),
    ("000008.ldb", include_bytes!("fixture/table-2.bin")),
    ("000009.log", include_bytes!("fixture/log.bin")),
];

/// The earlier app's folder with these files in it; removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &[u8])]) -> Self {
        // Several tests make one of the same name at the same time.
        static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mcs-old-app-{name}-{}-{n}", std::process::id()));
        let to = dir.join("EBWebView/Default/Local Storage/leveldb");
        std::fs::create_dir_all(&to).unwrap();
        for (name, data) in files {
            std::fs::write(to.join(name), data).unwrap();
        }
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn old() -> Settings {
    read(&Folder::new("whole", &FILES).0).unwrap()
}

/// As on a first start.
fn here(dock: &Dock) -> Here {
    let mut here = Here::now(dock, None);
    here.values.retain(|k, _| k == SCREENS);
    here
}

#[test]
fn the_newest_of_each_from_tables_and_log() {
    let s = old();
    assert_eq!(
        (&s["round"], &s["quick.columns"], &s["motion.smoothing"]),
        (&json!(3), &json!(4), &json!(false))
    );
    assert!(!s.contains_key("gone"), "deleted in the second run");
    assert_eq!(s["theme.current.v1"]["name"], "Grün 日本", "UTF-16");
    assert_eq!(s["big"].as_str().unwrap().len(), 90_000, "unpacked");
    assert_eq!(s[RTK]["ntrip"]["caster"]["username"], "me");
}

#[test]
fn none_is_no_error_and_damage_never_a_panic() {
    assert!(read(Path::new("no such folder")).unwrap().is_empty());
    for (i, (name, data)) in FILES.iter().enumerate() {
        for step in 0..60 {
            let at = data.len() * step / 60;
            let mut bent = data.to_vec();
            bent[at] ^= 0x55;
            for (k, broken) in [&bent[..], &data[..at]].into_iter().enumerate() {
                let mut files = FILES;
                files[i] = (name, broken);
                let got = read(&Folder::new(&format!("bent-{i}-{step}-{k}"), &files).0).unwrap();
                // What is there is right, if perhaps older.
                assert!(got.get("quick.columns").is_none_or(|v| [json!(3), json!(4)].contains(v)));
            }
        }
    }
}

#[test]
fn settings_and_layouts_come_over() {
    let mut dock = Dock::new(None);
    let made = plan(&old(), &here(&dock), true).unwrap();
    assert_eq!(made.warnings, ["DATA screen: 1 panel not in this version (\"plugin\") is left out of it."]);
    let has = |k: &str| made.writes.get(k).cloned().flatten();
    assert_eq!(has("units.v2"), Some(json!({ "speed": "kts", "alt": "ft" })));
    assert_eq!(has("confirm.styles.v1").unwrap()["arm"]["mode"], "hold");
    assert_eq!(has("omniMap.follow@omniMap~m1"), Some(json!(false)));
    assert!(has("relay.config.v1").is_some());
    for not in ["round", "big", RTK, "quick.columns@quick~closed", "layout.plan.v5"] {
        assert!(has(not).is_none(), "{not}");
    }

    let docks = made.writes.into_iter().filter(|w| profile::is_docks(&w.0)).collect();
    profile::here::write(&docks, &mut dock);
    let names: Vec<(&str, bool)> = dock.screens.iter().map(|e| (e.label.as_str(), e.hidden)).collect();
    let as_was = [
        ("FLIGHT", false),
        ("TUNE", false),
        ("MISSION", false),
        ("SIMULATE", true),
        ("LOGS", false),
        ("VEHICLE", false),
        ("SETTINGS", false),
    ];
    assert_eq!(names, as_was);
    let on = |s: Screen| tiling::panes(&dock.trees[&s]).iter().map(|p| p.1.panel.title()).collect::<Vec<_>>();
    let mut flight = on(Screen::Flight);
    flight.sort_unstable();
    assert_eq!(flight, ["Flight Map", "HUD", "Messages", "Quick"]);
    assert!(
        tiling::titles(&dock.trees[&Screen::Flight]).values().any(|t| t == "Flight Map"),
        "not \"Flight Map 2\""
    );
    assert_eq!(on(dock.screens[1].screen).len(), 2);
    assert!(!dock.trees.contains_key(&Screen::Mission), "an older version's layout: the new default");
    assert_eq!((dock.kept.link.tcp, dock.kept.link.host.as_str()), (15001, "127.0.0.1"));
}

#[test]
fn what_is_set_here_stays() {
    let dock = Dock::new(None);
    let mut here = here(&dock);
    here.values.insert("units.v2".into(), json!({ "speed": "m/s" }));
    here.values.insert("relay.config.v1".into(), json!({}));
    let made = plan(&old(), &here, false).unwrap();
    assert!(!made.writes.contains_key("units.v2") && !made.writes.contains_key("relay.config.v1"));
    assert!(made.writes.contains_key("theme.current.v1"));
    assert!(!made.writes.keys().any(|k| profile::is_docks(k)), "nor over layouts kept here");
}
