//! Writing small DataFlash logs, for tests (here and in the app's): FMT, FMTU / UNIT / MULT and
//! messages, as ArduPilot lays them out.

use crate::log::FMT_ID;

/// A field's value, by its format letter.
#[derive(Debug, Clone, Copy)]
pub enum Value<'a> {
    /// `B` / `M`
    B(u8),
    /// `b`
    SB(i8),
    /// `H`
    H(u16),
    /// `c` (the value × 100) or `h`
    C(i16),
    /// `I`
    I(u32),
    /// `i` / `L` (degrees × 10⁷)
    L(i32),
    /// `Q`
    Q(u64),
    /// `f`
    F(f32),
    /// `d`
    D(f64),
    /// `n` (4 bytes)
    Sn(&'a str),
    /// `N` (16 bytes)
    N(&'a str),
    /// `Z` (64 bytes)
    Z(&'a str),
}

pub struct Writer {
    out: Vec<u8>,
    next: u8,
    units: bool,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

fn text(out: &mut Vec<u8>, s: &str, len: usize) {
    let mut b = s.as_bytes().to_vec();
    b.resize(len, 0);
    out.extend_from_slice(&b);
}

const UNIT: u8 = 1;
const MULT: u8 = 2;
const FMTU: u8 = 3;

impl Writer {
    pub fn new() -> Self {
        Writer {
            out: Vec::new(),
            next: 10,
            units: false,
        }
    }

    #[allow(clippy::panic)] // only tests write logs with it
    fn fmt(&mut self, id: u8, name: &str, letters: &str, columns: &str) {
        let len = 3 + letters
            .bytes()
            .map(|c| match c {
                b'b' | b'B' | b'M' => 1,
                b'h' | b'H' | b'c' | b'C' => 2,
                b'i' | b'I' | b'f' | b'e' | b'E' | b'L' | b'n' => 4,
                b'd' | b'q' | b'Q' => 8,
                b'N' => 16,
                b'Z' | b'a' => 64,
                _ => panic!("format letter {c}"),
            })
            .sum::<usize>();
        self.out.extend_from_slice(&[0xA3, 0x95, FMT_ID, id, len as u8]);
        text(&mut self.out, name, 4);
        text(&mut self.out, letters, 16);
        text(&mut self.out, columns, 64);
    }

    /// The unit and multiplier tables (UNIT, MULT) of an ArduPilot log, a few of each.
    pub fn units(&mut self) {
        self.units = true;
        self.fmt(UNIT, "UNIT", "QbZ", "TimeUS,Id,Label");
        self.fmt(MULT, "MULT", "Qbd", "TimeUS,Id,Mult");
        self.fmt(FMTU, "FMTU", "QBNN", "TimeUS,FmtType,UnitIds,MultIds");
        for (id, label) in [
            ('s', "s"),
            ('d', "deg"),
            ('m', "m"),
            ('D', "deglatitude"),
            ('U', "deglongitude"),
            ('A', "A"),
            ('v', "V"),
            ('n', "m/s"),
        ] {
            self.msg(UNIT, &[Value::Q(0), Value::SB(id as i8), Value::Z(label)]);
        }
        for (id, m) in [('-', 0.0), ('0', 1.0), ('B', 1e-2), ('C', 1e-3), ('F', 1e-6), ('G', 1e-7)] {
            self.msg(MULT, &[Value::Q(0), Value::SB(id as i8), Value::D(m)]);
        }
    }

    /// Declare a message type (FMT, and FMTU when `units` gives unit and multiplier letters);
    /// returns its type id.
    pub fn format(&mut self, name: &str, letters: &str, columns: &str, units: Option<(&str, &str)>) -> u8 {
        let id = self.next;
        self.next += 1;
        self.fmt(id, name, letters, columns);
        if let Some((u, m)) = units {
            assert!(self.units, "units() first");
            self.msg(FMTU, &[Value::Q(0), Value::B(id), Value::N(u), Value::N(m)]);
        }
        id
    }

    /// One message of type `id`, its fields in order.
    pub fn msg(&mut self, id: u8, values: &[Value]) {
        self.out.extend_from_slice(&[0xA3, 0x95, id]);
        for v in values {
            match *v {
                Value::B(x) => self.out.push(x),
                Value::SB(x) => self.out.push(x as u8),
                Value::H(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::C(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::I(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::L(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::Q(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::F(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::D(x) => self.out.extend_from_slice(&x.to_le_bytes()),
                Value::Sn(s) => text(&mut self.out, s, 4),
                Value::N(s) => text(&mut self.out, s, 16),
                Value::Z(s) => text(&mut self.out, s, 64),
            }
        }
    }

    /// Bytes as they are (damage, for tests).
    pub fn raw(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}
