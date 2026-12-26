//! MJPEG over HTTP: one endless answer (`multipart/x-mixed-replace`) with a JPEG picture per part.

use std::io::{self, BufRead, Read};

/// A picture larger than this is not a picture.
const MAX_PART: usize = 20 << 20;
const MAX_HEADERS: usize = 64;

/// Reads the parts of a multipart answer.
pub struct Parts<R> {
    body: R,
    /// What ends a part whose length isn't given: a line break and the boundary.
    end: Vec<u8>,
}

impl<R: BufRead> Parts<R> {
    /// `content_type`: the answer's. None: it isn't multipart, or names no boundary.
    pub fn new(content_type: &str, body: R) -> Option<Self> {
        let (kind, params) = content_type.split_once(';')?;
        if !kind.trim().to_ascii_lowercase().starts_with("multipart/") {
            return None;
        }
        let boundary = params.split(';').find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim().eq_ignore_ascii_case("boundary").then(|| v.trim().trim_matches('"'))
        })?;
        // Some cameras write the dashes that go before a boundary into its name too.
        let name = boundary.trim_start_matches('-');
        if name.is_empty() {
            return None;
        }
        Some(Parts {
            body,
            end: format!("\r\n--{name}").into_bytes(),
        })
    }

    fn line(&mut self) -> io::Result<Option<String>> {
        let mut line = Vec::new();
        if (&mut self.body).take(8192).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&line).trim_end().to_string()))
    }

    /// The next part's bytes; None at the end.
    pub fn next_part(&mut self) -> io::Result<Option<Vec<u8>>> {
        // Up to the headers: the rest of the boundary's line, blank lines.
        let mut line = loop {
            let Some(line) = self.line()? else { return Ok(None) };
            if line.contains(':') {
                break line;
            }
        };
        let mut length = None;
        for _ in 0..MAX_HEADERS {
            if line.is_empty() {
                return match length {
                    Some(n) if n > MAX_PART => Err(too_large()),
                    Some(n) => {
                        let mut part = vec![0; n];
                        self.body.read_exact(&mut part)?;
                        Ok(Some(part))
                    }
                    None => self.until_boundary().map(Some),
                };
            }
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse::<usize>().ok();
            }
            let Some(next) = self.line()? else { return Ok(None) };
            line = next;
        }
        Err(io::Error::new(io::ErrorKind::InvalidData, "not an MJPEG stream"))
    }

    fn until_boundary(&mut self) -> io::Result<Vec<u8>> {
        let last = *self.end.last().unwrap_or(&b'\n');
        let mut part = Vec::new();
        loop {
            let room = (MAX_PART - part.len()) as u64;
            if room == 0 {
                return Err(too_large());
            }
            if (&mut self.body).take(room).read_until(last, &mut part)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            if part.ends_with(&self.end) {
                part.truncate(part.len() - self.end.len());
                return Ok(part);
            }
            // The dashes may be part of the boundary's real name ("----name").
            if let Some(name) = self.end.get(4..)
                && let Some(before) = part.strip_suffix(name)
            {
                let dashes = before.iter().rev().take_while(|b| **b == b'-').count();
                let start = before.len() - dashes;
                if dashes >= 2 && before.get(..start).is_some_and(|b| b.ends_with(b"\r\n")) {
                    part.truncate(start - 2);
                    return Ok(part);
                }
            }
        }
    }
}

fn too_large() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "a picture in the stream is too large")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(content_type: &str, body: &[u8]) -> Vec<Vec<u8>> {
        let mut parts = Parts::new(content_type, body).unwrap();
        std::iter::from_fn(|| parts.next_part().unwrap_or(None)).collect()
    }

    #[test]
    fn parts_with_a_length() {
        let body = b"--b\r\nContent-Type: image/jpeg\r\nContent-Length: 5\r\n\r\n\xff\xd8\r\n-\r\n--b\r\nContent-length:2\r\n\r\nhi\r\n--b--\r\n";
        assert_eq!(all("multipart/x-mixed-replace; boundary=b", body), [b"\xff\xd8\r\n-".to_vec(), b"hi".to_vec()]);
    }

    #[test]
    fn parts_without_a_length_end_at_the_boundary() {
        // The boundary's last letter, a line break and dashes are in the pictures too.
        let body = b"--cam\r\nContent-Type: image/jpeg\r\n\r\nam\r\n--ca\r\n--cam\r\nContent-Type: image/jpeg\r\n\r\ntwo\r\n--cam--\r\n";
        assert_eq!(
            all("multipart/x-mixed-replace;boundary=\"cam\"", body),
            [b"am\r\n--ca".to_vec(), b"two".to_vec()]
        );
    }

    #[test]
    fn a_boundary_named_with_its_dashes() {
        for sent in ["--cam", "----cam"] {
            let body = format!("{sent}\r\nContent-Type: image/jpeg\r\n\r\none\r\n{sent}\r\n");
            assert_eq!(all("multipart/x-mixed-replace; boundary=--cam", body.as_bytes()), [b"one".to_vec()], "{sent}");
        }
    }

    #[test]
    fn not_multipart() {
        assert!(Parts::new("image/jpeg", &b""[..]).is_none());
        assert!(Parts::new("multipart/x-mixed-replace; charset=x", &b""[..]).is_none());
    }

    #[test]
    fn a_huge_picture_is_refused() {
        let body = b"--b\r\nContent-Length: 99999999999\r\n\r\n";
        assert!(Parts::new("multipart/x-mixed-replace;boundary=b", &body[..]).unwrap().next_part().is_err());
    }
}
