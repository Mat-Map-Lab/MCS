//! H.264 and H.265 as the decoders take them (Annex B: each unit after a start code). RTSP brings
//! them as in an MP4: each unit after its length, the parameter sets apart (ISO/IEC 14496-15).

const START: [u8; 4] = [0, 0, 0, 1];

/// What goes before a stream's frames, and how long their lengths are.
#[derive(Debug, Default, PartialEq)]
pub struct Setup {
    /// The parameter sets, for in front of each key frame.
    pub sets: Vec<u8>,
    /// Bytes of a unit's length; 0: the frames are Annex B already.
    length: usize,
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn number(&mut self, n: usize) -> Option<usize> {
        Some(self.take(n)?.iter().fold(0, |all, b| all << 8 | usize::from(*b)))
    }
    fn sets(&mut self, count: usize, out: &mut Vec<u8>) -> Option<()> {
        for _ in 0..count {
            let n = self.number(2)?;
            out.extend_from_slice(&START);
            out.extend_from_slice(self.take(n)?);
        }
        Some(())
    }
}

impl Setup {
    /// From an avcC or hvcC box; none: it isn't one.
    pub fn of(description: &[u8], h265: bool) -> Option<Self> {
        if description.is_empty() {
            return Some(Self::default());
        }
        let mut b = Bytes(description);
        let mut sets = Vec::new();
        let length;
        if h265 {
            b.take(21)?;
            length = (b.number(1)? & 3) + 1;
            for _ in 0..b.number(1)? {
                b.take(1)?;
                let count = b.number(2)?;
                b.sets(count, &mut sets)?;
            }
        } else {
            b.take(4)?;
            length = (b.number(1)? & 3) + 1;
            let count = b.number(1)? & 31;
            b.sets(count, &mut sets)?;
            let count = b.number(1)?;
            b.sets(count, &mut sets)?;
        }
        Some(Self { sets, length })
    }

    pub fn frame(&self, key: bool, data: Vec<u8>) -> Vec<u8> {
        if self.length == 0 {
            return data;
        }
        let mut out = Vec::with_capacity(data.len() + self.sets.len() + 16);
        if key {
            out.extend_from_slice(&self.sets);
        }
        let mut b = Bytes(&data);
        // What is cut off is left out; the decoder conceals it.
        while let Some(unit) = b.number(self.length).and_then(|n| b.take(n)) {
            out.extend_from_slice(&START);
            out.extend_from_slice(unit);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_mp4_frame_becomes_annex_b() {
        let avcc = [1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 2, 0x67, 9, 1, 0, 1, 0x68];
        let s = Setup::of(&avcc, false).unwrap();
        assert_eq!(s.sets, [0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68]);
        let frame = vec![0, 0, 0, 2, 0x65, 7, 0, 0, 0, 9, 1];
        assert_eq!(s.frame(false, frame.clone()), [0, 0, 0, 1, 0x65, 7]);
        assert!(s.frame(true, frame).starts_with(&s.sets));

        let mut hvcc = vec![0; 21];
        hvcc.extend([0xf3, 2, 0xa0, 0, 1, 0, 1, 0x40, 0xa1, 0, 1, 0, 2, 0x42, 1]);
        assert_eq!(Setup::of(&hvcc, true).unwrap().sets, [0, 0, 0, 1, 0x40, 0, 0, 0, 1, 0x42, 1]);
    }

    #[test]
    fn annex_b_stays_as_it_is_and_nonsense_is_refused() {
        assert_eq!(Setup::of(&[], false).unwrap().frame(true, vec![1, 2]), [1, 2]);
        assert!(Setup::of(&[1, 2, 3], false).is_none());
        assert!(Setup::of(&[1, 0x42, 0, 0x1e, 0xff, 0xe1, 0xff, 0xff, 1], false).is_none());
    }
}
