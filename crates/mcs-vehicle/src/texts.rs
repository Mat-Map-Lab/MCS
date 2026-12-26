//! Texts longer than one STATUSTEXT put back together: their pieces share an `id` (0: the text is
//! whole), `chunk_seq` counts up from 0, and a NUL in the text marks the last piece
//! (<https://mavlink.io/en/messages/common.html#STATUSTEXT>).

use std::collections::BTreeMap;

use mavlink::dialects::ardupilotmega as apm;

/// How long after its last piece a text waits for the next, ms: then it comes out as it is.
const WAIT_MS: f64 = 2000.0;

/// A text as its sender meant it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Text {
    pub sysid: u8,
    pub compid: u8,
    /// 0 emergency … 7 debug (MAV_SEVERITY).
    pub severity: u8,
    pub text: String,
}

struct Open {
    id: u16,
    /// The last piece's.
    seq: u8,
    at_ms: f64,
    severity: u8,
    /// Decoded only when whole: a character can be cut in two.
    bytes: Vec<u8>,
}

impl Open {
    fn text(&self, (sysid, compid): (u8, u8)) -> Text {
        Text {
            sysid,
            compid,
            severity: self.severity,
            text: String::from_utf8_lossy(&self.bytes).into_owned(),
        }
    }
}

/// The texts still taking pieces, one per sender (system, component): it sends them one after the
/// other.
#[derive(Default)]
pub(crate) struct Joiner {
    open: BTreeMap<(u8, u8), Open>,
}

impl Joiner {
    /// The texts this message completes, `at_ms` on the messages' clock: its own, and before it one
    /// whose next piece was lost.
    pub fn add(&mut self, from: (u8, u8), st: &apm::STATUSTEXT_DATA, at_ms: f64) -> Vec<Text> {
        let all = &st.text[..];
        let end = all.iter().position(|b| *b == 0);
        let bytes = all.get(..end.unwrap_or(all.len())).unwrap_or(all);
        let whole = |bytes: &[u8]| Open {
            id: st.id,
            seq: st.chunk_seq,
            at_ms,
            severity: st.severity as u8,
            bytes: bytes.to_vec(),
        };
        if st.id == 0 {
            return vec![whole(bytes).text(from)];
        }
        let mut out = Vec::new();
        let mut open = match self.open.remove(&from) {
            Some(mut o) if o.id == st.id && o.seq.checked_add(1) == Some(st.chunk_seq) => {
                o.bytes.extend_from_slice(bytes);
                (o.seq, o.at_ms) = (st.chunk_seq, at_ms);
                o
            }
            other => {
                out.extend(other.map(|o| o.text(from)));
                whole(bytes)
            }
        };
        if end.is_some() {
            out.push(open.text(from));
        } else {
            open.at_ms = at_ms;
            self.open.insert(from, open);
        }
        out
    }

    /// The texts whose next piece didn't come in time, as far as they were heard.
    pub fn overdue(&mut self, now_ms: f64) -> Vec<Text> {
        self.take(|o| now_ms - o.at_ms > WAIT_MS)
    }

    /// Every text still open, as far as it was heard: no more pieces will come.
    pub fn rest(&mut self) -> Vec<Text> {
        self.take(|_| true)
    }

    fn take(&mut self, which: impl Fn(&Open) -> bool) -> Vec<Text> {
        let mut out = Vec::new();
        self.open.retain(|from, o| {
            let go = which(o);
            if go {
                out.push(o.text(*from));
            }
            !go
        });
        out
    }

    /// What a sender's open text says so far.
    pub fn so_far(&self, from: (u8, u8)) -> Option<Text> {
        self.open.get(&from).map(|o| o.text(from))
    }

    pub fn clear(&mut self) {
        self.open.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: (u8, u8) = (1, 1);

    fn piece(id: u16, chunk_seq: u8, text: &str) -> apm::STATUSTEXT_DATA {
        apm::STATUSTEXT_DATA {
            severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
            text: text.into(),
            id,
            chunk_seq,
        }
    }

    fn says(texts: Vec<Text>) -> Vec<String> {
        texts.into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn pieces_come_out_as_one_text() {
        let mut j = Joiner::default();
        let (a, b) = ("a".repeat(50), "b".repeat(50));
        assert!(j.add(V, &piece(7, 0, &a), 0.0).is_empty());
        // Another component's pieces, and a whole text in between, don't mix with them.
        assert!(j.add((1, 100), &piece(7, 0, &b), 5.0).is_empty());
        assert_eq!(says(j.add(V, &piece(0, 0, "whole"), 5.0)), ["whole"]);
        assert!(j.add(V, &piece(7, 1, &b), 10.0).is_empty());
        assert_eq!(j.so_far(V).unwrap().text, format!("{a}{b}"));
        let done = j.add(V, &piece(7, 2, "end"), 20.0);
        assert_eq!((done[0].severity, done[0].sysid, done[0].compid), (4, 1, 1));
        assert_eq!(says(done), [format!("{a}{b}end")]);
        assert!(j.so_far(V).is_none());
        // One that fills its last piece ends with an empty one.
        j.add(V, &piece(8, 0, &a), 30.0);
        assert_eq!(says(j.add(V, &piece(8, 1, ""), 30.0)), [a]);
    }

    #[test]
    fn a_text_that_lost_a_piece_still_comes_out() {
        let mut j = Joiner::default();
        let a = "a".repeat(50);
        j.add(V, &piece(7, 0, &a), 0.0);
        assert!(j.overdue(WAIT_MS).is_empty());
        assert_eq!(says(j.overdue(WAIT_MS + 1.0)), [a.as_str()]);
        assert!(j.rest().is_empty(), "once");
        // The next one tells sooner than the time.
        j.add(V, &piece(8, 0, &a), 0.0);
        assert_eq!(says(j.add(V, &piece(9, 0, "next"), 1.0)), [a.clone(), "next".into()]);
        // One lost in the middle: what came before it and after it.
        j.add(V, &piece(10, 0, &a), 0.0);
        assert_eq!(says(j.add(V, &piece(10, 2, "end"), 1.0)), [a.clone(), "end".into()]);
        j.add(V, &piece(11, 0, &a), 0.0);
        assert_eq!(says(j.rest()), [a]);
    }

    #[test]
    fn a_character_cut_in_two_is_whole_again() {
        let mut bytes = [b'x'; 50];
        bytes[49] = 0xc2; // "°" is c2 b0
        let mut first = piece(7, 0, "");
        first.text[..].copy_from_slice(&bytes);
        let mut last = piece(7, 1, "");
        last.text[0] = 0xb0;
        let mut j = Joiner::default();
        j.add(V, &first, 0.0);
        assert_eq!(says(j.add(V, &last, 0.0)), ["x".repeat(49) + "°"]);
    }
}
