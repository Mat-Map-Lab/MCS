//! Packs the translations in locales/ into what src/i18n reads, with Brotli's best (and slowest)
//! compression. Every text's place in them is known when the code that shows it compiles.

#![allow(clippy::expect_used, clippy::panic)] // a build that fails says why

use std::io::Write;
use std::path::PathBuf;

#[path = "src/i18n/key.rs"]
mod key;
#[path = "build/pack.rs"]
mod pack;

const LOCALES: &str = "../../../locales";

fn main() {
    for file in [LOCALES, "build.rs", "build/pack.rs", "src/i18n/key.rs"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let packed = pack::pack(LOCALES.as_ref()).expect("the translations in locales/");
    for w in &packed.warnings {
        println!("cargo:warning={w}");
    }
    assert!(packed.keys.len() < usize::from(u16::MAX), "more texts than places");
    let mut places: Vec<_> = packed.keys.iter().zip(0u16..).collect();
    places.sort();
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets it"));
    let mut languages = String::new();
    for (code, texts) in &packed.languages {
        let path = out.join(format!("{code}.br"));
        let mut z = brotli::CompressorWriter::new(Vec::new(), 4096, 11, 20);
        z.write_all(texts.as_bytes()).expect("packing a language");
        std::fs::write(&path, z.into_inner()).expect("a packed language");
        languages += &format!("Language {{ code: {code:?}, packed: include_bytes!({path:?}), size: {} }},", texts.len());
    }
    let code = format!(
        "/// Every translated text's key, sorted, and its place. Read only while compiling: not in the program.\n\
         const PLACES: &[(u64, u16)] = &{places:?};\n\
         static LANGUAGES: [Language; {}] = [{languages}];",
        packed.languages.len()
    );
    std::fs::write(out.join("languages.rs"), code).expect("the list of languages");
}
