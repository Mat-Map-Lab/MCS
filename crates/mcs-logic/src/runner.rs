//! Runs logic functions beside the link: a thread evaluates them [`RATE`] times a second (and at
//! once when a button is pressed or the functions change), each against the vehicle it watches
//! (the one selected in the UI unless it names one; see `model::VehicleTarget`), and carries out
//! their actions. The UI is told what to show (HUD texts, messages,
//! questions, sounds) through [`LogicEvent`]s and answers through [`Logic`]'s methods; it is
//! never needed for the functions to keep running, except to answer a question and to supply the
//! planned mission for "write the mission".

use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;
use serde::{Deserialize, Serialize};

use crate::catalog::{self, Context, MESSAGE_WINDOW_MS};
use crate::engine::{ConditionLive, Engine, HudText, Run, Vehicles};
use crate::model::{Action, ActionKind, ControlType, LogicControl, LogicRule};
use crate::store;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mission::{self, Mission, MissionKind};
use mcs_vehicle::modes;
use mcs_vehicle::params;
use mcs_vehicle::vehicle::VehicleState;

/// Evaluations per second (the UI engine managed ~4-10).
pub const RATE: u32 = 20;
/// A question not answered in this long is "don't send".
pub const ASK_TIMEOUT: Duration = Duration::from_secs(20);
/// How long "write the mission" waits for the UI's planned mission.
pub const PLAN_TIMEOUT: Duration = Duration::from_secs(5);
/// Live condition values alone are sent to the UI at most this often.
const LIVE_EVERY: Duration = Duration::from_millis(200);

/// How long a button's command waits for the vehicle's answer (COMMAND_ACK).
pub const ACK_TIMEOUT: Duration = Duration::from_millis(1500);
/// MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN.
const REBOOT: f64 = 246.0;

/// What became of one of a button's / switch's own actions.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    /// The action in words ("change mode to Loiter").
    pub what: String,
    pub ok: bool,
    /// "accepted", "sent", "done", or why not: "denied", "failed", "no answer", "no vehicle
    /// connected"…
    pub detail: String,
}

/// A question waiting for the user: Send / Don't send.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: u64,
    /// Who asks: a logic function or a plugin.
    pub from: AskFrom,
    /// The function's (or plugin's) name.
    pub rule: String,
    /// What it wants to do ("set servo 9 to 1900 µs").
    pub what: String,
    /// Seconds until it counts as "don't send" (when this was sent).
    pub seconds_left: u32,
}

/// Who is asking to send a vehicle command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AskFrom {
    Function,
    Plugin,
}

/// A vehicle action asked for from outside the functions (a plugin): see [`Logic::request`].
pub struct Request {
    /// Who asks (shown in the question and the Messages tab).
    pub from: String,
    pub action: Action,
    /// The vehicle; None = the one selected in the UI, else the first.
    pub sysid: Option<u8>,
    /// Ask the user first (arm / disarm always ask, reading never does).
    pub ask: bool,
    /// Ask the user first while the vehicle is armed, even when `ask` is false.
    pub ask_when_armed: bool,
    /// For "write the mission": this mission instead of the PLAN screen's.
    pub mission: Option<Mission>,
}

/// What became of a [`Request`], and the mission it read (`readMission`).
pub type RequestDone = Box<dyn FnOnce(ActionOutcome, Option<Mission>) + Send>;

/// Everything the UI shows of the running functions.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogicState {
    /// Which functions are active, by id.
    pub active: BTreeMap<String, bool>,
    /// Switch positions, by control id.
    pub switches: BTreeMap<String, bool>,
    /// Buttons being pressed now.
    pub pressed: Vec<String>,
    /// Live condition values: function id → condition id → value.
    pub live: BTreeMap<String, BTreeMap<String, ConditionLive>>,
    /// Texts on the HUD, in list order.
    pub hud: Vec<HudText>,
    /// Open questions, oldest first.
    pub asks: Vec<Ask>,
    /// The vehicle each function watches now (function id → system id). A function missing here
    /// doesn't apply: no vehicle of its kind is connected (or no vehicle at all, and it names one).
    pub watching: BTreeMap<String, u8>,
}

/// What the UI needs on start (and after a reload).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogicSnapshot {
    pub rules: Vec<LogicRule>,
    pub controls: Vec<LogicControl>,
    pub state: LogicState,
    /// The functions' file exists (false: nothing saved yet, so the UI may migrate its own).
    pub stored: bool,
}

/// Messages to the UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LogicEvent {
    /// The state changed (sent when it does; live values alone at most 5 times a second).
    State(LogicState),
    /// A line for the Messages tab (MAV_SEVERITY: 2 alert, 3 error, 4 warning, 6 info); `popup`:
    /// also a toast.
    Message {
        text: String,
        severity: u8,
        popup: bool,
    },
    Say {
        text: String,
    },
    Sound {
        sound: String,
    },
    /// Switch to this screen (if it still exists).
    Screen {
        screen: String,
    },
    /// A new question (also listed in the state).
    Ask(Ask),
    AskClosed {
        id: u64,
    },
    /// "Write the mission" needs the planned mission: answer with [`Logic::plan_reply`].
    NeedPlan {
        request: u64,
    },
    /// A function read the vehicle's mission: the vehicle's mission now; `plan`: show it in PLAN
    /// too (not when a plugin read it).
    MissionRead {
        sysid: u8,
        mission: Mission,
        plan: bool,
    },
    /// The vehicle now has this mission; `plan`: it was PLAN's (a plugin's isn't).
    MissionWritten {
        sysid: u8,
        mission: Mission,
        plan: bool,
    },
    /// A function changed a parameter: the vehicle now has this value.
    ParamWritten {
        sysid: u8,
        name: String,
        value: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SwitchState {
    On,
    Off,
    Toggle,
}

pub struct LogicOptions {
    /// The functions' file; None = not saved (tests).
    pub store: Option<PathBuf>,
    /// Shared with the app's own mission transfers: one at a time.
    pub mission_busy: Arc<AtomicBool>,
}

struct PendingAsk {
    ask: Ask,
    deadline: Instant,
    rule_name: String,
    action: Action,
    sysid: u8,
    /// A plugin's request (None: a function's action).
    request: Option<(RequestDone, Option<Mission>)>,
}

struct St {
    engine: Engine,
    loaded: bool,
    stored: bool,
    selected: Option<u8>,
    asks: Vec<PendingAsk>,
    next_id: u64,
    plan_waiters: BTreeMap<u64, mpsc::Sender<Option<Mission>>>,
    /// Last state sent, and when.
    sent: Option<(LogicState, Instant)>,
    wake: bool,
    stop: bool,
    panicked: bool,
    /// Don't evaluate the functions while a telemetry log plays (the user's choice, DATA >
    /// Log Playback; on by default).
    hold_in_playback: bool,
    /// Held now (a log plays and `hold_in_playback`).
    held: bool,
}

struct Inner {
    hub: Arc<Hub>,
    ui: Box<dyn Fn(LogicEvent) + Send + Sync>,
    opts: LogicOptions,
    st: Mutex<St>,
    cv: Condvar,
}

/// The running logic functions. Dropping it stops the thread.
pub struct Logic {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

fn message(text: String, severity: u8) -> LogicEvent {
    LogicEvent::Message { text, severity, popup: false }
}

impl Logic {
    pub fn start(hub: Arc<Hub>, opts: LogicOptions, ui: impl Fn(LogicEvent) + Send + Sync + 'static) -> Self {
        let inner = Arc::new(Inner {
            hub,
            ui: Box::new(ui),
            opts,
            st: Mutex::new(St {
                engine: Engine::default(),
                loaded: false,
                stored: false,
                selected: None,
                asks: Vec::new(),
                next_id: 1,
                plan_waiters: BTreeMap::new(),
                sent: None,
                wake: false,
                stop: false,
                panicked: false,
                hold_in_playback: true,
                held: false,
            }),
            cv: Condvar::new(),
        });
        // A page has no threads: the functions can be edited there, not run.
        if cfg!(target_arch = "wasm32") {
            return Self { inner, thread: None };
        }
        let i = inner.clone();
        let thread = std::thread::Builder::new()
            .name("logic".into())
            .spawn(move || i.run())
            .map_err(|e| (inner.ui)(message(format!("Logic functions don't run, no thread for them: {e}"), 3)))
            .ok();
        Self { inner, thread }
    }

    pub fn snapshot(&self) -> LogicSnapshot {
        let mut st = self.inner.lock();
        self.inner.ensure_loaded(&mut st);
        LogicSnapshot {
            rules: st.engine.rules().to_vec(),
            controls: st.engine.controls().to_vec(),
            state: state_of(&st, Instant::now()),
            stored: st.stored,
        }
    }

    /// Replace the functions (and save them).
    pub fn set_rules(&self, rules: Vec<LogicRule>) -> Result<(), String> {
        let mut st = self.inner.lock();
        self.inner.ensure_loaded(&mut st);
        st.engine.set_rules(rules);
        let saved = self.inner.save(&mut st);
        self.inner.wake(&mut st);
        saved
    }

    /// Replace the buttons / switches (and save them).
    pub fn set_controls(&self, controls: Vec<LogicControl>) -> Result<(), String> {
        let mut st = self.inner.lock();
        self.inner.ensure_loaded(&mut st);
        st.engine.set_controls(controls);
        let saved = self.inner.save(&mut st);
        self.inner.wake(&mut st);
        saved
    }

    /// The user pressed a button: logic functions see it, and its own actions run (blocks until
    /// the vehicle answered each one: call it off the UI thread).
    pub fn press(&self, id: &str) -> Vec<ActionOutcome> {
        let control = {
            let mut st = self.inner.lock();
            if st.engine.press(id, Instant::now()) {
                self.inner.wake(&mut st);
            }
            st.engine.controls().iter().find(|c| c.id == id && c.kind == ControlType::Button).cloned()
        };
        control.map(|c| self.inner.run_control(&c, &c.actions)).unwrap_or_default()
    }

    /// The user turned a switch: logic functions see it, and its "on" / "off" actions run when it
    /// changed (blocks like [`Logic::press`]). With `revert_on_refusal`, a failed action puts it
    /// back where it was (the other list doesn't run).
    pub fn set_switch(&self, id: &str, state: SwitchState) -> Vec<ActionOutcome> {
        let s = match state {
            SwitchState::On => "on",
            SwitchState::Off => "off",
            SwitchState::Toggle => "toggle",
        };
        let (now_on, control) = {
            let mut st = self.inner.lock();
            let changed = st.engine.set_switch(id, s);
            if changed {
                self.inner.wake(&mut st);
            }
            let on = st.engine.switches().get(id).copied().unwrap_or(false);
            (changed.then_some(on), st.engine.controls().iter().find(|c| c.id == id).cloned())
        };
        let (Some(on), Some(c)) = (now_on, control) else { return Vec::new() };
        let outcomes = self.inner.run_control(&c, if on { &c.actions } else { &c.off_actions });
        if c.revert_on_refusal && outcomes.iter().any(|o| !o.ok) {
            let mut st = self.inner.lock();
            if st.engine.set_switch(id, if on { "off" } else { "on" }) {
                self.inner.wake(&mut st);
            }
            drop(st);
            (self.inner.ui)(message(
                format!("Switch \"{}\": back {} (the vehicle refused)", c.name, if on { "off" } else { "on" }),
                4,
            ));
        }
        outcomes
    }

    /// The vehicle the functions watch (the one selected in the UI); None = the first one.
    pub fn select_vehicle(&self, sysid: Option<u8>) {
        let mut st = self.inner.lock();
        if st.selected != sysid {
            st.selected = sysid;
            self.inner.wake(&mut st);
        }
    }

    /// The user answered a question.
    pub fn answer(&self, id: u64, send: bool) {
        self.inner.close_ask(id, if send { Answer::Send } else { Answer::DontSend });
    }

    /// The window that showed the questions failed: none of them is answered in the next one.
    pub fn drop_asks(&self) {
        let open: Vec<u64> = self.inner.lock().asks.iter().map(|a| a.ask.id).collect();
        for id in open {
            self.inner.close_ask(id, Answer::Gone);
        }
    }

    /// A vehicle action from outside the functions (a plugin's): asks the user first when
    /// `request.ask` (or always, for arm / disarm), then sends it and waits for the vehicle's answer
    /// on a thread of its own. Returns at once; `done` gets the outcome (also logged on the
    /// Messages tab). Only vehicle actions are taken.
    pub fn request(&self, request: Request, done: impl FnOnce(ActionOutcome, Option<Mission>) + Send + 'static) {
        self.inner.request(request, Box::new(done));
    }

    /// Pause the functions while a telemetry log plays (true, the default) or let them run on
    /// the recorded telemetry (false). Buttons and switches pressed by the user still work.
    pub fn set_hold_in_playback(&self, hold: bool) {
        let mut st = self.inner.lock();
        if st.hold_in_playback != hold {
            st.hold_in_playback = hold;
            self.inner.wake(&mut st);
        }
    }

    /// The UI's answer to [`LogicEvent::NeedPlan`]: the planned mission.
    pub fn plan_reply(&self, request: u64, mission: Option<Mission>) {
        if let Some(tx) = self.inner.lock().plan_waiters.remove(&request) {
            let _ = tx.send(mission);
        }
    }
}

impl Drop for Logic {
    fn drop(&mut self) {
        {
            let mut st = self.inner.lock();
            st.stop = true;
            self.inner.cv.notify_all();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(PartialEq)]
enum Answer {
    Send,
    DontSend,
    TimedOut,
    /// The window with the question failed.
    Gone,
}

fn state_of(st: &St, now: Instant) -> LogicState {
    LogicState {
        active: st.engine.active().clone(),
        switches: st.engine.switches().clone(),
        pressed: st.engine.pressed().cloned().collect(),
        live: st.engine.live().clone(),
        hud: st.engine.hud_texts(),
        watching: st.engine.watching().iter().filter_map(|(k, v)| v.map(|v| (k.clone(), v))).collect(),
        asks: st
            .asks
            .iter()
            .map(|a| Ask {
                seconds_left: a.deadline.saturating_duration_since(now).as_secs_f64().ceil() as u32,
                ..a.ask.clone()
            })
            .collect(),
    }
}

impl Inner {
    /// The state lock; a panic elsewhere never leaves it unusable.
    fn lock(&self) -> MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wake(&self, st: &mut St) {
        st.wake = true;
        self.cv.notify_all();
    }

    fn ensure_loaded(&self, st: &mut St) {
        if st.loaded {
            return;
        }
        st.loaded = true;
        let Some(path) = &self.opts.store else { return };
        match store::load(path) {
            Ok(Some(s)) => {
                st.stored = true;
                st.engine.set_controls(s.controls);
                st.engine.set_rules(s.rules);
                for what in s.skipped {
                    (self.ui)(message(format!("Logic functions: skipped (not understood): {what}"), 4));
                }
            }
            Ok(None) => {}
            Err(e) => {
                // Keep the unreadable file for the user; start empty.
                let keep = path.with_extension("json.unreadable");
                let _ = std::fs::rename(path, &keep);
                (self.ui)(message(
                    format!("Logic functions could not be read ({e}); the file was kept as {}", keep.display()),
                    3,
                ));
            }
        }
    }

    fn save(&self, st: &mut St) -> Result<(), String> {
        let Some(path) = &self.opts.store else { return Ok(()) };
        store::save(path, st.engine.rules(), st.engine.controls())?;
        st.stored = true;
        Ok(())
    }

    fn run(self: Arc<Self>) {
        self.ensure_loaded(&mut self.lock());
        let period = Duration::from_secs(1) / RATE;
        loop {
            {
                let st = self.lock();
                let (mut st, _) = self
                    .cv
                    .wait_timeout_while(st, period, |s| !s.wake && !s.stop)
                    .unwrap_or_else(|e| e.into_inner());
                if st.stop {
                    return;
                }
                st.wake = false;
            }
            self.evaluate();
        }
    }

    /// What the conditions look at: every vehicle, and the selected one.
    fn vehicles(&self, selected: Option<u8>) -> Vehicles {
        let contexts = self
            .hub
            .vehicle_ids()
            .into_iter()
            .filter_map(|s| self.hub.vehicle_snapshot(s))
            .map(|v| Context {
                mission_command: self.hub.mission_command(v.sysid, v.current_wp),
                armed_for_sec: v.armed_for().map(|d| d.as_secs_f64()),
                messages: self.hub.recent_texts(v.sysid, Duration::from_millis(MESSAGE_WINDOW_MS)),
                v: Some(v),
            })
            .collect();
        Vehicles {
            contexts,
            selected,
            none: Context::default(),
        }
    }

    fn evaluate(self: &Arc<Self>) {
        // Before our own lock: the Hub's lock is never taken while holding it.
        let playing = self.hub.playback().is_some();
        let (selected, held, changed) = {
            let mut st = self.lock();
            let held = playing && st.hold_in_playback;
            let changed = std::mem::replace(&mut st.held, held) != held;
            (st.selected, held, changed)
        };
        if changed {
            let text = if held {
                "Logic functions paused while a telemetry log plays"
            } else {
                "Logic functions running again"
            };
            (self.ui)(message(text.into(), 6));
        }
        if held {
            // Nothing evaluated, so nothing new is asked or done; open questions still expire.
            let now = Instant::now();
            let timed_out: Vec<u64> = self.lock().asks.iter().filter(|a| a.deadline <= now).map(|a| a.ask.id).collect();
            for id in timed_out {
                self.close_ask(id, Answer::TimedOut);
            }
            self.send_state(now);
            return;
        }
        let vs = self.vehicles(selected);
        let now = Instant::now();
        let (runs, controls, timed_out) = {
            let mut st = self.lock();
            let runs = match std::panic::catch_unwind(AssertUnwindSafe(|| st.engine.step_vehicles(&vs, now))) {
                Ok(r) => {
                    st.panicked = false;
                    r
                }
                Err(_) => {
                    if !std::mem::replace(&mut st.panicked, true) {
                        (self.ui)(message(
                            "Logic functions: internal error while evaluating (see the System Log panel); retrying".into(),
                            3,
                        ));
                    }
                    Vec::new()
                }
            };
            let timed_out: Vec<u64> = st.asks.iter().filter(|a| a.deadline <= now).map(|a| a.ask.id).collect();
            (runs, st.engine.controls().to_vec(), timed_out)
        };
        for id in timed_out {
            self.close_ask(id, Answer::TimedOut);
        }
        for run in runs {
            let v = run.sysid.and_then(|s| vs.get(s)).and_then(|c| c.v.as_ref());
            let r = std::panic::catch_unwind(AssertUnwindSafe(|| self.carry_out(run, &controls, v)));
            if r.is_err() {
                (self.ui)(message(
                    "Logic functions: internal error running an action (see the System Log panel)".into(),
                    3,
                ));
            }
        }
        self.send_state(now);
    }

    fn send_state(&self, now: Instant) {
        let mut st = self.lock();
        let state = state_of(&st, now);
        let due = match &st.sent {
            None => true,
            Some((last, at)) => {
                let shape = |s: &LogicState| {
                    (
                        s.active.clone(),
                        s.switches.clone(),
                        s.pressed.clone(),
                        s.hud.clone(),
                        s.asks.iter().map(|a| a.id).collect::<Vec<_>>(),
                        s.watching.clone(),
                    )
                };
                if shape(last) != shape(&state) {
                    true
                } else {
                    last.live != state.live && now.duration_since(*at) >= LIVE_EVERY
                }
            }
        };
        if due {
            st.sent = Some((state.clone(), now));
            drop(st);
            (self.ui)(LogicEvent::State(state));
        }
    }

    fn carry_out(self: &Arc<Self>, run: Run, controls: &[LogicControl], v: Option<&VehicleState>) {
        match run.action.kind {
            ActionKind::HudText | ActionKind::SetSwitch => {} // while active / done by the engine
            _ if self.ui_action(&run.action) => {}
            _ => self.vehicle_action(run.clone(), controls, v),
        }
    }

    /// Messages, speech, sounds and screens: done by the UI. False for any other action.
    fn ui_action(&self, a: &Action) -> bool {
        match a.kind {
            ActionKind::Message => {
                let severity = match a.text("level").as_str() {
                    "alert" => 2,
                    "warning" => 4,
                    _ => 6,
                };
                (self.ui)(LogicEvent::Message {
                    text: a.text("text"),
                    severity,
                    popup: a.flag("popup"),
                });
            }
            ActionKind::Say => (self.ui)(LogicEvent::Say { text: a.text("text") }),
            ActionKind::Sound => (self.ui)(LogicEvent::Sound { sound: a.text("sound") }),
            ActionKind::Screen => (self.ui)(LogicEvent::Screen { screen: a.text("screen") }),
            _ => return false,
        }
        true
    }

    /// The vehicle a button commands: the one selected in the UI, else the first one.
    fn control_vehicle(&self) -> Option<VehicleState> {
        let selected = self.lock().selected;
        let ids = self.hub.vehicle_ids();
        let sysid = selected.filter(|s| ids.contains(s)).or_else(|| ids.first().copied())?;
        self.hub.vehicle_snapshot(sysid)
    }

    /// A button's / switch's own actions, in order, each waiting for the vehicle's answer; every
    /// outcome also goes to the Messages tab.
    fn run_control(&self, c: &LogicControl, actions: &[Action]) -> Vec<ActionOutcome> {
        let controls = self.lock().engine.controls().to_vec();
        let v = actions
            .iter()
            .any(|a| catalog::action(a.kind).vehicle)
            .then(|| self.control_vehicle())
            .flatten();
        let kind = if c.kind == ControlType::Button { "Button" } else { "Switch" };
        actions
            .iter()
            .map(|a| {
                let what = catalog::describe(a, &controls);
                let r = std::panic::catch_unwind(AssertUnwindSafe(|| self.run_control_action(a, v.as_ref())))
                    .unwrap_or_else(|_| Err("internal error (see the System Log panel)".into()));
                let (ok, detail) = match r {
                    Ok(d) => (true, d),
                    Err(e) => (false, e),
                };
                (self.ui)(message(format!("{kind} \"{}\": {what}: {detail}", c.name), if ok { 6 } else { 4 }));
                ActionOutcome { what, ok, detail }
            })
            .collect()
    }

    fn run_control_action(&self, a: &Action, v: Option<&VehicleState>) -> Result<String, String> {
        match a.kind {
            ActionKind::HudText => Err("HUD texts are for logic functions".into()),
            ActionKind::SetSwitch => {
                let mut st = self.lock();
                if st.engine.set_switch(&a.text("control"), &a.text("state")) {
                    self.wake(&mut st);
                }
                Ok("done".into())
            }
            _ if self.ui_action(a) => Ok("done".into()),
            _ => {
                let v = v.filter(|v| v.connected).ok_or("no vehicle connected")?;
                let r = self.execute(a, v.sysid, true);
                // ArduPilot refuses to reboot while armed (as Mission Planner, MCS doesn't stop it
                // from asking): say why.
                match r {
                    Err(e) if v.armed && a.kind == ActionKind::Command && a.number("command") == REBOOT && e != "no answer" => {
                        Err(format!("{e} (the autopilot refuses to reboot while armed)"))
                    }
                    r => r,
                }
            }
        }
    }

    fn vehicle_action(self: &Arc<Self>, run: Run, controls: &[LogicControl], v: Option<&VehicleState>) {
        let what = catalog::describe(&run.action, controls);
        let Some(v) = v.filter(|v| v.connected) else {
            (self.ui)(message(format!("Logic \"{}\": not sent (no vehicle connected): {what}", run.rule_name), 4));
            return;
        };
        if !catalog::asks_first(run.confirm, run.action.kind) {
            self.send(run.rule_name, run.action, v.sysid, what);
            return;
        }
        let ask = {
            let mut st = self.lock();
            st.engine.begin_ask(&run.action.id);
            let id = st.next_id;
            st.next_id += 1;
            let ask = Ask {
                id,
                from: AskFrom::Function,
                rule: run.rule_name.clone(),
                what: what.clone(),
                seconds_left: ASK_TIMEOUT.as_secs() as u32,
            };
            st.asks.push(PendingAsk {
                ask: ask.clone(),
                deadline: Instant::now() + ASK_TIMEOUT,
                rule_name: run.rule_name,
                action: run.action,
                sysid: v.sysid,
                request: None,
            });
            ask
        };
        (self.ui)(LogicEvent::Ask(ask));
    }

    fn close_ask(self: &Arc<Self>, id: u64, answer: Answer) {
        let pending = {
            let mut st = self.lock();
            let Some(i) = st.asks.iter().position(|a| a.ask.id == id) else { return };
            let p = st.asks.remove(i);
            if p.request.is_none() {
                st.engine.end_ask(&p.action.id, Instant::now()); // the repeat guard counts from the answer
                self.wake(&mut st);
            }
            p
        };
        (self.ui)(LogicEvent::AskClosed { id });
        let what = pending.ask.what.clone();
        if let Some((done, mission)) = pending.request {
            match answer {
                Answer::Send => self.send_request(pending.rule_name, pending.action, pending.sysid, what, mission, done),
                Answer::DontSend | Answer::TimedOut | Answer::Gone => {
                    let detail = match answer {
                        Answer::TimedOut => "not sent (no answer)",
                        Answer::Gone => "not sent (the MCS window failed)",
                        _ => "not sent (the user said no)",
                    };
                    (self.ui)(message(format!("Plugin \"{}\": {detail}: {what}", pending.rule_name), 4));
                    done(
                        ActionOutcome {
                            what,
                            ok: false,
                            detail: detail.into(),
                        },
                        None,
                    );
                }
            }
            return;
        }
        match answer {
            Answer::Send => self.send(pending.rule_name, pending.action, pending.sysid, what),
            Answer::DontSend | Answer::TimedOut | Answer::Gone => {
                let why = match answer {
                    Answer::TimedOut => " (no answer)",
                    Answer::Gone => " (the MCS window failed)",
                    _ => "",
                };
                (self.ui)(message(format!("Logic \"{}\": not sent{why}: {what}", pending.rule_name), 4));
            }
        }
    }

    /// Send on a thread of its own (a command may wait for the vehicle), and log the outcome.
    fn send(self: &Arc<Self>, rule_name: String, action: Action, sysid: u8, what: String) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(AssertUnwindSafe(|| me.execute(&action, sysid, false)))
                .unwrap_or_else(|_| Err("internal error (see the System Log panel)".into()));
            match r {
                Ok(_) => (me.ui)(message(format!("Logic \"{rule_name}\": sent: {what}"), 6)),
                Err(e) => (me.ui)(message(format!("Logic \"{rule_name}\": {what} failed: {e}"), 3)),
            }
        });
    }

    /// Do a vehicle action. `ack`: wait for the vehicle's COMMAND_ACK (a button press) rather
    /// than only send (a logic function). Ok = what happened ("accepted", "sent", "done").
    fn execute(&self, a: &Action, sysid: u8, ack: bool) -> Result<String, String> {
        self.execute_full(a, sysid, ack, None).map(|(done, _)| done)
    }

    /// [`Self::execute`], for a function (`request` None) or a plugin's request (`Some(mission)`:
    /// the mission it gives "write the mission", if any; PLAN is left alone). Also returns the
    /// mission read.
    fn execute_full(&self, a: &Action, sysid: u8, ack: bool, request: Option<Option<&Mission>>) -> Result<(String, Option<Mission>), String> {
        let hub = &self.hub;
        let plan = request.is_none();
        let int = |k: &str| a.number(k).round();
        let command = |(cmd, p): (MavCmd, [f32; 7])| {
            if ack {
                hub.command_long_ack(sysid, cmd, p, ACK_TIMEOUT)
            } else {
                hub.command_long(sysid, cmd, p).map(|()| "sent".into())
            }
        };
        let mut read = None;
        let done = match a.kind {
            ActionKind::SetMode => {
                let name = a.text("mode");
                let fw = hub.firmware_of(sysid);
                let mode = modes::modes(fw)
                    .iter()
                    .find(|m| m.name.eq_ignore_ascii_case(&name))
                    .ok_or_else(|| format!("this vehicle has no mode \"{name}\""))?;
                command(hub.mode_command(sysid, mode.number))
            }
            ActionKind::Rtl => command(hub.rtl_command(sysid)),
            // Answered by MISSION_CURRENT (no COMMAND_ACK).
            ActionKind::GotoWp => hub.set_mission_current(sysid, int("seq").clamp(0.0, 65535.0) as u16).map(|()| "sent".into()),
            ActionKind::Command => {
                let p = ["p1", "p2", "p3", "p4", "p5", "p6", "p7"].map(|k| a.number(k) as f32);
                command((Hub::command_of(int("command").clamp(0.0, 65535.0) as u16)?, p))
            }
            ActionKind::SetServo => command((MavCmd::MAV_CMD_DO_SET_SERVO, [int("servo") as f32, int("pwm") as f32, 0., 0., 0., 0., 0.])),
            ActionKind::SetRelay => {
                let on = if a.text("state") == "on" { 1.0 } else { 0.0 };
                command((MavCmd::MAV_CMD_DO_SET_RELAY, [int("relay") as f32, on, 0., 0., 0., 0., 0.]))
            }
            ActionKind::SetParam => {
                let name = a.text("name").trim().to_uppercase();
                let value = a.number("value");
                let link = hub.link_id();
                let (_, ptype) = params::read_one(hub, sysid, &name)?;
                let got = params::set(hub, link, sysid, None, &name, value, ptype)?;
                (self.ui)(LogicEvent::ParamWritten {
                    sysid,
                    name: name.clone(),
                    value: got,
                });
                if (got - value).abs() > 1e-4 * value.abs().max(1.0) {
                    return Err(format!("the vehicle kept {name} = {}", catalog::number_text(got)));
                }
                Ok("set".into())
            }
            ActionKind::Arm => command(hub.arm_command(sysid, true, false)),
            ActionKind::Disarm => command(hub.arm_command(sysid, false, false)),
            ActionKind::ReadMission => {
                let m = self.transfer(|| mission::download(hub, sysid, MissionKind::Mission, &|_, _| {}))?;
                (self.ui)(LogicEvent::MissionRead {
                    sysid,
                    mission: m.clone(),
                    plan,
                });
                read = Some(m);
                Ok("read".into())
            }
            ActionKind::WriteMission => {
                let m = match request {
                    Some(Some(m)) => m.clone(),
                    _ => self.planned_mission()?,
                };
                // An empty mission would erase the vehicle's: never from a function or a plugin.
                if m.items.is_empty() {
                    return Err(if plan { "the planned mission is empty" } else { "the mission is empty" }.into());
                }
                self.transfer(|| mission::upload(hub, sysid, MissionKind::Mission, &m, &|_, _| {}))?;
                (self.ui)(LogicEvent::MissionWritten { sysid, mission: m, plan });
                Ok("written".into())
            }
            ActionKind::HudText | ActionKind::Message | ActionKind::Say | ActionKind::Sound | ActionKind::SetSwitch | ActionKind::Screen => Ok("done".into()),
        };
        done.map(|d| (d, read))
    }

    /// A plugin's request (`Logic::request`).
    fn request(self: &Arc<Self>, r: Request, done: RequestDone) {
        let controls = self.lock().engine.controls().to_vec();
        let what = match (&r.mission, r.action.kind) {
            (Some(m), ActionKind::WriteMission) => format!("write a mission of {} items to the vehicle", m.items.len()),
            _ => catalog::describe(&r.action, &controls),
        };
        let refuse = |done: RequestDone, detail: String| {
            (self.ui)(message(format!("Plugin \"{}\": not sent ({detail}): {what}", r.from), 4));
            done(
                ActionOutcome {
                    what: what.clone(),
                    ok: false,
                    detail,
                },
                None,
            );
        };
        if !catalog::action(r.action.kind).vehicle {
            return refuse(done, "not a vehicle command".into());
        }
        let ids = self.hub.vehicle_ids();
        let sysid = match r.sysid {
            Some(s) if ids.contains(&s) => Some(s),
            Some(s) => return refuse(done, format!("no vehicle {s}")),
            None => {
                let selected = self.lock().selected;
                selected.filter(|s| ids.contains(s)).or_else(|| ids.first().copied())
            }
        };
        let Some(v) = sysid.and_then(|s| self.hub.vehicle_snapshot(s)).filter(|v| v.connected) else {
            return refuse(done, "no vehicle connected".into());
        };
        if !catalog::asks_first(r.ask || (r.ask_when_armed && v.armed), r.action.kind) {
            return self.send_request(r.from, r.action, v.sysid, what, r.mission, done);
        }
        let ask = {
            let mut st = self.lock();
            let id = st.next_id;
            st.next_id += 1;
            let ask = Ask {
                id,
                from: AskFrom::Plugin,
                rule: r.from.clone(),
                what: what.clone(),
                seconds_left: ASK_TIMEOUT.as_secs() as u32,
            };
            st.asks.push(PendingAsk {
                ask: ask.clone(),
                deadline: Instant::now() + ASK_TIMEOUT,
                rule_name: r.from,
                action: r.action,
                sysid: v.sysid,
                request: Some((done, r.mission)),
            });
            ask
        };
        (self.ui)(LogicEvent::Ask(ask));
    }

    /// Send a plugin's request on a thread of its own, waiting for the vehicle's answer.
    fn send_request(self: &Arc<Self>, from: String, action: Action, sysid: u8, what: String, mission: Option<Mission>, done: RequestDone) {
        let me = self.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(AssertUnwindSafe(|| me.execute_full(&action, sysid, true, Some(mission.as_ref()))))
                .unwrap_or_else(|_| Err("internal error (see the System Log panel)".into()));
            let (outcome, read) = match r {
                Ok((detail, read)) => (
                    ActionOutcome {
                        what: what.clone(),
                        ok: true,
                        detail,
                    },
                    read,
                ),
                Err(detail) => (
                    ActionOutcome {
                        what: what.clone(),
                        ok: false,
                        detail,
                    },
                    None,
                ),
            };
            let severity = if outcome.ok { 6 } else { 4 };
            (me.ui)(message(format!("Plugin \"{from}\": {what}: {}", outcome.detail), severity));
            done(outcome, read);
        });
    }

    /// One mission transfer at a time, shared with the PLAN screen's.
    fn transfer<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        if self.opts.mission_busy.swap(true, Ordering::SeqCst) {
            return Err("another mission transfer is in progress".into());
        }
        let r = f();
        self.opts.mission_busy.store(false, Ordering::SeqCst);
        r
    }

    /// Ask the UI for the planned mission.
    fn planned_mission(&self) -> Result<Mission, String> {
        let (tx, rx) = mpsc::channel();
        let request = {
            let mut st = self.lock();
            let id = st.next_id;
            st.next_id += 1;
            st.plan_waiters.insert(id, tx);
            id
        };
        (self.ui)(LogicEvent::NeedPlan { request });
        let got = rx.recv_timeout(PLAN_TIMEOUT);
        self.lock().plan_waiters.remove(&request);
        match got {
            Ok(Some(m)) => Ok(m),
            Ok(None) => Err("the planned mission is empty".into()),
            Err(_) => Err("MCS's planner did not answer (is the main window open?)".into()),
        }
    }
}
