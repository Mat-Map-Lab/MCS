//! The plugins MCS knows: folders the user added in SYSTEM > Plugins, and every folder with a
//! manifest in MCS's own plugins folder (installed ones). Each has on / off and the user's param
//! values, kept in `plugins.json` beside the plugins folder. Manifests are read fresh each time,
//! so a plugin being developed is picked up as it changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::manifest::{self, MANIFEST_FILE, PluginManifest, PluginParamValue, PluginPermission};

/// A plugin as SYSTEM > Plugins shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    /// Its folder (the key for changing it).
    pub dir: String,
    /// In MCS's plugins folder: it can be turned off, not removed from the list.
    pub installed: bool,
    pub enabled: bool,
    /// `None` when the manifest is missing or wrong (`error` says why).
    pub manifest: Option<PluginManifest>,
    pub error: Option<String>,
    /// Its program, found (`None` while there is an error).
    pub exe: Option<String>,
    /// Param values in use: the defaults where the user changed nothing.
    pub values: BTreeMap<String, PluginParamValue>,
    /// The permissions the user granted (only ones its manifest asks for).
    pub granted: Vec<PluginPermission>,
    /// Its service starts with MCS (after the first frame), not only when the user starts it.
    pub autostart: bool,
    /// Its vehicle commands go without asking the user each time (arm / disarm still ask)...
    pub send_without_asking: bool,
    /// ...also while the vehicle is armed (else they ask again while armed).
    pub send_without_asking_armed: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    plugins: Vec<StoredPlugin>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPlugin {
    dir: PathBuf,
    /// Added by the user (not found in the plugins folder).
    #[serde(default)]
    added: bool,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    values: BTreeMap<String, PluginParamValue>,
    #[serde(default)]
    granted: Vec<PluginPermission>,
    #[serde(default)]
    autostart: bool,
    #[serde(default)]
    send_without_asking: bool,
    #[serde(default)]
    send_without_asking_armed: bool,
}

pub struct Registry {
    /// `plugins.json`.
    file: PathBuf,
    /// Installed plugins, one folder each.
    plugins_dir: PathBuf,
    stored: Mutex<Stored>,
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    norm(a) == norm(b)
}

impl Registry {
    /// The list kept in `file`, plus the plugins in `plugins_dir`.
    pub fn open(file: PathBuf, plugins_dir: PathBuf) -> Self {
        let stored = match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                let keep = file.with_extension("json.unreadable");
                log::warn!("plugins: {} unreadable ({e}); kept as {}, starting empty", file.display(), keep.display());
                let _ = std::fs::rename(&file, &keep);
                Stored::default()
            }),
            Err(_) => Stored::default(),
        };
        Self {
            file,
            plugins_dir,
            stored: Mutex::new(stored),
        }
    }

    /// Every plugin: the user's (in the order added), then installed ones not already listed.
    pub fn list(&self) -> Vec<PluginInfo> {
        let stored = self.stored.lock().unwrap();
        let mut entries: Vec<(StoredPlugin, bool)> = Vec::new();
        for s in &stored.plugins {
            let installed = !s.added;
            if installed && !s.dir.join(MANIFEST_FILE).is_file() {
                continue; // an installed plugin that was taken away
            }
            entries.push((s.clone(), installed));
        }
        if let Ok(read) = std::fs::read_dir(&self.plugins_dir) {
            let mut found: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.join(MANIFEST_FILE).is_file()).collect();
            found.sort();
            for dir in found {
                if !entries.iter().any(|(s, _)| same_dir(&s.dir, &dir)) {
                    entries.push((StoredPlugin { dir, ..Default::default() }, true));
                }
            }
        }
        let mut seen_ids: Vec<(String, PathBuf)> = Vec::new();
        entries
            .into_iter()
            .map(|(s, installed)| {
                let mut info = PluginInfo {
                    dir: s.dir.display().to_string(),
                    installed,
                    enabled: s.enabled,
                    manifest: None,
                    error: None,
                    exe: None,
                    values: BTreeMap::new(),
                    granted: Vec::new(),
                    autostart: s.autostart,
                    send_without_asking: s.send_without_asking,
                    send_without_asking_armed: s.send_without_asking && s.send_without_asking_armed,
                };
                match manifest::read(&s.dir) {
                    Ok(m) => {
                        if let Some((_, other)) = seen_ids.iter().find(|(id, _)| *id == m.id) {
                            info.error = Some(format!("another plugin has the id \"{}\": {}", m.id, other.display()));
                        } else {
                            seen_ids.push((m.id.clone(), s.dir.clone()));
                            match m.find_exe(&s.dir) {
                                Ok(exe) => info.exe = Some(exe.display().to_string()),
                                Err(e) => info.error = Some(e),
                            }
                        }
                        info.values = m.values(&s.values);
                        info.granted = m.permissions.iter().copied().filter(|p| s.granted.contains(p)).collect();
                        info.manifest = Some(m);
                    }
                    Err(e) => info.error = Some(e),
                }
                info
            })
            .collect()
    }

    /// The enabled, working plugin with this id.
    pub fn find(&self, id: &str) -> Result<PluginInfo, String> {
        let info = self
            .list()
            .into_iter()
            // The first with this id: a later one with the same id is listed with an error.
            .find(|p| p.manifest.as_ref().is_some_and(|m| m.id == id))
            .ok_or_else(|| format!("no plugin \"{id}\" (SETTINGS > Plugins)"))?;
        if let Some(e) = &info.error {
            return Err(format!("{}: {e}", info.manifest.as_ref().map_or(id, |m| &m.name)));
        }
        if !info.enabled {
            return Err(format!("{} is turned off (SETTINGS > Plugins)", info.manifest.as_ref().map_or(id, |m| &m.name)));
        }
        Ok(info)
    }

    /// Add the plugin in `dir` (turned on: choosing its folder is the user's go-ahead).
    pub fn add(&self, dir: &Path) -> Result<PluginInfo, String> {
        let m = manifest::read(dir)?;
        {
            let mut stored = self.stored.lock().unwrap();
            if let Some(s) = stored.plugins.iter_mut().find(|s| same_dir(&s.dir, dir)) {
                s.enabled = true;
            } else {
                let added = !same_dir(dir.parent().unwrap_or(dir), &self.plugins_dir);
                stored.plugins.push(StoredPlugin {
                    dir: dir.to_path_buf(),
                    added,
                    enabled: true,
                    ..Default::default()
                });
            }
            self.save(&stored)?;
        }
        let info = self.list().into_iter().find(|p| same_dir(Path::new(&p.dir), dir)).expect("just added");
        log::info!("plugins: added {} ({})", m.name, dir.display());
        Ok(info)
    }

    /// Take a plugin the user added off the list (its folder stays as it is).
    pub fn remove(&self, dir: &Path) -> Result<(), String> {
        let mut stored = self.stored.lock().unwrap();
        let before = stored.plugins.len();
        stored.plugins.retain(|s| !(s.added && same_dir(&s.dir, dir)));
        if stored.plugins.len() == before {
            return Err(format!(
                "{} is not a plugin you added (installed plugins can only be turned off)",
                dir.display()
            ));
        }
        self.save(&stored)
    }

    pub fn set_enabled(&self, dir: &Path, enabled: bool) -> Result<(), String> {
        self.change(dir, |s| s.enabled = enabled)
    }

    /// Store the user's param values (only ones the manifest has, of the right kind).
    pub fn set_values(&self, dir: &Path, values: BTreeMap<String, PluginParamValue>) -> Result<(), String> {
        let m = manifest::read(dir)?;
        let bad: Vec<&str> = values
            .iter()
            .filter_map(|(k, v)| match m.params.iter().find(|p| &p.id == k) {
                Some(p) if p.accepts(v) => None,
                Some(p) => Some(p.label.as_str()),
                None => Some(k.as_str()),
            })
            .collect();
        if !bad.is_empty() {
            return Err(format!("{} doesn't take this value for: {}", m.name, bad.join(", ")));
        }
        self.change(dir, |s| s.values = values)
    }

    /// The permissions the user grants (ones the manifest doesn't ask for are refused).
    pub fn set_granted(&self, dir: &Path, granted: Vec<PluginPermission>) -> Result<(), String> {
        let m = manifest::read(dir)?;
        if let Some(p) = granted.iter().find(|p| !m.permissions.contains(p)) {
            return Err(format!("{} doesn't ask for {p:?}", m.name));
        }
        self.change(dir, |s| s.granted = granted)
    }

    pub fn set_autostart(&self, dir: &Path, autostart: bool) -> Result<(), String> {
        self.change(dir, |s| s.autostart = autostart)
    }

    /// Turning it off also turns off "while armed", so turning it on again never brings that back.
    pub fn set_send_without_asking(&self, dir: &Path, on: bool) -> Result<(), String> {
        self.change(dir, |s| {
            s.send_without_asking = on;
            s.send_without_asking_armed &= on;
        })
    }

    /// "Send without asking" also while armed (only with "send without asking" on).
    pub fn set_send_without_asking_armed(&self, dir: &Path, on: bool) -> Result<(), String> {
        self.change(dir, |s| s.send_without_asking_armed = on && s.send_without_asking)
    }

    /// Change a listed plugin's stored entry (an installed one gets an entry the first time).
    fn change(&self, dir: &Path, f: impl FnOnce(&mut StoredPlugin)) -> Result<(), String> {
        let listed = self.list().into_iter().any(|p| same_dir(Path::new(&p.dir), dir));
        if !listed {
            return Err(format!("no plugin in {}", dir.display()));
        }
        let mut stored = self.stored.lock().unwrap();
        if !stored.plugins.iter().any(|s| same_dir(&s.dir, dir)) {
            stored.plugins.push(StoredPlugin {
                dir: dir.to_path_buf(),
                ..Default::default()
            });
        }
        f(stored.plugins.iter_mut().find(|s| same_dir(&s.dir, dir)).unwrap());
        self.save(&stored)
    }

    /// Written whole through a temporary file, so a crash never leaves half a list.
    fn save(&self, stored: &Stored) -> Result<(), String> {
        let text = serde_json::to_string_pretty(stored).map_err(|e| e.to_string())?;
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let tmp = self.file.with_extension("json.new");
        std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &self.file).map_err(|e| format!("{}: {e}", self.file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("mcs-plugin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    fn plugin(dir: &Path, id: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("tool.exe"), b"").unwrap();
        let m = format!(
            r#"{{ "protocol": 1, "id": "{id}", "name": "Tool {id}", "exe": "tool.exe",
                 "params": [{{ "id": "h", "label": "Height", "type": "number", "default": 2 }}] }}"#
        );
        std::fs::write(dir.join(MANIFEST_FILE), m).unwrap();
    }

    #[test]
    fn added_and_installed_plugins_are_listed_and_kept() {
        let t = tmp("reg");
        let (file, installed) = (t.0.join("plugins.json"), t.0.join("plugins"));
        plugin(&installed.join("one"), "one");
        plugin(&t.0.join("dev").join("two"), "two");
        std::fs::create_dir_all(t.0.join("empty")).unwrap();

        let r = Registry::open(file.clone(), installed.clone());
        let l = r.list();
        assert_eq!(l.len(), 1);
        assert!(l[0].installed && !l[0].enabled, "installed plugins start off");
        assert!(r.find("one").unwrap_err().contains("turned off"));

        assert!(r.add(&t.0.join("empty")).unwrap_err().contains("no mcs-plugin.json"));
        let two = r.add(&t.0.join("dev").join("two")).unwrap();
        assert!(two.enabled && !two.installed);
        r.set_enabled(&installed.join("one"), true).unwrap();
        r.set_values(&t.0.join("dev").join("two"), [("h".to_string(), PluginParamValue::Number(7.0))].into())
            .unwrap();
        assert!(
            r.set_values(&t.0.join("dev").join("two"), [("h".to_string(), PluginParamValue::Flag(true))].into())
                .is_err()
        );

        // Read back from the file.
        let r = Registry::open(file, installed.clone());
        assert_eq!(r.find("two").unwrap().values["h"], PluginParamValue::Number(7.0));
        assert!(r.find("one").is_ok());
        assert!(r.remove(&installed.join("one")).is_err(), "installed: turn off only");
        r.remove(&t.0.join("dev").join("two")).unwrap();
        assert_eq!(r.list().len(), 1);
    }

    #[test]
    fn problems_are_shown_not_hidden() {
        let t = tmp("problems");
        let installed = t.0.join("plugins");
        plugin(&installed.join("a"), "same");
        plugin(&installed.join("b"), "same");
        plugin(&installed.join("c"), "c");
        std::fs::remove_file(installed.join("c").join("tool.exe")).unwrap();
        let l = Registry::open(t.0.join("plugins.json"), installed).list();
        assert_eq!(l.len(), 3);
        assert!(l[0].error.is_none());
        assert!(l[1].error.as_deref().unwrap().contains("another plugin has the id"));
        assert!(l[2].error.as_deref().unwrap().contains("program is missing"));
    }

    #[test]
    fn sending_without_asking_while_armed_needs_sending_without_asking() {
        let t = tmp("armed");
        let (file, installed) = (t.0.join("plugins.json"), t.0.join("plugins"));
        plugin(&installed.join("one"), "one");
        let (r, dir) = (Registry::open(file.clone(), installed.clone()), installed.join("one"));
        r.set_enabled(&dir, true).unwrap();
        let get = |r: &Registry| r.find("one").map(|p| (p.send_without_asking, p.send_without_asking_armed)).unwrap();

        r.set_send_without_asking_armed(&dir, true).unwrap();
        assert_eq!(get(&r), (false, false), "not on its own");
        r.set_send_without_asking(&dir, true).unwrap();
        assert_eq!(get(&r), (true, false), "the ground only until ticked");
        r.set_send_without_asking_armed(&dir, true).unwrap();
        assert_eq!(get(&Registry::open(file.clone(), installed.clone())), (true, true), "kept");
        r.set_send_without_asking(&dir, false).unwrap();
        r.set_send_without_asking(&dir, true).unwrap();
        assert_eq!(get(&r), (true, false), "turning it off and on doesn't bring 'while armed' back");
    }
}
