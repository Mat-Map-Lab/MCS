//! Logic functions in files (src/logic/engine.ts, "files"): exported with the buttons and switches
//! they use, imported as copies. A function that uses something this version doesn't know loses
//! that part and comes in switched off, so it never runs with half its conditions or actions.

use mcs_ui::tr;
use std::collections::{BTreeSet, HashMap};

use mcs_logic::model::{Action, ActionKind, Condition, ControlType, LogicControl, LogicRule};
use mcs_logic::store::{FORMAT, to_text};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::model::{is_known, new_id};

/// One function and what it uses.
pub fn export_one(r: &LogicRule, controls: &[LogicControl]) -> Result<String, String> {
    let watched = r.conditions.iter().filter_map(|c| c.input.strip_prefix("ctrl:").map(String::from));
    let set = r.actions.iter().filter(|a| a.kind == ActionKind::SetSwitch).map(|a| a.text("control"));
    let used: BTreeSet<String> = watched.chain(set).collect();
    let controls: Vec<_> = controls.iter().filter(|c| used.contains(&c.id)).cloned().collect();
    to_text(std::slice::from_ref(r), &controls)
}

#[derive(Default)]
pub struct Imported {
    pub rules: Vec<LogicRule>,
    pub controls: Vec<LogicControl>,
    /// Functions switched off (buttons: without some actions), and what they lost.
    pub lost: Vec<(String, Vec<String>)>,
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The value's own field if it can be read, else what `T` starts with.
fn field<T: DeserializeOwned>(v: &Value, key: &str) -> Option<T> {
    serde_json::from_value(v.get(key)?.clone()).ok()
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).map_or_else(String::new, |v| v.as_str().map_or_else(|| v.to_string(), String::from))
}

struct Ids {
    rules: HashMap<String, String>,
    controls: HashMap<String, String>,
    /// Everything gets a new one: these are copies.
    new: bool,
}

/// The value's own id, else a new one.
fn id_of(v: &Value) -> String {
    v.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map_or_else(new_id, String::from)
}

impl Ids {
    fn inner(&self, v: &Value) -> Value {
        if self.new { new_id() } else { id_of(v) }.into()
    }

    fn input(&self, id: &str) -> String {
        let new = match id.split_once(':') {
            Some(("rule", r)) => self.rules.get(r).map(|n| format!("rule:{n}")),
            Some(("ctrl", c)) => self.controls.get(c).map(|n| format!("ctrl:{n}")),
            _ => None,
        };
        new.unwrap_or_else(|| id.into())
    }

    fn actions(&self, of: &[Value], lost: &mut Vec<String>) -> Vec<Action> {
        let one = |v: &Value| {
            let mut v = v.clone();
            let id = self.inner(&v);
            v.as_object_mut()?.insert("id".into(), id);
            let mut a: Action = serde_json::from_value(v).ok()?;
            if a.kind == ActionKind::SetSwitch
                && let Some(new) = self.controls.get(&a.text("control"))
            {
                a.params.insert("control".into(), mcs_logic::model::Scalar::Text(new.clone()));
            }
            Some(a)
        };
        let read = |v: &Value| one(v).ok_or_else(|| tr!("action \"{kind}\"", kind = text(v, "kind")));
        let (ok, bad): (Vec<_>, Vec<_>) = of.iter().map(read).partition(Result::is_ok);
        lost.extend(bad.into_iter().filter_map(Result::err));
        ok.into_iter().filter_map(Result::ok).collect()
    }
}

pub fn import(file: &str) -> Result<Imported, String> {
    let not = || tr!("this isn't an MCS logic functions file").to_string();
    let v: Value = serde_json::from_str(file).map_err(|_| not())?;
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) || !v.get("rules").is_some_and(Value::is_array) {
        return Err(not());
    }
    Ok(read(&v, true))
}

/// A profile's, which take the place of the ones here: they keep their ids, by which the Actions
/// tab shows a button.
pub fn restore(v: &Value) -> Imported {
    read(v, false)
}

fn read(v: &Value, new: bool) -> Imported {
    let new_ids = |key| {
        let id = |x: &Value| if new { new_id() } else { id_of(x) };
        list(v, key).iter().map(|x| (text(x, "id"), id(x))).collect()
    };
    let ids = Ids {
        rules: new_ids("rules"),
        controls: new_ids("controls"),
        new,
    };
    let mut out = Imported::default();
    for c in list(v, "controls") {
        let mut lost = Vec::new();
        let kind = if text(c, "type") == "button" {
            ControlType::Button
        } else {
            ControlType::Switch
        };
        let mut to = LogicControl::new(ids.controls.get(&text(c, "id")).cloned().unwrap_or_else(new_id), text(c, "name"), kind);
        to.actions = ids.actions(list(c, "actions"), &mut lost);
        to.confirm = field(c, "confirm").unwrap_or_default();
        to.hold_ms = field::<f64>(c, "holdMs").map_or(3000, |ms| ms.clamp(500.0, 10_000.0) as u32);
        to.allow_armed = field(c, "allowArmed").unwrap_or(true);
        to.color = field::<String>(c, "color").filter(|c| mcs_ui::theme::from_hex(c).is_some());
        if kind == ControlType::Switch {
            to.off_actions = ids.actions(list(c, "offActions"), &mut lost);
            to.revert_on_refusal = field(c, "revertOnRefusal").unwrap_or(false);
        }
        if !lost.is_empty() {
            let what = match kind {
                ControlType::Button => tr!("Button \"{name}\"", name = to.name),
                ControlType::Switch => tr!("Switch \"{name}\"", name = to.name),
            };
            out.lost.push((what, lost));
        }
        out.controls.push(to);
    }
    let mut losses = Vec::new();
    for r in list(v, "rules") {
        let mut lost = Vec::new();
        let mut conditions = Vec::new();
        for c in list(r, "conditions") {
            let mut c = c.clone();
            let (id, input) = (ids.inner(&c), ids.input(&text(&c, "input")).into());
            // One that isn't an object can't be read below.
            if let Some(c) = c.as_object_mut() {
                c.insert("id".into(), id);
                c.insert("input".into(), input);
            }
            match serde_json::from_value::<Condition>(c.clone()) {
                Ok(c) => conditions.push(c),
                Err(_) => lost.push(tr!("operator \"{op}\"", op = text(&c, "op"))),
            }
        }
        // Whatever else can't be read is as if it were missing.
        let plain = json!({ "id": ids.rules.get(&text(r, "id")), "name": r.get("name").map_or_else(|| "Imported".into(), |_| text(r, "name")) });
        let Ok(mut to) = serde_json::from_value::<LogicRule>(plain) else { continue };
        to.enabled = field(r, "enabled").unwrap_or(true);
        to.confirm = field(r, "confirm").unwrap_or(true);
        to.match_ = field(r, "match").unwrap_or_default();
        to.hold_sec = field::<f64>(r, "holdSec").unwrap_or(0.0).max(0.0);
        to.vehicle = field(r, "vehicle").unwrap_or_default();
        to.vehicle_kind = field(r, "vehicleKind").unwrap_or_default();
        to.actions = ids.actions(list(r, "actions"), &mut lost);
        to.conditions = conditions;
        out.rules.push(to);
        losses.push(lost);
    }
    // Once every function and button is known: a condition may name one of them.
    let all = out.rules.clone();
    for (r, mut lost) in out.rules.iter_mut().zip(losses) {
        r.conditions.retain(|c| {
            let known = is_known(&c.input, &all, &out.controls);
            if !known {
                lost.push(tr!("input \"{input}\"", input = c.input));
            }
            known
        });
        if !lost.is_empty() {
            r.enabled = false;
            out.lost.push((format!("\"{}\"", r.name), lost));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::model::EXAMPLES;
    use super::*;

    #[test]
    fn a_copy_uses_its_own_buttons() {
        let (r, controls) = (EXAMPLES[12].make)();
        let i = import(&export_one(&r, &controls).unwrap()).unwrap();
        assert!(i.lost.is_empty() && i.rules.len() == 1 && i.controls.len() == 1);
        assert!(i.rules[0].id != r.id && i.controls[0].id != controls[0].id);
        assert_eq!(i.rules[0].conditions[0].input, format!("ctrl:{}", i.controls[0].id));
        assert_eq!(i.rules[0].actions.len(), 3);
        let unrelated = LogicControl::new("x", "X", ControlType::Button);
        assert_eq!(import(&export_one(&r, &[unrelated]).unwrap()).unwrap().controls.len(), 0);
    }

    /// In a file written or damaged by hand.
    #[test]
    fn conditions_and_actions_that_are_no_objects_are_left_out() {
        let file = r#"{ "format": "mcs-logic-functions", "version": 1, "controls": [],
            "rules": [{ "id": "a", "name": "A", "conditions": [5, "x", null], "actions": [5, [], null] }] }"#;
        let i = import(file).unwrap();
        assert!(i.rules[0].conditions.is_empty() && i.rules[0].actions.is_empty());
        assert_eq!(i.lost[0].1.len(), 6);
    }

    #[test]
    fn what_a_newer_mcs_made_comes_in_switched_off() {
        let file = r#"{ "format": "mcs-logic-functions", "version": 1, "rules": [
            { "id": "a", "name": "A", "conditions": [{ "id": "1", "input": "armed", "op": "is", "values": [true] }],
              "actions": [{ "id": "2", "kind": "teleport" }, { "id": "3", "kind": "rtl" }] },
            { "id": "b", "name": "B", "conditions": [{ "id": "1", "input": "rule:a", "op": "is", "values": [true] },
              { "id": "2", "input": "mood", "op": "is", "values": [1] }, { "id": "3", "input": "armed", "op": "like", "values": [] }] },
            { "id": "c", "name": "C", "vehicle": { "kind": "sysid", "sysid": 900 }, "conditions": [] }],
            "controls": [{ "id": "k", "name": "K", "type": "button", "holdMs": 1, "actions": [{ "kind": "fly" }] }] }"#;
        let i = import(file).unwrap();
        assert_eq!(i.rules.iter().map(|r| r.enabled).collect::<Vec<_>>(), [false, false, true]);
        assert_eq!((i.rules[0].actions.len(), i.rules[1].conditions.len(), i.controls[0].hold_ms), (1, 1, 500));
        assert_eq!(i.rules[1].conditions[0].input, format!("rule:{}", i.rules[0].id));
        assert_eq!(i.lost.len(), 3);
        assert_eq!(i.lost[2].1, ["operator \"like\"", "input \"mood\""]);
        assert!(import("{}").is_err() && import("no").is_err());
    }
}
