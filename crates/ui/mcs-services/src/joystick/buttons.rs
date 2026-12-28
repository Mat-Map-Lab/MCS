//! Device buttons bound to Actions tab buttons (src/joystick/padActions.ts): what each does, and
//! how it asks first. A press is a click on that button, with its confirmation:
//! - Click twice: press again within 3 s;
//! - Click, then hold: hold the device button (letting go cancels);
//! - Confirm window: answered in MCS's window.
//!
//! Plain logic: the thread that runs it is in engine.rs.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use mcs_logic::catalog;
use mcs_logic::model::{ControlType, LogicControl, PressConfirm};
use mcs_mission::mission_commands;
use mcs_vehicle::modes::{self, Firmware};
use mcs_vehicle::vehicle::VehicleState;

use mcs_ui::confirm_styles::{Mode, Style};

const DOUBLE: Duration = Duration::from_millis(3000);
const QUICK_SLOTS: usize = 7;

/// QUICK_MODES in src/panels/actions/actionTiles.tsx.
fn quick_modes(fw: Firmware) -> &'static [&'static str] {
    match fw {
        Firmware::ArduPlane => &["Auto", "Loiter", "RTL", "FBWA", "Manual", "QLoiter", "QLand"],
        Firmware::ArduCopter => &["Auto", "Loiter", "RTL", "AltHold", "Stabilize", "Land", "Brake"],
        Firmware::ArduRover => &["Auto", "Hold", "RTL", "Manual", "Loiter"],
        Firmware::ArduSub => &["Manual", "Stabilize", "AltHold", "Surface"],
        Firmware::Px4 | Firmware::Unknown => &[],
    }
}

/// The Actions tab buttons a device button can press (the others need a value), by the app's ids.
pub fn items(controls: &[LogicControl]) -> Vec<(String, String)> {
    let one = |id: &str, label: &str| (id.to_string(), label.to_string());
    let mut all = vec![
        one("arm", tr!("Arm / Disarm")),
        one("safety", tr!("Safety switch")),
        one("reboot", tr!("Reboot Vehicle")),
    ];
    all.extend((0..QUICK_SLOTS).map(|i| (format!("mode:quick:{i}"), tr!("Quick mode {n}", n = i + 1))));
    all.extend([
        one("wpPrev", tr!("Execute Previous WP")),
        one("wpNext", tr!("Execute Next WP")),
        one("restartMission", tr!("Restart Mission")),
    ]);
    all.extend(controls.iter().map(|c| (format!("control:{}", c.id), name_of(c).to_string())));
    all
}

/// The mode of an item that sets one named mode (not a quick slot).
pub fn fixed_mode(item: &str) -> Option<&str> {
    item.strip_prefix("mode:").filter(|m| !m.starts_with("quick:"))
}

fn name_of(c: &LogicControl) -> &str {
    if c.name.is_empty() { tr!("(unnamed)") } else { &c.name }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    Now,
    Twice,
    Hold(Duration),
    Dialog,
}

/// What is carried out.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    Arm(bool),
    /// The safety switch: true makes the servos live.
    Servos(bool),
    Reboot,
    Rtl,
    Mode(u32),
    /// The vehicle's own numbering.
    SetCurrent(u16),
    RestartMission,
    Press(String),
    Toggle(String),
}

/// For Messages, which are in English, and the same on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub english: String,
    pub shown: String,
}

impl Said {
    pub fn new(english: impl Into<String>, shown: impl Into<String>) -> Self {
        Self {
            english: english.into(),
            shown: shown.into(),
        }
    }

    fn name(name: &str) -> Self {
        Self::new(name, name)
    }
}

impl From<Msg> for Said {
    fn from(m: Msg) -> Self {
        Self::new(m.english(), m.tr())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub label: Said,
    pub question: String,
    pub how: How,
    pub allow_armed: bool,
    pub run: Run,
}

fn action(label: impl Into<Said>, question: impl Into<String>, how: How, run: Run) -> Action {
    Action {
        label: label.into(),
        question: question.into(),
        how,
        allow_armed: true,
        run,
    }
}

/// What an item needs to know besides the vehicle's state.
pub struct Known<'a> {
    pub controls: &'a [LogicControl],
    pub switch_on: &'a dyn Fn(&str) -> bool,
    /// The command of the vehicle's mission item with this number.
    pub mission_command: &'a dyn Fn(u16) -> Option<u16>,
    /// How a button of the Actions tab asks (SETTINGS > Confirmations).
    pub style: &'a dyn Fn(&str) -> Style,
}

/// What `item` does for this vehicle now, or why it can't.
pub fn action_for(item: &str, v: &VehicleState, known: &Known<'_>) -> Result<Action, Said> {
    // Asks as chosen for the button `id`.
    let styled = |id: &str, a: Action| {
        let s = (known.style)(id);
        let how = match s.mode {
            _ if s.only_armed && !v.armed => How::Now,
            Mode::None => How::Now,
            Mode::Double => How::Twice,
            Mode::Hold => How::Hold(Duration::from_millis(s.hold_ms.into())),
            Mode::Dialog => How::Dialog,
        };
        Action {
            how,
            allow_armed: s.allow_armed,
            ..a
        }
    };
    if let Some(mode) = item.strip_prefix("mode:") {
        let name = match mode.strip_prefix("quick:") {
            Some(n) => n.parse::<usize>().ok().and_then(|n| quick_modes(v.firmware).get(n)).copied(),
            None => Some(mode),
        };
        let fw = v.firmware;
        let firmware = format!("{fw:?}");
        let name = name.ok_or_else(|| Said::new(format!("{firmware} has no such mode"), tr!("{firmware} has no such mode", firmware)))?;
        let m = modes::modes(fw).iter().find(|m| m.name.eq_ignore_ascii_case(name));
        let m = m.ok_or_else(|| Said::new(format!("{firmware} has no {name} mode"), tr!("{firmware} has no {name} mode", firmware, name)))?;
        return Ok(if m.name == "RTL" {
            styled("rtl", action(Said::name("RTL"), tr!("{name}?", name = "RTL"), How::Now, Run::Rtl))
        } else {
            action(Said::name(m.name), tr!("{name}?", name = m.name), How::Now, Run::Mode(m.number))
        });
    }
    if let Some(id) = item.strip_prefix("control:") {
        let c = known.controls.iter().find(|c| c.id == id);
        let c = c.ok_or(msg!("its button / switch was deleted (SETTINGS > Buttons & Switches)"))?;
        // It asks only when what it is about to do sends something to the vehicle.
        let button = c.kind == ControlType::Button;
        let next = if button || !(known.switch_on)(id) { &c.actions } else { &c.off_actions };
        let how = match c.confirm {
            _ if !next.iter().any(|a| catalog::action(a.kind).vehicle) => How::Now,
            PressConfirm::None => How::Now,
            PressConfirm::Double => How::Twice,
            PressConfirm::Hold => How::Hold(Duration::from_millis(c.hold_ms.into())),
            PressConfirm::Dialog => How::Dialog,
        };
        let run = if button { Run::Press(id.into()) } else { Run::Toggle(id.into()) };
        return Ok(Action {
            allow_armed: c.allow_armed,
            ..action(Said::name(name_of(c)), tr!("{name}?", name = c.name), how, run)
        });
    }
    match item {
        "arm" if v.armed => Ok(styled(
            "disarm",
            action(msg!("button: disarm the vehicle" => "Disarm"), tr!("Disarm?"), How::Now, Run::Arm(false)),
        )),
        "arm" => Ok(styled(
            "arm",
            action(msg!("button: arm the vehicle" => "Arm"), tr!("Arm?"), How::Now, Run::Arm(true)),
        )),
        "safety" => match v.outputs_active {
            None => Err(msg!("the vehicle doesn't report a safety switch").into()),
            Some(true) => Ok(styled(
                "servosSafe",
                action(msg!("Safe the servos"), tr!("Safe the servos?"), How::Now, Run::Servos(false)),
            )),
            Some(false) => Ok(styled(
                "servosLive",
                action(msg!("Make servos live"), tr!("Make servos live?"), How::Now, Run::Servos(true)),
            )),
        },
        "reboot" => Ok(styled(
            "rebootVehicle",
            action(msg!("Reboot Vehicle"), tr!("Reboot now?"), How::Now, Run::Reboot),
        )),
        "wpPrev" | "wpNext" | "restartMission" => {
            let a = waypoint(item, v, known.mission_command)?;
            Ok(if item == "restartMission" { styled(item, a) } else { a })
        }
        _ => Err(msg!("a joystick button can't press that button").into()),
    }
}

fn waypoint(item: &str, v: &VehicleState, command: &dyn Fn(u16) -> Option<u16>) -> Result<Action, Said> {
    // ArduPilot's item 0 is home.
    let first = u16::from(v.firmware != Firmware::Px4);
    if command(first).is_none() {
        return Err(msg!("no mission read from the vehicle").into());
    }
    let current = Some(v.current_wp).filter(|w| *w >= first && command(*w).is_some());
    let (to, end) = match item {
        "restartMission" => (Some(first), msg!("no mission read from the vehicle")),
        "wpNext" => (current.map_or(Some(first), |w| w.checked_add(1)), msg!("already at the last item")),
        _ => (
            current.and_then(|w| w.checked_sub(1)).filter(|w| *w >= first),
            msg!("already at the first item"),
        ),
    };
    let (to, id) = to.and_then(|w| Some((w, command(w)?))).ok_or(end)?;
    let name = mission_commands::command(id).map_or_else(|| format!("CMD {id}"), |c| c.name.into());
    let n = to - first + 1;
    Ok(if item == "restartMission" {
        action(msg!("Restart Mission"), tr!("Restart from 1?"), How::Now, Run::RestartMission)
    } else {
        let what = Said::new(format!("Set current to {n} - {name}"), tr!("Set current to {n} - {command}", n, command = name));
        let question = tr!("Set current to {n} - {command}?", n, command = name);
        action(what, question, How::Now, Run::SetCurrent(to))
    })
}

/// A device's button: (PadInfo.id, index).
pub type Key = (String, u16);

/// What a press leads to.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    Run(Action),
    Tell(String),
    Refuse(Said),
    Ask(Action),
}

struct Hold {
    until: Instant,
    action: Action,
}

/// Buttons waiting for a second press, or held.
#[derive(Default)]
pub struct Presses {
    waiting: HashMap<Key, (String, Instant)>,
    holding: HashMap<Key, Hold>,
}

pub fn disarmed_only(label: &Said) -> Said {
    Said::new(
        format!(
            "{}: not done, it works only while the vehicle is disarmed (SETTINGS › Confirmations)",
            label.english
        ),
        tr!(
            "{label}: not done, it works only while the vehicle is disarmed (SETTINGS › Confirmations)",
            label = label.shown
        ),
    )
}

impl Presses {
    /// The joystick turned off: whatever a button started is dropped.
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.holding.clear();
    }

    pub fn press(&mut self, key: Key, name: &str, item: &str, a: Action, armed: bool, now: Instant) -> Step {
        if armed && !a.allow_armed {
            return Step::Refuse(disarmed_only(&a.label));
        }
        match a.how {
            How::Now => Step::Run(a),
            How::Dialog => Step::Ask(a),
            How::Twice => {
                if self.waiting.remove(&key).is_some_and(|(i, until)| i == item && now <= until) {
                    return Step::Run(a);
                }
                self.waiting.insert(key, (item.into(), now + DOUBLE));
                Step::Tell(tr!("{confirmLabel} Press {name} again", confirmLabel = a.question, name))
            }
            How::Hold(d) => {
                let text = tr!(
                    "{confirmLabel} Keep holding {name} for {seconds} s",
                    confirmLabel = a.question,
                    name,
                    seconds = format!("{:.1}", d.as_secs_f32())
                );
                self.holding.insert(key, Hold { until: now + d, action: a });
                Step::Tell(text)
            }
        }
    }

    pub fn release(&mut self, key: &Key, name: &str) -> Step {
        match self.holding.remove(key) {
            Some(_) => Step::Tell(tr!("{name} let go: cancelled", name)),
            None => Step::Nothing,
        }
    }

    /// When the next hold is long enough.
    pub fn next(&self) -> Option<Instant> {
        self.holding.values().map(|h| h.until).min()
    }

    /// A button held long enough.
    pub fn held(&mut self, now: Instant) -> Option<Action> {
        let key = self.holding.iter().find(|(_, h)| h.until <= now)?.0.clone();
        self.holding.remove(&key).map(|h| h.action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_ui::confirm_styles::Styles;

    const NOTHING: Known<'static> = Known {
        controls: &[],
        switch_on: &|_| false,
        mission_command: &|_| None,
        style: &|id| Styles::default().get(id),
    };
    const HOLD: Duration = Duration::from_millis(3000);

    fn plane() -> VehicleState {
        let mut v = VehicleState::new(1, 1);
        v.firmware = Firmware::ArduPlane;
        v
    }

    fn a() -> Key {
        ("xinput:0".into(), 0)
    }

    #[test]
    fn the_quick_modes_exist() {
        for fw in [Firmware::ArduPlane, Firmware::ArduCopter, Firmware::ArduRover, Firmware::ArduSub] {
            for i in 0..quick_modes(fw).len() {
                let mut v = plane();
                v.firmware = fw;
                assert!(action_for(&format!("mode:quick:{i}"), &v, &NOTHING).is_ok(), "{fw:?} {i}");
            }
        }
    }

    #[test]
    fn a_second_press_within_3_s_arms() {
        let (mut p, now) = (Presses::default(), Instant::now());
        let arm = action_for("arm", &plane(), &NOTHING).unwrap();
        let later = |ms| now + Duration::from_millis(ms);
        assert!(matches!(p.press(a(), "A", "arm", arm.clone(), false, now), Step::Tell(t) if t == "Arm? Press A again"));
        assert!(
            matches!(p.press(a(), "A", "arm", arm.clone(), false, later(4000)), Step::Tell(_)),
            "too late: asks again"
        );
        assert_eq!(p.press(a(), "A", "arm", arm.clone(), false, later(4500)), Step::Run(arm.clone()));
        assert!(
            matches!(p.press(a(), "A", "arm", arm.clone(), false, later(4600)), Step::Tell(_)),
            "asks every time"
        );
        p.clear();
        assert!(matches!(p.press(a(), "A", "arm", arm, false, later(4700)), Step::Tell(_)), "turned off between");
    }

    #[test]
    fn asks_as_chosen_for_the_button() {
        let mut chosen = Styles::default();
        let style = |mode, allow_armed| Style {
            mode,
            hold_ms: 1200,
            allow_armed,
            only_armed: false,
        };
        chosen.set("rtl", style(Mode::Hold, true));
        chosen.set("arm", style(Mode::Dialog, true));
        chosen.set("rebootVehicle", style(Mode::None, false));
        let known = Known {
            style: &|id| chosen.get(id),
            ..NOTHING
        };
        let how = |item: &str| action_for(item, &plane(), &known).unwrap().how;
        assert_eq!(how("mode:RTL"), How::Hold(Duration::from_millis(1200)));
        assert_eq!((how("arm"), how("mode:Loiter")), (How::Dialog, How::Now));
        let reboot = action_for("reboot", &plane(), &known).unwrap();
        assert!(matches!(
            Presses::default().press(a(), "A", "reboot", reboot, true, Instant::now()),
            Step::Refuse(_)
        ));
    }

    #[test]
    fn a_hold_runs_only_when_held_long_enough() {
        let (mut p, now) = (Presses::default(), Instant::now());
        let mut v = plane();
        v.outputs_active = Some(true);
        let safe = action_for("safety", &v, &NOTHING).unwrap();
        p.press(a(), "A", "safety", safe.clone(), true, now);
        assert!(p.held(now + HOLD / 2).is_none());
        assert_eq!(p.release(&a(), "A"), Step::Tell("A let go: cancelled".into()));
        assert!(p.held(now + HOLD * 2).is_none() && p.next().is_none());
        p.press(a(), "A", "safety", safe.clone(), true, now);
        assert_eq!(p.held(now + HOLD), Some(safe));
        assert!(p.held(now + HOLD).is_none(), "once");
    }

    #[test]
    fn the_users_buttons_ask_only_for_what_goes_to_the_vehicle() {
        let mut c = LogicControl::new("x", "Lights", ControlType::Switch);
        c.confirm = PressConfirm::Hold;
        c.allow_armed = false;
        let on = |c: &LogicControl| {
            let known = Known {
                controls: std::slice::from_ref(c),
                ..NOTHING
            };
            action_for("control:x", &plane(), &known)
        };
        assert_eq!(on(&c).unwrap().how, How::Now);
        c.actions.push(mcs_logic::model::Action {
            id: "1".into(),
            kind: mcs_logic::model::ActionKind::SetRelay,
            when: Default::default(),
            params: Default::default(),
        });
        let act = on(&c).unwrap();
        assert_eq!((act.how, act.run.clone()), (How::Hold(HOLD), Run::Toggle("x".into())));
        let refused = Presses::default().press(a(), "A", "control:x", act, true, Instant::now());
        assert!(matches!(refused, Step::Refuse(t) if t.english.contains("only while the vehicle is disarmed")));
        assert!(action_for("control:y", &plane(), &NOTHING).unwrap_err().english.contains("deleted"));
    }

    #[test]
    fn waypoints_stay_inside_the_mission() {
        let command = |w: u16| (1..=3).contains(&w).then_some(16);
        let at = |item: &str, wp: u16| {
            let known = Known {
                mission_command: &command,
                ..NOTHING
            };
            let mut v = plane();
            v.current_wp = wp;
            action_for(item, &v, &known).map(|a| a.run).map_err(|e| e.english)
        };
        assert_eq!(at("wpNext", 0), Ok(Run::SetCurrent(1)));
        assert_eq!(at("wpNext", 1), Ok(Run::SetCurrent(2)));
        assert_eq!(at("wpPrev", 2), Ok(Run::SetCurrent(1)));
        assert_eq!(at("wpPrev", 1), Err("already at the first item".into()));
        assert_eq!(at("wpNext", 3), Err("already at the last item".into()));
        assert_eq!(at("restartMission", 3), Ok(Run::RestartMission));
        assert!(action_for("wpNext", &plane(), &NOTHING).unwrap_err().english.contains("no mission"));
    }
}
