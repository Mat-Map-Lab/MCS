//! Embeds the DroneCAN DSDL definitions (`dsdl/`, see dsdl/SOURCE.txt) as a table of
//! (path, text) for `dronecan::dsdl::Registry::builtin`.

#![allow(clippy::unwrap_used, clippy::expect_used)] // a build that fails says why

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).expect("dsdl folder").flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, root, out);
        } else if p.extension().is_some_and(|e| e == "uavcan") {
            out.push(p.strip_prefix(root).unwrap().to_path_buf());
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("dsdl");
    println!("cargo:rerun-if-changed=dsdl");
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    let mut src = String::from("/// The embedded DSDL files: (path below dsdl/, text).\npub static DSDL_FILES: &[(&str, &str)] = &[\n");
    for f in &files {
        let rel = f.to_string_lossy().replace('\\', "/");
        let abs = root.join(f).to_string_lossy().replace('\\', "/");
        writeln!(src, "    ({rel:?}, include_str!({abs:?})),").unwrap();
    }
    src.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("dsdl_files.rs");
    std::fs::write(out, src).unwrap();
}
