//! DroneCAN serialization: a DSDL value ([`Value`]) to and from the bytes of a transfer.
//!
//! Rules (DroneCAN specification, as pydronecan implements them):
//! - Fields follow each other bit by bit, with no padding between them; bits fill each byte from
//!   its most significant bit.
//! - A scalar of N bits is written least significant byte first: whole bytes, then the remaining
//!   high N mod 8 bits.
//! - A dynamic array starts with its length in just enough bits for its maximum, except in the
//!   *tail array* position (the last field of the transfer, recursively into the last field of a
//!   nested type) when its elements are 8 bits or more: then the length is left out and the array
//!   runs to the end of the payload. CAN FD transfers never use the tail rule.
//! - A union starts with its tag (the index of the field present) in just enough bits for the
//!   number of fields.
//! - Encoding saturates a value to its type's range (`saturated`, the default) or keeps its low
//!   bits (`truncated`).

use super::dsdl::{Kind, Prim, PrimKind, Registry, Section, Ty, array_len_bits, union_tag_bits};

/// A decoded DSDL value. Void padding is not kept.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    UInt(u64),
    Int(i64),
    Float(f64),
    Array(Vec<Value>),
    /// Fields in definition order.
    Struct(Vec<(String, Value)>),
    /// The field present and its value.
    Union(String, Box<Value>),
}

impl Value {
    /// A struct from (name, value) pairs; fields left out encode as zero / empty.
    pub fn record<const N: usize>(fields: [(&str, Value); N]) -> Value {
        Value::Struct(fields.into_iter().map(|(n, v)| (n.to_string(), v)).collect())
    }
    /// A byte array (a DSDL `uint8[]`, e.g. a name).
    pub fn bytes(b: &[u8]) -> Value {
        Value::Array(b.iter().map(|&x| Value::UInt(x as u64)).collect())
    }
    pub fn union(field: &str, v: Value) -> Value {
        Value::Union(field.to_string(), Box::new(v))
    }
    pub fn empty() -> Value {
        Value::Struct(Vec::new())
    }

    /// A field of a struct (or the value of a union whose field has that name).
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Struct(f) => f.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            Value::Union(n, v) if n == name => Some(v),
            _ => None,
        }
    }
    /// A field by dotted path: `status.health`.
    pub fn path(&self, path: &str) -> Option<&Value> {
        path.split('.').try_fold(self, |v, p| v.get(p))
    }
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Value::Bool(b) => Some(b as u8 as f64),
            Value::UInt(u) => Some(u as f64),
            Value::Int(i) => Some(i as f64),
            Value::Float(f) => Some(f),
            _ => None,
        }
    }
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Value::Bool(b) => Some(b as u64),
            Value::UInt(u) => Some(u),
            Value::Int(i) if i >= 0 => Some(i as u64),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Value::Bool(b) => Some(b as i64),
            Value::UInt(u) => i64::try_from(u).ok(),
            Value::Int(i) => Some(i),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        self.as_u64().map(|v| v != 0)
    }
    /// The bytes of a `uint8` array.
    pub fn as_bytes(&self) -> Option<Vec<u8>> {
        match self {
            Value::Array(a) => a.iter().map(|v| v.as_u64().map(|b| b as u8)).collect(),
            _ => None,
        }
    }
    /// A `uint8` array as text (names, paths, log lines).
    pub fn as_text(&self) -> Option<String> {
        self.as_bytes().map(|b| String::from_utf8_lossy(&b).trim_end_matches('\0').to_string())
    }
}

struct BitWriter {
    buf: Vec<u8>,
    bits: usize,
}

impl BitWriter {
    fn put(&mut self, value: u64, n: usize) {
        for i in (0..n).rev() {
            if self.bits.is_multiple_of(8) {
                self.buf.push(0);
            }
            if (value >> i) & 1 != 0
                && let Some(last) = self.buf.last_mut()
            {
                *last |= 0x80 >> (self.bits % 8);
            }
            self.bits += 1;
        }
    }
    fn scalar(&mut self, v: u64, n: usize) {
        for i in 0..n / 8 {
            self.put((v >> (8 * i)) & 0xFF, 8);
        }
        let rem = n % 8;
        if rem > 0 {
            self.put((v >> (8 * (n / 8))) & ((1 << rem) - 1), rem);
        }
    }
}

struct BitReader<'a> {
    buf: &'a [u8],
    bit: usize,
}

impl BitReader<'_> {
    fn remaining(&self) -> usize {
        (self.buf.len() * 8).saturating_sub(self.bit)
    }
    fn take(&mut self, n: usize) -> Result<u64, String> {
        if self.remaining() < n {
            return Err("payload too short".into());
        }
        let mut v = 0u64;
        for _ in 0..n {
            let byte = self.buf.get(self.bit / 8).ok_or("payload too short")?;
            let b = (byte >> (7 - self.bit % 8)) & 1;
            v = (v << 1) | b as u64;
            self.bit += 1;
        }
        Ok(v)
    }
    fn scalar(&mut self, n: usize) -> Result<u64, String> {
        let mut v = 0u64;
        for i in 0..n / 8 {
            v |= self.take(8)? << (8 * i);
        }
        let rem = n % 8;
        if rem > 0 {
            v |= self.take(rem)? << (8 * (n / 8));
        }
        Ok(v)
    }
}

/// IEEE 754 half precision (bits) to f32.
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h >> 15) as u32) << 31;
    let exp = ((h >> 10) & 0x1F) as i32;
    let mant = (h & 0x3FF) as u32;
    let bits = match (exp, mant) {
        (0, 0) => sign,
        (0, m) => {
            // Subnormal: normalize.
            let mut e = -14;
            let mut m = m;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (((e + 127) as u32) << 23) | ((m & 0x3FF) << 13)
        }
        (31, 0) => sign | 0x7F80_0000,
        (31, m) => sign | 0x7F80_0000 | (m << 13),
        (e, m) => sign | (((e - 15 + 127) as u32) << 23) | (m << 13),
    };
    f32::from_bits(bits)
}

/// f32 to IEEE 754 half precision (bits), rounding to nearest even; too large becomes infinity.
pub fn f32_to_f16(f: f32) -> u16 {
    let x = f.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xFF) as i32;
    let mant = x & 0x7F_FFFF;
    if exp == 0xFF {
        return sign | 0x7C00 | if mant != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 31 {
        return sign | 0x7C00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = mant | 0x80_0000;
        let shift = (14 - e) as u32;
        let half = 1u32 << (shift - 1);
        let mut r = m >> shift;
        let rest = m & ((1 << shift) - 1);
        if rest > half || (rest == half && r & 1 == 1) {
            r += 1;
        }
        return sign | r as u16;
    }
    let mut r = ((e as u32) << 10) | (mant >> 13);
    let rest = mant & 0x1FFF;
    if rest > 0x1000 || (rest == 0x1000 && r & 1 == 1) {
        r += 1; // may carry into the exponent, up to infinity: correct
    }
    sign | r as u16
}

/// Encode a message or one side of a service (`response`) of type `type_index`. Err: a type that
/// isn't in `reg` (nothing half encoded is sent).
pub fn encode(reg: &Registry, type_index: usize, response: bool, value: &Value, canfd: bool) -> Result<Vec<u8>, String> {
    let t = reg.at(type_index)?;
    let sec = if t.kind == Kind::Service { t.section(response) } else { &t.request };
    let mut w = BitWriter { buf: Vec::new(), bits: 0 };
    encode_section(reg, sec, value, &mut w, !canfd)?;
    Ok(w.buf)
}

/// Decode a message or one side of a service. A CAN FD transfer (`canfd`) has no tail arrays.
pub fn decode(reg: &Registry, type_index: usize, response: bool, payload: &[u8], canfd: bool) -> Result<Value, String> {
    let t = reg.at(type_index)?;
    let sec = if t.kind == Kind::Service { t.section(response) } else { &t.request };
    let mut r = BitReader { buf: payload, bit: 0 };
    decode_section(reg, sec, &mut r, !canfd)
}

fn encode_section(reg: &Registry, sec: &Section, value: &Value, w: &mut BitWriter, tao: bool) -> Result<(), String> {
    if sec.union {
        let named: Vec<&str> = sec.fields.iter().map(|f| f.name.as_deref().unwrap_or("")).collect();
        let (tag, inner) = match value {
            Value::Union(n, v) => (named.iter().position(|x| x == n).unwrap_or(0), Some(v.as_ref())),
            _ => (0, None),
        };
        w.scalar(tag as u64, union_tag_bits(sec.fields.len()));
        if let Some(f) = sec.fields.get(tag) {
            let inner = inner.filter(|_| matches!(value, Value::Union(n, _) if Some(n.as_str()) == f.name.as_deref()));
            encode_ty(reg, &f.ty, inner, w, tao)?;
        }
        return Ok(());
    }
    let last = sec.fields.len().saturating_sub(1);
    for (i, f) in sec.fields.iter().enumerate() {
        let v = f.name.as_deref().and_then(|n| value.get(n));
        encode_ty(reg, &f.ty, v, w, tao && i == last)?;
    }
    Ok(())
}

fn encode_prim(p: &Prim, v: Option<&Value>, w: &mut BitWriter) {
    let n = p.bits as usize;
    let mask = if n == 64 { u64::MAX } else { (1u64 << n) - 1 };
    match p.kind {
        PrimKind::Bool => w.put(v.and_then(Value::as_bool).unwrap_or(false) as u64, 1),
        PrimKind::UInt => {
            let raw: i128 = match v {
                Some(Value::Float(f)) => f.round() as i128,
                Some(v) => v.as_u64().map(|u| u as i128).or_else(|| v.as_i64().map(|i| i as i128)).unwrap_or(0),
                None => 0,
            };
            let u = if p.saturated {
                raw.clamp(0, mask as i128) as u64
            } else {
                (raw as u64) & mask
            };
            w.scalar(u, n);
        }
        PrimKind::Int => {
            let raw: i128 = match v {
                Some(Value::Float(f)) => f.round() as i128,
                Some(Value::UInt(u)) => *u as i128,
                Some(v) => v.as_i64().unwrap_or(0) as i128,
                None => 0,
            };
            let max = (1i128 << (n - 1)) - 1;
            let i = if p.saturated { raw.clamp(-max - 1, max) } else { raw };
            w.scalar((i as u64) & mask, n);
        }
        PrimKind::Float => {
            let f = v.and_then(Value::as_f64).unwrap_or(0.0);
            match n {
                16 => {
                    let lim = 65504.0;
                    let f = if p.saturated && f.is_finite() { f.clamp(-lim, lim) } else { f };
                    w.scalar(f32_to_f16(f as f32) as u64, 16)
                }
                32 => {
                    let lim = f32::MAX as f64;
                    let f = if p.saturated && f.is_finite() { f.clamp(-lim, lim) } else { f };
                    w.scalar((f as f32).to_bits() as u64, 32)
                }
                _ => w.scalar(f.to_bits(), 64),
            }
        }
    }
}

fn encode_ty(reg: &Registry, ty: &Ty, v: Option<&Value>, w: &mut BitWriter, tao: bool) -> Result<(), String> {
    match ty {
        Ty::Void(n) => w.put(0, *n as usize),
        Ty::Prim(p) => encode_prim(p, v, w),
        Ty::Array { elem, max, dynamic } => {
            let items: &[Value] = match v {
                Some(Value::Array(a)) => a.get(..*max as usize).unwrap_or(a),
                _ => &[],
            };
            if !*dynamic {
                for i in 0..*max as usize {
                    encode_ty(reg, elem, items.get(i), w, tao && i + 1 == *max as usize)?;
                }
            } else if tao && reg.min_bits(elem) >= 8 {
                for it in items {
                    encode_ty(reg, elem, Some(it), w, false)?;
                }
            } else {
                w.scalar(items.len() as u64, array_len_bits(*max));
                let last = items.len().saturating_sub(1);
                for (i, it) in items.iter().enumerate() {
                    encode_ty(reg, elem, Some(it), w, tao && i == last)?;
                }
            }
        }
        Ty::Compound(c) => {
            let empty = Value::Struct(Vec::new());
            encode_section(reg, &reg.at(*c)?.request, v.unwrap_or(&empty), w, tao)?;
        }
    }
    Ok(())
}

fn decode_section(reg: &Registry, sec: &Section, r: &mut BitReader, tao: bool) -> Result<Value, String> {
    if sec.union {
        let tag = r.scalar(union_tag_bits(sec.fields.len()))? as usize;
        let f = sec.fields.get(tag).ok_or("bad union tag")?;
        let v = decode_ty(reg, &f.ty, r, tao)?;
        return Ok(Value::Union(f.name.clone().unwrap_or_default(), Box::new(v.unwrap_or(Value::empty()))));
    }
    let last = sec.fields.len().saturating_sub(1);
    let mut out = Vec::with_capacity(sec.fields.len());
    for (i, f) in sec.fields.iter().enumerate() {
        let v = decode_ty(reg, &f.ty, r, tao && i == last)?;
        if let (Some(n), Some(v)) = (&f.name, v) {
            out.push((n.clone(), v));
        }
    }
    Ok(Value::Struct(out))
}

fn decode_prim(p: &Prim, r: &mut BitReader) -> Result<Value, String> {
    let n = p.bits as usize;
    Ok(match p.kind {
        PrimKind::Bool => Value::Bool(r.take(1)? != 0),
        PrimKind::UInt => Value::UInt(r.scalar(n)?),
        PrimKind::Int => {
            let u = r.scalar(n)?;
            let i = if n < 64 && u & (1 << (n - 1)) != 0 {
                (u as i64) - (1i64 << n)
            } else {
                u as i64
            };
            Value::Int(i)
        }
        PrimKind::Float => match n {
            16 => Value::Float(f16_to_f32(r.scalar(16)? as u16) as f64),
            32 => Value::Float(f32::from_bits(r.scalar(32)? as u32) as f64),
            _ => Value::Float(f64::from_bits(r.scalar(64)?)),
        },
    })
}

/// None for void padding.
fn decode_ty(reg: &Registry, ty: &Ty, r: &mut BitReader, tao: bool) -> Result<Option<Value>, String> {
    Ok(Some(match ty {
        Ty::Void(n) => {
            r.take(*n as usize)?;
            return Ok(None);
        }
        Ty::Prim(p) => decode_prim(p, r)?,
        Ty::Array { elem, max, dynamic } => {
            let mut items = Vec::new();
            if !*dynamic {
                for i in 0..*max as usize {
                    items.extend(decode_ty(reg, elem, r, tao && i + 1 == *max as usize)?);
                }
            } else if tao && reg.min_bits(elem) >= 8 {
                while r.remaining() >= 8 && items.len() < *max as usize {
                    items.extend(decode_ty(reg, elem, r, false)?);
                }
            } else {
                let n = r.scalar(array_len_bits(*max))? as usize;
                if n > *max as usize {
                    return Err("array longer than its maximum".into());
                }
                for i in 0..n {
                    items.extend(decode_ty(reg, elem, r, tao && i + 1 == n)?);
                }
            }
            Value::Array(items)
        }
        Ty::Compound(c) => decode_section(reg, &reg.at(*c)?.request, r, tao)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg() -> &'static Registry {
        Registry::builtin()
    }

    #[test]
    fn half_floats() {
        for f in [0.0f32, 1.0, -2.5, 0.333_251_95, 65504.0, 6.1035156e-5, 5.9604645e-8] {
            assert_eq!(f16_to_f32(f32_to_f16(f)), f, "{f}");
        }
        assert_eq!(f32_to_f16(1.0e6), 0x7C00);
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
    }

    /// NodeStatus, laid out by hand from the rules: uptime (32 bits LSB first), then health (2),
    /// mode (3), sub_mode (3) packed MSB first in one byte, then the vendor code.
    #[test]
    fn node_status_bytes() {
        let i = reg().index_of("uavcan.protocol.NodeStatus").unwrap();
        let v = Value::record([
            ("uptime_sec", Value::UInt(0x0102_0304)),
            ("health", Value::UInt(2)),
            ("mode", Value::UInt(3)),
            ("sub_mode", Value::UInt(1)),
            ("vendor_specific_status_code", Value::UInt(0xBEEF)),
        ]);
        let b = encode(reg(), i, false, &v, false).unwrap();
        assert_eq!(b, vec![0x04, 0x03, 0x02, 0x01, 0b10_011_001, 0xEF, 0xBE]);
        assert_eq!(decode(reg(), i, false, &b, false).unwrap(), v);
    }

    /// GetSet request: a 13-bit index (low byte, then 5 high bits), the Value union (3-bit tag),
    /// then the name as a tail array (no length).
    #[test]
    fn getset_request_uses_the_tail_array() {
        let i = reg().index_of("uavcan.protocol.param.GetSet").unwrap();
        let v = Value::record([
            ("index", Value::UInt(0x123)),
            ("value", Value::union("integer_value", Value::Int(-2))),
            ("name", Value::bytes(b"AB")),
        ]);
        let b = encode(reg(), i, false, &v, false).unwrap();
        // index 0x123: byte 0x23, then 0b00001; tag 1 (integer_value) = 001; int64 -2 LSB first;
        // then "AB" with no length.
        let mut w = BitWriter { buf: Vec::new(), bits: 0 };
        w.scalar(0x123, 13);
        w.put(1, 3);
        w.scalar((-2i64) as u64, 64);
        w.put(b'A' as u64, 8);
        w.put(b'B' as u64, 8);
        assert_eq!(b, w.buf);
        assert_eq!(decode(reg(), i, false, &b, false).unwrap(), v);
        // CAN FD: the name carries its 7-bit length.
        let fd = encode(reg(), i, false, &v, true).unwrap();
        assert_eq!(fd.len(), b.len() + 1);
        assert_eq!(decode(reg(), i, false, &fd, true).unwrap(), v);
    }

    #[test]
    fn getset_response_round_trip() {
        let i = reg().index_of("uavcan.protocol.param.GetSet").unwrap();
        let v = Value::record([
            ("value", Value::union("real_value", Value::Float(1.5))),
            ("default_value", Value::union("real_value", Value::Float(0.25))),
            ("max_value", Value::union("real_value", Value::Float(10.0))),
            ("min_value", Value::union("empty", Value::empty())),
            ("name", Value::bytes(b"GPS_TYPE")),
        ]);
        let b = encode(reg(), i, true, &v, false).unwrap();
        assert_eq!(decode(reg(), i, true, &b, false).unwrap(), v);
    }

    #[test]
    fn node_info_round_trip_with_nested_dynamic_array() {
        let i = reg().index_of("uavcan.protocol.GetNodeInfo").unwrap();
        let v = Value::record([
            (
                "status",
                Value::record([
                    ("uptime_sec", Value::UInt(5)),
                    ("health", Value::UInt(0)),
                    ("mode", Value::UInt(0)),
                    ("sub_mode", Value::UInt(0)),
                    ("vendor_specific_status_code", Value::UInt(0)),
                ]),
            ),
            (
                "software_version",
                Value::record([
                    ("major", Value::UInt(1)),
                    ("minor", Value::UInt(7)),
                    ("optional_field_flags", Value::UInt(3)),
                    ("vcs_commit", Value::UInt(0xDEAD_BEEF)),
                    ("image_crc", Value::UInt(0x0123_4567_89AB_CDEF)),
                ]),
            ),
            (
                "hardware_version",
                Value::record([
                    ("major", Value::UInt(2)),
                    ("minor", Value::UInt(1)),
                    ("unique_id", Value::bytes(&[7; 16])),
                    ("certificate_of_authenticity", Value::bytes(b"cert")),
                ]),
            ),
            ("name", Value::bytes(b"org.ardupilot.test")),
        ]);
        let b = encode(reg(), i, true, &v, false).unwrap();
        assert_eq!(decode(reg(), i, true, &b, false).unwrap(), v);
        assert_eq!(
            decode(reg(), i, true, &b, false).unwrap().get("name").unwrap().as_text().unwrap(),
            "org.ardupilot.test"
        );
    }

    #[test]
    fn saturation_and_truncation() {
        let i = reg().index_of("uavcan.protocol.NodeStatus").unwrap();
        let v = Value::record([("health", Value::UInt(9)), ("uptime_sec", Value::Int(-5))]);
        let d = decode(reg(), i, false, &encode(reg(), i, false, &v, false).unwrap(), false).unwrap();
        assert_eq!(d.get("health"), Some(&Value::UInt(3)));
        assert_eq!(d.get("uptime_sec"), Some(&Value::UInt(0)));
    }
}
