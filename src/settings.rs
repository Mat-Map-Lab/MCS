//! Saved settings by key (src/core/settings.ts, the same keys and values, so a setup can move
//! between the two frontends). Each is declared once, with its default:
//!
//! ```ignore
//! pub const TRACK_LENGTH: Key<u32> = Key::new("map.trackLength.v1", || 2000);
//! TRACK_LENGTH.get();      // cheap: call it every frame
//! TRACK_LENGTH.set(&500);  // at once for everybody, written a moment later off the UI thread
//! ```
//!
//! A value that no longer reads as its type is the default. A new meaning is a new key ("….v2").
//! For settings of a panel's copy: `KEY.at(copy)`.

use std::any::Any;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::platform::{Next, Worker};

const VERSION: u32 = 1;
/// Changes in a row (a slider) are written together.
const WAIT: Duration = Duration::from_millis(300);

pub struct Key<T> {
    pub name: Cow<'static, str>,
    default: fn() -> T,
}

impl<T: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static> Key<T> {
    pub const fn new(name: &'static str, default: fn() -> T) -> Self {
        Self {
            name: Cow::Borrowed(name),
            default,
        }
    }

    /// The same setting of one copy of a panel; the first copy ("") has the plain key.
    #[must_use]
    pub fn at(&self, copy: &str) -> Self {
        let name = if copy.is_empty() {
            self.name.clone()
        } else {
            format!("{}@{copy}", self.name).into()
        };
        Self { name, default: self.default }
    }

    pub fn default(&self) -> T {
        (self.default)()
    }

    pub fn get(&self) -> T {
        // (A default may read another setting: not while this holds the lock.)
        let saved = lock().get(&self.name);
        saved.unwrap_or_else(self.default)
    }

    pub fn set(&self, v: &T) {
        let mut s = lock();
        if s.get::<T>(&self.name).as_ref() == Some(v) {
            return;
        }
        match serde_json::to_value(v) {
            Ok(value) => s.put(&self.name, Some(value)),
            Err(e) => log::warn!("setting {} not saved: {e}", self.name),
        }
    }

    /// This copy's value; the first copy's until it has its own.
    pub fn get_at(&self, copy: &str) -> T {
        let own = self.at(copy);
        if own.is_saved() { own.get() } else { self.get() }
    }

    /// Whether the user ever chose it.
    pub fn is_saved(&self) -> bool {
        lock().values.contains_key(&*self.name)
    }

    /// Back to the default.
    pub fn reset(&self) {
        lock().put(&self.name, None);
    }
}

#[derive(Default)]
struct Store {
    values: BTreeMap<String, Value>,
    /// As last read, in its own type.
    typed: HashMap<String, Box<dyn Any + Send + Sync>>,
    file: Option<PathBuf>,
    changed: bool,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    values: BTreeMap<String, Value>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Mutex::default);
static WRITER: Mutex<Option<Worker>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Store {
    fn load(file: PathBuf) -> Self {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let values = match serde_json::from_str::<Saved>(&text) {
            Ok(s) if s.version <= VERSION => s.values,
            _ if text.is_empty() => BTreeMap::new(),
            // Broken, or a newer version's: started anew beside a copy of it.
            _ => {
                let kept = file.with_extension("old.json");
                log::warn!("settings not readable: kept as {}", kept.display());
                if let Err(e) = std::fs::copy(&file, &kept) {
                    log::warn!("not kept: {e}");
                }
                BTreeMap::new()
            }
        };
        Self {
            values,
            file: Some(file),
            ..Default::default()
        }
    }

    fn get<T: Clone + DeserializeOwned + Send + Sync + 'static>(&mut self, key: &str) -> Option<T> {
        if let Some(v) = self.typed.get(key).and_then(|v| v.downcast_ref::<T>()) {
            return Some(v.clone());
        }
        match T::deserialize(self.values.get(key)?) {
            Ok(v) => {
                self.typed.insert(key.into(), Box::new(v.clone()));
                Some(v)
            }
            Err(e) => {
                log::warn!("setting {key} not understood, the default used: {e}");
                self.values.remove(key);
                None
            }
        }
    }

    fn put(&mut self, key: &str, value: Option<Value>) {
        self.typed.remove(key);
        match value {
            Some(v) => self.values.insert(key.into(), v),
            None => self.values.remove(key),
        };
        self.changed = true;
        if let Some(w) = &*WRITER.lock().unwrap_or_else(PoisonError::into_inner) {
            w.wake();
        }
    }

    /// What is to be written, once.
    fn take(&mut self) -> Option<(PathBuf, String)> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let saved = Saved {
            version: VERSION,
            values: self.values.clone(),
        };
        Some((self.file.clone()?, serde_json::to_string_pretty(&saved).ok()?))
    }
}

/// Held while writing, so an older state never lands on a newer one.
static WRITING: Mutex<()> = Mutex::new(());

/// Write what changed now (closing, or before the program is started again).
pub fn flush() {
    let _one = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let Some((file, text)) = lock().take() else { return };
    if let Err(e) = mcs_util::file::write_whole(&file, text.as_bytes()) {
        log::warn!("settings not saved in {}: {e}", file.display());
    }
}

/// Read the settings, and keep them saved from now on. Without it they last until the end.
/// Returns whether there were none: a first start.
pub fn open(file: &Path) -> bool {
    let first = !file.exists();
    *lock() = Store::load(file.into());
    let mut due = None;
    let write = move || {
        if !lock().changed {
            due = None;
            return Next::Idle;
        }
        // A moment later: a slider makes many changes.
        let at = *due.get_or_insert_with(|| Instant::now() + WAIT);
        if Instant::now() < at {
            return Next::At(at);
        }
        due = None;
        flush();
        Next::Again
    };
    *WRITER.lock().unwrap_or_else(PoisonError::into_inner) = Some(Worker::start("settings", write));
    first
}

/// `MCS_NATIVE_SETTINGS` names another file. A trial run with a layout file of its own has its
/// settings beside that, never the user's.
pub fn file() -> Option<PathBuf> {
    let own = std::env::var_os("MCS_NATIVE_SETTINGS").map(PathBuf::from);
    own.or_else(|| {
        let layout = layout_file()?;
        Some(taken_over(
            layout.with_file_name("settings.json"),
            &layout.with_file_name("native-settings.json"),
        ))
    })
}

/// Where the panels were left. `MCS_NATIVE_LAYOUT` names another file (tests).
pub(crate) fn layout_file() -> Option<PathBuf> {
    let own = std::env::var_os("MCS_NATIVE_LAYOUT").map(PathBuf::from);
    own.or_else(|| {
        let dir = mcs_util::app_dir::app_dir()?;
        Some(taken_over(dir.join("layout.json"), &dir.join("native-layout.json")))
    })
}

/// `new`, moved there from where builds before the first release kept it. If that fails the defaults
/// are loaded.
pub(crate) fn taken_over(new: PathBuf, old: &Path) -> PathBuf {
    if !new.exists()
        && old.exists()
        && let Err(e) = std::fs::rename(old, &new)
    {
        log::warn!("{} not taken over, the defaults used: {e}", old.display());
    }
    new
}

/// Every saved setting (profiles).
pub fn all() -> BTreeMap<String, Value> {
    lock().values.clone()
}

/// Set (or with `None` forget) many at once.
pub fn put_all(entries: impl IntoIterator<Item = (String, Option<Value>)>) {
    let mut s = lock();
    for (key, value) in entries {
        s.put(&key, value);
    }
}

/// Copy or forget what one copy of a panel keeps.
pub fn copy_panel(from: &str, to: &str) {
    let suffix = format!("@{from}");
    let of = |k: &str| if from.is_empty() { None } else { k.strip_suffix(&suffix).map(String::from) };
    put_all(all().into_iter().filter_map(|(k, v)| Some((format!("{}@{to}", of(&k)?), Some(v)))));
}

pub fn forget_panel(copy: &str) {
    let suffix = format!("@{copy}");
    if !copy.is_empty() {
        put_all(all().into_keys().filter(|k| k.ends_with(&suffix)).map(|k| (k, None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_between_runs_and_never_lost() {
        let file = std::env::temp_dir().join(format!("mcs-native-settings-{}.json", std::process::id()));
        let mut s = Store::load(file.clone());
        s.put("a", Some(3.into()));
        let (to, text) = s.take().unwrap();
        mcs_util::file::write_whole(&to, text.as_bytes()).unwrap();
        assert!(s.take().is_none(), "nothing new to write");
        let mut again = Store::load(file.clone());
        assert_eq!(again.get::<u32>("a"), Some(3));
        again.typed.clear();
        assert_eq!(again.get::<String>("a"), None, "another type: the default");
        std::fs::write(&file, "{\"version\":9,\"values\":{\"b\":1}}").unwrap();
        assert!(Store::load(file.clone()).values.is_empty());
        let kept = file.with_extension("old.json");
        assert!(std::fs::read_to_string(&kept).unwrap().contains("\"b\""), "a newer version's file is kept");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(kept).unwrap();
    }

    #[test]
    fn an_older_builds_file_is_taken_over_once() {
        let dir = std::env::temp_dir().join(format!("mcs-taken-over-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (new, old) = (dir.join("settings.json"), dir.join("native-settings.json"));
        let read = || std::fs::read_to_string(&new).ok();
        assert_eq!(taken_over(new.clone(), &old), new);
        assert_eq!(read(), None, "neither is there");
        std::fs::write(&old, "1").unwrap();
        taken_over(new.clone(), &old);
        assert!(read().as_deref() == Some("1") && !old.exists());
        std::fs::write(&old, "2").unwrap();
        taken_over(new.clone(), &old);
        assert_eq!(read().as_deref(), Some("1"), "the new one is never replaced");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_panels_copy_has_its_own() {
        const K: Key<u32> = Key::new("test.copy", || 1);
        K.at("map~2").set(&5);
        assert_eq!([K.get(), K.at("map~2").get()], [1, 5]);
        copy_panel("map~2", "map~3");
        forget_panel("map~2");
        assert_eq!([K.at("map~2").get(), K.at("map~3").get()], [1, 5]);
    }
}
