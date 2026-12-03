//! Behaviour of the engine (ported from the UI engine's tests, plus what only a step-based
//! engine can promise: chains settle in one step, loops can't spin).

use std::time::{Duration, Instant};

use super::*;
use crate::catalogue::{Context, asks_first};
use crate::model::*;
use mcs_core::vehicle::VehicleState;

fn s(x: &str) -> Scalar {
    Scalar::Text(x.into())
}
fn n(x: f64) -> Scalar {
    Scalar::Number(x)
}
fn b(x: bool) -> Scalar {
    Scalar::Bool(x)
}

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn id() -> String {
    format!("t{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

fn cond(input: &str, op: Op, values: Vec<Scalar>) -> Condition {
    Condition { id: id(), input: input.into(), op, values, arg: None }
}
fn act(kind: ActionKind, params: &[(&str, Scalar)], when: When) -> Action {
    Action { id: id(), kind, when, params: params.iter().map(|(k, v)| ((*k).into(), v.clone())).collect() }
}
fn servo(pwm: f64) -> Action {
    act(ActionKind::SetServo, &[("servo", n(9.0)), ("pwm", n(pwm))], When::Start)
}
fn rule(conditions: Vec<Condition>, actions: Vec<Action>) -> LogicRule {
    LogicRule {
        id: id(),
        name: "test rule".into(),
        enabled: true,
        confirm: false,
        match_: Match::All,
        conditions,
        hold_sec: 0.0,
        actions,
    }
}
fn low() -> Condition {
    cond("field:batteryRemaining", Op::Lt, vec![n(20.0)])
}

/// A connected ArduPlane in Auto; battery as given (-1 = unknown).
fn ctx(battery: i8) -> Context {
    ctx_with(|v| v.battery_remaining = battery)
}
fn ctx_with(f: impl FnOnce(&mut VehicleState)) -> Context {
    let mut v = VehicleState::new(1, 1);
    v.mode_name = "Auto".into();
    v.battery_remaining = 80;
    f(&mut v);
    Context { v: Some(v.snapshot()), ..Default::default() }
}

fn engine(rules: Vec<LogicRule>) -> Engine {
    let mut e = Engine::default();
    e.set_rules(rules);
    e
}
fn pwms(runs: &[Run]) -> Vec<f64> {
    runs.iter().map(|r| r.action.number("pwm")).collect()
}

fn judge(input: &str, op: Op, values: Vec<Scalar>, c: &Context) -> ConditionLive {
    let r = rule(vec![cond(input, op, values)], vec![]);
    let e = engine(vec![r.clone()]);
    e.eval(&r.conditions[0], c)
}

// ------------------------------------------------------------------ conditions

#[test]
fn number_operators() {
    let cases: &[(Op, &[f64], i8, bool)] = &[
        (Op::Lt, &[20.0], 19, true),
        (Op::Lt, &[20.0], 20, false),
        (Op::Le, &[20.0], 20, true),
        (Op::Le, &[20.0], 21, false),
        (Op::Gt, &[20.0], 21, true),
        (Op::Gt, &[20.0], 20, false),
        (Op::Ge, &[20.0], 20, true),
        (Op::Ge, &[20.0], 19, false),
        (Op::Between, &[10.0, 20.0], 10, true),
        (Op::Between, &[10.0, 20.0], 20, true),
        (Op::Between, &[10.0, 20.0], 21, false),
        (Op::Between, &[20.0, 10.0], 15, true), // limits the wrong way round still work
        (Op::Between, &[10.0], 10, false),      // a missing limit never matches
    ];
    for (op, values, pct, ok) in cases {
        let got = judge("field:batteryRemaining", *op, values.iter().map(|x| n(*x)).collect(), &ctx(*pct));
        assert_eq!(got.ok, *ok, "battery {op:?} {values:?} at {pct}");
    }
}

#[test]
fn unknown_values_are_never_true() {
    for op in [Op::Lt, Op::Gt, Op::Le, Op::Ge, Op::Between] {
        let got = judge("field:batteryRemaining", op, vec![n(0.0), n(100.0)], &ctx(-1));
        assert_eq!(got, ConditionLive { ok: false, value: None });
    }
    let none = Context::default();
    assert_eq!(judge("field:batteryRemaining", Op::Lt, vec![n(20.0)], &none), ConditionLive { ok: false, value: None });
    assert_eq!(judge("no such input", Op::Is, vec![b(true)], &ctx(80)).ok, false);
    assert_eq!(judge("rule:gone", Op::Is, vec![b(true)], &ctx(80)).ok, false, "deleted function");
    assert_eq!(judge("ctrl:gone", Op::Is, vec![b(true)], &ctx(80)).ok, false, "deleted button");
}

#[test]
fn booleans_choices_text() {
    let armed = ctx_with(|v| v.armed = true);
    assert!(judge("armed", Op::Is, vec![b(true)], &armed).ok);
    assert!(!judge("armed", Op::Is, vec![b(false)], &armed).ok);
    assert!(judge("armed", Op::Is, vec![], &armed).ok, "no value = true");
    assert!(judge("mode", Op::Is, vec![s("guided"), s("AUTO")], &armed).ok, "any of several, any case");
    assert!(!judge("mode", Op::IsNot, vec![s("Auto")], &armed).ok);
    assert!(judge("gpsFix", Op::AtLeast, vec![n(1.0)], &armed).ok);
    assert!(!judge("gpsFix", Op::AtLeast, vec![n(3.0)], &armed).ok);

    let msgs = Context { messages: vec!["PreArm:  Battery   low".into()], ..ctx(80) };
    assert!(judge("message", Op::Contains, vec![s(""), s("battery low")], &msgs).ok);
    assert!(!judge("message", Op::Contains, vec![s("")], &msgs).ok, "empty phrases never match");
    assert!(!judge("message", Op::Contains, vec![s("gps")], &ctx(80)).ok, "no messages");
}

#[test]
fn distance_from_a_point() {
    let at = ctx_with(|v| {
        v.has_position = true;
        v.lat = 41.87;
        v.lon = -87.61;
    });
    let near = |arg: &str, c: &Context| {
        let mut k = cond("distFromPoint", Op::Lt, vec![n(1.0)]);
        k.arg = Some(arg.into());
        engine(vec![]).eval(&k, c).ok
    };
    assert!(near("41.87, -87.61", &at));
    assert!(!near("not a point", &at));
    assert!(!near("41.87, -87.61", &ctx(80)), "no position");
}

#[test]
fn which_actions_ask_first() {
    use ActionKind as K;
    assert!(asks_first(true, K::SetServo));
    assert!(!asks_first(false, K::SetServo));
    assert!(asks_first(false, K::Arm) && asks_first(false, K::Disarm), "arm / disarm always ask");
    assert!(!asks_first(true, K::ReadMission), "reading never asks");
    assert!(!asks_first(true, K::Message), "UI actions never ask");
}

// ------------------------------------------------------------------ activation

#[test]
fn runs_once_when_active_never_while_it_stays_active() {
    let mut e = engine(vec![rule(vec![low()], vec![servo(1900.0)])]);
    let t = Instant::now();
    assert!(e.step(&ctx(80), t).is_empty());
    assert_eq!(pwms(&e.step(&ctx(15), t)), [1900.0]);
    for i in 0..100 {
        assert!(e.step(&ctx(15 - (i % 3)), t + Duration::from_millis(100 * i as u64)).is_empty());
    }
}

#[test]
fn hold_time_and_its_restart() {
    let mut r = rule(vec![low()], vec![servo(1900.0)]);
    r.hold_sec = 3.0;
    let mut e = engine(vec![r]);
    let t = Instant::now();
    let at = |ms: u64| t + Duration::from_millis(ms);
    assert!(e.step(&ctx(15), at(0)).is_empty());
    assert!(e.step(&ctx(15), at(2000)).is_empty());
    assert!(e.step(&ctx(25), at(2500)).is_empty(), "dropped out: hold restarts");
    assert!(e.step(&ctx(15), at(3000)).is_empty());
    assert!(e.step(&ctx(15), at(5900)).is_empty());
    assert_eq!(e.step(&ctx(15), at(6000)).len(), 1);
}

#[test]
fn repeat_guards() {
    let mut e = engine(vec![rule(
        vec![low()],
        vec![servo(1900.0), act(ActionKind::Say, &[("text", s("low"))], When::Start)],
    )]);
    let t = Instant::now();
    let at = |s: u64| t + Duration::from_secs(s);
    assert_eq!(e.step(&ctx(15), at(0)).len(), 2);
    e.step(&ctx(25), at(1));
    assert!(e.step(&ctx(15), at(2)).is_empty(), "within 5 s: nothing");
    e.step(&ctx(25), at(3));
    let r = e.step(&ctx(15), at(10));
    assert_eq!(r.iter().map(|r| r.action.kind).collect::<Vec<_>>(), [ActionKind::Say], "say again, servo not (30 s)");
    e.step(&ctx(25), at(11));
    assert_eq!(e.step(&ctx(15), at(31)).len(), 2);
}

#[test]
fn a_button_press_skips_the_repeat_guard_and_is_true_for_a_moment() {
    let mut e = engine(vec![rule(vec![cond("ctrl:b1", Op::Is, vec![b(true)])], vec![servo(1900.0)])]);
    e.set_controls(vec![LogicControl { id: "b1".into(), name: "Drop".into(), kind: ControlType::Button }]);
    let t = Instant::now();
    let at = |ms: u64| t + Duration::from_millis(ms);
    assert!(e.press("b1", at(0)));
    assert_eq!(e.step(&ctx(80), at(0)).len(), 1);
    assert!(e.is_active(&e.rules()[0].id.clone()));
    e.step(&ctx(80), at(BUTTON.as_millis() as u64));
    assert!(!e.is_active(&e.rules()[0].id.clone()), "released after BUTTON");
    e.press("b1", at(1000));
    assert_eq!(e.step(&ctx(80), at(1000)).len(), 1, "pressed again within 30 s: sent again");
    assert!(!e.press("nope", at(0)));
}

#[test]
fn end_actions_but_not_when_disabled_or_deleted() {
    let r = rule(vec![low()], vec![servo(1900.0), act(ActionKind::SetServo, &[("servo", n(9.0)), ("pwm", n(1100.0))], When::End)]);
    let mut e = engine(vec![r.clone()]);
    let t = Instant::now();
    assert_eq!(pwms(&e.step(&ctx(15), t)), [1900.0]);
    assert_eq!(pwms(&e.step(&ctx(25), t)), [1100.0]);

    let mut e = engine(vec![r.clone()]);
    e.step(&ctx(15), t);
    e.set_rules(vec![LogicRule { enabled: false, ..r.clone() }]);
    assert!(e.step(&ctx(15), t).is_empty(), "disabled: no end actions");
    assert!(!e.is_active(&r.id));

    let mut e = engine(vec![r.clone()]);
    e.step(&ctx(15), t);
    e.set_rules(vec![]);
    assert!(e.step(&ctx(25), t).is_empty(), "deleted: no end actions");
}

#[test]
fn match_any_and_all_and_no_conditions() {
    let armed = cond("armed", Op::Is, vec![b(true)]);
    let any = LogicRule { match_: Match::Any, ..rule(vec![low(), armed.clone()], vec![]) };
    let all = rule(vec![low(), armed], vec![]);
    let none = rule(vec![], vec![servo(1.0)]);
    let mut e = engine(vec![any.clone(), all.clone(), none.clone()]);
    assert!(e.step(&ctx(15), Instant::now()).is_empty());
    assert!(e.is_active(&any.id));
    assert!(!e.is_active(&all.id));
    assert!(!e.is_active(&none.id), "no conditions = never");
}

#[test]
fn chains_settle_in_one_step_whatever_the_order() {
    // c ← b ← a (each "the previous one is active"), listed backwards.
    let a = rule(vec![low()], vec![]);
    let b_ = rule(vec![cond(&format!("rule:{}", a.id), Op::Is, vec![b(true)])], vec![]);
    let c = rule(vec![cond(&format!("rule:{}", b_.id), Op::Is, vec![b(true)])], vec![servo(1900.0)]);
    let mut e = engine(vec![c.clone(), b_.clone(), a.clone()]);
    assert_eq!(e.step(&ctx(15), Instant::now()).len(), 1);
    assert!(e.is_active(&c.id));
}

#[test]
fn a_loop_of_functions_cannot_spin() {
    // a: "b is not active"; b: "a is active". Each may change once per step.
    let mut a = rule(vec![], vec![act(ActionKind::Say, &[("text", s("a"))], When::Start)]);
    let mut b_ = rule(vec![], vec![]);
    a.conditions = vec![cond(&format!("rule:{}", b_.id), Op::Is, vec![b(false)])];
    b_.conditions = vec![cond(&format!("rule:{}", a.id), Op::Is, vec![b(true)])];
    let mut e = engine(vec![a, b_]);
    let t = Instant::now();
    for i in 0..10 {
        assert!(e.step(&ctx(80), t + Duration::from_millis(50 * i)).len() <= 1);
    }
}

#[test]
fn set_switch_actions_take_effect_in_the_same_step() {
    let sw = LogicControl { id: "s1".into(), name: "Hold".into(), kind: ControlType::Switch };
    let setter = rule(vec![low()], vec![act(ActionKind::SetSwitch, &[("control", s("s1")), ("state", s("on"))], When::Start)]);
    let follower = rule(vec![cond("ctrl:s1", Op::Is, vec![b(true)])], vec![servo(1900.0)]);
    let mut e = engine(vec![follower.clone(), setter]);
    e.set_controls(vec![sw]);
    let runs = e.step(&ctx(15), Instant::now());
    assert_eq!(runs.len(), 2);
    assert_eq!(e.switches().get("s1"), Some(&true));
    assert!(e.is_active(&follower.id));
    assert!(e.set_switch("s1", "toggle"));
    assert_eq!(e.switches().get("s1"), Some(&false));
    assert!(!e.set_switch("s1", "off"), "already off");
}

#[test]
fn an_open_question_blocks_repeats_and_the_guard_counts_from_the_answer() {
    let r = rule(vec![low()], vec![servo(1900.0)]);
    let aid = r.actions[0].id.clone();
    let mut e = engine(vec![r]);
    let t = Instant::now();
    let at = |s: u64| t + Duration::from_secs(s);
    assert_eq!(e.step(&ctx(15), at(0)).len(), 1);
    e.begin_ask(&aid);
    e.step(&ctx(25), at(40));
    assert!(e.step(&ctx(15), at(41)).is_empty(), "question still open");
    e.end_ask(&aid, at(45));
    e.step(&ctx(25), at(50));
    assert!(e.step(&ctx(15), at(60)).is_empty(), "30 s from the answer");
    e.step(&ctx(25), at(70));
    assert_eq!(e.step(&ctx(15), at(76)).len(), 1);
}

#[test]
fn hud_texts_of_active_functions_in_order() {
    let hud = |text: &str, color: &str| act(ActionKind::HudText, &[("text", s(text)), ("color", s(color)), ("size", s("large"))], When::Start);
    let r1 = rule(vec![low()], vec![hud("LOW", "red"), hud("  ", "red")]);
    let r2 = rule(vec![cond("armed", Op::Is, vec![b(true)])], vec![hud("ARMED", "green")]);
    let mut e = engine(vec![r1, r2]);
    assert!(e.step(&ctx(15), Instant::now()).is_empty(), "HUD texts are not one-off actions");
    assert_eq!(e.hud_texts(), vec![HudText { text: "LOW".into(), color: "red".into(), large: true }]);
}

#[test]
fn live_values_for_the_editor() {
    let r = rule(vec![low()], vec![]);
    let cid = r.conditions[0].id.clone();
    let mut e = engine(vec![LogicRule { enabled: false, ..r.clone() }]);
    e.step(&ctx(15), Instant::now());
    assert_eq!(e.live()[&r.id][&cid], ConditionLive { ok: true, value: Some(n(15.0)) }, "disabled functions too");
}
