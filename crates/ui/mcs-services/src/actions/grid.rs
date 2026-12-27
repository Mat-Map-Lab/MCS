//! The Actions tab's grids (src/panels/actions/actionsGrid.ts): columns × rows and the tiles in
//! them, a preset for each vehicle type that wants one.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mcs_vehicle::vehicle::VehicleClass;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use mcs_platform::settings::Key;
use mcs_ui::button_color;

pub const MAX_COLS: usize = 12;
pub const MAX_ROWS: usize = 24;
/// Besides Main.
pub const MAX_PRESETS: usize = 8;
pub const MAIN: &str = "main";
/// Its name until the user gives it another; kept in English.
const MAIN_NAME: &str = "Main";
const MAX_NAME: usize = 40;
pub const MAX_TEXT: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Heading,
    Arm,
    Force,
    ArmedState,
    Safety,
    Reboot,
    DoAction,
    Mode,
    ModeSelect,
    CurrentMode,
    WpPick,
    WpPrev,
    WpNext,
    RestartMission,
    Speed,
    Altitude,
    Loiter,
    Joystick,
    Control,
}

/// What a heading shows after its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Info {
    Mission,
    Mode,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GridTile {
    /// Unique within the grid.
    pub key: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    /// Its top left cell, and how many it covers.
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    /// Mode button: "quick:<n>" (the vehicle type's n-th quick mode) or a mode's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<Info>,
    /// A button or switch of the user's: its id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
    /// "#rrggbb".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A place in the grid: x, y, w, h.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cells {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl GridTile {
    pub fn new(key: String, kind: Kind, at: Cells) -> Self {
        Self {
            key,
            kind,
            x: at.x,
            y: at.y,
            w: at.w,
            h: at.h,
            mode: None,
            text: None,
            info: None,
            control: None,
            color: None,
        }
    }

    pub fn cells(&self) -> Cells {
        Cells {
            x: self.x,
            y: self.y,
            w: self.w,
            h: self.h,
        }
    }

    pub fn put_at(&mut self, at: Cells) {
        (self.x, self.y, self.w, self.h) = (at.x, at.y, at.w, at.h);
    }

    /// The quick mode slot a mode button follows; None: it is always one mode.
    pub fn quick(&self) -> Option<usize> {
        self.mode.as_deref().unwrap_or("quick:0").strip_prefix("quick:")?.parse().ok()
    }
}

pub fn new_key() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("t{ms:x}-{}", N.fetch_add(1, Ordering::Relaxed))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    /// Main's holds for every preset.
    pub locked: bool,
    pub tiles: Vec<GridTile>,
}

impl Default for Grid {
    fn default() -> Self {
        use Kind::*;
        let cell = |kind, x, y, w| {
            let mut t = GridTile::new(String::new(), kind, Cells { x, y, w, h: 1 });
            t.key = format!("{}-{x}-{y}", serde_json::to_value(kind).ok().as_ref().and_then(Value::as_str).unwrap_or("tile"));
            t
        };
        let heading = |y, w, text: &str, info| GridTile {
            text: Some(text.into()),
            info,
            ..cell(Heading, 0, y, w)
        };
        let quick = |n: usize| GridTile {
            mode: Some(format!("quick:{n}")),
            ..cell(Mode, n % 4, 8 + n / 4, 1)
        };
        let mut tiles = vec![
            heading(0, 1, "Arming", None),
            cell(Reboot, 1, 0, 1),
            cell(Arm, 0, 1, 1),
            cell(Force, 1, 1, 1),
            cell(ArmedState, 2, 1, 1),
            cell(Safety, 3, 1, 1),
            cell(DoAction, 0, 2, 4),
            heading(3, 4, "Mission", Some(Info::Mission)),
            cell(WpPick, 0, 4, 2),
            cell(RestartMission, 2, 4, 1),
            cell(WpPrev, 0, 5, 2),
            cell(WpNext, 2, 5, 2),
            heading(6, 4, "Flight mode", Some(Info::Mode)),
            cell(ModeSelect, 0, 7, 2),
        ];
        tiles.extend((0..7).map(quick));
        tiles.extend([
            heading(10, 4, "Speed, altitude & loiter radius", None),
            cell(Speed, 0, 11, 4),
            cell(Altitude, 0, 12, 4),
            cell(Loiter, 0, 13, 4),
        ]);
        Self {
            cols: 4,
            rows: 14,
            locked: false,
            tiles,
        }
    }
}

impl From<Value> for Grid {
    fn from(v: Value) -> Self {
        Self::clean(&v)
    }
}

impl Grid {
    /// Inside the grid and on no other tile. `but`: the key of the tile being moved.
    pub fn fits(&self, at: Cells, but: &str) -> bool {
        let inside = at.w >= 1 && at.h >= 1 && at.x + at.w <= self.cols && at.y + at.h <= self.rows;
        let over = |o: &GridTile| at.x < o.x + o.w && o.x < at.x + at.w && at.y < o.y + o.h && o.y < at.y + at.h;
        inside && !self.tiles.iter().any(|o| o.key != but && over(o))
    }

    /// The first free place of this size, row by row.
    pub fn free_spot(&self, w: usize, h: usize) -> Option<Cells> {
        let places = (0..self.rows).flat_map(|y| (0..self.cols).map(move |x| Cells { x, y, w, h }));
        places.into_iter().find(|c| self.fits(*c, ""))
    }

    /// Where a new tile dropped on cell x, y goes: at its usual size (moved to stay inside), else
    /// on that one cell. False: neither is free.
    pub fn drop_spot(&self, w: usize, h: usize, x: usize, y: usize) -> (Cells, bool) {
        let (w, h) = (w.min(self.cols), h.min(self.rows));
        let full = Cells {
            x: x.min(self.cols - w),
            y: y.min(self.rows - h),
            w,
            h,
        };
        let one = Cells { x, y, w: 1, h: 1 };
        match [full, one].into_iter().find(|c| self.fits(*c, "")) {
            Some(c) => (c, true),
            None => (full, false),
        }
    }

    pub fn find(&self, key: &str) -> Option<&GridTile> {
        self.tiles.iter().find(|t| t.key == key)
    }

    /// A usable grid from anything saved: tiles outside or on top of others are left out.
    fn clean(v: &Value) -> Self {
        let standard = Self::default();
        let Some(tiles) = v["tiles"].as_array() else { return standard };
        let size = |name: &str, usual: usize, most: usize| whole(&v[name]).filter(|n| *n > 0).unwrap_or(usual).min(most);
        let mut g = Self {
            cols: size("cols", standard.cols, MAX_COLS),
            rows: size("rows", standard.rows, MAX_ROWS),
            locked: v["locked"] == true,
            tiles: Vec::new(),
        };
        for raw in tiles {
            let Ok(kind) = Kind::deserialize(&raw["type"]) else { continue };
            let (Some(x), Some(y)) = (whole(&raw["x"]), whole(&raw["y"])) else {
                continue;
            };
            let at = Cells {
                x,
                y,
                w: whole(&raw["w"]).unwrap_or(1).max(1),
                h: whole(&raw["h"]).unwrap_or(1).max(1),
            };
            let text = |name: &str| raw[name].as_str().map(String::from);
            let key = text("key").filter(|k| !k.is_empty() && g.find(k).is_none()).unwrap_or_else(new_key);
            if g.fits(at, &key) {
                g.tiles.push(GridTile {
                    mode: text("mode"),
                    text: text("text").map(|t| first(&t, MAX_TEXT)),
                    info: Info::deserialize(&raw["info"]).ok(),
                    control: text("control"),
                    color: text("color").filter(|c| button_color::parse(c).is_some()).map(|c| c.to_lowercase()),
                    ..GridTile::new(key, kind, at)
                });
            }
        }
        g
    }
}

/// A count, rounded; None when it isn't one.
fn whole(v: &Value) -> Option<usize> {
    let n = v.as_f64()?.round();
    (0.0..1000.0).contains(&n).then_some(n as usize)
}

fn first(s: &str, chars: usize) -> String {
    s.chars().take(chars).collect()
}

/// The vehicle types a preset can be for; any other uses Main.
pub const PRESET_VEHICLES: [(VehicleClass, Msg); 7] = [
    (VehicleClass::Plane, msg!("Fixed wing")),
    (VehicleClass::Vtol, msg!("VTOL / QuadPlane")),
    (VehicleClass::Copter, msg!("Multicopter")),
    (VehicleClass::Heli, msg!("Helicopter")),
    (VehicleClass::Rover, msg!("kind of vehicle" => "Rover")),
    (VehicleClass::Boat, msg!("kind of vehicle" => "Boat")),
    (VehicleClass::Sub, msg!("kind of vehicle: submarine" => "Sub")),
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub vehicles: Vec<VehicleClass>,
    pub grid: Grid,
}

/// Main and the presets for some vehicle types (a type is on one at most).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "Value")]
pub struct Presets {
    pub main_name: String,
    pub presets: Vec<Preset>,
}

impl From<Value> for Presets {
    fn from(v: Value) -> Self {
        Self::clean(&v)
    }
}

impl Presets {
    fn clean(v: &Value) -> Self {
        let name = |v: &Value, usual: &str| match v.as_str().filter(|n| !n.trim().is_empty()) {
            Some(n) => first(n, MAX_NAME),
            None => usual.into(),
        };
        let mut out = Self {
            main_name: name(&v["mainName"], MAIN_NAME),
            presets: Vec::new(),
        };
        for raw in v["presets"].as_array().into_iter().flatten() {
            let id = raw["id"].as_str().unwrap_or_default();
            if id.is_empty() || id == MAIN || out.presets.iter().any(|p| p.id == id) || out.presets.len() >= MAX_PRESETS {
                continue;
            }
            let ticked = |c: &VehicleClass| {
                raw["vehicles"]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|v| Some(v) == serde_json::to_value(c).ok().as_ref()))
            };
            let vehicles = PRESET_VEHICLES.iter().map(|v| v.0).filter(|c| ticked(c) && out.preset_for(*c) == MAIN);
            out.presets.push(Preset {
                id: id.into(),
                name: name(&raw["name"], "Preset"),
                vehicles: vehicles.collect(),
                grid: Grid {
                    locked: false,
                    ..Grid::clean(&raw["grid"])
                },
            });
        }
        out
    }

    fn preset_for(&self, class: VehicleClass) -> &str {
        self.presets.iter().find(|p| p.vehicles.contains(&class)).map_or(MAIN, |p| &p.id)
    }
}

const GRID: Key<Grid> = Key::new("actions.grid.v2", Grid::default);
const PRESETS: Key<Presets> = Key::new("actions.presets.v1", || Value::Null.into());
/// MAV_FRAME of Change Altitude.
pub const ALT_FRAME: Key<u8> = Key::new("actions.altFrame", || 3);
/// The button bank leaves out what is on the grid.
pub const HIDE_USED: Key<bool> = Key::new("actions.bank.hideUsed", || false);

/// Every preset's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    main: Grid,
    presets: Presets,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            main: Grid::default(),
            presets: Value::Null.into(),
        }
    }
}

/// The preset a copy of the tab shows; empty: that of the vehicle's type.
const SHOWN: Key<String> = Key::new("actions.shown", String::new);

/// The preset chosen for this copy, while there is one.
fn chosen(copy: &str, presets: &[Preset]) -> Option<String> {
    let id = SHOWN.at(copy).get();
    (id == MAIN || presets.iter().any(|p| p.id == id)).then_some(id)
}

/// Which grid this copy of the tab shows, in its menu.
pub fn menu(ui: &mut egui::Ui, copy: &str) {
    let s = Settings::load();
    let now = chosen(copy, s.presets());
    ui.menu_button(tr!("Buttons shown"), |ui| {
        let hint = tr!("The preset made for the type of the vehicle selected");
        let r = ui.radio(now.is_none(), tr!("By vehicle type")).on_hover_text(hint);
        let mut picked = r.clicked().then_some("");
        for id in std::iter::once(MAIN).chain(s.presets().iter().map(|p| p.id.as_str())) {
            if ui.radio(now.as_deref() == Some(id), s.name(id)).clicked() {
                picked = Some(id);
            }
        }
        if let Some(id) = picked {
            SHOWN.at(copy).set(&id.to_string());
            ui.close();
        }
    });
}

/// The grid this copy of the tab shows for this type of vehicle.
pub fn for_tab(class: VehicleClass, copy: &str) -> Grid {
    let mut p = PRESETS.get();
    let id = chosen(copy, &p.presets).unwrap_or_else(|| p.preset_for(class).to_string());
    match p.presets.iter().position(|p| p.id == id) {
        Some(i) => p.presets.swap_remove(i).grid,
        None => GRID.get(),
    }
}

/// The names of the presets that have this button or switch of the user's.
pub fn presets_with(control: &str) -> Vec<String> {
    let s = Settings::load();
    let ids = std::iter::once(MAIN).chain(s.presets().iter().map(|p| p.id.as_str()));
    let has = |id: &&str| s.grid(id).tiles.iter().any(|t| t.control.as_deref() == Some(control));
    ids.filter(has).map(|id| s.name(id).to_string()).collect()
}

/// A button or switch of the user's is gone: so are its tiles, on every preset.
pub fn remove_control(control: &str) {
    let mut s = Settings::load();
    if s.has_control(control) {
        s.remove_control(control);
        s.save();
    }
}

impl Settings {
    pub fn load() -> Self {
        Self {
            main: GRID.get(),
            presets: PRESETS.get(),
        }
    }

    pub fn save(&self) {
        // The built-in one isn't kept: it may get better.
        if self.main == Grid::default() {
            GRID.reset();
        } else {
            GRID.set(&self.main);
        }
        PRESETS.set(&self.presets);
    }

    fn remove_control(&mut self, control: &str) {
        for g in std::iter::once(&mut self.main).chain(self.presets.presets.iter_mut().map(|p| &mut p.grid)) {
            g.tiles.retain(|t| t.control.as_deref() != Some(control));
        }
    }

    /// Whether a button or switch of the user's is on any preset.
    pub fn has_control(&self, control: &str) -> bool {
        let grids = std::iter::once(&self.main).chain(self.presets.presets.iter().map(|p| &p.grid));
        grids.flat_map(|g| &g.tiles).any(|t| t.control.as_deref() == Some(control))
    }

    pub fn presets(&self) -> &[Preset] {
        &self.presets.presets
    }

    /// Of every preset.
    pub fn locked(&self) -> bool {
        self.main.locked
    }

    pub fn lock(&mut self, on: bool) {
        self.main.locked = on;
    }

    /// The preset the tab shows for this type of vehicle.
    pub fn preset_for(&self, class: VehicleClass) -> &str {
        self.presets.preset_for(class)
    }

    fn preset(&self, id: &str) -> Option<&Preset> {
        self.presets.presets.iter().find(|p| p.id == id)
    }

    /// An id that isn't one: Main's.
    pub fn grid(&self, id: &str) -> &Grid {
        self.preset(id).map_or(&self.main, |p| &p.grid)
    }

    pub fn grid_mut(&mut self, id: &str) -> &mut Grid {
        match self.presets.presets.iter_mut().find(|p| p.id == id) {
            Some(p) => &mut p.grid,
            None => &mut self.main,
        }
    }

    pub fn name(&self, id: &str) -> &str {
        match self.preset(id) {
            Some(p) => &p.name,
            None if self.presets.main_name == MAIN_NAME => tr!("the main Actions tab preset" => "Main"),
            None => &self.presets.main_name,
        }
    }

    /// The types it is used for; Main: every one no other preset has.
    pub fn vehicles_of(&self, id: &str) -> Vec<VehicleClass> {
        PRESET_VEHICLES.iter().map(|v| v.0).filter(|c| self.preset_for(*c) == id).collect()
    }

    /// A new preset with a copy of `id`'s grid, for no vehicle yet; None when there are enough.
    pub fn add_preset(&mut self, id: &str) -> Option<String> {
        if self.presets.presets.len() >= MAX_PRESETS {
            return None;
        }
        let taken = |n: &String| self.presets.main_name == *n || self.presets.presets.iter().any(|p| p.name == *n);
        let name = (self.presets.presets.len() + 2..).map(|n| format!("Preset {n}")).find(|n| !taken(n))?;
        let new = format!("p{}", new_key());
        let grid = Grid {
            locked: false,
            ..self.grid(id).clone()
        };
        self.presets.presets.push(Preset {
            id: new.clone(),
            name,
            vehicles: Vec::new(),
            grid,
        });
        Some(new)
    }

    pub fn rename(&mut self, id: &str, name: &str) {
        let name = first(name, MAX_NAME);
        match self.presets.presets.iter_mut().find(|p| p.id == id) {
            Some(p) => p.name = name,
            None => self.presets.main_name = name,
        }
    }

    pub fn delete_preset(&mut self, id: &str) {
        self.presets.presets.retain(|p| p.id != id);
    }

    /// Ticking a type takes it off any other preset; Main is never ticked.
    pub fn set_vehicle(&mut self, id: &str, class: VehicleClass, on: bool) {
        if id == MAIN {
            return;
        }
        for p in &mut self.presets.presets {
            p.vehicles.retain(|c| *c != class);
            if p.id == id && on {
                p.vehicles.push(class);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_copy_keeps_to_the_preset_chosen_for_it() {
        let mut s = Settings::default();
        let id = s.add_preset(MAIN).unwrap();
        let presets = s.presets();
        assert_eq!(chosen("a", presets), None, "by the vehicle's type");
        SHOWN.at("a").set(&id);
        SHOWN.at("b").set(&MAIN.into());
        SHOWN.at("c").set(&"deleted".into());
        assert_eq!(["a", "b", "c"].map(|c| chosen(c, presets)), [Some(id), Some(MAIN.into()), None]);
    }

    #[test]
    fn a_deleted_control_leaves_every_preset() {
        let mut s = Settings::default();
        let tile = |control: &str| GridTile {
            control: Some(control.into()),
            ..s.main.tiles[0].clone()
        };
        let (gone, other) = (tile("gone"), tile("other"));
        s.main.tiles.extend([gone, other]);
        let preset = s.add_preset(MAIN).unwrap();
        assert!(s.has_control("gone") && s.has_control("other"));
        s.remove_control("gone");
        assert!(!s.has_control("gone") && s.has_control("other"));
        assert_eq!(s.grid(&preset).tiles.len(), Grid::default().tiles.len() + 1);
    }

    /// As the React app's: its keys are saved with it.
    #[test]
    fn the_default_is_the_apps() {
        let g = Grid::default();
        assert_eq!((g.cols, g.rows, g.locked), (4, 14, false));
        let of = |t: &GridTile| {
            let kind = serde_json::to_value(t.kind).unwrap();
            let kind = kind.as_str().unwrap();
            assert_eq!(t.key, format!("{kind}-{}-{}", t.x, t.y));
            let mut s = format!("{kind} {},{} {}x{}", t.x, t.y, t.w, t.h);
            for more in [&t.text, &t.mode].into_iter().flatten() {
                s += &format!(" {more}");
            }
            if let Some(info) = t.info {
                s += &format!(" +{}", serde_json::to_value(info).unwrap().as_str().unwrap());
            }
            s
        };
        let expected = [
            "heading 0,0 1x1 Arming",
            "reboot 1,0 1x1",
            "arm 0,1 1x1",
            "force 1,1 1x1",
            "armedState 2,1 1x1",
            "safety 3,1 1x1",
            "doAction 0,2 4x1",
            "heading 0,3 4x1 Mission +mission",
            "wpPick 0,4 2x1",
            "restartMission 2,4 1x1",
            "wpPrev 0,5 2x1",
            "wpNext 2,5 2x1",
            "heading 0,6 4x1 Flight mode +mode",
            "modeSelect 0,7 2x1",
            "mode 0,8 1x1 quick:0",
            "mode 1,8 1x1 quick:1",
            "mode 2,8 1x1 quick:2",
            "mode 3,8 1x1 quick:3",
            "mode 0,9 1x1 quick:4",
            "mode 1,9 1x1 quick:5",
            "mode 2,9 1x1 quick:6",
            "heading 0,10 4x1 Speed, altitude & loiter radius",
            "speed 0,11 4x1",
            "altitude 0,12 4x1",
            "loiter 0,13 4x1",
        ];
        assert_eq!(g.tiles.iter().map(of).collect::<Vec<_>>(), expected);
        let mut alone = Grid {
            tiles: Vec::new(),
            ..g.clone()
        };
        for t in g.tiles {
            assert!(alone.fits(t.cells(), ""), "{}", t.key);
            alone.tiles.push(t);
        }
    }

    #[test]
    fn anything_saved_gives_a_usable_grid() {
        for v in [json!(null), json!(7), json!({"tiles": 3}), json!([1])] {
            assert_eq!(Grid::clean(&v), Grid::default());
        }
        let g = Grid::clean(&json!({"cols": 99, "rows": 0, "locked": 1, "tiles": [
            {"key": "a", "type": "arm", "x": 0, "y": 0, "w": 2, "h": 1, "color": "red"},
            {"key": "b", "type": "force", "x": 1, "y": 0, "w": 1, "h": 1},
            {"key": "a", "type": "joystick", "x": 2.2, "y": 0},
            {"key": "c", "type": "control", "control": "my 1", "x": 3, "y": 0, "w": 0, "h": null},
            {"key": "d", "type": "reboot", "x": 11, "y": 0, "w": 2, "h": 1},
            {"key": "e", "type": "reboot", "x": -1, "y": 3, "w": 1, "h": 1},
            {"key": "f", "type": "warp", "x": 5, "y": 5, "w": 1, "h": 1},
            {"key": "g", "type": "reboot", "x": 5, "y": 5, "w": 1, "h": 1, "color": "#C084FC", "info": "x"},
            null,
        ]}));
        assert_eq!((g.cols, g.rows, g.locked), (12, 14, false));
        let kinds: Vec<_> = g.tiles.iter().map(|t| t.kind).collect();
        assert_eq!(kinds, [Kind::Arm, Kind::Joystick, Kind::Control, Kind::Reboot]);
        assert!(g.tiles[0].color.is_none() && g.tiles[1].key != "a");
        assert_eq!(g.tiles[2].control.as_deref(), Some("my 1"), "kept for when it can be shown");
        assert_eq!(g.tiles[3].color.as_deref(), Some("#c084fc"));
        assert_eq!(Grid::clean(&serde_json::to_value(&g).unwrap()), g);
    }

    #[test]
    fn a_new_tile_goes_on_free_cells() {
        let mut g = Grid {
            cols: 3,
            rows: 2,
            locked: false,
            tiles: Vec::new(),
        };
        let at = |x, y, w, h| Cells { x, y, w, h };
        g.tiles.push(GridTile::new("a".into(), Kind::Arm, at(1, 0, 1, 1)));
        assert_eq!(g.free_spot(2, 1), Some(at(0, 1, 2, 1)));
        assert_eq!(g.free_spot(1, 2), Some(at(0, 0, 1, 2)));
        assert_eq!(g.free_spot(3, 2), None);
        assert_eq!(g.drop_spot(4, 1, 2, 1), (at(0, 1, 3, 1), true));
        assert_eq!(g.drop_spot(4, 1, 2, 0), (at(2, 0, 1, 1), true), "only that cell is free");
        assert_eq!(g.drop_spot(4, 1, 1, 0), (at(0, 0, 3, 1), false));
        assert!(g.fits(at(0, 0, 2, 1), "a") && !g.fits(at(0, 0, 2, 1), "") && !g.fits(at(2, 0, 2, 1), ""));
    }

    #[test]
    fn a_vehicle_type_has_one_preset() {
        let mut s = Settings::default();
        assert_eq!(s.preset_for(VehicleClass::Copter), MAIN);
        let a = s.add_preset(MAIN).unwrap();
        let b = s.add_preset(&a).unwrap();
        assert_eq!((s.name(&a), s.name(&b)), ("Preset 2", "Preset 3"));
        s.set_vehicle(&a, VehicleClass::Copter, true);
        s.set_vehicle(&b, VehicleClass::Copter, true);
        s.set_vehicle(MAIN, VehicleClass::Copter, true);
        assert_eq!(s.preset_for(VehicleClass::Copter), b);
        assert!(s.vehicles_of(&a).is_empty() && s.vehicles_of(MAIN).len() == 6);
        s.grid_mut(&b).tiles.clear();
        s.lock(true);
        s.rename(MAIN, "Everything else");
        let grid: Grid = serde_json::from_str(&serde_json::to_string(&s.main).unwrap()).unwrap();
        let presets: Presets = serde_json::from_str(&serde_json::to_string(&s.presets).unwrap()).unwrap();
        assert_eq!(Settings { main: grid, presets }, s);
        s.delete_preset(&b);
        assert_eq!(s.preset_for(VehicleClass::Copter), MAIN);
        while s.add_preset(MAIN).is_some() {}
        assert_eq!(s.presets().len(), MAX_PRESETS);
    }

    #[test]
    fn saved_presets_are_cleaned() {
        let presets = serde_json::from_value(json!({"mainName": " ", "presets": [
            {"id": "a", "vehicles": ["copter", "airship", "heli"], "grid": {"cols": 1, "rows": 1, "locked": true, "tiles": []}},
            {"id": "a", "vehicles": ["sub"]},
            {"id": "main", "vehicles": ["sub"]},
            {"id": "b", "name": "B", "vehicles": ["copter", "rover"]},
            5,
        ]}))
        .unwrap();
        let s = Settings {
            main: Grid::default(),
            presets,
        };
        assert_eq!((s.name(MAIN), s.name("a"), s.name("b")), ("Main", "Preset", "B"));
        assert_eq!(s.vehicles_of("a"), [VehicleClass::Copter, VehicleClass::Heli]);
        assert_eq!(s.vehicles_of("b"), [VehicleClass::Rover]);
        assert!(!s.grid("a").locked && s.grid("a").tiles.is_empty());
        assert_eq!(*s.grid("b"), Grid::default());
        assert_eq!(s.presets().len(), 2);
    }
}
