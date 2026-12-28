//! The joystick's thread: reads the game controller, sends, and stops safely.
//!
//! Safety rules (user requirement; the failsafe test in ardupilot.org/copter/docs/
//! common-joystick.html: disabling the joystick or unplugging it must reach the vehicle's
//! failsafe):
//! - Off when MCS starts. Turned on only for one vehicle on one link, with a valid setup that has
//!   the vehicle's RC ranges and fits the device, the device present and heard, and every bound
//!   axis read and at rest.
//! - Off by itself when the device goes, a send fails (the link changed or closed, the vehicle
//!   isn't heard: the sender decides), the setup changes, a button set to "Joystick off" is
//!   pressed, or the loop panics.
//! - Stopping never leaves the last stick position on the vehicle: ArduPilot keeps using an
//!   override until RC_OVERRIDE_TIME (default 3 s; -1 never) runs out, so MCS sends the release
//!   ([`JoystickConfig::release`]) [`RELEASE_SENDS`] times, then nothing (the vehicle's own
//!   failsafes take it from there).
//! - Sends at the setup's rate ([`JoystickConfig::rate_hz`], 25 Hz unless changed). The docs give
//!   none; the UI refuses one too slow for the vehicle's timeouts (RC_OVERRIDE_TIME,
//!   RC_FS_TIMEOUT, FS_PILOT_TIMEOUT).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::mapping::{AxisBinding, ButtonAction, JoystickConfig, Output, OutputKind, Readings};
use crate::pad::{PadInfo, PadSource, device_name};

/// How often the device is read, at least (also just before each send).
pub const POLL_PERIOD: Duration = Duration::from_millis(20);
/// The time between the releases sent when the joystick stops, whatever the setup's rate.
pub const RELEASE_PERIOD: Duration = Duration::from_millis(40);
/// How often devices plugged in or out are looked for.
pub const SCAN_PERIOD: Duration = Duration::from_secs(1);
/// How many times the release is sent when the joystick stops (a lost packet doesn't matter).
pub const RELEASE_SENDS: u8 = 3;

/// Where the sticks go: one vehicle on one link (the Hub's link id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub link: u64,
    pub sysid: u8,
}

/// Sends an output to the target, or says why it can't (then the joystick stops). The flag is
/// true for the release: it goes out while the link is the same even when the vehicle's heartbeat
/// stopped (sticks need a vehicle that is heard).
pub type Sender = Arc<dyn Fn(Target, &Output, bool) -> Result<(), String> + Send + Sync>;

/// Why the joystick turned off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    /// The user turned it off.
    User,
    /// A device button set to "Joystick off".
    Button,
    /// The device was unplugged or stopped answering.
    PadLost,
    /// A send failed: the link changed or closed, or the vehicle isn't heard.
    SendFailed,
    /// The setup changed while it was on.
    ConfigChanged,
    /// The user went over to another vehicle.
    OtherVehicle,
    /// MCS's joystick loop failed (a bug).
    Fault,
}

/// What the UI hears from the joystick.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum JoystickEvent {
    Started {
        sysid: u8,
    },
    Stopped {
        sysid: u8,
        reason: StopReason,
        detail: String,
    },
    /// A button bound to an Actions tab button changed (only while on). `name`: the device's
    /// name for it.
    Button {
        device: String,
        button: u16,
        name: String,
        pressed: bool,
        item: String,
    },
    /// The game controllers on the PC changed (plugged in or out).
    Devices {
        devices: Vec<PadInfo>,
    },
}

/// The joystick's state for the Joystick panel (asked for while it is shown).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoystickSnapshot {
    /// The game controllers on the PC.
    pub devices: Vec<PadInfo>,
    /// Each device's reading now, by id (none: not there, or not heard yet).
    pub pads: Readings,
    /// The vehicle the sticks go to, while on.
    pub active: Option<u8>,
    /// What is being sent (on), or would be sent (off; nothing goes out).
    pub output: Option<Output>,
    /// Why it last turned off, and the details.
    pub last_stop: Option<(StopReason, String)>,
    /// Why it can't be turned on now (device, setup, sticks); None: it can, or it is on.
    pub blocked: Option<String>,
}

struct Active {
    target: Target,
    config: JoystickConfig,
    /// When the sticks are due next (None: now).
    next_send: Option<Instant>,
}

struct Releasing {
    target: Target,
    output: Output,
    left: u8,
    last: Instant,
}

/// The joystick's state and rules, without the thread (tests drive it with their own clock).
pub struct Core {
    pads: Box<dyn PadSource>,
    sender: Sender,
    config: Option<JoystickConfig>,
    active: Option<Active>,
    releasing: Option<Releasing>,
    devices: Vec<PadInfo>,
    /// Every device's last reading (the devices plugged in, and the ones the setup uses).
    latest: Readings,
    last_scan: Option<Instant>,
    /// Buttons held at the last reading, by device.
    last_buttons: Readings,
    last_output: Option<Output>,
    last_stop: Option<(StopReason, String)>,
}

impl Core {
    pub fn new(pads: Box<dyn PadSource>, sender: Sender) -> Core {
        Core {
            pads,
            sender,
            config: None,
            active: None,
            releasing: None,
            devices: Vec::new(),
            latest: Readings::new(),
            last_scan: None,
            last_buttons: Readings::new(),
            last_output: None,
            last_stop: None,
        }
    }

    fn info(&self, id: &str) -> Option<&PadInfo> {
        self.devices.iter().find(|d| d.id == id)
    }

    /// A device as the user knows it.
    fn name(&self, id: &str) -> String {
        device_name(&self.devices, id)
    }

    /// Look for devices; an event when they changed.
    fn scan(&mut self, now: Instant, events: &mut Vec<JoystickEvent>) {
        self.last_scan = Some(now);
        let devices = self.pads.scan();
        if devices != self.devices {
            self.devices = devices;
            events.push(JoystickEvent::Devices { devices: self.devices.clone() });
        }
    }

    /// Read every device plugged in and every one the setup uses.
    fn read_all(&mut self) {
        self.read_all_and(None);
    }

    /// As [`read_all`](Self::read_all), and the devices `also` uses (a setup about to be started).
    fn read_all_and(&mut self, also: Option<&JoystickConfig>) {
        let mut ids: Vec<String> = self.devices.iter().map(|d| d.id.clone()).collect();
        let used = self.config.iter().chain(also).flat_map(|c| c.devices());
        for d in used.collect::<Vec<_>>() {
            if !ids.contains(&d) {
                ids.push(d);
            }
        }
        self.latest = ids.into_iter().filter_map(|id| self.pads.read(&id).map(|p| (id, p))).collect();
    }

    /// Read the devices (devices plugged in or out every [`SCAN_PERIOD`]), send, and say what
    /// happened.
    pub fn tick(&mut self, now: Instant) -> Vec<JoystickEvent> {
        let mut events = Vec::new();
        if self.last_scan.is_none_or(|t| now.duration_since(t) >= SCAN_PERIOD) {
            self.scan(now, &mut events);
        }
        self.read_all();
        // Buttons that went down or up since the last reading: (device, button, down).
        let mut changed: Vec<(String, u16, bool)> = Vec::new();
        for (id, pad) in &self.latest {
            let before = self.last_buttons.get(id).map(|p| p.buttons.as_slice()).unwrap_or(&[]);
            let n = pad.buttons.len().max(before.len());
            for i in 0..n {
                let (was, is) = (before.get(i).copied().unwrap_or(false), pad.buttons.get(i).copied().unwrap_or(false));
                if was != is {
                    changed.push((id.clone(), i as u16, is));
                }
            }
        }
        self.last_buttons = self.latest.clone();

        self.send_release(now);

        let Some(active) = &self.active else {
            self.last_output = match &self.config {
                Some(c) if c.validate().is_ok() => Some(c.output(&self.latest)),
                _ => None,
            };
            return events;
        };
        if let Some(gone) = active.config.devices().into_iter().find(|d| !self.latest.contains_key(d)) {
            let detail = format!("{} was unplugged or stopped answering", self.name(&gone));
            events.extend(self.stop(StopReason::PadLost, detail, now));
            return events;
        }
        // Unplugged and back since the last look: what it hasn't told since isn't "centered".
        if let Some(b) = active.config.unread(&self.latest) {
            let detail = format!("{} was unplugged and plugged in again", self.name(&b.device));
            events.extend(self.stop(StopReason::PadLost, detail, now));
            return events;
        }
        let button_name = |id: &str, i: u16| self.info(id).map_or_else(|| format!("button {}", u32::from(i) + 1), |d| d.button_name(i));
        let mut off = None;
        for (id, i, down) in changed {
            for b in active.config.buttons.iter().filter(|b| b.device == id && b.button == i) {
                match &b.action {
                    ButtonAction::JoystickOff if down => off = off.or(Some(format!("{} pressed", button_name(&id, i)))),
                    ButtonAction::Bank { item } => events.push(JoystickEvent::Button {
                        device: id.clone(),
                        button: i,
                        name: button_name(&id, i),
                        pressed: down,
                        item: item.clone(),
                    }),
                    _ => {}
                }
            }
        }
        if let Some(detail) = off {
            // Off wins: nothing else that button press did is carried out.
            events.retain(|e| matches!(e, JoystickEvent::Devices { .. }));
            events.extend(self.stop(StopReason::Button, detail, now));
            return events;
        }
        let out = active.config.output(&self.latest);
        self.last_output = Some(out);
        let Some(active) = self.active.as_mut() else { return events };
        if active.next_send.is_none_or(|due| now >= due) {
            // Counted from when it was due, so that a late turn doesn't slow the rate; a turn missed
            // altogether is not made up for.
            let period = active.config.send_period();
            let next = active.next_send.map(|due| due + period).filter(|next| *next > now);
            active.next_send = Some(next.unwrap_or(now + period));
            let target = active.target;
            if let Err(e) = (self.sender)(target, &out, false) {
                events.extend(self.stop(StopReason::SendFailed, e, now));
            }
        }
        events
    }

    /// When to call [`tick`](Self::tick) again, after the one at `now`.
    fn next_tick(&self, now: Instant) -> Instant {
        let poll = now + POLL_PERIOD;
        let send = self.active.as_ref().and_then(|a| a.next_send);
        send.map_or(poll, |due| due.min(poll))
    }

    /// The release, until it has been sent [`RELEASE_SENDS`] times (failures ignored: the link
    /// may be what went).
    fn send_release(&mut self, now: Instant) {
        let Some(r) = &mut self.releasing else { return };
        if r.left == RELEASE_SENDS || now.duration_since(r.last) >= RELEASE_PERIOD {
            let _ = (self.sender)(r.target, &r.output, true);
            r.last = now;
            r.left -= 1;
            if r.left == 0 {
                self.releasing = None;
            }
        }
    }

    /// The setup for the vehicle the user works with. While on, a different one turns it off.
    pub fn set_config(&mut self, config: Option<JoystickConfig>, now: Instant) -> Vec<JoystickEvent> {
        let changed = self.active.as_ref().is_some_and(|a| Some(&a.config) != config.as_ref());
        self.config = config;
        if changed {
            self.stop(StopReason::ConfigChanged, "the setup changed while the joystick was on".into(), now)
        } else {
            Vec::new()
        }
    }

    /// Whether it could be turned on now, or why not.
    pub fn can_start(&self) -> Result<(), String> {
        self.could_start(self.config.as_ref())
    }

    /// Whether setup `c` could be turned on now, or why not.
    fn could_start(&self, c: Option<&JoystickConfig>) -> Result<(), String> {
        // In the order the user fixes them: the setup, the devices, the vehicle's ranges, the sticks.
        let c = c.ok_or("no joystick setup for this vehicle")?;
        c.validate()?;
        c.fits(&self.devices)?;
        if let Some(d) = c.devices().into_iter().find(|d| !self.latest.contains_key(d)) {
            return Err(format!("MCS hasn't heard from {} yet: move a stick or press a button on it", self.name(&d)));
        }
        let axis_name = |b: &AxisBinding| {
            self.info(&b.device).map_or_else(
                || format!("axis {}", u32::from(b.input) + 1),
                |d| format!("{} {}", d.name, d.axis_name(b.input)),
            )
        };
        if let Some(b) = c.unread(&self.latest) {
            return Err(format!("MCS hasn't heard from {} yet: move it", axis_name(b)));
        }
        c.ready()?;
        if let Some(b) = c.not_at_rest(&self.latest) {
            let name = axis_name(b);
            if c.off_by_expo(b, &self.latest) {
                return Err(format!(
                    "{name} is a little off its rest, and its expo makes much of that: let go of it, or give it more deadzone"
                ));
            }
            return Err(if b.lever {
                format!("put {name} at idle first (if its idle is the other end, tick Reverse)")
            } else {
                format!("let go of the sticks first: {name} isn't at rest")
            });
        }
        Ok(())
    }

    /// Turn it on for `target`, a vehicle that takes `output` (the setup was set with
    /// [`set_config`](Self::set_config) and must be for that kind of vehicle).
    pub fn start(&mut self, target: Target, output: OutputKind, now: Instant) -> Result<Vec<JoystickEvent>, String> {
        let mut events = Vec::new();
        self.start_into(target, output, now, &mut events).map(|_| events)
    }

    /// As [`start`](Self::start), with what happened in `events` even when it fails (a device
    /// list scanned, the old vehicle's session stopped by a new setup).
    pub fn start_into(&mut self, target: Target, output: OutputKind, now: Instant, events: &mut Vec<JoystickEvent>) -> Result<(), String> {
        self.start_setup(target, output, None, now, events)
    }

    /// As [`start_into`](Self::start_into), with `config` (Some) becoming the setup only once it
    /// is known it can start: a refused start changes nothing, the session on now included.
    pub fn start_setup(
        &mut self,
        target: Target,
        output: OutputKind,
        config: Option<JoystickConfig>,
        now: Instant,
        events: &mut Vec<JoystickEvent>,
    ) -> Result<(), String> {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.target == target && config.as_ref().is_none_or(|c| *c == a.config))
        {
            return Ok(());
        }
        let want = config.as_ref().or(self.config.as_ref());
        if want.is_some_and(|c| c.output != output) {
            return Err("the joystick setup is for another kind of vehicle".into());
        }
        // A fresh look, not one from up to a second ago.
        self.scan(now, events);
        self.read_all_and(config.as_ref());
        // Checked before anything changes: a refused start leaves the session on now as it was.
        self.could_start(config.as_ref().or(self.config.as_ref()))?;
        if let Some(c) = config {
            events.extend(self.set_config(Some(c), now));
        }
        let Some(config) = self.config.clone() else {
            return Err("there is no joystick setup".into());
        };
        events.extend(self.stop(StopReason::User, "turned on for another vehicle".into(), now));
        self.last_buttons = self.latest.clone();
        if self.releasing.as_ref().is_some_and(|r| r.target == target) {
            self.releasing = None;
        }
        let names: Vec<String> = config.devices().iter().map(|d| self.name(d)).collect();
        log::info!("joystick on for vehicle {} ({})", target.sysid, names.join(", "));
        self.active = Some(Active {
            target,
            config,
            next_send: None,
        });
        self.last_stop = None;
        events.push(JoystickEvent::Started { sysid: target.sysid });
        Ok(())
    }

    /// Send what is left of the release now, all at once (MCS closing, the link about to close:
    /// the thread may not get another turn).
    pub fn flush_release(&mut self) {
        if let Some(r) = self.releasing.take() {
            for _ in 0..r.left {
                let _ = (self.sender)(r.target, &r.output, true);
            }
        }
    }

    /// Turn it off (nothing happens when it is off). Starts sending the release.
    pub fn stop(&mut self, reason: StopReason, detail: String, now: Instant) -> Vec<JoystickEvent> {
        let Some(a) = self.active.take() else { return Vec::new() };
        log::info!("joystick off for vehicle {} ({reason:?}): {detail}", a.target.sysid);
        self.releasing = Some(Releasing {
            target: a.target,
            output: a.config.release(),
            left: RELEASE_SENDS,
            last: now,
        });
        self.send_release(now);
        self.last_stop = Some((reason, detail.clone()));
        vec![JoystickEvent::Stopped {
            sysid: a.target.sysid,
            reason,
            detail,
        }]
    }

    pub fn is_on(&self) -> bool {
        self.active.is_some()
    }

    /// The game controllers on the PC (as last scanned).
    pub fn devices(&self) -> &[PadInfo] {
        &self.devices
    }

    pub fn snapshot(&self) -> JoystickSnapshot {
        JoystickSnapshot {
            devices: self.devices.clone(),
            pads: self.latest.clone(),
            active: self.active.as_ref().map(|a| a.target.sysid),
            output: self.last_output,
            last_stop: self.last_stop.clone(),
            blocked: if self.active.is_some() { None } else { self.can_start().err() },
        }
    }
}

/// A way to work the joystick from elsewhere (the Hub's link-closing hook): it doesn't keep the
/// thread running, and events still go out in order.
#[derive(Clone)]
pub struct JoystickHandle {
    core: Arc<Mutex<Core>>,
    emit: Arc<dyn Fn(JoystickEvent) + Send + Sync>,
    /// Held from a change to the core until its events are out (taken before `core`): events
    /// reach the UI in the order the changes happened, from the thread or a command.
    order: Arc<Mutex<()>>,
}

impl JoystickHandle {
    fn with<T>(&self, f: impl FnOnce(&mut Core, Instant) -> (T, Vec<JoystickEvent>)) -> T {
        let _order = self.order.lock().unwrap_or_else(|p| p.into_inner());
        let (out, events) = {
            let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut core, Instant::now())
        };
        for ev in events {
            (self.emit)(ev);
        }
        out
    }

    /// Turn it off and send the whole release now, before returning (MCS closing, the link about
    /// to close).
    pub fn stop_and_release(&self, reason: StopReason, detail: &str) {
        self.with(|core, now| {
            let events = core.stop(reason, detail.into(), now);
            core.flush_release();
            ((), events)
        });
    }
}

/// The joystick, on its own thread.
pub struct Joystick {
    h: JoystickHandle,
    quit: Arc<AtomicBool>,
}

impl Joystick {
    /// Start the thread. `emit` gets every [`JoystickEvent`] (from the thread or the caller).
    pub fn start(pads: Box<dyn PadSource>, sender: Sender, emit: impl Fn(JoystickEvent) + Send + Sync + 'static) -> Joystick {
        let core = Arc::new(Mutex::new(Core::new(pads, sender)));
        let emit: Arc<dyn Fn(JoystickEvent) + Send + Sync> = Arc::new(emit);
        let quit = Arc::new(AtomicBool::new(false));
        let h = JoystickHandle {
            core,
            emit,
            order: Arc::default(),
        };
        // A page has no threads: the joystick stays off there.
        if cfg!(target_arch = "wasm32") {
            return Joystick { h, quit };
        }
        let (hh, q) = (h.clone(), quit.clone());
        let started = std::thread::Builder::new().name("joystick".into()).spawn(move || {
            while !q.load(Ordering::Relaxed) {
                let started = Instant::now();
                let next = hh.with(|core, _| {
                    let events = match catch_unwind(AssertUnwindSafe(|| core.tick(started))) {
                        Ok(events) => events,
                        Err(_) => {
                            // The panic hook logged it; never keep sending after one.
                            core.stop(StopReason::Fault, "MCS's joystick loop failed (see the system log)".into(), started)
                        }
                    };
                    (core.next_tick(started), events)
                });
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        if let Err(e) = started {
            log::error!("the joystick doesn't work, no thread for it: {e}");
        }
        Joystick { h, quit }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Core, Instant) -> (T, Vec<JoystickEvent>)) -> T {
        self.h.with(f)
    }

    /// A handle for the Hub's link-closing hook.
    pub fn handle(&self) -> JoystickHandle {
        self.h.clone()
    }

    /// The setup for the vehicle the user works with. Taken even when it isn't valid (then it
    /// can't be turned on, and says why): a different setup always turns it off, so Rust never
    /// goes on driving with a setup the panel no longer shows. Err: why it isn't valid.
    pub fn set_config(&self, config: Option<JoystickConfig>) -> Result<(), String> {
        let valid = config.as_ref().map_or(Ok(()), |c| c.validate());
        self.with(|core, now| ((), core.set_config(config, now)));
        valid
    }

    /// Turn it on for `target` with exactly `config` (the setup the UI checked): set and started
    /// under one lock, so no other setup can slip in between.
    pub fn start_with(&self, target: Target, output: OutputKind, config: JoystickConfig) -> Result<(), String> {
        config.validate()?;
        self.with(|core, now| {
            let mut events = Vec::new();
            let r = core.start_setup(target, output, Some(config), now, &mut events);
            (r, events)
        })
    }

    pub fn start_for(&self, target: Target, output: OutputKind) -> Result<(), String> {
        self.with(|core, now| {
            let mut events = Vec::new();
            let r = core.start_into(target, output, now, &mut events);
            (r, events)
        })
    }

    pub fn stop(&self, reason: StopReason, detail: &str) {
        self.with(|core, now| ((), core.stop(reason, detail.into(), now)));
    }

    /// Turn it off and send the whole release now, before returning (MCS closing, the user
    /// disconnecting: the link is about to go).
    pub fn stop_and_release(&self, reason: StopReason, detail: &str) {
        self.h.stop_and_release(reason, detail);
    }

    pub fn snapshot(&self) -> JoystickSnapshot {
        self.h.core.lock().unwrap_or_else(|p| p.into_inner()).snapshot()
    }

    pub fn devices(&self) -> Vec<PadInfo> {
        self.h.core.lock().unwrap_or_else(|p| p.into_inner()).devices().to_vec()
    }

    pub fn is_on(&self) -> bool {
        self.h.core.lock().unwrap_or_else(|p| p.into_inner()).is_on()
    }
}

impl Drop for Joystick {
    fn drop(&mut self) {
        self.stop_and_release(StopReason::User, "MCS is closing");
        self.quit.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::pad_info;
    use crate::mapping::{ButtonBinding, ChannelRange, JoystickPreset};
    use crate::pad::{AxisKind, FakePads, GAMEPAD_BACK, PadState, gamepad_info};

    type Sent = Arc<Mutex<Vec<(Target, Output)>>>;

    const T: Target = Target { link: 7, sysid: 1 };
    const R: ChannelRange = ChannelRange {
        min: 1100,
        trim: 1500,
        max: 1900,
    };
    const PAD: &str = "xinput:0";
    const A: u16 = 0;

    fn rover() -> JoystickConfig {
        let mut c = JoystickConfig::preset(JoystickPreset::Rover, &[gamepad_info(0)]);
        for b in &mut c.axes {
            b.range = Some(R);
            b.deadzone = 0.0;
        }
        c
    }

    fn rest() -> PadState {
        PadState::gamepad([0.0; 4], [0.0; 2], &[])
    }

    fn held(b: u16) -> PadState {
        PadState::gamepad([0.0; 4], [0.0; 2], &[b])
    }

    fn full_throttle() -> PadState {
        PadState::gamepad([0.0, 1.0, 0.0, 0.0], [0.0; 2], &[])
    }

    fn recorder() -> (Sender, Sent) {
        let sent: Sent = Arc::default();
        let s = sent.clone();
        (
            Arc::new(move |t, o, _| {
                s.lock().unwrap().push((t, *o));
                Ok(())
            }),
            sent,
        )
    }

    /// A core with a fake gamepad and a sender that records (and fails while `fail` holds text).
    fn core() -> (Core, FakePads, Sent, Arc<Mutex<Option<String>>>) {
        let pads = FakePads::gamepad();
        let sent: Sent = Arc::default();
        let fail: Arc<Mutex<Option<String>>> = Arc::default();
        let (s, f) = (sent.clone(), fail.clone());
        let sender: Sender = Arc::new(move |t, o, _| match f.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => {
                s.lock().unwrap().push((t, *o));
                Ok(())
            }
        });
        let mut c = Core::new(Box::new(pads.clone()), sender);
        c.set_config(Some(rover()), Instant::now());
        (c, pads, sent, fail)
    }

    fn channels(o: &Output) -> [u16; 8] {
        match o {
            Output::Rc { channels } => *channels,
            _ => panic!("not RC: {o:?}"),
        }
    }

    #[test]
    fn nothing_is_sent_until_turned_on() {
        let (mut c, pads, sent, _) = core();
        let t0 = Instant::now();
        pads.set(PAD, full_throttle());
        for i in 0..50 {
            c.tick(t0 + POLL_PERIOD * i);
        }
        assert!(sent.lock().unwrap().is_empty());
        // The panel still sees what would be sent.
        assert_eq!(channels(&c.snapshot().output.unwrap())[2], 1900);
    }

    #[test]
    fn the_setups_rate_is_kept() {
        for rate_hz in [5, 25, 30, 50] {
            let (mut c, _, sent, _) = core();
            let t0 = Instant::now();
            c.set_config(Some(JoystickConfig { rate_hz, ..rover() }), t0);
            c.start(T, OutputKind::RcOverride, t0).unwrap();
            let mut now = t0;
            while now < t0 + Duration::from_secs(2) {
                c.tick(now);
                let next = c.next_tick(now);
                assert!(next > now && next <= now + POLL_PERIOD, "read often enough at {rate_hz} Hz");
                // The thread wakes a little late.
                now = next + Duration::from_micros(700);
            }
            let n = sent.lock().unwrap().len() as i32;
            assert!((n - 2 * i32::from(rate_hz)).abs() <= 1, "{n} sent in 2 s at {rate_hz} Hz");
            // A pause (the PC was busy) is not made up for in a burst.
            now += Duration::from_secs(1);
            c.tick(now);
            c.tick(now + Duration::from_millis(1));
            assert_eq!(sent.lock().unwrap().len() as i32, n + 1);
        }
    }

    #[test]
    fn devices_plugged_in_and_out_are_announced() {
        let (mut c, pads, _, _) = core();
        let t0 = Instant::now();
        let first = c.tick(t0);
        assert!(matches!(&first[..], [JoystickEvent::Devices { devices }] if devices.len() == 1));
        assert!(c.tick(t0 + POLL_PERIOD).is_empty(), "no change, no event");
        pads.plug(
            pad_info("hid:231d:0200".into(), "VKBsim Gladiator".into(), &[AxisKind::X, AxisKind::Y], &[1], 0),
            None,
        );
        let later = c.tick(t0 + SCAN_PERIOD);
        assert!(matches!(&later[..], [JoystickEvent::Devices { devices }] if devices.len() == 2));
        assert_eq!(c.snapshot().devices[1].name, "VKBsim Gladiator");
    }

    #[test]
    fn turning_on_needs_the_device_heard_the_sticks_at_rest_and_the_ranges() {
        let (mut c, pads, _, _) = core();
        let t0 = Instant::now();
        pads.set(PAD, full_throttle());
        let e = c.start(T, OutputKind::RcOverride, t0).unwrap_err();
        assert!(e.contains("let go of the sticks") && e.contains("Left stick ↕"), "{e}");
        pads.unplug(PAD);
        assert!(
            c.start(T, OutputKind::RcOverride, t0)
                .unwrap_err()
                .contains("Xbox-style gamepad 1 isn't plugged in")
        );
        pads.plug(gamepad_info(0), None);
        assert!(
            c.start(T, OutputKind::RcOverride, t0)
                .unwrap_err()
                .contains("hasn't heard from Xbox-style gamepad 1")
        );
        pads.set(PAD, rest());
        let mut no_range = rover();
        no_range.axes[0].range = None;
        c.set_config(Some(no_range), t0);
        assert!(c.start(T, OutputKind::RcOverride, t0).unwrap_err().contains("RC1_MIN"));
        let mut far = rover();
        far.axes[0].input = 9;
        c.set_config(Some(far), t0);
        assert!(c.start(T, OutputKind::RcOverride, t0).unwrap_err().contains("has no axis 10"));
        c.set_config(Some(rover()), t0);
        let events = c.start(T, OutputKind::RcOverride, t0).unwrap();
        assert_eq!(events.last(), Some(&JoystickEvent::Started { sysid: 1 }));
        assert!(c.is_on());
    }

    #[test]
    fn sends_the_sticks_at_25_hz_to_its_vehicle() {
        let (mut c, pads, sent, _) = core();
        let t0 = Instant::now();
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        pads.set(PAD, full_throttle());
        // One second of 50 Hz polling.
        for i in 0..50 {
            c.tick(t0 + POLL_PERIOD * i);
        }
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 25);
        assert!(sent.iter().all(|(t, o)| *t == T && channels(o) == [1500, 0, 1900, 0, 0, 0, 0, 0]));
    }

    /// The failsafe test of ardupilot.org's joystick page: unplugging the device must not leave
    /// the vehicle on the last stick position.
    #[test]
    fn unplugging_the_device_releases_the_channels_and_stops() {
        let (mut c, pads, sent, _) = core();
        let t0 = Instant::now();
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        pads.set(PAD, full_throttle());
        c.tick(t0);
        pads.unplug(PAD);
        let events = c.tick(t0 + POLL_PERIOD);
        assert!(
            matches!(
                &events[..],
                [JoystickEvent::Stopped {
                    reason: StopReason::PadLost,
                    ..
                }]
            ),
            "{events:?}"
        );
        for i in 2..20 {
            c.tick(t0 + POLL_PERIOD * i);
        }
        let sent = sent.lock().unwrap();
        let after: Vec<_> = sent.iter().skip(1).map(|(_, o)| channels(o)).collect();
        assert_eq!(after, vec![[0; 8]; RELEASE_SENDS as usize], "released {RELEASE_SENDS} times, then silence");
        assert!(!c.is_on());
        assert_eq!(c.snapshot().last_stop.unwrap().0, StopReason::PadLost);
    }

    #[test]
    fn a_failed_send_stops_it() {
        let (mut c, _, _, fail) = core();
        let t0 = Instant::now();
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        *fail.lock().unwrap() = Some("the link changed".into());
        let events = c.tick(t0);
        assert_eq!(
            events,
            vec![JoystickEvent::Stopped {
                sysid: 1,
                reason: StopReason::SendFailed,
                detail: "the link changed".into()
            }]
        );
        assert!(!c.is_on());
    }

    #[test]
    fn changing_the_setup_while_on_stops_it() {
        let (mut c, _, sent, _) = core();
        let t0 = Instant::now();
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        c.tick(t0);
        // The same setup again (the UI saving what it has) changes nothing.
        assert!(c.set_config(Some(rover()), t0).is_empty());
        let mut reversed = rover();
        reversed.axes[1].reverse = true;
        let events = c.set_config(Some(reversed), t0);
        assert!(matches!(
            &events[..],
            [JoystickEvent::Stopped {
                reason: StopReason::ConfigChanged,
                ..
            }]
        ));
        assert_eq!(channels(&sent.lock().unwrap().last().unwrap().1), [0; 8], "released at once");
    }

    #[test]
    fn buttons_work_only_while_on_and_joystick_off_is_handled_here() {
        let (mut c, pads, _, _) = core();
        let mut cfg = rover();
        cfg.buttons.push(ButtonBinding {
            device: PAD.into(),
            button: A,
            action: ButtonAction::Bank { item: "arm".into() },
        });
        let t0 = Instant::now();
        c.set_config(Some(cfg), t0);
        c.tick(t0);
        pads.set(PAD, held(A));
        assert!(c.tick(t0 + POLL_PERIOD).is_empty(), "off: no button events");
        pads.set(PAD, rest());
        c.tick(t0 + POLL_PERIOD * 2);
        c.start(T, OutputKind::RcOverride, t0 + POLL_PERIOD * 3).unwrap();
        pads.set(PAD, held(A));
        let down = c.tick(t0 + POLL_PERIOD * 4);
        assert_eq!(
            down,
            vec![JoystickEvent::Button {
                device: PAD.into(),
                button: A,
                name: "A".into(),
                pressed: true,
                item: "arm".into()
            }]
        );
        assert!(c.tick(t0 + POLL_PERIOD * 5).is_empty(), "held: no repeat");
        pads.set(PAD, rest());
        assert_eq!(
            c.tick(t0 + POLL_PERIOD * 6),
            vec![JoystickEvent::Button {
                device: PAD.into(),
                button: A,
                name: "A".into(),
                pressed: false,
                item: "arm".into()
            }]
        );
        pads.set(PAD, held(GAMEPAD_BACK));
        let off = c.tick(t0 + POLL_PERIOD * 7);
        assert!(
            matches!(&off[..], [JoystickEvent::Stopped { reason: StopReason::Button, detail, .. }] if detail == "Back pressed"),
            "{off:?}"
        );
    }

    #[test]
    fn a_button_held_while_turning_on_does_nothing_until_pressed_again() {
        let (mut c, pads, _, _) = core();
        let t0 = Instant::now();
        pads.set(PAD, held(GAMEPAD_BACK));
        c.tick(t0);
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        assert!(c.tick(t0 + POLL_PERIOD).is_empty());
        assert!(c.is_on());
    }

    #[test]
    fn a_hid_joystick_drives_like_a_gamepad() {
        use AxisKind::*;
        const VKB: &str = "hid:231d:0200";
        let pads = FakePads::default();
        let vkb = pad_info(VKB.into(), "VKBsim Gladiator".into(), &[X, Y, Z, Rz], &[1, 2], 1);
        let state = |axes: [f32; 4], held: Option<usize>| {
            let mut buttons = vec![false; 6];
            if let Some(i) = held {
                buttons[i] = true;
            }
            PadState {
                axes: axes.to_vec(),
                buttons,
                ..Default::default()
            }
        };
        // Z (the throttle lever) at idle (-1), the stick centered.
        pads.plug(vkb.clone(), Some(state([0.0, 0.0, -1.0, 0.0], None)));
        let (sender, sent) = recorder();
        let mut c = Core::new(Box::new(pads.clone()), sender);
        let mut cfg = JoystickConfig::preset(JoystickPreset::Copter, std::slice::from_ref(&vkb));
        for b in &mut cfg.axes {
            b.range = Some(R);
            b.deadzone = 0.0;
        }
        // The hat's "down" (after buttons 1 and 2: up, right, down) turns it off.
        cfg.buttons.push(ButtonBinding {
            device: VKB.into(),
            button: 4,
            action: ButtonAction::JoystickOff,
        });
        let t0 = Instant::now();
        c.set_config(Some(cfg), t0);
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        // Stick forward (flipped Y: +1), throttle lever half way.
        pads.set(VKB, state([0.0, 1.0, 0.0, 0.0], None));
        c.tick(t0);
        assert_eq!(channels(&sent.lock().unwrap().last().unwrap().1)[..4], [1500, 1100, 1500, 1500]);
        pads.set(VKB, state([0.0, 0.0, -1.0, 0.0], Some(4)));
        let off = c.tick(t0 + POLL_PERIOD);
        assert!(
            matches!(&off[..], [JoystickEvent::Stopped { reason: StopReason::Button, detail, .. }] if detail == "Hat down pressed"),
            "{off:?}"
        );
    }

    /// A stick for roll and pitch and pedals for yaw: both must be there to turn on, and losing
    /// either one stops it.
    #[test]
    fn a_setup_on_several_devices_needs_them_all() {
        use AxisKind::*;
        const STICK: &str = "hid:231d:0205";
        const PEDALS: &str = "hid:346e:1200";
        let stick = pad_info(STICK.into(), "VKBsim Gladiator".into(), &[X, Y], &[1], 0);
        let pedals = pad_info(PEDALS.into(), "MOZA MRP Rudder Pedals".into(), &[Rx, Ry, Rz], &[], 0);
        let at = |axes: Vec<f32>, buttons: usize| PadState {
            axes,
            buttons: vec![false; buttons],
            ..Default::default()
        };
        let pads = FakePads::default();
        pads.plug(stick.clone(), Some(at(vec![0.0, 0.0], 1)));
        let (sender, sent) = recorder();
        let mut c = Core::new(Box::new(pads.clone()), sender);
        let mut cfg = JoystickConfig::preset(JoystickPreset::Plane, &[stick.clone(), pedals.clone()]);
        for b in &mut cfg.axes {
            b.range = Some(R);
            b.deadzone = 0.0;
        }
        assert_eq!(cfg.devices(), [STICK, PEDALS]);
        let t0 = Instant::now();
        c.set_config(Some(cfg), t0);
        assert!(c.start(T, OutputKind::RcOverride, t0).unwrap_err().contains("hid:346e:1200 isn't plugged in"));
        pads.plug(pedals, Some(at(vec![-1.0, -1.0, 0.8], 0)));
        let e = c.start(T, OutputKind::RcOverride, t0).unwrap_err();
        assert!(e.contains("MOZA MRP Rudder Pedals Z rotation (twist) isn't at rest"), "{e}");
        pads.set(PEDALS, at(vec![-1.0, -1.0, 0.0], 0));
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        // Right pedal and stick right: yaw from the pedals, roll from the stick.
        pads.set(PEDALS, at(vec![-1.0, -1.0, 1.0], 0));
        pads.set(STICK, at(vec![1.0, 0.0], 1));
        c.tick(t0 + POLL_PERIOD);
        assert_eq!(channels(&sent.lock().unwrap().last().unwrap().1)[..4], [1900, 1500, 0, 1900]);
        pads.unplug(PEDALS);
        let off = c.tick(t0 + POLL_PERIOD * 2);
        assert!(
            matches!(&off[..], [JoystickEvent::Stopped { reason: StopReason::PadLost, detail, .. }] if detail == "MOZA MRP Rudder Pedals was unplugged or stopped answering"),
            "{off:?}"
        );
        assert_eq!(channels(&sent.lock().unwrap().last().unwrap().1), [0; 8], "released");
    }

    #[test]
    fn expo_doesnt_let_a_stick_off_center_start_it() {
        let (mut c, pads, sent, _) = core();
        let t0 = Instant::now();
        let mut cfg = rover();
        cfg.axes.iter_mut().for_each(|b| b.expo = -100.0);
        c.set_config(Some(cfg.clone()), t0);
        pads.set(PAD, PadState::gamepad([0.0, 0.09, 0.0, 0.0], [0.0; 2], &[]));
        let e = c.start(T, OutputKind::RcOverride, t0).unwrap_err();
        assert!(e.contains("Left stick ↕ is a little off its rest") && e.contains("deadzone"), "{e}");
        pads.set(PAD, full_throttle());
        assert!(c.start(T, OutputKind::RcOverride, t0).unwrap_err().contains("let go of the sticks first"));
        assert!(sent.lock().unwrap().is_empty());
        // With a deadzone it sends nothing there.
        cfg.axes.iter_mut().for_each(|b| b.deadzone = 10.0);
        c.set_config(Some(cfg), t0);
        pads.set(PAD, PadState::gamepad([0.0, 0.09, 0.0, 0.0], [0.0; 2], &[]));
        c.start(T, OutputKind::RcOverride, t0).unwrap();
    }

    /// A device with its axes in two reports, heard only in the first: an axis it hasn't told isn't
    /// centered, neither at the start nor after it was plugged in again.
    #[test]
    fn an_axis_not_read_yet_isnt_at_rest() {
        use AxisKind::*;
        const HOTAS: &str = "hid:231d:0300";
        let info = pad_info(HOTAS.into(), "Hotas".into(), &[X, Y, Z, Rz], &[], 0);
        let at = |unread: &[u8]| PadState {
            axes: vec![0.0, 0.0, if unread.contains(&2) { 0.0 } else { -1.0 }, 0.0],
            unread: unread.to_vec(),
            ..Default::default()
        };
        let pads = FakePads::default();
        pads.plug(info.clone(), Some(at(&[2, 3])));
        let (sender, sent) = recorder();
        let mut c = Core::new(Box::new(pads.clone()), sender);
        let mut cfg = JoystickConfig::preset(JoystickPreset::Copter, std::slice::from_ref(&info));
        for b in &mut cfg.axes {
            b.range = Some(R);
        }
        let t0 = Instant::now();
        c.set_config(Some(cfg.clone()), t0);
        let refused = |c: &mut Core, t| c.start(T, OutputKind::RcOverride, t).unwrap_err();
        let e = refused(&mut c, t0);
        assert_eq!(e, "MCS hasn't heard from Hotas Z axis yet: move it");
        pads.set(HOTAS, at(&[3]));
        let e = refused(&mut c, t0);
        assert!(e.contains("Z rotation (twist)"), "{e}");
        assert!(sent.lock().unwrap().is_empty());
        pads.set(HOTAS, at(&[]));
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        c.tick(t0 + POLL_PERIOD);
        assert!(c.is_on());

        // Unplugged and plugged in again between two looks: off, released, and not on again until
        // every axis is read again.
        pads.unplug(HOTAS);
        pads.plug(info.clone(), Some(at(&[2, 3])));
        let off = c.tick(t0 + POLL_PERIOD * 2);
        assert!(
            matches!(&off[..], [JoystickEvent::Stopped { reason: StopReason::PadLost, detail, .. }] if detail == "Hotas was unplugged and plugged in again"),
            "{off:?}"
        );
        assert_eq!(channels(&sent.lock().unwrap().last().unwrap().1), [0; 8], "released");
        assert!(refused(&mut c, t0 + POLL_PERIOD * 3).contains("Z axis"));
        pads.set(HOTAS, at(&[]));
        c.start(T, OutputKind::RcOverride, t0 + POLL_PERIOD * 4).unwrap();

        // An axis nothing is bound to may stay unread.
        c.stop(StopReason::User, String::new(), t0 + POLL_PERIOD * 5);
        cfg.axes.retain(|b| b.input != 3);
        c.set_config(Some(cfg), t0 + POLL_PERIOD * 5);
        pads.set(HOTAS, at(&[3]));
        c.start(T, OutputKind::RcOverride, t0 + POLL_PERIOD * 6).unwrap();
    }

    #[test]
    fn sub_stops_with_neutral_not_silence() {
        let pads = FakePads::gamepad();
        let (sender, sent) = recorder();
        let mut c = Core::new(Box::new(pads.clone()), sender);
        let t0 = Instant::now();
        c.set_config(Some(JoystickConfig::preset(JoystickPreset::Sub, &[gamepad_info(0)])), t0);
        assert!(c.start(T, OutputKind::RcOverride, t0).unwrap_err().contains("another kind of vehicle"));
        c.start(T, OutputKind::ManualControl, t0).unwrap();
        pads.set(PAD, full_throttle());
        c.tick(t0);
        c.stop(StopReason::User, "off".into(), t0 + POLL_PERIOD);
        let last = sent.lock().unwrap().last().unwrap().1;
        assert_eq!(
            last,
            Output::Manual {
                x: 0,
                y: 0,
                z: 500,
                r: 0,
                buttons: 0
            }
        );
    }

    #[test]
    fn the_thread_releases_when_dropped() {
        let (sender, sent) = recorder();
        let j = Joystick::start(Box::new(FakePads::gamepad()), sender, |_| {});
        j.set_config(Some(rover())).unwrap();
        j.start_for(T, OutputKind::RcOverride).unwrap();
        drop(j);
        let sent = sent.lock().unwrap();
        let releases = sent.iter().filter(|(_, o)| channels(o) == [0; 8]).count();
        assert_eq!(releases, RELEASE_SENDS as usize);
    }

    /// Turning on for another vehicle while the sticks aren't at rest is refused before the first
    /// vehicle's session stops: it keeps going, and the UI is never told otherwise.
    #[test]
    fn a_refused_switch_leaves_the_first_vehicle_on() {
        let (mut c, pads, _, _) = core();
        let t0 = Instant::now();
        c.start(T, OutputKind::RcOverride, t0).unwrap();
        pads.set(PAD, full_throttle());
        let other = Target { link: T.link, sysid: 2 };
        let mut events = Vec::new();
        assert!(
            c.start_into(other, OutputKind::RcOverride, t0, &mut events)
                .unwrap_err()
                .contains("let go of the sticks")
        );
        assert!(!events.iter().any(|e| matches!(e, JoystickEvent::Stopped { .. })), "{events:?}");
        assert_eq!(c.snapshot().active, Some(1));
    }

    /// A setup that isn't valid (every binding removed) still turns it off: Rust never goes on
    /// driving with a setup the panel no longer shows.
    #[test]
    fn an_invalid_setup_while_on_turns_it_off() {
        let (sender, _) = recorder();
        let events: Arc<Mutex<Vec<JoystickEvent>>> = Arc::default();
        let e = events.clone();
        let j = Joystick::start(Box::new(FakePads::gamepad()), sender, move |ev| e.lock().unwrap().push(ev));
        j.start_with(T, OutputKind::RcOverride, rover()).unwrap();
        let empty = JoystickConfig {
            axes: vec![],
            buttons: vec![],
            ..rover()
        };
        assert!(j.set_config(Some(empty)).unwrap_err().contains("nothing is bound"));
        assert!(!j.is_on());
        assert!(events.lock().unwrap().iter().any(|e| matches!(
            e,
            JoystickEvent::Stopped {
                reason: StopReason::ConfigChanged,
                ..
            }
        )));
        assert!(j.snapshot().blocked.unwrap().contains("nothing is bound"));
    }

    /// Through `start_with`: a refused switch to another vehicle with another setup leaves the
    /// first vehicle's session, and its setup, as they were.
    #[test]
    fn a_refused_start_with_another_setup_changes_nothing() {
        let (sender, _) = recorder();
        let pads = FakePads::gamepad();
        let j = Joystick::start(Box::new(pads.clone()), sender, |_| {});
        j.start_with(T, OutputKind::RcOverride, rover()).unwrap();
        pads.set(PAD, full_throttle());
        let mut other = rover();
        other.axes[1].reverse = true;
        let e = j.start_with(Target { link: T.link, sysid: 2 }, OutputKind::RcOverride, other).unwrap_err();
        assert!(e.contains("let go of the sticks"), "{e}");
        assert_eq!(j.snapshot().active, Some(1));
    }

    /// Started with the setup the UI checked: that setup, even if another was set before.
    #[test]
    fn start_with_uses_the_setup_it_is_given() {
        let (sender, sent) = recorder();
        let pads = FakePads::gamepad();
        let j = Joystick::start(Box::new(pads.clone()), sender, |_| {});
        let mut no_range = rover();
        no_range.axes[0].range = None;
        j.set_config(Some(no_range)).unwrap();
        j.start_with(T, OutputKind::RcOverride, rover()).unwrap();
        assert!(j.is_on());
        pads.set(PAD, full_throttle());
        // The release goes out in full before stop_and_release returns.
        j.stop_and_release(StopReason::User, "disconnected");
        let releases = sent.lock().unwrap().iter().filter(|(_, o)| channels(o) == [0; 8]).count();
        assert_eq!(releases, RELEASE_SENDS as usize);
    }
}
