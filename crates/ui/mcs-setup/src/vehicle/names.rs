//! Parameter names as a tree of prefixes (src/vehicle/paramTree.ts): a branch where at least two
//! share a prefix ending in "_". Only the groups; the list beside it has the parameters.

use mcs_ui::tr;
use std::collections::BTreeMap;

use mcs_pages::params::natural;

pub struct Node {
    /// With its "_"; "" for all.
    pub prefix: String,
    /// At any depth.
    pub count: usize,
    pub children: Vec<Node>,
}

impl Node {
    pub fn label(&self) -> &str {
        if self.prefix.is_empty() {
            tr!("all parameters" => "All")
        } else {
            self.prefix.trim_end_matches('_')
        }
    }
}

pub fn tree(names: &[&str]) -> Node {
    Node {
        prefix: String::new(),
        count: names.len(),
        children: under(names, 0),
    }
}

fn under(names: &[&str], from: usize) -> Vec<Node> {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for n in names {
        let end = n.get(from..).and_then(|rest| rest.find('_'));
        if let Some(prefix) = end.and_then(|i| n.get(..=from + i)) {
            groups.entry(prefix).or_default().push(n);
        }
    }
    let groups = groups.into_iter().filter(|(_, g)| g.len() > 1);
    let mut nodes: Vec<_> = groups
        .map(|(p, g)| Node {
            prefix: p.into(),
            count: g.len(),
            children: under(&g, p.len()),
        })
        .collect();
    nodes.sort_by(|a, b| natural(&a.prefix, &b.prefix));
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_only_where_names_share_a_prefix() {
        let t = tree(&[
            "SERVO10_MIN",
            "SERVO2_MIN",
            "SERVO2_MAX",
            "SERVO10_MAX",
            "RTL_ALT",
            "ATC_RAT_P",
            "ATC_RAT_I",
            "ATC_ACC",
        ]);
        let names: Vec<_> = t.children.iter().map(|n| (n.label(), n.count)).collect();
        assert_eq!(names, [("ATC", 3), ("SERVO2", 2), ("SERVO10", 2)]);
        assert_eq!(t.children[0].children[0].prefix, "ATC_RAT_");
        assert_eq!((t.label(), t.count), ("All", 8));
    }
}
