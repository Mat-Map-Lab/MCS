//! .param files: load (as edits to write), save, compare.

use mcs_ui::tr;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use mcs_vehicle::params::{Param, parse_param_file, write_param_file};

use super::{List, Params, close, natural};

/// A value of the file that isn't the one shown.
#[derive(Debug, Clone, PartialEq)]
pub struct CompareRow {
    pub name: String,
    /// None: the vehicle has no such parameter.
    pub current: Option<f64>,
    pub file: f64,
}

fn read(path: &Path) -> Result<Vec<(String, f64)>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", mcs_platform::shown(path)))?;
    parse_param_file(&String::from_utf8_lossy(&bytes)).map_err(|e| format!("{}: {e}", mcs_platform::shown(path)))
}

fn dialog() -> mcs_platform::FileDialog {
    mcs_platform::FileDialog::new().add_filter(mcs_ui::bidi::unmarked(tr!("Parameter file")), &["param", "parm"])
}

impl Params {
    /// Ask for a file and take its values as edits; without a vehicle's list, show the file.
    pub fn ask_load(&self) {
        self.away_asking(dialog().open(), "param-file", |me, path| {
            let Some(path) = path else { return };
            match me.load_file(&path) {
                Ok(Some(text)) => me.tell(tr!("Load from file"), text),
                Ok(None) => {}
                Err(e) => me.tell(tr!("Parameters"), e),
            }
        });
    }

    pub fn ask_save(&self) {
        self.away_asking(dialog().set_file_name("params.param").save(), "param-file", |me, path| {
            let Some(path) = path else { return };
            let v = me.view();
            let shown = |p: &Param| (p.name.clone(), v.pending.get(&p.name).copied().unwrap_or(p.value));
            let all: Vec<_> = v.list.params.iter().map(shown).collect();
            if let Err(e) = mcs_util::file::write_whole(&path, write_param_file(&all).as_bytes()) {
                me.tell(tr!("Parameters"), format!("{}: {e}", mcs_platform::shown(&path)));
            }
        });
    }

    /// Ask for a file; `found` gets how it differs from the values shown, and the
    /// `generation` of the list they are of.
    pub fn ask_compare(&self, found: impl FnOnce(Vec<CompareRow>, u64) + Send + 'static) {
        self.away_asking(dialog().open(), "param-file", |me, path| {
            let Some(path) = path else { return };
            match read(&path) {
                Ok(entries) => {
                    let v = me.view();
                    found(compare(&v.list, &v.pending, entries), v.list.generation);
                }
                Err(e) => me.tell(tr!("Parameters"), e),
            }
        });
    }

    /// What to tell the user, if anything.
    pub fn load_file(&self, path: &Path) -> Result<Option<String>, String> {
        let entries = read(path)?;
        let mut s = self.state();
        if s.view.list.of.is_none() || s.view.list.params.is_empty() {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            s.generation += 1;
            let list = List {
                firmware: s.view.list.firmware,
                source: tr!("file {file}", file),
                generation: s.generation,
                ..Default::default()
            };
            let params = entries.into_iter().map(|(name, value)| Param {
                name,
                value,
                ptype: if value.fract() == 0.0 { 6 } else { 9 },
                default: None,
            });
            // A name twice: the last one counts.
            let params: BTreeMap<_, _> = params.map(|p| (p.name.clone(), p)).collect();
            s.view.list = Arc::new(list.with(params.into_values().collect()));
            s.view.pending = Arc::default();
            s.view.error = None;
            return Ok(None);
        }
        let (mut changed, mut unknown) = (0, Vec::new());
        let list = s.view.list.clone();
        let pending = Arc::make_mut(&mut s.view.pending);
        for (name, value) in entries {
            match list.param(&name) {
                None => unknown.push(name),
                Some(p) if close(p.value, value, 1e-6) => {}
                Some(_) => {
                    pending.insert(name, value);
                    changed += 1;
                }
            }
        }
        let mut text = tr!("{n} value differs and is ready to write (highlighted)." | "{n} values differ and are ready to write (highlighted)." % changed);
        if !unknown.is_empty() {
            let more = if unknown.len() > 20 { " …" } else { "" };
            let first: Vec<_> = unknown.iter().take(20).cloned().collect();
            let names = first.join(", ") + more;
            text += "\n\n";
            text += &tr!("Not on this vehicle ({count}): {names}", count = unknown.len(), names);
        }
        Ok(Some(text))
    }
}

fn compare(list: &List, pending: &BTreeMap<String, f64>, entries: Vec<(String, f64)>) -> Vec<CompareRow> {
    let rows = entries.into_iter().filter_map(|(name, file)| {
        let current = list.param(&name).map(|p| pending.get(&name).copied().unwrap_or(p.value));
        let same = current.is_some_and(|c| close(c, file, 1e-6));
        (!same).then_some(CompareRow { name, current, file })
    });
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by(|a, b| natural(&a.name, &b.name));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_against_what_is_shown() {
        let p = |name: &str, value| Param {
            name: name.into(),
            value,
            ptype: 9,
            default: None,
        };
        let list = List::default().with(vec![p("A", 1.0), p("B", 2.0), p("C", f64::from(0.1_f32))]);
        let pending = BTreeMap::from([("B".to_string(), 5.0)]);
        let file = [("C", 0.1), ("B", 5.0), ("X", 1.0), ("A", 3.0)].map(|(n, v)| (n.to_string(), v));
        let rows = compare(&list, &pending, file.to_vec());
        let names: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.current)).collect();
        assert_eq!(names, [("A", Some(1.0)), ("X", None)]);
    }
}
