//! The vehicle's parameters (src/vehicle/paramStore.ts, setupParams.ts): the list read from the
//! vehicle, edits not written yet, ArduPilot's documentation, and reading and writing.
//!
//! [`Params`] is a handle: clone it freely, call it from any thread. Nothing in it waits; reading
//! and writing happen on threads that wake the window. For a page:
//!
//! ```ignore
//! let p = params.view();                    // once per frame: what is known now, cheap to take
//! p.get("ARMING_CHECK")                     // the vehicle's value, None if not known
//! p.first(&["RTL_ALT", "RTL_ALTITUDE"])     // the first of these it has
//! p.meta("RTL_ALTITUDE")                    // its docs: range, units, values, bitmask
//! p.editable()                              // the list is the connected vehicle's: writing works
//! params.write("RTL_ALTITUDE", 120.0);      // now; asks first while armed or out of range
//! params.ask_for(&["FENCE_ENABLE"]);        // read just these if there is no full list (every
//!                                           // frame is fine: each is asked for once)
//! params.write_now("COMPASS_USE", 1.0)?;    // from a thread of yours: waits for the vehicle
//! params.write_async("COMPASS_USE", 1.0).await?; // the same in async code, which a browser needs
//! params.ask("Title", "Sure?", |p| ..);     // a question in a dialog
//! params.problem("why it failed");          // a toast
//! ```
//!
//! The full list is read only by `ask_refresh` (Refresh Params), on connect when "Pull params"
//! is ticked, and after an `*_ENABLE` was written; never on MCS's own account.
//! Values are the vehicle's own numbers, never converted to display units.

mod ask;
pub mod docs;
mod files;
pub mod groups;
mod read;
mod write;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

pub use mcs_param_docs::param_meta::ParamMeta;
use mcs_vehicle::firmware_version::FirmwareVersion;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;
pub use mcs_vehicle::params::Param;

use crate::messages::Inbox;
pub use docs::Docs;
pub use docs::folder as docs_folder;
pub use files::CompareRow;
pub use groups::{FAVORITES, GROUPS, Group, MOST_GROUPS};
use mcs_platform::Ask;
use mcs_platform::settings::Key;
use mcs_ui::shown;
pub use write::with_bit;

/// Read every parameter when a vehicle connects.
pub const PULL_ON_CONNECT: Key<bool> = Key::new("conn.pullParams", || true);

/// A part of a vehicle that has parameters: its autopilot, an ADS-B receiver, a radio...
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    pub sysid: u8,
    pub compid: u8,
}

/// The vehicle the window shows, as last heard.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub sysid: u8,
    pub compid: u8,
    pub armed: bool,
    pub connected: bool,
    pub firmware: Firmware,
    pub version: Option<FirmwareVersion>,
}

/// A parameter list as it was read.
#[derive(Debug, Clone, Default)]
pub struct List {
    /// None: from a file, without a vehicle.
    pub of: Option<Component>,
    /// "1-ADSB" when it isn't an autopilot's: no docs, and the vehicle's pages don't use it.
    pub component: Option<String>,
    /// The link it was read on: on another one the same ids may be another vehicle.
    pub link: u64,
    pub firmware: Option<Firmware>,
    /// In natural order ("SERVO2_" before "SERVO10_").
    pub params: Vec<Param>,
    index: HashMap<String, usize>,
    pub has_defaults: bool,
    /// "MAVFTP", "parameter list", "telemetry log" or "file <name>".
    pub source: String,
    /// Read from a telemetry log being played back.
    from_log: bool,
    /// Counts the lists: an answer goes only to the list its question was about.
    pub generation: u64,
}

impl List {
    fn with(mut self, mut params: Vec<Param>) -> Self {
        params.sort_by(|a, b| natural(&a.name, &b.name));
        self.index = params.iter().enumerate().map(|(i, p)| (p.name.clone(), i)).collect();
        self.params = params;
        self
    }

    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.get(*self.index.get(name)?)
    }

    fn set(&mut self, name: &str, value: f64) {
        if let Some(p) = self.index.get(name).and_then(|i| self.params.get_mut(*i)) {
            p.value = value;
        }
    }
}

/// The list a write is meant for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    link: u64,
    sysid: u8,
    generation: u64,
}

/// A parameter being written straight away.
#[derive(Debug, Clone, Copy)]
struct Writing {
    /// The newest value asked for: shown meanwhile.
    value: f64,
    /// It came while an earlier one was on its way.
    next: bool,
}

/// What is known now. One per frame: `Params::view`.
#[derive(Clone, Default)]
pub struct View {
    /// Another one: something about the parameters may have changed.
    pub revision: u64,
    pub list: Arc<List>,
    /// Edits not written yet, by name (Full Parameter Tree, Param Groups).
    pub pending: Arc<BTreeMap<String, f64>>,
    /// Reading every parameter: done, of (0: not known yet).
    pub loading: Option<(usize, usize)>,
    /// Writing the pending edits: done, of.
    pub writing: Option<(usize, usize)>,
    /// This vehicle connected while armed: its parameters are read when it disarms.
    pub waiting_for_disarm: Option<u8>,
    pub error: Option<String>,
    pub docs: Option<Arc<Docs>>,
    pub shown: Option<Shown>,
    /// What takes effect only after this vehicle's restart: parameters, or a calibration.
    reboot: Arc<(u8, Vec<String>)>,
    pub link: u64,
    now: Arc<BTreeMap<(Target, String), Writing>>,
    /// Read one by one (`ask_for`) from this vehicle.
    singles: Arc<(Option<u8>, HashMap<String, f64>)>,
    /// The component picked to read, when not the shown vehicle's autopilot.
    pub picked: Option<(Component, String)>,
    /// Everything that can be read: the parts of vehicles on the link.
    on_link: Arc<Vec<Component>>,
    /// The vehicles on the link that are armed.
    armed_ids: Arc<Vec<u8>>,
}

impl View {
    /// The list was read on the link open now.
    pub fn on_this_link(&self) -> bool {
        self.list.link == self.link
    }

    /// The list is the shown, connected vehicle's autopilot's: it can be written.
    pub fn editable(&self) -> bool {
        let v = self.shown.as_ref().filter(|v| v.connected);
        self.list.component.is_none() && self.on_this_link() && v.is_some_and(|v| self.list.of.is_some_and(|c| c.sysid == v.sysid))
    }

    /// Whatever the list is from is still there: its pending edits can be written.
    pub fn from_link(&self) -> bool {
        self.on_this_link() && self.list.of.is_some_and(|c| self.on_link.contains(&c))
    }

    pub fn connected(&self) -> bool {
        self.shown.as_ref().is_some_and(|v| v.connected)
    }

    pub fn armed(&self) -> bool {
        self.shown.as_ref().is_some_and(|v| v.armed)
    }

    /// The vehicle shown is armed, or the one the list is from: a list stays when another vehicle
    /// is selected, and its edits still go to its own.
    pub fn list_armed(&self) -> bool {
        self.armed() || self.list.of.is_some_and(|c| self.on_this_link() && self.armed_ids.contains(&c.sysid))
    }

    /// The vehicle shown is armed, or the one of this id: for what goes to that one, whichever list
    /// was loaded meanwhile.
    pub fn armed_or(&self, sysid: u8) -> bool {
        self.armed() || self.armed_ids.contains(&sysid)
    }

    /// The connected vehicle's, else the list's.
    pub fn firmware(&self) -> Option<Firmware> {
        let v = self.shown.as_ref().filter(|v| v.connected);
        v.map(|v| v.firmware).or(self.list.firmware)
    }

    /// The autopilot's parameter, with its type and default: only from a full list. With no
    /// vehicle, the list last read (or a file's).
    pub fn param(&self, name: &str) -> Option<&Param> {
        let ours = self.editable() || (!self.connected() && self.list.component.is_none());
        ours.then(|| self.list.param(name)).flatten()
    }

    /// The first of `names` the vehicle has.
    pub fn first(&self, names: &[&str]) -> Option<&Param> {
        names.iter().find_map(|n| self.param(n))
    }

    /// The vehicle's value: from its full list, else as read by `ask_for`.
    pub fn get(&self, name: &str) -> Option<f64> {
        if let Some(p) = self.param(name) {
            return Some(p.value);
        }
        let v = self.shown.as_ref().filter(|v| v.connected)?;
        (self.singles.0 == Some(v.sysid)).then(|| self.singles.1.get(name).copied()).flatten()
    }

    /// `get`, or the value being written meanwhile: what a page shows.
    pub fn value(&self, name: &str) -> Option<f64> {
        self.being_written(name).or_else(|| self.get(name))
    }

    pub fn being_written(&self, name: &str) -> Option<f64> {
        self.now.get(&(self.target()?, name.to_string())).map(|w| w.value)
    }

    /// A parameter of the list shown is on its way to the vehicle.
    pub fn is_writing(&self) -> bool {
        self.target().is_some_and(|t| self.now.keys().any(|k| k.0 == t))
    }

    /// The docs for the list: none for a component other than an autopilot.
    pub fn docs(&self) -> Option<&Docs> {
        self.docs.as_deref().filter(|_| self.list.component.is_none())
    }

    pub fn meta(&self, name: &str) -> Option<&ParamMeta> {
        self.docs()?.set.params.get(name)
    }

    fn target(&self) -> Option<Target> {
        let sysid = self.list.of?.sysid;
        self.list.component.is_none().then_some(Target {
            link: self.list.link,
            sysid,
            generation: self.list.generation,
        })
    }

    /// An integer on the vehicle, or in its docs.
    pub fn is_integer(&self, p: &Param) -> bool {
        is_integer(p) || self.meta(&p.name).is_some_and(|m| !m.values.is_empty() || !m.bitmask.is_empty())
    }

    /// What waits for a restart of the shown vehicle.
    pub fn reboot_needed(&self) -> &[String] {
        let ours = self.shown.as_ref().is_some_and(|v| v.sysid == self.reboot.0);
        if ours { &self.reboot.1 } else { &[] }
    }

    /// Can something be read now (the picked component, else the shown vehicle)?
    pub fn can_read(&self) -> bool {
        match &self.picked {
            Some((c, _)) => self.on_link.contains(c),
            None => self.connected(),
        }
    }
}

struct State {
    view: View,
    generation: u64,
    /// Vehicles read, or not to be, since the link opened: no read on connect.
    handled: BTreeSet<u8>,
    /// Read this vehicle then: after its mission, so the two don't share a slow radio.
    due: BTreeMap<u8, Instant>,
    /// The docs being loaded.
    docs_wanted: Option<String>,
    /// The played log's `generation` when the last read of a whole list began: another one now means
    /// other values may hold.
    read_playback: Option<u32>,
    asked: BTreeSet<(u8, String)>,
    to_ask: Vec<(u8, String)>,
    asking: bool,
    /// Counts the reads of a whole list: one whose number is past is over, whatever it brings.
    read: u64,
    /// The link the last of them is on.
    read_on: u64,
}

struct Shared {
    hub: Arc<Hub>,
    inbox: Inbox,
    shown: shown::Shown,
    state: Mutex<State>,
    cancel: AtomicBool,
    dialogs: Mutex<ask::Dialogs>,
}

/// The parameters: see the module's notes.
#[derive(Clone)]
pub struct Params(Arc<Shared>);

impl Params {
    pub fn new(hub: Arc<Hub>, inbox: Inbox, shown: impl Into<shown::Shown>) -> Self {
        let state = State {
            view: View::default(),
            generation: 0,
            handled: BTreeSet::new(),
            due: BTreeMap::new(),
            docs_wanted: None,
            read_playback: None,
            asked: BTreeSet::new(),
            to_ask: Vec::new(),
            asking: false,
            read: 0,
            read_on: 0,
        };
        Self(Arc::new(Shared {
            hub,
            inbox,
            shown: shown.into(),
            state: Mutex::new(state),
            cancel: AtomicBool::new(false),
            dialogs: Mutex::default(),
        }))
    }

    fn look(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// To change something.
    fn state(&self) -> MutexGuard<'_, State> {
        let mut s = self.look();
        s.view.revision += 1;
        s
    }

    /// What is known now.
    pub fn view(&self) -> View {
        self.look().view.clone()
    }

    pub fn hub(&self) -> &Arc<Hub> {
        &self.0.hub
    }

    /// Do `work` on a thread of its own.
    pub fn away(&self, name: &str, work: impl FnOnce(&Params) + Send + 'static) {
        self.away_asking(Ask::Nothing, name, |me, _| work(me));
    }

    /// The same for what waits for the vehicle's answer (`mcs_vehicle::wait`).
    pub fn away_async<F>(&self, name: &str, work: impl FnOnce(Params) -> F + Send + 'static)
    where
        F: Future<Output = ()> + 'static,
    {
        let me = self.clone();
        let spawned = mcs_platform::go(name, move || async move {
            let shown = me.0.shown.clone();
            work(me).await;
            shown.request_repaint();
        });
        if let Err(e) = spawned {
            self.problem(format!("{name}: {e}"));
        }
    }

    /// Whether the vehicle may be written to; says why not.
    fn may_write(&self) -> bool {
        let watches = mcs_vehicle::page_link::only_watches();
        if watches {
            self.problem(crate::commands::WATCHES.tr());
        }
        !watches
    }

    /// [`Params::away`] with the file the user picks first.
    pub fn away_asking(&self, ask: Ask, name: &str, work: impl FnOnce(&Params, Option<PathBuf>) + Send + 'static) {
        let me = self.clone();
        let spawned = ask.then(name, move |path| {
            work(&me, path);
            me.0.shown.request_repaint();
        });
        if let Err(e) = spawned {
            self.problem(format!("{name}: {e}"));
        }
    }

    /// Read this component with Refresh Params; None: the shown vehicle's autopilot.
    pub fn pick(&self, picked: Option<(Component, String)>) {
        self.state().view.picked = picked;
    }

    /// Something else set a parameter (a logic function): show the vehicle's new value.
    pub fn note_written(&self, sysid: u8, name: &str, value: f64) {
        let mut s = self.state();
        if s.view.singles.0 == Some(sysid) && s.view.singles.1.contains_key(name) {
            Arc::make_mut(&mut s.view.singles).1.insert(name.into(), value);
        }
        let l = &s.view.list;
        if l.component.is_none() && l.of.is_some_and(|c| c.sysid == sysid) && l.param(name).is_some() {
            Arc::make_mut(&mut s.view.list).set(name, value);
        }
    }

    /// Record an edit; back to the vehicle's value clears it.
    pub fn set_pending(&self, name: &str, value: f64) {
        let mut s = self.state();
        let Some(p) = s.view.list.param(name).filter(|_| value.is_finite()) else {
            return;
        };
        let same = close(value, p.value, 1e-7);
        let pending = Arc::make_mut(&mut s.view.pending);
        if same {
            pending.remove(name);
        } else {
            pending.insert(name.into(), value);
        }
    }

    /// Forget these edits.
    pub fn discard<'a>(&self, names: impl IntoIterator<Item = &'a str>) {
        let mut s = self.state();
        let pending = Arc::make_mut(&mut s.view.pending);
        for n in names {
            pending.remove(n);
        }
    }

    pub fn discard_all(&self) {
        self.state().view.pending = Arc::default();
    }

    pub fn cancel_reading(&self) {
        self.0.cancel.store(true, Ordering::Relaxed);
    }
}

/// Equal within what a float32 can hold.
fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance * b.abs().max(1.0)
}

/// Is this the documented value? A float32 reads back as 0.800000011920929, not 0.8.
pub fn same_value(a: f64, b: f64) -> bool {
    close(a, b, 1e-6)
}

pub fn is_integer(p: &Param) -> bool {
    p.ptype != 9 && p.ptype != 10
}

/// Compact text: integers whole, others to what a float32 holds.
pub fn number(v: f64, integer: bool) -> String {
    if !v.is_finite() {
        return String::new();
    }
    if integer || v.fract() == 0.0 {
        return format!("{}", v.round() + 0.0);
    }
    format!("{v:.6e}").parse::<f64>().unwrap_or(v).to_string()
}

/// A typed number; a comma does for the point.
pub fn parse_number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite())
}

/// "SERVO2_" before "SERVO10_".
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(s: &str) -> Vec<(u8, u64)> {
        let mut out: Vec<(u8, u64)> = Vec::with_capacity(s.len());
        let mut digits = false;
        for c in s.bytes() {
            match c {
                b'0'..=b'9' if digits => {
                    if let Some(l) = out.last_mut() {
                        l.1 = l.1.saturating_mul(10).saturating_add(u64::from(c - b'0'));
                    }
                }
                b'0'..=b'9' => out.push((1, u64::from(c - b'0'))),
                b'a'..=b'z' | b'A'..=b'Z' => out.push((2, u64::from(c.to_ascii_uppercase()))),
                _ => out.push((0, u64::from(c))),
            }
            digits = c.is_ascii_digit();
        }
        out
    }
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_the_app_shows_them() {
        assert_eq!(number(f64::from(0.8_f32), false), "0.8");
        assert_eq!(number(-0.0, false), "0");
        assert_eq!(number(f64::from(16_777_216_f32), true), "16777216");
        assert_eq!(number(f64::from(1.234_567_8_f32), false), "1.234568");
        assert_eq!(parse_number(" 1,5 "), Some(1.5));
        assert_eq!(parse_number("inf"), None);
    }

    #[test]
    fn names_in_natural_order() {
        let mut n = ["SERVO10_MIN", "SERVO2_MIN", "SERVO_RATE", "SERVO1_MIN", "RTL_ALT"];
        n.sort_by(|a, b| natural(a, b));
        assert_eq!(n, ["RTL_ALT", "SERVO_RATE", "SERVO1_MIN", "SERVO2_MIN", "SERVO10_MIN"]);
    }
}
