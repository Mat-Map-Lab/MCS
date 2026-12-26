//! Reads a LevelDB folder, the way a web view keeps its local storage, without changing it: no
//! lock, no recovery, nothing written. Formats: LevelDB's own documentation (doc/log_format.md,
//! doc/table_format.md) and Snappy's format description.
//!
//! The files may be damaged or cut short: what can be read is used, never a panic.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::Path;
use std::sync::LazyLock;

/// A web page may keep about 10 MB; a table is about 2 MB.
const MAX_FILE: u64 = 64 << 20;
const MAX_FILES: usize = 2000;

#[derive(Default)]
pub struct Found {
    pub values: BTreeMap<Vec<u8>, Vec<u8>>,
    /// Something in it couldn't be read.
    pub damaged: bool,
}

/// The newest value of each key that starts with `prefix`. Err: a file can't be opened, as when
/// its program still runs.
pub fn read(dir: &Path, prefix: &[u8]) -> io::Result<Found> {
    let mut db = Db {
        prefix,
        newest: BTreeMap::new(),
        damaged: false,
    };
    // LevelDB's own list of its files isn't needed: it deletes the ones it replaced, and in any
    // that is left the changes have lower numbers.
    for e in std::fs::read_dir(dir)?.take(MAX_FILES) {
        let path = e?.path();
        match path.extension().and_then(|x| x.to_str()) {
            Some("log") => db.log(&file(&path)?),
            Some("ldb" | "sst") => db.table(&file(&path)?),
            _ => {}
        }
    }
    Ok(Found {
        values: db.newest.into_iter().filter_map(|(k, (_, v))| Some((k, v?))).collect(),
        damaged: db.damaged,
    })
}

fn file(path: &Path) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(MAX_FILE).read_to_end(&mut data)?;
    Ok(data)
}

struct Db<'a> {
    prefix: &'a [u8],
    /// By key: the number of the change, and the value; none once deleted.
    newest: BTreeMap<Vec<u8>, (u64, Option<Vec<u8>>)>,
    damaged: bool,
}

impl Db<'_> {
    fn put(&mut self, key: &[u8], number: u64, value: Option<&[u8]>) {
        if key.starts_with(self.prefix) && self.newest.get(key).is_none_or(|n| n.0 <= number) {
            self.newest.insert(key.into(), (number, value.map(Into::into)));
        }
    }

    /// The changes since the last table.
    fn log(&mut self, data: &[u8]) {
        let (records, whole) = records(data);
        self.damaged |= !whole;
        for r in records {
            self.damaged |= self.batch(&r).is_none();
        }
    }

    fn batch(&mut self, record: &[u8]) -> Option<()> {
        let mut r = Bytes(record);
        let first = r.u64()?;
        let count = r.u32()?;
        for i in 0..u64::from(count) {
            let kind = r.byte()?;
            let key = r.sized()?;
            let value = match kind {
                0 => None,
                1 => Some(r.sized()?),
                _ => return None,
            };
            self.put(key, first.saturating_add(i), value);
        }
        Some(())
    }

    fn table(&mut self, data: &[u8]) {
        let index = data.len().checked_sub(FOOTER).and_then(|at| {
            let mut footer = Bytes(data.get(at..)?);
            if !footer.0.ends_with(&TABLE_MAGIC.to_le_bytes()) {
                return None;
            }
            footer.handle()?; // Filters.
            block(data, footer.handle()?)
        });
        let Some(index) = index else {
            self.damaged = true;
            return;
        };
        self.damaged |= !each(&index, |_, handle| {
            let entries = Bytes(handle).handle().and_then(|h| block(data, h));
            let whole = entries.is_some_and(|entries| {
                each(&entries, |key, value| {
                    let Some((key, tag)) = key.split_last_chunk::<8>() else { return false };
                    let tag = u64::from_le_bytes(*tag);
                    self.put(key, tag >> 8, (tag & 0xff == 1).then_some(value));
                    true
                })
            });
            // The other blocks are still good.
            self.damaged |= !whole;
            true
        });
    }
}

const FOOTER: usize = 48;
const TABLE_MAGIC: u64 = 0xdb47_7524_8b80_fb57;

/// A block's content, unpacked.
fn block(data: &[u8], (at, size): (usize, usize)) -> Option<Vec<u8>> {
    let end = at.checked_add(size)?;
    let content = data.get(at..end)?;
    let (kind, sum) = data.get(end..end.checked_add(5)?)?.split_first()?;
    if unmask(sum)? != crc32c(&[content, &[*kind]]) {
        return None;
    }
    match kind {
        0 => Some(content.into()),
        1 => unsnap(content),
        _ => None,
    }
}

/// Every entry of a block, each key sharing its start with the one before. False: damaged, or `f`
/// says so.
fn each(block: &[u8], mut f: impl FnMut(&[u8], &[u8]) -> bool) -> bool {
    let entries = || {
        let (rest, restarts) = block.split_last_chunk::<4>()?;
        let restarts = usize::try_from(u32::from_le_bytes(*restarts)).ok()?;
        rest.get(..rest.len().checked_sub(restarts.checked_mul(4)?)?)
    };
    let Some(entries) = entries() else { return false };
    let (mut r, mut key) = (Bytes(entries), Vec::new());
    while !r.0.is_empty() {
        let mut next = || {
            let (shared, own, value) = (r.size()?, r.size()?, r.size()?);
            if shared > key.len() {
                return None;
            }
            key.truncate(shared);
            key.extend_from_slice(r.take(own)?);
            r.take(value)
        };
        let Some(value) = next() else { return false };
        if !f(&key, value) {
            return false;
        }
    }
    true
}

const LOG_BLOCK: usize = 32 * 1024;

/// A log file's records, and whether all of it could be read. One cut off at the end was never
/// finished: that is no damage.
fn records(data: &[u8]) -> (Vec<Vec<u8>>, bool) {
    let (mut out, mut whole) = (Vec::new(), true);
    let mut open: Option<Vec<u8>> = None;
    let last = data.len().saturating_sub(1) / LOG_BLOCK;
    for (i, block) in data.chunks(LOG_BLOCK).enumerate() {
        let mut r = Bytes(block);
        // Less than a header is filled with zeros.
        while r.0.len() >= 7 {
            let mut next = || {
                let sum = unmask(r.take(4)?)?;
                let size = usize::from(u16::from_le_bytes(*r.take(2)?.first_chunk()?));
                let kind = r.byte()?;
                Some((sum, kind, r.take(size)?))
            };
            let Some((sum, kind, part)) = next() else {
                whole &= i == last;
                open = None;
                break;
            };
            if kind == 0 && part.is_empty() {
                break; // Room made ahead.
            }
            if sum != crc32c(&[&[kind], part]) {
                whole = false;
                open = None;
                break;
            }
            match (kind, open.take()) {
                (1, _) => out.push(part.to_vec()),
                (2, _) => open = Some(part.to_vec()),
                (3 | 4, Some(mut o)) => {
                    o.extend_from_slice(part);
                    if kind == 4 { out.push(o) } else { open = Some(o) }
                }
                _ => whole = false,
            }
        }
    }
    (out, whole)
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn byte(&mut self) -> Option<u8> {
        let (a, b) = self.0.split_first()?;
        self.0 = b;
        Some(*a)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(*self.take(4)?.first_chunk()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(*self.take(8)?.first_chunk()?))
    }

    fn varint(&mut self) -> Option<u64> {
        let mut v = 0;
        for i in 0..10 {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f) << (7 * i);
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }

    fn size(&mut self) -> Option<usize> {
        self.varint()?.try_into().ok()
    }

    /// Bytes after their length.
    fn sized(&mut self) -> Option<&'a [u8]> {
        let n = self.size()?;
        self.take(n)
    }

    /// Where a block is, and how long.
    fn handle(&mut self) -> Option<(usize, usize)> {
        Some((self.size()?, self.size()?))
    }
}

// --------------------------------------------------------------------------------------- checksums

fn crc_table() -> [u32; 256] {
    let bit = |c: u32, _| if c & 1 == 1 { (c >> 1) ^ 0x82f6_3b78 } else { c >> 1 };
    std::array::from_fn(|i| (0..8).fold(i as u32, bit))
}

fn crc32c(parts: &[&[u8]]) -> u32 {
    static TABLE: LazyLock<[u32; 256]> = LazyLock::new(crc_table);
    let table = &*TABLE;
    let of = |byte: u32| table.get(byte as usize).copied().unwrap_or_default();
    !parts.iter().copied().flatten().fold(!0, |c, b| (c >> 8) ^ of((c ^ u32::from(*b)) & 0xff))
}

/// As stored: turned round and moved, so that a sum of sums isn't taken.
fn unmask(stored: &[u8]) -> Option<u32> {
    let v = u32::from_le_bytes(*stored.first_chunk()?);
    Some(v.wrapping_sub(0xa282_ead8).rotate_left(15))
}

// ------------------------------------------------------------------------------------------ Snappy

fn unsnap(data: &[u8]) -> Option<Vec<u8>> {
    let mut r = Bytes(data);
    let size = r.size().filter(|s| *s as u64 <= MAX_FILE)?;
    let mut out: Vec<u8> = Vec::new();
    while !r.0.is_empty() {
        let tag = usize::from(r.byte()?);
        let mut number = |bytes: usize| Some(r.take(bytes)?.iter().rev().fold(0_usize, |n, b| n << 8 | usize::from(*b)));
        let (len, back) = match tag & 3 {
            0 => {
                let n = tag >> 2;
                let len = if n < 60 { n } else { number(n - 59)? };
                out.extend_from_slice(r.take(len.checked_add(1)?)?);
                if out.len() > size {
                    return None;
                }
                continue;
            }
            1 => ((tag >> 2 & 7) + 4, (tag >> 5) << 8 | number(1)?),
            2 => ((tag >> 2) + 1, number(2)?),
            _ => ((tag >> 2) + 1, number(4)?),
        };
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        if out.len() + len > size {
            return None;
        }
        // It may run into what it writes.
        for i in from..from + len {
            let b = *out.get(i)?;
            out.push(b);
        }
    }
    (out.len() == size).then_some(out)
}
