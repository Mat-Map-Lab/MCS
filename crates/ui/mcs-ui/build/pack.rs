//! Reads locales/<language>/**/*.po for build.rs: which texts are translated, and each language's
//! translations in one piece.
//!
//! A mistake in a catalog never stops a build: that text is left out (so shown in English), with a warning.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use crate::key::key;

#[derive(Default)]
pub struct Packed {
    /// Of every text translated into any language, in the order of its place.
    pub keys: Vec<u64>,
    /// Each language's name and its text for each place, each ended by a zero; empty: not
    /// translated. The forms of a plural are divided by a 1.
    pub languages: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

#[derive(Default, Debug, PartialEq)]
pub struct Entry {
    pub context: String,
    pub id: String,
    pub plural: String,
    pub texts: Vec<String>,
    pub fuzzy: bool,
}

pub fn pack(dir: &Path) -> std::io::Result<Packed> {
    let mut out = Packed::default();
    let mut languages = BTreeMap::new();
    for language in sorted(dir)?.into_iter().filter(|p| p.is_dir()) {
        let mut texts = BTreeMap::new();
        for file in po_files(&language)? {
            for e in parse(&std::fs::read_to_string(&file)?) {
                if e.id.is_empty() || e.fuzzy || e.texts.iter().any(String::is_empty) {
                    continue;
                }
                match wrong(&e) {
                    Some(why) => out.warnings.push(format!("{}: {why}: {:?}", file.display(), e.id)),
                    // The same text in two files: the first one's.
                    None => drop(texts.entry((e.id, e.context)).or_insert(e.texts.join("\u{1}"))),
                }
            }
        }
        languages.insert(language.file_name().unwrap_or_default().to_string_lossy().into_owned(), texts);
    }
    // In the order of the English texts: alike ones side by side pack smaller.
    let ids: BTreeSet<(String, String)> = languages.values().flat_map(|t: &BTreeMap<_, _>| t.keys().cloned()).collect();
    out.keys = ids.iter().map(|(id, context)| key(context, id)).collect();
    assert_eq!(out.keys.iter().collect::<HashSet<_>>().len(), ids.len(), "two texts with one key: reword one");
    for (code, texts) in languages {
        let all = ids.iter().map(|id| texts.get(id).map_or("", String::as_str).to_string() + "\0").collect();
        out.languages.push((code, all));
    }
    Ok(out)
}

fn sorted(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut all = std::fs::read_dir(dir)?.map(|e| Ok(e?.path())).collect::<std::io::Result<Vec<_>>>()?;
    all.sort();
    Ok(all)
}

fn po_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for p in sorted(dir)? {
        if p.is_dir() {
            files.extend(po_files(&p)?);
        } else if p.extension().is_some_and(|e| e == "po") {
            files.push(p);
        }
    }
    Ok(files)
}

/// Why a translation can't be used.
fn wrong(e: &Entry) -> Option<&'static str> {
    let names = |t: &str| {
        t.split('{')
            .skip(1)
            .map(|p| p.split('}').next().unwrap_or(p).to_string())
            .collect::<BTreeSet<_>>()
    };
    let wanted = names(if e.plural.is_empty() { &e.id } else { &e.plural });
    let control = e.texts.iter().any(|t| t.contains(['\0', '\u{1}']));
    // A form for one thing may leave the number out.
    let mut without_n = wanted.clone();
    without_n.remove("n");
    let same = |t: &String| names(t) == wanted || (!e.plural.is_empty() && names(t) == without_n);
    if control {
        Some("a control character")
    } else if !e.texts.iter().all(same) {
        Some("not the {placeholders} of the English")
    } else {
        None
    }
}

/// The entries of a gettext .po file.
pub fn parse(po: &str) -> Vec<Entry> {
    let mut all = Vec::new();
    let mut e = Entry::default();
    let mut field = "";
    for line in po.lines().map(str::trim).chain([""]) {
        let (word, text) = match line.split_once('"') {
            Some((word, text)) if !line.starts_with('#') => (word.trim(), unquote(text)),
            _ => {
                // Between two entries; a comment belongs to the next one.
                if !e.texts.is_empty() {
                    all.push(std::mem::take(&mut e));
                }
                e.fuzzy |= line.starts_with("#,") && line.contains("fuzzy");
                continue;
            }
        };
        if !word.is_empty() {
            if !word.starts_with("msgstr") && !e.texts.is_empty() {
                all.push(std::mem::take(&mut e));
            }
            field = word;
            if word.starts_with("msgstr") {
                e.texts.push(String::new());
            }
        }
        match field {
            "msgctxt" => e.context += &text,
            "msgid" => e.id += &text,
            "msgid_plural" => e.plural += &text,
            _ => e.texts.last_mut().into_iter().for_each(|t| *t += &text),
        }
    }
    all
}

/// What is after the first quote of a line.
fn unquote(quoted: &str) -> String {
    let inner = quoted.strip_suffix('"').unwrap_or(quoted);
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(other) => other,
                None => '\\',
            },
            c => c,
        });
    }
    out
}
