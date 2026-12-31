//! Starting, connecting to, watching and stopping ArduPilot's simulator (src-tauri/src/sim.rs,
//! src/sim/sitlStore.ts), all off the UI thread.

use mcs_ui::shown::Shown;
use mcs_ui::tr;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use mcs_map::srtm::Terrain;
use mcs_sitl::{SITL_TCP_PORT, Sitl, SitlEvent, SitlOptions};
use mcs_util::sync::lock;
use mcs_vehicle::hub::Hub;

use super::start::start_and_connect;
use mcs_pages::messages::Inbox;
use mcs_platform::DESKTOP;

const LOG_LINES: usize = 200;

#[derive(Default)]
pub struct State {
    pub running: bool,
    pub starting: bool,
    /// The last start got as far as a connection.
    pub ready: bool,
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
                self.say(&tr!("Simulator started (pid {pid})", pid));
                self.say(&command);
                self.running = true;
            }
            SitlEvent::Exited { message } => {
                self.say(&tr!("Simulator ended: {message}", message));
                (self.running, self.starting, self.progress) = (false, false, None);
            }
        }
    }
}

/// How high the ground is at a place (degrees); may wait for a download.
pub type GroundAt = Arc<dyn Fn(f64, f64) -> Terrain + Send + Sync>;

pub(super) struct Shared {
    pub sitl: Sitl,
    /// Instead of the one in the options (`MCS_SITL_PORT`).
    forced_port: Option<u16>,
    /// Where the simulator last started listens: the options may have changed since.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub port: AtomicU16,
    pub hub: Arc<Hub>,
    inbox: Inbox,
    pub heights: GroundAt,
    state: Mutex<State>,
    /// Goes up with each start and stop: work begun for an earlier one gives up.
    turn: AtomicU64,
    /// Held while the simulator is being started or stopped.
    busy: Mutex<()>,
    shown: Shown,
}

#[derive(Clone)]
pub struct Runner(Arc<Shared>);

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

/// The ArduPilot commits the simulators that come with MCS were built from; none without them. Reads a
/// file.
pub fn bundled_commits() -> Vec<String> {
    let text = bundle().and_then(|d| std::fs::read_to_string(d.join("VERSION.txt")).ok());
    commits(&text.unwrap_or_default())
}

/// Of VERSION.txt (scripts/fetch-sitl.mjs): a line for each program, "ArduPlane V4.7.3 (7881f752)".
fn commits(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    for line in text.lines() {
        let commit = line.trim().strip_suffix(')').and_then(|l| l.rsplit_once('(')).map(|l| l.1);
        let commit = commit.filter(|c| c.len() >= 7 && c.bytes().all(|b| b.is_ascii_hexdigit())).map(String::from);
        if let Some(c) = commit.filter(|c| !all.contains(c)) {
            all.push(c);
        }
    }
    all
}

impl Runner {
    /// `MCS_SITL_DIR`, `MCS_SITL_BUNDLE` and `MCS_SITL_PORT` name other places (tests).
    pub fn new(hub: Arc<Hub>, inbox: Inbox, heights: GroundAt, shown: Shown) -> Self {
        let root = std::env::var_os("MCS_SITL_DIR").map_or_else(Sitl::default_root, PathBuf::from);
        let sitl = Sitl::new(root);
        let port = std::env::var("MCS_SITL_PORT").ok().and_then(|p| p.parse().ok());
        Self::with(
            if let Some(b) = bundle() { sitl.with_bundled(b) } else { sitl },
            port,
            hub,
            inbox,
            heights,
            shown,
        )
    }

    fn with(sitl: Sitl, port: Option<u16>, hub: Arc<Hub>, inbox: Inbox, heights: GroundAt, shown: Shown) -> Self {
        Self(Arc::new(Shared {
            sitl,
            forced_port: port,
            port: AtomicU16::new(SITL_TCP_PORT),
            hub,
            inbox,
            heights,
            // The web demo's plane is in the air from the start.
            state: Mutex::new(State {
                running: !DESKTOP,
                ..Default::default()
            }),
            turn: AtomicU64::new(0),
            busy: Mutex::default(),
            shown,
        }))
    }

    pub fn forced_port(&self) -> Option<u16> {
        self.0.forced_port
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    /// Start the simulator (instead of one running) and connect to it, on TCP `port`
    /// (which `options` tell it).
    pub fn start(&self, vehicle: &str, options: SitlOptions, port: u16) {
        let turn = self.0.next_turn();
        {
            let mut s = self.state();
            s.log.clear();
            s.message.clear();
            (s.starting, s.ready, s.progress) = (true, false, None);
            s.say(&tr!("Starting {vehicle} simulator", vehicle));
        }
        let me = self.0.clone();
        self.away(move || {
            let _one = lock(&me.busy);
            if !me.is_now(turn) {
                return;
            }
            let done = catch_unwind(AssertUnwindSafe(|| start_and_connect(&me, turn, &options, port)));
            let done = done.unwrap_or_else(|_| Err("the simulator's thread panicked".into()));
            if !me.is_now(turn) {
                me.end();
                return;
            }
            let mut s = lock(&me.state);
            s.starting = false;
            match done {
                Ok(()) => {
                    s.ready = true;
                    s.say(tr!("Ready: MCS is connected to the simulator."));
                }
                Err(e) => {
                    s.say(&tr!("Failed: {error}", error = e));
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
        let shown = self.0.shown.clone();
        let spawned = mcs_platform::spawn("simulator", move || {
            work();
            shown.request_repaint();
        });
        if let Err(e) = spawned {
            let mut s = self.state();
            s.starting = false;
            s.say(&tr!("Failed: {error}", error = e));
        }
    }
}

impl Shared {
    fn next_turn(&self) -> u64 {
        self.turn.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn is_now(&self, turn: u64) -> bool {
        self.turn.load(Ordering::SeqCst) == turn
    }

    pub fn take(&self, e: SitlEvent) {
        if let SitlEvent::Exited { message } = &e {
            self.inbox.say(4, format!("SITL: {message}"));
        }
        lock(&self.state).take(e);
        self.shown.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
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
            Arc::new(|_, _| Terrain::Height(900.0)),
            Shown::default(),
        );
        let o = SimOptions {
            custom_binary: base.join("nope.exe").display().to_string(),
            ..Default::default()
        };
        let port = r.forced_port().unwrap();
        r.start("Plane", o.sitl(false, port), port);
        assert!(r.state().starting);
        let until = Instant::now() + Duration::from_secs(20);
        while r.state().starting && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let s = r.state();
        assert!(!s.ready);
        assert!(!s.starting && !s.running);
        let last = s.log.back().unwrap();
        assert!(last.contains("Failed: custom simulator not found"), "{last}");
        drop(s);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_commits_of_the_simulators_that_come_with_mcs() {
        let same = "ArduPlane V4.7.3 (7881f752)\r\nArduCopter V4.7.3 (7881f752)\r\nArduRover V4.6.0 (0a1b2c3d)\r\n";
        assert_eq!(commits(same), ["7881f752", "0a1b2c3d"]);
        assert!(commits("ArduPlane.exe: version unknown\r\nArduCopter V4.7.3 (beta)\r\n").is_empty());
    }
}
