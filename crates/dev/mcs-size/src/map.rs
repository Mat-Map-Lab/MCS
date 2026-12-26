//! The Windows program, from the map its linker writes (Microsoft's link.exe, `/MAP`).
//!
//! A map gives where each symbol starts, so a function's size is up to the next one, with the padding
//! between them. Identical functions the linker merged count once, for the first of their names.

use std::collections::BTreeMap;

use crate::symbols;
use crate::tree::Node;

pub struct Map {
    /// Crates, modules, functions.
    pub code: Node,
    /// The tables that say how to clean up after a panic.
    pub unwind: u64,
    /// Text, lookup tables, embedded files.
    pub constants: u64,
}

pub fn read(map: &str) -> Result<Map, String> {
    let (mut unwind, mut constants) = (0, 0);
    // The segment with the code, and where the code ends in it.
    let mut code: Option<(&str, u64)> = None;
    let mut symbols: BTreeMap<u64, (&str, &str)> = BTreeMap::new();
    for line in map.lines() {
        let mut words = line.split_whitespace();
        let Some((segment, start)) = words.next().and_then(address) else { continue };
        let Some(second) = words.next() else { continue };
        let rest: Vec<&str> = words.collect();
        // " 0001:00000000 01350950H .text   CODE"
        if let (Some(len), &[name, class @ ("CODE" | "DATA")]) = (second.strip_suffix('H').and_then(hex), rest.as_slice()) {
            match (class, name) {
                ("CODE", _) => {
                    let (first, end) = *code.get_or_insert((segment, 0));
                    if first == segment {
                        code = Some((first, end.max(start + len)));
                    }
                }
                (_, ".xdata" | ".pdata") => unwind += len,
                (_, ".rdata") => constants += len,
                _ => {}
            }
            continue;
        }
        // " 0001:0013a3f0       _RNv…   000000014013b3f0 f i mcs.o": the address as loaded comes third.
        let is_symbol = rest.first().is_some_and(|w| w.len() == 16 && hex(w).is_some());
        // "$…": labels inside functions.
        if is_symbol && code.is_some_and(|(s, end)| s == segment && start < end) && !second.starts_with('$') {
            symbols.entry(start).or_insert((second, rest.last().copied().unwrap_or_default()));
        }
    }
    let end = code
        .map(|(_, end)| end)
        .filter(|_| !symbols.is_empty())
        .ok_or("no functions in it: not a map of link.exe?")?;

    let mut all = Node::default();
    if let Some(first) = symbols.keys().next().filter(|a| **a > 0) {
        all.add(["(no name)"], *first, 0);
    }
    let ends = symbols.keys().copied().skip(1).chain([end]);
    for ((start, (symbol, object)), end) in symbols.iter().zip(ends) {
        // "?dtor$1@?0?NAME@4HA": the part of NAME that cleans up after a panic, a function of its own.
        let part_of = symbol
            .strip_prefix('?')
            .filter(|s| ["dtor$", "catch$", "filt$", "fin$"].iter().any(|k| s.starts_with(k)))
            .and_then(|s| s.split_once("@?0?")?.1.strip_suffix("@4HA"));
        let bytes = end.saturating_sub(*start);
        let count = u64::from(part_of.is_none());
        let symbol = part_of.unwrap_or(symbol);
        if let Some(p) = symbols::owner(symbol) {
            all.add(std::iter::once(p.krate.as_str()).chain(p.parts.iter().map(String::as_str)), bytes, count);
            continue;
        }
        // C, C++ or assembly in a crate ("libring-0123abcd:curve25519.o"), or the C runtime.
        let (lib, file) = object.split_once(':').unwrap_or(("", object));
        match lib
            .strip_prefix("lib")
            .and_then(|l| l.rsplit_once('-'))
            .filter(|(_, hash)| hash.len() >= 8 && hex(hash).is_some())
        {
            Some((krate, _)) => all.add([krate, "(C and assembly)", file, symbol], bytes, count),
            None => all.add(["(C runtime and Windows)", if lib.is_empty() { file } else { lib }, symbol], bytes, count),
        }
    }
    Ok(Map { code: all, unwind, constants })
}

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s, 16).ok()
}

/// "0001:0013a3f0"
fn address(word: &str) -> Option<(&str, u64)> {
    let (segment, offset) = word.split_once(':')?;
    if segment.len() != 4 || offset.len() != 8 {
        return None;
    }
    hex(segment)?;
    Some((segment, hex(offset)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = " mcs

 Preferred load address is 0000000140000000

 Start         Length     Name                   Class
 0001:00000000 00000100H .text                   CODE
 0001:00000100 00000010H .text$mn                CODE
 0002:00000000 00000500H .rdata                  DATA
 0002:00000500 00000020H .xdata                  DATA
 0003:00000000 00000030H .pdata                  DATA

  Address         Publics by Value              Rva+Base               Lib:Object

 0001:00000010       _RNvNtCs1234_7mycrate3foo3bar 0000000140001010 f   mcs.o
 0001:00000010       _RNvNtCs1234_7mycrate3foo6merged 0000000140001010 f   mcs.o
 0001:00000050       aes_encrypt                0000000140001050 f   libring-0123456789abcdef:aes.o
 0001:00000100       memcpy                     0000000140001100 f   vcruntime:memcpy.obj
 0002:00000000       a_constant                 0000000140002000     mcs.o

 entry point at        0001:00000100

 Static symbols

 0001:00000040       $ehgcr_1_2                 0000000140001040     mcs.o
 0001:00000048       ?dtor$1@?0?_RNvNtCs1234_7mycrate3foo3bar@4HA 0000000140001048 f   mcs.o
";

    #[test]
    fn each_function_reaches_to_the_next() {
        let map = read(MAP).unwrap();
        let size = |path: &[&str]| path.iter().fold(&map.code, |n, p| &n.kids[*p]).bytes;
        assert_eq!(map.code.bytes, 0x110);
        assert_eq!(size(&["(no name)"]), 0x10);
        // The function and the part that cleans up in it; the merged one's name isn't counted.
        assert_eq!(size(&["mycrate", "foo"]), 0x40);
        assert_eq!(map.code.kids["mycrate"].functions, 1);
        assert_eq!(size(&["ring", "(C and assembly)", "aes.o", "aes_encrypt"]), 0xb0);
        assert_eq!(size(&["(C runtime and Windows)", "vcruntime", "memcpy"]), 0x10);
        assert_eq!((map.constants, map.unwind), (0x500, 0x50));
    }

    #[test]
    fn another_file_is_an_error() {
        assert!(read("hello\n").is_err());
    }
}
