//! Starting ArduPilot's simulator, connecting to it and stopping it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use mcs_map::srtm::Terrain;
use mcs_sitl::{SitlEvent, SitlOptions, check_ports};
use mcs_ui::tr;
use mcs_vehicle::link::LinkConfig;

use super::runner::Shared;

/// The first start takes a while: the simulator makes its EEPROM.
const LISTENS_WITHIN: Duration = Duration::from_secs(60);

impl Shared {
    fn close_link(&self) {
        let port = self.port.load(Ordering::SeqCst);
        if self.hub.link_status().description.ends_with(&format!(":{port}")) {
            self.hub.disconnect();
        }
    }

    /// Stop it, its link first: nothing is left talking to a dead socket.
    pub fn end(&self) {
        self.close_link();
        let was_running = self.sitl.is_running();
        self.sitl.stop();
        if was_running {
            self.take(SitlEvent::Exited {
                message: "simulator stopped".into(),
            });
        }
    }
}

pub fn start_and_connect(me: &Arc<Shared>, turn: u64, options: &SitlOptions, port: u16) -> Result<(), String> {
    let ground = |lat, lon| match (me.heights)(lat, lon) {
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
    // The one running goes first: it may hold the port, and its link must not outlive it.
    if me.sitl.is_running() {
        me.close_link();
        me.sitl.stop();
    }
    check_ports(port, &options.extra_args)?;
    me.port.store(port, Ordering::SeqCst);
    me.sitl.start(options, &ground, &tell)?;
    let status = |message: String, progress| tell(SitlEvent::Status { message, progress });
    status(tr!("Waiting for the simulator to listen on TCP {port}", port), None);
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
    status(tr!("Connected to simulator").into(), Some(1.0));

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
