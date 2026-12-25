//! What the plugins' page, runs, services and commands share, and the two threads beside them:
//! one does what is clicked, in order, the other feeds the services.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mcs_logic::runner::Logic;
use mcs_plugin::pages::Pages;
use mcs_plugin::registry::{PluginInfo, Registry};
use mcs_plugin::run::Supervisor;
use mcs_vehicle::hub::Hub;

use super::drawings::Drawings;
use super::run::Run;
use super::service::{self, Live, Running, Shown};
use crate::services::Planned;

/// How long closing the window waits for services to end by themselves.
const STOP_WAIT: Duration = Duration::from_millis(700);

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Locks: `services` is held while a program starts, so the UI thread never takes it. The others
/// are only held to read or change what they hold.
pub struct Host {
    pub supervisor: Supervisor,
    pub registry: Registry,
    pub plugins_dir: PathBuf,
    pub runs_dir: PathBuf,
    pub hub: Arc<Hub>,
    pub logic: Arc<Logic>,
    pub planned: Planned,
    pub drawings: Arc<Drawings>,
    /// The last run of each plugin.
    pub runs: Mutex<HashMap<String, Run>>,
    pub services: Mutex<HashMap<String, Arc<Running>>>,
    pub shown: Mutex<BTreeMap<String, Shown>>,
    /// What the services want drawn in their panels.
    pub views: Mutex<HashMap<String, Live>>,
    /// The servers of pages opened in the browser. Never locked by the UI thread; `services` is
    /// never locked while this is.
    pub pages: Mutex<HashMap<String, Pages>>,
    /// The colors pages get.
    pub theme: Mutex<serde_json::Value>,
    /// Addresses for the window to open.
    pub to_open: Mutex<Vec<String>>,
    /// Vehicle commands waiting, by plugin.
    pub commands: Mutex<HashMap<String, usize>>,
    list: Mutex<Listed>,
    wake: Box<dyn Fn() + Send + Sync>,
    changed: AtomicBool,
    stopping: AtomicBool,
}

/// The plugins as last read.
#[derive(Clone, Default)]
pub struct Listed {
    pub loaded: bool,
    pub plugins: Arc<Vec<PluginInfo>>,
    /// Why the last change didn't work.
    pub problem: Option<String>,
    /// Just added: shown next.
    pub added: Option<String>,
}

pub struct Outside {
    pub hub: Arc<Hub>,
    pub logic: Arc<Logic>,
    pub planned: Planned,
    pub drawings: Arc<Drawings>,
    pub wake: Box<dyn Fn() + Send + Sync>,
}

impl Host {
    /// With `plugins.json`, `plugins\` and `plugin-runs\` in `home`. Reads files.
    pub fn at(home: &Path, o: Outside) -> Arc<Self> {
        let plugins_dir = home.join("plugins");
        Arc::new(Self {
            supervisor: Supervisor::new(),
            registry: Registry::open(home.join("plugins.json"), plugins_dir.clone()),
            plugins_dir,
            runs_dir: home.join("plugin-runs"),
            hub: o.hub,
            logic: o.logic,
            planned: o.planned,
            drawings: o.drawings,
            runs: Mutex::default(),
            services: Mutex::default(),
            shown: Mutex::default(),
            views: Mutex::default(),
            pages: Mutex::default(),
            theme: Mutex::default(),
            to_open: Mutex::default(),
            commands: Mutex::default(),
            list: Mutex::default(),
            wake: o.wake,
            changed: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        })
    }

    /// Something to draw again; the pump wakes the window, so a flood of changes doesn't.
    pub fn changed(&self) {
        self.changed.store(true, Ordering::Release);
    }

    pub fn wake_if_changed(&self) {
        if self.changed.swap(false, Ordering::AcqRel) {
            (self.wake)();
        }
    }

    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// Everything ends, soon: runs are stopped, services asked to. Waits [`STOP_WAIT`] at most.
    pub fn stop(self: &Arc<Self>) {
        self.stopping.store(true, Ordering::SeqCst);
        for r in lock(&self.runs).values() {
            r.cancel.store(true, Ordering::SeqCst);
        }
        // On a thread: a program being started right now holds the services.
        let (done, over) = channel();
        let host = self.clone();
        let spawned = std::thread::Builder::new().name("plugins-stop".into()).spawn(move || {
            lock(&host.pages).clear();
            service::stop_all(&host, STOP_WAIT);
            let _ = done.send(());
        });
        if spawned.is_ok() {
            let _ = over.recv_timeout(STOP_WAIT + Duration::from_millis(100));
        }
    }

    pub fn listed(&self) -> Listed {
        lock(&self.list).clone()
    }

    /// Read every manifest again.
    pub fn refresh(&self, problem: Option<String>) {
        let plugins = Arc::new(self.registry.list());
        super::panel::set_names(&plugins);
        let mut l = lock(&self.list);
        l.loaded = true;
        l.plugins = plugins;
        l.problem = problem;
        drop(l);
        (self.wake)();
    }

    pub fn show_added(&self, dir: &str) {
        lock(&self.list).added = Some(dir.into());
    }

    pub fn take_added(&self) -> Option<String> {
        lock(&self.list).added.take()
    }

    /// Stop the service of the plugin in `dir`: it was started with what now changes.
    pub fn stop_service_in(&self, dir: &str) {
        let plugins = self.registry.list();
        if let Some(m) = plugins.iter().find(|p| p.dir == dir).and_then(|p| p.manifest.as_ref()) {
            service::stop(self, &m.id);
        }
    }

    /// The plugin in `dir` is turned off or taken off the list: nothing of it is left.
    pub fn close_in(&self, dir: &str) {
        self.stop_service_in(dir);
        let plugins = self.registry.list();
        if let Some(m) = plugins.iter().find(|p| p.dir == dir).and_then(|p| p.manifest.as_ref()) {
            lock(&self.pages).remove(&m.id);
        }
    }
}

/// Something clicked: done off the UI thread, then the list is read again.
pub type Act = Box<dyn FnOnce(&Arc<Host>) -> Result<(), String> + Send>;

/// Start both threads. The host is made on the first, so the start doesn't wait for files; `ready`
/// gets it.
pub fn start(home: PathBuf, o: Outside, ready: impl FnOnce(Arc<Host>) + Send + 'static) -> Sender<Act> {
    let (acts, rx) = channel::<Act>();
    let work = move || {
        let host = Host::at(&home, o);
        ready(host.clone());
        let h = host.clone();
        let spawned = std::thread::Builder::new().name("plugin-services".into()).spawn(move || service::pump(&h));
        if let Err(e) = spawned {
            log::error!("plugin services can't run: {e}");
        }
        while let Ok(act) = rx.recv() {
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| act(&host)));
            host.refresh(done.unwrap_or_else(|_| Err("MCS had a problem with this".into())).err());
        }
    };
    if !crate::platform::DESKTOP {
        return acts;
    }
    if let Err(e) = std::thread::Builder::new().name("plugins".into()).spawn(work) {
        log::error!("plugins can't run: {e}");
    }
    acts
}
