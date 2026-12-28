//! UI profiles (src/profiles/profile.ts, the same files): the user's whole setup, or chosen parts
//! of it, as one JSON document. Files of the React app can be loaded, its screens too.
//!
//! A profile is a list of parts, each with a stable id and what its writer called it, so an older
//! or newer MCS takes what it has and names what it couldn't. Each part lists the settings its
//! writer knew (`knows`): one it knew but didn't carry was at its default there and goes back to
//! it here, one it didn't know keeps this PC's value.
//!
//! No drawing here: [`plan`] works on a [`Here`] (all settings by the app's keys, screens and
//! layouts among them) and says what would change; `here` reads and writes the real one.

pub mod apply;
pub mod dockview;
pub mod here;
pub mod parts;
#[cfg(test)]
mod tests;

use mcs_ui::tr;
use std::collections::{BTreeMap, BTreeSet};

use mcs_map::frame_loop::{TimeFormat, format_time};
use mcs_param_docs::param_meta::DocsFile;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::actions::grid::Kind;
use crate::confirm_styles::CONFIRMABLE;
use crate::dock::{Arranged, Pane, Screen};
use crate::services::logic::import::{self, Imported};
use crate::settings::Key;
use crate::{tiling, units};
use parts::{CATEGORIES, Category, DOCS, Group, LOGIC, SCREENS};

pub const FORMAT: &str = "mcs-ui-profile";
const VERSION: u32 = 1;
pub const EXTENSION: &str = "mcsprofile";
pub const MAX_PRESETS: usize = 10;
pub const MAX_NAME: usize = 40;

type Settings = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    /// Of a screen: its entry in the top bar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logic: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param_docs: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub knows: Vec<String>,
    /// Of settings made of named items: the items the writer knew.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub knows_items: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    format: &'static str,
    version: u32,
    pub name: String,
    pub created_at: String,
    pub app: Value,
    pub parts: Vec<Part>,
}

impl Profile {
    pub fn made_by(&self) -> Option<&str> {
        self.app.get("version")?.as_str()
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let v = serde_json::from_str(text).map_err(|_| tr!("this isn't an MCS UI profile (not JSON)"))?;
        Self::read(&v)
    }

    /// Whatever in it can't be read is left out, never the rest.
    pub fn read(v: &Value) -> Result<Self, String> {
        let parts = v.get("parts").and_then(Value::as_array);
        let Some(parts) = parts.filter(|_| v.get("format").and_then(Value::as_str) == Some(FORMAT)) else {
            return Err(tr!("this isn't an MCS UI profile").into());
        };
        let part = |v: &Value| {
            let id = v.get("id")?.as_str()?.to_string();
            let get = |k: &str| v.get(k).cloned();
            Some(Part {
                label: v.get("label").and_then(Value::as_str).unwrap_or(&id).into(),
                settings: get("settings").and_then(|v| serde_json::from_value(v).ok()),
                screen: get("screen"),
                logic: get("logic"),
                param_docs: get("paramDocs").and_then(|v| v.as_array().cloned()),
                knows: strings(v.get("knows")),
                knows_items: get("knowsItems").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default(),
                id,
            })
        };
        let text = |k: &str| v.get(k).and_then(Value::as_str);
        Ok(Self {
            format: FORMAT,
            version: VERSION,
            name: text("name").unwrap_or("Profile").into(),
            created_at: text("createdAt").unwrap_or_default().into(),
            app: v.get("app").cloned().unwrap_or_default(),
            parts: parts.iter().filter_map(part).collect(),
        })
    }
}

/// The time, as profiles have it.
pub fn iso(ms: u64) -> String {
    format_time(TimeFormat::Iso, (ms / 1000) as i64)
}

/// Which MCS makes a profile.
pub fn this_app() -> Value {
    json!({ "version": env!("CARGO_PKG_VERSION"), "commit": option_env!("MCS_COMMIT") })
}

fn strings(v: Option<&Value>) -> Vec<String> {
    let all = v.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    all.iter().filter_map(|s| s.as_str().map(String::from)).collect()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

// ---------------------------------------------------------------- screens, as the app calls them

const BUILT_IN: [(&str, &str, u32); 6] = [
    // Id, name, and the version of the app's layout we can read.
    ("data", "FLIGHT", 3),
    ("plan", "MISSION", 6),
    ("logReview", "REVIEW", 5),
    ("sim", "SIMULATE", 4),
    ("vehicle", "VEHICLE", 0),
    ("system", "SETTINGS", 0),
];
/// Of the user's screens.
const USER_LAYOUT: u32 = 2;

/// The app's id of a screen. A user's is the time it was made, in base 36.
pub fn screen_id(s: Screen) -> String {
    if let Screen::User(mut n) = s {
        let mut digits = Vec::new();
        while n > 0 || digits.is_empty() {
            digits.push(char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
            n /= 36;
        }
        return std::iter::once('s').chain(digits.into_iter().rev()).collect();
    }
    BUILT_IN.iter().find(|b| b.1 == s.title()).map_or_else(String::new, |b| b.0.into())
}

fn is_built_in(id: &str) -> bool {
    BUILT_IN.iter().any(|b| b.0 == id) && screen_of(id).is_some_and(|s| Screen::all().any(|here| here == s))
}

pub fn screen_of(id: &str) -> Option<Screen> {
    let id = if id == "layout" { "system" } else { id };
    if let Some(b) = BUILT_IN.iter().find(|b| b.0 == id) {
        return Screen::ALL.into_iter().find(|s| s.title() == b.1);
    }
    let made = id.strip_prefix('s').and_then(|n| u64::from_str_radix(n, 36).ok());
    // Not one the app would make: some number of its own, the same each time.
    let any = || {
        id.bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
            >> 12
    };
    let own = made.filter(|n| screen_id(Screen::User(*n)) == id);
    Some(Screen::User(own.unwrap_or_else(any)))
}

/// A screen's name as the user sees it, from its place in the list: a built-in one's is ours, unless
/// it was renamed.
fn shown_name(e: &Value, id: &str) -> String {
    let name = text(e, "label").unwrap_or_else(|| id.into());
    match screen_of(id) {
        Some(s) if is_built_in(id) && s.title() == name => s.shown().into(),
        _ => name,
    }
}

fn shown_screen(e: &Value, id: &str) -> String {
    tr!("{screen} screen", screen = shown_name(e, id))
}

/// What a part is called on screen; in a file it has its English name.
pub fn shown_label(p: &Part) -> String {
    match (p.id.strip_prefix("screen:"), &p.screen) {
        (Some(id), Some(e)) => shown_screen(e, id),
        _ => parts::find(&p.id).map_or_else(|| p.label.clone(), |c| c.name.tr().into()),
    }
}

/// What a screen's layout is saved under in the app.
fn workspace(id: &str) -> &str {
    if id == "data" { "flightData" } else { id }
}

pub fn app_layout(id: &str) -> String {
    let version = BUILT_IN.iter().find(|b| b.0 == id).map_or(USER_LAYOUT, |b| b.2);
    format!("layout.{}.v{version}", workspace(id))
}

/// Whether the dock keeps it: the screens, their layouts, the link.
pub fn is_docks(key: &str) -> bool {
    key == SCREENS || here::is_docks(key)
}

pub fn built_in_screens() -> Vec<Value> {
    Screen::all().map(here::built_in).collect()
}

pub fn layout_key(id: &str) -> String {
    format!("layout.{}.native.v1", workspace(id))
}

/// `layout.plan.v4`: which version of that screen's layout in the app.
fn layout_version(key: &str, id: &str) -> Option<u32> {
    key.strip_prefix("layout.")?.strip_prefix(workspace(id))?.strip_prefix(".v")?.parse().ok()
}

// ------------------------------------------------------------------------------- what there is now

/// This PC's setup, by the app's keys: only what isn't at its default. The screens' layouts are
/// ours, under [`layout_key`].
#[derive(Clone, Default)]
pub struct Here {
    pub values: Settings,
    /// As in a logic functions file.
    pub logic: Value,
}

impl Here {
    fn screens(&self) -> Vec<Value> {
        self.values.get(SCREENS).and_then(Value::as_array).cloned().unwrap_or_default()
    }

    fn pick<'a>(&self, keys: impl IntoIterator<Item = &'a str>) -> Settings {
        keys.into_iter().filter_map(|k| Some((k.to_string(), self.values.get(k)?.clone()))).collect()
    }
}

/// A layout's panels.
fn panes(layout: Option<&Value>) -> Vec<Pane> {
    let tiles = layout.and_then(|l| l.get("tiles")?.get("tiles")?.as_object());
    let pane = |t: &Value| serde_json::from_value(t.get("Pane")?.clone()).ok();
    tiles.into_iter().flat_map(Map::values).filter_map(pane).collect()
}

/// The settings a panel has on a screen: the first copy of a map keeps its own on each screen
/// (`crate::maps::copies_of`).
fn pane_keys(p: &Pane, screen: Option<Screen>) -> Vec<String> {
    let named = |k: &str, copy: &str| if copy.is_empty() { k.to_string() } else { format!("{k}@{copy}") };
    let of = |copy: &str| -> Vec<String> { parts::keys(p.panel).iter().map(|k| named(k, copy)).collect() };
    let mut keys = of(&p.copy);
    if let Some(s) = screen.filter(|_| p.copy.is_empty() && parts::keys(p.panel).contains(&parts::MAP_MODE)) {
        keys.extend(crate::maps::first_copies(s).iter().flat_map(|copy| of(copy)));
    }
    keys
}

fn knows_items(c: &Category) -> BTreeMap<String, Vec<String>> {
    c.keys.iter().filter_map(|k| Some(((*k).to_string(), items(k)?))).collect()
}

/// Settings made of named items, taken over item by item: the ones this version has.
fn items(key: &str) -> Option<Vec<String>> {
    let own = |ids: &[&str]| ids.iter().map(|s| (*s).to_string()).collect();
    match key {
        parts::HUD_LAYOUT => Some(own(&parts::HUD_ELEMENTS)),
        parts::CONFIRMATIONS => Some(own(&CONFIRMABLE.map(|c| c.id))),
        parts::UNITS => Some(units::ALL.iter().map(|q| units::key(*q).to_string()).collect()),
        _ => None,
    }
}

// ----------------------------------------------------------------------------------- making one

/// A part on offer.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub group: Group,
    pub on: bool,
}

fn choice(c: &Category) -> Choice {
    Choice {
        id: c.id.into(),
        label: c.name.tr().into(),
        hint: c.hint.tr().into(),
        group: c.group,
        on: c.group != Group::Computer,
    }
}

pub fn is_tiled(e: &Value) -> bool {
    e.get("kind").and_then(Value::as_str) == Some("workspace")
}

/// The parts there are here. `file`: not for a preset.
pub fn choices(here: &Here, file: bool) -> Vec<Choice> {
    let screen = |e: Value| {
        let own = e.get("builtIn") != Some(&true.into());
        let id = text(&e, "id").unwrap_or_default();
        Choice {
            label: shown_screen(&e, &id),
            id: format!("screen:{id}"),
            hint: if own {
                tr!("Your own screen: panels, layout, Quick fields, table columns…").into()
            } else {
                tr!("panels, layout, Quick fields, table columns…").into()
            },
            group: Group::Screens,
            on: true,
        }
    };
    let screens = here.screens().into_iter().filter(is_tiled).map(screen);
    let rest = CATEGORIES
        .iter()
        .chain([&LOGIC])
        .chain(file.then_some(&DOCS))
        .filter(|c| c.is_here())
        .map(choice);
    screens.chain(rest).collect()
}

fn screen_part(here: &Here, e: &Value, id: &str) -> Part {
    let key = layout_key(id);
    let layout = here.values.get(&key);
    // Never changed, it isn't kept.
    let there = match (layout, screen_of(id)) {
        (None, Some(s)) => tiling::panes(&s.default_tree()).into_iter().map(|p| p.1).collect(),
        _ => panes(layout),
    };
    let panels: BTreeSet<String> = there.iter().flat_map(|p| pane_keys(p, screen_of(id))).collect();
    let knows: Vec<String> = std::iter::once(key).chain(panels).collect();
    Part {
        id: format!("screen:{id}"),
        label: format!("{} screen", text(e, "label").unwrap_or_default()),
        screen: Some(e.clone()),
        settings: Some(here.pick(knows.iter().map(String::as_str))),
        knows,
        ..Part::default()
    }
}

fn category_part(c: &Category, settings: Settings, knows: Vec<String>) -> Part {
    Part {
        id: c.id.into(),
        label: c.name.english().into(),
        settings: Some(settings),
        knows,
        knows_items: knows_items(c),
        ..Part::default()
    }
}

/// `created`: ISO 8601.
pub fn build(here: &Here, name: &str, chosen: &BTreeSet<String>, created: String, app: Value) -> Profile {
    let mut parts = Vec::new();
    for e in here.screens().iter().filter(|e| is_tiled(e)) {
        let id = text(e, "id").unwrap_or_default();
        if chosen.contains(&format!("screen:{id}")) {
            parts.push(screen_part(here, e, &id));
        }
    }
    for c in CATEGORIES.iter().filter(|c| chosen.contains(c.id)) {
        parts.push(category_part(c, here.pick(c.keys.iter().copied()), owned(c.keys)));
    }
    if chosen.contains(LOGIC.id) {
        parts.push(Part {
            id: LOGIC.id.into(),
            label: LOGIC.name.english().into(),
            logic: Some(here.logic.clone()),
            ..Part::default()
        });
    }
    Profile {
        format: FORMAT,
        version: VERSION,
        name: name.into(),
        created_at: created,
        app,
        parts,
    }
}

fn owned(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| (*k).to_string()).collect()
}

/// The built-in one: the built-in screens and all settings but "This computer" at their defaults.
/// It has no values, only what it `knows`. The user's own screens, logic functions and what was
/// saved by name stay.
pub fn defaults() -> Profile {
    let mut parts = Vec::new();
    let list = built_in_screens();
    for e in list.iter().filter(|e| is_tiled(e)) {
        let id = text(e, "id").unwrap_or_default();
        parts.push(Part {
            id: format!("screen:{id}"),
            label: format!("{} screen", text(e, "label").unwrap_or_default()),
            screen: Some(e.clone()),
            settings: Some(Settings::new()),
            knows: std::iter::once(layout_key(&id)).chain(parts::all_panel_keys().map(String::from)).collect(),
            ..Part::default()
        });
    }
    for c in CATEGORIES.iter().filter(|c| c.group != Group::Computer && c.is_here()) {
        let screens = c.keys.contains(&SCREENS).then(|| (SCREENS.to_string(), Value::from(list.clone())));
        let knows = c.keys.iter().filter(|k| !parts::KEPT_BY_DEFAULTS.contains(k)).map(|k| (*k).to_string());
        parts.push(category_part(c, screens.into_iter().collect(), knows.collect()));
    }
    Profile {
        format: FORMAT,
        version: VERSION,
        name: tr!("MCS defaults").into(),
        created_at: String::new(),
        app: Value::Null,
        parts,
    }
}

pub fn docs_part(files: &[DocsFile]) -> Part {
    Part {
        id: DOCS.id.into(),
        label: DOCS.name.english().into(),
        param_docs: Some(files.iter().filter_map(|f| serde_json::to_value(f).ok()).collect()),
        ..Part::default()
    }
}

// ------------------------------------------------------------------------------------ taking one in

/// What loading the chosen parts changes, and what can't come in. Nothing is changed yet.
#[derive(Default)]
pub struct Plan {
    /// None: back to the default.
    pub writes: BTreeMap<String, Option<Value>>,
    pub logic: Option<Imported>,
    pub docs: Vec<DocsFile>,
    pub applied: Vec<String>,
    /// A line each.
    pub warnings: Vec<String>,
}

/// A part of a file, for choosing: with what happens to it here. Err: not one this version has.
pub fn offered(p: &Profile, here: &Here) -> Vec<Result<Choice, String>> {
    let one = |part: &Part| {
        if !is_known(part) {
            return Err(part.label.clone());
        }

        if let Some(id) = part.id.strip_prefix("screen:") {
            let is = |e: &&Value| text(e, "id").and_then(|e| screen_of(&e)) == screen_of(id);
            let note = here
                .screens()
                .iter()
                .find(is)
                .map(|e| tr!("replaces your {screen} screen", screen = shown_name(e, id)));
            return Ok(Choice {
                id: part.id.clone(),
                label: shown_label(part),
                hint: note.unwrap_or_else(|| tr!("added as a new screen").into()),
                group: Group::Screens,
                on: true,
            });
        }
        let mut c = parts::find(&part.id).map(choice).ok_or_else(|| part.label.clone())?;
        if part.id == DOCS.id {
            let n = part.param_docs.as_ref().map_or(0, Vec::len);
            c.on = true;
            c.hint = tr!("{n} dictionary; adds the ones this PC lacks" | "{n} dictionaries; adds the ones this PC lacks" % n);
        } else if part.id == LOGIC.id {
            let n = part.logic.as_ref().and_then(|l| l.get("rules")?.as_array()).map_or(0, Vec::len);
            c.hint = tr!("{n} function; replaces yours" | "{n} functions; replaces yours" % n);
        }
        Ok(c)
    };
    p.parts.iter().map(one).collect()
}

fn is_known(p: &Part) -> bool {
    match p.id.strip_prefix("screen:") {
        // A built-in screen of another version is no user's screen.
        Some(id) => p
            .screen
            .as_ref()
            .is_some_and(|e| is_tiled(e) && (e.get("builtIn") != Some(&true.into()) || is_built_in(id))),
        None => parts::find(&p.id).is_some(),
    }
}

fn quoted<S: AsRef<str>>(all: impl IntoIterator<Item = S>) -> String {
    all.into_iter().map(|s| format!("\"{}\"", s.as_ref())).collect::<Vec<_>>().join(", ")
}

pub fn plan(p: &Profile, chosen: &BTreeSet<String>, here: &Here) -> Plan {
    let mut plan = Plan::default();
    let mut screens = here.screens();
    let mut order = None;
    let mut changed = false;
    for part in p.parts.iter().filter(|p| chosen.contains(&p.id)) {
        if !is_known(part) {
            let label = &part.label;
            plan.warnings.push(match p.made_by() {
                Some(v) => tr!(
                    "\"{label}\" isn't in this version of MCS (it was made by MCS {madeBy}), so it was left out.",
                    label,
                    madeBy = v
                ),
                None => tr!("\"{label}\" isn't in this version of MCS, so it was left out.", label),
            });
        } else if let Some(id) = part.id.strip_prefix("screen:") {
            plan.screen(part, id, here, &mut screens);
            changed = true;
        } else if part.id == LOGIC.id {
            plan.logic(part);
        } else if part.id == DOCS.id {
            let files = part.param_docs.iter().flatten();
            plan.docs = files.filter_map(|f| serde_json::from_value(f.clone()).ok()).collect();
            plan.applied.push(DOCS.name.tr().into());
        } else if let Some(c) = parts::find(&part.id) {
            order = plan.category(c, part, here).or(order);
        }
    }
    if let Some(order) = order {
        plan.order(&mut screens, &order, p, chosen);
        changed = true;
    }
    if changed {
        plan.writes.insert(SCREENS.into(), Some(screens.into()));
    }
    plan.missing_controls(p, chosen, here);
    plan
}

/// Whether two ids are the same screen here.
fn same_screen(e: &Value, id: &str) -> bool {
    text(e, "id").and_then(|e| screen_of(&e)) == screen_of(id)
}

/// Set a field of an object; anything else stays as it is.
fn set(e: &mut Value, key: &str, to: impl Into<Value>) {
    if let Some(fields) = e.as_object_mut() {
        fields.insert(key.into(), to.into());
    }
}

/// The name, picture and place in the list a profile gives a screen.
fn rename(e: &mut Value, from: &Value, keys: &[&str]) {
    for k in keys {
        if let Some(v) = text(from, k) {
            set(e, k, v);
        }
    }
}

impl Plan {
    fn screen(&mut self, part: &Part, id: &str, here: &Here, screens: &mut Vec<Value>) {
        let entry = part.screen.clone().unwrap_or_default();
        let at = screens.iter().position(|e| same_screen(e, id));
        let name = shown_screen(&entry, id);
        let none = Settings::new();
        let settings = part.settings.as_ref().unwrap_or(&none);
        let (ours, theirs) = (layout_key(id), app_layout(id));
        let target = screen_of(id).map_or_else(|| ours.clone(), |s| layout_key(&screen_id(s)));

        // The layout: ours, or the app's made ours.
        let modes = |panel: &str| {
            let key = if panel.contains('~') {
                format!("{}@{panel}", parts::MAP_MODE)
            } else {
                parts::MAP_MODE.into()
            };
            settings.get(&key).and_then(Value::as_str).unwrap_or("flight").to_string()
        };
        let pane = |panel: &str| {
            Some(Pane {
                panel: parts::panel(panel, &modes(panel))?,
                copy: if panel.contains('~') { panel.into() } else { String::new() },
            })
        };
        let mut missing = BTreeSet::new();
        let layout = settings.get(&ours).cloned().or_else(|| {
            let id = screen_of(id)?.tree_id();
            let (tree, unknown) = dockview::tree(id, settings.get(&theirs)?, &pane)?;
            missing = unknown;
            serde_json::to_value(tree).ok()
        });
        let other = settings.keys().filter(|k| **k != theirs).find_map(|k| layout_version(k, id));
        let unreadable = layout.is_none() && (other.is_some() || settings.contains_key(&theirs) || settings.contains_key(&ours));
        if unreadable {
            let newer = other.is_some_and(|v| Some(v) > layout_version(&theirs, id));
            self.warnings.push(match (other, at.is_some()) {
                (_, true) if newer => tr!(
                    "{name}: its layout was saved in a newer format this version can't read; the screen keeps its current layout.",
                    name
                ),
                (_, false) if newer => tr!(
                    "{name}: its layout was saved in a newer format this version can't read; the screen keeps its starting layout.",
                    name
                ),
                (Some(_), true) => tr!(
                    "{name}: its layout was saved in an older format this version can't read; the screen keeps its current layout.",
                    name
                ),
                (Some(_), false) => tr!(
                    "{name}: its layout was saved in an older format this version can't read; the screen keeps its starting layout.",
                    name
                ),
                (None, true) => tr!(
                    "{name}: its layout was saved in a way this version can't read; the screen keeps its current layout.",
                    name
                ),
                (None, false) => tr!(
                    "{name}: its layout was saved in a way this version can't read; the screen keeps its starting layout.",
                    name
                ),
            });
        }

        // The panels' settings.
        let mut unknown = BTreeSet::new();
        for (k, v) in settings {
            let (base, copy) = k.rsplit_once('@').unwrap_or((k, ""));
            if k.starts_with("layout.") {
                continue; // The layout, and what the app kept beside it.
            }
            if !parts::is_panel_key(base) {
                unknown.insert(k.clone());
                continue;
            }
            // The app's Mission Map kept its view like any other.
            let plans = parts::module_of(copy) == parts::MAP && modes(copy) == "plan";
            let base = match base {
                "omniMap.view" if plans => "omniMap.planView",
                "omniMap.type" if plans => "omniMap.planType",
                b => b,
            };
            let key = if copy.is_empty() { base.into() } else { format!("{base}@{copy}") };
            self.writes.insert(key, Some(v.clone()));
        }
        if !missing.is_empty() {
            self.warnings.push(tr!(
                "{name}: {n} panel not in this version ({panels}) is left out of it."
                    | "{name}: {n} panels not in this version ({panels}) are left out of it." % missing.len(),
                name,
                panels = quoted(&missing)
            ));
        }
        if !unknown.is_empty() {
            self.warnings.push(tr!(
                "{name}: {n} setting this version doesn't have ({keys}) left out."
                    | "{name}: {n} settings this version doesn't have ({keys}) left out." % unknown.len(),
                name,
                keys = quoted(&unknown)
            ));
        }

        // What the profile doesn't carry: its writer had it at the default, or didn't know it. What
        // copies of panels no longer there kept is forgotten.
        let knew_layout = part.knows.contains(&theirs) || part.knows.contains(&ours);
        let replaced = !unreadable && (layout.is_some() || knew_layout);
        let stay: BTreeSet<Pane> = panes(layout.as_ref()).into_iter().collect();
        let mut reset: BTreeSet<String> = part.knows.iter().filter(|k| !k.starts_with("layout.")).cloned().collect();
        if replaced {
            let gone = panes(here.values.get(&target)).into_iter().filter(|p| !p.copy.is_empty() && !stay.contains(p));
            for p in gone {
                let suffix = format!("@{}", p.copy);
                reset.extend(here.values.keys().filter(|k| k.ends_with(&suffix)).cloned());
            }
            self.writes.insert(target, layout);
        }
        for k in reset {
            if here.values.contains_key(&k) {
                self.writes.entry(k).or_insert(None);
            }
        }

        match at.and_then(|i| screens.get_mut(i)) {
            Some(e) => {
                rename(e, &entry, &["label", "icon"]);
                if e.get("builtIn") == Some(&true.into()) {
                    set(e, "hidden", entry.get("hidden") == Some(&true.into()));
                }
            }
            None => {
                let id = screen_of(id).map_or_else(|| id.into(), screen_id);
                let mut e = json!({ "id": id, "label": "SCREEN", "icon": "◫", "kind": "workspace", "template": "empty" });
                rename(&mut e, &entry, &["label", "icon", "template"]);
                screens.push(e);
            }
        }
        self.applied.push(name);
    }

    fn logic(&mut self, part: &Part) {
        let made = import::restore(part.logic.as_ref().unwrap_or(&Value::Null));
        for (name, lost) in &made.lost {
            let what = lost.join(", ");
            self.warnings.push(match (name.starts_with('"'), lost.len() == 1) {
                (true, true) => tr!(
                    "Logic function {name} uses {what}, not in this version: it comes in switched off, without it.",
                    name,
                    what
                ),
                (true, false) => tr!(
                    "Logic function {name} uses {what}, not in this version: it comes in switched off, without them.",
                    name,
                    what
                ),
                (false, true) => tr!("{name} has {what}, not in this version: it comes in without it.", name, what),
                (false, false) => tr!("{name} has {what}, not in this version: it comes in without them.", name, what),
            });
        }
        self.logic = Some(made);
        self.applied.push(LOGIC.name.tr().into());
    }

    /// A category's settings; returns the screen list, which waits for the screens.
    fn category(&mut self, c: &Category, part: &Part, here: &Here) -> Option<Vec<Value>> {
        let none = Settings::new();
        let settings = part.settings.as_ref().unwrap_or(&none);
        let mut order = None;
        let mut kept = BTreeSet::new();
        for (k, v) in settings {
            if k == SCREENS {
                order = v.as_array().cloned();
            } else if c.keys.contains(&k.as_str()) {
                self.writes.insert(k.clone(), Some(merged(k, v, part, here)));
                self.check(c.name.tr(), k, v);
            } else if let Some((current, older)) = other_version(k, c.keys) {
                // An old one beside the current one says nothing.
                if !settings.contains_key(current) {
                    let label = c.name.tr();
                    self.warnings.push(if older {
                        tr!(
                            "{label}: \"{key}\" was saved in an older format this version can't read; yours is kept.",
                            label,
                            key = k
                        )
                    } else {
                        tr!(
                            "{label}: \"{key}\" was saved in a newer format this version can't read; yours is kept.",
                            label,
                            key = k
                        )
                    });
                    kept.insert(current.to_string());
                }
            } else {
                self.warnings
                    .push(tr!("{label}: setting \"{k}\" isn't in this version; left out.", label = c.name.tr(), k));
            }
        }
        for k in &part.knows {
            let is_ours = c.keys.contains(&k.as_str()) && k != SCREENS && k != parts::HUD_ITEMS;
            if is_ours && !settings.contains_key(k) && !kept.contains(k) && here.values.contains_key(k) {
                self.writes.insert(k.clone(), not_known(k, part, here));
            }
        }
        self.applied.push(c.name.tr().into());
        order
    }

    /// What is in a setting that this version may not have.
    fn check(&mut self, label: &str, key: &str, v: &Value) {
        let keys = |ours: &[&str], own: &str| -> BTreeSet<String> {
            let all = v.as_object().into_iter().flat_map(Map::keys);
            all.filter(|k| !ours.contains(&k.as_str()) && (own.is_empty() || !k.starts_with(own)))
                .cloned()
                .collect()
        };
        let unknown = match key {
            parts::HUD_LAYOUT => keys(&parts::HUD_ELEMENTS, parts::HUD_OWN),
            parts::CONFIRMATIONS => keys(&CONFIRMABLE.map(|c| c.id), ""),
            parts::ACTIONS | parts::ACTION_PRESETS => {
                let types = grids(key, v).flat_map(tiles).filter_map(|t| text(t, "type"));
                types.filter(|t| Kind::deserialize(Value::from(t.as_str())).is_err()).collect()
            }
            parts::UNITS => {
                let bad = v.as_object().into_iter().flatten().filter(|(q, u)| !known_unit(q, u));
                let bad: Vec<String> = bad.map(|(q, u)| tr!("{q} in \"{id}\"", q, id = u.as_str().unwrap_or("?"))).collect();
                if !bad.is_empty() {
                    let units = bad.join(", ");
                    self.warnings.push(if bad.len() == 1 {
                        tr!("{label}: unit {units} isn't in this version; yours stay.", label, units)
                    } else {
                        tr!("{label}: units {units} aren't in this version; yours stay.", label, units)
                    });
                }
                return;
            }
            _ => return,
        };
        if !unknown.is_empty() {
            let (n, items) = (unknown.len(), quoted(&unknown));
            self.warnings.push(match key {
                parts::HUD_LAYOUT => tr!(
                    "{label}: {n} HUD element not in this version ({items}) left out."
                        | "{label}: {n} HUD elements not in this version ({items}) left out." % n,
                    label,
                    items
                ),
                parts::CONFIRMATIONS => tr!(
                    "{label}: {n} button not in this version ({items}) left out." | "{label}: {n} buttons not in this version ({items}) left out." % n,
                    label,
                    items
                ),
                _ => tr!(
                    "{label}: {n} Actions tile not in this version ({items}) left out."
                        | "{label}: {n} Actions tiles not in this version ({items}) left out." % n,
                    label,
                    items
                ),
            });
        }
    }

    /// Names, icons, hidden ones and order as in the profile, for the screens there are.
    fn order(&mut self, screens: &mut [Value], order: &[Value], p: &Profile, chosen: &BTreeSet<String>) {
        let place = |e: &Value| order.iter().position(|o| text(o, "id").is_some_and(|id| same_screen(e, &id)));
        for e in screens.iter_mut() {
            let Some(from) = place(e).and_then(|i| order.get(i)) else { continue };
            if is_tiled(e) {
                rename(e, from, &["label", "icon"]);
            }
            if e.get("builtIn") == Some(&true.into()) {
                set(e, "hidden", from.get("hidden") == Some(&true.into()));
            }
        }
        // Stable: the ones it doesn't list stay in their order, after.
        screens.sort_by_key(|e| place(e).unwrap_or(usize::MAX));
        let is_here = |o: &Value| {
            let id = text(o, "id").unwrap_or_default();
            // Warned about already, or once part of another.
            let told = p.parts.iter().any(|x| x.id == format!("screen:{id}") && chosen.contains(&x.id));
            told || id == "layout" || screens.iter().any(|e| same_screen(e, &id))
        };
        let missing: Vec<String> = order
            .iter()
            .filter(|o| !is_here(o))
            .filter_map(|o| text(o, "label").or_else(|| text(o, "id")))
            .collect();
        if !missing.is_empty() {
            let names = quoted(&missing);
            self.warnings.push(if missing.len() == 1 {
                tr!(
                    "Screen list: {names} isn't here (not chosen, or not in this version), so it was skipped.",
                    names
                )
            } else {
                tr!(
                    "Screen list: {names} aren't here (not chosen, or not in this version), so they were skipped.",
                    names
                )
            });
        }
    }

    /// The user's buttons come with the logic functions, not with the Actions tab showing them.
    fn missing_controls(&mut self, p: &Profile, chosen: &BTreeSet<String>, here: &Here) {
        let part = |id: &str| p.parts.iter().find(|x| x.id == id);
        let Some(actions) = part("actions").filter(|_| chosen.contains("actions")).and_then(|a| a.settings.as_ref()) else {
            return;
        };
        let all = [parts::ACTIONS, parts::ACTION_PRESETS].into_iter().filter_map(|k| Some((k, actions.get(k)?)));
        let used = all
            .flat_map(|(k, v)| grids(k, v))
            .flat_map(tiles)
            .filter(|t| text(t, "type").as_deref() == Some("control"));
        let used: BTreeSet<String> = used.filter_map(|t| text(t, "control")).collect();
        let named = |logic: &Value| -> BTreeMap<String, String> {
            let all = logic.get("controls").and_then(Value::as_array).cloned().unwrap_or_default();
            let name = |c: &Value| text(c, "name").unwrap_or_else(|| tr!("(unnamed)").into());
            all.iter().filter_map(|c| Some((text(c, "id")?, name(c)))).collect()
        };
        let ids: BTreeSet<String> = match &self.logic {
            Some(l) => l.controls.iter().map(|c| c.id.clone()).collect(),
            None => named(&here.logic).into_keys().collect(),
        };
        let missing: Vec<&String> = used.difference(&ids).collect();
        if missing.is_empty() {
            return;
        }
        let there = part(LOGIC.id);
        let theirs = there.and_then(|l| l.logic.as_ref()).map(named).unwrap_or_default();
        let known: Vec<&String> = missing.iter().filter_map(|id| theirs.get(*id)).collect();
        let (n, tab, logic) = (missing.len(), tr!("Actions tab"), LOGIC.name.tr());
        self.warnings.push(if !known.is_empty() && !chosen.contains(LOGIC.id) {
            tr!(
                "{tab}: {n} button / switch ({names}) comes with \"{logic}\": tick it too, or it shows as \"Deleted button\"."
                    | "{tab}: {n} buttons / switches ({names}) come with \"{logic}\": tick it too, or they show as \"Deleted button\"." % n,
                tab,
                names = quoted(known),
                logic
            )
        } else if there.is_some() {
            tr!(
                "{tab}: {n} button / switch on it isn't in this profile: it shows as \"Deleted button\"."
                    | "{tab}: {n} buttons / switches on it aren't in this profile: they show as \"Deleted button\"." % n,
                tab
            )
        } else {
            tr!(
                "{tab}: {n} button / switch on it isn't in this profile (made without \"{logic}\"): it shows as \"Deleted button\"."
                    | "{tab}: {n} buttons / switches on it aren't in this profile (made without \"{logic}\"): they show as \"Deleted button\"." % n,
                tab,
                logic
            )
        });
    }
}

/// The Actions tab's grids in a setting: its own, or its presets'.
fn grids<'a>(key: &str, v: &'a Value) -> impl Iterator<Item = &'a Value> {
    let own = (key == parts::ACTIONS).then_some(v);
    let presets = v.get("presets").and_then(Value::as_array).into_iter().flatten().filter_map(|p| p.get("grid"));
    own.into_iter().chain(presets)
}

fn tiles(grid: &Value) -> impl Iterator<Item = &Value> {
    grid.get("tiles").and_then(Value::as_array).into_iter().flatten()
}

fn known_unit(quantity: &str, unit: &Value) -> bool {
    let q = units::ALL.into_iter().find(|q| units::key(*q) == quantity);
    q.is_some_and(|q| units::choices(q).iter().any(|u| Some(u.label) == unit.as_str()))
}

/// `…​.v3` where this version has `….v2`: ours, and whether the other is older.
fn other_version(key: &str, known: &[&'static str]) -> Option<(&'static str, bool)> {
    let split = |k: &str| {
        let (base, n) = k.rsplit_once(".v")?;
        Some((base.to_string(), n.parse::<u32>().ok()?))
    };
    let (base, n) = split(key)?;
    known
        .iter()
        .find_map(|k| split(k).filter(|(b, m)| *b == base && *m != n).map(|(_, m)| (*k, n < m)))
}

/// A setting as it comes in. One made of items: theirs over ours, item by item; an item the writer
/// didn't know stays as it is here. The HUD's own elements: theirs, and ours they don't have.
fn merged(key: &str, v: &Value, part: &Part, here: &Here) -> Value {
    let now = here.values.get(key);
    if key == parts::HUD_ITEMS {
        let mut out = v.as_array().cloned().unwrap_or_default();
        let ours = now.and_then(Value::as_array).cloned().unwrap_or_default();
        let ours: Vec<Value> = ours.into_iter().filter(|i| !out.iter().any(|t| t.get("id") == i.get("id"))).collect();
        out.extend(ours);
        return out.into();
    }
    let (Some(_), Some(theirs)) = (items(key), v.as_object()) else {
        return v.clone();
    };
    let usable = |id: &String| key != parts::UNITS || known_unit(id, &theirs[id]);
    let mut out = now.and_then(Value::as_object).cloned().unwrap_or_default();
    for id in part.knows_items.get(key).into_iter().flatten() {
        if !theirs.contains_key(id) || usable(id) {
            out.remove(id);
        }
    }
    out.extend(theirs.iter().filter(|(id, _)| usable(id)).map(|(id, x)| (id.clone(), x.clone())));
    out.into()
}

/// A setting that was at its default there: so here, but for items the writer didn't know.
fn not_known(key: &str, part: &Part, here: &Here) -> Option<Value> {
    items(key)?;
    let now = here.values.get(key)?.as_object()?;
    let listed = part.knows_items.get(key);
    let ours = |id: &String| listed.map_or(id.starts_with(parts::HUD_OWN), |l| !l.contains(id));
    let mine: Map<String, Value> = now.iter().filter(|(id, _)| ours(id)).map(|(id, x)| (id.clone(), x.clone())).collect();
    (!mine.is_empty()).then(|| mine.into())
}

// ------------------------------------------------------------------------------------------ presets

/// A profile kept on this PC. Never in a profile itself.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    /// Unix ms.
    pub saved_at: u64,
    pub profile: Profile,
}

pub const PRESETS: Key<Vec<Value>> = Key::new("profiles.presets.v1", Vec::new);

/// A damaged one is left out, the others stay.
pub fn presets() -> Vec<Preset> {
    let one = |v: &Value| {
        Some(Preset {
            id: text(v, "id")?,
            name: text(v, "name").unwrap_or_else(|| "Preset".into()).chars().take(MAX_NAME).collect(),
            saved_at: v.get("savedAt").and_then(Value::as_u64).unwrap_or(0),
            profile: Profile::read(v.get("profile")?).ok()?,
        })
    };
    PRESETS.get().iter().filter_map(one).take(MAX_PRESETS).collect()
}

pub fn keep(all: &[Preset]) {
    PRESETS.set(&all.iter().filter_map(|p| serde_json::to_value(p).ok()).collect());
}

/// A profile as a new preset, or over the one with this id.
pub fn save_preset(name: &str, mut profile: Profile, now_ms: u64, over: Option<&str>) -> Result<(), String> {
    let mut all = presets();
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    let name = if name.is_empty() { "Preset".to_string() } else { name };
    profile.name.clone_from(&name);
    let new = Preset {
        id: over.map_or_else(|| format!("p{now_ms}"), String::from),
        name,
        saved_at: now_ms,
        profile,
    };
    let full = all.len() >= MAX_PRESETS;
    match all.iter_mut().find(|p| p.id == new.id) {
        Some(p) => *p = new,
        None if full => {
            return Err(tr!("there are already {max} presets: save over one, or delete one first", max = MAX_PRESETS));
        }
        None => all.push(new),
    }
    keep(&all);
    Ok(())
}
