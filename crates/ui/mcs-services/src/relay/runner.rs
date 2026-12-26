//! The relay's settings put in force: on one thread, one after the other in the order they were
//! made, as opening ports takes time. What Rust refuses is undone.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use mcs_util::sync::lock;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::relay::{Relay, RelayConfig};

/// Where the settings are kept.
pub trait Keep: Send + 'static {
    fn load(&self) -> RelayConfig;
    fn save(&self, config: &RelayConfig);
}

/// In the services' settings, under the app's own key and shape.
pub struct Saved;

pub const KEY: &str = "relay.config.v1";

impl Keep for Saved {
    fn load(&self) -> RelayConfig {
        crate::store::load(KEY)
    }

    fn save(&self, config: &RelayConfig) {
        crate::store::save(KEY, config);
    }
}

enum Do {
    Configure(RelayConfig),
    Kick(String, u64),
}

#[derive(Default)]
struct State {
    /// As the page shows them; None until read.
    config: Option<RelayConfig>,
    /// Changes not in force yet.
    waiting: usize,
    error: Option<String>,
}

pub struct Runner {
    state: Arc<Mutex<State>>,
    work: Option<Sender<Do>>,
}

impl Runner {
    /// Read the settings and open their endpoints, if the relay is on; `changed`: look again.
    pub fn start(hub: Arc<Hub>, relay: Arc<Relay>, keep: impl Keep, changed: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (work, rx) = channel();
        let shared = state.clone();
        if !mcs_platform::DESKTOP {
            return Self { state, work: Some(work) };
        }
        let spawned = std::thread::Builder::new().name("relay-config".into()).spawn(move || {
            run(&relay, &keep, &changed, &shared, &rx);
            // Held until here: the Hub closes the relay as it goes, and no port opens after that.
            drop(hub);
        });
        if let Err(e) = spawned {
            log::error!("the GCS relay can't run: {e}");
            lock(&state).error = Some(e.to_string());
        }
        Self { state, work: Some(work) }
    }

    pub fn config(&self) -> Option<RelayConfig> {
        lock(&self.state).config.clone()
    }

    /// Why the last change was refused.
    pub fn error(&self) -> Option<String> {
        lock(&self.state).error.clone()
    }

    /// The last change is in force, or undone.
    pub fn settled(&self) -> bool {
        let s = lock(&self.state);
        s.config.is_some() && s.waiting == 0
    }

    pub fn set(&self, config: RelayConfig) {
        let mut s = lock(&self.state);
        s.error = None;
        if self.send(Do::Configure(config.clone())) {
            s.config = Some(config);
            s.waiting += 1;
        }
    }

    pub fn kick(&self, endpoint: &str, client: u64) {
        lock(&self.state).error = None;
        self.send(Do::Kick(endpoint.into(), client));
    }

    fn send(&self, d: Do) -> bool {
        self.work.as_ref().is_some_and(|w| w.send(d).is_ok())
    }

    /// No more changes; what runs goes on until the Hub is gone.
    pub fn stop(&mut self) {
        self.work = None;
    }
}

fn run(relay: &Relay, keep: &impl Keep, changed: &impl Fn(), state: &Mutex<State>, work: &Receiver<Do>) {
    let mut accepted = keep.load();
    if accepted.enabled
        && let Err(e) = relay.configure(&accepted)
    {
        log::warn!("the saved GCS relay settings were refused: {e}");
        lock(state).error = Some(e);
    }
    lock(state).config = Some(accepted.clone());
    changed();
    while let Ok(d) = work.recv() {
        match d {
            Do::Configure(config) => {
                keep.save(&config);
                let refused = relay.configure(&config).err();
                let mut s = lock(state);
                s.waiting -= 1;
                match refused {
                    None => accepted = config,
                    Some(e) => {
                        s.error = Some(e);
                        keep.save(&accepted);
                        // Unless changed again since: that one decides.
                        if s.waiting == 0 {
                            s.config = Some(accepted.clone());
                        }
                    }
                }
            }
            Do::Kick(endpoint, client) => {
                if let Err(e) = relay.kick(&endpoint, client) {
                    lock(state).error = Some(e);
                }
            }
        }
        changed();
    }
}
