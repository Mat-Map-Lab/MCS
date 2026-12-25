//! [`super`] in a page: later turns of the event loop, file input and downloads.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Blob, HtmlAnchorElement, HtmlInputElement, Url};

use super::{Edition, FileDialog, Next};

pub fn edition() -> Edition {
    thread_local!(static EDITION: Edition = {
        let of = document().and_then(|d| d.document_element()).and_then(|e| e.get_attribute("data-mcs"));
        if of.as_deref() == Some("demo") { Edition::Demo } else { Edition::Planner }
    });
    EDITION.with(|e| *e)
}

/// Do `work` at a later turn of the event loop, after the frame being drawn.
pub fn spawn(_name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    after(0, work)
}

fn after(ms: i32, work: impl FnOnce() + 'static) -> io::Result<()> {
    let window = web_sys::window().ok_or(io::ErrorKind::Unsupported)?;
    window
        .set_timeout_with_callback_and_timeout_and_arguments_0(Closure::once_into_js(work).unchecked_ref(), ms)
        .map(drop)
        .map_err(|_| io::ErrorKind::Unsupported.into())
}

/// How long one worker may keep the page busy before a frame can be drawn.
const TURN_MS: u128 = 8;

/// Shared with a [`Worker`], which must be `Send` as on the desktop.
#[derive(Default)]
struct Signal {
    woken: AtomicBool,
    stop: AtomicBool,
}

/// Work beside the UI that goes on until this is dropped.
pub struct Worker {
    signal: Arc<Signal>,
    number: u32,
}

struct Steps {
    step: RefCell<Box<dyn FnMut() -> Next>>,
    signal: Arc<Signal>,
    /// The turn to come; an earlier one that still comes does nothing.
    turn: Cell<u32>,
    /// It is on its way for a wake, or at once.
    now: Cell<bool>,
}

thread_local!(static WORKERS: RefCell<std::collections::BTreeMap<u32, Rc<Steps>>> = const { RefCell::new(std::collections::BTreeMap::new()) });

impl Worker {
    /// The first step soon.
    pub fn start(_name: &str, step: impl FnMut() -> Next + Send + 'static) -> Self {
        thread_local!(static LAST: Cell<u32> = const { Cell::new(0) });
        let number = LAST.get() + 1;
        LAST.set(number);
        let signal = Arc::new(Signal::default());
        let steps = Rc::new(Steps {
            step: RefCell::new(Box::new(step)),
            signal: signal.clone(),
            turn: Cell::new(0),
            now: Cell::new(false),
        });
        WORKERS.with_borrow_mut(|w| w.insert(number, steps.clone()));
        schedule(number, &steps, 0);
        Self { signal, number }
    }

    pub fn wake(&self) {
        self.signal.woken.store(true, Ordering::Relaxed);
        let steps = WORKERS.with_borrow(|w| w.get(&self.number).cloned());
        if let Some(s) = steps.filter(|s| !s.now.get()) {
            schedule(self.number, &s, 0);
        }
    }
}

impl Worker {
    /// Goes on until it answers [`Next::Stop`].
    pub fn detach(self) {
        std::mem::forget(self);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.signal.stop.store(true, Ordering::Relaxed);
        // Its step may be what drops it: then it goes when the step is over.
        let gone = WORKERS.try_with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.remove(&self.number)));
        drop(gone);
    }
}

fn schedule(number: u32, s: &Rc<Steps>, ms: i32) {
    let turn = s.turn.get() + 1;
    s.turn.set(turn);
    s.now.set(ms == 0);
    let steps = s.clone();
    let _ = after(ms, move || {
        if steps.turn.get() == turn {
            take_turn(number, &steps);
        }
    });
}

fn take_turn(number: u32, s: &Rc<Steps>) {
    // Woken from here on: another turn.
    let began = Instant::now();
    loop {
        if s.signal.stop.load(Ordering::Relaxed) {
            return;
        }
        s.now.set(true);
        s.signal.woken.store(false, Ordering::Relaxed);
        let next = (s.step.borrow_mut())();
        let woken = s.signal.woken.load(Ordering::Relaxed);
        let wait = match next {
            Next::Stop => {
                WORKERS.with_borrow_mut(|w| w.remove(&number));
                return;
            }
            _ if woken => 0,
            Next::Again => 0,
            Next::Idle => {
                s.now.set(false);
                return;
            }
            Next::At(t) => i32::try_from(t.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(i32::MAX)
                .max(1),
        };
        if wait > 0 || began.elapsed().as_millis() >= TURN_MS {
            return schedule(number, s, wait);
        }
    }
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

const PICKED: &str = "picked";
const SAVED: &str = "saved";

/// Where a file the user gave is found by its name, and one to save goes.
fn folder_of(what: &str) -> PathBuf {
    thread_local!(static N: Cell<u32> = const { Cell::new(0) });
    N.set(N.get() + 1);
    // Two files of one name are two files.
    PathBuf::from(format!("/{what}/{}", N.get()))
}

pub fn open(d: FileDialog, _name: &str, then: impl FnOnce(Option<PathBuf>) + Send + 'static) -> io::Result<()> {
    let input = document()
        .and_then(|d| d.create_element("input").ok())
        .and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
        .ok_or(io::ErrorKind::Unsupported)?;
    input.set_type("file");
    // Phones know few extensions and would gray the others out: they show every file.
    let extensions = || d.filters.iter().flat_map(|(_, e)| e);
    if !touch() && !extensions().any(|e| e == "*") {
        input.set_accept(&extensions().map(|e| format!(".{e}")).collect::<Vec<_>>().join(","));
    }
    let then = Rc::new(RefCell::new(Some(then)));
    let answer = move |file: Option<web_sys::File>| {
        let Some(then) = then.borrow_mut().take() else { return };
        spawn_local(async move { then(read_in(file).await) });
    };
    let (chosen, i) = (answer.clone(), input.clone());
    let changed = Closure::once_into_js(move || chosen(i.files().and_then(|f| f.get(0))));
    let canceled = Closure::once_into_js(move || answer(None));
    let _ = input.add_event_listener_with_callback("change", changed.unchecked_ref());
    let _ = input.add_event_listener_with_callback("cancel", canceled.unchecked_ref());
    input.click();
    Ok(())
}

/// The file's content, put where `std::fs` finds it.
async fn read_in(file: Option<web_sys::File>) -> Option<PathBuf> {
    let file = file?;
    let path = folder_of(PICKED).join(file.name());
    match JsFuture::from(file.array_buffer()).await {
        Ok(b) => std::fs::give(&path, js_sys::Uint8Array::new(&b).to_vec()),
        Err(_) => {
            log::error!("{} could not be read", file.name());
            return None;
        }
    }
    Some(path)
}

/// Browsers ask where to by themselves, or save in the user's download folder.
pub fn save(d: FileDialog, name: &str, then: impl FnOnce(Option<PathBuf>) + Send + 'static) -> io::Result<()> {
    let mut file = PathBuf::from(if d.file_name.is_empty() { "mcs" } else { &d.file_name });
    let extension = d.filters.first().and_then(|(_, e)| e.first()).filter(|e| *e != "*");
    if let Some(e) = extension.filter(|_| file.extension().is_none()) {
        file.set_extension(e);
    }
    let path = folder_of(SAVED).join(file);
    spawn(name, move || then(Some(path)))
}

/// Dialogs that wait for the answer: only pages a browser doesn't have use them.
impl FileDialog {
    pub fn pick_file(self) -> Option<PathBuf> {
        None
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        None
    }
    pub fn save_file(self) -> Option<PathBuf> {
        None
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        None
    }
}

/// Never needed: a download replaces nothing.
pub fn confirm(_title: &str, _question: String) -> bool {
    true
}

/// From now on, what is written over a file the user gave, or to a place chosen to save in, is
/// offered as a download: also by the name of a plan's file kept from the last visit.
pub fn offer_saved() {
    static WAITING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    std::fs::when_written(|path| {
        if ![PICKED, SAVED].iter().any(|d| path.starts_with(Path::new("/").join(d))) {
            return;
        }
        let new = WAITING.lock().is_ok_and(|mut w| w.insert(path.into()));
        // At a later turn: one written under another name first has its own by then.
        let offer = |path: PathBuf| {
            _ = WAITING.lock().is_ok_and(|mut w| w.remove(&path));
            let Ok(bytes) = std::fs::read(&path) else { return };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if download(&name, &bytes).is_none() {
                log::error!("{name} could not be offered as a download");
            }
        };
        let path = path.to_path_buf();
        if new && let Err(e) = after(0, move || offer(path)) {
            log::error!("no download: {e}");
        }
    });
}

fn download(name: &str, bytes: &[u8]) -> Option<()> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let url = Url::create_object_url_with_blob(&Blob::new_with_u8_array_sequence(&parts).ok()?).ok()?;
    let a: HtmlAnchorElement = document()?.create_element("a").ok()?.dyn_into().ok()?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    // Not at once: the browser may not have begun to read it.
    after(60_000, move || drop(Url::revoke_object_url(&url))).ok()
}

/// A finger is the main pointer.
pub fn touch() -> bool {
    let query = web_sys::window().and_then(|w| w.match_media("(pointer: coarse)").ok()?);
    query.is_some_and(|q| q.matches())
}
