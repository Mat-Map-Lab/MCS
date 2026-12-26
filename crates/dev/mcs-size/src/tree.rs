//! Crates, modules, functions, each with its bytes.

use std::collections::BTreeMap;

use serde_json::{Value, json};

#[derive(Default, Debug)]
pub struct Node {
    /// With all inside it.
    pub bytes: u64,
    pub functions: u64,
    pub kids: BTreeMap<String, Node>,
}

/// Parts smaller than this are counted together: thousands of tiny boxes help nobody.
const SMALL: u64 = 500;

impl Node {
    /// Copies of a generic function for different types have the same path: they add up in one place.
    pub fn add<'a>(&mut self, path: impl IntoIterator<Item = &'a str>, bytes: u64, functions: u64) {
        let mut node = self;
        node.bytes += bytes;
        node.functions += functions;
        for part in path {
            node = node.kids.entry(part.to_string()).or_default();
            node.bytes += bytes;
            node.functions += functions;
        }
    }

    pub fn by_size(&self) -> Vec<(&str, &Node)> {
        let mut kids: Vec<_> = self.kids.iter().map(|(n, k)| (n.as_str(), k)).collect();
        kids.sort_by_key(|(_, k)| std::cmp::Reverse(k.bytes));
        kids
    }

    /// `[name, bytes, functions, [parts]]` for the report's page, largest first.
    pub fn json(&self, name: &str) -> Value {
        let mut kids = Vec::new();
        let (mut small, mut small_bytes, mut small_functions, mut inside) = (0u64, 0, 0, 0);
        for (name, kid) in self.by_size() {
            inside += kid.bytes;
            if kid.bytes >= SMALL {
                kids.push(kid.json(name));
            } else {
                small += 1;
                small_bytes += kid.bytes;
                small_functions += kid.functions;
            }
        }
        if !kids.is_empty() {
            if small > 0 {
                kids.push(json!([format!("({small} smaller)"), small_bytes, small_functions, []]));
            }
            // A function with others inside it (closures) has bytes of its own.
            if self.bytes > inside {
                kids.push(json!(["(itself)", self.bytes - inside, 0, []]));
            }
        }
        json!([name, self.bytes, self.functions, kids])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_parts_are_summed_and_nothing_is_lost() {
        let mut n = Node::default();
        n.add(["a", "f"], 1000, 1);
        n.add(["a", "f"], 200, 1);
        n.add(["a"], 50, 1);
        n.add(["a", "g"], 3, 1);
        n.add(["a", "h"], 4, 1);
        assert_eq!(
            n.json("all"),
            json!([
                "all",
                1257,
                5,
                [["a", 1257, 5, [["f", 1200, 2, []], ["(2 smaller)", 7, 2, []], ["(itself)", 50, 0, []]]]]
            ])
        );
    }
}
