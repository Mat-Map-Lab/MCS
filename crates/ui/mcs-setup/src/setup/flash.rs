//! The work of VEHICLE > Install Firmware (src-tauri/src/firmware.rs, same rules and words):
//! firmware through the board's USB bootloader, or a bootloader through the chip's DFU mode, both
//! by mcs-firmware. Everything that reaches a board, a server or the user's files goes through
//! [`Outside`], so that tests can't.
//!
//! A vehicle connected over USB is first restarted into its bootloader (disarmed only, never over
//! a USB-serial adapter: a telemetry radio's vehicle may be far away), and MCS lets go of the port.
//! Without one, a port that appears or names itself a bootloader is probed; an autopilot on a port
//! that was already there is found by listening for its heartbeat, then restarted the same way.

use mcs_ui::bidi::unmarked;
use mcs_ui::{i18n, tr};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use mcs_firmware::apj::Apj;
use mcs_firmware::bootloader::{self, FlashStage};
use mcs_firmware::dfu::{self, Target, Usb};
use mcs_firmware::dfu_usb::{self, DfuDevice};
use mcs_firmware::find::{self, Where};
use mcs_firmware::manifest::{self, FirmwareBuild, FirmwareRelease, FirmwareVehicle};
use mcs_util::sync::lock;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;
use mcs_vehicle::usb_autopilot::{self, Found};

/// How long to wait for the bootloader's port, or a board in DFU mode.
const WAIT: Duration = Duration::from_secs(60);
/// The autopilot's answer to the restart; it may restart before it answers.
const RESTART_ANSWER: Duration = Duration::from_secs(3);
/// How long a port that was already there is listened to for a heartbeat (sent at 1 Hz).
const LISTEN: Duration = Duration::from_millis(2500);

/// A file the user is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Choose {
    Firmware,
    Bootloader,
    /// Where to save the parameters.
    Params,
}

type Restarter<'a> = &'a mut dyn FnMut(&find::Port) -> bool;

/// Boards, ArduPilot's server, the user. All of it blocks: never called on the UI thread.
pub trait Outside: Send + Sync {
    fn choose(&self, what: Choose) -> Option<PathBuf>;
    fn builds(&self, vehicle: FirmwareVehicle, release: &FirmwareRelease) -> Result<Vec<FirmwareBuild>, String>;
    fn versions(&self, vehicle: FirmwareVehicle) -> Result<Vec<String>, String>;
    fn download(&self, build: &FirmwareBuild) -> Result<Apj, String>;
    fn download_bootloader(&self, platform: &str) -> Result<Vec<u8>, String>;

    fn patience(&self) -> Duration {
        WAIT
    }
    fn ports(&self) -> Result<Vec<find::Port>, String>;
    /// `find::wait_for_bootloader`.
    fn bootloader(&self, place: &Where, cancel: &AtomicBool, restart: Restarter) -> Result<(String, Box<dyn bootloader::Port>), String>;
    /// Restarts the autopilot heard on a port into its bootloader.
    fn restart(&self, port: &str, cancel: &AtomicBool) -> Result<Found, String>;
    fn dfu_devices(&self) -> Result<Vec<DfuDevice>, String>;
    fn open_dfu(&self) -> Result<(Box<dyn Usb>, Target), String>;
}

/// Builds and stable versions as read from the manifest, with the manifest file's time.
type BuildCache = HashMap<(FirmwareVehicle, FirmwareRelease), (SystemTime, Vec<FirmwareBuild>)>;
type VersionCache = Option<(SystemTime, HashMap<FirmwareVehicle, Vec<String>>)>;

#[derive(Default)]
pub struct Real {
    builds: Mutex<BuildCache>,
    versions: Mutex<VersionCache>,
}

impl Outside for Real {
    fn choose(&self, what: Choose) -> Option<PathBuf> {
        let d = mcs_platform::FileDialog::new();
        match what {
            Choose::Firmware => d.add_filter(unmarked(tr!("Firmware")), &["apj", "px4"]).pick_file(),
            Choose::Bootloader => d.add_filter(unmarked(tr!("Bootloader")), &["bin"]).pick_file(),
            Choose::Params => d
                .add_filter(unmarked(tr!("Parameter file")), &["param", "parm"])
                .set_title(unmarked(tr!("Save the parameters before loading firmware")))
                .set_file_name("before-firmware.param")
                .save_file(),
        }
    }

    fn builds(&self, vehicle: FirmwareVehicle, release: &FirmwareRelease) -> Result<Vec<FirmwareBuild>, String> {
        manifest::with_cached(|list| {
            let key = (vehicle, release.clone());
            if let Some((t, b)) = lock(&self.builds).get(&key)
                && *t == list.stamp
            {
                return Ok(b.clone());
            }
            let builds = manifest::autopilot_builds(|keep| list.scan(keep), vehicle, release)?;
            lock(&self.builds).insert(key, (list.stamp, builds.clone()));
            Ok(builds)
        })
    }

    /// Every vehicle's are read in one pass.
    fn versions(&self, vehicle: FirmwareVehicle) -> Result<Vec<String>, String> {
        manifest::with_cached(|list| {
            // Held while reading: a second page asking waits for the same pass.
            let mut cache = lock(&self.versions);
            if !cache.as_ref().is_some_and(|(t, _)| *t == list.stamp) {
                *cache = Some((list.stamp, manifest::stable_versions(|keep| list.scan(keep))?));
            }
            Ok(cache.as_ref().and_then(|(_, all)| all.get(&vehicle)).cloned().unwrap_or_default())
        })
    }

    fn download(&self, build: &FirmwareBuild) -> Result<Apj, String> {
        manifest::download(build)
    }

    fn download_bootloader(&self, platform: &str) -> Result<Vec<u8>, String> {
        manifest::download_bootloader(platform)
    }

    fn ports(&self) -> Result<Vec<find::Port>, String> {
        find::ports()
    }

    fn bootloader(&self, place: &Where, cancel: &AtomicBool, restart: Restarter) -> Result<(String, Box<dyn bootloader::Port>), String> {
        let (name, port) = find::wait_for_bootloader(place, self.patience(), cancel, &mut |n| log::info!("firmware: trying {n}"), restart)?;
        Ok((name, Box::new(port)))
    }

    fn restart(&self, port: &str, cancel: &AtomicBool) -> Result<Found, String> {
        usb_autopilot::restart_into_bootloader(port, LISTEN, cancel)
    }

    fn dfu_devices(&self) -> Result<Vec<DfuDevice>, String> {
        dfu_usb::devices()
    }

    fn open_dfu(&self) -> Result<(Box<dyn Usb>, Target), String> {
        let (usb, target) = dfu_usb::open()?;
        Ok((Box::new(usb), target))
    }
}

/// What is being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlashJob {
    /// Firmware, through the board's bootloader.
    #[default]
    Firmware,
    /// A bootloader, through the chip's DFU mode.
    Bootloader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlashPhase {
    #[default]
    Idle,
    Downloading,
    /// The connected autopilot, into its bootloader.
    Restarting,
    /// For the bootloader's port, or a board in DFU mode.
    Waiting,
    Identify,
    Erase,
    Program,
    Verify,
    Boot,
    Done,
    Failed,
    Cancelled,
}

impl FlashPhase {
    pub fn running(self) -> bool {
        !matches!(self, Self::Idle | Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// The update in progress, or the last one.
#[derive(Debug, Clone, Default)]
pub struct FlashState {
    pub job: FlashJob,
    pub phase: FlashPhase,
    /// The firmware's name.
    pub file: Option<String>,
    /// The bootloader's port, once found.
    pub port: Option<String>,
    /// Bytes written (or read back) so far.
    pub done: u64,
    pub total: u64,
    /// Why it stopped, and what state the board is in. While waiting: why a board found was not
    /// used (an armed autopilot).
    pub message: Option<String>,
}

impl FlashState {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.done as f32 / self.total as f32 }
    }

    /// What it is doing, in words.
    pub fn text(&self) -> String {
        use FlashPhase::*;
        let pct = (100 * self.done).checked_div(self.total).unwrap_or(0);
        let bootloader = self.job == FlashJob::Bootloader;
        let what = if bootloader { tr!("the bootloader") } else { tr!("the firmware") };
        let file = self.file.as_deref().unwrap_or(what);
        let ended = |else_say: &str| self.message.clone().unwrap_or_else(|| else_say.into());
        match self.phase {
            Idle => String::new(),
            Downloading => tr!("Downloading {file}…", file),
            Program => tr!("Writing… {pct}%", pct),
            Cancelled => ended(tr!("Cancelled.")),
            Failed if bootloader => ended(tr!("The install failed.")),
            Failed => ended(tr!("The update failed.")),
            Restarting | Waiting if bootloader => tr!("Waiting for a board in DFU mode: hold its BOOT button while plugging in its USB cable…").into(),
            Identify if bootloader => tr!("Checking the chip…").into(),
            Erase if bootloader => tr!("Erasing the start of the chip's flash…").into(),
            Verify if bootloader => tr!("Reading it back: comparing the chip's flash with the file… {pct}%", pct),
            Boot if bootloader => tr!("Starting the bootloader…").into(),
            Done if bootloader => {
                tr!(
                    "Done: {name} was written, read back and matched. Unplug the board and plug it in again without holding BOOT, then Load firmware above.",
                    name = file
                )
            }
            Restarting => tr!("Restarting the autopilot into its bootloader…").into(),
            Waiting => {
                let why = self.message.iter().map(|m| format!(" {m}")).collect::<String>();
                format!("{}{why}", tr!("Looking for the board: plug in its USB cable…"))
            }
            Identify => match &self.port {
                Some(p) => tr!("Checking the board on {port}…", port = p),
                None => tr!("Checking the board…").into(),
            },
            Erase => tr!("Erasing the old firmware (up to 30 s)…").into(),
            Verify => tr!("Verifying: comparing the board's flash with the file…").into(),
            Boot => tr!("Starting the new firmware…").into(),
            Done => match &self.port {
                Some(p) => tr!(
                    "Done: {name} was written, verified and started ({port}). Connect to the vehicle again.",
                    name = file,
                    port = p
                ),
                None => tr!("Done: {name} was written, verified and started. Connect to the vehicle again.", name = file),
            },
        }
    }
}

/// What a firmware file is for.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub board_id: u32,
    pub summary: Option<String>,
    pub git_identity: Option<String>,
    pub size: usize,
    /// It has an external flash image (not supported yet: it would be refused).
    pub external_flash: bool,
}

impl FileInfo {
    pub fn load(path: &Path) -> Result<Self, String> {
        let a = Apj::load(path)?;
        Ok(Self {
            board_id: a.board_id,
            summary: a.summary,
            git_identity: a.git_identity,
            size: a.image.len(),
            external_flash: a.extf_image.is_some(),
        })
    }

    /// "CubeOrange (board id 140), git d9c5097c, 1465 KiB"
    pub fn describe(&self) -> String {
        let id = self.board_id;
        let board = match self.summary.as_deref() {
            Some(s) if !s.is_empty() => tr!("{summary} (board id {boardId})", summary = s, boardId = id),
            _ => tr!("board id {boardId}", boardId = id),
        };
        let git = self
            .git_identity
            .iter()
            .filter(|g| !g.is_empty())
            .map(|g| format!(", git {g}"))
            .collect::<String>();
        format!("{board}{git}, {:.0} KiB", self.size as f64 / 1024.0)
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Where the firmware comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Firmware {
    File(PathBuf),
    Published(FirmwareBuild),
}

/// Where a bootloader comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Bootloader {
    File(PathBuf),
    /// ArduPilot's for this board.
    Published(String),
}

enum Source<T, From> {
    Here(T),
    ToDownload(From),
}

/// The vehicle to restart into its bootloader, as checked when the update started.
struct Restart {
    sysid: u8,
    /// Its serial port.
    port: String,
    /// The link it was chosen on ([`Hub::link_id`]).
    link: u64,
}

type Set<'a> = &'a dyn Fn(&dyn Fn(&mut FlashState));

/// Runs one update at a time, on a thread of its own.
#[derive(Clone)]
pub struct Flasher {
    pub outside: Arc<dyn Outside>,
    state: Arc<Mutex<FlashState>>,
    cancel: Arc<AtomicBool>,
}

impl Flasher {
    pub fn new(outside: Arc<dyn Outside>) -> Self {
        Self {
            outside,
            state: Arc::default(),
            cancel: Arc::default(),
        }
    }

    pub fn state(&self) -> FlashState {
        lock(&self.state).clone()
    }

    /// Before the erase the board keeps its firmware; after it, it stays in its bootloader until
    /// it is flashed.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Start loading firmware. `vehicle`: the connected one (system ID, and the link it was chosen
    /// and its parameters saved on), restarted into its bootloader first; none: MCS looks for the
    /// board. Blocks while it checks; then [`Flasher::state`] tells.
    pub fn load(&self, hub: &Arc<Hub>, from: Firmware, vehicle: Option<(u8, u64)>) -> Result<(), String> {
        let restart = vehicle.map(|(sysid, link)| restart_of(hub, sysid, link)).transpose()?;
        // The restart keeps the board in its bootloader until it is flashed, over its own USB port:
        // never over a telemetry radio, nor a port that can't be shown to be a board's.
        if let Some(r) = &restart {
            let ports = self.outside.ports().map_err(nothing_written)?;
            usb_port_check(&r.port, ports.iter().find(|p| p.name == r.port))?;
        }
        let (source, label) = match from {
            Firmware::File(path) => (Source::Here(Apj::load(&path)?), file_name(&path)),
            Firmware::Published(b) => {
                let file = b.url.rsplit('/').next().map(|f| format!(" ({f})")).unwrap_or_default();
                let label = format!("{} {}{file}", b.platform, b.version);
                (Source::ToDownload(b), label)
            }
        };
        // The ports there before the update: never probed, unless they name themselves a bootloader
        // (they may be listened to). Taken now, before a download, so a board plugged in while it
        // downloads is one MCS probes. With a vehicle to restart: just before the restart instead.
        let ignore = if restart.is_none() { self.port_names()? } else { HashSet::new() };
        let phase = match (&source, &restart) {
            (Source::ToDownload(_), _) => FlashPhase::Downloading,
            (_, Some(_)) => FlashPhase::Restarting,
            _ => FlashPhase::Waiting,
        };
        let (me, hub) = (self.clone(), hub.clone());
        self.begin(
            FlashJob::Firmware,
            phase,
            label,
            tr!("MCS hit an internal error during the update (see the system log). If the board does not start, flash it again."),
            move |set| me.run(&hub, source, ignore, restart, set),
        )
    }

    /// Install a bootloader through the chip's DFU mode, once a board in it is there.
    pub fn install_bootloader(&self, from: Bootloader) -> Result<(), String> {
        let (source, label) = match from {
            Bootloader::File(path) => {
                let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                dfu::check_image(&data)?;
                (Source::Here(data), file_name(&path))
            }
            Bootloader::Published(platform) => {
                let label = format!("{platform}_bl.bin");
                (Source::ToDownload(platform), label)
            }
        };
        let phase = match source {
            Source::Here(_) => FlashPhase::Waiting,
            Source::ToDownload(_) => FlashPhase::Downloading,
        };
        let me = self.clone();
        self.begin(
            FlashJob::Bootloader,
            phase,
            label,
            tr!("MCS hit an internal error (see the system log). The chip's DFU mode is built in: put the board in DFU mode again and install it again."),
            move |set| me.run_dfu(source, set),
        )
    }

    fn begin(
        &self,
        job: FlashJob,
        phase: FlashPhase,
        label: String,
        broke: &'static str,
        work: impl FnOnce(Set) -> Result<(), String> + Send + 'static,
    ) -> Result<(), String> {
        {
            let mut s = lock(&self.state);
            if s.phase.running() {
                return Err(tr!("A firmware update is already running.").into());
            }
            *s = FlashState {
                job,
                phase,
                file: Some(label),
                ..FlashState::default()
            };
        }
        self.cancel.store(false, Ordering::Relaxed);
        let (cancel, shared) = (self.cancel.clone(), self.state.clone());
        let spawned = std::thread::Builder::new().name("firmware".into()).spawn(move || {
            i18n::remember_english();
            let set = |f: &dyn Fn(&mut FlashState)| f(&mut lock(&shared));
            let failed = match catch_unwind(AssertUnwindSafe(|| work(&set))) {
                Ok(Ok(())) => return,
                Ok(Err(e)) => e,
                Err(_) => broke.into(),
            };
            log::warn!("firmware: {}", i18n::english(&failed));
            let cancelled = cancel.load(Ordering::Relaxed);
            set(&|s| {
                s.phase = if cancelled { FlashPhase::Cancelled } else { FlashPhase::Failed };
                s.message = Some(failed.clone());
            });
        });
        // Else it would stay "running" with nothing to end it, and refuse every new start.
        spawned.map(drop).map_err(|e| {
            let why = tr!("MCS could not start the update ({error}). Nothing was written.", error = e);
            let mut s = lock(&self.state);
            s.phase = FlashPhase::Failed;
            s.message = Some(why.clone());
            why
        })
    }

    fn port_names(&self) -> Result<HashSet<String>, String> {
        let ports = self.outside.ports().map_err(nothing_written)?;
        Ok(ports.into_iter().map(|p| p.name).collect())
    }

    fn cancelled(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(tr!("Cancelled. Nothing was written.").into());
        }
        Ok(())
    }

    fn run(&self, hub: &Hub, source: Source<Apj, FirmwareBuild>, mut ignore: HashSet<String>, restart: Option<Restart>, set: Set) -> Result<(), String> {
        // Downloaded before anything happens to the board: a failed download leaves it as it was.
        let apj = match source {
            Source::Here(apj) => apj,
            Source::ToDownload(build) => {
                log::info!("firmware: downloading {}", build.url);
                let apj = self
                    .outside
                    .download(&build)
                    .map_err(|e| tr!("Download failed: {error}. Nothing was written.", error = e))?;
                self.cancelled()?;
                if restart.is_some() {
                    set(&|s| s.phase = FlashPhase::Restarting);
                }
                apj
            }
        };
        let scan = restart.is_none();
        if let Some(r) = restart {
            // Every port but the vehicle's, which comes back as the bootloader's (often under
            // another name): the board that appears is then most likely this one.
            ignore = self.port_names()?;
            ignore.remove(&r.port);
            log::info!("firmware: restarting vehicle {} on {} into its bootloader", r.sysid, r.port);
            self.restart_connected(hub, &r)?;
        }
        set(&|s| s.phase = FlashPhase::Waiting);
        let mut restart_found = |p: &find::Port| scan && self.restart_found(p, set);
        let (name, mut port) = self
            .outside
            .bootloader(&Where::NewPort { ignore }, &self.cancel, &mut restart_found)
            .map_err(|e| {
                if e == "Cancelled" {
                    return tr!("Cancelled. Nothing was written.").to_string();
                }
                tr!(
                    "{error}. Connect the board's USB cable (if it is plugged in, unplug it and plug it in again) while MCS looks for it. Nothing was written.",
                    error = e
                )
            })?;
        log::info!("firmware: bootloader on {name}");
        set(&|s| s.port = Some(name.clone()));
        bootloader::flash(&mut *port, &apj, &self.cancel, &mut |stage, done, total| progress(set, stage, done, total)).map_err(|f| f.message)?;
        set(&|s| s.phase = FlashPhase::Done);
        Ok(())
    }

    /// Restarts the connected vehicle into its bootloader and closes the link.
    fn restart_connected(&self, hub: &Hub, r: &Restart) -> Result<(), String> {
        hub.take_over_link_if(
            // Checked again (the download may have taken a while), with no link change possible
            // until the restart is sent, and before anything on the link is stopped (the joystick):
            // a refusal leaves the link as it was.
            |hub| {
                self.cancelled()?;
                if hub.link_id() != r.link {
                    return Err(
                        tr!("The connection changed while the firmware downloaded: connect to the vehicle again and start over. Nothing was written.").into(),
                    );
                }
                vehicle_ready(hub, r.sysid).map_err(|e| format!("{e} {}", tr!("Nothing was written.")))
            },
            |hub| {
                // param1 = 3: "reboot autopilot and keep it in the bootloader until upgraded"
                // (mavlink.io/en/messages/common.html#MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN).
                let p = [3., 0., 0., 0., 0., 0., 0.];
                match hub.command_long_ack(r.sysid, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN, p, RESTART_ANSWER) {
                    Ok(_) => Ok(()),
                    // The Hub's words: the autopilot may restart before it answers.
                    Err(e) if e == "no answer" => Ok(()),
                    Err(e) => Err(tr!(
                        "The autopilot did not restart into its bootloader ({error}). Nothing was written.",
                        error = e
                    )),
                }
            },
        )
    }

    /// Without a connected vehicle: whether an autopilot was heard on this port and restarted into
    /// its bootloader. Nothing is sent before its heartbeat. Never a USB-serial adapter's port.
    fn restart_found(&self, p: &find::Port, set: Set) -> bool {
        if p.behind_usb_serial_bridge() {
            return false;
        }
        let say = |why: String| {
            log::warn!("firmware: {}", i18n::english(&why));
            set(&|s| s.message = Some(why.clone()));
        };
        match self.outside.restart(&p.name, &self.cancel) {
            Ok(Found::Restarted { sysid, .. }) => {
                log::info!("firmware: restarting the autopilot on {} (system id {sysid}) into its bootloader", p.name);
                set(&|s| {
                    s.phase = FlashPhase::Restarting;
                    s.message = None;
                });
                return true;
            }
            Ok(Found::Armed { .. }) => say(tr!("The autopilot on {port} is armed: disarm it to load firmware.", port = p.name)),
            Ok(Found::Refused { answer, .. }) => say(tr!(
                "The autopilot on {port} refused to restart into its bootloader ({answer}).",
                port = p.name,
                answer = format!("{answer:?}")
            )),
            Ok(Found::NoAutopilot) => {}
            // Busy (another program has it) or gone: not one MCS can use.
            Err(e) => log::info!("firmware: not listened to: {e}"),
        }
        false
    }

    fn run_dfu(&self, source: Source<Vec<u8>, String>, set: Set) -> Result<(), String> {
        let image = match source {
            Source::Here(image) => image,
            Source::ToDownload(platform) => {
                log::info!("bootloader: downloading {platform}'s");
                let image = self
                    .outside
                    .download_bootloader(&platform)
                    .map_err(|e| tr!("Download failed: {error}. Nothing was written.", error = e))?;
                set(&|s| s.phase = FlashPhase::Waiting);
                image
            }
        };
        let nothing = |e: String| tr!("{error}. Nothing was written.", error = e.trim_end_matches('.'));
        // It shows only while plugged in with BOOT held.
        let start = Instant::now();
        loop {
            self.cancelled()?;
            let found = self.outside.dfu_devices()?;
            if let Some(p) = found.iter().find_map(|d| d.problem.clone()) {
                return Err(nothing(p));
            }
            if !found.is_empty() {
                break;
            }
            if start.elapsed() > self.outside.patience() {
                return Err(tr!(
                    "No board in DFU mode appeared. Hold the board's BOOT button while plugging in its USB cable, then try again. Nothing was written."
                )
                .into());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let (mut usb, target) = self.outside.open_dfu().map_err(nothing)?;
        set(&|s| s.port = Some("DFU".into()));
        dfu::install(&mut *usb, &target, &image, &self.cancel, &mut |stage, done, total| {
            progress(set, stage, done, total)
        })
        .map_err(|f| f.message)?;
        set(&|s| s.phase = FlashPhase::Done);
        Ok(())
    }
}

fn nothing_written(e: String) -> String {
    tr!("MCS {error}. Nothing was written.", error = e)
}

fn progress(set: Set, stage: FlashStage, done: u64, total: u64) {
    set(&|s| {
        s.phase = match stage {
            FlashStage::Identify => FlashPhase::Identify,
            FlashStage::Erase => FlashPhase::Erase,
            FlashStage::Program => FlashPhase::Program,
            FlashStage::Verify => FlashPhase::Verify,
            FlashStage::Boot => FlashPhase::Boot,
        };
        (s.done, s.total) = (done, total);
    });
}

/// The vehicle to restart, checked on the link it was chosen on: another link may have brought
/// another vehicle with the same system ID.
fn restart_of(hub: &Hub, sysid: u8, link: u64) -> Result<Restart, String> {
    hub.with_steady_link(|now| {
        if now != link {
            return Err(tr!("The connection changed after the vehicle was chosen: nothing was loaded. Start again.").into());
        }
        vehicle_ready(hub, sysid)?;
        match hub.link_config() {
            Some(LinkConfig::Serial { port, .. }) => Ok(Restart { sysid, port, link }),
            Some(_) => Err(tr!("Firmware is loaded over the board's USB cable: connect to the vehicle over USB, or disconnect and plug the board in.").into()),
            None => Err(tr!("The vehicle is no longer connected.").into()),
        }
    })
}

/// It is heard and disarmed.
fn vehicle_ready(hub: &Hub, sysid: u8) -> Result<(), String> {
    match hub.vehicle_snapshot(sysid) {
        Some(v) if v.connected && !v.armed => Ok(()),
        Some(v) if v.armed => Err(tr!("The vehicle is armed: disarm it before loading firmware.").into()),
        _ => Err(tr!("The vehicle is no longer heard: connect to it again.").into()),
    }
}

/// The vehicle's serial port `name` (`port` as listed now) must be a board's own USB port.
fn usb_port_check(name: &str, port: Option<&find::Port>) -> Result<(), String> {
    let what = match port {
        Some(p) if p.behind_usb_serial_bridge() => tr!(
            "{name} is a USB-serial adapter (a telemetry radio, most likely), not the board's own USB port.",
            name
        ),
        Some(p) if p.vid.is_some() => return Ok(()),
        Some(_) => tr!("{name} is not a USB port.", name),
        None => tr!("{name} is no longer there.", name),
    };
    let connect = tr!("Firmware is loaded over the board's USB cable: connect to the vehicle over USB, or disconnect and plug the board in.");
    Err(format!("{what} {connect} {}", tr!("Nothing was written.")))
}

#[cfg(test)]
mod tests {
    use super::super::flash_fake::{BOARD, Fake, Vehicle, bootloader_image, image, port, wait_for};
    use super::*;

    fn build() -> FirmwareBuild {
        FirmwareBuild {
            platform: "CubeOrange".into(),
            board_id: BOARD,
            brand_name: None,
            version: "4.6.2".into(),
            git_sha: String::new(),
            url: "https://firmware.ardupilot.org/x/arducopter.apj".into(),
        }
    }

    fn setup() -> (Arc<Fake>, Flasher, Arc<Hub>) {
        let fake = Arc::new(Fake::default());
        (fake.clone(), Flasher::new(fake), Arc::new(Hub::new(|_| {})))
    }

    /// Loads the published build with no vehicle connected, to the end.
    fn load(f: &Flasher, hub: &Arc<Hub>) -> FlashState {
        f.load(hub, Firmware::Published(build()), None).unwrap();
        ended(f)
    }

    fn ended(f: &Flasher) -> FlashState {
        assert!(wait_for(|| !f.state().phase.running()));
        f.state()
    }

    fn message(s: &FlashState) -> &str {
        s.message.as_deref().unwrap_or_default()
    }

    #[test]
    fn a_vehicle_is_restarted_only_over_a_boards_own_usb_port() {
        let check = |vid| usb_port_check("COM9", Some(&port("COM9", vid)));
        assert!(check(Some(0x2DAE)).is_ok(), "CubePilot's USB");
        let radio = check(Some(0x0403)).unwrap_err();
        assert!(radio.contains("telemetry radio") && radio.contains("Nothing was written"), "{radio}");
        assert!(check(None).unwrap_err().contains("not a USB port"));
        assert!(usb_port_check("COM9", None).unwrap_err().contains("no longer there"));
    }

    #[test]
    fn downloads_then_restarts_the_autopilot_heard_and_writes() {
        let (fake, f, hub) = setup();
        *fake.ports.lock().unwrap() = vec![port("COM3", Some(0x0403)), port("COM4", None), port("COM11", Some(0x2DAE))];
        fake.autopilots
            .lock()
            .unwrap()
            .insert("COM11".into(), Found::Restarted { sysid: 1, answer: None });
        let s = load(&f, &hub);
        assert_eq!(s.phase, FlashPhase::Done, "{s:?}");
        assert_eq!(
            s.text(),
            "Done: CubeOrange 4.6.2 (arducopter.apj) was written, verified and started (COM20). Connect to the vehicle again."
        );
        // The radio on COM3 (a USB-serial adapter) isn't even listened to; no old port is probed.
        assert_eq!(fake.log(), ["ports", &format!("download {}", build().url), "listen COM11", "probe COM20"]);
        let board = fake.board.lock().unwrap();
        assert!(board.booted && board.flash.starts_with(&image()));
    }

    #[test]
    fn a_failed_download_touches_nothing() {
        let (fake, f, hub) = setup();
        fake.offline.store(true, Ordering::Relaxed);
        fake.ports.lock().unwrap().push(port("COM11", Some(0x2DAE)));
        let s = load(&f, &hub);
        assert_eq!(s.phase, FlashPhase::Failed);
        assert!(
            message(&s).starts_with("Download failed: ") && message(&s).ends_with("Nothing was written."),
            "{s:?}"
        );
        assert_eq!(fake.log().len(), 2, "no port listened to or probed: {:?}", fake.log());
    }

    #[test]
    fn an_armed_autopilot_is_left_alone_and_named() {
        let (fake, f, hub) = setup();
        fake.ports.lock().unwrap().push(port("COM11", Some(0x2DAE)));
        fake.autopilots.lock().unwrap().insert("COM11".into(), Found::Armed { sysid: 1 });
        f.load(&hub, Firmware::Published(build()), None).unwrap();
        assert!(wait_for(
            || f.state().text() == "Looking for the board: plug in its USB cable… The autopilot on COM11 is armed: disarm it to load firmware."
        ));
        // One at a time.
        assert_eq!(
            f.load(&hub, Firmware::Published(build()), None).unwrap_err(),
            "A firmware update is already running."
        );
        assert!(f.install_bootloader(Bootloader::Published("CubeOrange".into())).is_err());
        let s = ended(&f);
        assert!(message(&s).contains("no board's bootloader appeared. Connect the board's USB cable"), "{s:?}");
    }

    #[test]
    fn cancel_and_a_wrong_board_leave_the_old_firmware() {
        let (fake, f, hub) = setup();
        f.load(&hub, Firmware::Published(build()), None).unwrap();
        f.cancel();
        let s = ended(&f);
        assert_eq!((s.phase, message(&s)), (FlashPhase::Cancelled, "Cancelled. Nothing was written."));

        // The next one isn't cancelled by it. A port there before is probed only by its name.
        fake.board.lock().unwrap().board_id = 9;
        fake.plug_in("COM20");
        fake.ports.lock().unwrap()[0].usb_product = Some("fmuv2-BL".into());
        let s = load(&f, &hub);
        assert_eq!(s.phase, FlashPhase::Failed);
        assert!(message(&s).contains("Nothing was written"), "{s:?}");
        assert!(!fake.board.lock().unwrap().erased);
    }

    #[test]
    fn a_mismatch_is_never_started_and_a_panic_ends_it() {
        let (fake, f, hub) = setup();
        fake.plug_in("COM20");
        fake.ports.lock().unwrap()[0].usb_product = Some("CubeOrange-BL".into());
        fake.board.lock().unwrap().flip_bit_at = Some(5000);
        let s = load(&f, &hub);
        assert_eq!(s.phase, FlashPhase::Failed);
        assert!(
            s.text().contains("does not match the file") && s.text().contains("stays in its bootloader"),
            "{s:?}"
        );
        assert!(!fake.board.lock().unwrap().booted);

        fake.breaks.store(true, Ordering::Relaxed);
        let s = load(&f, &hub);
        assert!(message(&s).starts_with("MCS hit an internal error during the update"), "{s:?}");
    }

    #[test]
    fn a_connected_vehicle_is_loaded_only_on_its_link_disarmed_and_over_usb() {
        let (fake, f, _) = setup();
        let (hub, vehicle) = Vehicle::connected(14785);
        let link = hub.link_id();
        let refused = |link| f.load(&hub, Firmware::Published(build()), Some((1, link))).unwrap_err();
        assert!(refused(link + 1).contains("The connection changed after the vehicle was chosen"));
        assert!(refused(link).contains("connect to the vehicle over USB"), "UDP");
        vehicle.armed.store(true, Ordering::Relaxed);
        assert!(wait_for(|| hub.vehicle_snapshot(1).is_some_and(|v| v.armed)));
        assert_eq!(refused(link), "The vehicle is armed: disarm it before loading firmware.");
        assert!(fake.log().is_empty() && vehicle.restarts().is_empty());
        assert_eq!(f.state().phase, FlashPhase::Idle);
        hub.disconnect();
    }

    #[test]
    fn the_connected_vehicle_is_checked_again_then_restarted_and_its_port_let_go() {
        let (fake, f, _) = setup();
        let (hub, vehicle) = Vehicle::connected(14786);
        // As if on COM5: a link over a real serial port can't be tested.
        fake.plug_in("COM5");
        fake.ports.lock().unwrap().push(port("COM3", Some(0x2DAE)));
        let run = |link| {
            let restart = Restart {
                sysid: 1,
                port: "COM5".into(),
                link,
            };
            f.run(&hub, Source::ToDownload(build()), HashSet::new(), Some(restart), &|_| {})
        };
        let link = hub.link_id();
        assert!(run(link + 1).unwrap_err().contains("The connection changed while the firmware downloaded"));
        vehicle.armed.store(true, Ordering::Relaxed);
        assert!(wait_for(|| hub.vehicle_snapshot(1).is_some_and(|v| v.armed)));
        assert_eq!(
            run(link).unwrap_err(),
            "The vehicle is armed: disarm it before loading firmware. Nothing was written."
        );
        f.cancel();
        assert_eq!(run(link).unwrap_err(), "Cancelled. Nothing was written.");
        assert!(hub.is_connected() && vehicle.restarts().is_empty(), "the link is as it was");

        f.cancel.store(false, Ordering::Relaxed);
        vehicle.armed.store(false, Ordering::Relaxed);
        assert!(wait_for(|| hub.vehicle_snapshot(1).is_some_and(|v| !v.armed)));
        run(link).unwrap();
        assert_eq!(vehicle.restarts(), [3.0]);
        assert!(!hub.is_connected());
        assert!(fake.board.lock().unwrap().booted);
        let log = fake.log();
        assert!(!log.iter().any(|l| l.contains("COM3") || l.starts_with("listen")), "{log:?}");
    }

    fn dfu_board(problem: Option<&str>) -> DfuDevice {
        DfuDevice {
            product: Some("STM32  BOOTLOADER".into()),
            serial: None,
            driver: None,
            problem: problem.map(Into::into),
        }
    }

    #[test]
    fn a_bootloader_is_installed_read_back_and_started() {
        let (fake, f, _) = setup();
        fake.dfu.lock().unwrap().push(dfu_board(None));
        f.install_bootloader(Bootloader::Published("CubeOrange".into())).unwrap();
        let s = ended(&f);
        assert!(s.text().starts_with("Done: CubeOrange_bl.bin was written, read back and matched."), "{s:?}");
        let chip = fake.chip.lock().unwrap();
        assert!(chip.flash.starts_with(&bootloader_image()) && chip.left.is_some());
    }

    #[test]
    fn a_bootloader_that_cant_be_installed_says_why() {
        let (fake, f, _) = setup();
        let install = || {
            f.install_bootloader(Bootloader::Published("CubeOrange".into())).unwrap();
            ended(&f).text()
        };
        assert!(install().starts_with("No board in DFU mode appeared."));
        *fake.dfu.lock().unwrap() = vec![dfu_board(Some("No WinUSB driver."))];
        assert_eq!(install(), "No WinUSB driver. Nothing was written.");
        assert!(fake.chip.lock().unwrap().log.is_empty(), "the chip wasn't touched");
        *fake.dfu.lock().unwrap() = vec![dfu_board(None)];
        fake.chip.lock().unwrap().flip_bit_at = Some(5000);
        install();
        assert_eq!(f.state().phase, FlashPhase::Failed);
        assert_eq!(fake.chip.lock().unwrap().left, None, "never left DFU mode");

        // Not a bootloader: refused before anything starts.
        let bad = std::env::temp_dir().join(format!("mcs-native-bad-{}.bin", std::process::id()));
        std::fs::write(&bad, b":020000040800F2").unwrap();
        assert!(f.install_bootloader(Bootloader::File(bad.clone())).is_err());
        let _ = std::fs::remove_file(bad);
    }
}
