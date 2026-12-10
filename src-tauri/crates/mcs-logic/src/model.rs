//! What a logic function is, as stored (`%LOCALAPPDATA%\MCS\logic.json`), edited by the UI
//! (SYSTEM > Logic Functions) and exported (`.json`, format "mcs-logic-functions"): a rule that
//! reads like a sentence, "When ALL / ANY of these are true: <conditions> → <actions>".
//!
//! Numbers are SI like everything else in MCS (the editor converts for display).

use std::collections::BTreeMap;

use mcs_vehicle::vehicle::VehicleClass;
use serde::{Deserialize, Serialize};

/// A value in a condition or an action parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum Scalar {
    Bool(bool),
    Number(f64),
    Text(String),
}

impl Scalar {
    /// As a number, the way the UI did it (JS `Number(x)`): true = 1, "" = 0, other text = NaN.
    pub fn number(&self) -> f64 {
        match self {
            Scalar::Bool(b) => f64::from(u8::from(*b)),
            Scalar::Number(n) => *n,
            Scalar::Text(s) => {
                let t = s.trim();
                if t.is_empty() { 0.0 } else { t.parse().unwrap_or(f64::NAN) }
            }
        }
    }

    /// As text, the way the UI did it (JS `String(x)`).
    pub fn text(&self) -> String {
        match self {
            Scalar::Bool(b) => b.to_string(),
            Scalar::Number(n) => js_number_text(*n),
            Scalar::Text(s) => s.clone(),
        }
    }
}

/// A number written as JS writes it (1, 1.5, not 1.0).
pub fn js_number_text(n: f64) -> String {
    if n.is_finite() && n == n.trunc() && n.abs() < 1e15 { format!("{}", n as i64) } else { n.to_string() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Match {
    #[default]
    All,
    Any,
}

/// How a condition compares. Choices: is / isNot (+ atLeast / below when ordered). Numbers:
/// gt / lt / ge / le / between. Booleans: is. Text: contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Is,
    IsNot,
    AtLeast,
    Below,
    Gt,
    Lt,
    Ge,
    Le,
    Between,
    Contains,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub id: String,
    /// An input id (catalog), "rule:<id>" (another function is active) or "ctrl:<id>" (a button
    /// is pressed / a switch is on).
    pub input: String,
    pub op: Op,
    /// Booleans: [true | false]. Choices: one or more values ("Auto or Guided"). Numbers: [x], or
    /// [low, high] for between, SI. Text: phrases, any of which matches.
    pub values: Vec<Scalar>,
    /// Inputs that need one more thing (`InputDef::arg`): "lat, lon" for a point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub arg: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum ControlType {
    /// True for a moment each time it is pressed.
    Button,
    /// Stays on / off; starts off every time MCS starts; actions can set it.
    Switch,
}

/// How the UI asks before a button / switch runs its own actions (the styles of LAYOUT >
/// Confirmations). Only asked when it has an action for the vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum PressConfirm {
    /// Click, then click again within 3 s.
    #[default]
    Double,
    /// Click, then press and hold for 3 s.
    Hold,
    /// A Confirm / Cancel window.
    Dialog,
    /// Runs on the first click.
    None,
}

/// A button or switch the user makes (SYSTEM > Buttons & Switches) and presses in the Logic
/// Controls panel or on the Actions tab. Pressing it runs its own actions (and logic functions
/// can watch it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LogicControl {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ControlType,
    /// A button: what pressing it does. A switch: what turning it on does. Run in order, at
    /// once (the UI confirmed first, in `confirm`'s style), only when the user operates it (not
    /// when a logic function sets a switch). `when` is not used.
    #[serde(default)]
    pub actions: Vec<Action>,
    /// A switch: what turning it off does.
    #[serde(default)]
    pub off_actions: Vec<Action>,
    #[serde(default)]
    pub confirm: PressConfirm,
    /// Hold time for `PressConfirm::Hold`, in ms (the UI keeps it within 0.5-10 s).
    #[serde(default = "default_hold_ms")]
    pub hold_ms: u32,
    /// A switch: when one of the actions for turning it on (off) fails (the vehicle refused, or
    /// didn't answer), it goes back off (on), without running the other list. The user's choice.
    #[serde(default)]
    pub revert_on_refusal: bool,
    /// "Allow while armed" (LAYOUT > Confirmations, the user's choice): when false, the UI won't
    /// press it while the vehicle is armed. Missing = true.
    #[serde(default = "yes")]
    pub allow_armed: bool,
    /// The button's color wherever it is pressed ("#rrggbb"); none = the usual button color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn default_hold_ms() -> u32 {
    3000
}

impl LogicControl {
    /// A control with no actions of its own.
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: ControlType) -> Self {
        Self { id: id.into(), name: name.into(), kind, actions: Vec::new(), off_actions: Vec::new(), confirm: PressConfirm::default(), hold_ms: default_hold_ms(), revert_on_refusal: false, allow_armed: true, color: None }
    }
}

/// When a one-off action happens: as the function becomes active, or as it stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum When {
    #[default]
    Start,
    End,
}

/// Every kind of action (see `catalog::ACTIONS` for labels, parameters and flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum ActionKind {
    HudText,
    Message,
    Say,
    Sound,
    SetMode,
    Rtl,
    GotoWp,
    SetServo,
    SetRelay,
    SetParam,
    Arm,
    Disarm,
    ReadMission,
    WriteMission,
    Command,
    SetSwitch,
    Screen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub id: String,
    pub kind: ActionKind,
    #[serde(default)]
    pub when: When,
    #[serde(default)]
    pub params: BTreeMap<String, Scalar>,
}

impl Action {
    pub fn param(&self, key: &str) -> Option<&Scalar> {
        self.params.get(key)
    }
    pub fn text(&self, key: &str) -> String {
        self.params.get(key).map(Scalar::text).unwrap_or_default()
    }
    /// JS `Number(p ?? 0)`.
    pub fn number(&self, key: &str) -> f64 {
        self.params.get(key).map(Scalar::number).unwrap_or(0.0)
    }
    /// JS truthiness of a parameter.
    pub fn flag(&self, key: &str) -> bool {
        match self.params.get(key) {
            None => false,
            Some(Scalar::Bool(b)) => *b,
            Some(Scalar::Number(n)) => *n != 0.0 && !n.is_nan(),
            Some(Scalar::Text(s)) => !s.is_empty(),
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LogicRule {
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Vehicle commands ask Send / Don't send first (missing = true). Arm / disarm always ask.
    #[serde(default = "yes")]
    pub confirm: bool,
    #[serde(default, rename = "match")]
    pub match_: Match,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// The conditions must stay true this long (s) before the function becomes active.
    #[serde(default)]
    pub hold_sec: f64,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// Which vehicle it watches and commands (missing = the selected one).
    #[serde(default)]
    pub vehicle: VehicleTarget,
    /// Which kind of vehicle it is for (missing = any). With none of that kind connected, it
    /// doesn't apply: it stays off, as if disabled.
    #[serde(default)]
    pub vehicle_kind: VehicleKind,
}

/// Which vehicle a function watches and commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VehicleTarget {
    /// The vehicle selected in MCS, else the first one; with a [`VehicleKind`], the selected one
    /// if it is of that kind, else the first of that kind.
    #[default]
    Selected,
    /// One vehicle, by MAVLink system id.
    Sysid { sysid: u8 },
}

/// Which kind of vehicle a function is for, so one set of functions serves a plane and a copter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum VehicleKind {
    #[default]
    Any,
    /// Planes, VTOL / QuadPlanes included.
    FixedWing,
    /// Multirotors and helicopters.
    Multirotor,
}

impl VehicleKind {
    pub fn fits(self, class: VehicleClass) -> bool {
        match self {
            VehicleKind::Any => true,
            VehicleKind::FixedWing => matches!(class, VehicleClass::Plane | VehicleClass::Vtol),
            VehicleKind::Multirotor => matches!(class, VehicleClass::Copter | VehicleClass::Heli),
        }
    }
}
