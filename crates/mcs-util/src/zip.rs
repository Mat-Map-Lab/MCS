//! Tiny zip reader: one entry out of a zip held in memory (KMZ files, terrain `.hgt.zip`).
//! Reads the central directory, so entries written with data descriptors (sizes after the data)
//! work too. Stored and deflated entries only, which is all these files use.

use std::io::Read;

/// Most an entry may unpack to (our choice): a small file can hold one that would fill the memory.
pub const MOST: usize = 512 << 20;

/// The first entry whose name `want` accepts: `Ok(Some((name, contents)))`, `Ok(None)` if no
/// entry matches, `Err` if the zip is damaged or the entry uses another compression method.
pub fn read_entry(zip: &[u8], want: impl Fn(&str) -> bool) -> Result<Option<(String, Vec<u8>)>, String> {
    read_entry_within(zip, MOST, want)
}

/// The same; `Err` too if it unpacks to more than `most` bytes.
pub fn read_entry_within(zip: &[u8], most: usize, want: impl Fn(&str) -> bool) -> Result<Option<(String, Vec<u8>)>, String> {
    let bad = || "damaged zip file".to_string();
    let u16_at = |o: usize| {
        zip.get(o..)
            .and_then(|b| b.first_chunk())
            .map(|b| u16::from_le_bytes(*b) as usize)
            .ok_or_else(bad)
    };
    let u32_at = |o: usize| {
        zip.get(o..)
            .and_then(|b| b.first_chunk())
            .map(|b| u32::from_le_bytes(*b) as usize)
            .ok_or_else(bad)
    };

    // End of central directory: last occurrence of its signature.
    let eocd = (0..zip.len().saturating_sub(21))
        .rev()
        .find(|&i| zip.get(i..).is_some_and(|z| z.starts_with(b"PK\x05\x06")))
        .ok_or_else(bad)?;
    let entries = u16_at(eocd + 10)?;
    let mut p = u32_at(eocd + 16)?;
    for _ in 0..entries {
        if !zip.get(p..).is_some_and(|z| z.starts_with(b"PK\x01\x02")) {
            return Err(bad());
        }
        let method = u16_at(p + 10)?;
        let csize = u32_at(p + 20)?;
        let (nlen, xlen, clen) = (u16_at(p + 28)?, u16_at(p + 30)?, u16_at(p + 32)?);
        let local = u32_at(p + 42)?;
        let name = String::from_utf8_lossy(zip.get(p + 46..p + 46 + nlen).ok_or_else(bad)?).to_string();
        p += 46 + nlen + xlen + clen;
        if !want(&name) {
            continue;
        }
        let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let data = zip.get(start..start + csize).ok_or_else(bad)?;
        let too_large = || format!("{name} in this zip file is too large");
        let mut out = Vec::new();
        match method {
            0 if data.len() > most => return Err(too_large()),
            0 => out.extend_from_slice(data),
            8 => {
                let mut unpacked = flate2::read::DeflateDecoder::new(data).take(most as u64 + 1);
                unpacked.read_to_end(&mut out).map_err(|e| e.to_string())?;
            }
            m => return Err(format!("unsupported zip compression method ({m})")),
        }
        if out.len() > most {
            return Err(too_large());
        }
        return Ok(Some((name, out)));
    }
    Ok(None)
}

/// A zip with one deflated entry, built by hand (for tests here and in mcs-map).
#[doc(hidden)]
#[allow(clippy::unwrap_used)] // only tests call it
pub fn build(name: &str, contents: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut deflated = Vec::new();
    {
        let mut enc = flate2::write::DeflateEncoder::new(&mut deflated, flate2::Compression::default());
        enc.write_all(contents).unwrap();
        enc.finish().unwrap();
    }
    let name = name.as_bytes();
    let mut zip = Vec::new();
    zip.extend_from_slice(b"PK\x03\x04");
    zip.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    zip.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(contents.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&[0, 0]);
    zip.extend_from_slice(name);
    zip.extend_from_slice(&deflated);
    let cd = zip.len();
    zip.extend_from_slice(b"PK\x01\x02");
    zip.extend_from_slice(&[20, 0, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    zip.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(contents.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&[0; 12]); // extra, comment, disk, internal attr, external attr (4)
    zip.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    zip.extend_from_slice(name);
    let cd_len = zip.len() - cd;
    zip.extend_from_slice(b"PK\x05\x06");
    zip.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    zip.extend_from_slice(&(cd_len as u32).to_le_bytes());
    zip.extend_from_slice(&(cd as u32).to_le_bytes());
    zip.extend_from_slice(&[0, 0]);
    zip
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_deflated_entry() {
        let zip = super::build("N41W088.hgt", b"hello terrain");
        let (name, data) = super::read_entry(&zip, |n| n.ends_with(".hgt")).unwrap().unwrap();
        assert_eq!(name, "N41W088.hgt");
        assert_eq!(data, b"hello terrain");
        assert!(super::read_entry(&zip, |n| n.ends_with(".kml")).unwrap().is_none());
        assert!(super::read_entry(b"not a zip", |_| true).is_err());
        assert!(super::read_entry_within(&zip, 13, |_| true).is_ok());
        assert!(super::read_entry_within(&zip, 12, |_| true).unwrap_err().contains("too large"));
    }
}
