//! What the editors add to `mcs_logic` (src/logic/model.ts): the choices they fill in, the
//! comparisons' words, what something new starts with, the examples.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use mcs_logic::catalog::{self, ChoiceSource, InputArg, InputGroup, InputType};
use mcs_logic::engine::ConditionLive;
use mcs_logic::model::{
    Action, ActionKind, Condition, ControlType, LogicControl, LogicRule, Match, Op, PressConfirm, Scalar, VehicleKind, VehicleTarget, When,
};
use mcs_mission::mission_commands::COMMANDS;
use mcs_vehicle::mission::MissionKind;
use mcs_vehicle::modes::{self, Firmware};
use mcs_vehicle::readouts::Quantity;

use mcs_pages::screen::Screen;
use mcs_ui::units::{Units, trimmed};

pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
    format!("{now:x}-{:x}", N.fetch_add(1, Ordering::Relaxed))
}

/// A function's or a button's name as shown.
pub fn named(name: &str) -> &str {
    if name.is_empty() { tr!("(unnamed)") } else { name }
}

// ---- Choices ----

#[derive(Clone, PartialEq)]
pub struct Choice {
    pub value: Scalar,
    pub label: String,
    /// The heading it is under; "" for none.
    pub group: &'static str,
}

const FIRMWARES: [Firmware; 5] = [Firmware::ArduPlane, Firmware::ArduCopter, Firmware::ArduRover, Firmware::ArduSub, Firmware::Px4];

pub fn firmware_name(fw: Firmware) -> &'static str {
    match fw {
        Firmware::ArduPlane => tr!("ArduPilot vehicle type" => "Plane"),
        Firmware::ArduCopter => tr!("ArduPilot vehicle type" => "Copter"),
        Firmware::ArduRover => tr!("ArduPilot vehicle type" => "Rover"),
        Firmware::ArduSub => tr!("ArduPilot vehicle type" => "Sub"),
        Firmware::Px4 => "PX4",
        Firmware::Unknown => "",
    }
}

/// The modes of every firmware, the vehicle's first.
pub fn mode_choices(fw: Option<Firmware>) -> Vec<Choice> {
    let mut all = FIRMWARES.to_vec();
    all.sort_by_key(|f| Some(*f) != fw);
    let of = |fw: Firmware| {
        let group = firmware_name(fw);
        modes::modes(fw).iter().map(move |m| Choice {
            value: Scalar::Text(m.name.to_string()),
            label: m.name.to_string(),
            group,
        })
    };
    all.into_iter().flat_map(of).collect()
}

fn command_choices() -> &'static [Choice] {
    static ALL: OnceLock<Vec<Choice>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mission = COMMANDS.iter().filter(|c| c.kind == MissionKind::Mission);
        let choice = |c: &mcs_mission::mission_commands::CommandDef| Choice {
            value: Scalar::Number(c.id.into()),
            label: c.name.into(),
            group: "",
        };
        let mut all: Vec<Choice> = mission.map(choice).collect();
        all.sort_by(|a, b| a.label.cmp(&b.label));
        all
    })
}

/// Text without regard to case, as the engine compares it: a mode saved as "AUTO" is "Auto".
pub fn same(a: &Scalar, b: &Scalar) -> bool {
    a.text().eq_ignore_ascii_case(&b.text())
}

pub fn label_of(v: &Scalar, choices: &[Choice]) -> String {
    choices.iter().find(|c| same(&c.value, v)).map_or_else(|| v.text(), |c| c.label.clone())
}

// ---- Inputs ----

/// An input as the editor shows it: the catalog's, another function or a button / switch.
#[derive(Clone)]
pub struct Input {
    pub id: String,
    pub label: String,
    pub group: InputGroup,
    pub kind: InputType,
    pub point: bool,
    pub hint: Option<String>,
    pub words: [String; 2],
    pub quantity: Option<Quantity>,
    unit: String,
    decimals: usize,
    ordered: bool,
    choices: Vec<Choice>,
    choices_from: Option<ChoiceSource>,
}

pub const GROUPS: [(InputGroup, Msg); 6] = [
    (InputGroup::Vehicle, msg!("group of inputs" => "Vehicle")),
    (InputGroup::Mission, msg!("group of inputs" => "Mission")),
    (InputGroup::Readouts, msg!("group of inputs" => "Readouts")),
    (InputGroup::RcServos, msg!("RC & servos")),
    (InputGroup::Controls, msg!("Buttons & switches")),
    (InputGroup::Functions, msg!("Another logic function is active")),
];

fn catalog_inputs() -> &'static [Input] {
    static ALL: OnceLock<Vec<Input>> = OnceLock::new();
    ALL.get_or_init(|| {
        let of = |d: &'static catalog::InputDef| Input {
            id: d.id.clone(),
            label: d.label.clone(),
            group: d.group,
            kind: d.kind,
            point: d.arg == Some(InputArg::Point),
            hint: d.hint.clone(),
            words: d
                .bool_labels
                .clone()
                .map_or_else(|| [tr!("Yes").into(), tr!("No").into()], |(yes, no)| [yes, no]),
            quantity: d.quantity,
            unit: d.unit.clone().unwrap_or_default(),
            decimals: d.decimals.unwrap_or(1).into(),
            ordered: d.ordered,
            choices: d
                .choices
                .iter()
                .flatten()
                .map(|c| Choice {
                    value: c.value.clone(),
                    label: c.label.clone(),
                    group: "",
                })
                .collect(),
            choices_from: d.choices_from,
        };
        catalog::inputs().iter().map(of).collect()
    })
}

fn yes_no(id: String, label: String, group: InputGroup, words: [&str; 2], hint: Option<&str>) -> Input {
    Input {
        id,
        label,
        group,
        kind: InputType::Bool,
        point: false,
        hint: hint.map(Into::into),
        words: words.map(Into::into),
        quantity: None,
        unit: String::new(),
        decimals: 0,
        ordered: false,
        choices: Vec::new(),
        choices_from: None,
    }
}

fn rule_input(r: &LogicRule) -> Input {
    yes_no(
        format!("rule:{}", r.id),
        named(&r.name).into(),
        InputGroup::Functions,
        [tr!("Yes"), tr!("No")],
        None,
    )
}

fn control_input(c: &LogicControl) -> Input {
    let (id, name) = (format!("ctrl:{}", c.id), named(&c.name));
    let hint = tr!("True for a moment each time the button is pressed");
    match c.kind {
        ControlType::Button => yes_no(
            id,
            tr!("Button \"{name}\"", name),
            InputGroup::Controls,
            [tr!("a logic button's state" => "pressed"), tr!("a logic button's state" => "not pressed")],
            Some(hint),
        ),
        ControlType::Switch => yes_no(
            id,
            tr!("Switch \"{name}\"", name),
            InputGroup::Controls,
            [tr!("a logic switch's state" => "on"), tr!("a logic switch's state" => "off")],
            None,
        ),
    }
}

/// Every input a condition can look at.
pub fn all_inputs(rules: &[LogicRule], controls: &[LogicControl]) -> Vec<Input> {
    let own = controls.iter().map(control_input).chain(rules.iter().map(rule_input));
    catalog_inputs().iter().cloned().chain(own).collect()
}

/// Whether this version knows the input.
pub fn is_known(id: &str, rules: &[LogicRule], controls: &[LogicControl]) -> bool {
    match id.split_once(':') {
        Some(("rule", r)) => rules.iter().any(|x| x.id == r),
        Some(("ctrl", c)) => controls.iter().any(|x| x.id == c),
        _ => catalog::input(id).is_some(),
    }
}

impl Input {
    pub fn choices<'a>(&'a self, modes: &'a [Choice]) -> &'a [Choice] {
        match self.choices_from {
            Some(ChoiceSource::Modes) => modes,
            Some(ChoiceSource::Commands) => command_choices(),
            None => &self.choices,
        }
    }

    /// The comparisons offered; a new condition starts with the first.
    pub fn ops(&self) -> &'static [Op] {
        match self.kind {
            InputType::Bool => &[Op::Is],
            InputType::Text => &[Op::Contains],
            InputType::Choice if self.ordered => &[Op::Is, Op::IsNot, Op::AtLeast, Op::Below],
            InputType::Choice => &[Op::Is, Op::IsNot],
            InputType::Number => &[Op::Ge, Op::Gt, Op::Le, Op::Lt, Op::Between],
        }
    }

    pub fn condition(&self, modes: &[Choice]) -> Condition {
        let value = match self.kind {
            InputType::Bool => Scalar::Bool(true),
            InputType::Text => Scalar::Text(String::new()),
            InputType::Number => Scalar::Number(0.0),
            InputType::Choice => self.choices(modes).first().map_or(Scalar::Text(String::new()), |c| c.value.clone()),
        };
        Condition {
            id: new_id(),
            input: self.id.clone(),
            op: self.ops().first().copied().unwrap_or(Op::Is),
            values: vec![value],
            arg: None,
        }
    }

    pub fn word(&self, yes: bool) -> &str {
        if yes { &self.words[0] } else { &self.words[1] }
    }

    pub fn unit_label<'a>(&'a self, u: &Units) -> &'a str {
        self.quantity.map_or(&self.unit, |q| u.label(q))
    }

    pub fn number(&self, si: f64, u: &Units) -> String {
        if !si.is_finite() {
            return "?".into();
        }
        let shown = match self.quantity {
            Some(q) => trimmed(u.convert(q, si), u.decimals(q, self.decimals)),
            None => trimmed(si, self.decimals),
        };
        format!("{shown} {}", self.unit_label(u)).trim_end().into()
    }

    /// What it reads now.
    pub fn live(&self, v: Option<&Scalar>, modes: &[Choice], u: &Units) -> String {
        let Some(v) = v else {
            return if self.kind == InputType::Text {
                tr!("no message just now")
            } else {
                tr!("live value" => "unknown")
            }
            .into();
        };
        match self.kind {
            InputType::Text => {
                let text = v.text();
                let last = text.lines().next().unwrap_or("");
                if last.chars().count() > 40 {
                    format!("\"{}…\"", last.chars().take(40).collect::<String>())
                } else {
                    format!("\"{last}\"")
                }
            }
            InputType::Bool => self.word(*v == Scalar::Bool(true)).into(),
            InputType::Choice => label_of(v, self.choices(modes)),
            InputType::Number => self.number(v.number(), u),
        }
    }
}

pub fn op_words(op: Op) -> &'static str {
    match op {
        Op::Is => tr!("logic condition operator" => "is"),
        Op::IsNot => tr!("logic condition operator" => "is not"),
        Op::AtLeast | Op::Ge => tr!("logic condition operator" => "is at least"),
        Op::Below | Op::Lt => tr!("logic condition operator" => "is below"),
        Op::Gt => tr!("logic condition operator" => "is above"),
        Op::Le => tr!("logic condition operator" => "is at most"),
        Op::Between => tr!("logic condition operator" => "is between"),
        Op::Contains => tr!("logic condition operator" => "contains"),
    }
}

/// With its sign, in the drop-down.
pub fn op_option(op: Op) -> &'static str {
    match op {
        Op::Is => tr!("logic condition operator" => "is (=)"),
        Op::IsNot => tr!("logic condition operator" => "is not (≠)"),
        Op::AtLeast | Op::Ge => tr!("logic condition operator" => "is at least (≥)"),
        Op::Below | Op::Lt => tr!("logic condition operator" => "is below (<)"),
        Op::Gt => tr!("logic condition operator" => "is above (>)"),
        Op::Le => tr!("logic condition operator" => "is at most (≤)"),
        Op::Between => tr!("logic condition operator" => "is between (≤ x ≤)"),
        Op::Contains => tr!("logic condition operator" => "contains"),
    }
}

/// The conditions are met, from the engine's live values (no conditions: never).
pub fn is_met(r: &LogicRule, live: impl Fn(&str) -> Option<ConditionLive>) -> bool {
    let mut oks = r.conditions.iter().map(|c| live(&c.id).is_some_and(|l| l.ok));
    !r.conditions.is_empty() && if r.match_ == Match::All { oks.all(|x| x) } else { oks.any(|x| x) }
}

// ---- Vehicles ----

pub fn kinds() -> [(VehicleKind, &'static str); 3] {
    [
        (VehicleKind::Any, tr!("Any vehicle")),
        (VehicleKind::FixedWing, tr!("Fixed wing (incl. VTOL)")),
        (VehicleKind::Multirotor, tr!("Multirotor / heli")),
    ]
}

pub fn is_default_vehicle(r: &LogicRule) -> bool {
    r.vehicle == VehicleTarget::Selected && r.vehicle_kind == VehicleKind::Any
}

fn vehicle_words(r: &LogicRule) -> String {
    match (r.vehicle, r.vehicle_kind) {
        (VehicleTarget::Selected, VehicleKind::Any) => tr!("the selected vehicle").into(),
        (VehicleTarget::Selected, VehicleKind::FixedWing) => tr!("the fixed-wing vehicle").into(),
        (VehicleTarget::Selected, VehicleKind::Multirotor) => tr!("the multirotor vehicle").into(),
        (VehicleTarget::Sysid { sysid }, VehicleKind::Any) => tr!("vehicle {sysid}", sysid),
        (VehicleTarget::Sysid { sysid }, VehicleKind::FixedWing) => tr!("vehicle {sysid} (if fixed-wing)", sysid),
        (VehicleTarget::Sysid { sysid }, VehicleKind::Multirotor) => tr!("vehicle {sysid} (if multirotor)", sysid),
    }
}

/// Which vehicle it watches, when that needs saying; true: it doesn't apply now.
pub fn watching_note(r: &LogicRule, watching: Option<u8>, vehicles: usize) -> Option<(String, bool)> {
    if let Some(id) = watching {
        return (vehicles > 1 || !is_default_vehicle(r)).then(|| (tr!("Watching vehicle {watching}", watching = id), false));
    }
    let note = match (r.vehicle, r.vehicle_kind) {
        (VehicleTarget::Sysid { sysid }, VehicleKind::Any) => tr!("Doesn't apply: vehicle {id} is not connected", id = sysid),
        (VehicleTarget::Sysid { sysid }, VehicleKind::FixedWing) => tr!("Doesn't apply: vehicle {id} is not a fixed-wing vehicle", id = sysid),
        (VehicleTarget::Sysid { sysid }, VehicleKind::Multirotor) => tr!("Doesn't apply: vehicle {id} is not a multirotor vehicle", id = sysid),
        (VehicleTarget::Selected, VehicleKind::Any) => tr!("Doesn't apply: no vehicle connected").into(),
        (VehicleTarget::Selected, VehicleKind::FixedWing) => tr!("Doesn't apply: no fixed-wing vehicle connected").into(),
        (VehicleTarget::Selected, VehicleKind::Multirotor) => tr!("Doesn't apply: no multirotor vehicle connected").into(),
    };
    Some((note, true))
}

// ---- Screens ----

/// The app's ids of the screens there are here.
pub const SCREENS: [(&str, Screen); 4] = [
    ("data", Screen::Flight),
    ("plan", Screen::Mission),
    ("sim", Screen::Simulate),
    ("system", Screen::Settings),
];

/// LAYOUT became part of SETTINGS.
pub fn screen_of(id: &str) -> Option<Screen> {
    let id = if id == "layout" { "system" } else { id };
    SCREENS.iter().find(|s| s.0 == id).map(|s| s.1)
}

// ---- The whole function as a sentence ----

pub fn describe(a: &Action, controls: &[LogicControl]) -> String {
    let p = |k: &str| a.text(k);
    let or_q = |s: String| if s.is_empty() { "?".to_string() } else { s };
    match a.kind {
        ActionKind::HudText => tr!("show \"{text}\" on the HUD", text = p("text")),
        ActionKind::Message => tr!("show the message \"{text}\"", text = p("text")),
        ActionKind::Say => tr!("say \"{text}\"", text = p("text")),
        ActionKind::Sound => tr!("play the {sound} sound", sound = p("sound")),
        ActionKind::SetMode => tr!("change mode to {mode}", mode = or_q(p("mode"))),
        ActionKind::Rtl => tr!("return to launch (RTL)").into(),
        ActionKind::GotoWp => tr!("go to waypoint {seq}", seq = p("seq")),
        ActionKind::Command => {
            let params = ["p1", "p2", "p3", "p4", "p5", "p6", "p7"].map(|k| a.param(k).map_or_else(|| "0".into(), Scalar::text));
            tr!("send MAV_CMD {command} ({params})", command = p("command"), params = params.join(", "))
        }
        ActionKind::SetServo => tr!("set servo {servo} to {pwm} µs", servo = p("servo"), pwm = p("pwm")),
        ActionKind::SetRelay => match p("state").as_str() {
            "on" => tr!("turn relay {relay} on", relay = p("relay")),
            "off" => tr!("turn relay {relay} off", relay = p("relay")),
            state => tr!("turn relay {relay} {state}", relay = p("relay"), state),
        },
        ActionKind::SetParam => tr!("set parameter {name} to {value}", name = or_q(p("name")), value = p("value")),
        ActionKind::Arm => tr!("ARM the vehicle").into(),
        ActionKind::Disarm => tr!("DISARM the vehicle").into(),
        ActionKind::ReadMission => tr!("read the mission from the vehicle").into(),
        ActionKind::WriteMission => tr!("write the mission to the vehicle").into(),
        ActionKind::SetSwitch => {
            let name = controls.iter().find(|c| c.id == p("control")).map_or("?", |c| c.name.as_str());
            match p("state").as_str() {
                "on" => tr!("turn on the switch \"{name}\"", name),
                "off" => tr!("turn off the switch \"{name}\"", name),
                "toggle" => tr!("toggle the switch \"{name}\"", name),
                state => tr!("turn {state} the switch \"{name}\"", state, name),
            }
        }
        ActionKind::Screen => tr!(
            "switch to {screen}",
            screen = screen_of(&a.text("screen")).map_or_else(|| a.text("screen"), |s| s.shown().into())
        ),
    }
}

fn condition_words(c: &Condition, inputs: &[Input], modes: &[Choice], u: &Units) -> String {
    let Some(i) = inputs.iter().find(|i| i.id == c.input) else {
        return tr!("(missing input)").into();
    };
    let mut subject = i.label.clone();
    if i.point {
        let at = c.arg.as_deref().map(str::trim).filter(|s| !s.is_empty());
        subject = format!("{subject} {}", at.unwrap_or(tr!("(no position set)")));
    }
    let any = |f: &dyn Fn(&Scalar) -> String| c.values.iter().map(f).collect::<Vec<_>>().join(&format!(" {} ", tr!("either value" => "or")));
    let number = |n: usize| i.number(c.values.get(n).map_or(0.0, Scalar::number), u);
    let values = match i.kind {
        InputType::Bool => i.word(c.values.first() != Some(&Scalar::Bool(false))).into(),
        InputType::Text => any(&|v| format!("\"{}\"", v.text())),
        InputType::Choice => any(&|v| label_of(v, i.choices(modes))),
        InputType::Number if c.op == Op::Between => tr!("between two values" => "{low} and {high}", low = number(0), high = number(1)),
        InputType::Number => number(0),
    };
    tr!("{subject} {op} {values}", subject, op = op_words(c.op), values)
}

pub fn joiner(r: &LogicRule) -> &'static str {
    if r.match_ == Match::All {
        tr!("joins conditions" => "and")
    } else {
        tr!("joins conditions" => "or")
    }
}

pub fn summary(r: &LogicRule, inputs: &[Input], controls: &[LogicControl], modes: &[Choice], u: &Units) -> String {
    let conditions: Vec<_> = r.conditions.iter().map(|c| condition_words(c, inputs, modes, u)).collect();
    let when = if conditions.is_empty() {
        "…".into()
    } else {
        conditions.join(&format!(" {} ", joiner(r)))
    };
    let ends = |a: &Action| a.when == When::End && !catalog::action(a.kind).while_active;
    let list = |end: bool| {
        let of = r.actions.iter().filter(|a| ends(a) == end).map(|a| describe(a, controls));
        of.collect::<Vec<_>>().join(", ")
    };
    let (starts, stops) = (list(false), list(true));
    let starts = if starts.is_empty() { tr!("no actions" => "nothing") } else { &starts };
    let hold = trimmed(r.hold_sec, 3);
    let main = match (is_default_vehicle(r), r.hold_sec > 0.0) {
        (true, false) => tr!("When {when}: {actions}", when, actions = starts),
        (true, true) => tr!("When {when} for {hold} s: {actions}", when, hold, actions = starts),
        (false, false) => tr!("On {vehicle}, when {when}: {actions}", vehicle = vehicle_words(r), when, actions = starts),
        (false, true) => tr!(
            "On {vehicle}, when {when} for {hold} s: {actions}",
            vehicle = vehicle_words(r),
            when,
            hold,
            actions = starts
        ),
    };
    if stops.is_empty() {
        tr!("{main}.", main)
    } else {
        tr!("{main}; when it stops: {stops}.", main, stops)
    }
}

// ---- Something new ----

pub fn new_action(kind: ActionKind) -> Action {
    Action {
        id: new_id(),
        kind,
        when: When::Start,
        params: catalog::action(kind).defaults.clone(),
    }
}

pub fn new_rule(name: &str) -> LogicRule {
    LogicRule {
        id: new_id(),
        name: name.into(),
        enabled: true,
        confirm: true,
        match_: Match::All,
        conditions: Vec::new(),
        hold_sec: 0.0,
        actions: Vec::new(),
        vehicle: VehicleTarget::Selected,
        vehicle_kind: VehicleKind::Any,
    }
}

pub const NEW: &str = "New logic function";

fn b(v: bool) -> Scalar {
    Scalar::Bool(v)
}

fn n(v: f64) -> Scalar {
    Scalar::Number(v)
}

fn s(v: &str) -> Scalar {
    Scalar::Text(v.into())
}

fn cond(input: &str, op: Op, values: &[Scalar]) -> Condition {
    Condition {
        id: new_id(),
        input: input.into(),
        op,
        values: values.to_vec(),
        arg: None,
    }
}

fn act<const N: usize>(kind: ActionKind, params: [(&str, Scalar); N]) -> Action {
    let mut a = new_action(kind);
    a.params.extend(params.map(|(k, v)| (k.to_string(), v)));
    a
}

fn hud(text: &str, color: &str, size: &str) -> Action {
    act(ActionKind::HudText, [("text", s(text)), ("color", s(color)), ("size", s(size))])
}

fn say(text: &str) -> Action {
    act(ActionKind::Say, [("text", s(text))])
}

fn sound(name: &str) -> Action {
    act(ActionKind::Sound, [("sound", s(name))])
}

pub struct Example {
    pub title: Msg,
    pub description: Msg,
    /// The function, and the buttons / switches it uses.
    pub make: fn() -> (LogicRule, Vec<LogicControl>),
}

fn rule(name: &str, conditions: Vec<Condition>, actions: Vec<Action>) -> LogicRule {
    LogicRule {
        conditions,
        actions,
        ..new_rule(name)
    }
}

pub const EXAMPLES: [Example; 13] = [
    Example {
        title: msg!("Auto Takeoff on the HUD"),
        description: msg!("Armed, in Auto and doing a takeoff command: \"Auto Takeoff\" on the HUD until the takeoff is done"),
        make: || {
            let c = vec![
                cond("armed", Op::Is, &[b(true)]),
                cond("mode", Op::Is, &[s("Auto")]),
                // NAV_TAKEOFF, NAV_VTOL_TAKEOFF
                cond("missionCommand", Op::Is, &[n(22.0), n(84.0)]),
            ];
            (rule("Auto Takeoff", c, vec![hud("Auto Takeoff", "green", "large")]), vec![])
        },
    },
    Example {
        title: msg!("Auto Landing on the HUD and spoken"),
        description: msg!("Executing a land command in Auto: \"Auto Land\" on the HUD, and say \"Landing\" once"),
        make: || {
            // LAND, VTOL_LAND, DO_LAND_START
            let c = vec![
                cond("mode", Op::Is, &[s("Auto")]),
                cond("missionCommand", Op::Is, &[n(21.0), n(85.0), n(189.0)]),
            ];
            (rule("Auto Land", c, vec![hud("Auto Land", "yellow", "large"), say("Landing")]), vec![])
        },
    },
    Example {
        title: msg!("Low battery warning"),
        description: msg!("Battery below 25 % for 5 seconds: red BATTERY LOW on the HUD, spoken once"),
        make: || {
            let c = vec![cond("field:batteryRemaining", Op::Lt, &[n(25.0)])];
            let mut r = rule("Low battery", c, vec![hud("BATTERY LOW", "red", "large"), say("Battery low")]);
            r.hold_sec = 5.0;
            (r, vec![])
        },
    },
    Example {
        title: msg!("Altitude limit (400 ft)"),
        description: msg!("Above 400 ft: red text on the HUD and an alert sound"),
        make: || {
            let c = vec![cond("armed", Op::Is, &[b(true)]), cond("field:altRel", Op::Gt, &[n(400.0 * 0.3048)])];
            (rule("Above 400 ft", c, vec![hud("ABOVE 400 FT", "red", "normal"), sound("alert")]), vec![])
        },
    },
    Example {
        title: msg!("Weak link"),
        description: msg!("Link quality below 60 % for 3 seconds: yellow text on the HUD"),
        make: || {
            let c = vec![cond("connected", Op::Is, &[b(true)]), cond("field:linkQuality", Op::Lt, &[n(60.0)])];
            let mut r = rule("Weak link", c, vec![hud("WEAK LINK", "yellow", "normal")]);
            r.hold_sec = 3.0;
            (r, vec![])
        },
    },
    Example {
        title: msg!("High angle of attack"),
        description: msg!("Angle of attack 9° or more: yellow \"High AOA\" on the HUD while it lasts"),
        make: || {
            let mut r = rule(
                "High AOA",
                vec![cond("field:aoa", Op::Ge, &[n(9.0)])],
                vec![hud("High AOA", "yellow", "normal")],
            );
            r.vehicle_kind = VehicleKind::FixedWing;
            (r, vec![])
        },
    },
    Example {
        title: msg!("Critical battery: offer RTL"),
        description: msg!("Armed with less than 15 % battery for 5 seconds: asks whether to send RTL"),
        make: || {
            let c = vec![cond("armed", Op::Is, &[b(true)]), cond("field:batteryRemaining", Op::Lt, &[n(15.0)])];
            let a = vec![hud("BATTERY CRITICAL", "red", "large"), say("Battery critical"), new_action(ActionKind::Rtl)];
            let mut r = rule("Critical battery RTL", c, a);
            r.hold_sec = 5.0;
            (r, vec![])
        },
    },
    Example {
        title: msg!("Failsafe alarm"),
        description: msg!("The autopilot reports a failsafe: red FAILSAFE on the HUD, alarm sound and spoken"),
        make: || {
            let a = vec![hud("FAILSAFE", "red", "large"), sound("alarm"), say("Failsafe")];
            (rule("Failsafe", vec![cond("failsafe", Op::Is, &[b(true)])], a), vec![])
        },
    },
    Example {
        title: msg!("Fence breach"),
        description: msg!("Outside the geofence: red FENCE BREACH on the HUD and an alarm"),
        make: || {
            let a = vec![hud("FENCE BREACH", "red", "large"), sound("alarm")];
            (rule("Fence breach", vec![cond("fenceBreached", Op::Is, &[b(true)])], a), vec![])
        },
    },
    Example {
        title: msg!("Stay within 2 km of a point"),
        description: msg!("Further than 2 km from a position you set (Meigs Field to start with): warning on the HUD, spoken"),
        make: || {
            let mut c = cond("distFromPoint", Op::Gt, &[n(2000.0)]);
            c.arg = Some("41.8593747, -87.6084718".into());
            let a = vec![hud("OUTSIDE 2 KM", "yellow", "normal"), say("Outside two kilometers")];
            (rule("Outside 2 km", vec![c], a), vec![])
        },
    },
    Example {
        title: msg!("Airspeed sensor failure: turn on airspeed auto-calibration"),
        description: msg!("The autopilot says airspeed sensor 1 failed / is unhealthy: set ARSPD_AUTOCAL to 1 (after asking) and say so"),
        make: || {
            // ArduPilot's words: AP_Airspeed_Health, and AP_Airspeed after a failed calibration.
            let c = vec![cond("message", Op::Contains, &[s("Airspeed sensor 1 failure"), s("Airspeed 1 unhealthy")])];
            let text = s("Airspeed sensor 1 failed (disabled by the autopilot)");
            let a = vec![
                act(ActionKind::SetParam, [("name", s("ARSPD_AUTOCAL")), ("value", n(1.0))]),
                say("Airspeed sensor failed"),
                act(ActionKind::Message, [("text", text), ("level", s("warning")), ("popup", b(true))]),
            ];
            let mut r = rule("Airspeed failure → ARSPD_AUTOCAL", c, a);
            r.vehicle_kind = VehicleKind::FixedWing;
            (r, vec![])
        },
    },
    Example {
        title: msg!("Payload release button"),
        description: msg!("Adds a \"Release\" button (Logic Controls tab on FLIGHT): pressing it sets servo 9 to 1900 µs, after asking"),
        make: || {
            let button = LogicControl::new(new_id(), "Release", ControlType::Button);
            let c = vec![cond(&format!("ctrl:{}", button.id), Op::Is, &[b(true)])];
            let a = vec![act(ActionKind::SetServo, [("servo", n(9.0)), ("pwm", n(1900.0))]), say("Release")];
            (rule("Payload release", c, a), vec![button])
        },
    },
    Example {
        title: msg!("Loiter hold switch"),
        description: msg!("Adds a \"Hold\" switch: turning it on changes to Loiter, turning it off goes back to Auto (each asks first)"),
        make: || {
            let hold = LogicControl::new(new_id(), "Hold", ControlType::Switch);
            let c = vec![cond(&format!("ctrl:{}", hold.id), Op::Is, &[b(true)])];
            let mut back = act(ActionKind::SetMode, [("mode", s("Auto"))]);
            back.when = When::End;
            let a = vec![act(ActionKind::SetMode, [("mode", s("Loiter"))]), back, hud("HOLD", "cyan", "normal")];
            (rule("Loiter hold", c, a), vec![hold])
        },
    },
];

/// Buttons and switches to start from (src/system/ButtonsSwitches.tsx).
type Template = (Msg, fn() -> LogicControl);

pub const TEMPLATES: [Template; 5] = [
    (msg!("Reboot autopilot"), || LogicControl {
        confirm: PressConfirm::Hold,
        actions: vec![act(ActionKind::Command, [("command", n(246.0)), ("p1", n(1.0))])],
        ..LogicControl::new(new_id(), "Reboot autopilot", ControlType::Button)
    }),
    (msg!("Flight mode button"), || LogicControl {
        actions: vec![act(ActionKind::SetMode, [("mode", s("Loiter"))])],
        ..LogicControl::new(new_id(), "Loiter", ControlType::Button)
    }),
    (msg!("Go to a waypoint"), || LogicControl {
        actions: vec![act(ActionKind::GotoWp, [("seq", n(1.0))])],
        ..LogicControl::new(new_id(), "Go to WP 1", ControlType::Button)
    }),
    (msg!("Take a picture"), || LogicControl {
        confirm: PressConfirm::None,
        actions: vec![act(ActionKind::Command, [("command", n(203.0)), ("p5", n(1.0))])],
        ..LogicControl::new(new_id(), "Camera", ControlType::Button)
    }),
    (msg!("Relay switch"), || LogicControl {
        confirm: PressConfirm::None,
        actions: vec![act(ActionKind::SetRelay, [("relay", n(0.0)), ("state", s("on"))])],
        off_actions: vec![act(ActionKind::SetRelay, [("relay", n(0.0)), ("state", s("off"))])],
        ..LogicControl::new(new_id(), "Lights", ControlType::Switch)
    }),
];

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_ui::units::METRIC;

    #[test]
    fn examples_use_only_what_there_is() {
        for e in &EXAMPLES {
            let (r, controls) = (e.make)();
            for c in &r.conditions {
                assert!(is_known(&c.input, &[], &controls), "{:?}: {}", e.title, c.input);
            }
            for a in &r.actions {
                let def = catalog::action(a.kind);
                assert!(a.params.keys().all(|k| def.params.iter().any(|p| p.key == *k)), "{:?}", e.title);
            }
        }
    }

    #[test]
    fn a_function_reads_as_a_sentence() {
        let (r, controls) = (EXAMPLES[2].make)();
        let inputs = all_inputs(std::slice::from_ref(&r), &controls);
        let modes = mode_choices(Some(Firmware::ArduCopter));
        assert_eq!(modes[0].group, "Copter");
        assert_eq!(
            summary(&r, &inputs, &controls, &modes, &METRIC),
            "When Battery Left is below 25 % for 5 s: show \"BATTERY LOW\" on the HUD, say \"Battery low\"."
        );
        let (r, controls) = (EXAMPLES[12].make)();
        let inputs = all_inputs(std::slice::from_ref(&r), &controls);
        assert_eq!(
            summary(&r, &inputs, &controls, &modes, &METRIC),
            "When Switch \"Hold\" is on: change mode to Loiter, show \"HOLD\" on the HUD; when it stops: change mode to Auto."
        );
        let (r, _) = (EXAMPLES[3].make)();
        let feet = METRIC.with(Quantity::Alt, "ft");
        assert!(summary(&r, &inputs, &[], &modes, &feet).contains("is above 400 ft"));
    }
}
