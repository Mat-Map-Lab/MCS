//! A plugin's manifest: `mcs-plugin.json` in its folder. What it is, what to run (the program and
//! its arguments, with `{placeholders}` MCS fills in), what MCS gives it, the settings the user
//! can change in SETTINGS > Plugins, and how it is seen (`ui`).
//!
//! ```json
//! {
//!   "protocol": 2,
//!   "id": "antenna-los",
//!   "name": "Antenna LOS",
//!   "exe": "dist/AntennaLOS.exe",
//!   "args": ["{mission}", "-o", "{run}/out.json", "--srtm-dir", "{terrainDir}", "--gcs-agl", "{gcsAgl}"],
//!   "inputs": ["mission", "terrain"],
//!   "ui": { "type": "panel" },
//!   "result": "out.json",
//!   "params": [{ "id": "gcsAgl", "label": "Antenna height", "type": "number", "quantity": "alt", "default": 1.5 }]
//! }
//! ```
//!
//! Placeholders: `{mission}` (the PLAN mission as a `.waypoints` file; needs the `mission`
//! input), `{terrainDir}` (MCS's SRTM folder; needs `terrain`), `{run}` (the run folder, where the
//! result goes), `{job}` (`job.json` in it: everything above as JSON), `{plugin}` (the plugin's
//! folder), and each param by its id. Numbers are SI (m, m/s). An argument that is exactly one
//! placeholder is left out when its value is empty or a flag that is off; a flag that is on
//! becomes its `arg`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The manifest's file name in a plugin folder.
pub const MANIFEST_FILE: &str = "mcs-plugin.json";
/// The manifest format this MCS understands.
pub const PROTOCOL: u32 = 2;

/// Placeholders MCS fills in (params can't use these ids).
const BUILTIN: [&str; 5] = ["mission", "terrainDir", "run", "job", "plugin"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginManifest {
    /// Manifest format version ([`PROTOCOL`]).
    pub protocol: u32,
    /// Unique, lowercase letters, digits and `-` (also its folder under plugin-runs\).
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// The program, relative to the plugin folder (or absolute).
    pub exe: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// What MCS prepares for it.
    #[serde(default)]
    pub inputs: Vec<PluginInput>,
    /// Terrain is fetched this far around the mission, m.
    #[serde(default = "default_margin")]
    pub terrain_margin_m: f64,
    /// A run taking longer is stopped, s (1-3600).
    #[serde(default = "default_timeout")]
    pub timeout_s: u32,
    /// How the user sees it; None: only on SETTINGS > Plugins and on the maps.
    #[serde(default)]
    pub ui: Option<PluginUi>,
    /// The file a run writes for the user, relative to the run folder: a view (`.json`, `crate::view`)
    /// for a panel, a page (`.html`) for the browser.
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub params: Vec<PluginParam>,
    /// Also (or only) a service: the same program kept running beside MCS, talking to it in JSON
    /// lines on stdin / stdout (`crate::service`).
    #[serde(default)]
    pub service: Option<PluginService>,
    /// What it may get from or do in MCS; each one the user grants (SYSTEM > Plugins).
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
}

/// How a plugin is seen: its author's choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum PluginUi {
    /// In a Plugin panel, drawn by MCS from the views its service sends (`crate::view`).
    Panel {},
    /// A window its service opens itself, with any toolkit; MCS asks for it with `show`.
    Window {},
    /// Pages in the user's browser, served by MCS on this PC only (`crate::pages`).
    Browser {
        /// Relative to the plugin's folder; what is in its folder is served with it.
        #[serde(default)]
        page: Option<String>,
    },
}

/// How MCS starts a plugin's service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginService {
    /// Its arguments: `{plugin}`, `{job}`-less placeholders and params, as for a run.
    #[serde(default)]
    pub args: Vec<String>,
}

/// Something a plugin may get from or do in MCS, granted by the user. A plugin asking for what it
/// wasn't granted is refused (and told so).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginPermission {
    /// The vehicles' telemetry (position, attitude, speeds, battery, mode…), at most 10 times a second.
    Telemetry,
    /// The PLAN mission as it is edited (unsaved edits included).
    Mission,
    /// Draw on the maps: shapes (GeoJSON) and markers the user can drag.
    Map,
    /// Send vehicle commands (mode, RTL, waypoint, servo / relay, parameter, arm / disarm, read or
    /// write the mission, any COMMAND_LONG). Each asks the user first unless they let this plugin
    /// send without asking; arm / disarm always ask.
    Command,
}

impl PluginPermission {
    pub const ALL: [PluginPermission; 4] = [
        PluginPermission::Telemetry,
        PluginPermission::Mission,
        PluginPermission::Map,
        PluginPermission::Command,
    ];
}

fn default_margin() -> f64 {
    3000.0
}
fn default_timeout() -> u32 {
    300
}

/// What MCS prepares for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginInput {
    /// The PLAN mission (unsaved edits included) as `mission.waypoints`.
    Mission,
    /// SRTM terrain around the mission, downloaded first while the maps are online.
    Terrain,
}

/// A setting the user changes in SYSTEM > Plugins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginParam {
    /// Letters, digits, `_`; used as `{id}` in args.
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub help: String,
    #[serde(rename = "type")]
    pub kind: PluginParamType,
    pub default: PluginParamValue,
    /// A number's quantity: shown in the user's units, always given to the plugin in SI.
    #[serde(default)]
    pub quantity: Option<PluginQuantity>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    /// A choice's options.
    #[serde(default)]
    pub choices: Vec<PluginChoice>,
    /// A flag's argument when it is on (e.g. `--allow-missing-terrain`).
    #[serde(default)]
    pub arg: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginParamType {
    Number,
    Text,
    Choice,
    Flag,
}

/// The same quantities as the UI's units (src/core/units.ts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginQuantity {
    /// Altitudes and heights, m.
    Alt,
    /// Ground distances, m.
    Dist,
    /// Short lengths, m.
    Short,
    /// Horizontal speeds, m/s.
    Speed,
    /// Vertical speeds, m/s.
    Vspeed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginChoice {
    pub value: String,
    pub label: String,
}

/// A param's value: a number (SI), a flag, or text (also a choice's value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PluginParamValue {
    Number(f64),
    Flag(bool),
    Text(String),
}

impl PluginParamValue {
    fn as_arg(&self) -> String {
        match self {
            Self::Number(n) => n.to_string(),
            Self::Flag(b) => b.to_string(),
            Self::Text(s) => s.clone(),
        }
    }
}

/// Reads and checks the manifest in `dir`.
pub fn read(dir: &Path) -> Result<PluginManifest, String> {
    let path = dir.join(MANIFEST_FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("no {MANIFEST_FILE} in {}", dir.display()),
        _ => format!("{}: {e}", path.display()),
    })?;
    parse(&text)
}

fn parse(text: &str) -> Result<PluginManifest, String> {
    let wrong = |e: serde_json::Error| format!("{MANIFEST_FILE}: {e}");
    let v: serde_json::Value = serde_json::from_str(text).map_err(wrong)?;
    // Before the rest: another protocol has other fields.
    if let Some(p) = v.get("protocol").and_then(serde_json::Value::as_u64) {
        check_protocol(p)?;
    }
    let m: PluginManifest = serde_json::from_value(v).map_err(wrong)?;
    m.validate()?;
    Ok(m)
}

fn check_protocol(p: u64) -> Result<(), String> {
    let now = u64::from(PROTOCOL);
    match p {
        _ if p == now => Ok(()),
        _ if p > now => Err(format!("made for plugin protocol {p}, this MCS has {now}: it needs a newer MCS")),
        _ => Err(format!(
            "made for plugin protocol {p}, this MCS has {now}: its author has to update it (docs/plugins.md, \"Moving from protocol 1\")"
        )),
    }
}

fn is_id(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_param_id(s: &str) -> bool {
    (1..=40).contains(&s.len()) && s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A relative path that stays inside its folder.
fn is_inside(p: &str) -> bool {
    !p.is_empty() && !p.contains(':') && !p.starts_with(['/', '\\']) && p.split(['/', '\\']).all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The `{name}`s in an argument.
fn placeholders(arg: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = arg;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) if is_param_id(&after[..end]) => {
                out.push(&after[..end]);
                rest = &after[end + 1..];
            }
            _ => rest = after,
        }
    }
    out
}

impl PluginManifest {
    /// The program: an absolute path as it is, else relative to the plugin's folder, where `/` and
    /// `\` both separate (one style of separator in the path MCS shows and runs).
    pub fn exe_path(&self, dir: &Path) -> PathBuf {
        if Path::new(&self.exe).is_absolute() {
            return PathBuf::from(&self.exe);
        }
        self.exe
            .split(['/', '\\'])
            .filter(|p| !p.is_empty())
            .fold(dir.to_path_buf(), |path, part| path.join(part))
    }

    /// The program to run: [`Self::exe_path`] when that file exists (a program in the plugin's
    /// folder always wins); else, for a bare name such as `python`, `node` or `pwsh`, the first
    /// match on PATH (an interpreter running the plugin's script).
    pub fn find_exe(&self, dir: &Path) -> Result<PathBuf, String> {
        let in_folder = self.exe_path(dir);
        if in_folder.is_file() {
            return Ok(in_folder);
        }
        if !is_bare_name(&self.exe) {
            return Err(format!("its program is missing: {}", in_folder.display()));
        }
        // `los` finds `los.exe` in the folder, as Windows would, before PATH.
        let with_exe = dir.join(format!("{}.exe", self.exe));
        if Path::new(&self.exe).extension().is_none() && with_exe.is_file() {
            return Ok(with_exe);
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        on_path(&self.exe, &path).ok_or_else(|| match Path::new(&self.exe).extension() {
            Some(_) => format!("its program is missing: {} (not on PATH either)", in_folder.display()),
            None if on_path_any(&self.exe, &path).is_some_and(|p| is_store_shortcut(&p)) => {
                format!("{} isn't installed: only the Microsoft Store shortcut to install it was found", self.exe)
            }
            None => format!("{} isn't installed (not in the plugin's folder or on PATH)", self.exe),
        })
    }
}

/// A program name with no folder (`python`, `node.exe`): looked up on PATH if it isn't in the
/// plugin's folder.
fn is_bare_name(exe: &str) -> bool {
    !exe.is_empty() && !exe.contains(['/', '\\', ':'])
}

/// `name` (or `name.exe`) in the first folder of `path` that has it, passing over the Microsoft
/// Store's "install Python" shortcut ([`is_store_shortcut`]): a real Python later on PATH is used.
pub(crate) fn on_path(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    candidates(name, path).find(|p| !is_store_shortcut(p))
}

fn on_path_any(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    candidates(name, path).next()
}

fn candidates<'a>(name: &str, path: &'a std::ffi::OsStr) -> impl Iterator<Item = PathBuf> + 'a {
    let names: Vec<String> = if Path::new(name).extension().is_some() || cfg!(not(windows)) {
        vec![name.to_string()]
    } else {
        vec![format!("{name}.exe"), format!("{name}.com")]
    };
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .flat_map(move |d| names.iter().map(|n| d.join(n)).collect::<Vec<_>>())
        .filter(|p| p.is_file())
}

/// Windows' `python` / `python3` in `WindowsApps` when Python isn't installed: a shortcut that
/// only offers to install it (exit code 9009). Python from the Store has its package folder there.
fn is_store_shortcut(p: &Path) -> bool {
    let Some(dir) = p.parent().filter(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("WindowsApps"))) else {
        return false;
    };
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if stem != "python" && stem != "python3" {
        return false;
    }
    let installed = std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("PythonSoftwareFoundation.Python"))
    });
    !installed
}

/// Why a plugin's program ended with this exit code, when it says more than the number: the
/// Microsoft Store's `python` shortcut, run when Python isn't installed, exits 9009.
pub fn explain_exit(exe: &Path, code: Option<i32>) -> Option<String> {
    let store = exe.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"));
    let name = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    (store && code == Some(9009)).then(|| format!("{name} isn't installed: only the Microsoft Store shortcut to install it was found"))
}

impl PluginManifest {
    pub fn validate(&self) -> Result<(), String> {
        check_protocol(self.protocol.into())?;
        if !is_id(&self.id) {
            return Err(format!("id \"{}\": use 1-40 lowercase letters, digits and -", self.id));
        }
        if self.name.trim().is_empty() {
            return Err("name is empty".into());
        }
        if self.exe.trim().is_empty() {
            return Err("exe is empty".into());
        }
        if !(1..=3600).contains(&self.timeout_s) {
            return Err(format!("timeoutS {}: use 1-3600", self.timeout_s));
        }
        if !(0.0..=100_000.0).contains(&self.terrain_margin_m) {
            return Err(format!("terrainMarginM {}: use 0-100000", self.terrain_margin_m));
        }
        self.check_ui()?;
        let mut seen = Vec::new();
        for p in &self.params {
            p.validate()?;
            if BUILTIN.contains(&p.id.as_str()) || seen.contains(&p.id.as_str()) {
                return Err(format!("param id \"{}\" is used twice or by MCS", p.id));
            }
            seen.push(&p.id);
        }
        for arg in &self.args {
            for name in placeholders(arg) {
                let ok = match name {
                    "mission" => self.inputs.contains(&PluginInput::Mission),
                    "terrainDir" => self.inputs.contains(&PluginInput::Terrain),
                    "run" | "job" | "plugin" => true,
                    _ => seen.contains(&name),
                };
                if !ok {
                    return Err(match name {
                        "mission" | "terrainDir" => format!(
                            "{{{name}}} in args needs \"{}\" in inputs",
                            if name == "mission" { "mission" } else { "terrain" }
                        ),
                        _ => format!("{{{name}}} in args is not a param or one of {{mission}}, {{terrainDir}}, {{run}}, {{job}}, {{plugin}}"),
                    });
                }
            }
        }
        // A service gets the mission, telemetry… as messages, not files: only {plugin} and params.
        for arg in self.service.iter().flat_map(|s| &s.args) {
            for name in placeholders(arg) {
                if name != "plugin" && !seen.contains(&name) {
                    return Err(format!("{{{name}}} in service args is not a param or {{plugin}}"));
                }
            }
        }
        let mut perms = self.permissions.clone();
        perms.sort();
        perms.dedup();
        if perms.len() != self.permissions.len() {
            return Err("a permission is listed twice".into());
        }
        Ok(())
    }

    /// Whether "Run now" does anything: one that is only a service has no arguments for a run.
    pub fn has_run(&self) -> bool {
        self.service.is_none() || !self.args.is_empty() || self.result.is_some()
    }

    fn check_ui(&self) -> Result<(), String> {
        let (service, result) = (self.service.is_some(), self.result.as_deref());
        if let Some(r) = result.filter(|r| !is_inside(r)) {
            return Err(format!("result \"{r}\": a file inside the run folder, e.g. out.json"));
        }
        let ends = |s: &str, with: &str| s.to_ascii_lowercase().ends_with(with);
        match &self.ui {
            None if result.is_some() => Err("a result needs ui, to say where it is shown".into()),
            None => Ok(()),
            Some(PluginUi::Panel {}) if !service && result.is_none() => Err("a panel needs a service that sends its view, or a result".into()),
            Some(PluginUi::Panel {}) if result.is_some_and(|r| !ends(r, ".json")) => Err("a panel's result is a view: a .json file".into()),
            Some(PluginUi::Window {}) if !service => Err("a window needs a service, which opens it".into()),
            Some(PluginUi::Window {}) if result.is_some() => Err("MCS can't show a result in the plugin's own window".into()),
            Some(PluginUi::Browser { page }) => {
                if let Some(p) = page.as_ref().filter(|p| !is_inside(p) || !ends(p, ".html")) {
                    return Err(format!("page \"{p}\": an .html file inside the plugin's folder, e.g. web/page.html"));
                }
                match (page, result) {
                    (None, None) => Err("ui browser needs a page or a result".into()),
                    (_, Some(r)) if !ends(r, ".html") => Err("a result for the browser is an .html file".into()),
                    // Its folder is served: a page beside the manifest would take the whole plugin along.
                    (Some(p), _) if !p.contains(['/', '\\']) => Err(format!(
                        "page \"{p}\": put it in a folder of its own, e.g. web/{p}: all of that folder is served"
                    )),
                    _ => Ok(()),
                }
            }
            Some(_) => Ok(()),
        }
    }

    /// The service's arguments with the placeholders filled in (`None`: not a service).
    pub fn service_args(&self, plugin_dir: &str, values: &BTreeMap<String, PluginParamValue>) -> Option<Vec<String>> {
        let service = self.service.as_ref()?;
        let builtin = BTreeMap::from([("plugin", plugin_dir.to_string())]);
        Some(self.expand(&service.args, &builtin, values))
    }

    /// The param values to use: defaults, replaced by the `saved` ones that still fit.
    pub fn values(&self, saved: &BTreeMap<String, PluginParamValue>) -> BTreeMap<String, PluginParamValue> {
        self.params
            .iter()
            .map(|p| {
                let v = saved.get(&p.id).filter(|v| p.accepts(v)).cloned().unwrap_or_else(|| p.default.clone());
                (p.id.clone(), v)
            })
            .collect()
    }

    /// The program's arguments with the placeholders filled in.
    pub fn expand_args(&self, builtin: &BTreeMap<&str, String>, values: &BTreeMap<String, PluginParamValue>) -> Vec<String> {
        self.expand(&self.args, builtin, values)
    }

    fn expand(&self, args: &[String], builtin: &BTreeMap<&str, String>, values: &BTreeMap<String, PluginParamValue>) -> Vec<String> {
        let lookup = |name: &str| -> Option<String> {
            if let Some(v) = builtin.get(name) {
                return Some(v.clone());
            }
            let p = self.params.iter().find(|p| p.id == name)?;
            match values.get(name) {
                Some(PluginParamValue::Flag(true)) => p.arg.clone(),
                Some(PluginParamValue::Flag(false)) => Some(String::new()),
                Some(v) => Some(v.as_arg()),
                None => None,
            }
        };
        let mut out = Vec::new();
        for arg in args {
            let names = placeholders(arg);
            if names.len() == 1 && arg == &format!("{{{}}}", names[0]) {
                match lookup(names[0]) {
                    Some(v) if !v.is_empty() => out.push(v),
                    _ => {}
                }
                continue;
            }
            let mut s = arg.clone();
            for name in names {
                s = s.replace(&format!("{{{name}}}"), &lookup(name).unwrap_or_default());
            }
            out.push(s);
        }
        out
    }
}

impl PluginParam {
    fn validate(&self) -> Result<(), String> {
        let id = &self.id;
        if !is_param_id(id) {
            return Err(format!("param id \"{id}\": letters, digits and _, starting with a letter"));
        }
        if self.label.trim().is_empty() {
            return Err(format!("param {id}: label is empty"));
        }
        let wrong = |what: &str| Err(format!("param {id}: {what}"));
        match self.kind {
            PluginParamType::Number => {
                if !matches!(self.default, PluginParamValue::Number(_)) {
                    return wrong("a number's default must be a number");
                }
                if let (Some(lo), Some(hi)) = (self.min, self.max) {
                    if lo > hi {
                        return wrong("min is above max");
                    }
                }
                if !self.accepts(&self.default) {
                    return wrong("default is outside min / max");
                }
            }
            PluginParamType::Text => {
                if !matches!(self.default, PluginParamValue::Text(_)) {
                    return wrong("a text's default must be text");
                }
            }
            PluginParamType::Choice => {
                if self.choices.is_empty() {
                    return wrong("a choice needs choices");
                }
                if !self.accepts(&self.default) {
                    return wrong("default is not one of the choices");
                }
            }
            PluginParamType::Flag => {
                if !matches!(self.default, PluginParamValue::Flag(_)) {
                    return wrong("a flag's default must be true or false");
                }
                if self.arg.as_deref().is_none_or(|a| a.trim().is_empty()) {
                    return wrong("a flag needs arg (its argument when on)");
                }
            }
        }
        if self.quantity.is_some() && self.kind != PluginParamType::Number {
            return wrong("only a number has a quantity");
        }
        Ok(())
    }

    /// Whether `v` is a valid value for this param.
    pub fn accepts(&self, v: &PluginParamValue) -> bool {
        match (self.kind, v) {
            (PluginParamType::Number, PluginParamValue::Number(n)) => n.is_finite() && self.min.is_none_or(|lo| *n >= lo) && self.max.is_none_or(|hi| *n <= hi),
            (PluginParamType::Text, PluginParamValue::Text(_)) => true,
            (PluginParamType::Choice, PluginParamValue::Text(s)) => self.choices.iter().any(|c| &c.value == s),
            (PluginParamType::Flag, PluginParamValue::Flag(_)) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(json: &str) -> Result<PluginManifest, String> {
        parse(json)
    }

    const GOOD: &str = r#"{
        "protocol": 2, "id": "antenna-los", "name": "Antenna LOS", "exe": "dist/AntennaLOS.exe",
        "args": ["{mission}", "-o", "{run}/out.html", "--srtm-dir", "{terrainDir}", "--gcs-agl", "{gcsAgl}",
                 "{allowMissing}", "--crit={crit}", "{note}"],
        "inputs": ["mission", "terrain"], "ui": { "type": "panel" }, "result": "out.json",
        "params": [
            { "id": "gcsAgl", "label": "Antenna height", "type": "number", "quantity": "alt", "default": 1.5, "min": 0, "max": 100 },
            { "id": "allowMissing", "label": "Ocean as sea level", "type": "flag", "default": false, "arg": "--allow-missing-terrain" },
            { "id": "crit", "label": "Criterion", "type": "choice", "default": "geo",
              "choices": [{ "value": "geo", "label": "Geometric" }, { "value": "f2400", "label": "2.4 GHz" }] },
            { "id": "note", "label": "Note", "type": "text", "default": "" }
        ]
    }"#;

    #[test]
    fn a_good_manifest_reads_with_defaults() {
        let m = manifest(GOOD).unwrap();
        assert_eq!(m.timeout_s, 300);
        assert_eq!(m.terrain_margin_m, 3000.0);
        assert_eq!(m.params[0].quantity, Some(PluginQuantity::Alt));
        let dir = Path::new("plugins").join("los");
        assert_eq!(m.exe_path(&dir), dir.join("dist").join("AntennaLOS.exe"));
        #[cfg(windows)]
        {
            let abs = PluginManifest {
                exe: r"C:\Windows\system32\cmd.exe".into(),
                ..m
            };
            assert_eq!(abs.exe_path(&dir), PathBuf::from(r"C:\Windows\system32\cmd.exe"));
        }
    }

    #[test]
    fn a_program_in_the_plugin_folder_wins_else_a_bare_name_is_found_on_path() {
        let root = std::env::temp_dir().join(format!("mcs-plugin-exe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (plugin, bin) = (root.join("plugin"), root.join("bin"));
        std::fs::create_dir_all(plugin.join("dist")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let exe = if cfg!(windows) { "tool.exe" } else { "tool" };
        std::fs::write(bin.join(exe), b"").unwrap();
        let m = |exe: &str| PluginManifest {
            exe: exe.into(),
            ..manifest(GOOD).unwrap()
        };

        // On PATH (a PATH of our own: the real one varies by PC).
        let path = std::env::join_paths([Path::new("relative"), &bin]).unwrap();
        assert_eq!(on_path("tool", &path), Some(bin.join(exe)));
        assert_eq!(on_path("nothing-here", &path), None);

        // The plugin's own program, even when one of the same name is on PATH.
        std::fs::write(plugin.join(exe), b"").unwrap();
        assert_eq!(m("tool").find_exe(&plugin).unwrap(), plugin.join(exe));
        std::fs::write(plugin.join("dist").join("los.exe"), b"").unwrap();
        assert_eq!(m("dist/los.exe").find_exe(&plugin).unwrap(), plugin.join("dist").join("los.exe"));

        // A path into the folder is never looked up on PATH; a missing bare name says so.
        assert!(m("dist/missing.exe").find_exe(&plugin).unwrap_err().starts_with("its program is missing"));
        assert_eq!(
            m("no-such-interpreter-x").find_exe(&plugin).unwrap_err(),
            "no-such-interpreter-x isn't installed (not in the plugin's folder or on PATH)"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_store_python_shortcut_is_passed_over_for_a_real_python() {
        let root = std::env::temp_dir().join(format!("mcs-plugin-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (store, real) = (root.join("WindowsApps"), root.join("Python312"));
        std::fs::create_dir_all(&store).unwrap();
        std::fs::create_dir_all(&real).unwrap();
        let exe = if cfg!(windows) { "python.exe" } else { "python" };
        std::fs::write(store.join(exe), b"").unwrap();
        let only_store = std::env::join_paths([&store]).unwrap();
        assert_eq!(on_path("python", &only_store), None, "the shortcut isn't Python");
        assert_eq!(on_path_any("python", &only_store), Some(store.join(exe)));

        std::fs::write(real.join(exe), b"").unwrap();
        let both = std::env::join_paths([&store, &real]).unwrap();
        assert_eq!(on_path("python", &both), Some(real.join(exe)), "a real Python later on PATH");

        // Python installed from the Store: its alias is the real thing.
        std::fs::create_dir_all(store.join("PythonSoftwareFoundation.Python.3.12_qbz5n2kfra8p0")).unwrap();
        assert_eq!(on_path("python", &both), Some(store.join(exe)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(windows)] // the Microsoft Store shortcut is Windows only
    fn the_store_python_shortcut_is_explained() {
        let store = Path::new(r"C:\Users\u\AppData\Local\Microsoft\WindowsApps\python.exe");
        assert_eq!(
            explain_exit(store, Some(9009)).unwrap(),
            "python isn't installed: only the Microsoft Store shortcut to install it was found"
        );
        assert_eq!(explain_exit(store, Some(1)), None);
        assert_eq!(explain_exit(Path::new(r"C:\Python312\python.exe"), Some(9009)), None);
    }

    #[test]
    fn args_are_filled_in() {
        let m = manifest(GOOD).unwrap();
        let builtin: BTreeMap<&str, String> = [
            ("mission", r"C:\r\mission.waypoints".into()),
            ("run", r"C:\r".into()),
            ("terrainDir", r"C:\srtm".into()),
        ]
        .into();
        let mut saved = BTreeMap::new();
        let values = m.values(&saved);
        assert_eq!(
            m.expand_args(&builtin, &values),
            [
                r"C:\r\mission.waypoints",
                "-o",
                r"C:\r/out.html",
                "--srtm-dir",
                r"C:\srtm",
                "--gcs-agl",
                "1.5",
                "--crit=geo"
            ]
        );
        saved.insert("gcsAgl".into(), PluginParamValue::Number(10.0));
        saved.insert("allowMissing".into(), PluginParamValue::Flag(true));
        saved.insert("crit".into(), PluginParamValue::Text("f2400".into()));
        saved.insert("note".into(), PluginParamValue::Text("hi there".into()));
        let args = m.expand_args(&builtin, &m.values(&saved));
        assert_eq!(&args[6..], ["10", "--allow-missing-terrain", "--crit=f2400", "hi there"]);
    }

    #[test]
    fn saved_values_that_no_longer_fit_fall_back_to_defaults() {
        let m = manifest(GOOD).unwrap();
        let saved: BTreeMap<String, PluginParamValue> = [
            ("gcsAgl".into(), PluginParamValue::Number(500.0)),     // above max
            ("crit".into(), PluginParamValue::Text("gone".into())), // not a choice any more
            ("allowMissing".into(), PluginParamValue::Number(1.0)), // wrong type
            ("removed".into(), PluginParamValue::Flag(true)),       // no such param
        ]
        .into();
        let v = m.values(&saved);
        assert_eq!(v.len(), 4);
        assert_eq!(v["gcsAgl"], PluginParamValue::Number(1.5));
        assert_eq!(v["crit"], PluginParamValue::Text("geo".into()));
        assert_eq!(v["allowMissing"], PluginParamValue::Flag(false));
    }

    #[test]
    fn mistakes_are_named() {
        let with = |from: &str, to: &str| manifest(&GOOD.replacen(from, to, 1)).unwrap_err();
        assert!(with("\"protocol\": 2", "\"protocol\": 3").contains("newer MCS"));
        assert!(with("\"protocol\": 2", "\"protocol\": 1, \"page\": \"out.html\"").contains("Moving from protocol 1"));
        assert!(with("antenna-los", "Antenna LOS").contains("lowercase"));
        assert!(with("\"inputs\": [\"mission\", \"terrain\"]", "\"inputs\": [\"terrain\"]").contains("{mission} in args needs \"mission\""));
        assert!(with("{gcsAgl}", "{gcsAGL}").contains("{gcsAGL} in args is not a param"));
        assert!(with("\"result\": \"out.json\"", "\"result\": \"../x.json\"").contains("inside the run folder"));
        assert!(with("\"max\": 100", "\"max\": 1").contains("outside min / max"));
        assert!(with("\"default\": \"geo\"", "\"default\": \"x\"").contains("not one of the choices"));
        assert!(with(", \"arg\": \"--allow-missing-terrain\"", "").contains("needs arg"));
        assert!(with("\"id\": \"note\"", "\"id\": \"run\"").contains("used twice or by MCS"));
        assert!(with("\"exe\"", "\"exe2\": \"x\", \"exe\"").contains("unknown field"));
    }

    #[test]
    fn the_plugin_chooses_how_it_is_seen() {
        let with = |more: &str| manifest(&format!(r#"{{ "protocol": 2, "id": "a", "name": "A", "exe": "a", {more} }}"#));
        let service = r#""service": { "args": [] }"#;
        let ui = |s: &str| with(&format!("{service}, \"ui\": {s}")).map(|m| m.ui.unwrap());
        assert_eq!(with(service).unwrap().ui, None);
        assert_eq!(ui(r#"{ "type": "panel" }"#), Ok(PluginUi::Panel {}));
        assert_eq!(ui(r#"{ "type": "window" }"#), Ok(PluginUi::Window {}));
        assert_eq!(
            ui(r#"{ "type": "browser", "page": "web/a.html" }"#),
            Ok(PluginUi::Browser {
                page: Some("web/a.html".into())
            })
        );
        for (bad, why) in [
            (r#""ui": { "type": "panel" }"#, "needs a service"),
            (r#""ui": { "type": "window" }"#, "needs a service"),
            (r#""ui": { "type": "browser" }"#, "needs a page or a result"),
            (r#""ui": { "type": "browser", "page": "../a.html" }"#, "inside the plugin's folder"),
            (r#""ui": { "type": "browser", "page": "a.html" }"#, "folder of its own"),
            (r#""ui": { "type": "browser" }, "result": "a.json""#, ".html file"),
            (r#""ui": { "type": "panel" }, "result": "a.html""#, ".json file"),
            (r#""result": "a.json""#, "needs ui"),
            (r#""ui": { "type": "panel", "page": "web/a.html" }"#, "unknown field"),
            (r#""ui": { "type": "webview" }"#, "unknown variant"),
        ] {
            let e = with(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }
}
