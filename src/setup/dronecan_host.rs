//! The DroneCAN session behind VEHICLE > DroneCAN (src-tauri/src/dronecan.rs): connect MCS to a
//! CAN bus, one session at a time, and what runs on it: parameters, restart, firmware updates, GPS
//! passthroughs. All but [`Host::view`] and the other plain getters block: call them on threads.
//!
//! SLCAN on the autopilot's own port closes the MAVLink link first (the port changes protocol)
//! and, after Disconnect, opens it again once the autopilot is back on MAVLink
//! (CAN_SLCAN_TIMOUT = 2 s).

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mcs_vehicle::dronecan::dsdl::{self, Registry};
use mcs_vehicle::dronecan::iface::{self, CanPort, MavCan, Mcast, Slcan};
use mcs_vehicle::dronecan::passthrough::{CanPassthroughKind, CanPassthroughState, Passthrough};
use mcs_vehicle::dronecan::session::{CanUpdatePhase, CanUpdateState, DroneCanState, Session, SessionOptions};
use mcs_vehicle::dronecan::update::{self, CanFirmwareOffer};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use serde::{Deserialize, Serialize};

/// How MCS reaches the CAN bus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A serial port speaking SLCAN: a CAN adapter, or the autopilot's USB switched to SLCAN.
    Slcan,
    /// The autopilot forwards its CAN bus 1 over MAVLink.
    #[default]
    MavCan1,
    MavCan2,
    /// UDP multicast 239.65.82.0 / .1 (ArduPilot SITL's CAN buses).
    Mcast1,
    Mcast2,
}

impl Kind {
    pub const ALL: [Self; 5] = [Self::Slcan, Self::MavCan1, Self::MavCan2, Self::Mcast1, Self::Mcast2];

    pub fn label(self) -> &'static str {
        match self {
            Self::Slcan => "SLCAN (serial)",
            Self::MavCan1 => "MAVLink CAN1",
            Self::MavCan2 => "MAVLink CAN2",
            Self::Mcast1 => "Multicast CAN1 (SITL)",
            Self::Mcast2 => "Multicast CAN2 (SITL)",
        }
    }

    pub fn mavlink(self) -> bool {
        matches!(self, Self::MavCan1 | Self::MavCan2)
    }
}

/// The page's connect settings, as the app keeps them (`dronecan.options.v1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub kind: Kind,
    pub baud: u32,
    /// SLCAN: 0 = a CAN adapter; 1 / 2 = the autopilot's port, switched to SLCAN on that bus.
    pub slcan_bus: u8,
    /// MCS's node id on the bus (1-127).
    pub local_node: u8,
    /// Run the dynamic node id allocator.
    pub dna: bool,
    /// Record every frame to a `.can` file in the logs folder.
    pub log: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            kind: Kind::default(),
            baud: 115_200,
            slcan_bus: 0,
            local_node: 127,
            dna: false,
            log: false,
        }
    }
}

impl Options {
    /// SLCAN on the port MCS is connected to the autopilot on.
    pub fn through_autopilot(&self) -> bool {
        self.kind == Kind::Slcan && self.slcan_bus > 0
    }
}

pub struct Request {
    pub options: Options,
    /// SLCAN: the serial port.
    pub port: String,
    /// Multicast: the network interface's IPv4 address (empty: the default one).
    pub iface: String,
    /// The vehicle the MAVLink ways go through.
    pub sysid: Option<u8>,
}

/// What the page shows of the session.
#[derive(Clone, Default)]
pub struct View {
    /// None: not connected (and nothing to show from a session that ended).
    pub session: Option<DroneCanState>,
    pub kind: Option<Kind>,
    pub passthrough: Option<CanPassthroughState>,
    /// MAVLink CAN: the forwarding filter in use (None: everything).
    pub filter: Option<Vec<u16>>,
    /// Waiting for the autopilot to come back on MAVLink after SLCAN.
    pub reconnecting: bool,
    /// Counts connections: what belongs to an earlier one isn't about this bus.
    pub epoch: u64,
}

impl View {
    pub fn connected(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.connected)
    }

    pub fn mavlink(&self) -> bool {
        self.kind.is_some_and(Kind::mavlink)
    }
}

#[derive(Clone)]
pub enum Image {
    File(PathBuf),
    Url(String),
}

/// A DroneCAN message type (the forwarding filter's list).
pub struct MessageType {
    pub name: String,
    pub id: u16,
}

/// Never held while something blocks: the UI thread takes it.
#[derive(Default)]
struct Slot {
    session: Option<Arc<Session>>,
    /// The last session's state once it stopped by itself (its error stays on the page).
    ended: Option<DroneCanState>,
    kind: Option<Kind>,
    mavcan: Option<Arc<MavCan>>,
    filter: Option<Vec<u16>>,
    passthrough: Option<Passthrough>,
    /// The MAVLink link SLCAN took over: opened again after Disconnect.
    give_back: Option<LinkConfig>,
    epoch: u64,
}

#[derive(Default)]
pub struct Host {
    slot: Mutex<Slot>,
    reconnecting: AtomicBool,
    params_cancel: Mutex<Arc<AtomicBool>>,
    update_cancel: AtomicBool,
    updating: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Work nobody waits for.
pub fn away(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        log::error!("{name}: {e}");
    }
}

fn logs_dir(hub: &Hub) -> PathBuf {
    let set = std::env::var_os("MCS_TLOG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    hub.log_dir().or(set).unwrap_or_else(|| {
        let home = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Documents"));
        home.unwrap_or_else(std::env::temp_dir).join("MCS").join("logs")
    })
}

impl Host {
    pub fn session(&self) -> Result<Arc<Session>, String> {
        let s = lock(&self.slot).session.clone();
        s.filter(|s| s.is_running()).ok_or_else(|| "DroneCAN is not connected".into())
    }

    /// The session of that connection: another one's nodes are not the ones that were shown.
    pub fn session_of(&self, epoch: u64) -> Result<Arc<Session>, String> {
        if lock(&self.slot).epoch != epoch {
            return Err("DroneCAN was connected again since".into());
        }
        self.session()
    }

    /// The session's description.
    pub fn connect(&self, hub: &Arc<Hub>, r: &Request) -> Result<String, String> {
        if self.session().is_ok() {
            return Err("DroneCAN is already connected: disconnect first".into());
        }
        let o = &r.options;
        if !(1..=127).contains(&o.local_node) {
            return Err("MCS's node id must be 1-127".into());
        }
        let sysid = || r.sysid.or_else(|| hub.vehicle_ids().first().copied());
        let mut mavcan = None;
        let (port, description): (Box<dyn CanPort>, String) = match o.kind {
            Kind::Slcan => {
                if r.port.is_empty() {
                    return Err("pick the SLCAN serial port".into());
                }
                let mut baud = o.baud;
                if o.slcan_bus > 0 {
                    baud = self.take_port(hub, &r.port, sysid(), o.slcan_bus)?;
                }
                (Box::new(Slcan::open(&r.port, baud)?), format!("SLCAN {}", r.port))
            }
            Kind::MavCan1 | Kind::MavCan2 => {
                let bus = if o.kind == Kind::MavCan1 { 1 } else { 2 };
                let sysid = sysid().ok_or("connect a vehicle first (MAVLink CAN goes through the autopilot)")?;
                if hub.playback().is_some() {
                    return Err("a telemetry log is playing: MAVLink CAN needs a live vehicle".into());
                }
                let p = Arc::new(MavCan::start(hub.clone(), sysid, bus)?);
                mavcan = Some(p.clone());
                (Box::new(p), format!("MAVLink CAN{bus} (vehicle {sysid})"))
            }
            Kind::Mcast1 | Kind::Mcast2 => {
                let bus = u8::from(o.kind == Kind::Mcast2);
                let ip = match r.iface.trim() {
                    "" => Ipv4Addr::UNSPECIFIED,
                    s => s.parse().map_err(|_| format!("{s} is not an IPv4 address"))?,
                };
                (Box::new(Mcast::open(bus, ip)?), format!("Multicast CAN{} (239.65.82.{bus})", bus + 1))
            }
        };
        let stamp = || format!("{}.can", mcs_util::local_time::now().file_stamp());
        let options = SessionOptions {
            local_node: o.local_node,
            dna: o.dna,
            log_file: o.log.then(|| logs_dir(hub).join("dronecan").join(stamp())),
            description: description.clone(),
        };
        self.attach(Session::start(port, options)?, o.kind, mavcan);
        log::info!("DroneCAN connected: {description}");
        Ok(description)
    }

    /// Switch the autopilot's port to SLCAN and close MAVLink on it: its baud rate.
    fn take_port(&self, hub: &Arc<Hub>, port: &str, sysid: Option<u8>, bus: u8) -> Result<u32, String> {
        let config = hub.link_config();
        let Some(LinkConfig::Serial { port: p, baud }) = &config else {
            return Err("SLCAN through the autopilot needs MCS connected to it on a serial (USB) port".into());
        };
        if !p.eq_ignore_ascii_case(port) {
            return Err(format!("MCS is connected to the autopilot on {p}, not {port}"));
        }
        let (baud, sysid) = (*baud, sysid.ok_or("no vehicle connected")?);
        // The port stops speaking MAVLink: the Hub first stops what sends on it, and nothing
        // starts until the link is closed.
        hub.take_over_link(|hub| iface::autopilot_to_slcan(hub, sysid, bus))?;
        lock(&self.slot).give_back = config;
        std::thread::sleep(Duration::from_millis(500));
        Ok(baud)
    }

    pub fn attach(&self, session: Session, kind: Kind, mavcan: Option<Arc<MavCan>>) {
        let mut s = lock(&self.slot);
        s.epoch += 1;
        (s.session, s.kind, s.mavcan) = (Some(Arc::new(session)), Some(kind), mavcan);
        (s.ended, s.filter) = (None, None);
    }

    /// Stop the session, and a passthrough or update with it.
    pub fn stop(&self) {
        self.update_cancel.store(true, Ordering::Relaxed);
        self.cancel_params();
        let (session, passthrough) = {
            let mut s = lock(&self.slot);
            (s.mavcan, s.kind, s.ended) = (None, None, None);
            (s.session.take(), s.passthrough.take())
        };
        drop(passthrough);
        if let Some(s) = session {
            s.stop();
            log::info!("DroneCAN disconnected");
        }
    }

    /// After SLCAN on the autopilot's port, MAVLink is opened again on it 2.5 s later.
    pub fn disconnect(self: &Arc<Self>, hub: &Arc<Hub>) {
        self.stop();
        let Some(config) = lock(&self.slot).give_back.take() else {
            return;
        };
        self.reconnecting.store(true, Ordering::Relaxed);
        let (me, hub) = (self.clone(), hub.clone());
        away("mavlink after slcan", move || {
            std::thread::sleep(Duration::from_millis(2500));
            if !hub.is_connected()
                && let Err(e) = hub.connect(config)
            {
                log::warn!("reconnecting MAVLink after SLCAN: {e}");
            }
            me.reconnecting.store(false, Ordering::Relaxed);
        });
    }

    /// The state now. A session that ended by itself (port unplugged, link closed) is let go;
    /// its last state and error stay.
    pub fn view(&self) -> View {
        let mut s = lock(&self.slot);
        let mut session = s.session.as_ref().map(|s| s.state());
        if session.as_ref().is_some_and(|s| !s.connected) {
            s.ended = session.clone();
            s.mavcan = None;
            let gone = (s.passthrough.take(), s.session.take());
            // Its threads are waited for.
            away("dronecan end", move || {
                drop(gone.0);
                if let Some(s) = gone.1 {
                    s.stop();
                }
            });
        }
        session = session.or_else(|| s.ended.clone());
        View {
            session,
            kind: s.kind,
            passthrough: s.passthrough.as_ref().map(Passthrough::state),
            filter: s.filter.clone(),
            reconnecting: self.reconnecting.load(Ordering::Relaxed),
            epoch: s.epoch,
        }
    }

    /// MAVLink CAN: forward only these type ids (None: everything).
    pub fn set_filter(&self, ids: Option<Vec<u16>>) -> Result<(), String> {
        let m = lock(&self.slot).mavcan.clone().ok_or("the filter is for MAVLink CAN only")?;
        m.set_filter(ids.as_deref())?;
        lock(&self.slot).filter = ids;
        Ok(())
    }

    /// The flag that stops the parameter read about to start.
    pub fn params_flag(&self) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        *lock(&self.params_cancel) = flag.clone();
        flag
    }

    pub fn cancel_params(&self) {
        lock(&self.params_cancel).store(true, Ordering::Relaxed);
    }

    /// Start a firmware update of `node`; its progress is in the state's `update`.
    pub fn start_update(self: &Arc<Self>, epoch: u64, node: u8, image: Image, label: String) -> Result<(), String> {
        let s = self.session_of(epoch)?;
        if self.updating.swap(true, Ordering::SeqCst) {
            return Err("a firmware update is running".into());
        }
        self.update_cancel.store(false, Ordering::Relaxed);
        let me = self.clone();
        let work = move || {
            // Also when it panics: another update must be able to start.
            struct Done(Arc<Host>);
            impl Drop for Done {
                fn drop(&mut self) {
                    self.0.updating.store(false, Ordering::SeqCst);
                }
            }
            let done = Done(me);
            let state = |phase, message| {
                Some(CanUpdateState {
                    node,
                    file: label.clone(),
                    phase,
                    sent: 0,
                    total: 0,
                    message,
                })
            };
            let image = match &image {
                Image::File(p) => update::load_image(p),
                Image::Url(u) => {
                    s.set_update(state(CanUpdatePhase::Downloading, None));
                    update::download(u)
                }
            };
            if let Err(e) = image.and_then(|i| update::run(&s, node, Arc::new(i), &label, &done.0.update_cancel)) {
                log::warn!("DroneCAN update of node {node}: {e}");
                let said = |u: &CanUpdateState| matches!(u.phase, CanUpdatePhase::Failed | CanUpdatePhase::Cancelled);
                if !s.state().update.as_ref().is_some_and(said) {
                    s.set_update(state(CanUpdatePhase::Failed, Some(e)));
                }
            }
        };
        let spawned = std::thread::Builder::new().name("dronecan update".into()).spawn(work);
        spawned.map(|_| ()).map_err(|e| {
            self.updating.store(false, Ordering::SeqCst);
            e.to_string()
        })
    }

    pub fn cancel_update(&self) {
        self.update_cancel.store(true, Ordering::Relaxed);
    }

    /// Published firmware for `node` (the beta when `beta`): None when there is none.
    pub fn find_update(&self, epoch: u64, node: u8, beta: bool) -> Result<Option<CanFirmwareOffer>, String> {
        let (n, _) = self.session_of(epoch)?.node(node).ok_or_else(|| format!("node {node} is not on the bus"))?;
        let name = n.name.ok_or_else(|| format!("node {node} has not told its name yet"))?;
        update::find_update(&name, n.hw_version.as_deref().unwrap_or(""), beta)
    }

    /// Mark the nodes with newer published firmware (ArduPilot's manifest), or none when off.
    pub fn check_updates(&self, on: bool) -> Result<(), String> {
        let Ok(s) = self.session() else {
            return Ok(());
        };
        let newer = if on {
            update::updates_available(&update::manifest()?, &s.node_infos())
        } else {
            Default::default()
        };
        s.set_updates_available(newer);
        Ok(())
    }

    pub fn start_passthrough(&self, epoch: u64, kind: CanPassthroughKind, node: Option<u8>, port: u16, baud: u32) -> Result<(), String> {
        let s = self.session_of(epoch)?;
        self.stop_passthrough();
        let p = Passthrough::start(s, kind, node, port, baud)?;
        let mut slot = lock(&self.slot);
        if slot.epoch != epoch || slot.session.is_none() {
            drop(slot);
            return Err("DroneCAN is not connected".into());
        }
        slot.passthrough = Some(p);
        Ok(())
    }

    pub fn stop_passthrough(&self) {
        let p = lock(&self.slot).passthrough.take();
        drop(p);
    }
}

/// Every DroneCAN message type MCS knows, by name.
pub fn message_types() -> Vec<MessageType> {
    let types = Registry::builtin().types.iter();
    let messages = types.filter(|t| t.kind != dsdl::Kind::Service);
    let mut v: Vec<_> = messages
        .filter_map(|t| {
            Some(MessageType {
                name: t.full_name.clone(),
                id: t.dtid?,
            })
        })
        .collect();
    v.sort_by_key(|t| t.name.to_lowercase());
    v
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Instant;

    use mcs_vehicle::dronecan::fake::FakeNode;
    use mcs_vehicle::dronecan::iface::loopback_pair;

    use super::*;

    pub fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !ok() {
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A host on an in-memory bus with one fake node, 10.
    pub fn bus() -> (Arc<Host>, FakeNode) {
        let host = Arc::new(Host::default());
        let node = plug(&host);
        (host, node)
    }

    pub fn plug(host: &Host) -> FakeNode {
        let (ours, theirs) = loopback_pair();
        let node = FakeNode::start(theirs, 10, 0, "org.ardupilot.fake");
        let options = SessionOptions {
            local_node: 127,
            dna: false,
            log_file: None,
            description: "Fake".into(),
        };
        host.attach(Session::start(Box::new(ours), options).unwrap(), Kind::MavCan1, None);
        until("the node tells its name", || {
            host.view().session.is_some_and(|s| s.nodes.iter().any(|n| n.name.is_some()))
        });
        node
    }

    #[test]
    fn nothing_without_a_session() {
        let host = Arc::new(Host::default());
        let hub = Arc::new(Hub::new(|_| {}));
        let request = |kind, port: &str, iface: &str| Request {
            options: Options {
                kind,
                slcan_bus: 1,
                ..Default::default()
            },
            port: port.into(),
            iface: iface.into(),
            sysid: None,
        };
        // All refused before any port is opened.
        for (r, why) in [
            (request(Kind::MavCan1, "", ""), "connect a vehicle first"),
            (request(Kind::Slcan, "", ""), "pick the SLCAN serial port"),
            (request(Kind::Slcan, "COM_NONE", ""), "needs MCS connected to it on a serial"),
            (request(Kind::Mcast1, "", "localhost"), "not an IPv4 address"),
        ] {
            let e = host.connect(&hub, &r).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        assert!(host.session().is_err());
        assert!(host.set_filter(None).is_err());
        assert!(host.start_update(0, 10, Image::Url(String::new()), String::new()).is_err());
        assert!(host.view().session.is_none());
    }

    #[test]
    fn a_session_that_ends_leaves_its_state() {
        let (host, node) = bus();
        let hub = Arc::new(Hub::new(|_| {}));
        let mut r = Request {
            options: Options::default(),
            port: String::new(),
            iface: String::new(),
            sysid: None,
        };
        assert!(host.connect(&hub, &r).unwrap_err().contains("already connected"));
        // The other end is gone, as when the link closes.
        drop(node);
        until("it ends", || !host.view().connected());
        let v = host.view();
        assert!(v.session.unwrap().error.unwrap().contains("Connection lost"));
        assert!(host.session().is_err());
        r.options.local_node = 0;
        assert!(host.connect(&hub, &r).unwrap_err().contains("1-127"));
        host.disconnect(&hub);
        assert!(host.view().session.is_none());
    }

    #[test]
    fn updates_a_node_from_a_file() {
        let (host, node) = bus();
        let file = std::env::temp_dir().join(format!("mcs-dronecan-{}.bin", std::process::id()));
        let image: Vec<u8> = (0..3000u32).map(|i| i as u8).collect();
        std::fs::write(&file, &image).unwrap();
        let epoch = host.view().epoch;
        assert!(
            host.start_update(epoch - 1, 10, Image::File(file.clone()), "old".into()).is_err(),
            "another bus"
        );
        host.start_update(epoch, 10, Image::File(file.clone()), "fw.bin".into()).unwrap();
        assert!(
            host.start_update(epoch, 10, Image::File(file.clone()), "fw.bin".into()).is_err(),
            "one at a time"
        );
        until("updated", || {
            let u = host.view().session.and_then(|s| s.update);
            u.is_some_and(|u| u.phase == CanUpdatePhase::Done)
        });
        assert_eq!(node.log.lock().unwrap().firmware.as_deref(), Some(&image[..]));
        until("another may start", || !host.updating.load(Ordering::SeqCst));
        let _ = std::fs::remove_file(&file);
        host.start_update(epoch, 10, Image::File(file), "gone.bin".into()).unwrap();
        until("a missing file fails", || {
            let u = host.view().session.and_then(|s| s.update);
            u.is_some_and(|u| u.phase == CanUpdatePhase::Failed && u.message.is_some())
        });
    }

    #[test]
    fn a_passthrough_ends_with_the_session() {
        let (host, _node) = bus();
        let epoch = host.view().epoch;
        host.start_passthrough(epoch, CanPassthroughKind::Rtcm, None, 14793, 230_400).unwrap();
        assert_eq!(host.view().passthrough.unwrap().port, 14793);
        host.disconnect(&Arc::new(Hub::new(|_| {})));
        assert!(host.view().passthrough.is_none());
        std::net::TcpListener::bind(("127.0.0.1", 14793)).unwrap();
    }

    #[test]
    fn message_types_are_listed() {
        let v = message_types();
        assert!(v.iter().any(|t| t.name == "uavcan.equipment.gnss.Fix2" && t.id == 1063));
        assert!(v.iter().all(|t| t.name != "uavcan.protocol.GetNodeInfo"));
    }
}
