//! What the tests that read the whole workspace share.

use std::path::{Path, PathBuf};

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Dependency names a Cargo.toml lists, in any dependency table.
pub fn dependencies(toml: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_deps = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            in_deps = line
                .trim_matches(['[', ']'])
                .split('.')
                .next_back()
                .is_some_and(|t| t.ends_with("dependencies"));
            // `[dependencies.foo]`
            if let Some(name) = line.trim_matches(['[', ']']).split_once("dependencies.").map(|(_, n)| n.to_string()) {
                deps.push(name);
            }
            continue;
        }
        if in_deps {
            if let Some((name, _)) = line.split_once('=') {
                let name = name.trim().trim_matches('"');
                if !name.is_empty() && !name.starts_with('#') {
                    deps.push(name.to_string());
                }
            }
        }
    }
    deps
}
