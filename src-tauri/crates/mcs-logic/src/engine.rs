//! Evaluates logic functions: which are active, and which one-off actions to run now. Pure (no
//! I/O, the clock is passed in), so every rule of behaviour is unit tested here; `runner` feeds
//! it telemetry and carries out what it decides.
//!
//! Safety rules kept from the first (UI) engine:
//! - a function becomes active when its conditions have held for its hold time; it runs its
//!   "start" actions once then, its "end" actions once when it stops (not when it is disabled or
//!   deleted: that just stops it);
//! - a one-off action doesn't repeat within [`REPEAT`] ([`VEHICLE_REPEAT`] for vehicle commands,
//!   counted from the answer when it asked), nor while its question is open; a button press is a
//!   deliberate act, so a function started by one skips that guard;
//! - "function X is active" sees X's state from this evaluation: chains settle in one step,
//!   whatever the order of the list;
//! - each function watches one vehicle ([`VehicleTarget`], [`VehicleKind`]). One whose kind of
//!   vehicle isn't connected doesn't apply: it stops without its "end" actions, as if disabled.
//!   When the vehicle it watches changes to another one (the user selects another), it takes that
//!   vehicle's state without running actions: nobody touched the function.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::catalogue::{self, Context, InputType};
use crate::model::{Action, ActionKind, Condition, ControlType, LogicControl, LogicRule, Match, Op, Scalar, VehicleKind, VehicleTarget, When};

/// One-off actions don't repeat within this (a value hovering at a threshold).
pub const REPEAT: Duration = Duration::from_secs(5);
/// Vehicle commands don't repeat within this.
pub const VEHICLE_REPEAT: Duration = Duration::from_secs(30);
/// A button counts as pressed for this long.
pub const BUTTON: Duration = Duration::from_millis(400);

/// A condition's live value, for the editor's ✓ / ✗.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ConditionLive {
    pub ok: bool,
    /// What the input reads now; null = unknown.
    pub value: Option<Scalar>,
}

/// An action to carry out now (its repeat guard has passed).
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub rule_id: String,
    pub rule_name: String,
    /// The function asks before vehicle commands (`LogicRule::confirm`).
    pub confirm: bool,
    pub action: Action,
    /// The vehicle the function watches (its commands go there); None = no vehicle connected.
    pub sysid: Option<u8>,
}

/// What the functions look at in one step: every connected vehicle, and the one selected in MCS.
#[derive(Debug, Clone, Default)]
pub struct Vehicles {
    /// One per vehicle (`v` set), by system id.
    pub contexts: Vec<Context>,
    pub selected: Option<u8>,
    /// For functions with no vehicle to watch (buttons, switches still work).
    pub none: Context,
}

impl Vehicles {
    /// Just this one (selected).
    pub fn one(ctx: Context) -> Self {
        let selected = ctx.v.as_ref().map(|v| v.sysid);
        if selected.is_none() {
            return Vehicles { none: ctx, ..Default::default() };
        }
        Vehicles { contexts: vec![ctx], selected, none: Context::default() }
    }

    pub fn get(&self, sysid: u8) -> Option<&Context> {
        self.contexts.iter().find(|c| c.v.as_ref().is_some_and(|v| v.sysid == sysid))
    }

    /// The context a function evaluates against; None = it doesn't apply now (no vehicle of its kind).
    pub fn resolve(&self, target: VehicleTarget, kind: VehicleKind) -> Option<&Context> {
        let fits = |c: &&Context| c.v.as_ref().is_some_and(|v| kind.fits(v.vehicle_class));
        let found = match target {
            VehicleTarget::Sysid { sysid } => self.get(sysid).filter(fits),
            VehicleTarget::Selected => self
                .selected
                .and_then(|s| self.get(s))
                .filter(fits)
                .or_else(|| self.contexts.iter().find(fits)),
        };
        // With no vehicle at all, a function for any vehicle still runs (on its buttons, switches).
        found.or((kind == VehicleKind::Any).then_some(&self.none))
    }
}

#[derive(Debug, Default)]
pub struct Engine {
    /// Shared, so an evaluation pass holds them without copying.
    rules: Arc<Vec<LogicRule>>,
    rule_ids: HashSet<String>,
    controls: Vec<LogicControl>,
    /// Switch positions; not saved (every switch starts off).
    switches: BTreeMap<String, bool>,
    /// Buttons being pressed, until when.
    pressed: BTreeMap<String, Instant>,
    active: BTreeMap<String, bool>,
    true_since: HashMap<String, Instant>,
    /// Functions whose current activation came from a button press.
    started_by_button: BTreeSet<String>,
    last_run: HashMap<String, Instant>,
    /// Actions whose question (Send / Don't send) is open.
    asking: BTreeSet<String>,
    live: BTreeMap<String, BTreeMap<String, ConditionLive>>,
    /// The vehicle each function watched at the last step (None: no vehicle); missing = it
    /// didn't apply.
    watching: BTreeMap<String, Option<u8>>,
}

impl Engine {
    pub fn rules(&self) -> &[LogicRule] {
        &self.rules
    }
    pub fn controls(&self) -> &[LogicControl] {
        &self.controls
    }

    /// Replace the functions. Deleted ones stop without their "end" actions.
    pub fn set_rules(&mut self, rules: Vec<LogicRule>) {
        let ids: BTreeSet<&str> = rules.iter().map(|r| r.id.as_str()).collect();
        self.active.retain(|k, _| ids.contains(k.as_str()));
        self.true_since.retain(|k, _| ids.contains(k.as_str()));
        self.started_by_button.retain(|k| ids.contains(k.as_str()));
        self.live.retain(|k, _| ids.contains(k.as_str()));
        self.watching.retain(|k, _| ids.contains(k.as_str()));
        self.rule_ids = rules.iter().map(|r| r.id.clone()).collect();
        self.rules = Arc::new(rules);
    }

    pub fn set_controls(&mut self, controls: Vec<LogicControl>) {
        let ids: BTreeSet<&str> = controls.iter().map(|c| c.id.as_str()).collect();
        self.switches.retain(|k, _| ids.contains(k.as_str()));
        self.pressed.retain(|k, _| ids.contains(k.as_str()));
        self.controls = controls;
    }

    /// Set a switch ("on" / "off" / "toggle"); false when nothing changed.
    pub fn set_switch(&mut self, id: &str, state: &str) -> bool {
        if !self.controls.iter().any(|c| c.id == id && c.kind == ControlType::Switch) {
            return false;
        }
        let cur = self.switches.get(id).copied().unwrap_or(false);
        let on = if state == "toggle" { !cur } else { state == "on" };
        if on == cur {
            return false;
        }
        self.switches.insert(id.to_string(), on);
        true
    }

    pub fn press(&mut self, id: &str, now: Instant) -> bool {
        if !self.controls.iter().any(|c| c.id == id && c.kind == ControlType::Button) {
            return false;
        }
        self.pressed.insert(id.to_string(), now + BUTTON);
        true
    }

    pub fn switches(&self) -> &BTreeMap<String, bool> {
        &self.switches
    }
    pub fn pressed(&self) -> impl Iterator<Item = &String> {
        self.pressed.keys()
    }
    pub fn active(&self) -> &BTreeMap<String, bool> {
        &self.active
    }
    pub fn is_active(&self, id: &str) -> bool {
        self.active.get(id).copied().unwrap_or(false)
    }
    /// Live condition values of every function (rule id → condition id → value).
    pub fn live(&self) -> &BTreeMap<String, BTreeMap<String, ConditionLive>> {
        &self.live
    }

    /// The vehicle each function watches now (rule id → system id; None = no vehicle connected).
    /// A function missing here doesn't apply (no vehicle of its kind).
    pub fn watching(&self) -> &BTreeMap<String, Option<u8>> {
        &self.watching
    }

    /// A question about `action_id` is open: no repeat meanwhile.
    pub fn begin_ask(&mut self, action_id: &str) {
        self.asking.insert(action_id.to_string());
    }
    /// The question was answered (or timed out): the repeat guard counts from now.
    pub fn end_ask(&mut self, action_id: &str, now: Instant) {
        self.asking.remove(action_id);
        self.last_run.insert(action_id.to_string(), now);
    }

    fn control_on(&self, id: &str) -> bool {
        self.switches.get(id).copied().unwrap_or(false) || self.pressed.contains_key(id)
    }

    fn pressed_by_button(&self, rule: &LogicRule) -> bool {
        rule.conditions.iter().any(|c| c.input.strip_prefix("ctrl:").is_some_and(|id| self.pressed.contains_key(id)))
    }

    /// [`Engine::step_vehicles`] with one vehicle (or none).
    pub fn step(&mut self, ctx: &Context, now: Instant) -> Vec<Run> {
        self.step_vehicles(&Vehicles::one(ctx.clone()), now)
    }

    /// Evaluate every function against its vehicle at `now`; returns the one-off actions to carry
    /// out, in order. Switches set by actions take effect within the same step.
    pub fn step_vehicles(&mut self, vs: &Vehicles, now: Instant) -> Vec<Run> {
        self.pressed.retain(|_, until| *until > now);
        let mut runs = Vec::new();
        // A function changes state at most once per step (an "A is not B" / "B is A" loop
        // can't spin); every other change settles in further passes.
        let mut changed: BTreeSet<String> = BTreeSet::new();
        // Functions now watching another vehicle than at the last step: they take its state in
        // this step without running actions (so do functions that depend on them, in later passes).
        let mut switched: BTreeSet<String> = BTreeSet::new();
        let rules = self.rules.clone();
        for rule in rules.iter() {
            match vs.resolve(rule.vehicle, rule.vehicle_kind) {
                Some(ctx) => {
                    let sysid = ctx.v.as_ref().map(|v| v.sysid);
                    if let (Some(Some(was)), Some(now_id)) = (self.watching.get(&rule.id), sysid) {
                        if *was != now_id {
                            switched.insert(rule.id.clone());
                        }
                    }
                    if self.watching.get(&rule.id) != Some(&sysid) {
                        self.watching.insert(rule.id.clone(), sysid);
                    }
                }
                None => {
                    self.watching.remove(&rule.id);
                }
            }
        }
        let mut quiet: BTreeSet<String> = BTreeSet::new();
        for _ in 0..=self.rules.len() {
            if !self.pass(vs, now, &switched, &mut quiet, &mut changed, &mut runs) {
                break;
            }
        }
        runs
    }

    /// One pass over the list; true if a function changed state.
    fn pass(&mut self, vs: &Vehicles, now: Instant, switched: &BTreeSet<String>, quiet: &mut BTreeSet<String>, changed: &mut BTreeSet<String>, runs: &mut Vec<Run>) -> bool {
        let mut any = false;
        let rules = self.rules.clone();
        for rule in rules.iter() {
            let resolved = vs.resolve(rule.vehicle, rule.vehicle_kind);
            let applies = resolved.is_some();
            let ctx = resolved.unwrap_or(&vs.none);
            let sysid = resolved.and_then(|c| c.v.as_ref()).map(|v| v.sysid);
            let own_switch = switched.contains(&rule.id);
            let (met, live) = self.conditions_met(rule, ctx);
            self.live.insert(rule.id.clone(), live);
            if changed.contains(&rule.id) {
                continue;
            }
            let on = rule.enabled && applies;
            let mut active = false;
            if on && met {
                if own_switch {
                    self.true_since.insert(rule.id.clone(), now);
                    active = true;
                } else {
                    let since = *self.true_since.entry(rule.id.clone()).or_insert(now);
                    active = now.duration_since(since).as_secs_f64() >= rule.hold_sec.max(0.0);
                }
            } else {
                self.true_since.remove(&rule.id);
            }
            let was = self.is_active(&rule.id);
            if active == was {
                continue;
            }
            any = true;
            changed.insert(rule.id.clone());
            self.active.insert(rule.id.clone(), active);
            let follows_quiet = rule.conditions.iter().any(|c| c.input.strip_prefix("rule:").is_some_and(|id| quiet.contains(id)));
            if own_switch || follows_quiet {
                quiet.insert(rule.id.clone());
                self.started_by_button.remove(&rule.id);
                continue;
            }
            if active {
                let by_button = self.pressed_by_button(rule);
                self.run_actions(rule, When::Start, by_button, sysid, now, runs);
                if by_button {
                    self.started_by_button.insert(rule.id.clone());
                } else {
                    self.started_by_button.remove(&rule.id);
                }
            } else if on {
                let by_button = self.started_by_button.contains(&rule.id);
                self.run_actions(rule, When::End, by_button, sysid, now, runs);
            }
        }
        any
    }

    /// Are the rule's conditions met (ignoring hold time)? No conditions = never.
    fn conditions_met(&self, rule: &LogicRule, ctx: &Context) -> (bool, BTreeMap<String, ConditionLive>) {
        let mut live = BTreeMap::new();
        let mut oks = Vec::with_capacity(rule.conditions.len());
        for c in &rule.conditions {
            let l = self.eval(c, ctx);
            oks.push(l.ok);
            live.insert(c.id.clone(), l);
        }
        let met = !oks.is_empty() && if rule.match_ == Match::All { oks.iter().all(|&x| x) } else { oks.iter().any(|&x| x) };
        (met, live)
    }

    fn eval(&self, c: &Condition, ctx: &Context) -> ConditionLive {
        let (kind, value) = if let Some(id) = c.input.strip_prefix("rule:") {
            if !self.rule_ids.contains(id) {
                return ConditionLive { ok: false, value: None };
            }
            (InputType::Bool, Some(Scalar::Bool(self.is_active(id))))
        } else if let Some(id) = c.input.strip_prefix("ctrl:") {
            if !self.controls.iter().any(|x| x.id == id) {
                return ConditionLive { ok: false, value: None };
            }
            (InputType::Bool, Some(Scalar::Bool(self.control_on(id))))
        } else {
            match (catalogue::input(&c.input), catalogue::input_value(&c.input, c.arg.as_deref(), ctx)) {
                (Some(def), Some(value)) => (def.kind, value),
                _ => return ConditionLive { ok: false, value: None },
            }
        };
        let Some(value) = value else { return ConditionLive { ok: false, value: None } };
        ConditionLive { ok: compare(c.op, kind, &value, &c.values), value: Some(value) }
    }

    fn run_actions(&mut self, rule: &LogicRule, when: When, by_button: bool, sysid: Option<u8>, now: Instant, runs: &mut Vec<Run>) {
        for a in &rule.actions {
            let def = catalogue::action(a.kind);
            if def.while_active || a.when != when || self.asking.contains(&a.id) {
                continue;
            }
            let guard = if def.vehicle { VEHICLE_REPEAT } else { REPEAT };
            if !by_button && self.last_run.get(&a.id).is_some_and(|t| now.duration_since(*t) < guard) {
                continue;
            }
            self.last_run.insert(a.id.clone(), now);
            if a.kind == ActionKind::SetSwitch {
                // MCS's own state: done here, so the change is seen in this step.
                let state = a.text("state");
                let state = if state == "off" || state == "toggle" { state } else { "on".into() };
                self.set_switch(&a.text("control"), &state);
            }
            runs.push(Run { rule_id: rule.id.clone(), rule_name: rule.name.clone(), confirm: rule.confirm, action: a.clone(), sysid });
        }
    }

    /// Texts the active functions put on the HUD, in list order: (text, colour, large).
    pub fn hud_texts(&self) -> Vec<HudText> {
        let mut out = Vec::new();
        for r in self.rules.iter().filter(|r| self.is_active(&r.id)) {
            for a in r.actions.iter().filter(|a| a.kind == ActionKind::HudText) {
                let text = a.text("text");
                if text.trim().is_empty() {
                    continue;
                }
                out.push(HudText { text, color: a.text("color"), large: a.text("size") == "large" });
            }
        }
        out
    }
}

/// A text an active function shows on the HUD.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct HudText {
    pub text: String,
    /// A HUD colour name (catalogue::HUD_COLORS); the UI picks the CSS colour.
    pub color: String,
    pub large: bool,
}

/// Same value, as the UI compared them: text without case, else as numbers.
fn same(a: &Scalar, b: &Scalar) -> bool {
    if matches!(a, Scalar::Text(_)) || matches!(b, Scalar::Text(_)) {
        a.text().to_lowercase() == b.text().to_lowercase()
    } else {
        a.number() == b.number()
    }
}

fn norm(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Is `value` (what the input reads) `op` `values`?
pub fn compare(op: Op, kind: InputType, value: &Scalar, values: &[Scalar]) -> bool {
    let x = value.number();
    let v0 = || values.first().map(Scalar::number).unwrap_or(f64::NAN);
    match op {
        Op::Contains => {
            // Any of the phrases (ignoring case and repeated spaces) in any recent message.
            let text = norm(&value.text());
            values.iter().any(|p| {
                let p = norm(&p.text());
                !p.is_empty() && text.contains(&p)
            })
        }
        Op::Is if kind == InputType::Bool => {
            let want = values.first().cloned().unwrap_or(Scalar::Bool(true));
            *value == want
        }
        Op::Is => values.iter().any(|v| same(value, v)),
        Op::IsNot => !values.iter().any(|v| same(value, v)),
        Op::AtLeast | Op::Ge => x >= v0(),
        Op::Below | Op::Lt => x < v0(),
        Op::Gt => x > v0(),
        Op::Le => x <= v0(),
        Op::Between => {
            let a = v0();
            let b = values.get(1).map(Scalar::number).unwrap_or(f64::NAN);
            // (an unset bound never matches, as NaN in the UI's Math.min)
            !a.is_nan() && !b.is_nan() && x >= a.min(b) && x <= a.max(b)
        }
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
