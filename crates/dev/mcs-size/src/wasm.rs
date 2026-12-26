//! The browser version: a WebAssembly file. Each function's size is in it, its name only in a build
//! made for it (`build-web.mjs --names`). The format: <https://webassembly.github.io/spec/core/binary/>,
//! names: <https://webassembly.github.io/spec/core/appendix/custom.html>

use std::collections::HashMap;

use crate::symbols;
use crate::tree::Node;

pub struct Wasm {
    /// Crates, modules, functions.
    pub code: Node,
    /// Text, lookup tables, embedded files.
    pub data: u64,
}

pub fn read(file: &[u8]) -> Result<Wasm, String> {
    parse(file).ok_or("not a WebAssembly file, or a damaged one")?
}

/// `None`: it ends early or doesn't follow the format.
fn parse(file: &[u8]) -> Option<Result<Wasm, String>> {
    let mut r = Reader { bytes: file, at: 0 };
    if r.take(8)? != b"\0asm\x01\0\0\0" {
        return None;
    }
    let (mut imported, mut data) = (0, 0);
    let mut bodies: Vec<u64> = Vec::new();
    let mut names = HashMap::new();
    while r.at < file.len() {
        let id = r.byte()?;
        let len = r.number()?;
        let body = r.take(len)?;
        let mut s = Reader { bytes: body, at: 0 };
        match id {
            0 if s.name()? == "name" => names = function_names(&mut s)?,
            2 => imported = imported_functions(&mut s)?,
            10 => {
                for _ in 0..s.number()? {
                    let from = s.at;
                    let len = s.number()?;
                    s.take(len)?;
                    bodies.push((s.at - from) as u64);
                }
            }
            11 => data = body.len() as u64,
            _ => {}
        }
    }
    if names.is_empty() {
        return Some(Err("it has no function names: build it with `node scripts/build-web.mjs --names`".into()));
    }
    let mut code = Node::default();
    for (i, bytes) in bodies.into_iter().enumerate() {
        let name = names.get(&(imported + i)).copied().unwrap_or("(no name)");
        match symbols::owner(name) {
            Some(p) => code.add(std::iter::once(p.krate.as_str()).chain(p.parts.iter().map(String::as_str)), bytes, 1),
            None => code.add(["(C code and glue)", name], bytes, 1),
        }
    }
    Some(Ok(Wasm { code, data }))
}

/// Function number -> name, from the "name" section.
fn function_names<'a>(s: &mut Reader<'a>) -> Option<HashMap<usize, &'a str>> {
    let mut names = HashMap::new();
    while s.at < s.bytes.len() {
        let id = s.byte()?;
        let len = s.number()?;
        let mut part = Reader { bytes: s.take(len)?, at: 0 };
        if id == 1 {
            for _ in 0..part.number()? {
                names.insert(part.number()?, part.name()?);
            }
        }
    }
    Some(names)
}

/// Functions the browser provides: they are numbered before the file's own.
fn imported_functions(s: &mut Reader) -> Option<usize> {
    let mut functions = 0;
    for _ in 0..s.number()? {
        s.name()?;
        s.name()?;
        match s.byte()? {
            0 => {
                s.number()?;
                functions += 1;
            }
            1 => {
                s.reference_type()?;
                s.limits()?;
            }
            2 => s.limits()?,
            3 => {
                s.reference_type()?;
                s.byte()?;
            }
            4 => {
                s.byte()?;
                s.number()?;
            }
            _ => return None,
        }
    }
    Some(functions)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(len)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    /// An unsigned LEB128 number.
    fn number(&mut self) -> Option<usize> {
        let mut n = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            n |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return usize::try_from(n).ok();
            }
        }
        None
    }

    fn name(&mut self) -> Option<&'a str> {
        let len = self.number()?;
        std::str::from_utf8(self.take(len)?).ok()
    }

    /// A value's type; `(ref …)` and `(ref null …)` name another one after it.
    fn reference_type(&mut self) -> Option<()> {
        if matches!(self.byte()?, 0x63 | 0x64) {
            self.number()?;
        }
        Some(())
    }

    fn limits(&mut self) -> Option<()> {
        let flags = self.byte()?;
        self.number()?;
        if flags & 1 != 0 {
            self.number()?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(id: u8, body: &[u8]) -> Vec<u8> {
        [&[id, body.len() as u8], body].concat()
    }

    fn string(s: &str) -> Vec<u8> {
        [&[s.len() as u8], s.as_bytes()].concat()
    }

    fn file(names: bool) -> Vec<u8> {
        let import = [vec![1], string("m"), string("f"), vec![0, 0]].concat();
        // Two functions of 2 and 4 bytes, each with a byte for its length.
        let code = [2, 2, 0, 0x0b, 4, 0, 1, 1, 0x0b];
        let functions = [vec![2, 1], string("_RNvNtCs1234_7mycrate3foo3bar"), vec![2], string("memcpy")].concat();
        let name = [string("name"), section(1, &functions)].concat();
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        out.extend(section(2, &import));
        out.extend(section(10, &code));
        out.extend(section(11, b"\x01\x01\x03abc"));
        if names {
            out.extend(section(0, &name));
        }
        out
    }

    #[test]
    fn functions_have_their_names_and_sizes() {
        let w = read(&file(true)).unwrap();
        assert_eq!(w.code.kids["mycrate"].kids["foo"].kids["bar"].bytes, 3);
        assert_eq!(w.code.kids["(C code and glue)"].kids["memcpy"].bytes, 5);
        assert_eq!(w.data, 6);
    }

    #[test]
    fn what_cannot_be_read_is_an_error() {
        assert!(read(b"MZ").is_err());
        assert!(read(&file(false)).err().unwrap().contains("--names"));
        let cut = file(true);
        assert!(read(&cut[..cut.len() - 3]).is_err());
    }
}
