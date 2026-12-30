//! The maps' lines on the GPU (line.wgsl): their points in whole numbers, which stay exact however
//! far the view is from where the line began, and for a long line also with fewer points, for
//! looking at it from far away.

use egui::Color32;
use egui_wgpu::wgpu;

use crate::gpu::MapGpu;

/// A world point in line units: 2³² of them round the world (9 mm, as a vehicle's own
/// coordinates), counted from its middle, and going round it as whole numbers do.
pub type Fixed = [i32; 2];

/// Between two pieces of a line: segments to and from it aren't drawn.
pub const NOWHERE: Fixed = [0, i32::MIN];

/// Line units in a world unit.
pub const UNITS: f64 = 4_294_967_296.0;

/// In a longer segment (line units, 20 km) f32 pixels would no longer be exact close up.
const LONGEST: f64 = (1_u32 << 21) as f64;

/// A line of more points than this is also kept in levels.
const MANY: usize = 512;
/// The levels' points are this far apart (line units), and in each next one four times as far.
const FINEST: u32 = 1 << 6;
const LEVELS: u32 = 12;
/// Points this near each other on the screen (px) can stand for those between them.
const NEAR_PX: f64 = 0.5;

/// A line that goes past the map's edges toward a pole ([`crate::camera::world_past`]) has its points'
/// heights in units this many times as large: they reach as much farther.
const TALL: f64 = 4.0;

/// A world point in line units: whole, and the rest. `tall`: how much larger those of its height are.
fn split([x, y]: [f64; 2], tall: f64) -> (Fixed, [f32; 2]) {
    let u = [(x - 0.5).rem_euclid(1.0) * UNITS, (y - 0.5) * UNITS / tall];
    let whole = u.map(f64::floor);
    let y = whole[1].clamp(f64::from(i32::MIN + 1), f64::from(i32::MAX));
    // Over half way round: the same place counted the other way.
    ([whole[0] as u32 as i32, y as i32], [(u[0] - whole[0]) as f32, (u[1] - whole[1]) as f32])
}

fn fixed([x, y]: [f64; 2], tall: f64) -> Fixed {
    if x.is_finite() && y.is_finite() {
        split([x + 0.5 / UNITS, y + 0.5 * tall / UNITS], tall).0
    } else {
        NOWHERE
    }
}

/// How much more the map is stretched at this height than at its edge, for heights past it; else 1.
fn past_edge(y: f64) -> f64 {
    let stretch = |y: f64| ((y - 0.5) * std::f64::consts::TAU).cosh();
    (stretch(y) / stretch(0.0)).max(1.0)
}

/// `new`, going on from `last`, with points between those too far apart.
pub fn short_steps(last: Option<([f64; 2], f32)>, new: &[([f64; 2], f32)]) -> Vec<([f64; 2], f32)> {
    let mut out = Vec::with_capacity(new.len());
    let mut last = last;
    for p in new {
        if let Some(a) = last {
            let dx = p.0[0] - a.0[0];
            let d = [dx - dx.round(), p.0[1] - a.0[1]];
            // Toward a pole the map grows without end: there they stay as long on the ground as at its
            // edge. Else a globe would get far more points beside the pole than it can join (line.wgsl).
            let longest = LONGEST * past_edge(p.0[1]).min(past_edge(a.0[1]));
            let n = (d[0].hypot(d[1]) * UNITS / longest).ceil();
            if n.is_finite() {
                let n = n.min(4096.0) as usize;
                out.extend((1..n).map(|k| {
                    let t = k as f64 / n as f64;
                    ([a.0[0] + d[0] * t, a.0[1] + d[1] * t], a.1 + (p.1 - a.1) * t as f32)
                }));
            }
        }
        out.push(*p);
        last = Some(*p);
    }
    out
}

/// Points and the buffer they are in: one more before the first and after the last, so every
/// segment has neighbors.
#[derive(Default)]
struct Points {
    list: Vec<Fixed>,
    buffer: Option<wgpu::Buffer>,
}

impl Points {
    /// Send the points from `from` on.
    fn send(&mut self, gpu: &MapGpu, from: usize) {
        let needed = (self.list.len() as u64 + 2) * 8;
        let mut from = from;
        if self.buffer.as_ref().is_none_or(|b| b.size() < needed) {
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("map line"),
                size: (needed * 2).max(1024),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            from = 0;
        }
        let Some(b) = &self.buffer else { return };
        let Some(new) = self.list.get(from..) else { return };
        let mut bytes = Vec::with_capacity(new.len() + 2);
        if from == 0 {
            bytes.push(NOWHERE);
        }
        bytes.extend_from_slice(new);
        bytes.push(NOWHERE);
        let at = if from == 0 { 0 } else { from as u64 + 1 };
        gpu.queue.write_buffer(b, at * 8, bytemuck::cast_slice(&bytes));
    }
}

/// A line with only points at least `step` apart; `of`: which of all its points they were.
struct Level {
    step: u32,
    tall: u32,
    points: Points,
    of: Vec<u64>,
}

impl Level {
    /// Take from `new` what is far enough from the last one; what it took.
    fn take(&mut self, new: &[(Fixed, u64)]) -> Vec<(Fixed, u64)> {
        let mut last = self.points.list.last().copied().unwrap_or(NOWHERE);
        let far = |a: Fixed, b: Fixed| {
            let d = [a[0].wrapping_sub(b[0]).unsigned_abs(), a[1].wrapping_sub(b[1]).unsigned_abs()];
            d[0].max(d[1].saturating_mul(self.tall)) >= self.step
        };
        let mut took = Vec::new();
        for (p, k) in new {
            if (*p == NOWHERE) != (last == NOWHERE) || (*p != NOWHERE && far(*p, last)) {
                last = *p;
                took.push((*p, *k));
            }
        }
        self.points.list.extend(took.iter().map(|t| t.0));
        self.of.extend(took.iter().map(|t| t.1));
        took
    }
}

/// A line's points on the GPU. Appending uploads only the new ones.
pub struct GpuLine {
    points: Points,
    /// 1, or [`TALL`].
    tall: f64,
    /// Points from here on are drawn; earlier ones are given up.
    start: usize,
    /// How many points were dropped before the first one kept.
    dropped: u64,
    levels: Vec<Level>,
    pub color: Color32,
    /// Points (logical px).
    pub width: f32,
}

impl GpuLine {
    pub fn new(color: Color32, width: f32) -> Self {
        Self {
            points: Points::default(),
            tall: 1.0,
            start: 0,
            dropped: 0,
            levels: Vec::new(),
            color,
            width,
        }
    }

    pub fn len(&self) -> usize {
        self.points.list.len() - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Its world points; NaN between two pieces.
    pub fn world_points(&self) -> impl Iterator<Item = [f64; 2]> {
        let back = |p: &Fixed| match *p {
            NOWHERE => [f64::NAN; 2],
            [x, y] => [f64::from(x as u32) / UNITS + 0.5, f64::from(y) * self.tall / UNITS + 0.5],
        };
        self.points.list.iter().skip(self.start).map(back)
    }

    /// Whether what is behind it shows through.
    pub fn see_through(&self) -> bool {
        self.color.a() < 255
    }

    /// Its points' buffer and the segments to draw, as instances; `most`: only so many points.
    pub fn whole(&self, most: usize) -> Option<(&wgpu::Buffer, std::ops::Range<u32>)> {
        let end = self.points.list.len().min(most).saturating_sub(1);
        (self.start < end).then_some((self.points.buffer.as_ref()?, self.start as u32..end as u32))
    }

    /// As [`Self::whole`], with no more points than can be seen at `scale` px per line unit.
    pub fn at_scale(&self, scale: f64) -> Option<(&wgpu::Buffer, std::ops::Range<u32>)> {
        let Some(l) = self.levels.iter().rev().find(|l| f64::from(l.step) * scale <= NEAR_PX) else {
            return self.whole(usize::MAX);
        };
        let from = l.of.partition_point(|k| *k < self.dropped + self.start as u64);
        let end = l.of.len().saturating_sub(1);
        (from < end).then_some((l.points.buffer.as_ref()?, from as u32..end as u32))
    }

    /// Give up the oldest points, down to `keep`. The number to drop from what is kept beside
    /// them, when enough gathered to make the buffer anew.
    pub fn trim(&mut self, gpu: &MapGpu, keep: usize) -> Option<usize> {
        self.start = self.start.max(self.points.list.len().saturating_sub(keep));
        if self.start < keep.max(1024) {
            return None;
        }
        let gone = std::mem::take(&mut self.start);
        self.points.list.drain(..gone);
        self.points.send(gpu, 0);
        self.dropped += gone as u64;
        for l in &mut self.levels {
            let n = l.of.partition_point(|k| *k < self.dropped);
            l.of.drain(..n);
            l.points.list.drain(..n);
            l.points.send(gpu, 0);
        }
        Some(gone)
    }

    /// A place in this line's units, for the shaders: whole, the rest, and how much larger those of
    /// its height are.
    pub fn split(&self, at: [f64; 2]) -> (Fixed, [f32; 2], f32) {
        let (whole, rest) = split(at, self.tall);
        (whole, rest, self.tall as f32)
    }

    /// It got to the map's edge and goes on past it: the points it has, in the taller units.
    fn make_tall(&mut self) {
        self.tall = TALL;
        for p in self.points.list.iter_mut().filter(|p| **p != NOWHERE) {
            p[1] = p[1].div_euclid(TALL as i32);
        }
        self.levels.clear();
    }

    pub fn append(&mut self, gpu: &MapGpu, new: impl IntoIterator<Item = [f64; 2]>) {
        let new: Vec<[f64; 2]> = new.into_iter().collect();
        let mut from = self.points.list.len();
        let past = new.iter().any(|p| p[1] < 0.0 || p[1] > 1.0);
        if from == 0 {
            self.tall = if past { TALL } else { 1.0 };
        } else if past && self.tall < TALL {
            self.make_tall();
            // All of it goes to the GPU again.
            from = 0;
        }
        self.points.list.extend(new.into_iter().map(|p| fixed(p, self.tall)));
        if self.points.list.len() == from {
            return;
        }
        self.points.send(gpu, from);
        let had = self.coarser(from);
        for (l, from) in self.levels.iter_mut().zip(had) {
            if from < l.points.list.len() {
                l.points.send(gpu, from);
            }
        }
    }

    /// Bring the levels up to date with the points from `from` on; how many each had before.
    fn coarser(&mut self, from: usize) -> Vec<usize> {
        if self.points.list.len() < MANY {
            return Vec::new();
        }
        let from = if self.levels.is_empty() { 0 } else { from };
        if self.levels.is_empty() {
            let tall = self.tall as u32;
            self.levels.extend((0..LEVELS).map(|k| Level {
                step: FINEST << (2 * k),
                tall,
                points: Points::default(),
                of: Vec::new(),
            }));
        }
        let first = self.dropped + from as u64;
        let mut new: Vec<(Fixed, u64)> = self.points.list.iter().skip(from).copied().zip(first..).collect();
        let mut had = Vec::with_capacity(self.levels.len());
        for l in &mut self.levels {
            had.push(l.points.list.len());
            new = l.take(&new);
        }
        had
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_exact_and_go_round_the_world() {
        let px = |p: Fixed, c: [f64; 2]| {
            let (whole, rest) = split(c, 1.0);
            [0, 1].map(|i| f64::from(p[i].wrapping_sub(whole[i])) - f64::from(rest[i]))
        };
        // Past the map's edge, in a line for that.
        let (p, _) = split([0.3, -0.9], TALL);
        assert!((f64::from(p[1]) * TALL / UNITS + 1.4).abs() < 1e-8, "{p:?}");
        for (p, c) in [([0.2, 0.4], [0.2001, 0.4001]), ([0.9999, 0.4], [0.0001, 0.4]), ([0.5, 0.0], [0.5, 0.001])] {
            let d = px(fixed(p, 1.0), c);
            let dx: f64 = p[0] - c[0];
            assert!((d[0] - (dx - dx.round()) * UNITS).abs() < 0.6, "{p:?} {d:?}");
            assert!((d[1] - (p[1] - c[1]) * UNITS).abs() < 1.6, "{p:?} {d:?}");
        }
        assert_eq!(fixed([f64::NAN, 0.5], 1.0), NOWHERE);
        // The top of the map isn't nowhere.
        assert_ne!(fixed([0.5, 0.0], 1.0), NOWHERE);
    }

    #[test]
    fn long_steps_are_cut() {
        let far = [
            ([0.1, 0.5], 0.0),
            ([0.2, 0.5], 100.0),
            ([f64::NAN; 2], 0.0),
            ([0.9, 0.5], 0.0),
            ([0.1, 0.5], 0.0),
        ];
        let p = short_steps(None, &far);
        assert_eq!(p.iter().filter(|p| p.0[0].is_nan()).count(), 1);
        for w in p.windows(2).filter(|w| w.iter().all(|p| p.0[0].is_finite())) {
            let dx = w[1].0[0] - w[0].0[0];
            assert!((dx - dx.round()).abs() * UNITS <= LONGEST * 1.0001);
        }
        assert!(p.iter().any(|p| (p.1 - 50.0).abs() < 1.0));
        assert_eq!(short_steps(Some(far[0]), &[([0.1 + 1e-6, 0.5], 0.0)]).len(), 1);
    }

    /// A vehicle's track that gets to the edge and goes on past it.
    #[test]
    fn a_line_can_go_past_the_edge_later() {
        let mut l = GpuLine::new(Color32::RED, 2.0);
        let points = [[0.2, 0.7], [0.3, 0.001], [f64::NAN; 2], [0.4, 0.2]];
        l.points.list = points.iter().map(|p| fixed(*p, 1.0)).collect();
        l.make_tall();
        l.points.list.push(fixed([0.4, -0.45], l.tall));
        for (p, q) in points.iter().chain([&[0.4, -0.45]]).zip(l.world_points()) {
            let same = |a: f64, b: f64| (a.is_nan() && b.is_nan()) || ((a - b + 0.5).rem_euclid(1.0) - 0.5).abs() < 2e-9;
            assert!(
                same(p[0], q[0]) && same(p[1], q[1]) && (p[1].is_nan() || (p[1] - q[1]).abs() < 2e-9),
                "{p:?} {q:?}"
            );
        }
    }

    /// 11 km steps past 0.28° from the pole, as a leg has them.
    #[test]
    fn beside_a_pole_steps_are_cut_by_their_size_on_the_ground() {
        let world = mcs_geo::mercator::world_past;
        let leg = [(89.51, -42.1), (89.65, -22.7), (89.717, 12.5), (89.65, 47.8), (89.51, 67.3)];
        let cut = short_steps(None, &leg.map(|(lat, lon)| (world(lat, lon), 0.0)));
        assert!((9..100).contains(&cut.len()), "{}", cut.len());
        assert_eq!((past_edge(0.0), past_edge(0.3), past_edge(1.0)), (1.0, 1.0, 1.0));
    }

    #[test]
    fn far_away_a_long_line_has_few_points() {
        let mut l = GpuLine::new(Color32::RED, 2.0);
        let point = |i: u32| ([(i * 20) as i32, 0], i);
        l.points.list = (0..10_000).map(|i| if i == 5000 { NOWHERE } else { point(i).0 }).collect();
        assert_eq!(l.coarser(0), vec![0; LEVELS as usize]);
        let counts: Vec<usize> = l.levels.iter().map(|l| l.points.list.len()).collect();
        assert_eq!(counts[0], 5000 / 4 * 2 + 1);
        assert!(counts.windows(2).all(|w| w[1] <= w[0]) && counts[11] <= 3, "{counts:?}");
        assert!(l.levels.iter().all(|l| l.points.list.contains(&NOWHERE)));
        // Added a few at a time it is the same.
        let mut slow = GpuLine::new(Color32::RED, 2.0);
        for some in l.points.list.chunks(7) {
            let from = slow.points.list.len();
            slow.points.list.extend(some);
            slow.coarser(from);
        }
        for (a, b) in l.levels.iter().zip(&slow.levels) {
            assert!(a.points.list == b.points.list && a.of == b.of);
        }
    }

    #[test]
    fn the_shaders_are_valid_for_webgl2() {
        let map = concat!(include_str!("map.wgsl"), include_str!("globe.wgsl"));
        for own in [map, include_str!("terrain.wgsl"), include_str!("stars.wgsl")] {
            let text = format!("{}{}{own}", include_str!("line.wgsl"), include_str!("relief.wgsl"));
            let module = wgpu::naga::front::wgsl::parse_str(&text).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
            let mut v = wgpu::naga::valid::Validator::new(Default::default(), wgpu::naga::valid::Capabilities::empty());
            v.validate(&module).unwrap();
        }
    }
}
