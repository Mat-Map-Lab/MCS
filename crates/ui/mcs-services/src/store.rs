//! The services' settings: with all others (`mcs_platform::settings`), but for what must never get into a
//! profile (an NTRIP password), a JSON file each in `%LOCALAPPDATA%\MCS`
//! (`MCS_SERVICES_DIR` names another folder: tests, trial runs).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use mcs_platform::settings::Key;
use mcs_util::file::write_whole;

pub fn dir() -> Option<PathBuf> {
    let own = std::env::var_os("MCS_SERVICES_DIR").map(PathBuf::from);
    own.or_else(mcs_util::app_dir::app_dir)
}

/// In files of their own.
const SECRET: [&str; 1] = ["rtk.settings.v1"];

fn shared(key: &'static str) -> Option<Key<Value>> {
    (!SECRET.contains(&key)).then(|| Key::new(key, || Value::Null))
}

fn file(key: &str) -> Option<PathBuf> {
    Some(dir()?.join(format!("{key}.json")))
}

pub fn is_saved(key: &'static str) -> bool {
    shared(key).map_or_else(|| file(key).is_some_and(|f| f.exists()), |k| k.is_saved())
}

/// As saved, else the default (also when the file can't be read; it is kept as `.unreadable`).
pub fn load<T: DeserializeOwned + Default>(key: &'static str) -> T {
    if let Some(k) = shared(key) {
        let saved = k.get();
        if saved.is_null() {
            return T::default();
        }
        return serde_json::from_value(saved).unwrap_or_else(|e| {
            log::warn!("{key} settings not understood, the default used: {e}");
            T::default()
        });
    }
    let Some(path) = file(key) else { return T::default() };
    // (Where builds before the first release kept it.)
    let old = path.with_file_name("native");
    let path = mcs_platform::settings::taken_over(path, &old.join(format!("{key}.json")));
    // (Only when it is empty.)
    let _ = std::fs::remove_dir(old);
    let Ok(text) = std::fs::read_to_string(&path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        log::warn!("{key} settings not understood, the default used: {e}");
        let _ = std::fs::rename(&path, path.with_extension("json.unreadable"));
        T::default()
    })
}

enum Write {
    File(PathBuf, String),
    Done(Sender<()>),
}

/// Written in order on one thread; of several to one file waiting, the last.
fn writer() -> &'static Mutex<Sender<Write>> {
    static WRITER: OnceLock<Mutex<Sender<Write>>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new().name("save".into()).spawn(move || write_all(&rx));
        if let Err(e) = spawned {
            log::error!("settings can't be saved: {e}");
        }
        Mutex::new(tx)
    })
}

fn write_all(rx: &Receiver<Write>) {
    while let Ok(first) = rx.recv() {
        let (mut files, mut done) = (BTreeMap::new(), Vec::new());
        for w in std::iter::once(first).chain(rx.try_iter()) {
            match w {
                Write::File(p, t) => drop(files.insert(p, t)),
                Write::Done(tx) => done.push(tx),
            }
        }
        for (path, text) in files {
            if let Err(e) = write_whole(&path, text.as_bytes()) {
                log::warn!("not saved in {}: {e}", path.display());
            }
        }
        for tx in done {
            let _ = tx.send(());
        }
    }
}

fn send(w: Write) {
    if !mcs_platform::DESKTOP {
        let (tx, rx) = channel();
        let _ = tx.send(w);
        drop(tx);
        return write_all(&rx);
    }
    let _ = writer().lock().unwrap_or_else(PoisonError::into_inner).send(w);
}

pub fn save(key: &'static str, value: &impl Serialize) {
    if let Some(k) = shared(key) {
        match serde_json::to_value(value) {
            Ok(v) => k.set(&v),
            Err(e) => log::warn!("{key} settings not saved: {e}"),
        }
        return;
    }
    match (file(key), serde_json::to_string_pretty(value)) {
        (Some(path), Ok(text)) => send(Write::File(path, text)),
        (None, _) => {}
        (_, Err(e)) => log::warn!("{key} settings not saved: {e}"),
    }
}

/// Wait (briefly) until everything is written: before the program ends.
pub fn flush() {
    let (tx, rx) = channel();
    send(Write::Done(tx));
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
