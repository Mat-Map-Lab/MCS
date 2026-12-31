//! The joystick beside the window (src/joystick/joystick.ts and src-tauri/src/joystick.rs).
//!
//! `mcs_joystick` reads the game controllers, sends the sticks and releases them on a thread of
//! its own. Two more here, so that nothing waits for a frame and no frame waits for the link:
//! `joystick-control` owns it (setup, on, off, closing), `joystick-buttons` says what happened and
//! carries out device buttons. The window reads and sets [`Model`], held only for moments.

use mcs_ui::i18n::Msg;
use mcs_ui::shown::Shown;
use mcs_ui::{msg, tr};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use mcs_joystick::mapping::{JoystickConfig, JoystickPreset, Output};
use mcs_joystick::pad::{PadInfo, PadSource, device_name};
use mcs_joystick::runner::{Joystick as Runner, JoystickEvent, JoystickSnapshot, StopReason, Target};
use mcs_logic::model::LogicControl;
use mcs_logic::runner::{Logic, SwitchState};
use mcs_vehicle::calibration::SetupCommand;
use mcs_vehicle::hub::{Hub, Subscription};
use mcs_vehicle::link::gcs_sysid;
use mcs_vehicle::mavlink::dialects::ardupilotmega::MavMessage;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::params;
use mcs_vehicle::vehicle::VehicleState;

use super::buttons::{Action, Key, Known, Presses, Run, Said, Step, action_for, disarmed_only};
use super::checks::{Level, vehicle_checks};
use super::setups::{Setups, mode_channel_param, output_for, params_needed, preset_of, profile_label, range_params, with_ranges};
use mcs_pages::Commands;
use mcs_pages::messages::Inbox;
use mcs_ui::toast::{self, Severity as Kind};

/// How often the panel's live values are read while it is shown.
const WATCH: Duration = Duration::from_millis(100);
/// The panel was drawn this long ago at most: it is shown.
const SHOWN: Duration = Duration::from_millis(1500);
/// How often RC ranges the vehicle didn't answer for are asked again while the panel is shown.
const RANGE_RETRY: Duration = Duration::from_secs(5);
/// A link that takes no more must not hold up the window closing.
const EXIT_WAIT: Duration = Duration::from_millis(900);

/// What the joystick works with (tests: fakes).
pub struct Parts {
    pub pads: Box<dyn PadSource>,
    pub setups: Setups,
    pub save: fn(&Setups),
    /// In the user's language, and in English.
    pub speak: fn(&str, &str),
}

/// The vehicle selected in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selected {
    pub link: u64,
    pub sysid: u8,
    pub compid: u8,
    pub firmware: Firmware,
    pub connected: bool,
}

impl Selected {
    /// Whose parameters are known.
    fn who(&self) -> Who {
        (self.link, self.sysid, self.compid)
    }
}

type Who = (u64, u8, u8);

/// A question a device button asks in the window.
#[derive(Clone)]
pub struct Ask {
    pub sysid: u8,
    pub action: Action,
    /// [`Model::offs`] when it was asked.
    offs: u64,
}

#[derive(Default)]
struct Model {
    selected: Option<Selected>,
    setups: Setups,
    devices: Vec<PadInfo>,
    /// The selected vehicle's, as last heard.
    params: HashMap<String, f64>,
    active: Option<u8>,
    stopped: Option<(StopReason, String)>,
    /// How many times it turned off: what a button press started before is dropped.
    offs: u64,
    /// Being turned on: this start.
    starting: Option<u64>,
    starts: u64,
    closing: bool,
    snapshot: Option<Arc<JoystickSnapshot>>,
    controls: Arc<Vec<LogicControl>>,
    drawn: Option<Instant>,
    /// Parameters are being read for the panel.
    reading: bool,
    /// What the panel asked for, of whom, and when.
    asked: Option<(Selected, Vec<String>, Instant)>,
    ask: Option<Ask>,
}

impl Model {
    fn setup(&self, p: JoystickPreset) -> JoystickConfig {
        self.setups.get(p, &self.devices)
    }

    fn param(&self, name: &str) -> Option<f64> {
        self.params.get(name).copied()
    }

    /// The selected vehicle's setup with its ranges: what the runner has to have.
    fn config(&self) -> Option<JoystickConfig> {
        let p = preset_of(self.selected?.firmware)?;
        Some(with_ranges(&self.setup(p), |n| self.param(n)))
    }

    fn unread(&self, names: &[String]) -> Vec<String> {
        names
            .iter()
            .filter(|n| !self.params.contains_key(*n) && !self.other_name_known(n))
            .cloned()
            .collect()
    }

    /// The GCS id has two names, one per firmware version: with one known the other isn't there.
    fn other_name_known(&self, name: &str) -> bool {
        match name {
            "SYSID_MYGCS" => self.params.contains_key("MAV_GCS_SYSID"),
            "MAV_GCS_SYSID" | "MAV_GCS_SYSID_HI" => self.params.contains_key("SYSID_MYGCS"),
            _ => false,
        }
    }

    fn is_shown(&self) -> bool {
        self.drawn.is_some_and(|t| t.elapsed() < SHOWN)
    }
}

/// What the panel draws, as of one frame.
pub struct View {
    pub selected: Option<Selected>,
    pub devices: Vec<PadInfo>,
    pub active: Option<u8>,
    pub starting: bool,
    pub stopped: Option<(StopReason, String)>,
    pub snapshot: Option<Arc<JoystickSnapshot>>,
    pub controls: Arc<Vec<LogicControl>>,
    pub setup: JoystickConfig,
    pub saved: bool,
    /// The selected profile, and all there are (names as kept: `setups::profile_label` shows them).
    pub profile: String,
    pub profiles: Vec<String>,
    pub params: HashMap<String, f64>,
}

enum Order {
    /// Something changed: the setup may have to go to the runner.
    Look,
    /// Only the panel's live values.
    Watch,
    Start {
        id: u64,
        sysid: u8,
        preset: JoystickPreset,
        setup: JoystickConfig,
    },
    Stop,
    Quit(Sender<()>),
}

enum News {
    /// `offs` when it happened.
    Event(u64, JoystickEvent),
    Answer(Ask),
    Quit,
}

struct Inner {
    model: Mutex<Model>,
    /// Weak: the Hub keeps the joystick's closing hook, and must still end when the app does.
    hub: Weak<Hub>,
    logic: Weak<Logic>,
    inbox: Inbox,
    shown: Shown,
    orders: Sender<Order>,
    news: Sender<News>,
    save: fn(&Setups),
    speak: fn(&str, &str),
    commands: AtomicU64,
}

/// The joystick from anywhere in the window (its panel, an Actions tile).
#[derive(Clone)]
pub struct Handle(Arc<Inner>);

pub fn stop_text(r: StopReason) -> Msg {
    match r {
        StopReason::User => msg!("turned off"),
        StopReason::Button => msg!("turned off by a joystick button"),
        StopReason::PadLost => msg!("the game controller was unplugged"),
        StopReason::SendFailed => msg!("the vehicle link was lost"),
        StopReason::ConfigChanged => msg!("the setup changed"),
        StopReason::OtherVehicle => msg!("another vehicle was selected"),
        StopReason::Fault => msg!("MCS's joystick loop failed"),
    }
}

fn no_joystick_for(fw: Firmware) -> String {
    tr!("MCS can't drive {firmware} with a joystick yet", firmware = format!("{:?}", fw))
}

/// Names whose values are kept when they pass by (read, set or listed by anyone).
fn is_wanted(name: &str) -> bool {
    const OTHERS: [&str; 7] = [
        "MAV_GCS_SYSID",
        "MAV_GCS_SYSID_HI",
        "SYSID_MYGCS",
        "FLTMODE_CH",
        "MODE_CH",
        "FS_PILOT_INPUT",
        "FS_PILOT_TIMEOUT",
    ];
    name.starts_with("RC") || OTHERS.contains(&name)
}

impl Handle {
    pub fn start(c: &Commands, logic: &Arc<Logic>, parts: Parts, shown: Shown) -> (Self, Subscription) {
        let (orders, order_rx) = channel();
        let (news, news_rx) = channel();
        let me = Self(Arc::new(Inner {
            model: Mutex::new(Model {
                setups: parts.setups,
                ..Model::default()
            }),
            hub: Arc::downgrade(&c.hub),
            logic: Arc::downgrade(logic),
            inbox: c.inbox.clone(),
            shown,
            orders,
            news,
            save: parts.save,
            speak: parts.speak,
            commands: AtomicU64::new(0),
        }));
        let to = me.0.hub.clone();
        let send = move |t: Target, out: &Output, release: bool| {
            let hub = to.upgrade().ok_or("MCS is closing")?;
            match *out {
                Output::Rc { channels } => hub.rc_override(t.link, t.sysid, channels, release),
                Output::Manual { x, y, z, r, buttons } => hub.manual_control(t.link, t.sysid, [x, y, z, r], buttons, release),
            }
        };
        let hears = me.clone();
        let runner = Runner::start(parts.pads, Arc::new(send), move |e| hears.heard(e));
        // Whatever closes the link releases the sticks first, while the link still works.
        let h = runner.handle();
        c.hub
            .on_link_closing(move || h.stop_and_release(StopReason::User, "the link it was on was closed in MCS"));
        let (control, buttons) = (me.clone(), me.clone());
        let params = me.hear_params(&c.hub);
        if !mcs_platform::DESKTOP {
            return (me, params);
        }
        // Not started: the runner is dropped, which leaves the joystick off.
        let spawned = [
            std::thread::Builder::new()
                .name("joystick-control".into())
                .spawn(move || control.control(runner, &order_rx)),
            std::thread::Builder::new()
                .name("joystick-buttons".into())
                .spawn(move || buttons.buttons(&news_rx)),
        ];
        for e in spawned.into_iter().filter_map(Result::err) {
            log::error!("the joystick can't be used, a thread could not start: {e}");
        }
        (me, params)
    }

    fn lock(&self) -> MutexGuard<'_, Model> {
        self.0.model.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn order(&self, o: Order) {
        let _ = self.0.orders.send(o);
    }

    // ---- For the window ----

    /// The vehicle the sticks go to (None: off).
    pub fn driving(&self) -> Option<u8> {
        self.lock().active
    }

    pub fn is_on(&self) -> bool {
        self.driving().is_some()
    }

    /// Why it last turned off, if not by the user.
    pub fn last_stop(&self) -> Option<&'static str> {
        self.lock().stopped.as_ref().filter(|s| s.0 != StopReason::User).map(|s| stop_text(s.0).tr())
    }

    /// Why it can't be turned on now, as the panel says it (known while the panel is shown).
    pub fn blocked(&self) -> Option<String> {
        match &self.lock().snapshot {
            Some(s) => s.blocked.clone(),
            None => Some(tr!("the game controllers aren't read yet").into()),
        }
    }

    /// Whether MCS can drive this vehicle with a joystick.
    pub fn can_drive(v: &VehicleState) -> bool {
        v.connected && preset_of(v.firmware).is_some()
    }

    /// Turn it on for the vehicle the user confirmed for: reads what it needs, checks, and says
    /// in a toast why not when it refuses.
    pub fn turn_on(&self, sysid: u8) {
        if let Err(e) = self.begin(sysid) {
            self.not_on(&e);
        }
    }

    /// Never asks, always works.
    pub fn turn_off(&self) {
        self.lock().starting = None;
        self.order(Order::Stop);
    }

    pub fn select(&self, now: Option<Selected>) {
        let mut m = self.lock();
        if m.selected == now {
            return;
        }
        if m.selected.map(|s| s.who()) != now.map(|s| s.who()) {
            m.params.clear();
        }
        m.selected = now;
        drop(m);
        self.order(Order::Look);
    }

    pub fn view(&self, p: JoystickPreset) -> View {
        let mut m = self.lock();
        let was_shown = m.is_shown();
        m.drawn = Some(Instant::now());
        let v = View {
            selected: m.selected,
            devices: m.devices.clone(),
            active: m.active,
            starting: m.starting.is_some(),
            stopped: m.stopped.clone(),
            snapshot: m.snapshot.clone(),
            controls: m.controls.clone(),
            setup: m.setup(p),
            saved: m.setups.saved(p).is_some(),
            profile: m.setups.profile(p),
            profiles: m.setups.profiles(p),
            params: m.params.clone(),
        };
        drop(m);
        if !was_shown {
            self.order(Order::Look);
        }
        v
    }

    /// Other setups than it started with.
    pub fn reload(&self, setups: Setups) {
        self.lock().setups = setups;
        self.order(Order::Look);
    }

    /// Change the setup of a kind of vehicle (None: back to MCS's default).
    pub fn set_setup(&self, p: JoystickPreset, c: Option<&JoystickConfig>) {
        self.change(|all| match c {
            Some(c) => all.set(p, c),
            None => all.reset(p),
        });
    }

    /// Change the setups, such as which profile is selected.
    pub fn change<T>(&self, how: impl FnOnce(&mut Setups) -> T) -> T {
        let mut m = self.lock();
        let out = how(&mut m.setups);
        (self.0.save)(&m.setups);
        drop(m);
        self.order(Order::Look);
        out
    }

    /// The profile it is turned on with for this kind of vehicle, as shown (None: there is only one).
    pub fn profile_shown(&self, p: JoystickPreset) -> Option<String> {
        let m = self.lock();
        (m.setups.profiles(p).len() > 1).then(|| profile_label(&m.setups.profile(p)).to_string())
    }

    /// The panel is shown for the selected vehicle: read the parameters it shows, by name. The RC
    /// ranges are asked for again while any is missing; the others may not exist on this
    /// firmware, so they are asked for once.
    pub fn read_for_panel(&self) {
        let mut m = self.lock();
        let Some(s) = m.selected.filter(|s| s.connected) else { return };
        let Some(p) = preset_of(s.firmware) else { return };
        if m.reading {
            return;
        }
        let setup = m.setup(p);
        let needed = params_needed(p, &setup);
        let names = match &m.asked {
            Some((of, what, at)) if of.who() == s.who() && *what == needed => {
                if at.elapsed() < RANGE_RETRY {
                    return;
                }
                m.unread(&range_params(&setup))
            }
            _ => m.unread(&needed),
        };
        m.asked = Some((s, needed, Instant::now()));
        if names.is_empty() {
            return;
        }
        m.reading = true;
        drop(m);
        let me = self.clone();
        let spawned = mcs_platform::spawn("joystick-params", move || {
            me.read(s, &names);
            let mut m = me.lock();
            m.reading = false;
            if let Some(a) = &mut m.asked {
                a.2 = Instant::now();
            }
        });
        if spawned.is_err() {
            self.lock().reading = false;
        }
    }

    /// The question a device button asks, to draw it.
    pub fn ask(&self) -> Option<Ask> {
        self.lock().ask.clone()
    }

    pub fn answer(&self, yes: bool) {
        let ask = self.lock().ask.take();
        if let Some(a) = ask.filter(|_| yes) {
            let _ = self.0.news.send(News::Answer(a));
        }
    }

    /// The window closes: let go of the vehicle now, waiting a moment at most.
    pub fn stop(&self) {
        {
            let mut m = self.lock();
            if std::mem::replace(&mut m.closing, true) {
                return;
            }
            m.starting = None;
        }
        let _ = self.0.news.send(News::Quit);
        let (done, wait) = channel();
        self.order(Order::Quit(done));
        // Disconnected: the thread is gone, and the runner with it, which released.
        if wait.recv_timeout(EXIT_WAIT) == Err(RecvTimeoutError::Timeout) {
            log::warn!("joystick: the release on exit didn't finish within {EXIT_WAIT:?}");
        }
    }

    // ---- Parameters ----

    /// Keep what the selected vehicle says of the parameters used here, whoever asked: a range
    /// changed elsewhere is never an old one here.
    fn hear_params(&self, hub: &Hub) -> Subscription {
        let inner = Arc::downgrade(&self.0);
        hub.subscribe(move |h, m| {
            if let MavMessage::PARAM_VALUE(p) = m
                && let Ok(name) = p.param_id.to_str()
                && is_wanted(name.trim_end_matches('\0'))
                && let Some(inner) = inner.upgrade()
            {
                // ArduPilot sends every value as a plain float.
                Handle(inner).note(
                    |s| (u32::from(s.sysid), s.compid) == (h.system_id, h.component_id),
                    name.trim_end_matches('\0'),
                    f64::from(p.param_value),
                );
            }
            false
        })
    }

    fn note(&self, of: impl Fn(&Selected) -> bool, name: &str, value: f64) {
        let mut m = self.lock();
        if m.selected.is_some_and(|s| of(&s)) && m.params.insert(name.into(), value) != Some(value) {
            drop(m);
            self.order(Order::Look);
        }
    }

    /// Read parameters one by one, by name (never the full list). One the vehicle doesn't have, or
    /// doesn't answer for, stays unknown.
    fn read(&self, s: Selected, names: &[String]) {
        for name in names {
            {
                let m = self.lock();
                if m.closing || m.selected.map(|n| n.who()) != Some(s.who()) {
                    return;
                }
                if m.unread(std::slice::from_ref(name)).is_empty() {
                    continue;
                }
            }
            let Some(hub) = self.0.hub.upgrade() else { return };
            if let Ok((value, _)) = params::read_one(&hub, s.sysid, name) {
                self.note(|n| n.who() == s.who(), name, value);
            }
        }
    }

    // ---- On and off ----

    fn not_on(&self, why: &str) {
        toast::say(&self.0.shown.ctx(), Kind::Bad, tr!("Joystick not turned on: {why}", why));
    }

    fn begin(&self, sysid: u8) -> Result<(), String> {
        let mut m = self.lock();
        if m.starting.is_some() || m.closing {
            return Ok(());
        }
        let s = m.selected.filter(|s| s.connected).ok_or(tr!("no vehicle connected"))?;
        if s.sysid != sysid {
            return Err(tr!("another vehicle is selected now: confirm again").into());
        }
        let preset = preset_of(s.firmware).ok_or_else(|| no_joystick_for(s.firmware))?;
        let setup = m.setup(preset);
        // Keep the devices it is turned on with: one plugged in later never changes the setup
        // while it is on.
        if m.setups.saved(preset).is_none() {
            m.setups.set(preset, &setup);
            (self.0.save)(&m.setups);
        }
        let names = m.unread(&params_needed(preset, &setup));
        m.starts += 1;
        let id = m.starts;
        m.starting = Some(id);
        drop(m);
        let me = self.clone();
        let spawned = mcs_platform::spawn("joystick-start", move || {
            // Whatever happens, the start is answered.
            let _ = catch_unwind(AssertUnwindSafe(|| me.read(s, &names)));
            me.order(Order::Start { id, sysid, preset, setup });
        });
        if let Err(e) = spawned {
            self.lock().starting = None;
            return Err(e.to_string());
        }
        Ok(())
    }

    /// Start with what was read; on the control thread, so no other setup slips in. The setup the
    /// runner has now, and the vehicle it drives.
    fn start_now(&self, runner: &Runner, sysid: u8, preset: JoystickPreset, setup: &JoystickConfig) -> Result<(JoystickConfig, Who), String> {
        let (s, config) = {
            let m = self.lock();
            // The reads took a while: the vehicle and the setup must still be the ones checked.
            let s = m.selected.filter(|s| s.connected && s.sysid == sysid && preset_of(s.firmware) == Some(preset));
            let s = s.ok_or(tr!("the vehicle changed while MCS read its parameters"))?;
            if m.setup(preset) != *setup {
                return Err(tr!("the setup changed while MCS read the parameters: try again").into());
            }
            // A mode channel not read can't be checked against the sticks: refused, not assumed clear.
            if let Some(p) = mode_channel_param(preset).filter(|p| m.param(p).is_none()) {
                return Err(tr!(
                    "the vehicle didn't send {modeParam} (its flight mode channel), so MCS can't check the sticks stay off it: try again",
                    modeParam = p
                ));
            }
            let checks = vehicle_checks(preset, setup, |n| m.param(n), gcs_sysid());
            if let Some(c) = checks.into_iter().find(|c| c.level == Level::Error) {
                return Err(c.text);
            }
            (s, with_ranges(setup, |n| m.param(n)))
        };
        let hub = self.0.hub.upgrade().ok_or(tr!("MCS is closing"))?;
        if hub.playback().is_some() {
            return Err(tr!("a telemetry log is playing: nothing can be sent").into());
        }
        let (_, firmware) = hub.vehicle_target(sysid)?;
        if preset_of(firmware) != Some(preset) {
            return Err(no_joystick_for(firmware));
        }
        // No link change in between: a start can't land on a link after its closing release.
        hub.with_steady_link(|link| {
            if link != s.link {
                return Err(tr!("the vehicle changed while MCS read its parameters").into());
            }
            runner.start_with(Target { link, sysid }, output_for(preset), config.clone())
        })?;
        Ok((config, s.who()))
    }

    /// The control thread. The runner is its own: when this ends, however it ends, the runner is
    /// dropped, which turns it off and releases the sticks.
    fn control(self, runner: Runner, orders: &Receiver<Order>) {
        let mut has: Option<Option<JoystickConfig>> = None;
        let mut drives: Option<Who> = None;
        loop {
            let shown = self.lock().is_shown();
            let order = if shown {
                match orders.recv_timeout(WATCH) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    o => o.unwrap_or(Order::Watch),
                }
            } else {
                let Ok(o) = orders.recv() else { return };
                o
            };
            if let Order::Quit(done) = order {
                runner.stop_and_release(StopReason::User, "MCS is closing");
                drop(runner);
                let _ = done.send(());
                return;
            }
            let asked = !matches!(order, Order::Watch);
            let done = catch_unwind(AssertUnwindSafe(|| {
                match order {
                    Order::Stop => runner.stop(StopReason::User, "turned off in MCS"),
                    Order::Start { id, sysid, preset, setup } => {
                        let wanted = {
                            let mut m = self.lock();
                            let mine = m.starting == Some(id);
                            if mine {
                                m.starting = None;
                            }
                            mine && !m.closing
                        };
                        // Not wanted: turned off meanwhile.
                        if wanted {
                            match self.start_now(&runner, sysid, preset, &setup) {
                                Ok((c, who)) => (has, drives) = (Some(Some(c)), Some(who)),
                                Err(e) => self.not_on(&e),
                            }
                        }
                    }
                    Order::Look | Order::Watch | Order::Quit(_) => {}
                }
                // After a start too: an edit made meanwhile turns it off.
                let (now, selected) = {
                    let m = self.lock();
                    (m.config(), m.selected.map(|s| s.who()))
                };
                // The setup alone doesn't tell: two subs have the very same one (no ranges in it).
                if drives.is_some() && selected.is_some() && selected != drives {
                    drives = None;
                    runner.stop(StopReason::OtherVehicle, "another vehicle was selected while the joystick was on");
                }
                if has.as_ref() != Some(&now) {
                    has = Some(now.clone());
                    if let Err(e) = runner.set_config(now) {
                        self.0.inbox.say(4, format!("Joystick setup isn't valid: {e}"));
                    }
                }
                if self.lock().is_shown() {
                    self.look(&runner);
                }
                if asked {
                    self.0.shown.request_repaint();
                }
            }));
            if done.is_err() {
                runner.stop_and_release(StopReason::Fault, "MCS's joystick control failed (see the system log)");
            }
        }
    }

    /// The panel's live values.
    fn look(&self, runner: &Runner) {
        let snapshot = Arc::new(runner.snapshot());
        let controls = self.0.logic.upgrade().map(|l| l.snapshot().controls).unwrap_or_default();
        let mut m = self.lock();
        if m.snapshot.as_ref() != Some(&snapshot) || *m.controls != controls {
            m.snapshot = Some(snapshot);
            m.controls = Arc::new(controls);
            drop(m);
            self.0.shown.request_repaint();
        }
    }

    // ---- What happened, and device buttons ----

    /// From the runner, in order, on whichever thread it happened: only noted here, so that
    /// nothing holds up the sticks.
    fn heard(&self, e: JoystickEvent) {
        let mut m = self.lock();
        match &e {
            JoystickEvent::Started { sysid } => (m.active, m.stopped) = (Some(*sysid), None),
            JoystickEvent::Stopped { reason, detail, .. } => {
                m.offs += 1;
                (m.active, m.ask) = (None, None);
                m.stopped = Some((*reason, detail.clone()));
            }
            JoystickEvent::Devices { devices } => m.devices.clone_from(devices),
            JoystickEvent::Button { .. } => {}
        }
        let offs = m.offs;
        drop(m);
        if matches!(e, JoystickEvent::Devices { .. }) {
            self.order(Order::Look);
        }
        let _ = self.0.news.send(News::Event(offs, e));
    }

    fn buttons(self, news: &Receiver<News>) {
        let mut presses = Presses::default();
        // As of the last event taken: holds are only for the time it has been on since.
        let mut seen = 0;
        loop {
            let n = match presses.next() {
                Some(at) => match news.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    n => n.ok(),
                },
                None => match news.recv() {
                    Ok(n) => Some(n),
                    Err(_) => return,
                },
            };
            if let Some(News::Quit) = n {
                return;
            }
            let done = catch_unwind(AssertUnwindSafe(|| {
                match n {
                    Some(News::Event(offs, e)) => {
                        seen = offs;
                        self.tell(&mut presses, offs, e);
                    }
                    Some(News::Answer(a)) if a.offs == self.lock().offs => self.act(a.sysid, a.action),
                    _ => {}
                }
                while let Some(a) = presses.held(Instant::now()) {
                    let on = Some(self.lock()).filter(|m| m.offs == seen).and_then(|m| m.active);
                    if let Some(sysid) = on {
                        self.act(sysid, a);
                    }
                }
            }));
            if done.is_err() {
                presses.clear();
            }
            self.0.shown.request_repaint();
        }
    }

    fn tell(&self, presses: &mut Presses, offs: u64, e: JoystickEvent) {
        let say = |severity, text: String| self.0.inbox.say(severity, text);
        match e {
            JoystickEvent::Started { .. } => {
                let m = self.lock();
                let names: Vec<String> = m
                    .config()
                    .map(|c| c.devices().iter().map(|d| device_name(&m.devices, d)).collect())
                    .unwrap_or_default();
                drop(m);
                let verb = if names.len() > 1 { "drive" } else { "drives" };
                let devices = if names.is_empty() { "the game controller".into() } else { names.join(" + ") };
                say(5, format!("Joystick on: {devices} {verb} the vehicle"));
            }
            JoystickEvent::Stopped { reason, detail, .. } => {
                presses.clear();
                let why = stop_text(reason);
                if reason == StopReason::User {
                    say(5, format!("Joystick off: {}", why.english()));
                    return;
                }
                let more = if detail.is_empty() { String::new() } else { format!(" ({detail})") };
                say(4, format!("Joystick off: {}{more}", why.english()));
                let kind = if reason == StopReason::Button { Kind::Info } else { Kind::Bad };
                toast::say(&self.0.shown.ctx(), kind, tr!("Joystick off: {why}", why = why.tr()));
                let said = tr!("spoken alert" => "Joystick off, {why}", why = why.tr());
                (self.0.speak)(&said, &format!("Joystick off, {}", why.english()));
            }
            JoystickEvent::Devices { .. } => {}
            JoystickEvent::Button {
                device,
                button,
                name,
                pressed,
                item,
            } => self.button(presses, offs, (device, button), &name, pressed, &item),
        }
    }

    /// The vehicle the joystick drives, if it is on and that vehicle is the one selected.
    fn driven(&self) -> Option<VehicleState> {
        let sysid = {
            let m = self.lock();
            m.active.filter(|a| m.selected.is_some_and(|s| s.sysid == *a))?
        };
        self.0.hub.upgrade()?.vehicle_snapshot(sysid).filter(|v| v.connected)
    }

    fn refuse(&self, text: Said) {
        self.0.inbox.say(4, text.english);
        toast::say(&self.0.shown.ctx(), Kind::Bad, text.shown);
    }

    fn button(&self, presses: &mut Presses, offs: u64, key: Key, name: &str, pressed: bool, item: &str) {
        let info = |text| toast::say(&self.0.shown.ctx(), Kind::Info, text);
        if !pressed {
            if let Step::Tell(text) = presses.release(&key, name) {
                info(text);
            }
            return;
        }
        // Buttons command the vehicle the sticks drive, never another one selected meanwhile.
        let Some(v) = self.driven() else {
            let m = self.lock();
            let other = m.active.filter(|_| m.selected.is_some_and(|s| s.connected));
            drop(m);
            if let Some(active) = other {
                self.refuse(Said::new(
                    format!("{name}: not done, the joystick drives vehicle {active}, not the one selected"),
                    tr!("{name}: not done, the joystick drives vehicle {active}, not the one selected", name, active),
                ));
            }
            return;
        };
        let (Some(hub), Some(logic)) = (self.0.hub.upgrade(), self.0.logic.upgrade()) else {
            return;
        };
        let snapshot = item.starts_with("control:").then(|| logic.snapshot());
        let known = Known {
            controls: snapshot.as_ref().map_or(&[], |s| &s.controls),
            switch_on: &|id| snapshot.as_ref().is_some_and(|s| s.state.switches.get(id) == Some(&true)),
            mission_command: &|wp| hub.mission_command(v.sysid, wp),
            style: &mcs_ui::confirm_styles::of,
        };
        let step = match action_for(item, &v, &known) {
            Ok(a) => presses.press(key, name, item, a, v.armed, Instant::now()),
            Err(why) => Step::Refuse(Said::new(
                format!("{name}: not done, {}", why.english),
                tr!("{name}: not done, {a}", name, a = why.shown),
            )),
        };
        // Turned off since the press, even if on again: nothing is done.
        if self.lock().offs != offs {
            presses.clear();
            return;
        }
        match step {
            Step::Nothing => {}
            Step::Run(a) => self.act(v.sysid, a),
            Step::Tell(text) => info(text),
            Step::Refuse(text) => self.refuse(text),
            Step::Ask(action) => {
                let mut m = self.lock();
                if m.offs == offs && m.active == Some(v.sysid) {
                    m.ask = Some(Ask { sysid: v.sysid, action, offs });
                }
            }
        }
    }

    fn act(&self, sysid: u8, a: Action) {
        let Some(v) = self.driven().filter(|v| v.sysid == sysid) else {
            return self.refuse(Said::new(
                format!("{}: not done, the joystick is off or drives another vehicle now", a.label.english),
                tr!("{label}: not done, the joystick is off or drives another vehicle now", label = a.label.shown),
            ));
        };
        if v.armed && !a.allow_armed {
            return self.refuse(disarmed_only(&a.label));
        }
        let (Some(hub), Some(logic)) = (self.0.hub.upgrade(), self.0.logic.upgrade()) else {
            return;
        };
        let what = match &a.run {
            Run::Servos(true) => "Servos active (safety off)".into(),
            Run::Servos(false) => "Servos safed (safety on)".into(),
            Run::Mode(_) => format!("Set mode {}", a.label.english),
            _ => a.label.english.clone(),
        };
        let inbox = self.0.inbox.clone();
        // Some wait for the vehicle's answer: each on a thread of its own.
        let work = move || {
            let sent = match a.run {
                Run::Arm(on) => hub.arm(sysid, on, false),
                Run::Servos(live) => hub.command_by_number(sysid, 176, [128.0, if live { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0, 0.0, 0.0]),
                Run::Reboot => reboot(&hub, &v),
                Run::Rtl => hub.rtl(sysid),
                Run::Mode(n) => hub.set_mode(sysid, n),
                Run::SetCurrent(seq) => hub.set_mission_current(sysid, seq),
                Run::RestartMission => hub.restart_mission(sysid),
                // The engine says itself how it went.
                Run::Press(id) => return drop(logic.press(&id)),
                Run::Toggle(id) => return drop(logic.set_switch(&id, SwitchState::Toggle)),
            };
            match sent {
                Ok(()) => inbox.say(6, format!("Sent: {what}")),
                Err(e) => inbox.say(3, format!("{what} failed: {e}")),
            }
        };
        let n = self.0.commands.fetch_add(1, Ordering::Relaxed);
        if let Err(e) = mcs_platform::spawn(&format!("joystick-command-{n}"), work) {
            self.refuse(Said::new(format!("Not sent: {e}"), tr!("Not sent: {error}", error = e)));
        }
    }
}

/// Restart the autopilot, unless Copter's ESC calibration is set: that start would run the motors
/// at full throttle (src/vehicle/setupParams.ts). 0 and 9: not set.
fn reboot(hub: &Hub, v: &VehicleState) -> Result<(), String> {
    if v.firmware == Firmware::ArduCopter
        && let Ok((cal, _)) = params::read_one(hub, v.sysid, "ESC_CALIBRATION")
        && cal != 0.0
        && cal != 9.0
    {
        return Err("ESC calibration is set: this restart could run the motors at full throttle. Cancel it on VEHICLE > ESC Calibration first".into());
    }
    hub.setup_command(v.sysid, SetupCommand::Reboot).map(|_| ())
}
