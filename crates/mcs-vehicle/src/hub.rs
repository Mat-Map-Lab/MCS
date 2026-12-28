//! The hub ties a [`Link`] to per-vehicle state and exposes the operations the UI calls.
//!
//! The UI never touches the link directly. It:
//!   * polls [`Hub::snapshot`] at a fixed rate (cheap: the lock is held only for a clone), and
//!   * receives [`HubEvent`]s (status text, command acks, link changes) through a callback.
//!
//! Multiple vehicles on one link are tracked by system id.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, TryLockError, Weak, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mavlink::MavHeader;
#[allow(deprecated)]
use mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavDataStream, MavMessage};
use serde::Serialize;

use crate::adsb::{AdsbAircraft, Traffic};
use crate::calibration::{AccelCalStep, SetupCommand};
use crate::graphs::{self, GraphRequest, GraphSamples, Graphs, RateAnswer};
use crate::inspector::Inspector;
use crate::link::{CLOSE_WAIT, Link, LinkConfig, LinkEvent, Opened};
use crate::link_stats::{LinkStats, LinkStatsSnapshot};
use crate::link_tap::{LinkTap, TapSender};
use crate::modes::{self, Firmware};
use crate::open_log::{self, OpenLog};
use crate::params;
use crate::playback::{LogClock, Player};
use crate::reconnect::{self, Lost, Reconnect};
use crate::sources::Sources;
use crate::terrain::{TerrainServer, TerrainSource};
use crate::texts::{Joiner, Text};
use crate::tlog::Recorder;
use crate::vehicle::{self, VehicleState};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusText {
    pub sysid: u8,
    /// 0 emergency … 7 debug (MAV_SEVERITY).
    pub severity: u8,
    pub text: String,
    /// Unix time in ms.
    pub time: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAck {
    pub sysid: u8,
    pub command: String,
    pub result: String,
    pub accepted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkStatus {
    /// Which link ([`Hub::link_id`]): changes whenever a link opens or closes, so a page can
    /// tell its files and targets came from another link.
    pub link: u64,
    pub connected: bool,
    pub description: String,
    /// Set when the link dropped by itself.
    pub error: Option<String>,
    /// The link is a telemetry log played back: nothing is sent, the vehicles are recorded ones.
    pub playback: bool,
    /// The link dropped by itself and MCS opens it again when its port is back (`crate::reconnect`).
    pub reconnecting: bool,
}

/// Events pushed to the UI as they happen.
#[derive(Debug, Clone)]
pub enum HubEvent {
    StatusText(StatusText),
    CommandAck(CommandAck),
    Link(LinkStatus),
    /// A new vehicle appeared on the link.
    VehicleFound {
        sysid: u8,
    },
    /// A message from MCS itself about a vehicle (terrain it can't send), for the Messages panel.
    GcsMessage(StatusText),
}

/// What the UI gets on every tick.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Changes whenever any telemetry changed; lets the poller skip identical frames.
    pub version: u64,
    /// The link the vehicles were heard on (`LinkStatus.link`): until a snapshot of a new link
    /// arrives, what the UI holds are the old link's vehicles.
    pub link: u64,
    pub vehicles: Vec<VehicleState>,
    /// Every system / component heard on the link except ground stations, by system id then
    /// component id: the connection bar's vehicle list (an autopilot, its ADS-B receiver, a
    /// MAVLink radio such as mLRS…), whose parameters VEHICLE can read.
    pub components: Vec<LinkComponent>,
    /// While a log plays: the moment shown, ms after the log's start (the player's position, as
    /// `PlaybackStatus::position` but read with this snapshot: the flight track times its points
    /// by it, so a seek back takes off only what came after). None on a live link.
    pub playback_ms: Option<f64>,
}

/// A system / component heard on the link (Mission Planner's sysid list).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkComponent {
    pub sysid: u8,
    pub compid: u8,
    /// What it is, for display only: its heartbeat's MAV_TYPE without `MAV_TYPE_` (`QUADROTOR`,
    /// `ADSB`), else its MAV_COMPONENT name without `MAV_COMP_ID_` (`TELEMETRY_RADIO`, `ALL`),
    /// else `COMPONENT 42`.
    pub name: String,
    /// The autopilot of a vehicle on the link (the one whose telemetry the HUD shows).
    pub autopilot: bool,
}

/// What the hub remembers of a component: its heartbeat's MAV_TYPE, once one arrived.
type ComponentTypes = BTreeMap<(u8, u8), Option<apm::MavType>>;

/// MAV_COMP_ID_MISSIONPLANNER: what ground stations (MCS included) send as.
const GCS_COMPID: u8 = 190;

fn component_name(compid: u8, mav_type: Option<apm::MavType>) -> String {
    use num_traits::FromPrimitive;
    match mav_type {
        Some(t) if t != apm::MavType::MAV_TYPE_GENERIC => format!("{t:?}").trim_start_matches("MAV_TYPE_").to_string(),
        _ => match apm::MavComponent::from_u8(compid) {
            Some(c) => format!("{c:?}").trim_start_matches("MAV_COMP_ID_").to_string(),
            None => format!("COMPONENT {compid}"),
        },
    }
}

/// The open link. Locked only to look or change it, never while something is sent: the window looks
/// every frame, and a driver can hold a write for seconds.
pub(crate) type LinkSlot = Arc<Mutex<Option<Arc<Link>>>>;

pub(crate) fn current(slot: &LinkSlot) -> Option<Arc<Link>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// A link as its own threads reach it: empty until it is installed, and never the next one, which
/// may be open before a thread the driver held goes on.
type OwnLink = Arc<OnceLock<Weak<Link>>>;

fn own(link: &OwnLink) -> Option<Arc<Link>> {
    link.get()?.upgrade()
}

/// Run `f`, but go on without it after `wait`: it sends, which a driver can hold for long.
fn at_most(wait: Duration, f: impl FnOnce() + Send + 'static) {
    if cfg!(target_arch = "wasm32") {
        return f(); // no threads there, and nothing that blocks
    }
    let (done, ended) = mpsc::channel::<()>();
    let spawned = std::thread::Builder::new().name("link-closing".into()).spawn(move || {
        let _done = done;
        f()
    });
    match spawned {
        Ok(_) => {
            if ended.recv_timeout(wait) == Err(mpsc::RecvTimeoutError::Timeout) {
                log::warn!("closing the link without its last messages: its driver doesn't take them");
            }
        }
        Err(e) => log::error!("the link's last messages were not sent: {e}"),
    }
}

/// How often to re-send stream requests while a vehicle seems to send no telemetry.
const STREAM_RETRY: Duration = Duration::from_secs(5);
/// RC_CHANNELS rate normally, and while VEHICLE > Radio Calibration is shown.
const RC_NORMAL_HZ: u16 = 2;
const RC_FAST_HZ: u16 = 10;
/// Asking a vehicle for AUTOPILOT_VERSION: how often, and how many times before giving up (old
/// firmware may never answer; the version banner text is then the fallback).
const VERSION_RETRY: Duration = Duration::from_secs(3);
const VERSION_TRIES: u8 = 5;

struct Shared {
    /// Counts links opened and closed: [`Hub::send_on`] sends only on the link it names.
    link_id: AtomicU64,
    vehicles: RwLock<BTreeMap<u8, VehicleState>>,
    version: AtomicU64,
    sink: Arc<dyn Fn(HubEvent) + Send + Sync>,
    /// Who else hears all that passes on the link: the GCS relay. Set once ([`Hub::set_tap`]).
    tap: OnceLock<Arc<dyn LinkTap>>,
    /// When we last asked each vehicle for its telemetry streams.
    streams_requested: Mutex<BTreeMap<u8, Instant>>,
    /// When we last asked each vehicle for its firmware version, and how many times.
    version_requested: Mutex<BTreeMap<u8, (Instant, u8)>>,
    /// When we last asked each ArduPlane for TECS_SYNAIRSPEED (HUD airspeed source), and how
    /// many times (same pace and limit as the version).
    param_requested: Mutex<BTreeMap<u8, (Instant, u8)>>,
    link_status: Mutex<LinkStatus>,
    /// Protocol helpers (mission transfer, later params) waiting for specific messages.
    subscribers: Mutex<Vec<Subscriber>>,
    next_sub_id: AtomicU64,
    /// The long texts still taking pieces. Never held while a text is passed on.
    texts: Mutex<Joiner>,
    /// Recent STATUSTEXT (sysid, arrival, text), newest last: logic functions' "message contains".
    recent_texts: Mutex<VecDeque<(u8, Instant, String)>>,
    /// The mission commands (MAV_CMD) on each vehicle, as last read from / written to it.
    missions: Mutex<BTreeMap<u8, Vec<u16>>>,
    /// ADS-B traffic reported by any system on the link (ADSB_VEHICLE).
    traffic: Mutex<Traffic>,
    /// Every component heard (ground stations included, marked by their MAV_TYPE).
    components: Mutex<ComponentTypes>,
    /// What the HUD's user items can show. Locked after `vehicles`, never before.
    sources: Mutex<Sources>,
    /// Recent samples of the values the UI graphs. Locked after `sources`, never before.
    graphs: Graphs,
    /// What a live link's samples count their time from.
    started: Instant,
    /// The vehicles' terrain requests and what was sent for them.
    terrain: TerrainServer,
    /// Setup commands waiting for the vehicle's answer (sysid, MAV_CMD): answers name only the
    /// command, so a second of the same kind to the same vehicle waits its turn (is refused).
    setup_waiting: Mutex<BTreeSet<(u8, u32)>>,
}

/// A setup command waiting for its answer, in [`Shared::setup_waiting`] until dropped.
struct SetupWaiting<'a> {
    set: &'a Mutex<BTreeSet<(u8, u32)>>,
    key: (u8, u32),
}

impl<'a> SetupWaiting<'a> {
    fn take(set: &'a Mutex<BTreeSet<(u8, u32)>>, key: (u8, u32)) -> Result<Self, String> {
        if !set.lock().unwrap_or_else(|e| e.into_inner()).insert(key) {
            return Err("the same command to this vehicle is still waiting for its answer".into());
        }
        Ok(Self { set, key })
    }
}

impl Drop for SetupWaiting<'_> {
    fn drop(&mut self) {
        self.set.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
    }
}

impl Shared {
    /// The samples' clock on a live link.
    fn live_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
}

/// How long [`Hub::recent_texts`] remembers a message.
const RECENT_TEXTS_KEEP: Duration = Duration::from_secs(10);

/// Why [`Hub::play_log`] refused: a log never replaces a vehicle link.
pub const NO_LOG_OVER_A_VEHICLE: &str = "A vehicle is connected: disconnect it to play a log.";

type MessageFilter = Box<dyn Fn(&MavHeader, &MavMessage) -> bool + Send>;

struct Subscriber {
    id: u64,
    filter: MessageFilter,
    tx: mpsc::Sender<(MavHeader, MavMessage)>,
}

/// Receives copies of incoming messages matching a filter, until dropped. Used by request /
/// response protocols (mission transfer) that run on their own thread and wait for replies.
pub struct Subscription {
    id: u64,
    rx: mpsc::Receiver<(MavHeader, MavMessage)>,
    shared: Arc<Shared>,
}

impl Subscription {
    /// Next matching message, or `None` after `timeout`.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<(MavHeader, MavMessage)> {
        self.rx.recv_timeout(timeout).ok()
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.shared
            .subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|s| s.id != self.id);
    }
}

/// Record and announce a link state change.
fn emit_link(shared: &Shared, mut status: LinkStatus) {
    status.link = shared.link_id.load(Ordering::SeqCst);
    let was_connected = std::mem::replace(&mut *shared.link_status.lock().unwrap_or_else(PoisonError::into_inner), status.clone()).connected;
    match (&status.connected, &status.error) {
        (true, _) => log::info!("connected: {}", status.description),
        (false, Some(e)) => log::warn!("link {} lost: {e}", status.description),
        // Closing a link that was already lost (by the next connect) is not news.
        (false, None) if was_connected => log::info!("disconnected: {}", status.description),
        (false, None) => {}
    }
    (shared.sink)(HubEvent::Link(status));
}

/// Forget everything learned from the link (it closed, or a log played jumped elsewhere).
fn clear_state(shared: &Shared) {
    shared.vehicles.write().unwrap_or_else(PoisonError::into_inner).clear();
    shared.streams_requested.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.version_requested.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.param_requested.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.missions.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.texts.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.recent_texts.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.traffic.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.components.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.sources.lock().unwrap_or_else(PoisonError::into_inner).clear();
    shared.graphs.clear();
    shared.terrain.reset();
    if let Some(tap) = shared.tap.get() {
        tap.cleared();
    }
    shared.version.fetch_add(1, Ordering::Relaxed);
}

/// Something was heard on the link open now.
fn heard_any(shared: &Shared) -> bool {
    !shared.components.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
}

/// Where a link being opened is: its reader runs before it is announced.
enum Opening {
    Pending,
    Failed(String),
    Announced,
}

pub struct Hub {
    shared: Arc<Shared>,
    link: LinkSlot,
    /// Held through a connect or disconnect: one at a time, so the targets a link reports are
    /// only ever seen with that link installed (or none, where `send_on` fails).
    switching: Mutex<()>,
    /// Held while the reconnect thread opens a port, without `switching`, so a disconnect never
    /// waits for it. Taken before `switching`, or only tried with it held.
    reopening: Mutex<()>,
    /// Counts link changes (opened, closed, or a disconnect with none open): a log read before
    /// `switching` is taken opens only if the link didn't change meanwhile.
    switches: AtomicU64,
    /// Every message type in and out of the link (the MAVLink Inspector).
    inspector: Arc<Inspector>,
    /// Bytes, packets, losses and radio levels of the open link (the Link Stats panel).
    link_stats: Arc<LinkStats>,
    /// Where telemetry logs are recorded (None: not recorded).
    log_dir: Mutex<Option<PathBuf>>,
    /// The telemetry log of the open link, while one is recorded.
    recorder: Mutex<Option<Arc<Recorder>>>,
    pub(crate) reconnect: Arc<Reconnect>,
    /// Run just before MCS closes the open link, while it still works (`switching` held): the
    /// joystick sends its release here (once the link is gone, nothing reaches the vehicle).
    closing: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Hub {
    pub fn new(sink: impl Fn(HubEvent) + Send + Sync + 'static) -> Self {
        let sink: Arc<dyn Fn(HubEvent) + Send + Sync> = Arc::new(sink);
        let link: LinkSlot = Arc::new(Mutex::new(None));
        Self {
            shared: Arc::new(Shared {
                vehicles: RwLock::new(BTreeMap::new()),
                version: AtomicU64::new(0),
                sink,
                tap: OnceLock::new(),
                streams_requested: Mutex::new(BTreeMap::new()),
                version_requested: Mutex::new(BTreeMap::new()),
                param_requested: Mutex::new(BTreeMap::new()),
                link_id: AtomicU64::new(0),
                link_status: Mutex::new(LinkStatus {
                    link: 0,
                    connected: false,
                    description: String::new(),
                    error: None,
                    playback: false,
                    reconnecting: false,
                }),
                subscribers: Mutex::new(Vec::new()),
                next_sub_id: AtomicU64::new(1),
                texts: Mutex::default(),
                recent_texts: Mutex::new(VecDeque::new()),
                missions: Mutex::new(BTreeMap::new()),
                traffic: Mutex::new(Traffic::new()),
                components: Mutex::new(BTreeMap::new()),
                sources: Mutex::default(),
                graphs: Graphs::default(),
                started: Instant::now(),
                terrain: TerrainServer::default(),
                setup_waiting: Mutex::default(),
            }),
            link,
            switching: Mutex::new(()),
            reopening: Mutex::new(()),
            switches: AtomicU64::new(0),
            inspector: Arc::new(Inspector::new()),
            link_stats: Arc::new(LinkStats::new()),
            log_dir: Mutex::new(None),
            recorder: Mutex::new(None),
            reconnect: Arc::default(),
            closing: Mutex::new(None),
        }
    }

    /// Record a telemetry log of every link opened from now on into `dir` (None: don't). A log
    /// being recorded goes on until its link closes.
    pub fn set_log_dir(&self, dir: Option<PathBuf>) {
        *self.log_dir.lock().unwrap_or_else(PoisonError::into_inner) = dir;
    }

    /// The folder telemetry logs are recorded into (None: not recording).
    pub fn log_dir(&self) -> Option<PathBuf> {
        self.log_dir.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The telemetry log being recorded now.
    pub fn recording(&self) -> Option<PathBuf> {
        self.recorder.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|r| r.path())
    }

    /// The log being played back, when the link is one.
    pub fn playback(&self) -> Option<Arc<Player>> {
        current(&self.link).and_then(|l| l.player().cloned())
    }

    /// Start a telemetry log for a link that is opening, if logs are recorded.
    fn start_recording(&self) -> Option<Arc<Recorder>> {
        let dir = self.log_dir.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
        match Recorder::create(&dir, &mcs_util::local_time::now().file_stamp()) {
            Ok(r) => {
                log::info!("recording a telemetry log");
                Some(Arc::new(r))
            }
            Err(e) => {
                log::warn!("telemetry log not recorded: {e}");
                (self.shared.sink)(HubEvent::GcsMessage(StatusText {
                    sysid: 0,
                    severity: 4,
                    text: format!("Telemetry log not recorded: {e} ({})", dir.display()),
                    time: now_ms(),
                }));
                None
            }
        }
    }

    /// Close the telemetry log being recorded, filed under the vehicle it recorded.
    fn finish_recording(&self) {
        let Some(rec) = self.recorder.lock().unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        let vehicle = self
            .shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .next()
            .map(|v| (component_name(v.compid, num_traits::FromPrimitive::from_u8(v.mav_type)), v.sysid));
        let messages = rec.count();
        match rec.finish(vehicle.as_ref().map(|(kind, sysid)| (kind.as_str(), *sysid))) {
            Some(_) => log::info!("telemetry log saved ({messages} messages)"),
            None => log::info!("telemetry log deleted: no vehicle was heard"),
        }
    }

    /// Where ground heights come from to answer the vehicles' terrain requests (TERRAIN_REQUEST);
    /// None: they go unanswered.
    pub fn set_terrain_source(&self, source: Option<TerrainSource>) {
        self.shared.terrain.set_source(source);
    }

    /// Tell `tap` of every message on the link from now on. There is one, for good: false when
    /// there was one already. Set it before a link opens, or it misses what was said before.
    #[must_use]
    pub fn set_tap(&self, tap: Arc<dyn LinkTap>) -> bool {
        self.shared.tap.set(tap).is_ok()
    }

    /// What the tap sends with.
    pub fn tap_sender(&self) -> TapSender {
        TapSender {
            link: self.link.clone(),
            sink: self.shared.sink.clone(),
        }
    }

    /// A parameter list read without PARAM_VALUEs on the link (MAVFTP): the GCS relay answers
    /// from it. Ignored when `link` ([`Hub::link_id`] before the read) is no longer the open one.
    /// `started`: when the read began; a value the vehicle reported after that is kept.
    pub fn remember_params(&self, link: u64, started: Instant, sysid: u8, compid: u8, values: Vec<apm::PARAM_VALUE_DATA>) {
        let slot = self.link.lock().unwrap_or_else(PoisonError::into_inner);
        if self.shared.link_id.load(Ordering::SeqCst) == link && slot.is_some() {
            // The values telemetry uses (they came by no PARAM_VALUE the vehicle state saw).
            let mut changed = false;
            if let Some(v) = self
                .shared
                .vehicles
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .get_mut(&sysid)
                .filter(|v| v.compid == compid)
            {
                for p in &values {
                    let value = params::decode_value(v.firmware, p.param_value, p.param_type);
                    changed |= v.apply_param_observed(&params::id_str(&p.param_id), value, started);
                }
            }
            if changed {
                // Consumers that publish only on a new version (plugin services) see it now.
                self.shared.version.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(tap) = self.shared.tap.get() {
                tap.params_read(sysid, compid, values);
            }
        }
    }

    /// The messages seen on the link (since it opened), for the MAVLink Inspector.
    pub fn inspector(&self) -> &Inspector {
        &self.inspector
    }

    /// The open link's stats up to now (the log's time while one plays).
    pub fn link_stats(&self) -> LinkStatsSnapshot {
        let now = self.playback().map(|p| p.now_ms()).unwrap_or_else(|| self.shared.live_ms());
        self.link_stats.snapshot(now)
    }

    /// Start the link stats over (the panel's Reset) if they are still the counting `epoch` the
    /// panel showed; false when another started since (a newer link's numbers stay).
    pub fn reset_link_stats(&self, epoch: u64) -> bool {
        self.link_stats.reset(epoch)
    }

    /// Open a link, replacing any existing one.
    pub fn connect(&self, config: LinkConfig) -> Result<(), String> {
        self.connect_if(config, |_| Ok(()), |_| {})
    }

    /// Play the log at `path` from `position` seconds on its axis (`playing` false: paused
    /// there). It replaces a log playing or no link, never a vehicle link: one open, or one
    /// waited for to come back, refuses it, checked with no link change possible, so a vehicle
    /// connected while the log was read stays. The player starts at `position` before any other
    /// connect can replace it.
    pub fn play_log(&self, path: &Path, position: f64, playing: bool) -> Result<(), String> {
        let config = LinkConfig::Tlog {
            path: path.display().to_string(),
        };
        self.connect_if(
            config,
            |hub| {
                let vehicle = hub
                    .link
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_ref()
                    .is_some_and(|l| !l.config.is_playback());
                if vehicle || hub.reconnect.waiting().is_some() {
                    return Err(NO_LOG_OVER_A_VEHICLE.into());
                }
                Ok(())
            },
            |hub| {
                if let Some(p) = hub.playback() {
                    p.seek(position);
                    if playing { p.set_playing(true) } else { p.hold() }
                }
            },
        )
    }

    /// [`connect`](Self::connect) if `check` passes, run with no link change possible (a
    /// refusal leaves the link as it was); then `opened`, still with none possible.
    fn connect_if(&self, config: LinkConfig, check: impl FnOnce(&Hub) -> Result<(), String>, opened: impl FnOnce(&Hub)) -> Result<(), String> {
        // A log is read (a .bin converted) before the link changes, not while other connects
        // and disconnects wait: the open link stays open until the log is ready. A log that
        // can't be read changes nothing (other requests waiting go on as before).
        let seen = self.switches.load(Ordering::SeqCst);
        let log = match &config {
            // The log REVIEW has open already is shared, not read again; a .bin's playback is made
            // here (an error when it has nothing to play).
            LinkConfig::Tlog { path } => Some(open_log::open(Path::new(path)).and_then(|l| l.playback().map(|_| l)).map_err(|e| {
                log::warn!("could not open {}: {e}", config.describe());
                format!("{}: {e}", config.describe())
            })?),
            _ => None,
        };
        // The reconnect thread may be opening this very port, and lets it go once it is done.
        let _port = reconnect::comes_back(&config).then(|| self.reopening.lock().unwrap_or_else(PoisonError::into_inner));
        let _one = self.lock_switching();
        if log.is_some() && self.switches.load(Ordering::SeqCst) != seen {
            // Another connect or disconnect changed the link while the log was read: it stands.
            log::info!("{}: not opened, the link changed while it was read", config.describe());
            return Err(format!("{}: not opened, the connection changed while the log was read", config.describe()));
        }
        check(self)?;
        self.disconnect_now();
        self.open(config, log, None)?;
        opened(self);
        Ok(())
    }

    fn lock_switching(&self) -> MutexGuard<'_, ()> {
        self.switching.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Open a link (`switching` held, no link open); a log to play already read, or read here.
    /// `opened`: its transport, if open already.
    fn open(&self, config: LinkConfig, log: Option<Arc<OpenLog>>, opened: Option<Opened>) -> Result<(), String> {
        let description = config.describe();
        let shared = self.shared.clone();
        let own_link = OwnLink::default();
        let mine = own_link.clone();
        let lost = {
            let (shared, description, reconnect, config) = (self.shared.clone(), description.clone(), self.reconnect.clone(), config.clone());
            let playback = config.is_playback();
            move |err: String| {
                let heard = heard_any(&shared);
                emit_link(
                    &shared,
                    LinkStatus {
                        link: 0, // set by emit_link
                        connected: false,
                        description: description.clone(),
                        error: Some(err),
                        playback,
                        reconnecting: reconnect.link_lost(&config, heard),
                    },
                )
            }
        };
        // A link that fails before it is announced: reported after "connected", never before it.
        let opening = Arc::new(Mutex::new(Opening::Pending));
        let (lost_for_cb, opening_for_cb) = (lost.clone(), opening.clone());
        let (inspector, sent_to) = (self.inspector.clone(), self.inspector.clone());
        // A new link starts with an empty inspector (the old one's messages stay until then).
        self.inspector.clear();
        self.link_stats.clear();
        let (stats_in, stats_out, stats_restart) = (self.link_stats.clone(), self.link_stats.clone(), self.link_stats.clone());
        let clock = self.shared.clone();
        let playback = config.is_playback();
        // A log isn't recorded while one plays.
        let recorder = if playback { None } else { self.start_recording() };
        let (rec_in, rec_out) = (recorder.clone(), recorder.clone());

        let link = Link::open(
            config,
            log,
            opened,
            move |ev| match ev {
                LinkEvent::Message(h, m) => {
                    if let Some(r) = &rec_in {
                        r.record(&h, &m);
                    }
                    inspector.record(&h, &m);
                    stats_in.received(&h, &m, shared.live_ms());
                    if let Some(tap) = shared.tap.get() {
                        tap.received(&h, &m);
                    }
                    handle_message(&shared, &mine, playback, &h, &m)
                }
                // A played log's message: neither recorded nor shared with other ground stations
                // (nothing could be sent to it).
                LinkEvent::Played(h, m, played) => {
                    inspector.record(&h, &m);
                    // Link Stats: the log's traffic each way, at its recorded time; not the state
                    // a seek rebuilds from before the new moment (old, and out of order).
                    if !played.catch_up {
                        if played.from_gcs {
                            stats_in.sent(&m, played.at_ms);
                        } else {
                            stats_in.received(&h, &m, played.at_ms);
                        }
                    }
                    handle_message(&shared, &mine, playback, &h, &m)
                }
                LinkEvent::Failed(err) => {
                    let rest = shared.texts.lock().unwrap_or_else(PoisonError::into_inner).rest();
                    pass_on(&shared, rest);
                    let mut opening = opening_for_cb.lock().unwrap_or_else(PoisonError::into_inner);
                    match *opening {
                        Opening::Announced => lost_for_cb(err),
                        _ => *opening = Opening::Failed(err),
                    }
                }
                LinkEvent::Restart => {
                    stats_restart.clear();
                    clear_state(&shared)
                }
                LinkEvent::History(h, m) => shared.sources.lock().unwrap_or_else(PoisonError::into_inner).history(&h, &m),
            },
            Arc::new(move |h, m| {
                if let Some(r) = &rec_out {
                    r.record(h, m);
                }
                if let Some(tap) = clock.tap.get() {
                    tap.sent(h, m);
                }
                stats_out.sent(m, clock.live_ms());
                // Once a second, also when the vehicle has gone silent.
                if matches!(m, MavMessage::HEARTBEAT(_)) {
                    pass_on_overdue(&clock, clock.live_ms());
                }
                sent_to.record(h, m)
            }),
        )
        .map_err(|e| {
            log::warn!("could not open {description}: {e}");
            if let Some(r) = &recorder {
                r.finish(None);
            }
            if e.kind() == std::io::ErrorKind::AddrInUse {
                format!(
                    "{description}: that port is already in use by another program \
                     (Mission Planner or another GCS may be listening on it)"
                )
            } else {
                format!("{description}: {e}")
            }
        })?;

        {
            let link = Arc::new(link);
            let mut slot = self.link.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = own_link.set(Arc::downgrade(&link));
            *slot = Some(link);
            self.shared.link_id.fetch_add(1, Ordering::SeqCst);
            self.switches.fetch_add(1, Ordering::SeqCst);
        }
        *self.recorder.lock().unwrap_or_else(PoisonError::into_inner) = recorder;
        let mut opening = opening.lock().unwrap_or_else(PoisonError::into_inner);
        emit_link(
            &self.shared,
            LinkStatus {
                link: 0,
                connected: true,
                description,
                error: None,
                playback,
                reconnecting: false,
            },
        );
        if let Opening::Failed(err) = std::mem::replace(&mut *opening, Opening::Announced) {
            lost(err);
        }
        Ok(())
    }

    /// Current link state (for a UI that (re)starts and missed earlier events).
    pub fn link_status(&self) -> LinkStatus {
        self.shared.link_status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The settings of the link open now (DroneCAN's SLCAN takes over its serial port).
    pub fn link_config(&self) -> Option<LinkConfig> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|l| l.config.clone())
    }

    /// Close the link, or stop waiting for one that dropped. Takes about [`CLOSE_WAIT`] at most,
    /// also when the driver holds a message (a board on USB that restarts).
    pub fn disconnect(&self) {
        let _one = self.lock_switching();
        self.disconnect_now();
    }

    /// `f` runs just before MCS closes the open link (disconnect, a new link, SITL stopped),
    /// while it still works.
    pub fn on_link_closing(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.closing.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(f));
    }

    /// Hand the open link's port to something else (DroneCAN's SLCAN through the autopilot): the
    /// closing hook runs first, while the link still speaks MAVLink, then `f` (its last
    /// messages on the link), then the link closes if `f` succeeded. No link change and no
    /// [`with_steady_link`](Self::with_steady_link) start in between: nothing starts sending
    /// after the hook ran and before the port stops being MAVLink.
    pub fn take_over_link<T>(&self, f: impl FnOnce(&Hub) -> Result<T, String>) -> Result<T, String> {
        self.take_over_link_if(|_| Ok(()), f)
    }

    /// [`take_over_link`](Self::take_over_link), only if `check` passes: it runs first, with no
    /// link change possible, before the closing hook (which stops what sends on the link, such as
    /// the joystick), so a refused takeover leaves the link as it was.
    pub fn take_over_link_if<T>(&self, check: impl FnOnce(&Hub) -> Result<(), String>, f: impl FnOnce(&Hub) -> Result<T, String>) -> Result<T, String> {
        let _one = self.lock_switching();
        check(self)?;
        if let Some(hook) = self.closing_hook() {
            hook();
        }
        let out = f(self)?;
        self.disconnect_now();
        Ok(out)
    }

    /// The closing hook, if a link is open.
    fn closing_hook(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        current(&self.link).and_then(|_| self.closing.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }

    /// Run `f` with the open link's id, with no connect or disconnect in between (they wait):
    /// what starts sending on a link can't slip in after that link's closing hook ran. Refused
    /// while a link is opening or closing.
    pub fn with_steady_link<T>(&self, f: impl FnOnce(u64) -> Result<T, String>) -> Result<T, String> {
        let _one = match self.switching.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return Err("the link is opening or closing: try again".into()),
        };
        f(self.link_id())
    }

    fn disconnect_now(&self) {
        self.switches.fetch_add(1, Ordering::SeqCst);
        // What is sent last gets half of the wait, the threads the rest.
        let started = Instant::now();
        let to_send = || (CLOSE_WAIT / 2).saturating_sub(started.elapsed());
        if let Some(hook) = self.closing_hook() {
            at_most(to_send(), move || hook());
        }
        let waited_for = self.reconnect.take();
        let old = {
            let mut slot = self.link.lock().unwrap_or_else(PoisonError::into_inner);
            self.shared.link_id.fetch_add(1, Ordering::SeqCst);
            slot.take()
        };
        if let Some(link) = old {
            // The vehicle's own message rates again: it may go on sending to a radio.
            let raised = self.shared.graphs.take_raised().into_iter();
            let usual: Vec<_> = raised
                .filter_map(|(sysid, msg)| {
                    let (cmd, p) = graphs::rate_command(msg, 0);
                    let (compid, _) = self.vehicle_target(sysid).ok()?;
                    Some(command_long_msg(sysid, compid, cmd, p))
                })
                .collect();
            if !usual.is_empty() {
                let link = link.clone();
                at_most(to_send(), move || usual.iter().for_each(|m| _ = link.send(m)));
            }
            let description = link.config.describe();
            let playback = link.config.is_playback();
            // Link Stats' clock stops with the link (a played log's with its time shown).
            let closed_at = link.player().map(|p| p.now_ms());
            link.close(CLOSE_WAIT.saturating_sub(started.elapsed()));
            self.link_stats.close(closed_at.unwrap_or_else(|| self.shared.live_ms()));
            self.reconnect.take(); // it may have dropped while it closed
            self.emit_closed(description, None, playback);
        } else if let Some(lost) = waited_for {
            self.emit_closed(lost.config.describe(), None, false);
        }
        // After the link's threads stopped (nothing more to record), before the vehicles go.
        self.finish_recording();
        clear_state(&self.shared);
    }

    fn emit_closed(&self, description: String, error: Option<String>, playback: bool) {
        emit_link(
            &self.shared,
            LinkStatus {
                link: 0,
                connected: false,
                description,
                error,
                playback,
                reconnecting: false,
            },
        );
    }

    /// Open a serial link again when its port comes back after it dropped (the board rebooted):
    /// takes `reconnect::start`.
    pub fn set_auto_reconnect(&self, on: bool) {
        self.reconnect.set_enabled(on);
    }

    /// Stop waiting for a link that dropped. One that is open again by now stays open.
    pub fn stop_reconnecting(&self) {
        let _one = self.lock_switching();
        if self.reconnect.waiting().is_some() {
            self.disconnect_now();
        }
    }

    /// One look of the reconnect thread. `seen`: the telemetry version at its last look. Ports are
    /// listed and opened without `switching`: either can take seconds, and a disconnect mustn't wait.
    pub(crate) fn reconnect_tick(&self, give_up: Duration, seen: &mut u64) {
        let gone = self.missing_port(seen);
        let (lost, switches, _port) = {
            let _one = self.lock_switching();
            if let Some((link, config)) = gone {
                self.port_gone(link, &config);
            }
            let Some(lost) = self.reconnect.waiting() else { return };
            // Close the link that dropped: its port can't come back while a handle to it is open.
            let dead = self.link.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(link) = dead {
                link.close(CLOSE_WAIT);
                self.finish_recording();
            }
            let description = lost.config.describe();
            if !self.reconnect.enabled() {
                self.reconnect.take();
                self.emit_closed(description, None, false);
                return;
            }
            if lost.since.elapsed() >= give_up {
                self.reconnect.take();
                let error = format!("not back after {} s: press CONNECT to try again", give_up.as_secs());
                self.emit_closed(description, Some(error), false);
                return;
            }
            if lost.tried.is_some_and(|t| t.elapsed() < reconnect::RETRY) {
                return;
            }
            let port = match self.reopening.try_lock() {
                Ok(g) => g,
                Err(TryLockError::Poisoned(p)) => p.into_inner(),
                Err(TryLockError::WouldBlock) => return, // a connect is about to
            };
            (lost, self.switches.load(Ordering::SeqCst), port)
        };
        if !reconnect::port_present(&lost.config) {
            return;
        }
        let description = lost.config.describe();
        log::info!("{description} is back: reconnecting");
        #[cfg(test)]
        self.reconnect.before_open();
        let opened = lost.config.open_transport();

        let one = self.lock_switching();
        if self.switches.load(Ordering::SeqCst) != switches || !self.reconnect.enabled() {
            // The user stopped it or connected meanwhile. Closing the port can take long, too.
            drop(one);
            log::info!("{description}: not reconnected, no longer wanted");
            return;
        }
        match opened {
            Ok(opened) => {
                // Before its threads start: it may drop again at once.
                self.reconnect.reopening();
                clear_state(&self.shared);
                if self.open(lost.config.clone(), None, Some(opened)).is_ok() {
                    return;
                }
            }
            Err(e) => log::warn!("could not open {description}: {e}"),
        }
        // Not ready yet, or another program took it.
        self.reconnect.take();
        self.reconnect.put_back(Lost {
            tried: Some(Instant::now()),
            ..lost
        });
    }

    /// A driver may go on reporting silence, not an error, on a port that was unplugged: a serial
    /// link with no telemetry since the last look whose port is gone has dropped. That link.
    fn missing_port(&self, seen: &mut u64) -> Option<(u64, LinkConfig)> {
        let version = self.shared.version.load(Ordering::Relaxed);
        if std::mem::replace(seen, version) != version || !self.reconnect.enabled() || self.reconnect.waiting().is_some() {
            return None;
        }
        let (id, config) = {
            let slot = self.link.lock().unwrap_or_else(PoisonError::into_inner);
            (self.link_id(), slot.as_ref()?.config.clone())
        };
        let gone = matches!(config, LinkConfig::Serial { .. }) && self.link_status().connected && !reconnect::port_present(&config);
        gone.then_some((id, config))
    }

    /// Link `id`'s port is gone (`switching` held): the link dropped, if it is still the open one.
    fn port_gone(&self, id: u64, config: &LinkConfig) {
        if self.link_id() != id || !self.link_status().connected {
            return;
        }
        let reconnecting = self.reconnect.link_lost(config, heard_any(&self.shared));
        emit_link(
            &self.shared,
            LinkStatus {
                link: 0,
                connected: false,
                description: config.describe(),
                error: Some("the port is gone".into()),
                playback: false,
                reconnecting,
            },
        );
    }

    pub fn is_connected(&self) -> bool {
        self.link.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    /// The version a [`Self::snapshot`] taken now would carry: cheap, to look whether one is worth taking.
    pub fn version(&self) -> u64 {
        self.shared.version.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> Snapshot {
        let player = self.playback(); // before the vehicles' lock: one lock at a time
        let vehicles = self.shared.vehicles.read().unwrap_or_else(PoisonError::into_inner);
        // With the vehicles' lock held: they are forgotten after a link closes and before the next
        // one opens (each a new id), so they are never given the next link's.
        let link = self.link_id();
        let components = self
            .shared
            .components
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|&(&(_, compid), &t)| compid != GCS_COMPID && t != Some(apm::MavType::MAV_TYPE_GCS))
            .map(|(&(sysid, compid), &t)| LinkComponent {
                sysid,
                compid,
                name: component_name(compid, t),
                autopilot: vehicles.get(&sysid).is_some_and(|v| v.compid == compid),
            })
            .collect();
        Snapshot {
            version: self.shared.version.load(Ordering::Relaxed),
            link,
            vehicles: vehicles.values().map(|v| self.finish_snapshot(v.snapshot(), player.as_deref())).collect(),
            components,
            playback_ms: player.as_deref().map(Player::now_ms),
        }
    }

    /// What `VehicleState::snapshot` can't know: terrain supply, and while a log plays, how old
    /// the heartbeat, the HUD targets and the flight path are in the log's time (paused or slowed
    /// down, the vehicle stays connected and its targets and flight path stay up).
    fn finish_snapshot(&self, mut v: VehicleState, player: Option<&Player>) -> VehicleState {
        v.terrain_supply = self.shared.terrain.supply(v.sysid);
        if let Some(p) = player {
            in_log_time(&mut v, p, LogClock::Shown);
        }
        self.shared.sources.lock().unwrap_or_else(PoisonError::into_inner).fill(&mut v); // last: it reads the targets
        v
    }

    /// The extra sources (crate::sources) snapshots carry from now on: the ones the UI shows.
    pub fn watch_sources(&self, ids: Vec<String>) {
        self.shared.sources.lock().unwrap_or_else(PoisonError::into_inner).watch(ids);
        self.shared.version.fetch_add(1, Ordering::Relaxed);
    }

    /// New samples of the values a graph shows; recorded (and sent by the vehicle at the rate it
    /// wants) from its first request on. See [`crate::graphs`].
    pub fn graph_samples(&self, req: &GraphRequest) -> GraphSamples {
        let now = self.playback().map_or_else(|| self.shared.live_ms(), |p| p.now_ms());
        self.shared.graphs.read(req, self.firmware_of(req.sysid), now)
    }

    /// Names of the values a vehicle sent by name (NAMED_VALUE_FLOAT / INT).
    pub fn named_values(&self, sysid: u8) -> Vec<String> {
        self.shared.sources.lock().unwrap_or_else(PoisonError::into_inner).named(sysid)
    }

    /// ADS-B traffic heard in the last minute (aircraft not heard since are forgotten here).
    pub fn traffic(&self) -> Vec<AdsbAircraft> {
        self.shared.traffic.lock().unwrap_or_else(PoisonError::into_inner).current(Instant::now())
    }

    /// System ids of the vehicles on the link, in order.
    pub fn vehicle_ids(&self) -> Vec<u8> {
        self.shared.vehicles.read().unwrap_or_else(PoisonError::into_inner).keys().copied().collect()
    }

    /// One vehicle's state as a snapshot would carry it.
    pub fn vehicle_snapshot(&self, sysid: u8) -> Option<VehicleState> {
        let player = self.playback();
        let v = self
            .shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)
            .map(VehicleState::snapshot);
        v.map(|v| self.finish_snapshot(v, player.as_deref()))
    }

    /// Text messages (STATUSTEXT) from a vehicle that arrived within `within`, newest first.
    pub fn recent_texts(&self, sysid: u8, within: Duration) -> Vec<String> {
        let texts = self.shared.recent_texts.lock().unwrap_or_else(PoisonError::into_inner);
        texts
            .iter()
            .rev()
            .take_while(|(_, at, _)| at.elapsed() <= within)
            .filter(|(id, _, _)| *id == sysid)
            .map(|(_, _, t)| t.clone())
            .collect()
    }

    /// Note the mission now on a vehicle (after reading or writing it): logic functions'
    /// "mission command" input.
    pub fn remember_mission(&self, sysid: u8, commands: Vec<u16>) {
        self.shared.missions.lock().unwrap_or_else(PoisonError::into_inner).insert(sysid, commands);
    }

    /// Take this before reading what [`Hub::remember_fence`] / [`Hub::remember_param`] note: a
    /// link change or a jump in a played log meanwhile makes them do nothing.
    pub fn sources_epoch(&self) -> u64 {
        self.shared.sources.lock().unwrap_or_else(PoisonError::into_inner).epoch()
    }

    /// Note the geofence now on a vehicle (after reading or writing it): the distance to it.
    pub fn remember_fence(&self, epoch: u64, sysid: u8, items: &[mcs_mission::MissionItem]) {
        let mut sources = self.shared.sources.lock().unwrap_or_else(PoisonError::into_inner);
        if sources.epoch() == epoch {
            sources.fence(sysid, items);
        }
    }

    /// Note a parameter read while a log plays (one from a vehicle is heard as it arrives).
    pub fn remember_param(&self, epoch: u64, sysid: u8, name: &str, value: f64) {
        let mut sources = self.shared.sources.lock().unwrap_or_else(PoisonError::into_inner);
        if sources.epoch() == epoch {
            sources.param(sysid, name, value);
        }
    }

    /// The command of the mission item the vehicle is executing (`current_wp`, vehicle
    /// numbering), when its mission is known.
    pub fn mission_command(&self, sysid: u8, current_wp: u16) -> Option<u16> {
        // ArduPilot numbers home as item 0 (not in the stored list); PX4 has no home item.
        let index = if self.firmware_of(sysid) == Firmware::Px4 {
            Some(current_wp)
        } else {
            current_wp.checked_sub(1)
        }?;
        self.shared
            .missions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)?
            .get(index as usize)
            .copied()
    }

    /// Receive copies of incoming messages for which `filter` returns true.
    pub fn subscribe(&self, filter: impl Fn(&MavHeader, &MavMessage) -> bool + Send + 'static) -> Subscription {
        let (tx, rx) = mpsc::channel();
        let id = self.shared.next_sub_id.fetch_add(1, Ordering::Relaxed);
        self.shared.subscribers.lock().unwrap_or_else(PoisonError::into_inner).push(Subscriber {
            id,
            filter: Box::new(filter),
            tx,
        });
        Subscription {
            id,
            rx,
            shared: self.shared.clone(),
        }
    }

    /// Component id and firmware of a known vehicle.
    pub fn vehicle_target(&self, sysid: u8) -> Result<(u8, Firmware), String> {
        self.shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)
            .map(|v| (v.compid, v.firmware))
            .ok_or_else(|| format!("no vehicle with system id {sysid}"))
    }

    /// Component id and firmware to talk to on system `sysid`: its autopilot when `compid` is
    /// None or the autopilot's, else that component (heard on the link; firmware `Unknown`, so
    /// parameter values are plain floats as the MAVLink default and ArduPilot use).
    pub fn component_target(&self, sysid: u8, compid: Option<u8>) -> Result<(u8, Firmware), String> {
        let autopilot = self.vehicle_target(sysid);
        match compid {
            None => autopilot,
            Some(c) if autopilot.as_ref().is_ok_and(|(ap, _)| *ap == c) => autopilot,
            Some(c) if self.shared.components.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&(sysid, c)) => Ok((c, Firmware::Unknown)),
            Some(c) => Err(format!("no component {c} on system {sysid}")),
        }
    }

    /// Whether `compid` on `sysid` is that vehicle's autopilot (None means the autopilot).
    pub fn is_autopilot(&self, sysid: u8, compid: Option<u8>) -> bool {
        match compid {
            None => true,
            Some(c) => self.vehicle_target(sysid).is_ok_and(|(ap, _)| ap == c),
        }
    }

    /// The vehicle's home position, if it has reported one.
    pub fn vehicle_home(&self, sysid: u8) -> Option<crate::vehicle::Home> {
        self.shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)
            .and_then(|v| v.home)
    }

    /// Whether the vehicle is armed, as last heard (false: no such vehicle).
    pub fn is_armed(&self, sysid: u8) -> bool {
        self.shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)
            .is_some_and(|v| v.armed)
    }

    /// The folder of a vehicle's logs inside the logs folder, where its telemetry logs go too.
    pub fn vehicle_log_folder(&self, sysid: u8) -> Result<PathBuf, String> {
        let vehicles = self.shared.vehicles.read().unwrap_or_else(PoisonError::into_inner);
        let v = vehicles.get(&sysid).ok_or_else(|| format!("no vehicle with system id {sysid}"))?;
        Ok(crate::tlog::vehicle_folder(
            &component_name(v.compid, num_traits::FromPrimitive::from_u8(v.mav_type)),
            sysid,
        ))
    }

    pub fn firmware_of(&self, sysid: u8) -> Firmware {
        self.shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)
            .map(|v| v.firmware)
            .unwrap_or(Firmware::Unknown)
    }

    // ---------------------------------------------------------------- commands

    /// The COMMAND_LONG that arms / disarms this vehicle (`force`: bypass the checks).
    pub fn arm_command(&self, sysid: u8, arm: bool, force: bool) -> (MavCmd, [f32; 7]) {
        // MAVLink's "force" value is 21196, but ArduPilot up to 4.5 takes it only to disarm: with it
        // Arm still runs the checks. Every ArduPilot version arms on 2989, which PX4 doesn't know.
        let p2 = match (force, arm, self.firmware_of(sysid)) {
            (false, ..) => 0.0,
            (true, true, Firmware::ArduPlane | Firmware::ArduCopter | Firmware::ArduRover | Firmware::ArduSub) => 2989.0,
            (true, ..) => 21196.0,
        };
        let p1 = if arm { 1.0 } else { 0.0 };
        (MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, [p1, p2, 0., 0., 0., 0., 0.])
    }

    pub fn arm(&self, sysid: u8, arm: bool, force: bool) -> Result<(), String> {
        let (cmd, p) = self.arm_command(sysid, arm, force);
        self.command_long(sysid, cmd, p)
    }

    /// The COMMAND_LONG that puts this vehicle in mode number `mode`.
    pub fn mode_command(&self, sysid: u8, mode: u32) -> (MavCmd, [f32; 7]) {
        let fw = self.firmware_of(sysid);
        let custom = apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED.bits() as f32;
        let params = if fw == Firmware::Px4 {
            let main = ((mode >> 16) & 0xFF) as f32;
            let sub = ((mode >> 24) & 0xFF) as f32;
            [custom, main, sub, 0., 0., 0., 0.]
        } else {
            [custom, mode as f32, 0., 0., 0., 0., 0.]
        };
        (MavCmd::MAV_CMD_DO_SET_MODE, params)
    }

    pub fn set_mode(&self, sysid: u8, mode: u32) -> Result<(), String> {
        let (cmd, p) = self.mode_command(sysid, mode);
        self.command_long(sysid, cmd, p)
    }

    /// [`Hub::set_mode`], only if the link `link_id` named is still the open one.
    pub fn set_mode_on(&self, link_id: u64, sysid: u8, mode: u32) -> Result<(), String> {
        let (cmd, p) = self.mode_command(sysid, mode);
        let (compid, _) = self.component_target(sysid, None)?;
        self.send_on(link_id, &command_long_msg(sysid, compid, cmd, p))
    }

    /// The COMMAND_LONG for RTL: the firmware's RTL mode, else NAV_RETURN_TO_LAUNCH.
    pub fn rtl_command(&self, sysid: u8) -> (MavCmd, [f32; 7]) {
        match modes::rtl_mode(self.firmware_of(sysid)) {
            Some(m) => self.mode_command(sysid, m),
            None => (MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH, [0.0; 7]),
        }
    }

    pub fn rtl(&self, sysid: u8) -> Result<(), String> {
        let (cmd, p) = self.rtl_command(sysid);
        self.command_long(sysid, cmd, p)
    }

    /// Ask the autopilot to run its pre-arm checks now; failures come back as "PreArm: …"
    /// status texts (ArduPilot otherwise repeats them only every 30 s while disarmed).
    pub fn run_prearm_checks(&self, sysid: u8) -> Result<(), String> {
        self.command_long(sysid, MavCmd::MAV_CMD_RUN_PREARM_CHECKS, [0.0; 7])
    }

    /// Make mission item `seq` the current one: in AUTO the vehicle goes to / runs it next
    /// (Mission Planner's "Set WP"). `seq` is the vehicle's numbering (ArduPilot: home = 0).
    /// MISSION_SET_CURRENT is deprecated in favor of MAV_CMD_DO_SET_MISSION_CURRENT, but it is
    /// what ArduPilot and PX4 of every version accept; the vehicle confirms with MISSION_CURRENT.
    #[allow(deprecated)]
    pub fn set_mission_current(&self, sysid: u8, seq: u16) -> Result<(), String> {
        let (compid, _) = self.vehicle_target(sysid)?;
        self.send(&MavMessage::MISSION_SET_CURRENT(apm::MISSION_SET_CURRENT_DATA {
            seq,
            target_system: sysid,
            target_component: compid,
        }))
    }

    /// Start the mission over. Item 0 is home, and to ArduPilot "the user wants to completely
    /// restart the mission" (`AP_Mission::set_current_cmd`, read in 4.0 to 4.7): item 1 becomes the
    /// current one, as when it is asked for, and the DO_JUMP counters start over too, which asking
    /// for item 1 only does once the mission is complete. The mode stays. PX4: its first item.
    pub fn restart_mission(&self, sysid: u8) -> Result<(), String> {
        self.set_mission_current(sysid, 0)
    }

    pub fn command_long(&self, sysid: u8, cmd: MavCmd, p: [f32; 7]) -> Result<(), String> {
        self.command_long_to(sysid, None, cmd, p)
    }

    /// COMMAND_LONG to a component of system `sysid` (None: its autopilot; see
    /// [`Hub::component_target`]).
    pub fn command_long_to(&self, sysid: u8, compid: Option<u8>, cmd: MavCmd, p: [f32; 7]) -> Result<(), String> {
        let (compid, _) = self.component_target(sysid, compid)?;
        self.send(&command_long_msg(sysid, compid, cmd, p))
    }

    /// COMMAND_LONG by command number (MAV_CMD_*), for user-defined commands.
    pub fn command_by_number(&self, sysid: u8, command: u16, p: [f32; 7]) -> Result<(), String> {
        self.command_long(sysid, Self::command_of(command)?, p)
    }

    /// The MAV_CMD with this number.
    pub fn command_of(command: u16) -> Result<MavCmd, String> {
        use num_traits::FromPrimitive;
        MavCmd::from_u16(command).ok_or_else(|| format!("{command} is not a MAVLink command MCS knows"))
    }

    /// COMMAND_LONG to the vehicle's autopilot, then wait for its COMMAND_ACK (sent once more,
    /// with `confirmation` 1, if nothing came back in half of `timeout`). Blocks: call it off the
    /// UI thread. Ok = accepted ("accepted", or "in progress" when that was the last answer);
    /// Err = the vehicle's refusal ("denied", "failed", "not supported", "temporarily
    /// rejected"…), "no answer", or a send error.
    pub fn command_long_ack(&self, sysid: u8, cmd: MavCmd, p: [f32; 7], timeout: Duration) -> Result<String, String> {
        crate::wait::finish(self.command_ack(sysid, cmd, p, timeout, true))
    }

    /// [`Hub::command_long_ack`], sent a second time only when `resend`.
    async fn command_ack(&self, sysid: u8, cmd: MavCmd, p: [f32; 7], timeout: Duration, resend: bool) -> Result<String, String> {
        let (compid, _) = self.component_target(sysid, None)?;
        let sub = self.subscribe(move |h, m| {
            u32::from(h.system_id) == u32::from(sysid) && matches!(m, MavMessage::COMMAND_ACK(a) if a.command == cmd) && crate::mission::is_for_us(m)
        });
        let start = Instant::now();
        let mut msg = command_long_msg(sysid, compid, cmd, p);
        self.send(&msg)?;
        let mut resent = !resend;
        let mut in_progress = false;
        loop {
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return if in_progress { Ok("in progress".into()) } else { Err("no answer".into()) };
            }
            let wait = if resent || in_progress { left } else { left.min(timeout / 2) };
            match sub.next(wait).await {
                Some((_, MavMessage::COMMAND_ACK(a))) => match ack_result(a.result) {
                    AckResult::Done(r) => return r,
                    AckResult::InProgress => in_progress = true,
                },
                Some(_) => {}
                None if !resent && !in_progress => {
                    resent = true;
                    if let MavMessage::COMMAND_LONG(c) = &mut msg {
                        c.confirmation = 1;
                    }
                    self.send(&msg)?;
                }
                None => {}
            }
        }
    }

    /// A VEHICLE setup command (calibrations, reboot, radio calibration's fast RC_CHANNELS), waiting
    /// for the autopilot's answer: blocks, call it off the UI thread. Ok = the vehicle's
    /// "accepted" (or "in progress": started, not confirmed); Err = its refusal in words, or why
    /// MCS didn't send it (also: the same command to this vehicle still waits for its answer).
    pub fn setup_command(&self, sysid: u8, command: SetupCommand) -> Result<String, String> {
        crate::wait::finish(self.setup_command_async(sysid, command))
    }

    /// [`Hub::setup_command`], awaited (`crate::wait`).
    #[allow(deprecated)] // REQUEST_DATA_STREAM: what ArduPilot uses (see maybe_request_streams)
    pub async fn setup_command_async(&self, sysid: u8, command: SetupCommand) -> Result<String, String> {
        let (compid, firmware, armed, accel) = {
            let vehicles = self.shared.vehicles.read().unwrap_or_else(PoisonError::into_inner);
            let v = vehicles.get(&sysid).ok_or_else(|| format!("no vehicle with system id {sysid}"))?;
            (v.compid, v.firmware, v.armed, v.accel_cal)
        };
        if armed && command.needs_disarmed() {
            return Err("the vehicle is armed: disarm it first".into());
        }
        if command == SetupCommand::FlashBootloader && matches!(firmware, Firmware::Px4 | Firmware::Unknown) {
            return Err("only ArduPilot can update its own bootloader".into());
        }
        let Some((cmd, p)) = command.command_long() else {
            // RcFast: ArduPilot's RC_CHANNELS stream rate (PX4 streams them already).
            let SetupCommand::RcFast { fast } = command else {
                return Err("MCS has no message for this command".into());
            };
            if firmware == Firmware::Px4 {
                return Ok("accepted".into());
            }
            self.send(&MavMessage::REQUEST_DATA_STREAM(apm::REQUEST_DATA_STREAM_DATA {
                req_message_rate: if fast { RC_FAST_HZ } else { RC_NORMAL_HZ },
                target_system: sysid,
                target_component: compid,
                req_stream_id: MavDataStream::MAV_DATA_STREAM_RC_CHANNELS,
                start_stop: 1,
            }))?;
            return Ok("accepted".into());
        };
        // One answer can't be told from another of the same command: never two waiting at once,
        // or each could report the other's answer. The motor test's stop always goes through.
        let _waiting = match command {
            SetupCommand::MotorTestStop => None,
            _ => Some(SetupWaiting::take(&self.shared.setup_waiting, (sysid, cmd as u32))?),
        };
        let set_accel = |step: Option<AccelCalStep>| {
            if let Some(v) = self.shared.vehicles.write().unwrap_or_else(PoisonError::into_inner).get_mut(&sysid) {
                v.accel_cal = step;
            }
            self.shared.version.fetch_add(1, Ordering::Relaxed);
        };
        match command {
            // Before sending: the first position may arrive before the answer.
            SetupCommand::AccelFull => set_accel(Some(AccelCalStep::Starting)),
            SetupCommand::CompassStart { .. } => self.clear_mag_cal(sysid),
            _ => {}
        }
        let mut result = self.command_ack(sysid, cmd, p, command.timeout(), false).await;
        // ArduPilot answers the bootloader write only when it is over: "in progress" as the last
        // word is no result, and the page must not say it is done (the board may still be writing).
        if command == SetupCommand::FlashBootloader && result.as_deref() == Ok("in progress") {
            result = Err("it was still writing when MCS stopped waiting: keep the board powered for a minute, then check its messages".into());
        }
        match (command, &result) {
            (SetupCommand::AccelFull, Err(_)) => set_accel(accel),
            (SetupCommand::AccelPosition { position }, Ok(_)) => {
                let mut vehicles = self.shared.vehicles.write().unwrap_or_else(PoisonError::into_inner);
                if let Some(v) = vehicles.get_mut(&sysid) {
                    // Unless the autopilot already moved on.
                    if v.accel_cal == Some(AccelCalStep::Place { position }) {
                        v.accel_cal = Some(AccelCalStep::Sampling { position });
                        self.shared.version.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            (SetupCommand::CompassCancel, Ok(_)) => self.clear_mag_cal(sysid),
            _ => {}
        }
        if let Err(e) = &result {
            log::warn!("setup command {command:?} to vehicle {sysid}: {e}");
        }
        result
    }

    fn clear_mag_cal(&self, sysid: u8) {
        if let Some(v) = self.shared.vehicles.write().unwrap_or_else(PoisonError::into_inner).get_mut(&sysid) {
            v.mag_cal.clear();
        }
        self.shared.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn send(&self, msg: &MavMessage) -> Result<(), String> {
        match current(&self.link) {
            Some(l) => l.send(msg).map_err(|e| e.to_string()),
            None => Err("not connected".into()),
        }
    }

    /// An RTK correction frame (RTCM 3, from `mcs-rtk`) to every vehicle on the link, as
    /// GPS_RTCM_DATA (`rtcm_inject`). Fails with no link, or a frame too long to send.
    pub fn send_rtcm(&self, frame: &[u8]) -> Result<(), String> {
        let msgs = crate::rtcm_inject::messages(frame, crate::rtcm_inject::next_seq())
            .ok_or_else(|| format!("{} bytes is longer than GPS_RTCM_DATA can carry", frame.len()))?;
        let Some(link) = current(&self.link) else {
            return Err("no vehicle link".into());
        };
        for m in &msgs {
            link.send_checked(m).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Which link is open now: changes whenever a link opens or closes.
    pub fn link_id(&self) -> u64 {
        self.shared.link_id.load(Ordering::SeqCst)
    }

    /// Send only if the link `link_id` named is still the open one (a conversation that started
    /// on one link never goes on with whatever vehicle a reconnect brought).
    pub fn send_on(&self, link_id: u64, msg: &MavMessage) -> Result<(), String> {
        let link = {
            // The id changes under the slot's lock, so this is the link it names.
            let slot = self.link.lock().unwrap_or_else(PoisonError::into_inner);
            if self.link_id() != link_id {
                return Err("the link changed".into());
            }
            slot.clone()
        };
        match link {
            Some(l) => l.send(msg).map_err(|e| e.to_string()),
            None => Err("not connected".into()),
        }
    }

    /// The autopilot of `sysid`, if the vehicle is still heard on link `link_id`.
    /// The vehicle's component id when `sysid` is on link `link_id` and heard: a heartbeat
    /// inside HEARTBEAT_TIMEOUT_MS (the stored `connected` is only brought up to date in
    /// snapshots). `release`: a joystick release, sent while the link is the same even with no
    /// heartbeat (the vehicle may still hear it).
    fn heard_on(&self, link_id: u64, sysid: u8, release: bool) -> Result<u8, String> {
        if self.link_id() != link_id {
            return Err("the link changed".into());
        }
        match self.shared.vehicles.read().unwrap_or_else(PoisonError::into_inner).get(&sysid) {
            Some(v) if release || v.heartbeat_age_ms() < vehicle::HEARTBEAT_TIMEOUT_MS => Ok(v.compid),
            Some(_) => Err(format!("vehicle {sysid} isn't heard (no heartbeat)")),
            None => Err(format!("no vehicle with system id {sysid}")),
        }
    }

    /// Joystick: RC_CHANNELS_OVERRIDE chan1-8 to `sysid` on link `link_id` (0 = released to the
    /// RC radio; chan9-18 left at 0, which the message reads as "ignore"; mavlink.io common.xml).
    /// Fails when the link changed or the vehicle isn't heard (`release`: only when the link
    /// changed), so the joystick stops.
    pub fn rc_override(&self, link_id: u64, sysid: u8, channels: [u16; 8], release: bool) -> Result<(), String> {
        if release && channels != [0; 8] {
            return Err("a release sends 0 on every channel".into());
        }
        let compid = self.heard_on(link_id, sysid, release)?;
        let [c1, c2, c3, c4, c5, c6, c7, c8] = channels;
        self.send_on(
            link_id,
            &MavMessage::RC_CHANNELS_OVERRIDE(apm::RC_CHANNELS_OVERRIDE_DATA {
                target_system: sysid,
                target_component: compid,
                chan1_raw: c1,
                chan2_raw: c2,
                chan3_raw: c3,
                chan4_raw: c4,
                chan5_raw: c5,
                chan6_raw: c6,
                chan7_raw: c7,
                chan8_raw: c8,
                ..Default::default()
            }),
        )
    }

    /// Joystick: MANUAL_CONTROL to `sysid` on link `link_id`; `[x, y, z, r]` (ArduSub: x, y, r
    /// -1000..1000, z 0..1000 with 500 neutral), button bits = BTNn_FUNCTION. Fails as
    /// [`Hub::rc_override`].
    pub fn manual_control(&self, link_id: u64, sysid: u8, [x, y, z, r]: [i16; 4], buttons: u16, release: bool) -> Result<(), String> {
        if release && ([x, y, z, r], buttons) != ([0, 0, 500, 0], 0) {
            return Err("a release sends the neutral sticks (x, y, r 0, z 500) and no buttons".into());
        }
        self.heard_on(link_id, sysid, release)?;
        self.send_on(
            link_id,
            &MavMessage::MANUAL_CONTROL(apm::MANUAL_CONTROL_DATA {
                target: sysid,
                x,
                y,
                z,
                r,
                buttons,
                ..Default::default()
            }),
        )
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        // The GCS relay's ports close (its threads would otherwise outlive the hub).
        if let Some(tap) = self.shared.tap.get() {
            tap.closing();
        }
        self.disconnect();
    }
}

enum AckResult {
    Done(Result<String, String>),
    InProgress,
}

/// What a COMMAND_ACK result means, in words.
fn ack_result(r: apm::MavResult) -> AckResult {
    use apm::MavResult as R;
    AckResult::Done(match r {
        R::MAV_RESULT_ACCEPTED => Ok("accepted".into()),
        R::MAV_RESULT_IN_PROGRESS => return AckResult::InProgress,
        R::MAV_RESULT_TEMPORARILY_REJECTED => Err("temporarily rejected".into()),
        R::MAV_RESULT_DENIED => Err("denied".into()),
        R::MAV_RESULT_UNSUPPORTED => Err("not supported by the vehicle".into()),
        R::MAV_RESULT_FAILED => Err("failed".into()),
        R::MAV_RESULT_CANCELLED => Err("canceled".into()),
        other => Err(format!("{other:?}").trim_start_matches("MAV_RESULT_").to_lowercase().replace('_', " ")),
    })
}

fn command_long_msg(sysid: u8, compid: u8, cmd: MavCmd, p: [f32; 7]) -> MavMessage {
    MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        param1: p[0],
        param2: p[1],
        param3: p[2],
        param4: p[3],
        param5: p[4],
        param6: p[5],
        param7: p[6],
        command: cmd,
        target_system: sysid,
        target_component: compid,
        confirmation: 0,
    })
}

/// A message of MCS's own for the user.
pub(crate) fn gcs_message(severity: u8, text: String) -> HubEvent {
    HubEvent::GcsMessage(StatusText {
        sysid: 0,
        severity,
        text,
        time: now_ms(),
    })
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Answer the queued terrain requests on a thread of their own (lookups can read large files,
/// and the answers are paced): never on the link's reader thread. It sends only on the link that
/// asked: once that one closes, a block it looked up is never sent on the next one, and the sender
/// stops.
fn start_terrain_sender(owner: &Arc<Shared>, link: &OwnLink) {
    let (shared, link) = (owner.clone(), link.clone());
    let spawned = std::thread::Builder::new().name("terrain-sender".into()).spawn(move || {
        let send = |m: &MavMessage| own(&link).is_some_and(|l| l.send(m).is_ok());
        let changed = || {
            shared.version.fetch_add(1, Ordering::Relaxed);
        };
        let notice = |n: crate::terrain::TerrainNotice| {
            (shared.sink)(HubEvent::GcsMessage(StatusText {
                sysid: n.sysid,
                severity: n.severity,
                text: n.text,
                time: now_ms(),
            }))
        };
        let run = std::panic::AssertUnwindSafe(|| shared.terrain.run(&send, &changed, &notice));
        if std::panic::catch_unwind(run).is_err() {
            log::error!("terrain sender panicked; requests dropped");
            shared.terrain.stopped();
        }
    });
    if let Err(e) = spawned {
        log::warn!("could not start the terrain sender: {e}");
        owner.terrain.stopped();
    }
}

/// A snapshot's freshness while a log plays: how old the heartbeat, the HUD targets, the flight
/// path and the terrain report are in the log's time as of `at`, and the readouts worked out again
/// with them.
fn in_log_time(v: &mut VehicleState, p: &Player, at: LogClock) {
    if let Some(age) = p.heartbeat_age_ms(v.sysid, at) {
        v.ms_since_heartbeat = age;
        v.connected = age < vehicle::HEARTBEAT_TIMEOUT_MS;
    }
    v.show_targets(p.nav_output_age(v.sysid, at).is_some_and(|a| a < vehicle::NAV_OUTPUT_STALE));
    v.show_flight_path(p.position_age(v.sysid, at).is_some_and(|a| a < vehicle::POSITION_STALE));
    v.mark_terrain(p.terrain_report_age(v.sysid, v.compid, at).is_some_and(|a| a < vehicle::TERRAIN_REPORT_STALE));
    v.readouts = crate::readouts::all(v);
}

/// Pass whole texts on to everything that shows or acts on them.
fn pass_on(shared: &Shared, texts: Vec<Text>) {
    for t in texts {
        {
            let mut recent = shared.recent_texts.lock().unwrap_or_else(PoisonError::into_inner);
            recent.push_back((t.sysid, Instant::now(), t.text.clone()));
            while recent.front().is_some_and(|(_, at, _)| at.elapsed() > RECENT_TEXTS_KEEP) || recent.len() > 256 {
                recent.pop_front();
            }
        }
        if let Some(v) = shared
            .vehicles
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&t.sysid)
            .filter(|v| v.compid == t.compid)
        {
            v.heard_text(&t.text);
            shared.sources.lock().unwrap_or_else(PoisonError::into_inner).text(t.sysid, t.severity, &t.text);
            shared.version.fetch_add(1, Ordering::Relaxed);
        }
        (shared.sink)(HubEvent::StatusText(StatusText {
            sysid: t.sysid,
            severity: t.severity,
            text: t.text,
            time: now_ms(),
        }));
    }
}

/// Pass on the texts whose next piece was lost, `now_ms` on the messages' clock.
fn pass_on_overdue(shared: &Shared, now_ms: f64) {
    let overdue = shared.texts.lock().unwrap_or_else(PoisonError::into_inner).overdue(now_ms);
    pass_on(shared, overdue);
}

/// Runs on the link's reader thread for every incoming message.
fn handle_message(shared: &Arc<Shared>, link: &OwnLink, playback: bool, h: &MavHeader, m: &MavMessage) {
    // MCS uses classic 8-bit system ids; ignore the rare MAVLink 2 extended ids.
    let Ok(sysid) = u8::try_from(h.system_id) else { return };

    // Every sender, for the vehicle list (0 is the broadcast id, never a sender's).
    if sysid != 0 {
        let mav_type = match m {
            MavMessage::HEARTBEAT(hb) => Some(hb.mavtype),
            _ => None,
        };
        let mut components = shared.components.lock().unwrap_or_else(PoisonError::into_inner);
        let known = components.get(&(sysid, h.component_id)).copied();
        if known.is_none() || (mav_type.is_some() && known != Some(mav_type)) {
            components.insert((sysid, h.component_id), mav_type.or(known.flatten()));
            shared.version.fetch_add(1, Ordering::Relaxed);
        }
    }

    {
        let subs = shared.subscribers.lock().unwrap_or_else(PoisonError::into_inner);
        for s in subs.iter() {
            if (s.filter)(h, m) {
                let _ = s.tx.send((*h, m.clone()));
            }
        }
    }

    // When it arrived; in a played log, when it was recorded (None: the link isn't stored yet).
    let player = if playback { own(link).and_then(|l| l.player().cloned()) } else { None };
    let at = if playback {
        player.as_ref().map(|p| p.message_ms())
    } else {
        Some(shared.live_ms())
    };
    if let Some(at) = at {
        pass_on_overdue(shared, at);
    }

    // Status text and command acks are interesting from any component of a vehicle.
    match m {
        MavMessage::STATUSTEXT(st) => {
            let whole = shared
                .texts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .add((sysid, h.component_id), st, at.unwrap_or(0.0));
            pass_on(shared, whole);
        }
        // Traffic from the vehicle's ADS-B receiver, whichever component forwards it.
        MavMessage::ADSB_VEHICLE(a) => shared.traffic.lock().unwrap_or_else(PoisonError::into_inner).update(a, sysid, Instant::now()),
        MavMessage::COMMAND_ACK(ack) => {
            (shared.sink)(HubEvent::CommandAck(CommandAck {
                sysid,
                command: format!("{:?}", ack.command).trim_start_matches("MAV_CMD_").to_string(),
                result: format!("{:?}", ack.result).trim_start_matches("MAV_RESULT_").to_string(),
                accepted: ack.result == apm::MavResult::MAV_RESULT_ACCEPTED,
            }));
        }
        _ => {}
    }

    // What a graph's value worked out from a snapshot sees as fresh: while a log plays, as of
    // when the message was recorded (the time the graph's sample is stamped with).
    let snapshot = |v: &VehicleState| {
        let mut s = v.snapshot();
        if let Some(p) = &player {
            in_log_time(&mut s, p, LogClock::Message);
        }
        s
    };
    // A vehicle is created by its autopilot's heartbeat; after that only that component's
    // telemetry updates it (so a gimbal or companion computer can't overwrite the attitude).
    let mut found = false;
    let mut found_firmware = None;
    let mut need_streams = None;
    let mut need_version = None;
    let mut need_param = None;
    let mut rebooted = false;
    let mut next_rate = None;
    {
        let mut vehicles = shared.vehicles.write().unwrap_or_else(PoisonError::into_inner);
        if let MavMessage::HEARTBEAT(hb) = m {
            if vehicle::is_vehicle_heartbeat(hb) && !vehicles.contains_key(&sysid) {
                vehicles.insert(sysid, VehicleState::new(sysid, h.component_id));
                found = true;
            }
        }
        // A telemetry radio (e.g. SiK) reports RADIO_STATUS under its own system id; it
        // describes this link, so it applies to every vehicle on it.
        if let MavMessage::RADIO_STATUS(r) = m {
            let from_autopilot = vehicles.get(&sysid).is_some_and(|v| v.compid == h.component_id);
            if !from_autopilot {
                vehicles.values_mut().for_each(|v| v.apply_radio(r));
                shared.version.fetch_add(1, Ordering::Relaxed);
            }
        }
        if let Some(v) = vehicles.get_mut(&sysid) {
            if v.compid == h.component_id {
                v.count_packet(h.sequence);
                v.update(h, m);
                let mut sources = shared.sources.lock().unwrap_or_else(PoisonError::into_inner);
                sources.record(v, m);
                if let Some(at) = at {
                    shared.graphs.record(sysid, m, at, |id| sources.number(id, v, || snapshot(v)));
                }
                drop(sources);
                // The message rates graphs want, one at a time: the next when the last is answered.
                let answer = match m {
                    MavMessage::COMMAND_ACK(a) if a.command == MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL => Some(match a.result {
                        apm::MavResult::MAV_RESULT_ACCEPTED => RateAnswer::Accepted,
                        apm::MavResult::MAV_RESULT_DENIED => RateAnswer::Denied,
                        _ => RateAnswer::Failed,
                    }),
                    _ => None,
                };
                if !playback && (matches!(m, MavMessage::HEARTBEAT(_)) || answer.is_some_and(|a| shared.graphs.acked(sysid, a))) {
                    next_rate = shared.graphs.next_rate(sysid).map(|r| (v.compid, r));
                }
                shared.version.fetch_add(1, Ordering::Relaxed);
                if matches!(m, MavMessage::HEARTBEAT(_)) && !v.telemetry_flowing() {
                    need_streams = Some((v.compid, v.firmware));
                }
                if matches!(m, MavMessage::HEARTBEAT(_)) && v.firmware_version.is_none() && v.firmware != Firmware::Unknown {
                    need_version = Some((v.compid, v.firmware));
                }
                if v.take_rebooted() {
                    rebooted = true;
                }
                // A played log can change it later (a MAVFTP read it recorded): look on each heartbeat.
                let follow_log = playback && v.firmware == Firmware::ArduPlane;
                if matches!(m, MavMessage::HEARTBEAT(_)) && (follow_log || v.wants_synthetic_airspeed_param()) {
                    need_param = Some(v.compid);
                }
            } else if shared
                .sources
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .record_gimbal(sysid, h.component_id, m)
            {
                shared.version.fetch_add(1, Ordering::Relaxed);
            }
        }
        if found {
            found_firmware = vehicles.get(&sysid).map(|v| v.firmware);
        }
    }
    if found {
        log::info!("vehicle found: system id {sysid}, {:?}", found_firmware.unwrap_or(Firmware::Unknown));
        (shared.sink)(HubEvent::VehicleFound { sysid });
    }
    if rebooted {
        // Its parameters may have changed: ask again, with fresh tries.
        log::info!("vehicle {sysid} restarted (time since boot went back); reading TECS_SYNAIRSPEED again");
        shared.param_requested.lock().unwrap_or_else(PoisonError::into_inner).remove(&sysid);
    }

    if let Some((compid, (msg, hz))) = next_rate {
        let (cmd, p) = graphs::rate_command(msg, hz);
        if let Some(link) = own(link) {
            let _ = link.send(&command_long_msg(sysid, compid, cmd, p));
        }
    }

    // The autopilot asks for terrain blocks it lacks (ArduPilot, TERRAIN_ENABLE). Not a log
    // played back: no vehicle to answer, and nothing is looked up (or downloaded) for one. Nor a
    // browser's page: MCS on the PC answers.
    if let MavMessage::TERRAIN_REQUEST(r) = m
        && !playback
        && !crate::page_link::is_page()
    {
        let autopilot = shared
            .vehicles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sysid)
            .is_some_and(|v| v.compid == h.component_id);
        if autopilot && shared.terrain.request(sysid, r) {
            start_terrain_sender(shared, link);
        }
    }

    if let Some((compid, fw)) = need_streams {
        maybe_request_streams(shared, link, sysid, compid, fw);
    }
    if let Some((compid, fw)) = need_version {
        maybe_request_version(shared, link, sysid, compid, fw);
    }
    if let Some(compid) = need_param {
        maybe_request_synthetic_airspeed(shared, link, sysid, compid);
    }
}

/// Ask an ArduPlane for TECS_SYNAIRSPEED (one parameter, never the list: the HUD airspeed
/// source needs it when no airspeed sensor is in use). Repeated on heartbeats until the
/// PARAM_VALUE arrives ([`VehicleState::update`]), a few times at most. A played log answers
/// from the parameters it holds at the moment shown instead, on every heartbeat (a later
/// MAVFTP read in the log can change it).
fn maybe_request_synthetic_airspeed(shared: &Shared, link: &OwnLink, sysid: u8, compid: u8) {
    let player = own(link).and_then(|l| l.player().cloned());
    if let Some(player) = player {
        if let Some(value) = player.param(sysid, compid, vehicle::TECS_SYNAIRSPEED) {
            let changed = shared
                .vehicles
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .get_mut(&sysid)
                .is_some_and(|v| v.apply_param(vehicle::TECS_SYNAIRSPEED, value));
            if changed {
                shared.version.fetch_add(1, Ordering::Relaxed);
            }
        }
        return;
    }
    {
        let mut req = shared.param_requested.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = req.entry(sysid).or_insert((Instant::now() - VERSION_RETRY, 0));
        if entry.1 >= VERSION_TRIES || entry.0.elapsed() < VERSION_RETRY {
            return;
        }
        *entry = (Instant::now(), entry.1 + 1);
    }
    let Some(link) = own(link) else {
        // Link not stored yet (first packets of a connect): don't count this try.
        if let Some(e) = shared.param_requested.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&sysid) {
            e.1 -= 1;
        }
        return;
    };
    let _ = link.send(&MavMessage::PARAM_REQUEST_READ(apm::PARAM_REQUEST_READ_DATA {
        param_index: -1,
        target_system: sysid,
        target_component: compid,
        param_id: vehicle::TECS_SYNAIRSPEED.into(),
    }));
}

/// Ask for AUTOPILOT_VERSION (the exact firmware version, used to pick matching parameter
/// documentation): REQUEST_MESSAGE, plus the older REQUEST_AUTOPILOT_CAPABILITIES for firmware
/// from before it. Repeated on heartbeats until it arrives, a few times at most. On the first try
/// an ArduPilot vehicle is also asked for its banner (version and board lines, shown in the top
/// bar), once: it lands in the messages list, so it isn't repeated.
#[allow(deprecated)] // REQUEST_AUTOPILOT_CAPABILITIES: still the only way for firmware before 2019
fn maybe_request_version(shared: &Shared, link: &OwnLink, sysid: u8, compid: u8, fw: Firmware) {
    let first_try = {
        let mut req = shared.version_requested.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = req.entry(sysid).or_insert((Instant::now() - VERSION_RETRY, 0));
        if entry.1 >= VERSION_TRIES || entry.0.elapsed() < VERSION_RETRY {
            return;
        }
        *entry = (Instant::now(), entry.1 + 1);
        entry.1 == 1
    };
    let Some(link) = own(link) else {
        // Link not stored yet (first packets of a connect): don't count this try.
        if let Some(e) = shared.version_requested.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&sysid) {
            e.1 -= 1;
        }
        return;
    };
    let autopilot_version = 148.0; // AUTOPILOT_VERSION message id
    let _ = link.send(&command_long_msg(
        sysid,
        compid,
        MavCmd::MAV_CMD_REQUEST_MESSAGE,
        [autopilot_version, 0., 0., 0., 0., 0., 0.],
    ));
    let _ = link.send(&command_long_msg(
        sysid,
        compid,
        MavCmd::MAV_CMD_REQUEST_AUTOPILOT_CAPABILITIES,
        [1., 0., 0., 0., 0., 0., 0.],
    ));
    if first_try && fw != Firmware::Px4 {
        let _ = link.send(&command_long_msg(sysid, compid, MavCmd::MAV_CMD_DO_SEND_BANNER, [0.; 7]));
    }
}

/// ArduPilot only streams telemetry on a link after a GCS asks for it (Mission Planner does the
/// same on connect). PX4 streams by default. Re-asks every few seconds until attitude arrives.
#[allow(deprecated)] // REQUEST_DATA_STREAM: still what ArduPilot (and Mission Planner) use
fn maybe_request_streams(shared: &Shared, link: &OwnLink, sysid: u8, compid: u8, fw: Firmware) {
    if fw == Firmware::Px4 || fw == Firmware::Unknown {
        return;
    }
    {
        let mut req = shared.streams_requested.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = req.get(&sysid) {
            if t.elapsed() < STREAM_RETRY {
                return;
            }
        }
        req.insert(sysid, Instant::now());
    }
    // Rates in Hz, like Mission Planner's defaults (fast attitude for a smooth HUD).
    let rates: [(MavDataStream, u16); 7] = [
        (MavDataStream::MAV_DATA_STREAM_RAW_SENSORS, 2),
        (MavDataStream::MAV_DATA_STREAM_EXTENDED_STATUS, 2),
        (MavDataStream::MAV_DATA_STREAM_RC_CHANNELS, RC_NORMAL_HZ),
        (MavDataStream::MAV_DATA_STREAM_POSITION, 4),
        (MavDataStream::MAV_DATA_STREAM_EXTRA1, 10),
        (MavDataStream::MAV_DATA_STREAM_EXTRA2, 10),
        (MavDataStream::MAV_DATA_STREAM_EXTRA3, 2),
    ];
    let Some(link) = own(link) else {
        // Link not stored yet (first packets of a connect); try again on the next heartbeat.
        shared.streams_requested.lock().unwrap_or_else(PoisonError::into_inner).remove(&sysid);
        return;
    };
    for (stream, hz) in rates {
        let _ = link.send(&MavMessage::REQUEST_DATA_STREAM(apm::REQUEST_DATA_STREAM_DATA {
            req_message_rate: hz,
            target_system: sysid,
            target_component: compid,
            req_stream_id: stream,
            start_stop: 1,
        }));
    }
    // HOME_POSITION isn't in any stream; ask for it once.
    let _ = link.send(&command_long_msg(sysid, compid, MavCmd::MAV_CMD_GET_HOME_POSITION, [0.0; 7]));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panic while a message is handled is caught, and the link goes on: what was locked then must
    /// be of use after it.
    #[test]
    fn the_hub_outlives_a_panic_with_its_locks_held() {
        let hub = Arc::new(Hub::new(|_| {}));
        let h = hub.clone();
        let panicked = std::thread::spawn(move || {
            let _vehicles = h.shared.vehicles.write();
            let _status = h.shared.link_status.lock();
            let _components = h.shared.components.lock();
            let _subscribers = h.shared.subscribers.lock();
            let _link = h.link.lock();
            panic!("made up");
        });
        assert!(panicked.join().is_err() && hub.shared.vehicles.is_poisoned());
        assert!(hub.snapshot().vehicles.is_empty());
        assert!(!hub.link_status().connected && hub.link_config().is_none());
        hub.disconnect();
    }
}
