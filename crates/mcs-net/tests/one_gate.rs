//! Every request to an outside service goes through `mcs-net` (RFC #148): no other crate
//! depends on an HTTP client, and no code outside the gate names one. This fails the build instead of a review catching it.

use std::fs;
use std::path::{Path, PathBuf};

mod common;
use common::{dependencies, workspace};

/// HTTP client crates. A new one used anywhere goes here too.
const CLIENTS: &[&str] = &["ureq", "reqwest", "hyper", "attohttpc", "minreq", "isahc", "curl", "surf", "ehttp", "http_req"];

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

#[test]
fn only_the_gate_has_an_http_client() {
    let root = workspace();
    let gate = root.join("crates").join("mcs-net");
    let mut all = vec![root.join("Cargo.toml")];
    // The Rust side: the library crates and the app (not the rest of the repository).
    for dir in ["crates", "src"] {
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
