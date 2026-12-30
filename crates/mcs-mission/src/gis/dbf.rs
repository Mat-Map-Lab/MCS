//! The names of a shapefile's shapes, from the dBASE table beside it (.dbf). "Attribute records in the
//! dBASE file must be in the same order as records in the main file" (ESRI Shapefile Technical
//! Description, "Overview"). The table's layout: <https://www.clicketyclick.dk/databases/xbase/format/dbf.html>.
//!
//! Without names an area can still be flown, so nothing here is an error: a table that is damaged, has
//! another number of records, or letters it isn't known how to read, gives no names.

use super::name_rank;

const HEADER: usize = 32;
const FIELD: usize = 32;
/// Ends the list of fields.
const LAST: u8 = 0x0D;
/// The code page (byte 29) of Windows ANSI, 1252.
const ANSI: u8 = 0x03;

/// One for each of `records` shapes; empty: none of them has one.
pub(super) fn names(dbf: &[u8], records: usize) -> Vec<String> {
    read(dbf, records).unwrap_or_default()
}

fn read(dbf: &[u8], records: usize) -> Option<Vec<String>> {
    let short = |at: usize| Some(usize::from(u16::from_le_bytes(*dbf.get(at..)?.first_chunk()?)));
    let count = u32::from_le_bytes(*dbf.get(4..)?.first_chunk()?);
    let (start, length, ansi) = (short(8)?, short(10)?, *dbf.get(29)? == ANSI);
    if usize::try_from(count).ok()? != records || length == 0 {
        return None;
    }
    // Each record begins with a mark, for deleted or not.
    let mut at = 1;
    let mut best: Option<(u8, usize, usize)> = None;
    for f in dbf.get(HEADER..start)?.chunks(FIELD) {
        if f.first() == Some(&LAST) {
            break;
        }
        let (name, kind, size) = (f.get(..11)?, *f.get(11)?, usize::from(*f.get(16)?));
        let name = String::from_utf8_lossy(name.split(|b| *b == 0).next()?).into_owned();
        if let Some(rank) = name_rank(&name).filter(|r| kind == b'C' && best.is_none_or(|b| *r < b.0)) {
            best = Some((rank, at, size));
        }
        at += size;
    }
    let (_, from, size) = best.filter(|_| at == length)?;
    let all = dbf.get(start..)?.chunks_exact(length).take(records);
    let names: Option<Vec<String>> = all.map(|r| Some(text(r.get(from..from + size)?, ansi))).collect();
    names.filter(|n| n.len() == records)
}

fn text(bytes: &[u8], ansi: bool) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let bytes = bytes.get(..end).unwrap_or_default();
    // In 1252, but for 0x80 to 0x9F, a byte is the letter's number.
    let ansi = ansi && !bytes.iter().any(|b| (0x80..0xA0).contains(b));
    let read = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // The field ended inside a letter: of UTF-8, unless the file says 1252 and no other letter is of UTF-8.
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 && !(ansi && bytes.iter().take(e.valid_up_to()).all(u8::is_ascii)) => {
            String::from_utf8_lossy(bytes.get(..e.valid_up_to()).unwrap_or_default()).into()
        }
        Err(_) if ansi => bytes.iter().map(|b| char::from(*b)).collect(),
        Err(_) => String::new(),
    };
    read.trim().to_string()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A table of text fields.
    pub fn table(fields: &[(&str, u8)], rows: &[&[&[u8]]]) -> Vec<u8> {
        let mut f = vec![0; HEADER];
        f[0] = 3;
        f[4..8].copy_from_slice(&(rows.len() as u32).to_le_bytes());
        f[8..10].copy_from_slice(&((HEADER + FIELD * fields.len() + 1) as u16).to_le_bytes());
        let length = 1 + fields.iter().map(|f| u16::from(f.1)).sum::<u16>();
        f[10..12].copy_from_slice(&length.to_le_bytes());
        for (name, size) in fields {
            let mut d = [0; FIELD];
            d[..name.len()].copy_from_slice(name.as_bytes());
            (d[11], d[16]) = (b'C', *size);
            f.extend(d);
        }
        f.push(LAST);
        for r in rows {
            f.push(b' ');
            for (v, (_, size)) in r.iter().zip(fields) {
                f.extend(*v);
                f.extend(vec![b' '; usize::from(*size) - v.len()]);
            }
        }
        f.push(0x1A);
        f
    }

    #[test]
    fn the_name_field_is_read_in_the_shapes_order() {
        let t = table(
            &[("ID", 4), ("OWNERNAME", 8), ("Name", 12)],
            &[&[b"1", b"Ann", b" North field"], &[b"2", b"Bo", "Grüner Hof".as_bytes()], &[b"3", b"", b""]],
        );
        assert_eq!(names(&t, 3), ["North field", "Grüner Hof", ""]);
        assert!(names(&t, 2).is_empty(), "of other shapes");
        // Else one that ends so.
        assert_eq!(names(&table(&[("ID", 4), ("FARM_NAME", 8)], &[&[b"1", b"Hill"]]), 1), ["Hill"]);
        assert!(names(&table(&[("ID", 4)], &[&[b"1"]]), 1).is_empty());
    }

    #[test]
    fn letters_that_cant_be_told_give_no_name() {
        let mut t = table(&[("NAME", 6)], &[&[b"H\xF6he"], &["Höhe\u{fc}".as_bytes().get(..6).unwrap()]]);
        assert_eq!(names(&t, 2), ["", "Höhe"], "the second is cut inside its last letter");
        t[29] = ANSI;
        assert_eq!(names(&t, 2), ["Höhe", "Höhe"]);
        // Its last byte could begin a letter of UTF-8.
        let mut t = table(&[("NAME", 7)], &[&[b"Field \xC5"]]);
        t[29] = ANSI;
        assert_eq!(names(&t, 1), ["Field Å"]);
    }

    #[test]
    fn damaged_tables_give_no_names_and_dont_panic() {
        let t = table(&[("ID", 4), ("NAME", 12)], &[&[b"1", b"North"], &[b"2", b"South"]]);
        for cut in 0..t.len() - 1 {
            assert!(names(&t[..cut], 2).is_empty(), "{cut}");
        }
        for at in 0..t.len() {
            for b in [0, 0x0D, 0xFF] {
                let mut bad = t.clone();
                bad[at] = b;
                names(&bad, 2);
            }
        }
    }
}
