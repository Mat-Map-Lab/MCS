//! Firmware files: ArduPilot's `.apj` and PX4's `.px4` share one format, a JSON object whose
//! `image` is the firmware zlib-compressed and base64-encoded, with `board_id` naming the board
//! it was built for. Keys read (as ArduPilot `Tools/scripts/uploader.py` reads them): `image`,
//! `image_size`, `board_id`, `board_revision`, `extf_image`, `extf_image_size`, `summary`,
//! `git_identity`, `USBID`. (Its `version` is the file format's, "0.1", not the firmware's.)
//!
//! A file is refused, not guessed at, when anything that decides what gets written is missing or
//! inconsistent: no `board_id`, an image that does not unpack (zlib's own checksum catches a
//! damaged file), or an `image_size` that does not match the unpacked image.

use std::io::Read;
use std::path::Path;

/// Largest image accepted (unpacked): far above any flight controller's flash.
pub const MAX_IMAGE: u64 = 16 << 20;

/// A firmware file, unpacked.
#[derive(Debug, Clone, PartialEq)]
pub struct Apj {
    /// The board the firmware was built for; the bootloader reports its own.
    pub board_id: u32,
    pub board_revision: Option<u32>,
    /// The image for the board's internal flash.
    pub image: Vec<u8>,
    /// An image for the board's external flash (a few boards), if the file has one.
    pub extf_image: Option<Vec<u8>>,
    /// e.g. "CubeOrange".
    pub summary: Option<String>,
    pub git_identity: Option<String>,
    /// USB vendor / product ids the board shows (`USBID`), to tell its port from others.
    pub usb_ids: Vec<(u16, u16)>,
}

/// Decodes base64 (standard or URL-safe alphabet; padding and white space skipped). Any other
/// character, or a dangling partial byte, is an error.
pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits, mut chars) = (0u32, 0, 0usize);
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c).ok_or("bad base64")?;
        bits += 6;
        chars += 1;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if chars % 4 == 1 {
        return Err("bad base64 (cut short)".into());
    }
    Ok(out)
}

fn unpack(b64: &str, what: &str) -> Result<Vec<u8>, String> {
    let z = base64_decode(b64).map_err(|e| format!("the {what} is damaged ({e})"))?;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(&z[..])
        .take(MAX_IMAGE + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("the {what} is damaged ({e})"))?;
    if out.len() as u64 > MAX_IMAGE {
        return Err(format!("the {what} is larger than any board's flash"));
    }
    Ok(out)
}

fn u32_field(j: &serde_json::Value, key: &str) -> Result<Option<u32>, String> {
    match j.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("its {key} is not a number")),
    }
}

fn str_field(j: &serde_json::Value, key: &str) -> Option<String> {
    j.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

/// "0x1209/0x5740" (a string, or a list of them).
fn usb_ids(j: &serde_json::Value) -> Vec<(u16, u16)> {
    let one = |s: &str| {
        let (v, p) = s.split_once('/')?;
        let hex = |x: &str| u16::from_str_radix(x.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).ok();
        Some((hex(v)?, hex(p)?))
    };
    match j.get("USBID") {
        Some(serde_json::Value::String(s)) => one(s).into_iter().collect(),
        Some(serde_json::Value::Array(a)) => a.iter().filter_map(|v| v.as_str().and_then(one)).collect(),
        _ => Vec::new(),
    }
}

impl Apj {
    /// Reads a firmware file's contents.
    pub fn parse(data: &[u8]) -> Result<Apj, String> {
        let j: serde_json::Value = serde_json::from_slice(data).map_err(|e| format!("not a firmware file (.apj / .px4): {e}"))?;
        let board_id = u32_field(&j, "board_id")?.ok_or("the file does not say which board it is for (no board_id)")?;
        let b64 = j.get("image").and_then(|v| v.as_str()).ok_or("the file has no firmware image")?;
        let image = unpack(b64, "firmware image")?;
        if image.is_empty() {
            return Err("the firmware image is empty".into());
        }
        if let Some(size) = u32_field(&j, "image_size")?
            && size as usize != image.len()
        {
            return Err(format!(
                "the file is inconsistent: image_size says {size} bytes, the image is {} bytes",
                image.len()
            ));
        }
        // Checked whether or not the image is there: a size with no image is a damaged file, not
        // one without an external flash image.
        let extf_size = u32_field(&j, "extf_image_size")?;
        let extf = match j.get("extf_image") {
            None | Some(serde_json::Value::Null) => Vec::new(),
            Some(serde_json::Value::String(b64)) => unpack(b64, "external flash image")?,
            Some(_) => return Err("its extf_image is not an image".into()),
        };
        if let Some(size) = extf_size
            && size as usize != extf.len()
        {
            return Err(format!(
                "the file is inconsistent: extf_image_size says {size} bytes, the external flash image is {} bytes",
                extf.len()
            ));
        }
        let extf_image = (!extf.is_empty()).then_some(extf);
        Ok(Apj {
            board_id,
            board_revision: u32_field(&j, "board_revision")?,
            image,
            extf_image,
            summary: str_field(&j, "summary"),
            git_identity: str_field(&j, "git_identity"),
            usb_ids: usb_ids(&j),
        })
    }

    /// Reads a firmware file.
    pub fn load(path: &Path) -> Result<Apj, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        // base64 of zlib: a file this big cannot hold an image we would accept.
        if meta.len() > MAX_IMAGE * 2 {
            return Err(format!("{}: too large for a firmware file", path.display()));
        }
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Apj::parse(&data).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn base64_encode(data: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= c.len() {
                    s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    pub(crate) fn packed(image: &[u8]) -> String {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut z, image).unwrap();
        base64_encode(&z.finish().unwrap())
    }

    #[test]
    fn reads_a_file() {
        let image: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let json = format!(
            r#"{{"board_id": 140, "board_revision": 0, "image": "{}", "image_size": 5000, "summary": "CubeOrange", "version": "0.1", "USBID": "0x2DAE/0x1016"}}"#,
            packed(&image)
        );
        let apj = Apj::parse(json.as_bytes()).unwrap();
        assert_eq!(apj.board_id, 140);
        assert_eq!(apj.image, image);
        assert_eq!(apj.summary.as_deref(), Some("CubeOrange"));
        assert_eq!(apj.usb_ids, vec![(0x2DAE, 0x1016)]);
        assert!(apj.extf_image.is_none());
    }

    #[test]
    fn refuses_what_it_cannot_trust() {
        let p = packed(&[1, 2, 3, 4]);
        let no_board = format!(r#"{{"image": "{p}"}}"#);
        assert!(Apj::parse(no_board.as_bytes()).unwrap_err().contains("board_id"));
        let wrong_size = format!(r#"{{"board_id": 9, "image": "{p}", "image_size": 8}}"#);
        assert!(Apj::parse(wrong_size.as_bytes()).unwrap_err().contains("inconsistent"));
        // One character changed in the compressed data: zlib's checksum fails.
        let mut bad = p.clone().into_bytes();
        let i = bad.len() - 4;
        bad[i] = if bad[i] == b'A' { b'B' } else { b'A' };
        let damaged = format!(r#"{{"board_id": 9, "image": "{}"}}"#, String::from_utf8(bad).unwrap());
        assert!(Apj::parse(damaged.as_bytes()).unwrap_err().contains("damaged"));
        assert!(Apj::parse(b"not json").is_err());
        assert!(Apj::parse(br#"{"board_id": 9, "image": "@@@@"}"#).is_err());
        assert!(Apj::parse(br#"{"board_id": "nine", "image": ""}"#).is_err());
        // External flash: a size with no image, or an image that is not one, is a damaged file.
        let extf_size_only = format!(r#"{{"board_id": 9, "image": "{p}", "extf_image_size": 4}}"#);
        assert!(Apj::parse(extf_size_only.as_bytes()).unwrap_err().contains("inconsistent"));
        let extf_not_text = format!(r#"{{"board_id": 9, "image": "{p}", "extf_image": 5}}"#);
        assert!(Apj::parse(extf_not_text.as_bytes()).unwrap_err().contains("extf_image"));
        let extf_none = format!(r#"{{"board_id": 9, "image": "{p}", "extf_image_size": 0, "extf_image": null}}"#);
        assert!(Apj::parse(extf_none.as_bytes()).unwrap().extf_image.is_none());
        let extf = format!(r#"{{"board_id": 9, "image": "{p}", "extf_image_size": 4, "extf_image": "{p}"}}"#);
        assert_eq!(Apj::parse(extf.as_bytes()).unwrap().extf_image, Some(vec![1, 2, 3, 4]));
    }

    #[test]
    fn base64_round_trip() {
        for n in 0..10 {
            let data: Vec<u8> = (0..n).map(|i: u32| (i * 37) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&data)).unwrap(), data);
        }
        assert!(base64_decode("QUJDR").is_err());
    }
}
