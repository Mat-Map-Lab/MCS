//! This PC's setup as a profile sees it, all by the app's keys, and a profile's changes put in
//! force. Most settings are kept by those keys already; the screens, their layouts and the
//! link are kept with the layouts (dock.rs) and translated here.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::parts::SCREENS;
use super::{Here, layout_key, screen_id, screen_of, set};
use crate::connection::{Chosen, Kind};
use crate::dock::{Arranged, Dock, Screen, read_tree};
use crate::screens::{self, Entry};
use crate::services::logic::Link;
use crate::settings;

const LOCKED: &str = "ui.locked";
const LINK: [&str; 5] = ["conn.port", "conn.baud", "conn.host", "conn.udpPort", "conn.tcpPort"];
/// The starting layouts, by the app's names.
const TEMPLATES: [(Screen, &str); 4] = [
    (Screen::Flight, "data"),
    (Screen::Mission, "plan"),
    (Screen::Simulate, "sim"),
    (Screen::Review, "review"),
];

fn template(s: Option<Screen>) -> &'static str {
    TEMPLATES.iter().find(|t| Some(t.0) == s).map_or("empty", |t| t.1)
}

fn entry(e: &Entry) -> Value {
    let kind = if e.screen.is_tiled() { "workspace" } else { "page" };
    let mut v = json!({ "id": screen_id(e.screen), "label": e.label, "icon": e.icon, "kind": kind });
    if e.is_built_in() {
        set(&mut v, "builtIn", true);
        set(&mut v, "hidden", e.hidden);
    }
    if e.screen.is_tiled() {
        set(&mut v, "template", template(if e.is_built_in() { Some(e.screen) } else { e.template }));
    }
    v
}

/// A built-in screen's entry, as it comes.
pub fn built_in(s: Screen) -> Value {
    entry(&screens::built_in(s))
}

fn read_entry(v: &Value) -> Option<Entry> {
    let text = |k: &str| super::text(v, k);
    let screen = screen_of(&text("id")?)?;
    let is = screens::built_in(screen);
    let kind = text("template");
    // Their names in earlier versions, which nobody chose.
    let former = match screen {
        Screen::Flight => "DATA",
        Screen::Mission => "PLAN",
        Screen::Simulate => "SIMULATION",
        _ => "",
    };
    Some(Entry {
        label: text("label")
            .filter(|l| l != former)
            .map_or(is.label, |l| l.chars().take(screens::NAME).collect()),
        icon: text("icon").unwrap_or(is.icon),
        hidden: v.get("hidden") == Some(&true.into()),
        template: TEMPLATES
            .iter()
            .find(|t| matches!(screen, Screen::User(_)) && Some(t.1) == kind.as_deref())
            .map(|t| t.0),
        screen,
    })
}

// -------------------------------------------------------------------------------------- connection

fn link(c: &Chosen) -> [Value; 5] {
    [json!(c.name()), json!(c.baud), json!(c.host), json!(c.port), json!(c.tcp)]
}

fn set_link(c: &mut Chosen, key: &str, v: Option<&Value>) {
    let usual = Chosen::default();
    let port = |usual: u16| {
        v.and_then(Value::as_u64)
            .and_then(|n| u16::try_from(n).ok())
            .filter(|n| *n > 0)
            .unwrap_or(usual)
    };
    match key {
        "conn.port" => {
            c.kind = match v.and_then(Value::as_str) {
                None | Some("UDP" | "") => Kind::Udp,
                Some("UDPCl") => Kind::UdpClient,
                Some("TCP") => Kind::Tcp,
                Some(name) => Kind::Serial(name.into()),
            }
        }
        "conn.baud" => {
            c.baud = v
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
                .unwrap_or(usual.baud)
        }
        "conn.host" => c.host = v.and_then(Value::as_str).map_or(usual.host, String::from),
        "conn.udpPort" => c.port = port(usual.port),
        "conn.tcpPort" => c.tcp = port(usual.tcp),
        _ => {}
    }
}

// -------------------------------------------------------------------------------------- everything

impl Here {
    pub fn now(dock: &Dock, logic: Option<&Link>) -> Self {
        let mut values = settings::all();
        // Presets are never in a profile.
        values.remove("profiles.presets.v1");
        values.insert(SCREENS.into(), dock.screens.iter().map(entry).collect());
        for (s, tree) in dock.whole_trees() {
            if let Ok(tree) = serde_json::to_value(tree) {
                values.insert(layout_key(&screen_id(s)), tree);
            }
        }
        if dock.locked {
            values.insert(LOCKED.into(), true.into());
        }
        for ((key, now), usual) in LINK.iter().zip(link(&dock.kept.link)).zip(link(&Chosen::default())) {
            if now != usual {
                values.insert((*key).into(), now);
            }
        }
        let text = logic
            .and_then(|l| mcs_logic::store::to_text(&l.rules(), &l.controls()).ok())
            .unwrap_or_default();
        Self {
            values,
            logic: serde_json::from_str(&text).unwrap_or_default(),
        }
    }
}

/// The settings a profile changes, in force and saved; what else goes by them is the caller's to
/// tell. Pop-outs have returned to their screens.
pub fn write(writes: &BTreeMap<String, Option<Value>>, dock: &mut Dock) {
    dock.close_windows();
    let mut plain = Vec::new();
    for (key, v) in writes {
        if key == SCREENS {
            let list = v.iter().filter_map(Value::as_array).flatten().filter_map(read_entry);
            dock.screens = screens::complete(list.collect());
        } else if let Some(s) = screen_of_layout(key) {
            // Its maps look where the profile says, not where the ones there now do.
            match v.clone().and_then(|v| read_tree(s.tree_id(), v, false)) {
                Some(tree) => dock.trees.insert(s, tree),
                None => dock.trees.remove(&s),
            };
            dock.sizes.remove(&s);
        } else if key == LOCKED {
            dock.locked = *v == Some(true.into());
        } else if LINK.contains(&key.as_str()) {
            set_link(&mut dock.kept.link, key, v.as_ref());
        } else {
            plain.push((key.clone(), v.clone()));
        }
    }
    settings::put_all(plain);
    if dock.entry(dock.screen).is_none_or(|e| e.hidden) {
        dock.screen = dock.screens.iter().find(|e| !e.hidden).map_or(Screen::Flight, |e| e.screen);
    }
}

pub fn is_docks(key: &str) -> bool {
    key == LOCKED || LINK.contains(&key) || screen_of_layout(key).is_some()
}

fn screen_of_layout(key: &str) -> Option<Screen> {
    let id = key.strip_prefix("layout.")?.strip_suffix(".native.v1")?;
    screen_of(if id == "flightData" { "data" } else { id })
}
