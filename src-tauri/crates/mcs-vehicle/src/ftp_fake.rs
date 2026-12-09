//! A MAVLink FTP server over an in-memory file system, for the loopback tests and the
//! `sim_vehicle` example: no I/O, [`FakeFtp::handle`] turns one request payload into the
//! replies a vehicle would send. Behaves as ArduPilot does where the spec leaves room: one
//! session, bursts run to the end of the file, `CreateFile` replaces a file, and a request
//! numbered one less than the last reply gets that reply again (a retry whose answer was lost).

use std::collections::{BTreeMap, BTreeSet};

use crate::ftp::*;

pub struct FakeFtp {
    pub files: BTreeMap<String, Vec<u8>>,
    pub dirs: BTreeSet<String>,
    /// Answer `BurstReadFile` (else UnknownCommand, as a vehicle without burst mode).
    pub burst: bool,
    /// At most this many packets per burst before `burst_complete` (0: to the end of the file).
    pub burst_max: usize,
    /// Report file sizes on open (else 0, as for some virtual files).
    pub sizes_on_open: bool,
    /// `Rename` onto an existing file replaces it (else it fails, as on FAT).
    pub rename_replaces: bool,
    /// Every `Rename` of this path fails (a vehicle that refuses one for its own reasons).
    pub broken_rename_from: Option<String>,
    session: Option<Session>,
    /// The last reply sent.
    last: Option<[u8; 251]>,
}

struct Session {
    id: u8,
    path: String,
    write: bool,
}

/// A path as a key: leading `/`, no trailing one, no empty parts.
pub fn norm(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    format!("/{}", parts.join("/"))
}

fn parent(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].into(),
    }
}

impl Default for FakeFtp {
    fn default() -> Self {
        let mut dirs = BTreeSet::new();
        dirs.insert("/".to_string());
        FakeFtp { files: BTreeMap::new(), dirs, burst: true, burst_max: 0, sizes_on_open: true, rename_replaces: true, broken_rename_from: None, session: None, last: None }
    }
}

impl FakeFtp {
    /// Add a file, creating its folders.
    pub fn put(&mut self, path: &str, data: impl Into<Vec<u8>>) {
        let path = norm(path);
        let mut dir = parent(&path);
        while dir != "/" {
            self.dirs.insert(dir.clone());
            dir = parent(&dir);
        }
        self.files.insert(path, data.into());
    }

    pub fn file(&self, path: &str) -> Option<&Vec<u8>> {
        self.files.get(&norm(path))
    }

    /// The replies to one request payload.
    pub fn handle(&mut self, payload: &[u8; 251]) -> Vec<[u8; 251]> {
        let req = Packet::decode(payload);
        if let Some(last) = self.last
            && Packet::decode(&last).seq == req.seq.wrapping_add(1)
        {
            return vec![last];
        }
        let replies: Vec<[u8; 251]> = self.answer(&req).into_iter().map(|p| p.encode()).collect();
        if let Some(last) = replies.last() {
            self.last = Some(*last);
        }
        replies
    }

    fn answer(&mut self, req: &Packet) -> Vec<Packet> {
        let ack = |data: Vec<u8>| Packet {
            seq: req.seq.wrapping_add(1),
            session: req.session,
            opcode: ACK,
            req_opcode: req.opcode,
            size: data.len() as u8,
            offset: req.offset,
            data,
            ..Default::default()
        };
        let nak = |code: u8| Packet { opcode: NAK, ..ack(vec![code]) };
        let arg = String::from_utf8_lossy(&req.data).to_string();
        let path = norm(&arg);
        match req.opcode {
            RESET_SESSIONS => {
                self.session = None;
                vec![ack(Vec::new())]
            }
            TERMINATE_SESSION => {
                if self.session.as_ref().is_some_and(|s| s.id == req.session) {
                    self.session = None;
                    vec![ack(Vec::new())]
                } else {
                    vec![nak(ERR_INVALID_SESSION)]
                }
            }
            LIST_DIRECTORY => {
                if !self.dirs.contains(&path) {
                    return vec![nak(ERR_FILE_NOT_FOUND)];
                }
                let prefix = if path == "/" { "/".to_string() } else { format!("{path}/") };
                let child = |p: &String| p.strip_prefix(&prefix).filter(|r| !r.is_empty() && !r.contains('/')).map(String::from);
                let mut entries: Vec<String> = vec!["D.".into(), "D..".into()];
                entries.extend(self.dirs.iter().filter_map(|d| child(d).map(|n| format!("D{n}"))));
                entries.extend(self.files.iter().filter_map(|(f, d)| child(f).map(|n| format!("F{n}\t{}", d.len()))));
                let mut data = Vec::new();
                for e in entries.iter().skip(req.offset as usize) {
                    if data.len() + e.len() + 1 > MAX_DATA {
                        break;
                    }
                    data.extend_from_slice(e.as_bytes());
                    data.push(0);
                }
                if data.is_empty() { vec![nak(ERR_EOF)] } else { vec![ack(data)] }
            }
            OPEN_FILE_RO => {
                if self.session.is_some() {
                    return vec![nak(5)];
                }
                let Some(f) = self.files.get(&path) else { return vec![nak(ERR_FILE_NOT_FOUND)] };
                let size = if self.sizes_on_open { f.len() as u32 } else { 0 };
                self.session = Some(Session { id: 1, path, write: false });
                vec![Packet { session: 1, ..ack(size.to_le_bytes().to_vec()) }]
            }
            CREATE_FILE => {
                if self.session.is_some() {
                    return vec![nak(5)];
                }
                if !self.dirs.contains(&parent(&path)) {
                    return vec![nak(ERR_FILE_NOT_FOUND)];
                }
                self.files.insert(path.clone(), Vec::new());
                self.session = Some(Session { id: 1, path, write: true });
                vec![Packet { session: 1, ..ack(Vec::new()) }]
            }
            READ_FILE | BURST_READ_FILE => {
                if req.opcode == BURST_READ_FILE && !self.burst {
                    return vec![nak(ERR_UNKNOWN_COMMAND)];
                }
                let Some(s) = self.session.as_ref().filter(|s| s.id == req.session && !s.write) else {
                    return vec![nak(ERR_INVALID_SESSION)];
                };
                let data = &self.files[&s.path];
                let chunk = |at: usize| data[at..(at + MAX_DATA).min(data.len())].to_vec();
                let at = req.offset as usize;
                if at >= data.len() {
                    return vec![nak(ERR_EOF)];
                }
                if req.opcode == READ_FILE {
                    return vec![ack(chunk(at))];
                }
                let mut out = Vec::new();
                let mut seq = req.seq;
                let mut o = at;
                while o < data.len() && (self.burst_max == 0 || out.len() < self.burst_max) {
                    seq = seq.wrapping_add(1);
                    out.push(Packet { seq, offset: o as u32, ..ack(chunk(o)) });
                    o += MAX_DATA;
                }
                if o >= data.len() {
                    seq = seq.wrapping_add(1);
                    out.push(Packet { seq, offset: o as u32, ..nak(ERR_EOF) });
                }
                if let Some(last) = out.last_mut() {
                    last.burst_complete = true;
                }
                out
            }
            WRITE_FILE => {
                let Some(s) = self.session.as_ref().filter(|s| s.id == req.session && s.write) else {
                    return vec![nak(ERR_INVALID_SESSION)];
                };
                let f = self.files.get_mut(&s.path).expect("open file");
                let end = req.offset as usize + req.data.len();
                if f.len() < end {
                    f.resize(end, 0);
                }
                f[req.offset as usize..end].copy_from_slice(&req.data);
                vec![ack(Vec::new())]
            }
            REMOVE_FILE => match self.files.remove(&path) {
                Some(_) => vec![ack(Vec::new())],
                None => vec![nak(ERR_FILE_NOT_FOUND)],
            },
            CREATE_DIRECTORY => {
                if self.dirs.contains(&path) || self.files.contains_key(&path) {
                    vec![nak(ERR_FILE_EXISTS)]
                } else if !self.dirs.contains(&parent(&path)) {
                    vec![nak(ERR_FILE_NOT_FOUND)]
                } else {
                    self.dirs.insert(path);
                    vec![ack(Vec::new())]
                }
            }
            REMOVE_DIRECTORY => {
                let inside = format!("{path}/");
                if !self.dirs.contains(&path) || path == "/" {
                    vec![nak(ERR_FILE_NOT_FOUND)]
                } else if self.dirs.iter().chain(self.files.keys()).any(|p| p.starts_with(&inside)) {
                    vec![nak(ERR_FAIL)]
                } else {
                    self.dirs.remove(&path);
                    vec![ack(Vec::new())]
                }
            }
            RENAME => {
                let mut parts = req.data.split(|&b| b == 0);
                let from = norm(&String::from_utf8_lossy(parts.next().unwrap_or_default()));
                let to = norm(&String::from_utf8_lossy(parts.next().unwrap_or_default()));
                if self.broken_rename_from.as_deref().map(norm) == Some(from.clone()) || (self.files.contains_key(&from) && self.files.contains_key(&to) && !self.rename_replaces) {
                    vec![nak(ERR_FAIL)]
                } else if let Some(d) = self.files.remove(&from) {
                    self.files.insert(to, d);
                    vec![ack(Vec::new())]
                } else if self.dirs.contains(&from) && from != "/" {
                    let moved = |p: &String| p == &from || p.starts_with(&format!("{from}/"));
                    let rename = |p: &String| format!("{to}{}", &p[from.len()..]);
                    let dirs: Vec<String> = self.dirs.iter().filter(|p| moved(p)).cloned().collect();
                    for d in dirs {
                        self.dirs.remove(&d);
                        self.dirs.insert(rename(&d));
                    }
                    let files: Vec<String> = self.files.keys().filter(|p| moved(p)).cloned().collect();
                    for f in files {
                        let d = self.files.remove(&f).expect("listed");
                        self.files.insert(rename(&f), d);
                    }
                    vec![ack(Vec::new())]
                } else {
                    vec![nak(ERR_FILE_NOT_FOUND)]
                }
            }
            CALC_FILE_CRC32 => match self.files.get(&path) {
                Some(d) => vec![ack(crc32(0, d).to_le_bytes().to_vec())],
                None => vec![nak(ERR_FILE_NOT_FOUND)],
            },
            _ => vec![nak(ERR_UNKNOWN_COMMAND)],
        }
    }
}
