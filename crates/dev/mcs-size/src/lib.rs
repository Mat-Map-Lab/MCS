//! What the shipped MCS is made of, in bytes: the Windows program, from its linker's map, and the
//! browser version, from the WebAssembly file itself. `main.rs` builds them and writes the report.

pub mod embedded;
pub mod map;
pub mod report;
pub mod symbols;
pub mod tree;
pub mod wasm;
