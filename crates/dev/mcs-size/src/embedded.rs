//! Files put into the program (`include_bytes!`, `include_str!`): fonts, shaders, sample plans. The
//! compiler lists every file it read in its dependency files (`*.d`); those whose content is in the
//! program are embedded.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// Smaller ones aren't worth a line, and could be there by chance.
const SMALLEST: usize = 256;

/// Every file but Rust code that a build in `dir` read, by its path from `root` or, of a dependency,
/// from that crate's folder.
pub fn candidates(dir: &Path, root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut paths = BTreeSet::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "d") {
                paths.extend(listed(&fs::read_to_string(&path).unwrap_or_default()));
            }
        }
    }
    let mut found = BTreeMap::new();
    for path in paths {
        let path = root.join(path);
        let Ok(path) = path.canonicalize() else { continue };
        if let Ok(bytes) = fs::read(&path)
            && bytes.len() >= SMALLEST
        {
            found.insert(shown(&path, root), bytes);
        }
    }
    found
}

/// The files a dependency file names, but Rust code: "out.d: src/a.rs C:\\My\ Files\\b.ttf".
fn listed(text: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for line in text.lines() {
        let Some((_, list)) = line.split_once(": ") else { continue };
        for file in list.replace("\\ ", "\0").split(' ') {
            let file = PathBuf::from(file.replace('\0', " "));
            if file
                .extension()
                .is_some_and(|e| !["rs", "d", "toml", "rlib", "rmeta"].iter().any(|not| e == *not))
            {
                files.push(file);
            }
        }
    }
    files
}

fn shown(path: &Path, root: &Path) -> String {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let text = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    // ".cargo/registry/src/index.crates.io-1949cf8c6b5b557f/epaint_default_fonts-0.38.1/fonts/Hack.ttf"
    match text.split_once("/registry/src/").and_then(|(_, rest)| rest.split_once('/')) {
        Some((_, in_crate)) => in_crate.to_string(),
        None => text,
    }
}

/// Those of `files` that are in `program`, with their sizes. No byte counts for two files: one that is
/// part of another isn't listed.
pub fn find(program: &[u8], files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, u64> {
    // By their first bytes, so one pass over the program finds all.
    const KEY: usize = 8;
    let mut starts: HashMap<&[u8], Vec<(&String, &Vec<u8>)>> = HashMap::new();
    let mut first = vec![false; 1 << 16];
    let pair = |b: &[u8]| match b {
        [a, b, ..] => usize::from(u16::from_le_bytes([*a, *b])),
        _ => 0,
    };
    for (name, bytes) in files {
        let Some(key) = bytes.get(..KEY) else { continue };
        starts.entry(key).or_default().push((name, bytes));
        if let Some(f) = first.get_mut(pair(key)) {
            *f = true;
        }
    }
    let mut hits: Vec<(usize, &String, usize)> = Vec::new();
    for (at, window) in program.windows(KEY).enumerate() {
        // Most places are ruled out by two bytes: a look in the map for each would take long.
        if !first.get(pair(window)).copied().unwrap_or(false) {
            continue;
        }
        for (name, bytes) in starts.get(window).into_iter().flatten() {
            if program.get(at..at + bytes.len()) == Some(bytes.as_slice()) {
                hits.push((at, name, bytes.len()));
            }
        }
    }
    hits.sort_by_key(|(at, _, len)| (std::cmp::Reverse(*len), *at));
    let mut found: BTreeMap<String, u64> = BTreeMap::new();
    let mut taken: Vec<(usize, usize)> = Vec::new();
    for (at, name, len) in hits {
        if taken.iter().any(|(from, to)| at < *to && at + len > *from) {
            continue;
        }
        taken.push((at, at + len));
        *found.entry(name.clone()).or_default() += len as u64;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dependency_file_names_what_was_read() {
        let text = "C:\\t\\a.d: src/lib.rs C:\\My\\ Files\\fonts\\b.ttf src/map.wgsl\n\nsrc/map.wgsl:\n# env-dep:X=1\n";
        let names: Vec<_> = listed(text).iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["C:\\My Files\\fonts\\b.ttf", "src/map.wgsl"]);
    }

    #[test]
    fn only_what_is_in_the_program_and_each_byte_once() {
        let file = |seed: usize, len: usize| (0..len).map(|i| (i * seed % 251) as u8).collect::<Vec<u8>>();
        let (font, other) = (file(7, 1000), file(11, 600));
        let part = font[100..400].to_vec();
        let program = [vec![1; 50], font.clone(), vec![2; 9]].concat();
        let files = BTreeMap::from([("font".into(), font), ("other".into(), other), ("part".into(), part)]);
        assert_eq!(find(&program, &files), BTreeMap::from([("font".into(), 1000)]));
    }
}
