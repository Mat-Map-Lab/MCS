//! Every request to an outside service goes through `mcs-net` (RFC #148): no other crate
//! depends on an HTTP client, and no code outside the gate names one. Like `check:contract` for
//! the UI boundary, this fails the build instead of a review catching it.

use std::fs;
use std::path::{Path, PathBuf};

/// HTTP client crates. A new one used anywhere goes here too.
const CLIENTS: &[&str] = &[
    "ureq",
    "reqwest",
    "hyper",
    "attohttpc",
    "minreq",
    "isahc",
    "curl",
    "surf",
    "ehttp",
    "http_req",
    "tauri-plugin-http",
    "tauri-plugin-upload",
];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// `.rs` and `Cargo.toml` files under `dir`, without build output.
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !matches!(name.as_str(), "target" | "gen" | "node_modules" | ".git") {
                files(&p, out);
            }
        } else if name.ends_with(".rs") || name == "Cargo.toml" {
            out.push(p);
        }
    }
}

/// Dependency names a Cargo.toml lists, in any dependency table.
fn dependencies(toml: &str) -> Vec<String> {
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

#[test]
fn only_the_gate_has_an_http_client() {
    let root = workspace();
    let gate = root.join("crates").join("mcs-net");
    let mut all = vec![root.join("Cargo.toml")];
    // The Rust side: the library crates and the Tauri app (not the rest of the repository).
    for dir in ["crates", "src-tauri"] {
        files(&root.join(dir), &mut all);
    }
    assert!(
        all.iter()
            .any(|p| p.ends_with("crates/mcs-map/src/tiles.rs") || p.ends_with("crates\\mcs-map\\src\\tiles.rs")),
        "the scan found no sources under {}",
        root.display()
    );

    let mut wrong = Vec::new();
    for path in &all {
        let text = fs::read_to_string(path).unwrap();
        if path.file_name().unwrap() == "Cargo.toml" {
            if path.starts_with(&gate) {
                continue;
            }
            for dep in dependencies(&text) {
                if CLIENTS.contains(&dep.as_str()) {
                    wrong.push(format!("{}: depends on {dep}", path.display()));
                }
            }
        } else if !path.starts_with(&gate) {
            for client in CLIENTS.iter().map(|c| c.replace('-', "_")) {
                if text.contains(&format!("{client}::")) {
                    wrong.push(format!("{}: uses {client}", path.display()));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "outside requests go through mcs-net (RFC #148):\n{}", wrong.join("\n"));
}

#[test]
fn reads_dependency_tables() {
    let toml = "[package]\nname = \"x\"\n\n[dependencies]\nfoo = \"1\"\n\n[target.\"cfg(windows)\".dependencies]\nbar = { version = \"1\" }\n\n[dev-dependencies]\nbaz = \"1\"\n\n[dependencies.qux]\nversion = \"1\"\n\n[features]\nnet = []\n";
    assert_eq!(dependencies(toml), ["foo", "bar", "baz", "qux"]);
}
