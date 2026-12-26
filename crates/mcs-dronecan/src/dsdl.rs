//! DroneCAN DSDL: the data type definitions (`dsdl/` in this crate, the official DroneCAN set),
//! parsed at run time into a [`Registry`], so every message on the bus can be decoded by name and
//! nothing about a type's layout or signature is written by hand.
//!
//! Rules (DroneCAN / UAVCAN v0 specification, as the official pydronecan implements them):
//! - A file `<dtid>.<Name>.uavcan` in folder `a/b/` defines `a.b.Name` with default data type id
//!   `dtid`; files without an id are nested-only types. A `---` line splits a service into request
//!   and response. `@union` makes the section (or the response part) a tagged union.
//! - Fields: `[saturated|truncated] type name`, `voidN`, arrays `T[N]`, `T[<=N]`, `T[<N]`;
//!   constants `type NAME = expr`; `#` starts a comment; `OVERRIDE_SIGNATURE 0x…` replaces the DSDL
//!   signature (some vendor types).
//! - Data type signature: CRC-64-WE of the normalized definition (full name, then every field as
//!   `saturated uint8 name` / `void5` / nested full names, unions marked, no constants), extended
//!   with each nested type's signature (see [`Registry::signature`]). The transfer CRC starts from
//!   the CRC-16 of the signature's 8 little-endian bytes ([`Compound::crc_base`]).

use std::collections::HashMap;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/dsdl_files.rs"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimKind {
    Bool,
    UInt,
    Int,
    Float,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prim {
    pub kind: PrimKind,
    pub bits: u8,
    pub saturated: bool,
}

impl Prim {
    fn normalized(&self) -> String {
        let cast = if self.saturated { "saturated" } else { "truncated" };
        let t = match self.kind {
            PrimKind::Bool => "bool".to_string(),
            PrimKind::UInt => format!("uint{}", self.bits),
            PrimKind::Int => format!("int{}", self.bits),
            PrimKind::Float => format!("float{}", self.bits),
        };
        format!("{cast} {t}")
    }
}

/// A field's type. Compound types are indices into the registry.
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Prim(Prim),
    Void(u8),
    Array { elem: Box<Ty>, max: u16, dynamic: bool },
    Compound(usize),
}

#[derive(Debug, Clone)]
pub struct Field {
    /// None for void padding.
    pub name: Option<String>,
    pub ty: Ty,
}

/// A named constant (shown beside a value in the inspector, e.g. a health or mode name).
#[derive(Debug, Clone)]
pub struct Constant {
    pub name: String,
    pub value: f64,
}

/// One part of a type: a message's fields, or a service's request or response.
#[derive(Debug, Clone, Default)]
pub struct Section {
    pub fields: Vec<Field>,
    pub constants: Vec<Constant>,
    pub union: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Message,
    Service,
}

#[derive(Debug, Clone)]
pub struct Compound {
    pub full_name: String,
    pub dtid: Option<u16>,
    pub kind: Kind,
    /// The message, or the service request.
    pub request: Section,
    /// The service response (empty for a message).
    pub response: Section,
    /// Data type signature.
    pub signature: u64,
    /// Transfer CRC seed: CRC-16-CCITT of the signature's little-endian bytes.
    pub crc_base: u16,
    override_signature: Option<u64>,
}

impl Compound {
    pub fn section(&self, response: bool) -> &Section {
        if response { &self.response } else { &self.request }
    }
    /// Short name: `NodeStatus` of `uavcan.protocol.NodeStatus`.
    pub fn short_name(&self) -> &str {
        self.full_name.rsplit('.').next().unwrap_or(&self.full_name)
    }
}

/// Every DSDL type, by full name and by data type id.
#[derive(Debug, Default)]
pub struct Registry {
    pub types: Vec<Compound>,
    by_name: HashMap<String, usize>,
    messages: HashMap<u16, usize>,
    services: HashMap<u16, usize>,
}

/// CRC-64-WE (the DSDL signature function), continuable from an earlier value.
pub struct Signature(u64);

impl Signature {
    const POLY: u64 = 0x42F0_E1EB_A9EA_3693;
    pub fn new() -> Self {
        Signature(u64::MAX)
    }
    pub fn extend_from(value: u64) -> Self {
        Signature(value ^ u64::MAX)
    }
    pub fn add(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= (b as u64) << 56;
            for _ in 0..8 {
                self.0 = if self.0 & (1 << 63) != 0 { (self.0 << 1) ^ Self::POLY } else { self.0 << 1 };
            }
        }
    }
    pub fn value(&self) -> u64 {
        self.0 ^ u64::MAX
    }
}

impl Default for Signature {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-16-CCITT-FALSE (poly 0x1021, no reflection), from `crc`.
pub fn crc16(mut crc: u16, bytes: &[u8]) -> u16 {
    for &b in bytes {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// A field as written, before names are resolved.
enum RawTy {
    Prim(Prim),
    Void(u8),
    Array { elem: Box<RawTy>, max: u16, dynamic: bool },
    Named(String),
}

struct RawField {
    name: Option<String>,
    ty: RawTy,
}

#[derive(Default)]
struct RawSection {
    fields: Vec<RawField>,
    constants: Vec<Constant>,
    union: bool,
}

struct RawType {
    full_name: String,
    namespace: String,
    dtid: Option<u16>,
    request: RawSection,
    response: Option<RawSection>,
    override_signature: Option<u64>,
}

fn parse_prim(base: &str, bits: u8, saturated: bool) -> Result<Prim, String> {
    let kind = match base {
        "uint" => PrimKind::UInt,
        "int" => PrimKind::Int,
        "float" => PrimKind::Float,
        _ => return Err(format!("unknown primitive type {base}{bits}")),
    };
    if kind == PrimKind::Float && ![16, 32, 64].contains(&bits) {
        return Err(format!("bad float size {bits}"));
    }
    if !(2..=64).contains(&bits) {
        return Err(format!("bad bit length {bits}"));
    }
    Ok(Prim { kind, bits, saturated })
}

fn parse_type(text: &str, cast: Option<&str>) -> Result<RawTy, String> {
    let saturated = cast != Some("truncated");
    if let Some(n) = text.strip_prefix("void").and_then(|n| n.parse::<u8>().ok()) {
        return Ok(RawTy::Void(n));
    }
    if let Some((elem, inner)) = text.split_once('[') {
        let inner = inner.strip_suffix(']').ok_or_else(|| format!("bad array {text}"))?;
        let elem = parse_type(elem, cast)?;
        let num = |s: &str| -> Result<u16, String> {
            let s = s.trim();
            if let Some(h) = s.strip_prefix("0x") {
                u16::from_str_radix(h, 16)
            } else {
                s.parse()
            }
            .map_err(|_| format!("bad array size {text}"))
        };
        let (max, dynamic) = if let Some(n) = inner.strip_prefix("<=") {
            (num(n)?, true)
        } else if let Some(n) = inner.strip_prefix('<') {
            (num(n)?.saturating_sub(1), true)
        } else {
            (num(inner)?, false)
        };
        return Ok(RawTy::Array {
            elem: Box::new(elem),
            max,
            dynamic,
        });
    }
    if text == "bool" {
        return Ok(RawTy::Prim(Prim {
            kind: PrimKind::Bool,
            bits: 1,
            saturated,
        }));
    }
    let digits = text.find(|c: char| c.is_ascii_digit());
    if let Some((kind, bits)) = digits.and_then(|d| text.split_at_checked(d))
        && kind.chars().all(|c| c.is_ascii_lowercase())
        && !kind.is_empty()
        && let Ok(bits) = bits.parse::<u8>()
    {
        return Ok(RawTy::Prim(parse_prim(kind, bits, saturated)?));
    }
    Ok(RawTy::Named(text.to_string()))
}

/// A constant's value: integer, hex, float or a 'c' character literal.
fn eval_constant(expr: &str) -> Option<f64> {
    let e: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(c) = e.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return match c {
            "\\n" => Some(10.0),
            "\\r" => Some(13.0),
            "\\t" => Some(9.0),
            _ => c.chars().next().filter(|_| c.chars().count() == 1).map(|ch| ch as u32 as f64),
        };
    }
    match e.as_str() {
        "true" => return Some(1.0),
        "false" => return Some(0.0),
        _ => {}
    }
    let (neg, body) = match e.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, e.as_str()),
    };
    let v = if let Some(h) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()? as f64
    } else if let Some(b) = body.strip_prefix("0b") {
        u64::from_str_radix(b, 2).ok()? as f64
    } else {
        body.parse::<f64>().ok()?
    };
    Some(if neg { -v } else { v })
}

fn parse_file(path: &str, text: &str) -> Result<RawType, String> {
    let (dir, file) = path.rsplit_once('/').ok_or("no namespace")?;
    let namespace = dir.replace('/', ".");
    let parts: Vec<&str> = file.split('.').collect();
    // [<dtid>.]<Name>.[<major>.<minor>.]uavcan
    let (dtid, name) = match *parts.as_slice() {
        [name, _] | [name, _, _, _] => (None, name),
        [id, name, _] | [id, name, _, _, _] => (Some(id.parse::<u16>().map_err(|_| "bad data type id")?), name),
        _ => return Err("bad file name".into()),
    };
    let mut t = RawType {
        full_name: format!("{namespace}.{name}"),
        namespace,
        dtid,
        request: RawSection::default(),
        response: None,
        override_signature: None,
    };
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let err = |e: String| format!("line {}: {e}", n + 1);
        let sec = t.response.as_mut().unwrap_or(&mut t.request);
        if line == "---" {
            if t.response.is_some() {
                return Err(err("duplicate ---".into()));
            }
            t.response = Some(RawSection::default());
            continue;
        }
        if line == "@union" {
            sec.union = true;
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if let ["OVERRIDE_SIGNATURE", h] = *tokens.as_slice() {
            let h = h.trim_start_matches("0x");
            t.override_signature = Some(u64::from_str_radix(h, 16).map_err(|_| err("bad signature".into()))?);
            continue;
        }
        let (cast, tokens) = match tokens.as_slice() {
            [cast @ ("saturated" | "truncated"), rest @ ..] => (Some(*cast), rest),
            all => (None, all),
        };
        let Some((ty, tokens)) = tokens.split_first() else {
            return Err(err("empty attribute".into()));
        };
        let ty = parse_type(ty, cast).map_err(err)?;
        match tokens {
            [] => {
                if !matches!(ty, RawTy::Void(_)) {
                    return Err(err("field without a name".into()));
                }
                sec.fields.push(RawField { name: None, ty });
            }
            [name, "=", expr @ ..] if !expr.is_empty() => {
                // A constant: value kept when it is a plain literal (all in the official set are).
                if let Some(value) = eval_constant(&expr.join(" ")) {
                    sec.constants.push(Constant { name: name.to_string(), value });
                }
            }
            [name] => sec.fields.push(RawField {
                name: Some(name.to_string()),
                ty,
            }),
            _ => return Err(err(format!("can't read {line:?}"))),
        }
    }
    Ok(t)
}

impl Registry {
    /// The DroneCAN types built into MCS, parsed on first use.
    pub fn builtin() -> &'static Registry {
        static REG: OnceLock<Registry> = OnceLock::new();
        REG.get_or_init(|| {
            Registry::from_files(DSDL_FILES.iter().copied()).unwrap_or_else(|e| {
                log::error!("DroneCAN DSDL: {e}");
                Registry::default()
            })
        })
    }

    /// Parse a set of (path below the root folder, text) files.
    pub fn from_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Registry, String> {
        let raws: Vec<RawType> = files
            .into_iter()
            .map(|(p, t)| parse_file(p, t).map_err(|e| format!("{p}: {e}")))
            .collect::<Result<_, _>>()?;
        let mut reg = Registry::default();
        for (i, r) in raws.iter().enumerate() {
            reg.by_name.insert(r.full_name.clone(), i);
        }
        let resolve_section = |reg: &Registry, r: &RawType, s: &RawSection| -> Result<Section, String> {
            fn ty(reg: &Registry, ns: &str, t: &RawTy) -> Result<Ty, String> {
                Ok(match t {
                    RawTy::Prim(p) => Ty::Prim(*p),
                    RawTy::Void(n) => Ty::Void(*n),
                    RawTy::Array { elem, max, dynamic } => Ty::Array {
                        elem: Box::new(ty(reg, ns, elem)?),
                        max: *max,
                        dynamic: *dynamic,
                    },
                    RawTy::Named(n) => {
                        let full = if n.contains('.') { n.clone() } else { format!("{ns}.{n}") };
                        Ty::Compound(*reg.by_name.get(&full).ok_or_else(|| format!("unknown type {full}"))?)
                    }
                })
            }
            Ok(Section {
                fields: s
                    .fields
                    .iter()
                    .map(|f| {
                        Ok(Field {
                            name: f.name.clone(),
                            ty: ty(reg, &r.namespace, &f.ty)?,
                        })
                    })
                    .collect::<Result<_, String>>()?,
                constants: s.constants.clone(),
                union: s.union,
            })
        };
        let mut types = Vec::with_capacity(raws.len());
        for r in &raws {
            let request = resolve_section(&reg, r, &r.request).map_err(|e| format!("{}: {e}", r.full_name))?;
            let response = match &r.response {
                Some(s) => resolve_section(&reg, r, s).map_err(|e| format!("{}: {e}", r.full_name))?,
                None => Section::default(),
            };
            types.push(Compound {
                full_name: r.full_name.clone(),
                dtid: r.dtid,
                kind: if r.response.is_some() { Kind::Service } else { Kind::Message },
                request,
                response,
                signature: 0,
                crc_base: 0,
                override_signature: r.override_signature,
            });
        }
        reg.types = types;
        // Signatures, nested types first (memoized; DSDL forbids recursion).
        let mut memo: Vec<Option<u64>> = vec![None; reg.types.len()];
        for i in 0..reg.types.len() {
            reg.signature_of(i, &mut memo, 0)?;
        }
        for (i, t) in reg.types.iter_mut().enumerate() {
            t.signature = memo.get(i).copied().flatten().ok_or_else(|| format!("{}: no signature", t.full_name))?;
            t.crc_base = crc16(0xFFFF, &t.signature.to_le_bytes());
        }
        for (i, t) in reg.types.iter().enumerate() {
            if let Some(id) = t.dtid {
                let map = if t.kind == Kind::Service { &mut reg.services } else { &mut reg.messages };
                map.insert(id, i);
            }
        }
        Ok(reg)
    }

    /// The type at place `i`.
    pub fn at(&self, i: usize) -> Result<&Compound, String> {
        self.types.get(i).ok_or_else(|| format!("no DroneCAN type number {i}"))
    }

    fn normalized(&self, t: &Compound) -> Result<String, String> {
        let field = |f: &Field| -> Result<String, String> {
            let ty = self.ty_normalized(&f.ty)?;
            Ok(match &f.name {
                Some(n) => format!("{ty} {n}"),
                None => ty,
            })
        };
        let mut s = format!("{}\n", t.full_name);
        let adjoin = |s: &mut String, sec: &Section| -> Result<(), String> {
            if sec.union {
                s.push_str("\n@union\n");
            }
            s.push_str(&sec.fields.iter().map(field).collect::<Result<Vec<_>, _>>()?.join("\n"));
            s.push('\n');
            Ok(())
        };
        adjoin(&mut s, &t.request)?;
        if t.kind == Kind::Service {
            s.push_str("\n---\n");
            adjoin(&mut s, &t.response)?;
        }
        Ok(s.trim().replace("\n\n\n", "\n").replace("\n\n", "\n"))
    }

    fn ty_normalized(&self, t: &Ty) -> Result<String, String> {
        Ok(match t {
            Ty::Prim(p) => p.normalized(),
            Ty::Void(n) => format!("void{n}"),
            Ty::Array { elem, max, dynamic } => {
                let e = self.ty_normalized(elem)?;
                if *dynamic { format!("{e}[<={max}]") } else { format!("{e}[{max}]") }
            }
            Ty::Compound(c) => self.at(*c)?.full_name.clone(),
        })
    }

    fn signature_of(&self, i: usize, memo: &mut Vec<Option<u64>>, depth: usize) -> Result<u64, String> {
        if let Some(s) = memo.get(i).copied().flatten() {
            return Ok(s);
        }
        let t = self.at(i)?;
        if depth > 32 {
            return Err(format!("{}: nested too deep", t.full_name));
        }
        let dsdl_sig = match t.override_signature {
            Some(s) => s,
            None => {
                let mut s = Signature::new();
                s.add(self.normalized(t)?.as_bytes());
                s.value()
            }
        };
        let mut sig = Signature::extend_from(dsdl_sig);
        for f in t.request.fields.iter().chain(t.response.fields.iter()) {
            let mut ty = &f.ty;
            while let Ty::Array { elem, .. } = ty {
                ty = elem;
            }
            if let Ty::Compound(c) = ty {
                let field_sig = self.signature_of(*c, memo, depth + 1)?;
                let v = sig.value();
                sig.add(&field_sig.to_le_bytes());
                sig.add(&v.to_le_bytes());
            }
        }
        if let Some(known) = memo.get_mut(i) {
            *known = Some(sig.value());
        }
        Ok(sig.value())
    }

    pub fn by_name(&self, full_name: &str) -> Option<&Compound> {
        self.types.get(*self.by_name.get(full_name)?)
    }
    pub fn index_of(&self, full_name: &str) -> Option<usize> {
        self.by_name.get(full_name).copied()
    }
    pub fn message(&self, dtid: u16) -> Option<&Compound> {
        self.types.get(*self.messages.get(&dtid)?)
    }
    pub fn service(&self, dtid: u16) -> Option<&Compound> {
        self.types.get(*self.services.get(&dtid)?)
    }
    /// All messages with a data type id, by name.
    pub fn message_types(&self) -> Vec<&Compound> {
        let mut v: Vec<&Compound> = self.messages.values().filter_map(|&i| self.types.get(i)).collect();
        v.sort_by(|a, b| a.full_name.cmp(&b.full_name));
        v
    }

    /// Smallest encoded size in bits (a dynamic array counts 0, as the tail array rule allows).
    pub fn min_bits(&self, t: &Ty) -> usize {
        match t {
            Ty::Prim(p) => p.bits as usize,
            Ty::Void(n) => *n as usize,
            Ty::Array { elem, max, dynamic } => {
                if *dynamic {
                    0
                } else {
                    self.min_bits(elem) * *max as usize
                }
            }
            Ty::Compound(c) => self.types.get(*c).map_or(0, |t| self.section_min_bits(&t.request)),
        }
    }

    pub fn section_min_bits(&self, s: &Section) -> usize {
        if s.fields.is_empty() {
            return 0;
        }
        let lens = s.fields.iter().map(|f| self.min_bits(&f.ty));
        if s.union {
            lens.min().unwrap_or(0) + union_tag_bits(s.fields.len())
        } else {
            lens.sum()
        }
    }
}

/// Bits of a union's tag: enough for `n` choices (at least 1).
pub fn union_tag_bits(n: usize) -> usize {
    let m = n.saturating_sub(1).max(1);
    (usize::BITS - m.leading_zeros()) as usize
}

/// Bits of a dynamic array's length: enough for `max`.
pub fn array_len_bits(max: u16) -> usize {
    (u16::BITS - max.leading_zeros()) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_check_value() {
        // The CRC-64-WE check value the specification and pydronecan use.
        let mut s = Signature::new();
        s.add(b"123");
        s.add(b"456789");
        assert_eq!(s.value(), 0x62EC_59E3_F1A4_F00A);
        assert_eq!(crc16(0xFFFF, b"123456789"), 0x29B1);
    }

    #[test]
    fn every_builtin_type_parses() {
        let reg = Registry::builtin();
        assert_eq!(reg.types.len(), DSDL_FILES.len());
        assert!(reg.message(341).is_some_and(|t| t.full_name == "uavcan.protocol.NodeStatus"));
        assert!(reg.service(11).is_some_and(|t| t.full_name == "uavcan.protocol.param.GetSet"));
    }

    /// Signatures published with the DroneCAN types (the libcanard / dronecan_dsdlc headers),
    /// computed here from the definitions.
    #[test]
    fn signatures_match_the_published_ones() {
        let reg = Registry::builtin();
        for (name, sig) in [
            ("uavcan.protocol.NodeStatus", 0x0F08_68D0_C1A7_C6F1u64),
            ("uavcan.protocol.GetNodeInfo", 0xEE46_8A81_21C4_6A9E),
            ("uavcan.protocol.param.GetSet", 0xA7B6_22F9_39D1_A4D5),
            ("uavcan.protocol.param.ExecuteOpcode", 0x3B13_1AC5_EB69_D2CD),
            ("uavcan.protocol.RestartNode", 0x569E_0539_4A30_17F0),
            ("uavcan.protocol.file.BeginFirmwareUpdate", 0xB7D7_25DF_7272_4126),
            ("uavcan.protocol.file.Read", 0x8DCD_CA93_9F33_F678),
            ("uavcan.protocol.dynamic_node_id.Allocation", 0x0B2A_8126_20A1_1D40),
        ] {
            assert_eq!(reg.by_name(name).unwrap().signature, sig, "{name}");
        }
    }

    #[test]
    fn tag_and_length_widths() {
        assert_eq!(union_tag_bits(2), 1);
        assert_eq!(union_tag_bits(3), 2);
        assert_eq!(union_tag_bits(5), 3);
        assert_eq!(array_len_bits(92), 7);
        assert_eq!(array_len_bits(128), 8);
        assert_eq!(array_len_bits(16), 5);
    }
}
