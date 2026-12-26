//! Writing small ULog files, for tests (here and in the app's).

/// A value, by its ULog type.
#[derive(Debug, Clone, Copy)]
pub enum Value {
    U8(u8),
    U16(u16),
    I32(i32),
    U32(u32),
    U64(u64),
    F(f32),
    D(f64),
}

impl Value {
    fn bytes(self) -> Vec<u8> {
        match self {
            Value::U8(x) => vec![x],
            Value::U16(x) => x.to_le_bytes().into(),
            Value::I32(x) => x.to_le_bytes().into(),
            Value::U32(x) => x.to_le_bytes().into(),
            Value::U64(x) => x.to_le_bytes().into(),
            Value::F(x) => x.to_le_bytes().into(),
            Value::D(x) => x.to_le_bytes().into(),
        }
    }
}

pub struct Writer {
    out: Vec<u8>,
    next: u16,
}

impl Writer {
    /// A log started at `start_us`, its flag bits as given (compatible, incompatible: the first
    /// byte of each).
    pub fn new(start_us: u64, compat: u8, incompat: u8) -> Self {
        let mut w = Writer {
            out: vec![0x55, 0x4c, 0x6f, 0x67, 0x01, 0x12, 0x35, 1],
            next: 0,
        };
        w.out.extend(start_us.to_le_bytes());
        let mut flags = [0u8; 40];
        (flags[0], flags[8]) = (compat, incompat);
        w.message(b'B', &flags);
        w
    }

    /// Any message.
    pub fn message(&mut self, ty: u8, body: &[u8]) {
        self.out.extend((body.len() as u16).to_le_bytes());
        self.out.push(ty);
        self.out.extend(body);
    }

    fn keyed(&mut self, ty: u8, before: &[u8], key: &str, value: &[u8]) {
        self.message(ty, &[before, &[key.len() as u8], key.as_bytes(), value].concat());
    }

    /// "vehicle_status:uint64_t timestamp;uint8_t nav_state;"
    pub fn format(&mut self, format: &str) {
        self.message(b'F', format.as_bytes());
    }

    pub fn info_text(&mut self, key: &str, text: &str) {
        self.keyed(b'I', &[], &format!("char[{}] {key}", text.len()), text.as_bytes());
    }

    pub fn info_u32(&mut self, key: &str, v: u32) {
        self.keyed(b'I', &[], &format!("uint32_t {key}"), &v.to_le_bytes());
    }

    /// `I32` or `F`.
    pub fn param(&mut self, name: &str, v: Value) {
        self.keyed(b'P', &[], &format!("{} {name}", param_type(v)), &v.bytes());
    }

    /// `types`: 1 the system's default, 2 the configuration's.
    pub fn param_default(&mut self, types: u8, name: &str, v: Value) {
        self.keyed(b'Q', &[types], &format!("{} {name}", param_type(v)), &v.bytes());
    }

    /// Subscribe to a topic's instance; returns its message id.
    pub fn subscribe(&mut self, topic: &str, multi: u8) -> u16 {
        let id = self.next;
        self.next += 1;
        self.message(b'A', &[&[multi], &id.to_le_bytes()[..], topic.as_bytes()].concat());
        id
    }

    pub fn data(&mut self, id: u16, values: &[Value]) {
        let body: Vec<u8> = id.to_le_bytes().into_iter().chain(values.iter().flat_map(|v| v.bytes())).collect();
        self.message(b'D', &body);
    }

    pub fn text(&mut self, level: u8, time_us: u64, text: &str) {
        self.message(b'L', &[&[b'0' + level], &time_us.to_le_bytes()[..], text.as_bytes()].concat());
    }

    pub fn sync(&mut self) {
        self.message(b'S', &[0x2F, 0x73, 0x13, 0x20, 0x25, 0x0C, 0xBB, 0x12]);
    }

    /// Bytes as they are (damage, for tests).
    pub fn raw(&mut self, bytes: &[u8]) {
        self.out.extend(bytes);
    }

    /// Data from here on is appended (the flag bits must say so).
    pub fn append_here(&mut self) {
        // Header 16, message header 3, both flag fields 16.
        let at = (self.out.len() as u64).to_le_bytes();
        for (to, from) in self.out.iter_mut().skip(35).zip(at) {
            *to = from;
        }
    }

    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

fn param_type(v: Value) -> &'static str {
    if matches!(v, Value::I32(_)) { "int32_t" } else { "float" }
}
