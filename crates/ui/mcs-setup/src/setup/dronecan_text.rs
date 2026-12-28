//! DroneCAN values and texts (src/vehicle/dronecanUtil.ts): node and parameter text, the write
//! order, .param file values, update progress.

use mcs_ui::tr;
use std::collections::BTreeMap;

use mcs_dronecan::session::{CanHealth, CanMode, CanNode, CanParam, CanParamValue, CanUpdatePhase, CanUpdateState};

pub type Edits = BTreeMap<String, CanParamValue>;

pub fn health(h: CanHealth) -> &'static str {
    match h {
        CanHealth::Ok => tr!("DroneCAN node health" => "OK"),
        CanHealth::Warning => tr!("Warning"),
        CanHealth::Error => tr!("DroneCAN node health" => "Error"),
        CanHealth::Critical => tr!("DroneCAN node health" => "Critical"),
    }
}

pub fn mode(m: CanMode) -> &'static str {
    match m {
        CanMode::Operational => tr!("DroneCAN node mode" => "Operational"),
        CanMode::Initialization => tr!("DroneCAN node mode" => "Initializing"),
        CanMode::Maintenance => tr!("DroneCAN node mode" => "Maintenance"),
        CanMode::SoftwareUpdate => tr!("DroneCAN node mode" => "Updating"),
        CanMode::Offline => tr!("DroneCAN node mode" => "Offline"),
        CanMode::Unknown => tr!("DroneCAN node mode" => "Unknown"),
    }
}

/// "3d 4h", "2h 05m", "4m 09s", "12s"
pub fn uptime(s: u32) -> String {
    let (d, h, m, r) = (s / 86400, s % 86400 / 3600, s % 3600 / 60, s % 60);
    match (d, h, m) {
        (1.., ..) => format!("{d}d {h}h"),
        (_, 1.., _) => format!("{h}h {m:02}m"),
        (_, _, 1..) => format!("{m}m {r:02}s"),
        _ => format!("{r}s"),
    }
}

/// "10 · com.cubepilot.here3"
pub fn node_label(nodes: &[CanNode], id: u8) -> String {
    match nodes.iter().find(|n| n.id == id).and_then(|n| n.name.as_deref()) {
        Some(name) if !name.is_empty() => format!("{id} · {name}"),
        _ => tr!("Node {id}", id),
    }
}

/// A number to `digits` significant digits, without zeros at the end.
pub fn significant(v: f64, digits: usize) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { "0".into() } else { String::new() };
    }
    let rounded: f64 = format!("{v:.*e}", digits - 1).parse().unwrap_or(v);
    if (1e-6..1e21).contains(&rounded.abs()) {
        rounded.to_string()
    } else {
        format!("{rounded:e}")
    }
}

/// Compact number text: integers as integers, floats to 7 significant digits (float32).
pub fn number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        significant(v, 7)
    }
}

pub fn value(v: &CanParamValue) -> String {
    match v {
        CanParamValue::Empty => String::new(),
        CanParamValue::Integer(i) => i.to_string(),
        CanParamValue::Real(f) => number(*f),
        CanParamValue::Boolean(b) => if *b { tr!("1 (true)") } else { tr!("0 (false)") }.into(),
        CanParamValue::String(s) => s.clone(),
    }
}

/// A number for parameter `p`, in its own type (integers rounded, booleans 0 / non-0). None when
/// the parameter can't take a number (string, empty).
pub fn number_as(p: &CanParam, n: f64) -> Option<CanParamValue> {
    match p.value {
        _ if !n.is_finite() => None,
        CanParamValue::Integer(_) => Some(CanParamValue::Integer(n.round() as i64)),
        CanParamValue::Real(_) => Some(CanParamValue::Real(n)),
        CanParamValue::Boolean(_) => Some(CanParamValue::Boolean(n != 0.0)),
        _ => None,
    }
}

pub fn same(a: &CanParamValue, b: &CanParamValue) -> bool {
    match (a, b) {
        (CanParamValue::Real(a), CanParamValue::Real(b)) => a == b || (a - b).abs() <= 1e-6 * a.abs().max(1.0),
        _ => a == b,
    }
}

/// Outside the node's min / max.
pub fn out_of_range(p: &CanParam, v: &CanParamValue) -> bool {
    let n = match v {
        CanParamValue::Integer(i) => *i as f64,
        CanParamValue::Real(f) => *f,
        _ => return false,
    };
    p.min.is_some_and(|min| n < min) || p.max.is_some_and(|max| n > max)
}

pub fn non_default(p: &CanParam) -> bool {
    p.default != CanParamValue::Empty && !same(&p.value, &p.default)
}

pub fn is_enable(name: &str) -> bool {
    name.to_ascii_uppercase().contains("ENABLE")
}

/// The order edits are written in: `*ENABLE*` parameters last (turning a feature on can make the
/// node add parameters, as on the autopilot), otherwise by name.
pub fn write_order(edits: &Edits) -> Vec<String> {
    let mut names: Vec<String> = edits.keys().cloned().collect();
    names.sort_by_key(|n| (is_enable(n), n.to_lowercase()));
    names
}

#[derive(Default)]
pub struct FromFile {
    pub edits: Edits,
    /// Names the node lacks, or whose parameter can't take a number.
    pub unknown: Vec<String>,
}

/// Values of a .param file for these parameters: the ones that differ become edits.
pub fn from_file(params: &[CanParam], entries: &[(String, f64)]) -> FromFile {
    let mut r = FromFile::default();
    for (name, n) in entries {
        let p = params.iter().find(|p| p.name == *name);
        match p.and_then(|p| Some((p, number_as(p, *n)?))) {
            None => r.unknown.push(name.clone()),
            Some((p, v)) if !same(&p.value, &v) => {
                r.edits.insert(name.clone(), v);
            }
            _ => {}
        }
    }
    r
}

/// Numeric parameters for a .param file (strings can't go in one), as shown.
pub fn to_file(params: &[CanParam], edits: &Edits) -> Vec<(String, f64)> {
    let shown = |p: &CanParam| edits.get(&p.name).unwrap_or(&p.value).as_f64();
    params.iter().filter_map(|p| Some((p.name.clone(), shown(p)?))).collect()
}

/// A parameter whose shown value isn't the file's; `current` None: not on the node.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub name: String,
    pub current: Option<f64>,
    pub file: f64,
}

pub fn compare(params: &[CanParam], edits: &Edits, entries: &[(String, f64)]) -> Vec<Difference> {
    let shown = |name: &str| {
        let p = params.iter().find(|p| p.name == name)?;
        edits.get(name).unwrap_or(&p.value).as_f64()
    };
    let rows = entries.iter().map(|(name, file)| Difference {
        name: name.clone(),
        current: shown(name),
        file: *file,
    });
    rows.filter(|r| r.current.is_none_or(|c| (c - r.file).abs() > 1e-6 * r.file.abs().max(1.0)))
        .collect()
}

pub fn update(u: &CanUpdateState) -> String {
    let kb = |b: u64| format!("{:.0} KB", b as f64 / 1024.0);
    let (node, file) = (u.node, &u.file);
    match u.phase {
        CanUpdatePhase::Downloading => tr!("Node {node}: downloading {file}…", node, file),
        CanUpdatePhase::Starting => tr!("Node {node}: asking it to update from {file}…", node, file),
        CanUpdatePhase::Sending => tr!(
            "Node {node}: updating from {file}, {pct}% ({sent} of {total})",
            node,
            file,
            pct = format!("{:.0}", 100.0 * u.sent as f64 / u.total.max(1) as f64),
            sent = kb(u.sent),
            total = kb(u.total)
        ),
        CanUpdatePhase::Restarting => tr!("Node {node}: image sent, waiting for it to restart…", node),
        CanUpdatePhase::Done => tr!("Node {node}: updated from {file}", node, file),
        CanUpdatePhase::AlreadyCurrent => tr!("Node {node}: already runs {file}", node, file),
        CanUpdatePhase::Failed => match &u.message {
            Some(message) => tr!("Node {node}: update failed: {message}", node, message),
            None => tr!("Node {node}: update failed", node),
        },
        CanUpdatePhase::Cancelled => tr!("Node {node}: update cancelled", node),
    }
}

pub fn update_running(u: &CanUpdateState) -> bool {
    use CanUpdatePhase::{Downloading, Restarting, Sending, Starting};
    matches!(u.phase, Downloading | Starting | Sending | Restarting)
}

#[cfg(test)]
mod tests {
    use CanParamValue::{Boolean, Empty, Integer, Real};

    use super::*;

    fn param(name: &str, value: CanParamValue) -> CanParam {
        CanParam {
            index: 0,
            name: name.into(),
            default: value.clone(),
            value,
            min: Some(0.0),
            max: Some(255.0),
        }
    }

    fn text(s: &str) -> CanParamValue {
        CanParamValue::String(s.into())
    }

    #[test]
    fn writes_enable_parameters_last() {
        let edits: Edits = ["GPS_ENABLE", "B", "A", "LED_ENABLE"].map(|n| (n.into(), Empty)).into();
        assert_eq!(write_order(&edits), ["A", "B", "GPS_ENABLE", "LED_ENABLE"]);
    }

    #[test]
    fn takes_a_files_numbers_in_each_parameters_own_type() {
        let params = [param("A", Integer(1)), param("B", Real(0.5)), param("C", Boolean(false)), param("S", text("x"))];
        let entries = [("A", 1.0), ("B", 0.25), ("C", 1.0), ("S", 3.0), ("NOPE", 1.0)].map(|(n, v)| (n.to_string(), v));
        let r = from_file(&params, &entries);
        assert_eq!(r.edits, Edits::from([("B".into(), Real(0.25)), ("C".into(), Boolean(true))]));
        assert_eq!(r.unknown, ["S", "NOPE"]);
        assert_eq!(number_as(&params[0], 2.6), Some(Integer(3)));
        assert_eq!(number_as(&params[0], f64::NAN), None);
        let differ: Vec<_> = compare(&params, &r.edits, &entries).into_iter().map(|d| (d.name, d.current)).collect();
        assert_eq!(differ, [("S".into(), None), ("NOPE".into(), None)], "compared with what is shown");
    }

    #[test]
    fn saves_numbers_only_with_the_edits() {
        let edits = Edits::from([("A".into(), Integer(9))]);
        let params = [param("A", Integer(1)), param("S", text("x")), param("B", Real(2.0))];
        assert_eq!(to_file(&params, &edits), [("A".into(), 9.0), ("B".into(), 2.0)]);
    }

    #[test]
    fn tells_values_ranges_and_uptimes() {
        assert_eq!(value(&Boolean(true)), "1 (true)");
        assert_eq!(value(&Real(0.1 + 0.2)), "0.3");
        assert_eq!([number(1.0e6), number(-0.05), number(1.5e-7)], ["1000000", "-0.05", "1.5e-7"]);
        assert!(out_of_range(&param("A", Integer(1)), &Integer(300)));
        assert!(!out_of_range(&param("A", Integer(1)), &Integer(30)));
        assert_eq!([9, 249, 7500, 3 * 86400 + 4 * 3600].map(uptime), ["9s", "4m 09s", "2h 05m", "3d 4h"]);
    }
}
