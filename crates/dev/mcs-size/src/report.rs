//! What is written about the programs: a page with a tree, a treemap and both programs side by side, and
//! a few lines for the terminal.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::tree::Node;

/// One program, all its bytes in groups, always the same four in this order: the page colors by it.
pub struct Program {
    pub name: String,
    /// What to know about it, in a sentence or two.
    pub note: String,
    pub all: Node,
}

pub const OURS: &str = "MCS's code";
pub const OTHERS: &str = "Other code";
pub const FILES: &str = "Embedded files";
pub const DATA: &str = "Data";
const GROUPS: [&str; 4] = [OURS, OTHERS, FILES, DATA];

impl Program {
    /// `ours`: the names of MCS's crates. `data`: what is neither code nor an embedded file.
    pub fn new(name: String, note: String, code: Node, ours: &BTreeSet<String>, files: &BTreeMap<String, u64>, data: &[(&str, u64)]) -> Self {
        let mut all = Node::default();
        for (krate, node) in code.kids {
            let group = if ours.contains(&krate) { OURS } else { OTHERS };
            all.add([group], node.bytes, node.functions);
            if let Some(g) = all.kids.get_mut(group) {
                g.kids.insert(krate, node);
            }
        }
        for (file, bytes) in files {
            all.add([FILES, file], *bytes, 0);
        }
        for (what, bytes) in data {
            all.add([DATA, what], *bytes, 0);
        }
        Program { name, note, all }
    }

    fn json(&self) -> Value {
        let groups: Vec<Value> = GROUPS.iter().filter_map(|g| Some(self.all.kids.get(*g)?.json(g))).collect();
        json!({ "name": self.name, "note": self.note, "root": [self.name, self.all.bytes, self.all.functions, groups] })
    }

    /// Its groups and largest crates.
    pub fn summary(&self) -> String {
        let line = |name: &str, bytes: u64| {
            let percent = bytes as f64 * 100.0 / self.all.bytes.max(1) as f64;
            format!("{:>12}  {percent:>5.1} %  {name}\n", kb(bytes))
        };
        let mut out = line(&self.name, self.all.bytes);
        let groups = GROUPS.iter().filter_map(|g| Some((*g, self.all.kids.get(*g)?)));
        for (name, group) in groups.clone() {
            out += &line(&format!("  {name}"), group.bytes);
        }
        let mut crates: Vec<_> = groups.filter(|(g, _)| [OURS, OTHERS].contains(g)).flat_map(|(_, g)| g.by_size()).collect();
        crates.sort_by_key(|(_, n)| std::cmp::Reverse(n.bytes));
        out += "\n  Largest crates:\n";
        for (name, krate) in crates.into_iter().take(12) {
            out += &line(&format!("  {name}"), krate.bytes);
        }
        out
    }
}

fn kb(bytes: u64) -> String {
    format!("{:.1} kB", bytes as f64 / 1000.0)
}

pub fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

pub fn page(programs: &[Program]) -> String {
    let data = Value::from(programs.iter().map(Program::json).collect::<Vec<_>>()).to_string();
    // In a <script>: no "</script>" or "<!--" may show up in it.
    include_str!("report.html").replacen("\"DATA\"", &data.replace('<', "\\u003c"), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_is_in_a_group_and_the_page_stays_whole() {
        let mut code = Node::default();
        code.add(["mcs", "</script>"], 2000, 1);
        code.add(["egui", "f"], 3000, 1);
        let ours = BTreeSet::from(["mcs".to_string()]);
        let files = BTreeMap::from([("a.ttf".to_string(), 700)]);
        let p = Program::new("mcs.exe".into(), String::new(), code, &ours, &files, &[("Constants", 300)]);
        assert_eq!(p.all.bytes, 6000);
        assert_eq!(p.all.kids[OURS].bytes, 2000);
        assert!(p.summary().contains("egui"));
        let page = page(&[p]);
        assert!(!page.contains("\"DATA\""));
        assert_eq!(page.matches("</script>").count(), 1);
    }
}
