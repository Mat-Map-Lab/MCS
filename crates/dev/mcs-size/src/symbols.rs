//! Rust's symbol names (the "v0" scheme), as far as code size needs: which crate, module and function
//! one is, and which crates its type parameters come from. Written from the published grammar:
//! <https://doc.rust-lang.org/rustc/symbol-mangling/v0.html>

use std::collections::HashMap;

/// Where a function is defined: the crate, then modules, type and function.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub krate: String,
    pub parts: Vec<String>,
}

impl Path {
    fn last(&self) -> &str {
        self.parts.last().unwrap_or(&self.krate)
    }

    fn with(mut self, part: String) -> Self {
        self.parts.push(part);
        self
    }
}

/// Rust's own crates: generic code from them (a Vec, a sort) is there for the crate that uses it.
const STD: &[&str] = &[
    "std",
    "core",
    "alloc",
    "__rustc",
    "panic_unwind",
    "proc_macro",
    "compiler_builtins",
    "std_detect",
    "hashbrown",
];

/// The crate a Rust symbol counts for, and its place in there; `None`: not a Rust symbol, or
/// unreadable. Generic code of Rust's own library counts for the crate whose types it is made for.
pub fn owner(symbol: &str) -> Option<Path> {
    let (path, crates) = read(symbol)?;
    let is_std = |c: &str| STD.contains(&c);
    if !is_std(&path.krate) {
        return Some(path);
    }
    match crates.into_iter().find(|c| !is_std(c)) {
        Some(user) => {
            let mut parts = vec!["(std for this crate)".to_string(), path.krate];
            parts.extend(path.parts);
            Some(Path { krate: user, parts })
        }
        None => Some(path),
    }
}

/// A symbol's path, and every crate named in it, in order.
fn read(symbol: &str) -> Option<(Path, Vec<String>)> {
    let mut p = Parser {
        text: symbol.strip_prefix("_R")?.as_bytes(),
        at: 0,
        depth: 0,
        crates: Vec::new(),
        generic: None,
        paths: HashMap::new(),
        types: HashMap::new(),
    };
    let path = p.path().or(p.generic)?;
    Some((path, p.crates))
}

/// Deeper nesting than any real name has.
const DEEPEST: usize = 300;

/// Every step is `None` where the name doesn't follow the grammar.
struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    depth: usize,
    crates: Vec<String>,
    /// The first path that got parameters: the answer if one of them can't be read (the grammar
    /// here doesn't cover every constant).
    generic: Option<Path>,
    /// What back references point to, read once: each place could be reached very many times.
    paths: HashMap<usize, Path>,
    types: HashMap<usize, String>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn eat(&mut self, c: u8) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    fn base62(&mut self) -> Option<usize> {
        if self.eat(b'_') {
            return Some(0);
        }
        let mut n = 0usize;
        loop {
            let digit = match self.next()? {
                b'_' => return n.checked_add(1),
                c @ b'0'..=b'9' => c - b'0',
                c @ b'a'..=b'z' => c - b'a' + 10,
                c @ b'A'..=b'Z' => c - b'A' + 36,
                _ => return None,
            };
            // Disambiguators are 64 bits: only their end matters.
            n = n.wrapping_mul(62).wrapping_add(usize::from(digit));
        }
    }

    fn disambiguator(&mut self) -> Option<()> {
        if self.eat(b's') {
            self.base62()?;
        }
        Some(())
    }

    fn name(&mut self) -> Option<String> {
        self.eat(b'u'); // Punycode: shown as it is
        let mut len = usize::from(self.next()?.checked_sub(b'0').filter(|d| *d <= 9)?);
        if len > 0 {
            while let Some(d @ b'0'..=b'9') = self.peek() {
                self.at += 1;
                len = len.checked_mul(10)?.checked_add(usize::from(d - b'0'))?;
            }
        }
        self.eat(b'_');
        let end = self.at.checked_add(len)?;
        let name = std::str::from_utf8(self.text.get(self.at..end)?).ok()?.to_string();
        self.at = end;
        Some(name)
    }

    /// Reads what a `B` points back to.
    fn back<T: Clone>(&mut self, known: fn(&mut Self) -> &mut HashMap<usize, T>, read: fn(&mut Self) -> Option<T>) -> Option<T> {
        let from = self.at - 1;
        let to = self.base62()?;
        if let Some(found) = known(self).get(&to) {
            return Some(found.clone());
        }
        if to >= from {
            return None;
        }
        let here = std::mem::replace(&mut self.at, to);
        let found = read(self);
        self.at = here;
        known(self).insert(to, found.clone()?);
        found
    }

    fn deeper<T>(&mut self, read: fn(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= DEEPEST {
            return None;
        }
        self.depth += 1;
        let found = read(self);
        self.depth -= 1;
        found
    }

    fn path(&mut self) -> Option<Path> {
        self.deeper(Self::path_here)
    }

    fn path_here(&mut self) -> Option<Path> {
        match self.next()? {
            b'C' => {
                self.disambiguator()?;
                let krate = self.name()?;
                if !self.crates.contains(&krate) {
                    self.crates.push(krate.clone());
                }
                Some(Path { krate, parts: Vec::new() })
            }
            b'M' => {
                self.disambiguator()?;
                let at = self.path()?;
                let of = self.type_()?;
                Some(at.with(format!("<{of}>")))
            }
            b'X' => {
                self.disambiguator()?;
                let at = self.path()?;
                let of = self.type_()?;
                let as_ = self.path()?;
                Some(at.with(format!("<{of} as {}>", as_.last())))
            }
            b'Y' => {
                let of = self.type_()?;
                Some(self.path()?.with(format!("<{of}>")))
            }
            b'N' => {
                let kind = self.next()?;
                let path = self.path()?;
                self.disambiguator()?;
                let name = match (kind, self.name()?) {
                    (b'C', _) => "{closure}".to_string(),
                    (b'S', _) => "{shim}".to_string(),
                    (_, name) => name,
                };
                Some(if name.is_empty() { path } else { path.with(name) })
            }
            b'I' => {
                let path = self.path()?;
                if self.generic.is_none() {
                    self.generic = Some(path.clone());
                }
                while !self.eat(b'E') {
                    if self.eat(b'L') {
                        self.base62()?;
                    } else if self.eat(b'K') {
                        self.constant()?;
                    } else {
                        self.type_()?;
                    }
                }
                Some(path)
            }
            b'B' => self.back(|p| &mut p.paths, Self::path),
            _ => None,
        }
    }

    fn type_(&mut self) -> Option<String> {
        self.deeper(Self::type_here)
    }

    /// Its short name: no modules, no parameters.
    fn type_here(&mut self) -> Option<String> {
        let c = self.peek()?;
        if let Some(name) = basic(c) {
            self.at += 1;
            return Some(name.to_string());
        }
        if !b"ASTRQPOFDB".contains(&c) {
            return Some(self.path()?.last().to_string());
        }
        self.at += 1;
        match c {
            b'A' => {
                let of = self.type_()?;
                self.constant()?;
                Some(format!("[{of}; _]"))
            }
            b'S' => Some(format!("[{}]", self.type_()?)),
            b'T' => {
                let mut types = Vec::new();
                while !self.eat(b'E') {
                    types.push(self.type_()?);
                }
                Some(format!("({})", types.join(", ")))
            }
            b'R' | b'Q' => {
                if self.eat(b'L') {
                    self.base62()?;
                }
                Some(format!("&{}", self.type_()?))
            }
            b'P' | b'O' => Some(format!("*{}", self.type_()?)),
            b'F' => {
                if self.eat(b'G') {
                    self.base62()?;
                }
                self.eat(b'U');
                if self.eat(b'K') && !self.eat(b'C') {
                    self.name()?;
                }
                while !self.eat(b'E') {
                    self.type_()?;
                }
                self.type_()?;
                Some("fn".to_string())
            }
            b'D' => {
                if self.eat(b'G') {
                    self.base62()?;
                }
                let mut traits = Vec::new();
                while !self.eat(b'E') {
                    traits.push(self.path()?.last().to_string());
                    while self.eat(b'p') {
                        self.name()?;
                        if self.eat(b'K') {
                            self.constant()?;
                        } else {
                            self.type_()?;
                        }
                    }
                }
                if self.eat(b'L') {
                    self.base62()?;
                }
                Some(format!("dyn {}", traits.join(" + ")))
            }
            _ => self.back(|p| &mut p.types, Self::type_),
        }
    }

    fn constant(&mut self) -> Option<()> {
        if self.eat(b'p') {
            return Some(());
        }
        if self.eat(b'B') {
            self.base62()?;
            return Some(());
        }
        basic(self.next()?)?;
        self.eat(b'n');
        while !self.eat(b'_') {
            if !self.next()?.is_ascii_hexdigit() {
                return None;
            }
        }
        Some(())
    }
}

fn basic(c: u8) -> Option<&'static str> {
    Some(match c {
        b'a' => "i8",
        b'b' => "bool",
        b'c' => "char",
        b'd' => "f64",
        b'e' => "str",
        b'f' => "f32",
        b'h' => "u8",
        b'i' => "isize",
        b'j' => "usize",
        b'l' => "i32",
        b'm' => "u32",
        b'n' => "i128",
        b'o' => "u128",
        b'p' => "_",
        b's' => "i16",
        b't' => "u16",
        b'u' => "()",
        b'v' => "...",
        b'x' => "i64",
        b'y' => "u64",
        b'z' => "!",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(symbol: &str) -> String {
        owner(symbol).map_or("-".into(), |p| format!("{} {}", p.krate, p.parts.join("/")))
    }

    #[test]
    fn a_function_is_in_its_module() {
        assert_eq!(shown("_RNvNtCs1234_7mycrate3foo3bar"), "mycrate foo/bar");
        assert_eq!(shown("_RNCNvCs1234_7mycrate3foo0B3_"), "mycrate foo/{closure}");
        assert_eq!(shown("_RNvMs_NtCs1234_7mycrate3fooNtB4_3Bar3new"), "mycrate foo/<Bar>/new");
    }

    #[test]
    fn std_code_counts_for_the_crate_it_is_made_for() {
        let drop_of_ours = "_RINvNtCs7uUmbfRqPp3_4core3ptr9drop_glueNtCs1234_7mycrate3BarEB4_";
        assert_eq!(shown(drop_of_ours), "mycrate (std for this crate)/core/ptr/drop_glue");
        assert_eq!(shown("_RINvNtCs7uUmbfRqPp3_4core3ptr9drop_glueyEB4_"), "core ptr/drop_glue");
    }

    /// From a real linker map: nested parameters and back references.
    #[test]
    fn a_real_one() {
        let s = "_RINvNtCs7uUmbfRqPp3_4core3ptr9drop_glueINtNtB4_6result6ResultINtNtNtCscx1ptWZUqVR_3std6thread11join_handle10JoinHandleuENtNtNtB4_2io5error5ErrorEECsfR27glMyOv1_7mcs_lib";
        assert_eq!(shown(s), "core ptr/drop_glue");
    }

    #[test]
    fn anything_else_is_no_rust_symbol() {
        for s in ["memcpy", "_R", "_RNv", "_RB_", "_RNvB_3foo", "_RNvC99999999999999999999999999a", "_RIB_"] {
            assert_eq!(shown(s), "-", "{s}");
        }
    }
}
