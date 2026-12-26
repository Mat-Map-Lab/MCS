//! A panic caught on one thread must not end what others do: a lock held just then is "poisoned", and
//! `lock().unwrap()` panics from then on, every time. Outside tests a lock is taken with
//! `mcs_util::sync::lock` or `.unwrap_or_else(PoisonError::into_inner)`.

use std::fs;
use std::path::{Path, PathBuf};

#[allow(dead_code)] // the other tests use the rest
mod common;
use common::workspace;

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let (p, name) = (e.path(), e.file_name().to_string_lossy().to_string());
        if p.is_dir() {
            if !matches!(name.as_str(), "target" | "tests" | "examples" | "benches") {
                sources(&p, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            out.push(p);
        }
    }
}

/// The modules only tests have: `#[cfg(test)] mod name;`.
fn test_modules(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("#[cfg(test)]") {
        let next = text[at..].lines().skip(1).map(str::trim).find(|l| !l.starts_with("#["));
        let words = next.and_then(|l| l.strip_suffix(';')).unwrap_or_default();
        out.extend(words.split_once("mod ").map(|(_, name)| name.to_string()));
    }
    out
}

/// The lines on which a lock is taken so that a poisoned one panics.
fn wrong(text: &str) -> Vec<usize> {
    let text = text.replace("\r\n", "\n");
    // Tests come last in a file.
    let end = text.match_indices("\n#[cfg(test)]\n").find(|(at, m)| {
        let next = text[at + m.len()..].lines().find(|l| !l.starts_with("#["));
        next.is_some_and(|l| l.contains("mod ") && l.ends_with('{'))
    });
    let text = end.map_or(&text[..], |(at, _)| &text[..at]);
    let mut out = Vec::new();
    for how in [".unwrap()", ".expect("] {
        for (at, _) in text.match_indices(how) {
            let before = text[..at].trim_end();
            // Without arguments: those with some read a file or a port. A `Condvar` waits with some.
            let taken = [".lock()", ".read()", ".write()"].iter().any(|t| before.ends_with(t));
            let call = &before[before.rfind(['\n', ';', '=']).map_or(0, |i| i + 1)..];
            let waits = [".wait(", ".wait_timeout(", ".wait_while(", ".wait_timeout_while("];
            let waited = call.ends_with(')') && !call.ends_with(".wait()") && waits.iter().any(|w| call.contains(w));
            if taken || waited {
                out.push(text[..at].matches('\n').count() + 1);
            }
        }
    }
    out.sort_unstable();
    out
}

#[test]
fn no_lock_panics_because_another_thread_did() {
    let root = workspace();
    let mut all = Vec::new();
    for dir in ["crates", "src"] {
        sources(&root.join(dir), &mut all);
    }
    assert!(all.iter().any(|p| p.ends_with("mcs-vehicle/src/hub.rs")), "the scan found no sources");
    let texts: Vec<(PathBuf, String)> = all.into_iter().map(|p| (p.clone(), fs::read_to_string(p).unwrap())).collect();
    let mut only_tests = Vec::new();
    for (path, text) in &texts {
        let (dir, own) = (path.parent().unwrap(), path.with_extension(""));
        for name in test_modules(text) {
            for d in [dir, own.as_path()] {
                only_tests.extend([d.join(format!("{name}.rs")), d.join(&name).join("mod.rs")]);
            }
        }
    }
    let mut found = Vec::new();
    for (path, text) in texts.iter().filter(|(p, _)| !only_tests.contains(p)) {
        let path = path.strip_prefix(&root).unwrap_or(path);
        found.extend(wrong(text).into_iter().map(|line| format!("{}:{line}", path.display())));
    }
    assert!(
        found.is_empty(),
        "{} locks panic after another thread's panic: use mcs_util::sync::lock or .unwrap_or_else(PoisonError::into_inner)\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn finds_them() {
    let text = "a.lock().unwrap();\nb\n    .read()\n    .unwrap();\nc.read(&mut buf).unwrap();\nq = w.wait(q).unwrap();\nchild.wait().unwrap();\nd.write().expect(\"x\");\n\n#[cfg(test)]\nmod tests {\n    e.lock().unwrap();\n}\n";
    assert_eq!(wrong(text), [1, 4, 6, 8]);
    assert_eq!(test_modules("#[cfg(test)]\npub(crate) mod fake;\n#[cfg(test)]\nmod tests {\n"), ["fake"]);
}
