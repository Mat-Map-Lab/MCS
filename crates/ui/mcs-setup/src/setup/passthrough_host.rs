//! VEHICLE > Passthrough, the work (src-tauri/src/passthrough.rs; what is sent:
//! `mcs_vehicle::serial_passthrough`): a program on this PC talks to a device on one of the
//! autopilot's serial ports. Start hands the autopilot's USB port over (the MAVLink link closes) or
//! uses the board's second USB port (the link stays); Finish waits until the autopilot has ended
//! passthrough, connects again and puts the parameters back.
//!
//! What was changed is on disk from before the first write until all of it is put back
//! (`passthrough.json` in MCS's folder, as the React app kept it), so it survives MCS closing
//! meanwhile. [`Host::start`], [`Host::finish`], [`Host::forget`] and [`ports`] block: call them on
//! threads.

use mcs_ui::tr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mcs_vehicle::hub::{Hub, HubEvent, StatusText};
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::serial_passthrough::{self as core, PassthroughChange, PassthroughOptions};
use serde::{Deserialize, Serialize};

use mcs_pages::messages::Inbox;

/// More than SERIAL_PASSTIMO, so the autopilot has surely ended passthrough when MCS opens the port.
const MARGIN: Duration = Duration::from_secs(2);
/// How long the vehicle may take to be heard once the port is open again.
const HEARD_WITHIN: Duration = Duration::from_secs(10);

/// Where a passthrough stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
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
    /// Parameters are still changed: MCS closed meanwhile, or connecting or putting them back
    /// failed. Finish tries again.
    Leftover,
}

/// What the page shows.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub phase: Phase,
    /// None: nothing was started, or all of it was put back.
    pub record: Option<Record>,
    /// Ready: whole seconds since it started.
    pub ready_s: u32,
    /// Waiting: whole seconds to go.
    pub wait_s: u32,
    /// Second USB port: the autopilot said that passthrough timed out.
    pub timed_out: bool,
    /// Why the last step failed.
    pub error: Option<String>,
    /// All is put back, but this vehicle's device port uses its own baud rate only after a restart.
    pub reboot: Option<u8>,
}

/// A passthrough that MCS started, as kept on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// The file's version.
    pub version: u32,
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
#[derive(Debug, Clone)]
pub struct Ports {
    /// The autopilot's USB port MCS is connected on, or why there is none.
    pub main: Result<String, String>,
    /// The same board's second USB port.
    pub second: Option<String>,
}

#[derive(Default)]
struct Now {
    phase: Phase,
    record: Option<Record>,
    ready_at: Option<Instant>,
    until: Option<Instant>,
    error: Option<String>,
    reboot: Option<u8>,
}

pub struct Host {
    now: Mutex<Now>,
    /// None: nowhere to keep it (only while MCS runs, then).
    file: Option<PathBuf>,
}

/// In MCS's folder; `MCS_PASSTHROUGH_FILE` names another (trial runs). Tests never use the user's.
fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let own = std::env::var_os("MCS_PASSTHROUGH_FILE").filter(|f| !f.is_empty()).map(PathBuf::from);
    own.or_else(|| Some(mcs_util::app_dir::app_dir()?.join("passthrough.json")))
}

fn read(file: &PathBuf) -> Option<Record> {
    let bytes = std::fs::read(file).ok()?;
    match serde_json::from_slice::<Record>(&bytes) {
        Ok(r) if r.version == VERSION => Some(r),
        Ok(r) => {
            log::warn!("passthrough.json is version {}, not {VERSION}: left alone", r.version);
            None
        }
        Err(e) => {
            log::warn!("passthrough.json can't be read: {e}");
            None
        }
    }
}

impl Default for Host {
    fn default() -> Self {
        Self::at(file())
    }
}

impl Host {
    /// With what the last run of MCS left in `file`.
    pub fn at(file: Option<PathBuf>) -> Self {
        let record = file.as_ref().and_then(read);
        let phase = if record.is_some() { Phase::Leftover } else { Phase::Idle };
        Self {
            now: Mutex::new(Now {
                phase,
                record,
                ..Now::default()
            }),
            file,
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `record` with these changes; without any, forget it.
    fn keep(&self, record: &Record, changes: &[PassthroughChange]) -> Result<(), String> {
        let record = (!changes.is_empty()).then(|| Record {
            changes: changes.to_vec(),
            ..record.clone()
        });
        self.now().record = record.clone();
        let Some(file) = &self.file else { return Ok(()) };
        let done = match record {
            Some(r) => serde_json::to_vec_pretty(&r)
                .map_err(std::io::Error::other)
                .and_then(|b| mcs_util::file::write_whole(file, &b)),
            None => std::fs::remove_file(file).or_else(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(e),
            }),
        };
        done.map_err(|e| format!("{}: {e}", file.display()))
    }

    /// A step ended: Idle with nothing left changed, else `otherwise`.
    fn settle(&self, otherwise: Phase, error: Option<String>) {
        let mut n = self.now();
        n.phase = if n.record.is_some() { otherwise } else { Phase::Idle };
        n.error = error;
        n.until = None;
    }

    /// A step may start: from one of `from`, which becomes `to`. What it was.
    fn step(&self, from: &[Phase], to: Phase) -> Result<Phase, String> {
        let mut n = self.now();
        if !from.contains(&n.phase) {
            return Err(match n.phase {
                Phase::Idle => tr!("No passthrough is on."),
                Phase::Leftover => tr!("The last passthrough's settings are still changed: put them back (or keep them) first."),
                _ => tr!("A passthrough is already on: finish it first."),
            }
            .into());
        }
        n.error = None;
        Ok(std::mem::replace(&mut n.phase, to))
    }

    pub fn view(&self, hub: &Hub) -> View {
        let n = self.now();
        let ready = n.ready_at.filter(|_| n.phase == Phase::Ready);
        let second = n.record.as_ref().filter(|r| r.second_usb);
        let timed_out = ready.zip(second).is_some_and(|(t, r)| {
            let said = hub.recent_texts(r.sysid, t.elapsed());
            said.iter().any(|x| x.starts_with("Passthru timed out"))
        });
        View {
            phase: n.phase,
            record: n.record.clone(),
            ready_s: ready.map_or(0, |t| t.elapsed().as_secs() as u32),
            wait_s: n.until.map_or(0, |t| left(t).as_secs_f32().ceil() as u32),
            timed_out,
            error: n.error.clone(),
            reboot: n.reboot,
        }
    }

    /// Write the parameters, see passthrough start and let the port go (unless it is the second
    /// USB port).
    pub fn start(&self, hub: &Hub, options: &PassthroughOptions) -> Result<(), String> {
        self.step(&[Phase::Idle], Phase::Starting)?;
        self.now().reboot = None;
        let done = guarded(tr!("Starting failed inside MCS: try again."), || self.hand_over(hub, options));
        self.now().ready_at = done.is_ok().then(Instant::now);
        self.settle(if done.is_ok() { Phase::Ready } else { Phase::Leftover }, None);
        done
    }

    fn hand_over(&self, hub: &Hub, options: &PassthroughOptions) -> Result<(), String> {
        let link = hub.link_config();
        let main = main_port(link.as_ref())?;
        let com = match options.second_usb {
            Some(_) => core::second_usb_port(link.as_ref()).ok_or(tr!("The board's second USB port isn't there."))?,
            None => main,
        };
        let record = Record {
            version: VERSION,
            sysid: options.sysid,
            port: options.port,
            com,
            timeout_s: options.timeout_s,
            second_usb: options.second_usb.is_some(),
            link,
            changes: vec![],
        };
        let run = |hub: &Hub| core::start(hub, options, &mut |c| self.keep(&record, c));
        if record.second_usb {
            hub.with_steady_link(|_| run(hub))?;
        } else {
            // The port stops being MAVLink: what sends on it (the joystick) is stopped first, and
            // nothing starts until it is closed.
            hub.take_over_link_if(|hub| core::check(hub, options), run)?;
        }
        log::info!("passthrough: SERIAL{} on {} (timeout {} s)", record.port, record.com, record.timeout_s);
        Ok(())
    }

    /// The user is done in the other program, or puts back what an earlier passthrough left:
    /// connect again unless the vehicle is heard already, then put the settings back. An error: it
    /// didn't begin; what goes wrong later is in [`View::error`].
    pub fn finish(&self, hub: &Hub) -> Result<(), String> {
        let record = self.now().record.clone().ok_or(tr!("No passthrough is on."))?;
        if hub.playback().is_some() {
            return Err(tr!("A log is playing: close it first.").into());
        }
        // Heard already: passthrough ended and the user connected again (or it is the second USB
        // port).
        let back = heard(hub, record.sysid);
        if !back && record.second_usb {
            return Err(tr!("Connect the vehicle first (system id {sysid}).", sysid = record.sysid));
        }
        if !back && hub.is_connected() {
            let ours = serde_json::to_value(hub.link_config()).ok() == serde_json::to_value(&record.link).ok();
            if !ours {
                return Err(tr!("MCS is connected to something else: disconnect first.").into());
            }
        }
        self.step(&[Phase::Ready, Phase::Leftover], Phase::Waiting)?;
        let done = guarded(tr!("Finishing failed inside MCS: try again."), || {
            if back {
                self.put_back_if_answered(hub, &record);
            } else {
                // MCS connected on the port while passthrough runs would never let it time out.
                hub.disconnect();
                self.finish_main(hub, &record);
            }
            Ok(())
        });
        if let Err(e) = done {
            self.settle(Phase::Leftover, Some(e));
        }
        Ok(())
    }

    /// Finish for the port MCS gave up: quiet for the timeout, connect, put back.
    fn finish_main(&self, hub: &Hub, record: &Record) {
        let Some(link) = record.link.clone() else {
            return self.settle(Phase::Leftover, None);
        };
        if record.timeout_s > 0 {
            let until = Instant::now() + quiet_time(record.timeout_s);
            self.now().until = Some(until);
            std::thread::sleep(left(until));
        }
        {
            let mut n = self.now();
            n.phase = Phase::Reconnecting;
            n.until = None;
        }
        if hub.is_connected() {
            return self.settle(Phase::Leftover, Some(tr!("MCS was connected to something else meanwhile.").into()));
        }
        if let Err(e) = hub.connect(link) {
            let why = tr!(
                "{error}. Is the port still open in the other program? Close it there, then try again.",
                error = e
            );
            return self.settle(Phase::Leftover, Some(why));
        }
        let deadline = Instant::now() + HEARD_WITHIN;
        while !heard(hub, record.sysid) {
            if Instant::now() > deadline {
                // Not kept open: MCS's heartbeats would keep passthrough alive.
                hub.disconnect();
                let why = tr!("The autopilot isn't back on MAVLink. Restart it (unplug USB and battery), then try again.");
                return self.settle(Phase::Leftover, Some(why.into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.put_back_if_answered(hub, record);
    }

    /// Put back, unless the autopilot is heard but takes nothing from MCS (ArduPilot before 4.7.4
    /// after passthrough on MCS's port): then MCS lets the port go rather than send into it, and
    /// says to restart the autopilot. MCS's link isn't the passthrough's on the second USB port.
    fn put_back_if_answered(&self, hub: &Hub, record: &Record) {
        if !record.second_usb && !core::answers(hub, record.sysid) {
            log::warn!(
                "passthrough: vehicle {} heard but not answering after passthrough; asked for a restart",
                record.sysid
            );
            hub.disconnect();
            return self.settle(Phase::Leftover, Some(core::DEAF_AFTER_PASSTHROUGH.into()));
        }
        self.put_back(hub);
    }

    /// Put back what is still changed on the vehicle.
    fn put_back(&self, hub: &Hub) {
        let Some(record) = self.now().record.clone() else {
            return self.settle(Phase::Idle, None);
        };
        self.now().phase = Phase::Restoring;
        mcs_ui::i18n::remember_english();
        let r = core::restore(hub, hub.link_id(), record.sysid, &record.changes);
        if r.reboot {
            self.now().reboot = Some(record.sysid);
        }
        let error = r
            .error
            .map(|e| format!("{e} {}", tr!("Still changed: {list}.", list = core::describe(&r.left))));
        let kept = self.keep(&record, &r.left);
        match &error {
            Some(e) => log::warn!("passthrough: not all settings put back: {}", mcs_ui::i18n::english(e)),
            None => log::info!("passthrough: settings put back"),
        }
        self.settle(Phase::Leftover, error.or(kept.err()));
    }

    /// Keep the vehicle's settings as they are now.
    pub fn forget(&self) -> Result<(), String> {
        self.step(&[Phase::Leftover], Phase::Restoring)?;
        let record = self.now().record.clone();
        let kept = record.map_or(Ok(()), |r| self.keep(&r, &[]));
        self.settle(Phase::Idle, None);
        kept
    }

    /// Whether this vehicle may still have an earlier passthrough's settings.
    pub fn left_on(&self, sysid: u8) -> bool {
        let n = self.now();
        n.phase == Phase::Leftover && n.record.as_ref().is_some_and(|r| r.sysid == sysid)
    }

    /// A vehicle [`left_on`](Self::left_on) speaks of appeared: say so in the Messages panel, when
    /// it is so.
    pub fn tell(self: &Arc<Self>, hub: &Arc<Hub>, sysid: u8, inbox: &Inbox) {
        let Some(changes) = self.now().record.as_ref().map(|r| r.changes.clone()) else {
            return;
        };
        let (hub, inbox) = (hub.clone(), inbox.clone());
        let spawned = mcs_platform::spawn("passthrough-left", move || {
            // After the requests a new connection starts with.
            std::thread::sleep(Duration::from_secs(if cfg!(test) { 0 } else { 3 }));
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
            let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            inbox.take(HubEvent::GcsMessage(StatusText {
                sysid,
                severity: 4,
                text,
                time,
            }));
        });
        if let Err(e) = spawned {
            log::warn!("passthrough: {e}");
        }
    }
}

/// A panic is an error like any other: the settings must still be offered back.
fn guarded(broke: &str, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    r.unwrap_or_else(|_| Err(broke.into()))
}

fn left(until: Instant) -> Duration {
    until.saturating_duration_since(Instant::now())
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

/// Asks the system for its serial ports.
pub fn ports(hub: &Hub) -> Ports {
    let link = hub.link_config();
    let main = main_port(link.as_ref());
    let second = main.as_ref().ok().and_then(|_| core::second_usb_port(link.as_ref()));
    Ports { main, second }
}

#[cfg(test)]
mod tests {
    use std::net::UdpSocket;

    use egui::Context;
    use mcs_vehicle::mavlink::dialects::ardupilotmega::MavMessage;
    use mcs_vehicle::mavlink::{MavHeader, MavlinkReader, MavlinkVersion, write_versioned_msg};
    use mcs_vehicle::passthrough_fake::FakePassthrough;

    use super::*;
    use mcs_pages::messages::Messages;

    const START: PassthroughOptions = PassthroughOptions {
        sysid: 1,
        port: 2,
        baud: 57,
        timeout_s: 60,
        second_usb: None,
    };

    struct Rig {
        hub: Arc<Hub>,
        host: Arc<Host>,
        fake: Arc<Mutex<FakePassthrough>>,
        file: PathBuf,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.hub.disconnect();
            let _ = std::fs::remove_file(&self.file);
        }
    }

    /// A Hub on this PC, with a fake autopilot that can do passthrough.
    fn rig(name: &str) -> Rig {
        let hub = Arc::new(Hub::new(|_| {}));
        let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        hub.connect(LinkConfig::UdpIn { port, local_only: true }).unwrap();
        let fake = Arc::new(Mutex::new(FakePassthrough::new(Duration::from_millis(50))));
        let f = Arc::downgrade(&fake);
        std::thread::spawn(move || {
            let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
            sock.connect(("127.0.0.1", port)).unwrap();
            sock.set_read_timeout(Some(Duration::from_millis(10))).unwrap();
            let header = MavHeader {
                system_id: 1,
                component_id: 1,
                sequence: 0,
            };
            let mut buf = [0; 2048];
            // Until the test is over.
            while let Some(fake) = f.upgrade() {
                let mut out = fake.lock().unwrap().tick();
                if let Ok(n) = sock.recv(&mut buf) {
                    let mut reader = MavlinkReader::new(&buf[..n]);
                    while let Ok((_, m)) = reader.read_any_message::<MavMessage>() {
                        out.extend(fake.lock().unwrap().handle(&m));
                    }
                }
                for m in out {
                    let mut bytes = Vec::new();
                    write_versioned_msg(&mut bytes, MavlinkVersion::V2, header, &m).unwrap();
                    let _ = sock.send(&bytes);
                }
            }
        });
        let file = std::env::temp_dir().join(format!("mcs-passthrough-{name}-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let me = Rig {
            host: Arc::new(Host::at(Some(file.clone()))),
            hub,
            fake,
            file,
        };
        me.until("heard", |r| heard(&r.hub, 1));
        me
    }

    impl Rig {
        fn until(&self, what: &str, f: impl Fn(&Self) -> bool) {
            let end = Instant::now() + Duration::from_secs(20);
            while !f(self) {
                assert!(Instant::now() < end, "not {what}: {:?}", self.host.view(&self.hub));
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn values(&self) -> [f32; 3] {
            let f = self.fake.lock().unwrap();
            ["SERIAL2_BAUD", "SERIAL_PASSTIMO", "SERIAL_PASS2"].map(|n| f.get(n))
        }

        fn phase(&self) -> Phase {
            self.host.view(&self.hub).phase
        }
    }

    #[test]
    fn hands_the_port_over_and_puts_the_settings_back() {
        let mut r = rig("whole");
        assert!(r.host.finish(&r.hub).is_err());
        r.host.start(&r.hub, &START).unwrap();
        assert_eq!(r.phase(), Phase::Ready);
        assert!(!r.hub.is_connected(), "the port is the other program's");
        assert!(r.fake.lock().unwrap().taken());
        std::thread::sleep(Duration::from_millis(100));
        let handed = r.fake.lock().unwrap().to_device;
        let kept = std::fs::read_to_string(&r.file).unwrap();
        assert!(kept.contains("SERIAL2_BAUD") && kept.contains("921"), "{kept}");
        assert!(r.host.start(&r.hub, &START).is_err(), "one at a time");

        r.host.finish(&r.hub).unwrap();
        let end = r.host.view(&r.hub);
        assert_eq!((end.phase, end.error.clone(), end.reboot), (Phase::Idle, None, Some(1)));
        assert!(end.record.is_none() && !r.file.exists());
        assert_eq!(r.values(), [921.0, 15.0, -1.0]);
        assert_eq!(r.fake.lock().unwrap().to_device, handed, "MCS left the port alone");

        // MCS closed during passthrough: the next run finds the note.
        std::fs::write(&r.file, kept).unwrap();
        let changed = [("SERIAL2_BAUD".to_string(), 57.0), ("SERIAL_PASSTIMO".to_string(), 60.0)];
        r.fake.lock().unwrap().params.extend(changed);
        r.host = Arc::new(Host::at(Some(r.file.clone())));
        assert!(r.host.left_on(1) && !r.host.left_on(2));
        let inbox = Inbox::default();
        let mut told = Messages::new(inbox.clone(), &Context::default());
        r.host.tell(&r.hub, 1, &inbox);
        let end = Instant::now() + Duration::from_secs(10);
        let text = loop {
            told.poll();
            if let Some(t) = told.texts().iter().find(|t| t.contains("passthrough")) {
                break t.to_string();
            }
            assert!(Instant::now() < end, "never told");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(text.contains("SERIAL2_BAUD = 57") && !text.contains("PASS2"), "{text}");
        r.host.finish(&r.hub).unwrap();
        assert_eq!((r.phase(), r.values()), (Phase::Idle, [921.0, 15.0, -1.0]));
    }

    /// ArduPilot before 4.7.4 (issue 34935): heard again, but it takes nothing on the port.
    #[test]
    fn asks_for_a_restart_when_the_autopilot_stops_reading() {
        let r = rig("deaf");
        r.fake.lock().unwrap().deaf_after_timeout = true;
        r.host.start(&r.hub, &START).unwrap();
        r.host.finish(&r.hub).unwrap();
        let v = r.host.view(&r.hub);
        let error = v.error.unwrap_or_default();
        assert!(v.phase == Phase::Leftover && error.contains("4.7.4") && error.contains("Unplug USB"), "{error}");
        assert!(!r.hub.is_connected(), "MCS let the port go");
        assert_eq!(r.values()[0], 57.0, "nothing put back yet");
        // The user power-cycles the autopilot, then presses Finish again.
        r.fake.lock().unwrap().restart();
        r.host.finish(&r.hub).unwrap();
        assert_eq!((r.phase(), r.values()), (Phase::Idle, [921.0, 15.0, -1.0]));
    }

    #[test]
    fn refused_while_armed_and_the_link_stays() {
        let r = rig("armed");
        r.fake.lock().unwrap().armed = true;
        r.until("armed", |r| r.hub.is_armed(1));
        assert!(r.host.start(&r.hub, &START).unwrap_err().contains("armed"));
        assert_eq!((r.phase(), r.hub.is_connected()), (Phase::Idle, true));
        assert_eq!(r.values(), [921.0, 15.0, -1.0]);
        assert!(!r.file.exists());
    }

    #[test]
    fn the_react_apps_file_is_read_and_can_be_forgotten() {
        let file = std::env::temp_dir().join(format!("mcs-passthrough-old-{}.json", std::process::id()));
        let old = r#"{"version":1,"sysid":3,"port":2,"com":"COM7","timeoutS":60,"secondUsb":false,
            "link":{"kind":"serial","port":"COM7","baud":115200},"changes":[{"name":"SERIAL2_BAUD","was":921.0,"set":57.0,"ptype":6}]}"#;
        std::fs::write(&file, old).unwrap();
        let host = Host::at(Some(file.clone()));
        assert!(host.left_on(3));
        host.forget().unwrap();
        assert!(!host.left_on(3) && !file.exists());
        std::fs::write(&file, old.replace("\"version\":1", "\"version\":2")).unwrap();
        assert!(!Host::at(Some(file.clone())).left_on(3) && file.exists(), "a newer one is left alone");
        let _ = std::fs::remove_file(file);
    }
}
