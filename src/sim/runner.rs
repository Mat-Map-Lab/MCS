//! Starting, connecting to, watching and stopping ArduPilot's simulator (src-tauri/src/sim.rs,
//! src/sim/sitlStore.ts), all off the UI thread.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use mcs_map::srtm::Terrain;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::sitl::{SITL_TCP_PORT, Sitl, SitlEvent, SitlOptions};

use crate::heights::HeightSource;
use crate::messages::Inbox;

const LOG_LINES: usize = 200;
/// The first start takes a while: the simulator makes its EEPROM.
const LISTENS_WITHIN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct State {
    pub running: bool,
    pub starting: bool,
    pub message: String,
    pub progress: Option<f32>,
    pub log: VecDeque<String>,
}

impl State {
    fn say(&mut self, line: &str) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let t = mcs_util::local_time::from_unix_local(now);
        self.log.push_back(format!("{:02}:{:02}:{:02}  {line}", t.hour, t.minute, t.second));
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }

    fn take(&mut self, e: SitlEvent) {
        match e {
            SitlEvent::Status { message, progress } => {
                // A download reports many times a second: in place, not a line each.
                if progress.is_none() || message != self.message {
                    self.say(&message);
                }
                (self.message, self.progress) = (message, progress);
            }
            SitlEvent::Started { pid, command } => {
                self.say(&format!("Simulator started (pid {pid})"));
                self.say(&command);
                self.running = true;
            }
            SitlEvent::Exited { message } => {
                self.say(&format!("Simulator ended: {message}"));
                (self.running, self.starting, self.progress) = (false, false, None);
            }
        }
    }
}

struct Shared {
    sitl: Sitl,
    /// Not the simulator's usual one (`MCS_SITL_PORT`).
    port: Option<u16>,
    hub: Arc<Hub>,
    inbox: Inbox,
    heights: Arc<dyn HeightSource>,
    state: Mutex<State>,
    /// Goes up with each start and stop: work begun for an earlier one gives up.
    turn: AtomicU64,
    /// Held while the simulator is being started or stopped.
    busy: Mutex<()>,
    ctx: egui::Context,
}

#[derive(Clone)]
pub struct Runner(Arc<Shared>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The simulators that come with MCS: `sitl` beside the program, else (run from the source) what
/// scripts/fetch-sitl.mjs fetched.
fn bundle() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MCS_SITL_BUNDLE") {
        return Some(dir.into());
    }
    let exe = std::env::current_exe().ok()?;
    let beside = exe.parent()?.join("sitl");
    let built = exe.ancestors().map(|d| d.join("packaging").join("sitl-bundle"));
    std::iter::once(beside).chain(built).find(|d| d.is_dir())
}

impl Runner {
    /// `MCS_SITL_DIR`, `MCS_SITL_BUNDLE` and `MCS_SITL_PORT` name other places (tests).
    pub fn new(hub: Arc<Hub>, inbox: Inbox, heights: Arc<dyn HeightSource>, ctx: egui::Context) -> Self {
        let root = std::env::var_os("MCS_SITL_DIR").map_or_else(Sitl::default_root, PathBuf::from);
        let sitl = Sitl::new(root);
        let port = std::env::var("MCS_SITL_PORT").ok().and_then(|p| p.parse().ok());
        Self::with(if let Some(b) = bundle() { sitl.with_bundled(b) } else { sitl }, port, hub, inbox, heights, ctx)
    }

    fn with(sitl: Sitl, port: Option<u16>, hub: Arc<Hub>, inbox: Inbox, heights: Arc<dyn HeightSource>, ctx: egui::Context) -> Self {
        Self(Arc::new(Shared {
            sitl,
            port,
            hub,
            inbox,
            heights,
            state: Mutex::default(),
            turn: AtomicU64::new(0),
            busy: Mutex::default(),
            ctx,
        }))
    }

    pub fn port(&self) -> Option<u16> {
        self.0.port
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    /// Start the simulator (instead of one running) and connect to it.
    pub fn start(&self, vehicle: &str, options: SitlOptions) {
        let turn = self.0.next_turn();
        {
            let mut s = self.state();
            s.log.clear();
            s.message.clear();
            (s.starting, s.progress) = (true, None);
            s.say(&format!("Starting {vehicle} simulator"));
        }
        let me = self.0.clone();
        self.away(move || {
            let _one = lock(&me.busy);
            if !me.is_now(turn) {
                return;
            }
            let done = catch_unwind(AssertUnwindSafe(|| start_and_connect(&me, turn, &options)));
            let done = done.unwrap_or_else(|_| Err("the simulator's thread panicked".into()));
            if !me.is_now(turn) {
                me.end();
                return;
            }
            let mut s = lock(&me.state);
            s.starting = false;
            match done {
                Ok(()) => s.say("Ready: MCS is connected to the simulator."),
                Err(e) => {
                    s.say(&format!("Failed: {e}"));
                    (s.running, s.progress) = (false, None);
                    me.inbox.say(3, format!("SITL failed: {e}"));
                }
            }
        });
    }

    pub fn stop(&self) {
        let turn = self.0.next_turn();
        {
            let mut s = self.state();
            (s.running, s.starting, s.progress) = (false, false, None);
        }
        let me = self.0.clone();
        self.away(move || {
            let _one = lock(&me.busy);
            // Else started again meanwhile: that start replaced it.
            if me.is_now(turn) {
                me.end();
            }
        });
    }

    /// End it with MCS.
    pub fn close(&self) {
        self.0.next_turn();
        self.0.sitl.stop();
    }

    fn away(&self, work: impl FnOnce() + Send + 'static) {
        let ctx = self.0.ctx.clone();
        let spawned = std::thread::Builder::new().name("simulator".into()).spawn(move || {
            work();
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            let mut s = self.state();
            s.starting = false;
            s.say(&format!("Failed: {e}"));
        }
    }
}

impl Shared {
    fn next_turn(&self) -> u64 {
        self.turn.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn is_now(&self, turn: u64) -> bool {
        self.turn.load(Ordering::SeqCst) == turn
    }

    fn take(&self, e: SitlEvent) {
        if let SitlEvent::Exited { message } = &e {
            self.inbox.say(4, format!("SITL: {message}"));
        }
        lock(&self.state).take(e);
        self.ctx.request_repaint();
    }

    fn tcp(&self) -> u16 {
        self.port.unwrap_or(SITL_TCP_PORT)
    }

    /// Stop it, its link first: nothing is left talking to a dead socket.
    fn end(&self) {
        if self.hub.link_status().description.contains(&format!(":{}", self.tcp())) {
            self.hub.disconnect();
        }
        let was_running = self.sitl.is_running();
        self.sitl.stop();
        if was_running {
            self.take(SitlEvent::Exited {
                message: "simulator stopped".into(),
            });
        }
    }
}

fn start_and_connect(me: &Arc<Shared>, turn: u64, options: &SitlOptions) -> Result<(), String> {
    let ground = |lat, lon| match me.heights.at_home(lat, lon) {
        Terrain::Height(h) => Some(h),
        Terrain::Ocean => Some(0.0),
        _ => None,
    };
    // Given up meanwhile: what a download still says is no longer shown.
    let tell = |e| {
        if me.is_now(turn) {
            me.take(e);
        }
    };
    me.sitl.start(options, &ground, &tell)?;
    let port = me.tcp();
    let status = |message: String, progress| tell(SitlEvent::Status { message, progress });
    status(format!("Waiting for the simulator to listen on TCP {port}"), None);
    let link = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port,
    };
    let deadline = Instant::now() + LISTENS_WITHIN;
    loop {
        if !me.is_now(turn) {
            return Err("stopped".into());
        }
        if !me.sitl.is_running() {
            let tail = me.sitl.log_tail(options, 15);
            let _ = me.sitl.poll_exit();
            return Err(format!("the simulator exited during startup.\n{tail}"));
        }
        if me.hub.connect(link.clone()).is_ok() {
            break;
        }
        if Instant::now() > deadline {
            me.sitl.stop();
            return Err(format!("the simulator did not open TCP {port} within {} s", LISTENS_WITHIN.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    status("Connected to simulator".into(), Some(1.0));

    // Say so when it ends by itself.
    let watched = Arc::downgrade(me);
    let spawned = std::thread::Builder::new().name("simulator-watch".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let Some(me) = watched.upgrade().filter(|me| me.is_now(turn)) else { return };
            if let Some(message) = me.sitl.poll_exit() {
                me.take(SitlEvent::Exited { message });
                return;
            }
        }
    });
    if let Err(e) = spawned {
        log::warn!("the simulator isn't watched: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heights::FakeHeights;
    use crate::sim::options::SimOptions;

    #[test]
    fn a_download_is_one_line_and_the_log_ends() {
        let mut s = State::default();
        for p in [0.0, 0.5, 1.0] {
            s.take(SitlEvent::Status {
                message: "Downloading ArduHeli simulator".into(),
                progress: Some(p),
            });
        }
        assert_eq!((s.log.len(), s.progress), (1, Some(1.0)));
        s.take(SitlEvent::Started { pid: 1, command: "x".into() });
        assert!(s.running && s.log.len() == 3);
        s.take(SitlEvent::Exited { message: "gone".into() });
        assert!(!s.running && s.progress.is_none() && s.log[3].ends_with("Simulator ended: gone"));
        (0..500).for_each(|i| s.say(&i.to_string()));
        assert_eq!(s.log.len(), LOG_LINES);
    }

    /// Everything the start needs is there but the user's own program is not: said, not downloaded.
    #[test]
    fn a_failed_start_says_why() {
        let base = std::env::temp_dir().join(format!("mcs-native-sim-{}", std::process::id()));
        // What the simulator needs beside its program (sitl.rs).
        let bin = base.join("PlaneStable");
        std::fs::create_dir_all(&bin).unwrap();
        for dll in ["cyggcc_s-seh-1", "cygiconv-2", "cygintl-8", "cygstdc++-6", "cygwin1"] {
            std::fs::write(bin.join(format!("{dll}.dll")), b"").unwrap();
        }
        let inbox = Inbox::default();
        let hub = Arc::new(Hub::new(|_| {}));
        let r = Runner::with(
            Sitl::new(base.clone()),
            Some(14819),
            hub,
            inbox,
            Arc::new(FakeHeights),
            egui::Context::default(),
        );
        let o = SimOptions {
            custom_binary: base.join("nope.exe").display().to_string(),
            ..Default::default()
        };
        r.start("Plane", o.sitl(false, r.port()));
        assert!(r.state().starting);
        let until = Instant::now() + Duration::from_secs(20);
        while r.state().starting && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let s = r.state();
        assert!(!s.starting && !s.running);
        let last = s.log.back().unwrap();
        assert!(last.contains("Failed: custom simulator not found"), "{last}");
        drop(s);
        std::fs::remove_dir_all(base).unwrap();
    }
}
