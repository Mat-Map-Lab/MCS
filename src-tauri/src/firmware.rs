//! VEHICLE > Install Firmware: flash the flight controller through its USB bootloader
//! (mcs-firmware, which the `mcs-flash` command-line tool uses too), from a file or a build
//! published in ArduPilot's manifest (downloaded first, before the vehicle is touched). Progress
//! is polled (`firmware_state`), as the DroneCAN update's is.
//!
//! With a vehicle connected over USB, MCS first restarts it into its bootloader:
//! MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN with param1 = 3, "reboot autopilot and keep it in the
//! bootloader until upgraded" (https://mavlink.io/en/messages/common.html#MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN),
//! then lets go of the port (no auto-reconnect) and waits for the bootloader's port. Refused while
//! armed. Without a vehicle it scans (mcs-firmware's `find`): a port that appears or names itself a
//! bootloader is probed, and an autopilot plugged in but not connected is found by listening for
//! its heartbeat and restarted the same way (mcs-vehicle's `usb_autopilot`): only a disarmed one,
//! and never on a USB-serial adapter (a telemetry radio's port, whose vehicle may be far away).
//!
//! A bootloader goes on through the chip's own USB DFU mode (`firmware_install_bootloader`,
//! mcs-firmware's `dfu`): ArduPilot's published `<board>_bl.bin`, or a file. It runs with the same
//! state, cancel and thread as a firmware update (`job` says which), waiting for a board in DFU
//! mode to appear. Updating the bootloader of a running ArduPilot is a setup command
//! (`SetupCommand::FlashBootloader`).

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use mcs_firmware::apj::Apj;
use mcs_firmware::bootloader::{self, BoardInfo, FlashStage};
use mcs_firmware::dfu;
use mcs_firmware::dfu_usb::{self, DfuDevice};
use mcs_firmware::find::{self, Where};
use mcs_firmware::manifest::{self, FirmwareBuild, FirmwareRelease, FirmwareVehicle};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;
use mcs_vehicle::usb_autopilot::{self, Found};
use serde::Serialize;
use tauri::State;

use crate::AppState;

/// How long to wait for the bootloader's port.
const WAIT: Duration = Duration::from_secs(60);
/// The autopilot's answer to the restart; it may restart before it answers.
const RESTART_ANSWER: Duration = Duration::from_secs(3);
/// How long a port that was already there is listened to for an autopilot's heartbeat (sent at
/// 1 Hz).
const LISTEN: Duration = Duration::from_millis(2500);

/// What is being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum FlashJob {
    /// Firmware, through the board's bootloader.
    #[default]
    Firmware,
    /// A bootloader, through the chip's DFU mode.
    Bootloader,
}

/// Where an update is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum FlashPhase {
    Idle,
    /// Downloading the published firmware.
    Downloading,
    /// Restarting the connected autopilot into its bootloader.
    Restarting,
    /// Waiting for the bootloader's port (plug the board in, or it is restarting), or for a board
    /// in DFU mode.
    Waiting,
    /// Reading what board it is, checking the file fits.
    Identify,
    Erase,
    Program,
    /// Comparing the board's CRC of its flash with the file's (a bootloader: reading it back).
    Verify,
    /// Starting the new firmware (a bootloader: leaving DFU mode).
    Boot,
    Done,
    Failed,
    Cancelled,
}

impl FlashPhase {
    fn running(self) -> bool {
        !matches!(self, FlashPhase::Idle | FlashPhase::Done | FlashPhase::Failed | FlashPhase::Cancelled)
    }
}

/// The update in progress, or the last one.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FlashState {
    pub job: FlashJob,
    pub phase: FlashPhase,
    /// The firmware file's name.
    pub file: Option<String>,
    /// The bootloader's port, once found.
    pub port: Option<String>,
    /// What the bootloader said about the board (after a successful update).
    pub board: Option<BoardInfo>,
    /// Bytes written so far, while programming.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub done: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
    /// Why it stopped, and what state the board is in. While waiting: why a board found was not
    /// used (an armed autopilot).
    pub message: Option<String>,
    /// The old firmware was erased, or may have been: the board waits in its bootloader until it is flashed.
    pub erased: bool,
}

impl Default for FlashState {
    fn default() -> Self {
        FlashState {
            job: FlashJob::Firmware,
            phase: FlashPhase::Idle,
            file: None,
            port: None,
            board: None,
            done: 0,
            total: 0,
            message: None,
            erased: false,
        }
    }
}

/// What a firmware file is for, shown before it is flashed.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FirmwareFileInfo {
    pub board_id: u32,
    pub board_revision: Option<u32>,
    /// The board's name, e.g. "CubeOrange".
    pub summary: Option<String>,
    /// The commit it was built from (the file does not name the firmware version).
    pub git_identity: Option<String>,
    /// Bytes of the image.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub size: u64,
    /// The file has an external flash image (not supported yet: it would be refused).
    pub external_flash: bool,
}

/// Builds read from the manifest, per vehicle and release, with the manifest file's time.
type BuildCache = HashMap<(FirmwareVehicle, FirmwareRelease), (SystemTime, Arc<Vec<FirmwareBuild>>)>;
/// The stable versions per vehicle, with the manifest file's time.
type VersionCache = Option<(SystemTime, Arc<HashMap<FirmwareVehicle, Vec<String>>>)>;

#[derive(Default)]
pub(crate) struct FirmwareHost {
    cancel: Arc<AtomicBool>,
    state: Arc<Mutex<FlashState>>,
    builds: Arc<Mutex<BuildCache>>,
    versions: Arc<Mutex<VersionCache>>,
}

/// The published .apj builds of `vehicle` / `release`, one per board (ArduPilot's manifest,
/// downloaded at most once a day).
#[tauri::command]
pub(crate) async fn firmware_builds(
    host: State<'_, Arc<FirmwareHost>>,
    vehicle: FirmwareVehicle,
    release: FirmwareRelease,
) -> Result<Vec<FirmwareBuild>, String> {
    let cache = host.builds.clone();
    tauri::async_runtime::spawn_blocking(move || {
        manifest::with_cached(|list| {
            if let Some((t, b)) = cache.lock().unwrap().get(&(vehicle, release.clone()))
                && *t == list.stamp
            {
                return Ok(b.as_ref().clone());
            }
            let builds = manifest::autopilot_builds(|keep| list.scan(keep), vehicle, &release)?;
            cache.lock().unwrap().insert((vehicle, release.clone()), (list.stamp, Arc::new(builds.clone())));
            Ok(builds)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The stable versions ArduPilot publishes for `vehicle`, newest first (each one a
/// `FirmwareRelease::Version` for `firmware_builds`). From the same manifest, every vehicle's
/// read in one pass.
#[tauri::command]
pub(crate) async fn firmware_versions(host: State<'_, Arc<FirmwareHost>>, vehicle: FirmwareVehicle) -> Result<Vec<String>, String> {
    let cache = host.versions.clone();
    tauri::async_runtime::spawn_blocking(move || {
        manifest::with_cached(|list| {
            let cached = cache.lock().unwrap().clone();
            let all = match cached {
                Some((t, all)) if t == list.stamp => all,
                _ => {
                    let all = Arc::new(manifest::stable_versions(|keep| list.scan(keep))?);
                    *cache.lock().unwrap() = Some((list.stamp, all.clone()));
                    all
                }
            };
            Ok(all.get(&vehicle).cloned().unwrap_or_default())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// What a firmware file (.apj / .px4) is for.
#[tauri::command]
pub(crate) async fn firmware_file_info(path: String) -> Result<FirmwareFileInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let a = Apj::load(Path::new(&path))?;
        Ok(FirmwareFileInfo {
            board_id: a.board_id,
            board_revision: a.board_revision,
            summary: a.summary,
            git_identity: a.git_identity,
            size: a.image.len() as u64,
            external_flash: a.extf_image.is_some(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Where the firmware comes from.
enum Source {
    File(Apj),
    Published(FirmwareBuild),
}

/// Start flashing the file `path`, or the published `build` (downloaded first). `sysid`: the connected vehicle, restarted into its bootloader first
/// (refused while armed, or when its link is not a serial port), only on link `link`
/// (`LinkStatus.link` the vehicle was chosen and its parameters saved on: refused once another
/// link is open, which may bring another vehicle with the same system ID). Without `sysid`, MCS
/// scans for the board (see the module doc). Progress in `firmware_state`.
#[tauri::command]
pub(crate) async fn firmware_flash(
    state: State<'_, AppState>,
    host: State<'_, Arc<FirmwareHost>>,
    path: Option<String>,
    build: Option<FirmwareBuild>,
    sysid: Option<u8>,
    link: Option<u64>,
) -> Result<(), String> {
    let hub = state.hub.clone();
    let restart = match sysid {
        None => None,
        // Checked on one link (no link change while checking): the restart is refused later if
        // another has replaced it by then.
        Some(sysid) => Some(hub.with_steady_link(|now| {
            let link = link.ok_or("Load firmware: no link given for the vehicle.")?;
            if now != link {
                return Err("The connection changed after the vehicle was chosen: nothing was loaded. Start again.".into());
            }
            vehicle_ready(&hub, sysid)?;
            match hub.link_config() {
                Some(LinkConfig::Serial { port, .. }) => Ok(Restart { sysid, port, link }),
                Some(_) => Err("Firmware is loaded over the board's USB cable: connect to the vehicle over USB, or disconnect and plug the board in.".into()),
                None => Err("The vehicle is no longer connected.".into()),
            }
        })?),
    };
    // The restart keeps the board in its bootloader until it is flashed, and MCS flashes over the
    // board's own USB port: never over a telemetry radio (a USB-serial adapter), whose vehicle may
    // be far away, nor a port that cannot be shown to be a board's USB port.
    if let Some(r) = &restart {
        let port = r.port.clone();
        let ports = tauri::async_runtime::spawn_blocking(find::ports).await.map_err(|e| e.to_string())?;
        let found = ports
            .map_err(|e| format!("MCS {e}. Nothing was written."))?
            .into_iter()
            .find(|p| p.name == port);
        usb_port_check(&port, found.as_ref())?;
    }
    let (source, label) = match (path, build) {
        (Some(path), None) => {
            let p = path.clone();
            let apj = tauri::async_runtime::spawn_blocking(move || Apj::load(Path::new(&p)))
                .await
                .map_err(|e| e.to_string())??;
            (Source::File(apj), file_name(&path))
        }
        (None, Some(b)) => {
            let label = format!(
                "{} {}{}",
                b.platform,
                b.version,
                b.url.rsplit('/').next().map(|f| format!(" ({f})")).unwrap_or_default()
            );
            (Source::Published(b), label)
        }
        _ => return Err("Choose a firmware file or a published build.".into()),
    };
    // The ports there before the update: never probed, unless they name themselves a bootloader
    // (they may be listened to). Taken now, before a download, so a board plugged in while it
    // downloads is one MCS probes. With a vehicle to restart, taken just before the restart instead.
    let ignore: HashSet<String> = if restart.is_none() {
        find::port_names().map_err(|e| format!("MCS {e}. Nothing was written."))?.into_iter().collect()
    } else {
        HashSet::new()
    };
    {
        let mut s = host.state.lock().unwrap();
        if s.phase.running() {
            return Err("A firmware update is already running.".into());
        }
        let phase = match (&source, &restart) {
            (Source::Published(_), _) => FlashPhase::Downloading,
            (_, Some(_)) => FlashPhase::Restarting,
            _ => FlashPhase::Waiting,
        };
        *s = FlashState {
            phase,
            file: Some(label),
            ..FlashState::default()
        };
    }
    host.cancel.store(false, Ordering::Relaxed);
    let (cancel, shared) = (host.cancel.clone(), host.state.clone());
    let spawned = std::thread::Builder::new().name("firmware".into()).spawn(move || {
        let set = |f: &dyn Fn(&mut FlashState)| f(&mut shared.lock().unwrap());
        let r = catch_unwind(AssertUnwindSafe(|| run(&hub, source, ignore, restart, &cancel, &set)));
        let failed = match r {
            Ok(Ok(())) => return,
            Ok(Err(e)) => e,
            Err(_) => "MCS hit an internal error during the update (see the system log). If the board does not start, flash it again.".into(),
        };
        log::warn!("firmware: {failed}");
        let cancelled = cancel.load(Ordering::Relaxed);
        set(&|s| {
            s.phase = if cancelled { FlashPhase::Cancelled } else { FlashPhase::Failed };
            s.message = Some(failed.clone());
        });
    });
    not_started(&host.state, spawned)
}

/// A thread that could not be started: the update is over before it began (else it would stay
/// "running" with nothing to end it, and refuse every new start).
fn not_started<T>(state: &Mutex<FlashState>, spawned: std::io::Result<T>) -> Result<(), String> {
    spawned.map(|_| ()).map_err(|e| {
        let msg = format!("MCS could not start the update ({e}). Nothing was written.");
        let mut s = state.lock().unwrap();
        s.phase = FlashPhase::Failed;
        s.message = Some(msg.clone());
        msg
    })
}

/// The vehicle `sysid` is heard and disarmed.
fn vehicle_ready(hub: &Hub, sysid: u8) -> Result<(), String> {
    match hub.vehicle_snapshot(sysid) {
        Some(v) if v.connected && !v.armed => Ok(()),
        Some(v) if v.armed => Err("The vehicle is armed: disarm it before loading firmware.".into()),
        _ => Err("The vehicle is no longer heard: connect to it again.".into()),
    }
}

/// The connected vehicle to restart into its bootloader, as checked when the update started.
/// Whether the vehicle's serial port `name` (`port` as listed now) is a board's own USB port, the
/// only kind firmware is loaded over after restarting the vehicle into its bootloader.
fn usb_port_check(name: &str, port: Option<&find::Port>) -> Result<(), String> {
    const CONNECT: &str =
        "Firmware is loaded over the board's USB cable: connect to the vehicle over USB, or disconnect and plug the board in. Nothing was written.";
    match port {
        Some(p) if p.behind_usb_serial_bridge() => Err(format!(
            "{name} is a USB-serial adapter (a telemetry radio, most likely), not the board's own USB port. {CONNECT}"
        )),
        Some(p) if p.vid.is_some() => Ok(()),
        Some(_) => Err(format!("{name} is not a USB port. {CONNECT}")),
        None => Err(format!("{name} is no longer there. {CONNECT}")),
    }
}

struct Restart {
    sysid: u8,
    /// Its serial port.
    port: String,
    /// The Hub's link then ([`Hub::link_id`]).
    link: u64,
}

fn run(
    hub: &Hub,
    source: Source,
    mut ignore: HashSet<String>,
    restart: Option<Restart>,
    cancel: &AtomicBool,
    set: &dyn Fn(&dyn Fn(&mut FlashState)),
) -> Result<(), String> {
    // Downloaded before anything happens to the board: a failed download leaves it as it was.
    let apj = match source {
        Source::File(apj) => apj,
        Source::Published(build) => {
            log::info!("firmware: downloading {}", build.url);
            let apj = manifest::download(&build).map_err(|e| format!("Download failed: {e}. Nothing was written."))?;
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled. Nothing was written.".into());
            }
            if restart.is_some() {
                set(&|s| s.phase = FlashPhase::Restarting);
            }
            apj
        }
    };
    let apj = &apj;
    let restarted = restart.is_some();
    if let Some(Restart {
        sysid,
        port: vehicle_port,
        link,
    }) = restart
    {
        // Every port but the vehicle's, which comes back as the bootloader's (often under another
        // name): taken just before the restart, so the board that appears is most likely this one.
        ignore = find::port_names()
            .map_err(|e| format!("MCS {e}. Nothing was written."))?
            .into_iter()
            .filter(|p| *p != vehicle_port)
            .collect();
        log::info!("firmware: restarting vehicle {sysid} on {vehicle_port} into its bootloader");
        hub.take_over_link_if(
            // Checked again, with no link change possible until the restart is sent (the download
            // may have taken a while), and before the takeover stops anything on the link (the
            // joystick): a refusal leaves the link as it was.
            |hub| {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled. Nothing was written.".into());
                }
                if hub.link_id() != link {
                    return Err(
                        "The connection changed while the firmware downloaded: connect to the vehicle again and start over. Nothing was written.".into(),
                    );
                }
                vehicle_ready(hub, sysid).map_err(|e| format!("{e} Nothing was written."))
            },
            |hub| match hub.command_long_ack(sysid, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN, [3., 0., 0., 0., 0., 0., 0.], RESTART_ANSWER) {
                // "no answer" is the Hub's: the autopilot may restart before it answers.
                Ok(_) => Ok(()),
                Err(e) if e == "no answer" => Ok(()),
                Err(e) => Err(format!("The autopilot did not restart into its bootloader ({e}). Nothing was written.")),
            },
        )?;
    }
    set(&|s| s.phase = FlashPhase::Waiting);
    let scan = !restarted;
    // Without a connected vehicle: an autopilot plugged in on a port that was already there is
    // found by its heartbeat (nothing is sent to a port until one is heard) and restarted into its
    // bootloader. Never a USB-serial adapter's port: a telemetry radio's vehicle may be far away.
    let mut restart_found = |p: &find::Port| -> bool {
        if !scan || p.behind_usb_serial_bridge() {
            return false;
        }
        match usb_autopilot::restart_into_bootloader(&p.name, LISTEN, cancel) {
            Ok(Found::Restarted { sysid, .. }) => {
                log::info!("firmware: restarting the autopilot on {} (system id {sysid}) into its bootloader", p.name);
                set(&|s| {
                    s.phase = FlashPhase::Restarting;
                    s.message = None;
                });
                true
            }
            Ok(Found::Armed { sysid }) => {
                log::warn!("firmware: the autopilot on {} (system id {sysid}) is armed: not restarted", p.name);
                set(&|s| s.message = Some(format!("The autopilot on {} is armed: disarm it to load firmware.", p.name)));
                false
            }
            Ok(Found::Refused { sysid, answer }) => {
                log::warn!(
                    "firmware: the autopilot on {} (system id {sysid}) refused to restart into its bootloader ({answer:?})",
                    p.name
                );
                set(&|s| s.message = Some(format!("The autopilot on {} refused to restart into its bootloader ({answer:?}).", p.name)));
                false
            }
            Ok(Found::NoAutopilot) => false,
            // Busy (another program has it) or gone: not one MCS can use.
            Err(e) => {
                log::info!("firmware: not listened to: {e}");
                false
            }
        }
    };
    let place = Where::NewPort { ignore };
    let (name, mut serial) = find::wait_for_bootloader(&place, WAIT, cancel, &mut |n| log::info!("firmware: trying {n}"), &mut restart_found).map_err(|e| {
        if e == "Cancelled" {
            "Cancelled. Nothing was written.".to_string()
        } else {
            format!("{e}. Connect the board's USB cable (if it is plugged in, unplug it and plug it in again) while MCS looks for it. Nothing was written.")
        }
    })?;
    log::info!("firmware: bootloader on {name}");
    set(&|s| s.port = Some(name.clone()));
    let r = bootloader::flash(&mut serial, apj, cancel, &mut |stage, done, total| progress(set, stage, done, total));
    match r {
        Ok(board) => {
            set(&|s| {
                s.phase = FlashPhase::Done;
                s.board = Some(board);
                s.erased = false;
            });
            Ok(())
        }
        Err(f) => {
            set(&|s| s.erased = f.erased);
            Err(f.message)
        }
    }
}

/// Shows a stage of `bootloader::flash` or `dfu::install`.
fn progress(set: &dyn Fn(&dyn Fn(&mut FlashState)), stage: FlashStage, done: u64, total: u64) {
    let phase = match stage {
        FlashStage::Identify => FlashPhase::Identify,
        FlashStage::Erase => FlashPhase::Erase,
        FlashStage::Program => FlashPhase::Program,
        FlashStage::Verify => FlashPhase::Verify,
        FlashStage::Boot => FlashPhase::Boot,
    };
    set(&|s| {
        s.phase = phase;
        s.done = done;
        s.total = total;
        s.erased |= phase != FlashPhase::Identify;
    })
}

/// Boards in the chip's DFU mode now, with what keeps MCS from using each (Windows: no WinUSB
/// driver).
#[tauri::command]
pub(crate) async fn firmware_dfu_devices() -> Result<Vec<DfuDevice>, String> {
    tauri::async_runtime::spawn_blocking(dfu_usb::devices).await.map_err(|e| e.to_string())?
}

/// Install a bootloader through the chip's DFU mode: the file `path` (a `_bl.bin`), or ArduPilot's
/// published one for the board `platform` (downloaded first). Waits for a board in DFU mode.
/// Progress in `firmware_state`.
#[tauri::command]
pub(crate) async fn firmware_install_bootloader(host: State<'_, Arc<FirmwareHost>>, path: Option<String>, platform: Option<String>) -> Result<(), String> {
    let (source, label) = match (path, platform) {
        (Some(path), None) => {
            let p = path.clone();
            let image = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
                let data = std::fs::read(&p).map_err(|e| format!("{p}: {e}"))?;
                dfu::check_image(&data)?;
                Ok(data)
            })
            .await
            .map_err(|e| e.to_string())??;
            (Ok(image), file_name(&path))
        }
        (None, Some(platform)) => {
            let label = format!("{platform}_bl.bin");
            (Err(platform), label)
        }
        _ => return Err("Choose a bootloader file or a board.".into()),
    };
    {
        let mut s = host.state.lock().unwrap();
        if s.phase.running() {
            return Err("A firmware update is already running.".into());
        }
        let phase = if source.is_ok() { FlashPhase::Waiting } else { FlashPhase::Downloading };
        *s = FlashState {
            job: FlashJob::Bootloader,
            phase,
            file: Some(label),
            ..FlashState::default()
        };
    }
    host.cancel.store(false, Ordering::Relaxed);
    let (cancel, shared) = (host.cancel.clone(), host.state.clone());
    let spawned = std::thread::Builder::new().name("bootloader".into()).spawn(move || {
        let set = |f: &dyn Fn(&mut FlashState)| f(&mut shared.lock().unwrap());
        let r = catch_unwind(AssertUnwindSafe(|| run_dfu(source, &cancel, &set)));
        let failed = match r {
            Ok(Ok(())) => return,
            Ok(Err(e)) => e,
            Err(_) => {
                "MCS hit an internal error (see the system log). The chip's DFU mode is built in: put the board in DFU mode again and install it again.".into()
            }
        };
        log::warn!("bootloader: {failed}");
        let cancelled = cancel.load(Ordering::Relaxed);
        set(&|s| {
            s.phase = if cancelled { FlashPhase::Cancelled } else { FlashPhase::Failed };
            s.message = Some(failed.clone());
        });
    });
    not_started(&host.state, spawned)
}

/// `source`: the image, or the board whose published bootloader to download.
fn run_dfu(source: Result<Vec<u8>, String>, cancel: &AtomicBool, set: &dyn Fn(&dyn Fn(&mut FlashState))) -> Result<(), String> {
    let image = match source {
        Ok(image) => image,
        Err(platform) => {
            log::info!("bootloader: downloading {platform}'s");
            let image = manifest::download_bootloader(&platform).map_err(|e| format!("Download failed: {e}. Nothing was written."))?;
            set(&|s| s.phase = FlashPhase::Waiting);
            image
        }
    };
    // Wait for a board in DFU mode (it shows only while plugged in with BOOT held).
    let start = std::time::Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled. Nothing was written.".into());
        }
        let found = dfu_usb::devices()?;
        if let Some(p) = found.iter().find_map(|d| d.problem.clone()) {
            return Err(format!("{}. Nothing was written.", p.trim_end_matches('.')));
        }
        if !found.is_empty() {
            break;
        }
        if start.elapsed() > WAIT {
            return Err(
                "No board in DFU mode appeared. Hold the board's BOOT button while plugging in its USB cable, then try again. Nothing was written.".into(),
            );
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let (mut usb, target) = dfu_usb::open().map_err(|e| format!("{}. Nothing was written.", e.trim_end_matches('.')))?;
    set(&|s| s.port = Some("DFU".into()));
    match dfu::install(&mut usb, &target, &image, cancel, &mut |stage, done, total| progress(set, stage, done, total)) {
        Ok(()) => {
            set(&|s| {
                s.phase = FlashPhase::Done;
                s.erased = false;
            });
            Ok(())
        }
        Err(f) => {
            set(&|s| s.erased = f.erased);
            Err(f.message)
        }
    }
}

#[tauri::command]
pub(crate) async fn firmware_state(host: State<'_, Arc<FirmwareHost>>) -> Result<FlashState, String> {
    Ok(host.state.lock().unwrap().clone())
}

/// Stop the update: before the erase the board keeps its firmware; after it, the board stays in
/// its bootloader until it is flashed.
#[tauri::command]
pub(crate) async fn firmware_cancel(host: State<'_, Arc<FirmwareHost>>) -> Result<(), String> {
    host.cancel.store(true, Ordering::Relaxed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vehicle_is_restarted_only_over_a_boards_own_usb_port() {
        let port = |vid| find::Port {
            name: "COM9".into(),
            vid,
            usb_product: None,
        };
        assert!(usb_port_check("COM9", Some(&port(Some(0x2DAE)))).is_ok(), "CubePilot's USB");
        let radio = usb_port_check("COM9", Some(&port(Some(0x0403)))).unwrap_err();
        assert!(radio.contains("telemetry radio") && radio.contains("Nothing was written"), "{radio}");
        assert!(usb_port_check("COM9", Some(&port(None))).unwrap_err().contains("not a USB port"));
        assert!(usb_port_check("COM9", None).unwrap_err().contains("no longer there"));
    }
}
