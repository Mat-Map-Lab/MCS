//! VEHICLE > DroneCAN commands (`mcs_vehicle::dronecan`): connect MCS to a CAN bus (SLCAN,
//! MAVLink CAN1 / CAN2, multicast), the node table, inspector, stats and debug log (polled by the
//! page), node parameters, restart, firmware updates, GPS passthroughs.
//!
//! One session at a time. SLCAN on the autopilot's own port closes the MAVLink link first (the
//! port changes protocol) and, after Disconnect, opens it again once the autopilot is back on
//! MAVLink (CAN_SLCAN_TIMOUT = 2 s).

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mcs_vehicle::dronecan::iface::{self, CanPort, MavCan, Mcast, Slcan};
use mcs_vehicle::dronecan::passthrough::{CanPassthroughKind, CanPassthroughState, Passthrough};
use mcs_vehicle::dronecan::session::{CanInspect, CanMessageEntry, CanParam, CanParamValue, CanStatsRow, CanTransferKind, CanUpdatePhase, CanUpdateState, DroneCanState, Session, SessionOptions};
use mcs_vehicle::dronecan::update::{self, CanFirmwareOffer};
use mcs_vehicle::link::LinkConfig;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, State};

use crate::AppState;

/// How MCS reaches the CAN bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum CanInterfaceKind {
    /// A serial port speaking SLCAN: a CAN adapter, or the autopilot's USB switched to SLCAN.
    Slcan,
    /// The autopilot forwards its CAN bus 1 over MAVLink.
    MavCan1,
    MavCan2,
    /// UDP multicast 239.65.82.0 / .1 (ArduPilot SITL's CAN buses).
    Mcast1,
    Mcast2,
}

/// The page's Connect settings.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CanConnectOptions {
    pub kind: CanInterfaceKind,
    /// SLCAN: the serial port and its baud rate.
    #[cfg_attr(feature = "ts", ts(optional))]
    pub port: Option<String>,
    #[cfg_attr(feature = "ts", ts(optional))]
    pub baud: Option<u32>,
    /// SLCAN on the port MCS is connected to the autopilot on: switch it to SLCAN on this CAN bus
    /// (1 or 2) first.
    #[cfg_attr(feature = "ts", ts(optional))]
    pub slcan_bus: Option<u8>,
    /// MAVLink CAN: the vehicle (system id).
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sysid: Option<u8>,
    /// Multicast: the network interface's IPv4 address (empty: the default one).
    #[cfg_attr(feature = "ts", ts(optional))]
    pub iface: Option<String>,
    /// MCS's node id on the bus (1-127).
    pub local_node: u8,
    /// Run the dynamic node id allocator.
    pub dna: bool,
    /// Log every frame to a `.can` file in the logs folder.
    pub log: bool,
}

/// What the DroneCAN page polls.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DroneCanView {
    /// None: not connected (and nothing to show from a session that ended).
    pub session: Option<DroneCanState>,
    pub kind: Option<CanInterfaceKind>,
    pub passthrough: Option<CanPassthroughState>,
    /// MAVLink CAN: the forwarding filter in use (None: everything).
    pub filter: Option<Vec<u16>>,
    /// Waiting for the autopilot to come back on MAVLink after SLCAN.
    pub reconnecting: bool,
    /// Update checks are on (newer published firmware shown per node).
    pub check_updates: bool,
}

/// A parameter operation of ExecuteOpcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum CanParamOpcode {
    /// Save to the node's non-volatile storage.
    Save,
    /// Erase it: defaults after the node restarts.
    Erase,
}

/// A DroneCAN message type (the forwarding filter's list).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CanTypeInfo {
    pub name: String,
    pub id: u16,
    pub service: bool,
}

#[derive(Default)]
pub(crate) struct DroneCanHost {
    session: Mutex<Option<Arc<Session>>>,
    /// The last session's state once it stopped by itself (its error stays on the page).
    ended: Mutex<Option<DroneCanState>>,
    kind: Mutex<Option<CanInterfaceKind>>,
    mavcan: Mutex<Option<Arc<MavCan>>>,
    filter: Mutex<Option<Vec<u16>>>,
    passthrough: Mutex<Option<Passthrough>>,
    /// The MAVLink link SLCAN took over: opened again after Disconnect.
    give_back: Mutex<Option<LinkConfig>>,
    reconnecting: Arc<AtomicBool>,
    params_cancel: Arc<AtomicBool>,
    update_cancel: Arc<AtomicBool>,
    updating: Arc<AtomicBool>,
    check_updates: AtomicBool,
}

impl DroneCanHost {
    fn session(&self) -> Result<Arc<Session>, String> {
        self.session.lock().unwrap().clone().filter(|s| s.is_running()).ok_or_else(|| "DroneCAN is not connected".to_string())
    }
}

/// Run blocking work (serial ports, the bus, downloads) off the async runtime's threads.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

fn can_log_path(hub: &mcs_vehicle::hub::Hub, default_logs: PathBuf) -> PathBuf {
    let dir = hub.log_dir().unwrap_or(default_logs).join("dronecan");
    dir.join(format!("{}.can", mcs_util::local_time::now().file_stamp()))
}

#[tauri::command]
pub(crate) async fn dronecan_connect<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, host: State<'_, Arc<DroneCanHost>>, options: CanConnectOptions) -> Result<DroneCanView, String> {
    if host.session.lock().unwrap().as_ref().is_some_and(|s| s.is_running()) {
        return Err("DroneCAN is already connected: disconnect first".into());
    }
    if !(1..=127).contains(&options.local_node) {
        return Err("MCS's node id must be 1-127".into());
    }
    let hub = state.hub.clone();
    let host2 = host.inner().clone();
    let logs = crate::tlog::default_dir(&app);
    let app2 = app.clone();
    blocking(move || {
        let o = options;
        let mut mavcan = None;
        let (port, description): (Box<dyn CanPort>, String) = match o.kind {
            CanInterfaceKind::Slcan => {
                let name = o.port.clone().filter(|p| !p.is_empty()).ok_or("pick the SLCAN serial port")?;
                let mut baud = o.baud.unwrap_or(115_200);
                if let Some(bus) = o.slcan_bus {
                    // The autopilot's own port: switch it, close MAVLink, take the port.
                    let cfg = hub.link_config();
                    let Some(LinkConfig::Serial { port: p, baud: b }) = cfg.clone() else {
                        return Err("SLCAN through the autopilot needs MCS connected to it on a serial (USB) port".into());
                    };
                    if !p.eq_ignore_ascii_case(&name) {
                        return Err(format!("MCS is connected to the autopilot on {p}, not {name}"));
                    }
                    let sysid = o.sysid.or_else(|| hub.vehicle_ids().first().copied()).ok_or("no vehicle connected")?;
                    // The port stops speaking MAVLink next: the joystick's release goes out first.
                    crate::joystick::release_now(&app2, "the autopilot's port was switched to SLCAN");
                    iface::autopilot_to_slcan(&hub, sysid, bus)?;
                    hub.disconnect();
                    *host2.give_back.lock().unwrap() = cfg;
                    baud = b;
                    std::thread::sleep(Duration::from_millis(500));
                }
                let port = Slcan::open(&name, baud)?;
                (Box::new(port), format!("SLCAN {name}"))
            }
            CanInterfaceKind::MavCan1 | CanInterfaceKind::MavCan2 => {
                let bus = if o.kind == CanInterfaceKind::MavCan1 { 1 } else { 2 };
                let sysid = o.sysid.or_else(|| hub.vehicle_ids().first().copied()).ok_or("connect a vehicle first (MAVLink CAN goes through the autopilot)")?;
                if hub.playback().is_some() {
                    return Err("a telemetry log is playing: MAVLink CAN needs a live vehicle".into());
                }
                let p = Arc::new(MavCan::start(hub.clone(), sysid, bus)?);
                mavcan = Some(p.clone());
                (Box::new(p), format!("MAVLink CAN{bus} (vehicle {sysid})"))
            }
            CanInterfaceKind::Mcast1 | CanInterfaceKind::Mcast2 => {
                let bus = if o.kind == CanInterfaceKind::Mcast1 { 0 } else { 1 };
                let ip = match o.iface.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(s) => s.parse::<Ipv4Addr>().map_err(|_| format!("{s} is not an IPv4 address"))?,
                    None => Ipv4Addr::UNSPECIFIED,
                };
                (Box::new(Mcast::open(bus, ip)?), format!("Multicast CAN{} (239.65.82.{bus})", bus + 1))
            }
        };
        let log_file = o.log.then(|| can_log_path(&hub, logs));
        let session = Arc::new(Session::start(port, SessionOptions { local_node: o.local_node, dna: o.dna, log_file, description: description.clone() })?);
        log::info!("DroneCAN connected: {description}");
        *host2.session.lock().unwrap() = Some(session);
        *host2.ended.lock().unwrap() = None;
        *host2.kind.lock().unwrap() = Some(o.kind);
        *host2.mavcan.lock().unwrap() = mavcan;
        *host2.filter.lock().unwrap() = None;
        Ok(())
    })
    .await?;
    Ok(view(&host))
}

/// Stop the session (and a passthrough or update with it). After SLCAN on the autopilot's port,
/// MAVLink is opened again on it 2.5 s later.
#[tauri::command]
pub(crate) async fn dronecan_disconnect(state: State<'_, AppState>, host: State<'_, Arc<DroneCanHost>>) -> Result<DroneCanView, String> {
    let host2 = host.inner().clone();
    let hub = state.hub.clone();
    blocking(move || {
        stop(&host2);
        if let Some(cfg) = host2.give_back.lock().unwrap().take() {
            let flag = host2.reconnecting.clone();
            flag.store(true, Ordering::Relaxed);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(2500));
                if !hub.is_connected()
                    && let Err(e) = hub.connect(cfg)
                {
                    log::warn!("reconnecting MAVLink after SLCAN: {e}");
                }
                flag.store(false, Ordering::Relaxed);
            });
        }
        Ok(())
    })
    .await?;
    Ok(view(&host))
}

fn stop(host: &DroneCanHost) {
    host.update_cancel.store(true, Ordering::Relaxed);
    host.params_cancel.store(true, Ordering::Relaxed);
    host.passthrough.lock().unwrap().take();
    if let Some(s) = host.session.lock().unwrap().take() {
        s.stop();
        log::info!("DroneCAN disconnected");
    }
    *host.mavcan.lock().unwrap() = None;
    *host.kind.lock().unwrap() = None;
    *host.ended.lock().unwrap() = None;
}

fn view(host: &DroneCanHost) -> DroneCanView {
    let mut session = host.session.lock().unwrap().as_ref().map(|s| s.state());
    // A session that ended by itself (port unplugged, link lost): keep its last state and error,
    // and let it go.
    if session.as_ref().is_some_and(|s| !s.connected) {
        let ended = session.clone();
        host.passthrough.lock().unwrap().take();
        if let Some(s) = host.session.lock().unwrap().take() {
            s.stop();
        }
        *host.ended.lock().unwrap() = ended;
    }
    if session.is_none() {
        session = host.ended.lock().unwrap().clone();
    }
    DroneCanView {
        session,
        kind: *host.kind.lock().unwrap(),
        passthrough: host.passthrough.lock().unwrap().as_ref().map(|p| p.state()),
        filter: host.filter.lock().unwrap().clone(),
        reconnecting: host.reconnecting.load(Ordering::Relaxed),
        check_updates: host.check_updates.load(Ordering::Relaxed),
    }
}

#[tauri::command]
pub(crate) async fn dronecan_state(host: State<'_, Arc<DroneCanHost>>) -> Result<DroneCanView, String> {
    Ok(view(&host))
}

#[tauri::command]
pub(crate) async fn dronecan_inspector(host: State<'_, Arc<DroneCanHost>>) -> Result<Vec<CanMessageEntry>, String> {
    Ok(host.session.lock().unwrap().as_ref().map(|s| s.inspector()).unwrap_or_default())
}

#[tauri::command]
pub(crate) async fn dronecan_inspect(host: State<'_, Arc<DroneCanHost>>, node: u8, type_name: String, kind: CanTransferKind) -> Result<Option<CanInspect>, String> {
    Ok(host.session.lock().unwrap().as_ref().and_then(|s| s.inspect(node, &type_name, kind)))
}

#[tauri::command]
pub(crate) async fn dronecan_stats(host: State<'_, Arc<DroneCanHost>>) -> Result<Vec<CanStatsRow>, String> {
    Ok(host.session.lock().unwrap().as_ref().map(|s| s.stats()).unwrap_or_default())
}

/// Every DroneCAN message and service type MCS knows (by name).
#[tauri::command]
pub(crate) async fn dronecan_message_types() -> Result<Vec<CanTypeInfo>, String> {
    blocking(|| {
        let reg = mcs_vehicle::dronecan::dsdl::Registry::builtin();
        let mut v: Vec<CanTypeInfo> = reg
            .types
            .iter()
            .filter_map(|t| Some(CanTypeInfo { name: t.full_name.clone(), id: t.dtid?, service: t.kind == mcs_vehicle::dronecan::dsdl::Kind::Service }))
            .collect();
        v.sort_by_key(|a| a.name.to_lowercase());
        Ok(v)
    })
    .await
}

/// MAVLink CAN: forward only these type ids (None: everything).
#[tauri::command]
pub(crate) async fn dronecan_set_filter(host: State<'_, Arc<DroneCanHost>>, ids: Option<Vec<u16>>) -> Result<(), String> {
    let m = host.mavcan.lock().unwrap().clone().ok_or("the filter is for MAVLink CAN only")?;
    let ids2 = ids.clone();
    blocking(move || m.set_filter(ids2.as_deref())).await?;
    *host.filter.lock().unwrap() = ids;
    Ok(())
}

#[tauri::command]
pub(crate) async fn dronecan_params_read(host: State<'_, Arc<DroneCanHost>>, node: u8) -> Result<Vec<CanParam>, String> {
    let s = host.session()?;
    let cancel = host.params_cancel.clone();
    cancel.store(false, Ordering::Relaxed);
    blocking(move || s.read_params(node, &cancel)).await
}

#[tauri::command]
pub(crate) async fn dronecan_params_cancel(host: State<'_, Arc<DroneCanHost>>) -> Result<(), String> {
    host.params_cancel.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub(crate) async fn dronecan_param_set(host: State<'_, Arc<DroneCanHost>>, node: u8, name: String, value: CanParamValue) -> Result<CanParam, String> {
    let s = host.session()?;
    blocking(move || s.set_param(node, &name, &value)).await
}

#[tauri::command]
pub(crate) async fn dronecan_param_opcode(host: State<'_, Arc<DroneCanHost>>, node: u8, opcode: CanParamOpcode) -> Result<(), String> {
    let s = host.session()?;
    blocking(move || s.param_opcode(node, if opcode == CanParamOpcode::Save { 0 } else { 1 })).await
}

#[tauri::command]
pub(crate) async fn dronecan_restart(host: State<'_, Arc<DroneCanHost>>, node: u8) -> Result<(), String> {
    let s = host.session()?;
    blocking(move || s.restart(node)).await
}

/// Start a firmware update of `node` from a file (`.bin` / `.apj`) or a URL; progress in the
/// state's `update`.
#[tauri::command]
pub(crate) async fn dronecan_update(host: State<'_, Arc<DroneCanHost>>, node: u8, path: Option<String>, url: Option<String>, label: Option<String>) -> Result<(), String> {
    let s = host.session()?;
    if host.updating.swap(true, Ordering::SeqCst) {
        return Err("a firmware update is running".into());
    }
    let (cancel, updating) = (host.update_cancel.clone(), host.updating.clone());
    cancel.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        let label = label.or_else(|| path.as_ref().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string())).unwrap_or_else(|| "firmware".into());
        let image = match (&path, &url) {
            (Some(p), _) => update::load_image(std::path::Path::new(p)),
            (None, Some(u)) => {
                s.set_update(Some(CanUpdateState { node, file: label.clone(), phase: CanUpdatePhase::Downloading, sent: 0, total: 0, message: None }));
                update::download(u)
            }
            _ => Err("no firmware given".into()),
        };
        let r = image.and_then(|img| update::run(&s, node, Arc::new(img), &label, &cancel));
        if let Err(e) = r {
            log::warn!("DroneCAN update of node {node}: {e}");
            if s.state().update.as_ref().is_none_or(|u| !matches!(u.phase, CanUpdatePhase::Failed | CanUpdatePhase::Cancelled)) {
                s.set_update(Some(CanUpdateState { node, file: label, phase: CanUpdatePhase::Failed, sent: 0, total: 0, message: Some(e) }));
            }
        }
        updating.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[tauri::command]
pub(crate) async fn dronecan_update_cancel(host: State<'_, Arc<DroneCanHost>>) -> Result<(), String> {
    host.update_cancel.store(true, Ordering::Relaxed);
    Ok(())
}

/// Published firmware for `node` (the beta when `beta`): None when there is none.
#[tauri::command]
pub(crate) async fn dronecan_find_update(host: State<'_, Arc<DroneCanHost>>, node: u8, beta: bool) -> Result<Option<CanFirmwareOffer>, String> {
    let s = host.session()?;
    blocking(move || {
        let (n, _) = s.node(node).ok_or_else(|| format!("node {node} is not on the bus"))?;
        let name = n.name.ok_or_else(|| format!("node {node} has not told its name yet"))?;
        update::find_update(&name, n.hw_version.as_deref().unwrap_or(""), beta)
    })
    .await
}

/// Turn update checks on or off; on, look now (ArduPilot's manifest) and mark nodes with newer
/// published firmware. The page calls it again when new nodes have told their names.
#[tauri::command]
pub(crate) async fn dronecan_check_updates(host: State<'_, Arc<DroneCanHost>>, on: bool) -> Result<(), String> {
    host.check_updates.store(on, Ordering::Relaxed);
    let Ok(s) = host.session() else { return Ok(()) };
    if !on {
        s.set_updates_available(Default::default());
        return Ok(());
    }
    blocking(move || {
        let builds = update::manifest()?;
        s.set_updates_available(update::updates_available(&builds, &s.node_infos()));
        Ok(())
    })
    .await
}

#[tauri::command]
pub(crate) async fn dronecan_passthrough_start(host: State<'_, Arc<DroneCanHost>>, kind: CanPassthroughKind, node: Option<u8>, port: u16, baud: u32) -> Result<(), String> {
    let s = host.session()?;
    host.passthrough.lock().unwrap().take();
    let p = blocking(move || Passthrough::start(s, kind, node, port, baud)).await?;
    *host.passthrough.lock().unwrap() = Some(p);
    Ok(())
}

#[tauri::command]
pub(crate) async fn dronecan_passthrough_stop(host: State<'_, Arc<DroneCanHost>>) -> Result<(), String> {
    let p = host.passthrough.lock().unwrap().take();
    blocking(move || {
        drop(p);
        Ok(())
    })
    .await
}
