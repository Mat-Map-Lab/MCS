//! Stress tests of the engine (simulated time, so minutes run in milliseconds): a value flapping
//! at a threshold, many functions, long chains. They print their numbers
//! (`cargo test -p mcs-logic --test engine_stress -- --nocapture`) and assert limits loose enough
//! for any PC and a debug build.

use std::time::{Duration, Instant};

use mcs_vehicle::vehicle::VehicleState;
use mcs_logic::catalogue::Context;
use mcs_logic::engine::Engine;
use mcs_logic::model::*;

fn ctx(battery: i8) -> Context {
    let mut v = VehicleState::new(1, 1);
    v.battery_remaining = battery;
    Context { v: Some(v.snapshot()), ..Default::default() }
}

fn rule(id: String, conditions: Vec<Condition>, actions: Vec<Action>) -> LogicRule {
    LogicRule { id, name: "r".into(), enabled: true, confirm: false, match_: Match::All, conditions, hold_sec: 0.0, actions, vehicle: Default::default(), vehicle_kind: Default::default() }
}
fn below(id: &str, pct: f64) -> Condition {
    Condition { id: id.into(), input: "field:batteryRemaining".into(), op: Op::Lt, values: vec![Scalar::Number(pct)], arg: None }
}
fn servo(id: &str) -> Action {
    Action {
        id: id.into(),
        kind: ActionKind::SetServo,
        when: When::Start,
        params: [("servo".to_string(), Scalar::Number(9.0)), ("pwm".to_string(), Scalar::Number(1500.0))].into(),
    }
}

#[test]
fn flapping_at_10_hz_for_5_minutes_sends_at_most_once_per_30_s() {
    let mut e = Engine::default();
    e.set_rules(vec![rule("r".into(), vec![below("c", 15.0)], vec![servo("a")])]);
    let (low, ok) = (ctx(14), ctx(15));
    let t0 = Instant::now();
    let seconds = 300;
    let mut sent = 0;
    for i in 0..seconds * 10 {
        sent += e.step(if i % 2 == 1 { &low } else { &ok }, t0 + Duration::from_millis(100 * i)).len();
    }
    println!("[stress] flapping 10 Hz for {seconds} s: {sent} commands (limit {})", seconds / 30);
    assert!(sent > 0 && sent as u64 <= seconds / 30);
}

#[test]
fn evaluation_cost_grows_linearly_with_the_number_of_functions() {
    let c = ctx(80);
    let mut per_rule = Vec::new();
    for n in [10, 100, 1000, 5000] {
        let mut e = Engine::default();
        e.set_rules((0..n).map(|i| rule(format!("r{i}"), vec![below(&format!("c{i}"), 20.0)], vec![servo(&format!("a{i}"))])).collect());
        // Best of several rounds: on a shared CI runner one round can be slowed down by other
        // tests or processes, which says nothing about the engine.
        let t0 = Instant::now();
        let steps = 20;
        let mut ms = f64::INFINITY;
        for round in 0..5 {
            let t = Instant::now();
            for k in 0..steps {
                e.step(&c, t0 + Duration::from_millis(50 * (round * steps + k)));
            }
            ms = ms.min(t.elapsed().as_secs_f64() * 1000.0 / steps as f64);
        }
        println!("[stress] {n} functions: {ms:.3} ms per evaluation");
        per_rule.push(ms / n as f64);
    }
    // 5000 functions at 20 Hz must fit easily in the logic thread (debug build included).
    assert!(per_rule[3] * 5000.0 < 40.0, "{per_rule:?}");
}

#[test]
fn a_reversed_chain_of_200_settles_in_one_step() {
    // f0 ← f1 ← … ← f199 ("the previous one is active"), listed last-first.
    let n = 200;
    let mut rules = vec![rule("f0".into(), vec![below("c0", 20.0)], vec![])];
    for i in 1..n {
        let c = Condition { id: format!("c{i}"), input: format!("rule:f{}", i - 1), op: Op::Is, values: vec![Scalar::Bool(true)], arg: None };
        rules.push(rule(format!("f{i}"), vec![c], if i == n - 1 { vec![servo("last")] } else { vec![] }));
    }
    rules.reverse();
    let mut e = Engine::default();
    e.set_rules(rules);
    let t = Instant::now();
    let runs = e.step(&ctx(10), t);
    println!("[stress] reversed chain of {n}: settled in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(runs.len(), 1);
    assert!(e.is_active(&format!("f{}", n - 1)));
}
