//! A field's values ready to draw at any zoom: the lowest and highest sample of every stretch are
//! found ahead, so a graph of ten million samples costs its width in pixels, not its samples. What
//! is drawn is what `mcs_dataflash::series::thin` keeps: each column's first, lowest, highest and
//! last sample.

use std::sync::Arc;

use mcs_dataflash::log::Values;

/// Samples in a block; blocks in a block of the next level.
const FAN: usize = 16;

pub struct Series {
    pub values: Arc<Values>,
    /// The indexes of the lowest and highest sample of each block of 16, 256, … samples.
    levels: Vec<Vec<[u32; 2]>>,
}

/// Is sample `a` lower than sample `b`?
fn lower(v: &[f64], a: usize, b: usize) -> bool {
    v.get(a).zip(v.get(b)).is_some_and(|(a, b)| a < b)
}

impl Series {
    pub fn new(values: Arc<Values>) -> Self {
        let v = &values.value;
        let best = |all: &mut dyn Iterator<Item = [u32; 2]>| {
            all.reduce(|a, b| {
                let lowest = if lower(v, b[0] as usize, a[0] as usize) { b[0] } else { a[0] };
                let highest = if lower(v, a[1] as usize, b[1] as usize) { b[1] } else { a[1] };
                [lowest, highest]
            })
        };
        let mut levels: Vec<Vec<[u32; 2]>> = Vec::new();
        // Indexes are 32 bits: 4 billion samples don't fit in memory anyway.
        let n = v.len().min(u32::MAX as usize);
        let blocks = (0..n / FAN).filter_map(|b| best(&mut (b * FAN..(b + 1) * FAN).map(|i| [i as u32; 2])));
        levels.push(blocks.collect());
        while let Some(last) = levels.last().filter(|l| l.len() >= FAN * 2) {
            let next = last.as_chunks::<FAN>().0.iter().filter_map(|c| best(&mut c.iter().copied())).collect();
            levels.push(next);
        }
        Self { values, levels }
    }

    pub fn len(&self) -> usize {
        self.values.time.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The lowest and the highest sample's indexes in `[from, to)`; None: no samples there.
    fn extremes(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        if from >= to {
            return None;
        }
        let v = &self.values.value;
        let (mut lo, mut hi) = (from, from);
        let mut take = |[a, b]: [u32; 2]| {
            let (a, b) = (a as usize, b as usize);
            if lower(v, a, lo) {
                lo = a;
            }
            if lower(v, hi, b) {
                hi = b;
            }
        };
        // At each level the ragged ends, then the whole blocks between them one level up.
        let (mut i, mut j) = (from, to);
        for level in 0usize.. {
            let at = |k: usize| match level.checked_sub(1) {
                None => Some([k as u32; 2]),
                Some(l) => self.levels.get(l)?.get(k).copied(),
            };
            let up = self.levels.get(level).map_or(0, Vec::len);
            let (a, b) = (i.div_ceil(FAN), (j / FAN).min(up));
            if a >= b {
                (i..j).filter_map(at).for_each(&mut take);
                break;
            }
            (i..a * FAN).chain(b * FAN..j).filter_map(at).for_each(&mut take);
            (i, j) = (a, b);
        }
        Some((lo, hi))
    }

    /// The lowest and highest value drawn between two moments: of the samples there, and of the
    /// line where it crosses the edges (a stretch between two samples has none inside it).
    pub fn range(&self, from: f64, to: f64) -> Option<(f64, f64)> {
        let (time, value) = (&self.values.time, &self.values.value);
        let (i, j) = (time.partition_point(|t| *t < from), time.partition_point(|t| *t <= to));
        let inside = self.extremes(i, j).map(|(a, b)| [value.get(a), value.get(b)]);
        let inside = inside.into_iter().flatten().flatten().copied();
        let all = inside.chain(self.line_at(from)).chain(self.line_at(to));
        all.fold(None, |r, v| Some(r.map_or((v, v), |(a, b): (f64, f64)| (a.min(v), b.max(v)))))
    }

    /// The line's value at a moment, between the samples either side; None: outside them.
    fn line_at(&self, t: f64) -> Option<f64> {
        let (time, value) = (&self.values.time, &self.values.value);
        let i = time.partition_point(|x| *x < t);
        if time.get(i) == Some(&t) {
            return value.get(i).copied();
        }
        let a = i.checked_sub(1)?;
        let (from, to) = (time.get(a)?, time.get(i)?);
        let (start, end) = (value.get(a)?, value.get(i)?);
        let f = (t - from) / (to - from);
        Some(start + f * (end - start))
    }

    /// The last sample at or before a moment.
    pub fn at(&self, t: f64) -> Option<f64> {
        let i = self.values.time.partition_point(|x| *x <= t);
        self.values.value.get(i.checked_sub(1)?).copied()
    }

    /// The samples to draw between two moments in `columns` px, one more on each side so the line
    /// runs to the edges: `out` gets (time, value).
    pub fn thin(&self, from: f64, to: f64, columns: usize, out: &mut Vec<(f64, f64)>) {
        out.clear();
        let (time, value) = (&self.values.time, &self.values.value);
        let lo = time.partition_point(|t| *t < from).saturating_sub(1);
        let hi = (time.partition_point(|t| *t <= to) + 1).min(time.len());
        let columns = columns.max(1);
        if hi.saturating_sub(lo) <= columns * 4 || to <= from {
            if let (Some(time), Some(value)) = (time.get(lo..hi), value.get(lo..hi)) {
                out.extend(time.iter().copied().zip(value.iter().copied()));
            }
            return;
        }
        let width = (to - from) / columns as f64;
        let mut i = lo;
        while let Some(start) = time.get(i).filter(|_| i < hi) {
            // Every sample up to the column's right edge; those outside the stretch alone.
            let column = ((start - from) / width).floor();
            let mut j = i + 1;
            if (0.0..columns as f64).contains(&column) {
                let edge = from + (column + 1.0) * width;
                // Its end is near: steps that double, then a search within the last one.
                let mut step = 1;
                while j < hi && time.get(j).is_some_and(|t| *t < edge) {
                    step *= 2;
                    let Some(next) = time.get(j..(j + step).min(hi)) else { break };
                    j += next.partition_point(|t| *t < edge);
                }
            }
            let (a, b) = self.extremes(i, j).unwrap_or((i, i));
            let mut keep = [i, a.min(b), a.max(b), j - 1];
            keep.sort_unstable();
            let mut last = None;
            for k in keep {
                if last.replace(k) != Some(k) {
                    out.extend(time.get(k).copied().zip(value.get(k).copied()));
                }
            }
            i = j;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_dataflash::series;

    fn wavy(n: usize) -> Series {
        let time: Vec<f64> = (0..n).map(|i| i as f64 / 400.0).collect();
        let value = time
            .iter()
            .enumerate()
            .map(|(i, t)| t.sin() * 10.0 + ((i * 7919) % 101) as f64 / 50.0 + if i % 9973 == 17 { 80.0 } else { 0.0 })
            .collect();
        Series::new(Arc::new(Values { time, value }))
    }

    /// The crate looks at every sample; what is drawn must be the same.
    #[test]
    fn draws_what_the_crate_keeps() {
        let mut out = Vec::new();
        for n in [0, 1, 3, 15, 16, 17, 500, 5_000, 123_457] {
            let s = wavy(n);
            let end = n as f64 / 400.0;
            for (from, to) in [
                (0.0, end),
                (end * 0.3, end * 0.31),
                (end * 0.501, end * 0.9),
                (-3.0, end + 5.0),
                (end + 1.0, end + 2.0),
            ] {
                for columns in [1, 7, 300] {
                    s.thin(from, to, columns, &mut out);
                    let want = series::thin("", &s.values, from, to, columns);
                    let highs = |v: &mut dyn Iterator<Item = f64>| v.fold((f64::MAX, f64::MIN), |r, x| (r.0.min(x), r.1.max(x)));
                    assert!(out.len().abs_diff(want.time.len()) <= columns * 2, "{n} {from} {to} {columns}");
                    assert_eq!(
                        highs(&mut out.iter().map(|p| p.1)),
                        highs(&mut want.value.iter().copied()),
                        "{n} {from} {to} {columns}"
                    );
                    assert_eq!(out.first().map(|p| p.0), want.time.first().copied());
                    assert_eq!(out.last().map(|p| p.0), want.time.last().copied());
                    assert!(out.windows(2).all(|w| w[0].0 <= w[1].0));
                }
            }
        }
    }

    #[test]
    fn extremes_of_any_stretch() {
        let s = wavy(10_000);
        for (i, j) in [(0, 10_000), (1, 9_999), (17, 18), (250, 263), (255, 4_097), (4_095, 8_193), (9_990, 10_000)] {
            let v = &s.values.value[i..j];
            let (a, b) = s.extremes(i, j).unwrap();
            assert_eq!(s.values.value[a], v.iter().copied().fold(f64::MAX, f64::min), "{i} {j}");
            assert_eq!(s.values.value[b], v.iter().copied().fold(f64::MIN, f64::max), "{i} {j}");
        }
        assert!(s.extremes(5, 5).is_none());
    }

    #[test]
    fn between_two_samples() {
        let s = Series::new(Arc::new(Values {
            time: vec![0.0, 10.0],
            value: vec![1.0, 3.0],
        }));
        assert_eq!(s.range(4.0, 6.0), Some((1.8, 2.2)));
        assert_eq!((s.at(-1.0), s.at(9.9), s.at(10.0)), (None, Some(1.0), Some(3.0)));
        assert_eq!(s.range(11.0, 12.0), None);
    }
}
