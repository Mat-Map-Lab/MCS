//! A field's values made graphable: thinned to what a graph of a given width can show (each
//! column keeps its first, lowest, highest and last sample, so spikes stay), and a straight line
//! fitted to a stretch of it.

use serde::Serialize;

use crate::log::Values;

/// A field's values between two moments, thinned: times (seconds from the start of the log) and
/// values, same length. One sample on each side of the stretch is included, so a line runs to
/// the graph's edges.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSeries {
    /// The field ("GPS[1].Alt").
    pub id: String,
    pub time: Vec<f64>,
    pub value: Vec<f64>,
    /// Samples in the stretch before thinning.
    pub samples: u64,
}

/// The samples' index range covering [from, to], one more on each side.
fn range(v: &Values, from: f64, to: f64) -> (usize, usize) {
    let lo = v.time.partition_point(|&t| t < from).saturating_sub(1);
    let hi = (v.time.partition_point(|&t| t <= to) + 1).min(v.time.len());
    (lo, hi.max(lo))
}

/// `id`'s values over [from, to] for a graph `columns` wide.
pub fn thin(id: &str, v: &Values, from: f64, to: f64, columns: usize) -> ReviewSeries {
    let (lo, hi) = range(v, from, to);
    let times = v.time.get(lo..hi).unwrap_or_default();
    let values = v.value.get(lo..hi).unwrap_or_default();
    let n = times.len();
    let mut out = ReviewSeries {
        id: id.to_string(),
        time: vec![],
        value: vec![],
        samples: n as u64,
    };
    let columns = columns.clamp(1, 20_000);
    if n <= columns * 4 || to <= from {
        out.time.extend_from_slice(times);
        out.value.extend_from_slice(values);
        return out;
    }
    let width = (to - from) / columns as f64;
    let (mut times, mut values) = (times, values);
    while let Some(first) = times.first() {
        // A column: every sample up to its right edge (samples outside [from, to] alone).
        let col = ((first - from) / width).floor();
        let count = if (0.0..columns as f64).contains(&col) {
            let edge = from + (col + 1.0) * width;
            1 + times.iter().skip(1).take_while(|t| **t < edge).count()
        } else {
            1
        };
        let (Some((t, later)), Some((x, others))) = (times.split_at_checked(count), values.split_at_checked(count)) else {
            break;
        };
        (times, values) = (later, others);
        let Some(first) = x.first() else { break };
        let (mut min, mut max) = ((0, *first), (0, *first));
        for (k, x) in x.iter().enumerate() {
            if *x < min.1 {
                min = (k, *x);
            }
            if *x > max.1 {
                max = (k, *x);
            }
        }
        let mut keep = [0, min.0, max.0, count - 1];
        keep.sort_unstable();
        let mut last = None;
        for k in keep {
            if last.replace(k) != Some(k)
                && let Some((t, x)) = t.get(k).zip(x.get(k))
            {
                out.time.push(*t);
                out.value.push(*x);
            }
        }
    }
    out
}

/// A field's samples between two moments, summed up, and the straight line that fits them best
/// (least squares): value = intercept + slope × (time − from).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFit {
    pub id: String,
    pub count: u64,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    /// Change per second; None with fewer than 2 samples or all at one moment.
    pub slope: Option<f64>,
    /// The line's value at `from`.
    pub intercept: Option<f64>,
    /// How well the line fits, 0 to 1 (1: every sample on it); None when the values don't vary.
    pub r2: Option<f64>,
}

pub fn fit(id: &str, v: &Values, from: f64, to: f64) -> ReviewFit {
    let lo = v.time.partition_point(|&t| t < from);
    let hi = v.time.partition_point(|&t| t <= to).max(lo);
    let ts = v.time.get(lo..hi).unwrap_or_default();
    let vs = v.value.get(lo..hi).unwrap_or_default();
    let n = ts.len();
    let mut f = ReviewFit {
        id: id.to_string(),
        count: n as u64,
        min: None,
        max: None,
        mean: None,
        slope: None,
        intercept: None,
        r2: None,
    };
    if n == 0 {
        return f;
    }
    let nf = n as f64;
    f.min = vs.iter().copied().reduce(f64::min);
    f.max = vs.iter().copied().reduce(f64::max);
    let mt = ts.iter().map(|t| t - from).sum::<f64>() / nf;
    let mv = vs.iter().sum::<f64>() / nf;
    f.mean = Some(mv);
    let (mut stt, mut stv, mut svv) = (0.0, 0.0, 0.0);
    for (t, v) in ts.iter().zip(vs) {
        let (dt, dv) = (t - from - mt, v - mv);
        stt += dt * dt;
        stv += dt * dv;
        svv += dv * dv;
    }
    if n >= 2 && stt > 0.0 {
        let slope = stv / stt;
        f.slope = Some(slope);
        f.intercept = Some(mv - slope * mt);
        if svv > 0.0 {
            f.r2 = Some((stv * stv / (stt * svv)).clamp(0.0, 1.0));
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize) -> Values {
        Values {
            time: (0..n).map(|i| i as f64 * 0.01).collect(),
            value: (0..n).map(|i| 2.0 + 3.0 * i as f64 * 0.01).collect(),
        }
    }

    #[test]
    fn few_samples_are_sent_as_they_are_with_one_past_each_edge() {
        let v = line(100);
        let s = thin("X.Y", &v, 0.2, 0.3, 500);
        assert_eq!(s.time.first(), Some(&0.19));
        assert!((s.time.last().unwrap() - 0.31).abs() < 1e-9);
        assert_eq!(s.samples, 13);
    }

    #[test]
    fn many_samples_keep_each_columns_extremes() {
        let mut v = line(100_000);
        v.value[50_000] = 1e6; // a spike
        let s = thin("X.Y", &v, 0.0, 1000.0, 200);
        assert!(s.time.len() <= 200 * 4 + 2, "{}", s.time.len());
        assert!(s.value.contains(&1e6), "the spike survives");
        assert!(s.time.windows(2).all(|w| w[0] <= w[1]), "in time order");
        assert_eq!((s.time[0], *s.time.last().unwrap()), (0.0, v.time[99_999]));
    }

    #[test]
    fn fit_finds_the_line() {
        let v = line(1000);
        let f = fit("X.Y", &v, 1.0, 5.0);
        assert_eq!(f.count, 401);
        assert!((f.slope.unwrap() - 3.0).abs() < 1e-9);
        assert!((f.intercept.unwrap() - 5.0).abs() < 1e-9, "value at `from`: {:?}", f.intercept);
        assert!((f.r2.unwrap() - 1.0).abs() < 1e-9);
        let flat = Values {
            time: vec![0.0, 1.0],
            value: vec![4.0, 4.0],
        };
        let f = fit("X.Y", &flat, 0.0, 1.0);
        assert_eq!((f.slope, f.r2, f.mean), (Some(0.0), None, Some(4.0)));
        assert_eq!(fit("X.Y", &flat, 5.0, 6.0).count, 0);
    }
}
