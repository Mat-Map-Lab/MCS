//! VEHICLE > Passthrough commands (`mcs_vehicle::serial_passthrough`): a program on this PC talks to
//! a device on one of the autopilot's serial ports. Start hands the autopilot's USB port over (the
//! MAVLink link closes) or uses the board's second USB port (the link stays); Finish waits until
//! the autopilot has ended passthrough, connects again and puts the parameters back.
//!
//! What was changed is on disk from before the first write until all of it is put back
//! (`%LOCALAPPDATA%\MCS\passthrough.json`), so it survives MCS closing meanwhile.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mcs_vehicle::hub::{Hub, StatusText};
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::serial_passthrough::{self as core, PassthroughChange, PassthroughOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::AppState;

/// More than SERIAL_PASSTIMO, so the autopilot has surely ended passthrough when MCS opens the port.
const MARGIN: Duration = Duration::from_secs(2);
/// How long the vehicle may take to be heard once the port is open again.
const HEARD_WITHIN: Duration = Duration::from_secs(10);

/// Where a passthrough stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum PassthroughPhase {
    #[default]
    Idle,
    /// Writing the parameters.
    Starting,
    /// On: the port is the other program's.
    Ready,
    /// Finish: leaving the port quiet until the autopilot ends passthrough.
    Waiting,
    Reconnecting,
    Restoring,
    /// Parameters are still changed: MCS closed meanwhile, or connecting or putting them back failed.
    /// Finish tries again.
    Leftover,
}

/// What the page shows (polled).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PassthroughView {
    pub phase: PassthroughPhase,
    /// None: nothing was started, or all of it was put back.
    pub record: Option<PassthroughRecord>,
    /// Ready: whole seconds since it started.
    pub ready_s: Option<u32>,
    /// Waiting: whole seconds to go.
    pub wait_s: Option<u32>,
    /// Second USB port: the autopilot said that passthrough timed out.
    pub timed_out: bool,
    /// Why the last step failed.
    pub error: Option<String>,
    /// All is put back, but this vehicle's device port uses its own baud rate only after a restart.
    pub reboot: Option<u8>,
}

/// A passthrough that MCS started, as kept on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PassthroughRecord {
    /// The file's version.
    version: u32,
    pub sysid: u8,
    /// The device's port: n of SERIALn.
    pub port: u8,
    /// The COM port the other program opens.
    pub com: String,
    /// SERIAL_PASSTIMO, s (0: until the autopilot restarts).
    pub timeout_s: u8,
    /// It is the board's second USB port: MCS stayed connected.
    pub second_usb: bool,
    /// MCS's own connection, opened again by Finish.
    pub link: Option<LinkConfig>,
    pub changes: Vec<PassthroughChange>,
}
const VERSION: u32 = 1;

/// The PC's ports a passthrough can use now.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PassthroughPorts {
    /// The autopilot's USB port MCS is connected on.
    pub main: Option<String>,
    /// Why there is none.
    pub why: Option<String>,
    /// The same board's second USB port.
    pub second: Option<String>,
}

#[derive(Default)]
struct Now {
    phase: PassthroughPhase,
    record: Option<PassthroughRecord>,
    ready_at: Option<Instant>,
    until: Option<Instant>,
    error: Option<String>,
    reboot: Option<u8>,
}

#[derive(Default)]
pub(crate) struct PassthroughHost {
    now: Mutex<Now>,
    /// None: nowhere to keep it (only while MCS runs, then).
    file: Option<PathBuf>,
}

/// Beside the other files Rust keeps, or `MCS_PASSTHROUGH_FILE` (driving MCS from a script).
pub(crate) fn file() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("MCS_PASSTHROUGH_FILE").filter(|f| !f.is_empty()) {
        return Some(f.into());
    }
    crate::plan::app_dir().map(|d| d.join("passthrough.json"))
}

impl PassthroughHost {
    /// With what the last run of MCS left in `file`.
    pub(crate) fn at(file: Option<PathBuf>) -> Self {
        let record = file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| match serde_json::from_slice::<PassthroughRecord>(&b) {
                Ok(r) if r.version == VERSION => Some(r),
                Ok(r) => {
                    log::warn!("passthrough.json is version {}, not {VERSION}: left alone", r.version);
                    None
                }
                Err(e) => {
                    log::warn!("passthrough.json can't be read: {e}");
                    None
                }
            });
        let phase = if record.is_some() {
            PassthroughPhase::Leftover
        } else {
            PassthroughPhase::Idle
        };
        Self {
            now: Mutex::new(Now {
                phase,
                record,
                ..Now::default()
            }),
            file,
        }
    }

    /// As after a restart of MCS.
    #[cfg(test)]
    pub(crate) fn reload(&self) {
        let fresh = Self::at(self.file.clone());
        *self.now() = std::mem::take(&mut *fresh.now());
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keep `record` with these changes; without any, forget it.
    fn keep(&self, record: &PassthroughRecord, changes: &[PassthroughChange]) -> Result<(), String> {
        let record = (!changes.is_empty()).then(|| PassthroughRecord {
            changes: changes.to_vec(),
            ..record.clone()
        });
        self.now().record = record.clone();
        let Some(file) = &self.file else { return Ok(()) };
        match record {
            Some(r) => {
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                }
                crate::plan::write_whole(file, &serde_json::to_vec_pretty(&r).map_err(|e| e.to_string())?)
            }
            None => match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", file.display())),
                _ => Ok(()),
            },
        }
    }

    /// A step ended: Idle with nothing left changed, else `otherwise`.
    fn settle(&self, otherwise: PassthroughPhase, error: Option<String>) {
        let mut n = self.now();
        n.phase = if n.record.is_some() { otherwise } else { PassthroughPhase::Idle };
        n.error = error;
        n.until = None;
    }

    /// Put back what is still changed on the vehicle.
    fn put_back(&self, hub: &Hub) {
        let Some(record) = self.now().record.clone() else {
            return self.settle(PassthroughPhase::Idle, None);
        };
        self.now().phase = PassthroughPhase::Restoring;
        let r = core::restore(hub, hub.link_id(), record.sysid, &record.changes);
        if r.reboot {
            self.now().reboot = Some(record.sysid);
        }
        let error = r.error.map(|e| format!("{e} Still changed: {}.", core::describe(&r.left)));
        let kept = self.keep(&record, &r.left);
        log::info!(
            "passthrough: settings put back{}",
            error.as_deref().map(|e| format!(", not all: {e}")).unwrap_or_default()
        );
        self.settle(PassthroughPhase::Leftover, error.or(kept.err()));
    }

    /// Finish for the port MCS gave up: quiet for the timeout, connect, put back. Blocking.
    fn finish_main(&self, hub: &Hub, record: &PassthroughRecord) {
        let Some(link) = record.link.clone() else {
            return self.settle(PassthroughPhase::Leftover, None);
        };
        if record.timeout_s > 0 {
            let until = Instant::now() + quiet_time(record.timeout_s);
            self.now().until = Some(until);
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
        }
        {
            let mut n = self.now();
            n.phase = PassthroughPhase::Reconnecting;
            n.until = None;
        }
        if hub.is_connected() {
            return self.settle(PassthroughPhase::Leftover, Some("MCS was connected to something else meanwhile.".into()));
        }
        if let Err(e) = hub.connect(link) {
            return self.settle(
                PassthroughPhase::Leftover,
                Some(format!("{e}. Is the port still open in the other program? Close it there, then try again.")),
            );
        }
        let deadline = Instant::now() + HEARD_WITHIN;
        while !heard(hub, record.sysid) {
            if Instant::now() > deadline {
                // Not kept open: MCS's heartbeats would keep passthrough alive.
                hub.disconnect();
                let why = "The autopilot isn't back on MAVLink. Restart it (unplug USB and battery), then try again.";
                return self.settle(PassthroughPhase::Leftover, Some(why.into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.put_back_if_answered(hub, record);
    }

    /// Put back, unless the autopilot is heard but takes nothing from MCS (ArduPilot before 4.7.4
    /// after passthrough on MCS's port): then MCS lets the port go rather than send into it, and
    /// says to restart the autopilot. MCS's link isn't the passthrough's on the second USB port.
    fn put_back_if_answered(&self, hub: &Hub, record: &PassthroughRecord) {
        if !record.second_usb && !core::answers(hub, record.sysid) {
            log::warn!(
                "passthrough: vehicle {} heard but not answering after passthrough; asked for a restart",
                record.sysid
            );
            hub.disconnect();
            return self.settle(PassthroughPhase::Leftover, Some(core::DEAF_AFTER_PASSTHROUGH.into()));
        }
        self.put_back(hub);
    }
}

fn quiet_time(timeout_s: u8) -> Duration {
    if cfg!(test) {
        Duration::from_millis(100 * u64::from(timeout_s))
    } else {
        Duration::from_secs(timeout_s.into()) + MARGIN
    }
}

fn heard(hub: &Hub, sysid: u8) -> bool {
    hub.vehicle_snapshot(sysid).is_some_and(|v| v.connected)
}

/// The port MCS is connected on, if it can be handed over (tests: any link, by its description).
fn main_port(link: Option<&LinkConfig>) -> Result<String, String> {
    match link {
        Some(l) if cfg!(test) => Ok(l.describe()),
        l => core::autopilot_usb(l),
    }
}

/// A step may start: from one of `from`, which becomes `to`.
fn step(host: &PassthroughHost, from: &[PassthroughPhase], to: PassthroughPhase) -> Result<PassthroughPhase, String> {
    let mut n = host.now();
    if !from.contains(&n.phase) {
        return Err(match n.phase {
            PassthroughPhase::Idle => "No passthrough is on.",
            PassthroughPhase::Leftover => "The last passthrough's settings are still changed: put them back (or keep them) first.",
            _ => "A passthrough is already on: finish it first.",
        }
        .into());
    }
    n.error = None;
    Ok(std::mem::replace(&mut n.phase, to))
}

fn view(host: &PassthroughHost, hub: &Hub) -> PassthroughView {
    let n = host.now();
    let ready = n.ready_at.filter(|_| n.phase == PassthroughPhase::Ready);
    let timed_out = ready.is_some_and(|t| {
        let second = n.record.as_ref().filter(|r| r.second_usb);
        second.is_some_and(|r| hub.recent_texts(r.sysid, t.elapsed()).iter().any(|x| x.starts_with("Passthru timed out")))
    });
    PassthroughView {
        phase: n.phase,
        record: n.record.clone(),
        ready_s: ready.map(|t| t.elapsed().as_secs() as u32),
        wait_s: n.until.map(|t| t.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32),
        timed_out,
        error: n.error.clone(),
        reboot: n.reboot,
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn passthrough_state(state: State<'_, AppState>, host: State<'_, Arc<PassthroughHost>>) -> Result<PassthroughView, String> {
    Ok(view(&host, &state.hub))
}

#[tauri::command]
pub(crate) async fn passthrough_ports(state: State<'_, AppState>) -> Result<PassthroughPorts, String> {
    let hub = state.hub.clone();
    blocking(move || {
        let link = hub.link_config();
        let (main, why) = match main_port(link.as_ref()) {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };
        let second = main.as_ref().and_then(|_| core::second_usb_port(link.as_ref()));
        PassthroughPorts { main, why, second }
    })
    .await
}

/// Write the parameters, see passthrough start and let the port go (unless it is the second USB port).
#[tauri::command]
pub(crate) async fn passthrough_start(
    state: State<'_, AppState>,
    host: State<'_, Arc<PassthroughHost>>,
    options: PassthroughOptions,
) -> Result<PassthroughView, String> {
    step(&host, &[PassthroughPhase::Idle], PassthroughPhase::Starting)?;
    host.now().reboot = None;
    let (hub, h) = (state.hub.clone(), host.inner().clone());
    let done = blocking(move || {
        let link = hub.link_config();
        let main = main_port(link.as_ref())?;
        let com = match options.second_usb {
            Some(_) => core::second_usb_port(link.as_ref()).ok_or("The board's second USB port isn't there.")?,
            None => main,
        };
        let record = PassthroughRecord {
            version: VERSION,
            sysid: options.sysid,
            port: options.port,
            com,
            timeout_s: options.timeout_s,
            second_usb: options.second_usb.is_some(),
            link,
            changes: vec![],
        };
        let run = |hub: &Hub| core::start(hub, &options, &mut |c| h.keep(&record, c));
        if record.second_usb {
            hub.with_steady_link(|_| run(&hub))?;
        } else {
            // The port stops being MAVLink: what sends on it (the joystick) is stopped first, and
            // nothing starts until it is closed.
            hub.take_over_link_if(|hub| core::check(hub, &options), run)?;
        }
        log::info!("passthrough: SERIAL{} on {} (timeout {} s)", record.port, record.com, record.timeout_s);
        Ok::<_, String>(())
    })
    .await
    .and_then(|r| r);
    let ok = done.is_ok();
    host.now().ready_at = ok.then(Instant::now);
    host.settle(if ok { PassthroughPhase::Ready } else { PassthroughPhase::Leftover }, None);
    done.map(|_| view(&host, &state.hub))
}

/// The user is done in the other program, or puts back what an earlier passthrough left: connect
/// again unless the vehicle is heard already, then put the settings back. Returns at once; the page
/// polls how it goes.
#[tauri::command]
pub(crate) async fn passthrough_finish(state: State<'_, AppState>, host: State<'_, Arc<PassthroughHost>>) -> Result<PassthroughView, String> {
    let Some(record) = host.now().record.clone() else {
        return Err("No passthrough is on.".into());
    };
    let hub = state.hub.clone();
    if hub.playback().is_some() {
        return Err("A log is playing: close it first.".into());
    }
    // Heard already: passthrough ended and the user connected again (or it is the second USB port).
    let back = heard(&hub, record.sysid);
    if !back && record.second_usb {
        return Err(format!("Connect the vehicle first (system id {}).", record.sysid));
    }
    if !back && hub.is_connected() {
        let ours = serde_json::to_value(hub.link_config()).ok() == serde_json::to_value(&record.link).ok();
        if !ours {
            return Err("MCS is connected to something else: disconnect first.".into());
        }
    }
    let before = step(&host, &[PassthroughPhase::Ready, PassthroughPhase::Leftover], PassthroughPhase::Waiting)?;
    let h = host.inner().clone();
    let shown = host.inner().clone();
    let on = state.hub.clone();
    std::thread::Builder::new()
        .name("passthrough".into())
        .spawn(move || {
            let run = std::panic::AssertUnwindSafe(|| {
                if back {
                    return h.put_back_if_answered(&hub, &record);
                }
                // MCS connected on the port while passthrough runs would never let it time out.
                hub.disconnect();
                h.finish_main(&hub, &record);
            });
            if std::panic::catch_unwind(run).is_err() {
                h.settle(PassthroughPhase::Leftover, Some("Finishing failed inside MCS: try again.".into()));
            }
        })
        .map_err(|e| {
            host.settle(before, None);
            e.to_string()
        })?;
    Ok(view(&shown, &on))
}

/// Keep the vehicle's settings as they are now.
#[tauri::command]
pub(crate) async fn passthrough_forget(state: State<'_, AppState>, host: State<'_, Arc<PassthroughHost>>) -> Result<PassthroughView, String> {
    step(&host, &[PassthroughPhase::Leftover], PassthroughPhase::Restoring)?;
    let record = host.now().record.clone();
    let kept = record.map_or(Ok(()), |r| host.keep(&r, &[]));
    host.settle(PassthroughPhase::Idle, None);
    kept.map(|_| view(&host, &state.hub))
}

/// A vehicle appeared: say in the Messages panel when it still has an earlier passthrough's settings.
pub(crate) fn vehicle_found<R: Runtime>(app: &AppHandle<R>, sysid: u8) {
    let Some(host) = app.try_state::<Arc<PassthroughHost>>().map(|h| h.inner().clone()) else {
        return;
    };
    let left = {
        let n = host.now();
        n.record
            .as_ref()
            .filter(|r| n.phase == PassthroughPhase::Leftover && r.sysid == sysid)
            .map(|r| r.changes.clone())
    };
    let Some(changes) = left else { return };
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("passthrough-left".into()).spawn(move || {
        // After the requests a new connection starts with.
        std::thread::sleep(Duration::from_secs(if cfg!(test) { 0 } else { 3 }));
        let Some(hub) = app.try_state::<AppState>().map(|s| s.hub.clone()) else {
            return;
        };
        if hub.playback().is_some() || !heard(&hub, sysid) {
            return;
        }
        let still = core::still_changed(&hub, sysid, &changes);
        if still.is_empty() || !heard(&hub, sysid) {
            return;
        }
        let text = format!(
            "Serial passthrough left settings changed: {}. VEHICLE > Passthrough puts them back.",
            core::describe(&still)
        );
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        crate::emit_ui(
            &app,
            crate::GcsMessage(StatusText {
                sysid,
                severity: 4,
                text,
                time,
            }),
        );
    });
    if let Err(e) = spawned {
        log::warn!("passthrough: {e}");
    }
}
