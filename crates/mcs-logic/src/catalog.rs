//! The vocabulary of logic functions: what a condition can look at ([`inputs`]) and what can
//! happen ([`actions`]). The UI's editor shows these lists as generated
//! (src/core/generated/logicCatalog.ts); the engine reads the values here ([`input_value`]).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Serialize;

use crate::model::{Action, ActionKind, LogicControl, Scalar, js_number_text};
use mcs_vehicle::readouts::{self, Quantity, ReadoutValue};
use mcs_vehicle::vehicle::{AirspeedSource, VehicleClass, VehicleState};

/// A vehicle message counts for this long after it arrives ("message contains …" is a pulse).
pub const MESSAGE_WINDOW_MS: u64 = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum InputGroup {
    Vehicle,
    Mission,
    Readouts,
    #[serde(rename = "RC & servos")]
    RcServos,
    #[serde(rename = "Buttons & switches")]
    Controls,
    #[serde(rename = "Logic functions")]
    Functions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum InputType {
    Bool,
    Choice,
    Number,
    Text,
}

/// What else a condition on this input needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum InputArg {
    /// A position, "lat, lon" in degrees (`Condition::arg`).
    Point,
}

/// Choices the editor fills in from what it knows (the vehicle's modes, mission commands).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum ChoiceSource {
    Modes,
    Commands,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct InputChoice {
    pub value: Scalar,
    pub label: String,
    /// Option group in the drop-down (e.g. the firmware a mode belongs to).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct InputDef {
    pub id: String,
    pub label: String,
    pub group: InputGroup,
    #[serde(rename = "type")]
    pub kind: InputType,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub arg: Option<InputArg>,
    /// Booleans: words for true / false (default Yes / No).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub bool_labels: Option<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub hint: Option<String>,
    /// Numbers: converted for display like the readouts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub quantity: Option<Quantity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub decimals: Option<u8>,
    /// Choices: a fixed list…
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub choices: Option<Vec<InputChoice>>,
    /// …or one the editor fills in.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub choices_from: Option<ChoiceSource>,
    /// Choices with an order (GPS fix): "is at least" / "is below" too.
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub ordered: bool,
}

impl InputDef {
    fn new(id: impl Into<String>, label: impl Into<String>, group: InputGroup, kind: InputType) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            group,
            kind,
            arg: None,
            bool_labels: None,
            hint: None,
            quantity: None,
            unit: None,
            decimals: None,
            choices: None,
            choices_from: None,
            ordered: false,
        }
    }
    fn hint(mut self, h: &str) -> Self {
        self.hint = Some(h.into());
        self
    }
    fn unit(mut self, u: &str, decimals: u8) -> Self {
        self.unit = Some(u.into());
        self.decimals = Some(decimals);
        self
    }
    fn choices(mut self, c: &[(i64, &str)]) -> Self {
        self.choices = Some(c.iter().map(|(v, l)| choice(Scalar::Number(*v as f64), l)).collect());
        self
    }
}

fn choice(value: Scalar, label: &str) -> InputChoice {
    InputChoice {
        value,
        label: label.into(),
        group: None,
    }
}

use InputGroup as G;
use InputType as T;

/// Readouts that make no sense as a condition (besides the text ones).
const NOT_CONDITIONS: [&str; 3] = ["lat", "lon", "sysid"];

fn build_inputs() -> Vec<InputDef> {
    let mut out = vec![
        InputDef::new("connected", "Connected", G::Vehicle, T::Bool).hint("A vehicle is connected and heard from"),
        InputDef::new("armed", "Armed", G::Vehicle, T::Bool),
        InputDef {
            choices_from: Some(ChoiceSource::Modes),
            ..InputDef::new("mode", "Flight mode", G::Vehicle, T::Choice)
        },
        InputDef::new("readyToArm", "Ready to arm", G::Vehicle, T::Bool).hint("Pre-arm checks pass"),
        InputDef::new("ekfOk", "EKF healthy", G::Vehicle, T::Bool).hint("Every EKF variance below 0.5"),
        InputDef {
            ordered: true,
            ..InputDef::new("gpsFix", "GPS fix", G::Vehicle, T::Choice)
        }
        .choices(&[(1, "No fix"), (2, "2D fix"), (3, "3D fix"), (4, "DGPS"), (5, "RTK float"), (6, "RTK fixed")]),
        InputDef::new("hasHome", "Home is set", G::Vehicle, T::Bool),
        InputDef::new("linkLost", "Link lost", G::Vehicle, T::Bool).hint("The vehicle stopped sending heartbeats"),
        InputDef {
            choices: Some(
                [
                    ("plane", "Plane"),
                    ("vtol", "VTOL / QuadPlane"),
                    ("copter", "Multicopter"),
                    ("heli", "Helicopter"),
                    ("rover", "Rover"),
                    ("boat", "Boat"),
                    ("sub", "Sub"),
                ]
                .iter()
                .map(|(v, l)| choice(Scalar::Text((*v).into()), l))
                .collect(),
            ),
            ..InputDef::new("vehicleType", "Vehicle type", G::Vehicle, T::Choice)
        },
        InputDef {
            choices: Some(
                [AirspeedSource::Sensor, AirspeedSource::Synthetic, AirspeedSource::None]
                    .iter()
                    .map(|s| choice(Scalar::Text(airspeed_source_name(*s).into()), airspeed_source_label(*s)))
                    .collect(),
            ),
            ..InputDef::new("airspeedSource", "Airspeed source", G::Vehicle, T::Choice)
        }
        .hint("What ArduPlane's speed / height controller (TECS) uses for airspeed, as the HUD's AIR / SYN / NO SRC flag; unknown for other vehicles"),
        InputDef::new("armedFor", "Time since armed", G::Vehicle, T::Number).unit("s", 0),
        InputDef::new("flying", "Flying", G::Vehicle, T::Bool).hint("In the air (the autopilot's landed state when it sends one, else armed and active)"),
        InputDef::new("landedState", "Landed state", G::Vehicle, T::Choice)
            .hint("Only vehicles that send EXTENDED_SYS_STATE (copters, VTOL, PX4)")
            .choices(&[(1, "On the ground"), (2, "In the air"), (3, "Taking off"), (4, "Landing")]),
        InputDef::new("failsafe", "Failsafe", G::Vehicle, T::Bool).hint("The autopilot reports a critical / emergency state (a failsafe is active)"),
        InputDef::new("fenceBreached", "Outside the fence", G::Vehicle, T::Bool).hint("Fence breached (unknown while the vehicle doesn't report a fence)"),
        InputDef::new("message", "Message from the vehicle", G::Vehicle, T::Text).hint(&format!(
            "A text message from the autopilot (as in the Messages tab) contains these words; true for {} s after it arrives. Not case-sensitive.",
            MESSAGE_WINDOW_MS / 1000
        )),
        InputDef {
            choices_from: Some(ChoiceSource::Commands),
            ..InputDef::new("missionCommand", "Mission command", G::Mission, T::Choice)
        }
        .hint("The mission item the vehicle is executing now (from the mission read from the vehicle)"),
        InputDef {
            decimals: Some(0),
            ..InputDef::new("lastWpReached", "Last waypoint reached", G::Mission, T::Number)
        },
        InputDef {
            quantity: Some(Quantity::Dist),
            decimals: Some(0),
            arg: Some(InputArg::Point),
            ..InputDef::new("distFromPoint", "Distance from a point", G::Mission, T::Number)
        }
        .hint("Straight-line distance from the vehicle to a position you enter"),
    ];
    for i in 1..=16 {
        out.push(InputDef::new(format!("rc{i}"), format!("RC channel {i}"), G::RcServos, T::Number).unit("µs", 0));
    }
    for i in 1..=16 {
        out.push(InputDef::new(format!("servo{i}"), format!("Servo output {i}"), G::RcServos, T::Number).unit("µs", 0));
    }
    // Every numeric readout MCS has, so new readouts show up here too.
    for r in readouts::READOUTS.iter().filter(|r| !r.text && !NOT_CONDITIONS.contains(&r.id)) {
        let group = if matches!(r.id, "currentWp" | "wpDist" | "xtrackError") {
            G::Mission
        } else {
            G::Readouts
        };
        out.push(InputDef {
            quantity: r.quantity,
            unit: r.unit.map(Into::into),
            decimals: Some(if r.quantity.is_some() { r.decimals.min(1) } else { r.decimals }),
            ..InputDef::new(format!("field:{}", r.id), r.label, group, T::Number)
        });
    }
    out
}

/// Every input a condition can look at, in the editor's order (besides other functions and the
/// user's buttons / switches, which the editor adds).
pub fn inputs() -> &'static [InputDef] {
    static INPUTS: OnceLock<Vec<InputDef>> = OnceLock::new();
    INPUTS.get_or_init(build_inputs)
}

pub fn input(id: &str) -> Option<&'static InputDef> {
    static BY_ID: OnceLock<std::collections::HashMap<&'static str, &'static InputDef>> = OnceLock::new();
    BY_ID.get_or_init(|| inputs().iter().map(|i| (i.id.as_str(), i)).collect()).get(id).copied()
}

// ------------------------------------------------------------------ input values

/// Everything a condition looks at, gathered once per evaluation.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub v: Option<VehicleState>,
    /// Mission command the vehicle is executing now (MAV_CMD), when its mission is known.
    pub mission_command: Option<u16>,
    /// Seconds since the vehicle armed; None while disarmed.
    pub armed_for_sec: Option<f64>,
    /// Vehicle text messages of the last MESSAGE_WINDOW_MS, newest first.
    pub messages: Vec<String>,
}

/// "lat, lon" → numbers (None when it isn't a position).
pub fn parse_point(s: Option<&str>) -> Option<(f64, f64)> {
    let parts: Vec<f64> = s?
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f64>().unwrap_or(f64::NAN))
        .collect();
    match parts[..] {
        [lat, lon] if lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 => Some((lat, lon)),
        _ => None,
    }
}

fn class_name(c: VehicleClass) -> &'static str {
    match c {
        VehicleClass::Plane => "plane",
        VehicleClass::Vtol => "vtol",
        VehicleClass::Copter => "copter",
        VehicleClass::Heli => "heli",
        VehicleClass::Rover => "rover",
        VehicleClass::Boat => "boat",
        VehicleClass::Sub => "sub",
        VehicleClass::Other => "other",
    }
}

/// The airspeed source as a condition compares it (the enum's serde name).
fn airspeed_source_name(s: AirspeedSource) -> &'static str {
    match s {
        AirspeedSource::Sensor => "sensor",
        AirspeedSource::Synthetic => "synthetic",
        AirspeedSource::None => "none",
    }
}

fn airspeed_source_label(s: AirspeedSource) -> &'static str {
    match s {
        AirspeedSource::Sensor => "Airspeed sensor (AIR)",
        AirspeedSource::Synthetic => "Synthetic (SYN)",
        AirspeedSource::None => "None (NO SRC)",
    }
}

/// What a catalog input reads now: `None` = unknown input id; `Some(None)` = not known right
/// now (a condition on an unknown value is never true).
pub fn input_value(id: &str, arg: Option<&str>, c: &Context) -> Option<Option<Scalar>> {
    use Scalar::{Bool, Number, Text};
    let v = c.v.as_ref();
    let n = |x: f64| Some(Number(x));
    let value = match id {
        "connected" => Some(Bool(v.is_some_and(|v| v.connected))),
        "armed" => v.map(|v| Bool(v.armed)),
        "mode" => v.map(|v| Text(v.mode_name.clone())),
        "readyToArm" => v.and_then(|v| v.prearm_ok).map(Bool),
        "ekfOk" => v.and_then(|v| v.ekf.as_ref()).map(|e| {
            let worst = [e.velocity, e.pos_horiz, e.pos_vert, e.compass, e.terrain].into_iter().fold(f32::MIN, f32::max);
            Bool(worst < 0.5)
        }),
        "gpsFix" => v.map(|v| Number(f64::from(v.gps_fix.max(1)))),
        "hasHome" => v.map(|v| Bool(v.home.is_some())),
        "linkLost" => v.map(|v| Bool(!v.connected)),
        "vehicleType" => v.map(|v| Text(class_name(v.vehicle_class).into())),
        "airspeedSource" => v.and_then(|v| v.airspeed_source).map(|s| Text(airspeed_source_name(s).into())),
        "armedFor" => c.armed_for_sec.map(Number),
        "flying" => v.map(|v| match v.landed_state {
            Some(ls) => Bool(ls >= 2),                     // in air / taking off / landing
            None => Bool(v.armed && v.system_status == 4), // MAV_STATE_ACTIVE
        }),
        "landedState" => v.and_then(|v| v.landed_state).map(|x| Number(f64::from(x))),
        "failsafe" => v.map(|v| Bool(v.system_status >= 5)), // MAV_STATE_CRITICAL / EMERGENCY
        "fenceBreached" => v.and_then(|v| v.fence_breached).map(Bool),
        "message" => (!c.messages.is_empty()).then(|| Text(c.messages.join("\n"))),
        "missionCommand" => c.mission_command.map(|x| Number(f64::from(x))),
        "lastWpReached" => v.and_then(|v| v.last_wp_reached).map(|x| Number(f64::from(x))),
        "distFromPoint" => match (v.filter(|v| v.has_position), parse_point(arg)) {
            (Some(v), Some((lat, lon))) => n(readouts::distance_m(v.lat, v.lon, lat, lon)),
            _ => None,
        },
        _ => {
            if let Some(i) = channel(id, "rc") {
                v.and_then(|v| v.rc_channels.get(i).copied()).filter(|&x| x != 0).map(|x| Number(f64::from(x)))
            } else if let Some(i) = channel(id, "servo") {
                v.and_then(|v| v.servo_outputs.get(i).copied())
                    .filter(|&x| x != 0)
                    .map(|x| Number(f64::from(x)))
            } else if let Some(r) = id.strip_prefix("field:").and_then(|r| input(id).map(|_| r)) {
                match v.and_then(|v| v.readouts.get(r)) {
                    Some(ReadoutValue::Number(x)) if x.is_finite() => n(*x),
                    _ => None,
                }
            } else {
                return None;
            }
        }
    };
    Some(value)
}

/// "rc3" → 2 (index), for 1-16.
fn channel(id: &str, prefix: &str) -> Option<usize> {
    let n: usize = id.strip_prefix(prefix)?.parse().ok()?;
    (1..=16).contains(&n).then(|| n - 1)
}

// ------------------------------------------------------------------ actions

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ActionGroup {
    Show,
    Sound,
    Vehicle,
    #[serde(rename = "MCS")]
    Mcs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    Text,
    Number,
    Select,
    /// A flight mode of the vehicle.
    Mode,
    Bool,
    /// One of the user's switches.
    Switch,
    /// One of the screens in the top menu (the user can add screens).
    Screen,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ParamDef {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: ParamType,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub options: Option<Vec<SelectOption>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub placeholder: Option<String>,
    /// Width of the field in the editor, px.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub width: Option<u16>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ActionDef {
    pub kind: ActionKind,
    pub label: String,
    pub group: ActionGroup,
    /// Lasts while the function is active (HUD text) instead of happening once.
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub while_active: bool,
    /// Sends something to the vehicle: once per activation, asks first by default.
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub vehicle: bool,
    /// Harmless vehicle actions (reading): never ask.
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub never_ask: bool,
    /// Always asks, even with "Prompt for confirmation" off (arm / disarm).
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub always_ask: bool,
    pub params: Vec<ParamDef>,
    pub defaults: BTreeMap<String, Scalar>,
}

fn opts(o: &[(&str, &str)]) -> Option<Vec<SelectOption>> {
    Some(
        o.iter()
            .map(|(v, l)| SelectOption {
                value: (*v).into(),
                label: (*l).into(),
            })
            .collect(),
    )
}

fn param(key: &str, label: &str, kind: ParamType) -> ParamDef {
    ParamDef {
        key: key.into(),
        label: label.into(),
        kind,
        options: None,
        placeholder: None,
        width: None,
    }
}
fn text_param(key: &str, label: &str, placeholder: &str, width: u16) -> ParamDef {
    ParamDef {
        placeholder: Some(placeholder.into()),
        width: Some(width),
        ..param(key, label, ParamType::Text)
    }
}
fn number_param(key: &str, label: &str, width: u16) -> ParamDef {
    ParamDef {
        width: Some(width),
        ..param(key, label, ParamType::Number)
    }
}
fn select_param(key: &str, label: &str, o: &[(&str, &str)]) -> ParamDef {
    ParamDef {
        options: opts(o),
        ..param(key, label, ParamType::Select)
    }
}

fn defaults(d: &[(&str, Scalar)]) -> BTreeMap<String, Scalar> {
    d.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
}

/// HUD text colors (the UI maps them to CSS colors).
pub const HUD_COLORS: [(&str, &str); 5] = [("green", "Green"), ("white", "White"), ("yellow", "Yellow"), ("red", "Red"), ("cyan", "Cyan")];
pub const SOUNDS: [(&str, &str); 3] = [("chime", "Chime"), ("alert", "Alert (3 beeps)"), ("alarm", "Alarm")];
const ON_OFF: [(&str, &str); 2] = [("on", "On"), ("off", "Off")];

fn build_actions() -> Vec<ActionDef> {
    use ActionKind as K;
    use Scalar::{Bool, Number, Text};
    let t = |s: &str| Text(s.into());
    let def = |kind, label: &str, group, params, d: &[(&str, Scalar)]| ActionDef {
        kind,
        label: label.into(),
        group,
        while_active: false,
        vehicle: group == ActionGroup::Vehicle,
        never_ask: false,
        always_ask: false,
        params,
        defaults: defaults(d),
    };
    let mut command_params = vec![number_param("command", "MAV_CMD", 64)];
    let mut command_defaults = vec![("command", Number(0.0))];
    const P: [&str; 7] = ["p1", "p2", "p3", "p4", "p5", "p6", "p7"];
    const PL: [&str; 7] = ["P1", "P2", "P3", "P4", "P5", "P6", "P7"];
    for i in 0..7 {
        command_params.push(number_param(P[i], PL[i], 52));
        command_defaults.push((P[i], Number(0.0)));
    }
    vec![
        ActionDef {
            while_active: true,
            ..def(
                K::HudText,
                "Show text on the HUD",
                ActionGroup::Show,
                vec![
                    text_param("text", "Text", "Text", 180),
                    select_param("color", "Color", &HUD_COLORS),
                    select_param("size", "Size", &[("normal", "Normal"), ("large", "Large")]),
                ],
                &[("text", t("")), ("color", t("green")), ("size", t("normal"))],
            )
        },
        def(
            K::Message,
            "Show a message",
            ActionGroup::Show,
            vec![
                text_param("text", "Text", "Message", 200),
                select_param("level", "Level", &[("info", "Info"), ("warning", "Warning"), ("alert", "Alert")]),
                param("popup", "Pop up", ParamType::Bool),
            ],
            &[("text", t("")), ("level", t("info")), ("popup", Bool(false))],
        ),
        def(
            K::Say,
            "Speak",
            ActionGroup::Sound,
            vec![text_param("text", "Words", "What to say", 200)],
            &[("text", t(""))],
        ),
        def(
            K::Sound,
            "Play a sound",
            ActionGroup::Sound,
            vec![select_param("sound", "Sound", &SOUNDS)],
            &[("sound", t("chime"))],
        ),
        def(
            K::SetMode,
            "Change flight mode",
            ActionGroup::Vehicle,
            vec![param("mode", "Mode", ParamType::Mode)],
            &[("mode", t(""))],
        ),
        def(K::Rtl, "Return to launch (RTL)", ActionGroup::Vehicle, vec![], &[]),
        def(
            K::GotoWp,
            "Go to waypoint",
            ActionGroup::Vehicle,
            vec![number_param("seq", "Waypoint", 60)],
            &[("seq", Number(1.0))],
        ),
        def(
            K::SetServo,
            "Set a servo",
            ActionGroup::Vehicle,
            vec![number_param("servo", "Servo output", 44), number_param("pwm", "PWM (µs)", 60)],
            &[("servo", Number(9.0)), ("pwm", Number(1500.0))],
        ),
        def(
            K::SetRelay,
            "Set a relay",
            ActionGroup::Vehicle,
            vec![number_param("relay", "Relay (first = 0)", 44), select_param("state", "State", &ON_OFF)],
            &[("relay", Number(0.0)), ("state", t("on"))],
        ),
        def(
            K::SetParam,
            "Change a parameter",
            ActionGroup::Vehicle,
            vec![text_param("name", "Parameter", "PARAM_NAME", 150), number_param("value", "Value", 70)],
            &[("name", t("")), ("value", Number(0.0))],
        ),
        ActionDef {
            always_ask: true,
            ..def(K::Arm, "Arm", ActionGroup::Vehicle, vec![], &[])
        },
        ActionDef {
            always_ask: true,
            ..def(K::Disarm, "Disarm", ActionGroup::Vehicle, vec![], &[])
        },
        ActionDef {
            never_ask: true,
            ..def(K::ReadMission, "Read the mission from the vehicle", ActionGroup::Vehicle, vec![], &[])
        },
        def(K::WriteMission, "Write the mission to the vehicle", ActionGroup::Vehicle, vec![], &[]),
        def(K::Command, "Send a MAVLink command", ActionGroup::Vehicle, command_params, &command_defaults),
        def(
            K::SetSwitch,
            "Set a switch",
            ActionGroup::Mcs,
            vec![
                param("control", "Switch", ParamType::Switch),
                select_param("state", "To", &[("on", "On"), ("off", "Off"), ("toggle", "Toggle")]),
            ],
            &[("control", t("")), ("state", t("on"))],
        ),
        def(
            K::Screen,
            "Switch screen",
            ActionGroup::Mcs,
            vec![param("screen", "Screen", ParamType::Screen)],
            &[("screen", t("data"))],
        ),
    ]
}

/// Every action, in the editor's order.
pub fn actions() -> &'static [ActionDef] {
    static ACTIONS: OnceLock<Vec<ActionDef>> = OnceLock::new();
    ACTIONS.get_or_init(build_actions)
}

pub fn action(kind: ActionKind) -> &'static ActionDef {
    actions().iter().find(|a| a.kind == kind).expect("every ActionKind is in the catalog (tested)")
}

/// Does this action ask Send / Don't send before it runs (in a function with `confirm`)?
pub fn asks_first(confirm: bool, kind: ActionKind) -> bool {
    let d = action(kind);
    if !d.vehicle || d.never_ask {
        return false;
    }
    d.always_ask || confirm
}

/// One-line description of an action, for prompts and the Messages tab (the editor has the same
/// words: src/logic/describe.ts, checked against these by its tests).
pub fn describe(a: &Action, controls: &[LogicControl]) -> String {
    use ActionKind as K;
    let p = |k: &str| a.text(k);
    let num = |k: &str| a.param(k).map(Scalar::text).unwrap_or_else(|| "0".into());
    let or_q = |s: String| if s.is_empty() { "?".to_string() } else { s };
    match a.kind {
        K::HudText => format!("show \"{}\" on the HUD", p("text")),
        K::Message => format!("show the message \"{}\"", p("text")),
        K::Say => format!("say \"{}\"", p("text")),
        K::Sound => format!("play the {} sound", p("sound")),
        K::SetMode => format!("change mode to {}", or_q(p("mode"))),
        K::Rtl => "return to launch (RTL)".into(),
        K::GotoWp => format!("go to waypoint {}", p("seq")),
        K::Command => format!(
            "send MAV_CMD {} ({})",
            p("command"),
            ["p1", "p2", "p3", "p4", "p5", "p6", "p7"].map(num).join(", ")
        ),
        K::SetServo => format!("set servo {} to {} µs", p("servo"), p("pwm")),
        K::SetRelay => format!("turn relay {} {}", p("relay"), p("state")),
        K::SetParam => format!("set parameter {} to {}", or_q(p("name")), p("value")),
        K::Arm => "ARM the vehicle".into(),
        K::Disarm => "DISARM the vehicle".into(),
        K::ReadMission => "read the mission from the vehicle".into(),
        K::WriteMission => "write the mission to the vehicle".into(),
        K::SetSwitch => {
            let name = controls.iter().find(|c| c.id == p("control")).map_or("?".to_string(), |c| c.name.clone());
            let state = p("state");
            let verb = if state == "toggle" { "toggle".to_string() } else { format!("turn {state}") };
            format!("{verb} the switch \"{name}\"")
        }
        K::Screen => format!("switch to {}", p("screen")),
    }
}

/// Whole numbers as JS prints them, for messages.
pub fn number_text(x: f64) -> String {
    js_number_text(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Scalar;

    #[test]
    fn every_action_kind_is_in_the_catalog_once() {
        use ActionKind as K;
        let all = [
            K::HudText,
            K::Message,
            K::Say,
            K::Sound,
            K::SetMode,
            K::Rtl,
            K::GotoWp,
            K::SetServo,
            K::SetRelay,
            K::SetParam,
            K::Arm,
            K::Disarm,
            K::ReadMission,
            K::WriteMission,
            K::Command,
            K::SetSwitch,
            K::Screen,
        ];
        assert_eq!(actions().len(), all.len());
        for k in all {
            assert_eq!(actions().iter().filter(|a| a.kind == k).count(), 1, "{k:?}");
            let d = action(k);
            for p in &d.params {
                assert!(d.defaults.contains_key(&p.key), "{k:?}: no default for {}", p.key);
            }
        }
    }

    #[test]
    fn every_input_has_a_value_and_a_unique_id() {
        let mut ids: Vec<&str> = inputs().iter().map(|i| i.id.as_str()).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "duplicate input ids");
        let ctx = Context::default();
        for i in inputs() {
            assert!(input_value(&i.id, None, &ctx).is_some(), "input {} has no value", i.id);
            assert_eq!(i.choices.is_some() || i.choices_from.is_some(), i.kind == InputType::Choice, "{}", i.id);
        }
        assert!(input_value("nope", None, &ctx).is_none());
        assert!(input_value("rc17", None, &ctx).is_none());
        assert!(input_value("field:lat", None, &ctx).is_none(), "lat is not a condition");
    }

    #[test]
    fn values_from_a_vehicle() {
        let mut v = VehicleState::new(1, 1);
        v.armed = true;
        v.system_status = 4;
        v.rc_channels = vec![1500, 0];
        v.has_position = true;
        v.lat = 41.0;
        v.lon = -87.0;
        let v = v.snapshot();
        let c = Context {
            v: Some(v),
            messages: vec!["b".into(), "a".into()],
            ..Default::default()
        };
        let get = |id: &str, arg: Option<&str>| input_value(id, arg, &c).unwrap();
        assert_eq!(get("flying", None), Some(Scalar::Bool(true)));
        assert_eq!(get("rc1", None), Some(Scalar::Number(1500.0)));
        assert_eq!(get("rc2", None), None, "0 = no channel");
        assert_eq!(get("message", None), Some(Scalar::Text("b\na".into())));
        assert_eq!(get("gpsFix", None), Some(Scalar::Number(1.0)), "no GPS counts as no fix");
        let d = get("distFromPoint", Some("41.0, -86.99")).unwrap().number();
        assert!((d - 839.4).abs() < 1.0, "{d}");
        assert_eq!(get("distFromPoint", Some("91, 0")), None);
        assert_eq!(get("field:batteryRemaining", None), None, "unknown battery");
        assert_eq!(get("airspeedSource", None), None, "unknown airspeed source");

        // The values are the choices' (the enum's serde names, as the UI receives it).
        let mut v = VehicleState::new(1, 1);
        for s in [AirspeedSource::Sensor, AirspeedSource::Synthetic, AirspeedSource::None] {
            v.airspeed_source = Some(s);
            let c = Context {
                v: Some(v.clone()),
                ..Default::default()
            };
            let value = input_value("airspeedSource", None, &c).unwrap().unwrap();
            assert_eq!(
                Some(serde_json::to_value(s).unwrap().as_str().unwrap()),
                match &value {
                    Scalar::Text(t) => Some(t.as_str()),
                    _ => None,
                }
            );
            assert!(input("airspeedSource").unwrap().choices.as_ref().unwrap().iter().any(|ch| ch.value == value));
        }
    }

    #[test]
    fn points_parse_like_the_editor() {
        assert_eq!(parse_point(Some("41.85, -87.6")), Some((41.85, -87.6)));
        assert_eq!(parse_point(Some(" 41.85   -87.6 ")), Some((41.85, -87.6)));
        assert_eq!(parse_point(Some("41.85")), None);
        assert_eq!(parse_point(Some("a, b")), None);
        assert_eq!(parse_point(None), None);
    }
}

/// `npm run check:contract`: the editor's lists (src/core/generated/logicCatalog.ts) and Rust's
/// description of sample actions (logic-describe-samples.json; src/logic/describe.test.ts checks
/// the editor words them the same).
#[cfg(all(test, feature = "ts"))]
mod export {
    use super::*;
    use crate::model::{ControlType, When};

    fn dir() -> std::path::PathBuf {
        let d = std::path::PathBuf::from(std::env::var("TS_RS_EXPORT_DIR").unwrap_or_else(|_| "./bindings".into()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn export_bindings_logic_catalog() {
        let inputs = serde_json::to_string_pretty(inputs()).unwrap();
        let actions = serde_json::to_string_pretty(actions()).unwrap();
        let text = format!(
            "// Generated from crates/mcs-logic/src/catalog.rs by `npm run check:contract`. Do not edit.\n\
             import type {{ ActionDef }} from \"./ActionDef\";\n\
             import type {{ InputDef }} from \"./InputDef\";\n\n\
             /** What a condition can look at (besides other functions and the user's buttons / switches). */\n\
             export const INPUTS: InputDef[] = {inputs};\n\n\
             /** What a function can do, in the editor's order. */\n\
             export const ACTIONS: ActionDef[] = {actions};\n\n\
             /** A vehicle message counts for this long after it arrives (ms). */\n\
             export const MESSAGE_WINDOW_MS = {MESSAGE_WINDOW_MS};\n"
        );
        std::fs::write(dir().join("logicCatalog.ts"), text).unwrap();
    }

    #[derive(Serialize)]
    struct Sample {
        action: Action,
        text: String,
    }

    #[test]
    fn export_bindings_logic_describe_samples() {
        use Scalar::{Number, Text};
        let controls = vec![LogicControl::new("s1", "Hold", ControlType::Switch)];
        let mut samples = Vec::new();
        let mut n = 0;
        let mut add = |kind: ActionKind, params: Vec<(&str, Scalar)>| {
            n += 1;
            let mut p = action(kind).defaults.clone();
            p.extend(params.into_iter().map(|(k, v)| (k.to_string(), v)));
            let a = Action {
                id: format!("a{n}"),
                kind,
                when: When::Start,
                params: p,
            };
            samples.push(Sample {
                text: describe(&a, &controls),
                action: a,
            });
        };
        for a in actions() {
            add(a.kind, vec![]);
        }
        add(ActionKind::HudText, vec![("text", Text("LOW".into()))]);
        add(ActionKind::SetMode, vec![("mode", Text("Loiter".into()))]);
        add(ActionKind::GotoWp, vec![("seq", Number(2.5))]);
        add(
            ActionKind::Command,
            vec![("command", Number(183.0)), ("p1", Number(9.0)), ("p2", Number(1900.0))],
        );
        add(ActionKind::SetParam, vec![("name", Text("ARSPD_AUTOCAL".into())), ("value", Number(0.25))]);
        add(ActionKind::SetSwitch, vec![("control", Text("s1".into())), ("state", Text("toggle".into()))]);
        add(ActionKind::SetSwitch, vec![("control", Text("s1".into())), ("state", Text("off".into()))]);
        add(ActionKind::SetRelay, vec![("relay", Number(1.0)), ("state", Text("off".into()))]);
        let json = serde_json::json!({ "controls": controls, "samples": samples });
        std::fs::write(dir().join("logic-describe-samples.json"), serde_json::to_string_pretty(&json).unwrap() + "\n").unwrap();
    }
}
