//! HTTP Live Streaming (RFC 8216): a playlist names the pieces of the video, a live one the newest.
//! A thread fetches them through mcs-video (which asks the network gate); Windows decodes each.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use crate::{Videos, decrypt};
use url::Url;

/// A live stream begins this many pieces before its end: closer, and the next may not be there yet.
const BEHIND: usize = 2;
/// Further behind than this, it jumps ahead.
const TOO_FAR: usize = 5;
/// Playlists in playlists at most.
const DEPTH: usize = 3;

#[derive(Debug, Clone, PartialEq)]
struct Part {
    url: Url,
    range: Option<(u64, u64)>,
}

/// What opens an encrypted piece (AES-128). Without `iv`: the piece's number.
#[derive(Debug, Clone, PartialEq)]
struct Lock {
    key: Url,
    iv: Option<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    part: Part,
    /// The head of an MP4, for in front of it.
    map: Option<(Part, Option<Lock>)>,
    lock: Option<Lock>,
    /// The server doesn't have it.
    missing: bool,
}

#[derive(Debug, Default, PartialEq)]
struct Playlist {
    /// The first piece's number.
    first: u64,
    pieces: Vec<Piece>,
    /// Seconds.
    target: f64,
    /// Nothing will be added.
    ended: bool,
    /// Encrypted in a way that MCS can't undo (DRM, SAMPLE-AES).
    locked: bool,
    /// Another playlist to play instead, the one with the most data.
    variant: Option<Url>,
}

/// `name="value"` or `name=value` in a tag's list.
fn attribute<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = list;
    loop {
        let (key, after) = rest.split_once('=')?;
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => after.split_at(after.find(',').unwrap_or(after.len())),
        };
        if key.trim() == name {
            return Some(value);
        }
        rest = next.trim_start_matches(',');
    }
}

/// `length[@start]`, the start by default where the last one ended.
fn byte_range(s: &str, after: u64) -> Option<(u64, u64)> {
    let (length, start) = s.split_once('@').map_or((s, None), |(l, s)| (l, Some(s)));
    let start = start.map_or(Some(after), |s| s.trim().parse().ok())?;
    Some((start, (start + length.trim().parse::<u64>().ok()?).checked_sub(1)?))
}

/// Of a key's tag: none when its pieces aren't encrypted, an error when MCS can't undo it.
fn lock(tag: &str, base: &Url) -> Result<Option<Lock>, ()> {
    match attribute(tag, "METHOD") {
        Some("NONE") => return Ok(None),
        Some("AES-128") if attribute(tag, "KEYFORMAT").is_none_or(|f| f == "identity") => {}
        _ => return Err(()),
    }
    let key = attribute(tag, "URI").and_then(|u| base.join(u).ok()).ok_or(())?;
    let iv = match attribute(tag, "IV") {
        None => None,
        Some(hex) => {
            let digits = hex.strip_prefix("0x").or_else(|| hex.strip_prefix("0X")).ok_or(())?;
            Some(u128::from_str_radix(digits, 16).map_err(|_| ())?.to_be_bytes())
        }
    };
    Ok(Some(Lock { key, iv }))
}

/// None: not a playlist.
fn parse(text: &str, base: &Url) -> Option<Playlist> {
    let mut lines = text.lines().map(str::trim);
    if !lines.next()?.trim_start_matches('\u{feff}').starts_with("#EXTM3U") {
        return None;
    }
    let mut p = Playlist {
        target: 6.0,
        ..Default::default()
    };
    let mut map: Option<(Part, Option<Lock>)> = None;
    let mut key = None;
    let mut missing = false;
    let mut range = None;
    let mut end = 0;
    let mut best = None;
    let mut bandwidth = None;
    for line in lines {
        let (tag, value) = line.split_once(':').unwrap_or((line, ""));
        match tag {
            "#EXT-X-TARGETDURATION" => p.target = value.parse().unwrap_or(p.target),
            "#EXT-X-MEDIA-SEQUENCE" => p.first = value.parse().unwrap_or(0),
            "#EXT-X-ENDLIST" => p.ended = true,
            "#EXT-X-GAP" => missing = true,
            "#EXT-X-KEY" => match lock(value, base) {
                Ok(k) => key = k,
                Err(()) => p.locked = true,
            },
            "#EXT-X-BYTERANGE" => range = byte_range(value, end),
            "#EXT-X-MAP" => {
                map = attribute(value, "URI").and_then(|u| base.join(u).ok()).map(|url| {
                    let range = attribute(value, "BYTERANGE").and_then(|r| byte_range(r, 0));
                    (Part { url, range }, key.clone())
                });
            }
            "#EXT-X-STREAM-INF" => bandwidth = Some(attribute(value, "BANDWIDTH").and_then(|b| b.parse::<u64>().ok()).unwrap_or(0)),
            _ if line.is_empty() || line.starts_with('#') => {}
            _ => {
                let url = base.join(line).ok()?;
                if let Some(b) = bandwidth.take() {
                    if best.as_ref().is_none_or(|(most, _)| b > *most) {
                        best = Some((b, url));
                    }
                    continue;
                }
                let range = range.take();
                end = range.map_or(0, |(_, last)| last + 1);
                p.pieces.push(Piece {
                    part: Part { url, range },
                    map: map.clone(),
                    lock: key.clone(),
                    missing: std::mem::take(&mut missing),
                });
            }
        }
    }
    p.variant = best.map(|(_, url)| url);
    Some(p)
}

/// The next piece to play after `last`; `live`: skip what is too old.
fn next_piece(p: &Playlist, last: Option<u64>) -> Option<usize> {
    let edge = if p.ended { 0 } else { p.pieces.len().saturating_sub(BEHIND + 1) };
    let next = match last {
        None => edge,
        Some(l) => {
            // Lower than what was played: the server began again.
            let end = p.first + p.pieces.len() as u64;
            if l >= end + TOO_FAR as u64 {
                edge
            } else {
                (l + 1).saturating_sub(p.first) as usize
            }
        }
    };
    let next = if !p.ended && p.pieces.len() > next + TOO_FAR { edge } else { next };
    p.pieces.iter().enumerate().skip(next).find(|(_, piece)| !piece.missing).map(|(i, _)| i)
}

struct Fetcher {
    videos: Arc<Videos>,
    id: u32,
    map: Option<(Part, Vec<u8>)>,
    key: Option<(Url, Vec<u8>)>,
}

impl Fetcher {
    fn get(&self, part: &Part) -> Result<(Url, Vec<u8>), String> {
        let (first, last) = part.range.unzip();
        let f = self.videos.fetch(self.id, part.url.as_str(), first, last)?;
        Ok((Url::parse(&f.head.url).unwrap_or_else(|_| part.url.clone()), f.bytes))
    }

    /// As it was before it was encrypted. `number`: the piece's, or of the first one after a head.
    fn open(&mut self, part: &Part, lock: Option<&Lock>, number: u64) -> Result<Vec<u8>, String> {
        let bytes = self.get(part)?.1;
        let Some(l) = lock else { return Ok(bytes) };
        let key = match &self.key {
            Some((of, k)) if *of == l.key => k,
            _ => {
                let part = Part {
                    url: l.key.clone(),
                    range: None,
                };
                let k = self.get(&part)?.1;
                &self.key.insert((l.key.clone(), k)).1
            }
        };
        let iv = l.iv.unwrap_or(u128::from(number).to_be_bytes());
        decrypt(key, iv, bytes).ok_or_else(|| "This HLS stream can't be decrypted.".into())
    }

    fn playlist(&self, url: &Url) -> Result<(Url, Playlist), String> {
        let mut url = url.clone();
        for _ in 0..DEPTH {
            let (at, bytes) = self.get(&Part { url, range: None })?;
            let p = parse(&String::from_utf8_lossy(&bytes), &at).ok_or("The server's answer isn't an HLS playlist.")?;
            match p.variant {
                Some(v) => url = v,
                None => return Ok((at, p)),
            }
        }
        Err("The server's answer isn't an HLS playlist.".into())
    }

    fn run(&mut self, url: &Url, out: &SyncSender<Result<Vec<u8>, String>>) -> Result<(), String> {
        let (url, mut p) = self.playlist(url)?;
        let mut last = None;
        // Seconds without a new piece.
        let mut waited = 0.0;
        loop {
            if p.locked {
                return Err("This HLS stream is copy-protected, which MCS can't play.".into());
            }
            if let Some((i, next)) = next_piece(&p, last).and_then(|i| Some((i, p.pieces.get(i)?))) {
                let number = p.first + i as u64;
                if let Some((m, lock)) = &next.map
                    && self.map.as_ref().is_none_or(|(of, _)| of != m)
                {
                    self.map = Some((m.clone(), self.open(m, lock.as_ref(), number)?));
                }
                let mut piece = self.map.as_ref().filter(|_| next.map.is_some()).map(|m| m.1.clone()).unwrap_or_default();
                piece.extend(self.open(&next.part, next.lock.as_ref(), number)?);
                if out.send(Ok(piece)).is_err() {
                    return Ok(());
                }
                (last, waited) = (Some(number), 0.0);
            } else if p.ended {
                return Ok(());
            } else if waited > (3.0 * p.target).max(10.0) {
                return Err("The video stopped arriving.".into());
            } else {
                let pause = (p.target / 2.0).clamp(0.5, 5.0);
                std::thread::sleep(Duration::from_secs_f64(pause));
                waited += pause;
            }
            if !p.ended {
                p = self.playlist(&url)?.1;
            }
        }
    }
}

/// The pieces, each decodable alone, one ahead of the one playing; closed at the stream's end.
pub fn pieces(videos: Arc<Videos>, id: u32, url: Url) -> Receiver<Result<Vec<u8>, String>> {
    let (tx, rx) = sync_channel(1);
    let fetch = move || {
        let mut f = Fetcher {
            videos,
            id,
            map: None,
            key: None,
        };
        if let Err(e) = f.run(&url, &tx) {
            let _ = tx.send(Err(e));
        }
    };
    // Not started: the channel closes, which reads as the end.
    let _ = std::thread::Builder::new().name("video-hls".into()).spawn(fetch);
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("http://127.0.0.1/live/index.m3u8").unwrap()
    }

    #[test]
    fn the_variant_with_the_most_data() {
        let text = "#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"avc1,mp4a\",BANDWIDTH=100\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=900\nhigh.m3u8\n";
        assert_eq!(parse(text, &base()).unwrap().variant.unwrap().path(), "/live/high.m3u8");
        assert!(parse("<html>", &base()).is_none());
    }

    #[test]
    fn pieces_with_ranges_and_a_head() {
        let text = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"10@0\"\n\
                    #EXTINF:2,\n#EXT-X-BYTERANGE:100@10\na.m4s\n#EXTINF:2,\n#EXT-X-BYTERANGE:50\na.m4s\n#EXT-X-ENDLIST\n";
        let p = parse(text, &base()).unwrap();
        assert_eq!((p.first, p.target, p.ended, p.pieces.len()), (7, 2.0, true, 2));
        assert_eq!(p.pieces[0].map.as_ref().unwrap().0.range, Some((0, 9)));
        assert_eq!((p.pieces[0].part.range, p.pieces[1].part.range), (Some((10, 109)), Some((110, 159))));
    }

    #[test]
    fn keys_hold_for_what_follows_them() {
        let text = "#EXTM3U\na.ts\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\",IV=0x1F\n#EXT-X-MAP:URI=\"i\"\nb.ts\n\
                    #EXT-X-KEY:METHOD=AES-128,URI=\"k2\"\nc.ts\n#EXT-X-KEY:METHOD=NONE\nd.ts\n";
        let p = parse(text, &base()).unwrap();
        let lock = |i: usize| p.pieces[i].lock.as_ref().map(|l| (l.key.path(), l.iv.map(u128::from_be_bytes)));
        assert_eq!([0, 1, 2, 3].map(lock), [None, Some(("/live/k", Some(31))), Some(("/live/k2", None)), None]);
        assert_eq!(p.pieces[2].map.as_ref().unwrap().1, p.pieces[1].lock, "the head has the key before it");
        assert!(!p.locked);
        for other in ["METHOD=SAMPLE-AES,URI=\"k\"", "METHOD=AES-128,URI=\"k\",KEYFORMAT=\"com.x\"", "METHOD=AES-128"] {
            assert!(parse(&format!("#EXTM3U\n#EXT-X-KEY:{other}\n"), &base()).unwrap().locked, "{other}");
        }
    }

    #[test]
    fn pieces_the_server_does_not_have_are_skipped() {
        let mut p = parse("#EXTM3U\n#EXT-X-GAP\ngap\n#EXT-X-GAP\ngap\na\nb\n", &base()).unwrap();
        assert_eq!(p.pieces.iter().map(|x| x.missing).collect::<Vec<_>>(), [true, true, false, false]);
        assert_eq!(next_piece(&p, None), Some(2));
        p.pieces.truncate(2);
        assert_eq!(next_piece(&p, None), None, "one to come");
    }

    #[test]
    fn a_live_stream_stays_near_its_end() {
        let list = |first, n: usize, ended| Playlist {
            first,
            pieces: vec![
                Piece {
                    part: Part { url: base(), range: None },
                    map: None,
                    lock: None,
                    missing: false,
                };
                n
            ],
            ended,
            ..Default::default()
        };
        assert_eq!(next_piece(&list(10, 6, false), None), Some(3));
        assert_eq!(next_piece(&list(10, 6, false), Some(13)), Some(4));
        assert_eq!(next_piece(&list(10, 6, false), Some(15)), None, "the next isn't there yet");
        assert_eq!(next_piece(&list(30, 6, false), Some(13)), Some(3), "too far behind");
        assert_eq!(next_piece(&list(0, 3, false), Some(90)), Some(0), "began again");
        assert_eq!(next_piece(&list(0, 20, true), None), Some(0), "a recording from its beginning");
        assert_eq!(next_piece(&list(0, 20, true), Some(3)), Some(4));
    }
}
