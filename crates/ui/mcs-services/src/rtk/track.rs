//! Recent positions for the page's GPS plots (src/system/gpsTrack.ts): the vehicle's from its
//! telemetry, the base's from its survey-in, as meters east / north of their own average, so the
//! scatter shows how much the position wanders.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::LazyLock;
use std::time::Instant;

use mcs_rtk::{BaseFixType, RtkState, RtkStatus};

/// Samples a second, and how long the vehicle's history is.
pub const SAMPLE_HZ: f64 = 2.0;
pub const HISTORY_S: f64 = 300.0;
const MAX_SAMPLES: usize = (SAMPLE_HZ * HISTORY_S) as usize;
/// The most fixes of the base kept: an hour at one a second.
const MAX_BASE_SAMPLES: usize = 3600;

/// Seconds since the program started: the samples' clock.
pub fn now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpsSample {
    pub t: f64,
    pub lat: f64,
    pub lon: f64,
    /// GPS_RAW_INT fix type (0 no GPS … 6 RTK Fixed, 7 static, 8 PPP).
    pub fix: u8,
    /// 255: unknown.
    pub sats: u8,
    pub hdop: f32,
}

/// A fix type's color on the plots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixClass {
    None,
    ThreeD,
    Dgps,
    Float,
    Rtk,
}

pub fn fix_class(fix: u8) -> (FixClass, &'static str) {
    match fix {
        6 => (FixClass::Rtk, tr!("GPS fix type" => "RTK Fixed")),
        5 => (FixClass::Float, tr!("GPS fix type" => "RTK Float")),
        4 => (FixClass::Dgps, "DGPS"),
        8 => (FixClass::Dgps, "PPP"),
        7 => (FixClass::ThreeD, tr!("GPS fix type" => "Static")),
        3 => (FixClass::ThreeD, "3D"),
        2 => (FixClass::ThreeD, "2D"),
        0 => (FixClass::None, tr!("GPS fix type" => "No GPS")),
        _ => (FixClass::None, tr!("GPS fix type" => "No fix")),
    }
}

/// One entry per color, best first.
pub const LEGEND: [(FixClass, Msg); 5] = [
    (FixClass::Rtk, msg!("GPS fix type" => "RTK Fixed")),
    (FixClass::Float, msg!("GPS fix type" => "RTK Float")),
    (FixClass::Dgps, Msg::as_is("DGPS / PPP")),
    (FixClass::ThreeD, Msg::as_is("2D / 3D")),
    (FixClass::None, msg!("GPS fix type" => "No fix")),
];

/// The selected vehicle's history.
#[derive(Default)]
pub struct VehicleTrack {
    samples: Vec<GpsSample>,
    /// The connection and the vehicle: another one with the same id later starts over.
    of: Option<(u64, u8)>,
    next: f64,
}

impl VehicleTrack {
    /// Whether a sample is due (they are taken at `SAMPLE_HZ`, however often the window draws).
    pub fn due(&mut self, now: f64) -> bool {
        if now < self.next {
            return false;
        }
        // In step with the last one, unless that was long ago.
        self.next = (self.next + 1.0 / SAMPLE_HZ).max(now);
        true
    }

    pub fn add(&mut self, of: (u64, u8), s: GpsSample) {
        if self.of != Some(of) {
            self.samples.clear();
            self.of = Some(of);
        }
        self.samples.push(s);
    }

    /// Forget what is older than `HISTORY_S`.
    pub fn prune(&mut self, now: f64) {
        let old = self.samples.partition_point(|s| s.t < now - HISTORY_S);
        let many = self.samples.len().saturating_sub(MAX_SAMPLES);
        self.samples.drain(..old.max(many));
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn of(&self, of: (u64, u8)) -> &[GpsSample] {
        if self.of == Some(of) { &self.samples } else { &[] }
    }
}

/// The base's fixes of the current survey-in: in time mode it reports its fixed position, which
/// isn't a sample.
#[derive(Default)]
pub struct BaseTrack {
    samples: Vec<GpsSample>,
    last: Option<u32>,
    /// The connection and its survey-in.
    of: Option<(Option<String>, u32)>,
}

impl BaseTrack {
    /// Add the status's fix, if new and a sample; start over on a new survey-in or connection.
    pub fn record(&mut self, status: &RtkStatus, now: f64) {
        if status.state == RtkState::Off {
            return;
        }
        let of = (status.source.clone(), status.survey_in_starts);
        if self.of.as_ref() != Some(&of) {
            *self = Self {
                of: Some(of),
                ..Self::default()
            };
        }
        let Some(f) = &status.base_fix else { return };
        if self.last.replace(f.itow_ms) == Some(f.itow_ms) {
            return;
        }
        let fix = match f.fix_type {
            BaseFixType::Fix3d | BaseFixType::GnssDeadReckoning => 3,
            BaseFixType::Fix2d => 2,
            BaseFixType::NoFix | BaseFixType::DeadReckoning | BaseFixType::TimeOnly => return,
        };
        // Outside the receiver's masks.
        if !f.fix_ok {
            return;
        }
        self.samples.push(GpsSample {
            t: now,
            lat: f.lat,
            lon: f.lon,
            fix,
            sats: f.satellites,
            hdop: 99.0,
        });
        if self.samples.len() > MAX_BASE_SAMPLES {
            self.samples.remove(0);
        }
    }

    pub fn of(&self, status: &RtkStatus) -> &[GpsSample] {
        let mine = self.of.as_ref().is_some_and(|(s, n)| *s == status.source && *n == status.survey_in_starts);
        if mine { &self.samples } else { &[] }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LocalPoint {
    /// Meters east and north of the average.
    pub e: f64,
    pub n: f64,
    pub sample: GpsSample,
}

pub struct Spread {
    pub points: Vec<LocalPoint>,
    /// Half the points are this close to the average, m (CEP).
    pub cep50: f64,
    /// 95% of the points are this close, m.
    pub r95: f64,
    /// The farthest point, m.
    pub max: f64,
}

/// The samples as meters from their average position (a flat earth: fine over a few km).
pub fn spread(samples: &[GpsSample]) -> Option<Spread> {
    let count = samples.len() as f64;
    // Longitudes taken near the first one, so a track across 180° isn't averaged to 0°.
    let first = samples.first()?.lon;
    let near = |lon: f64| first + (lon - first + 180.0).rem_euclid(360.0) - 180.0;
    let lat0 = samples.iter().map(|s| s.lat).sum::<f64>() / count;
    let lon0 = samples.iter().map(|s| near(s.lon)).sum::<f64>() / count;
    let k = 6_371_008.8 * 1f64.to_radians();
    let cos = lat0.to_radians().cos();
    let local = |s: &GpsSample| LocalPoint {
        e: (near(s.lon) - lon0) * k * cos,
        n: (s.lat - lat0) * k,
        sample: *s,
    };
    let points: Vec<LocalPoint> = samples.iter().map(local).collect();
    let mut radii: Vec<f64> = points.iter().map(|p| p.e.hypot(p.n)).collect();
    radii.sort_by(f64::total_cmp);
    let max = *radii.last()?;
    let at = |q: f64| radii.get((q * count) as usize).copied().unwrap_or(max);
    Some(Spread {
        cep50: at(0.5),
        r95: at(0.95),
        max,
        points,
    })
}

/// The samples since the fix class last changed: centimeters on RTK Fixed, not the meters of the
/// 3D fix before it.
pub fn current_run(samples: &[GpsSample]) -> &[GpsSample] {
    let Some(last) = samples.last() else { return samples };
    let class = fix_class(last.fix).0;
    let from = samples.iter().rposition(|s| fix_class(s.fix).0 != class).map_or(0, |i| i + 1);
    samples.get(from..).unwrap_or_default()
}

const STEPS: [f64; 18] = [
    0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0,
];

/// The plot's radius (a round number a little past the farthest point) and the rings drawn inside
/// it: up to two rounder steps below it, then the radius itself.
pub fn rings(max: f64) -> (f64, Vec<f64>) {
    // No sane position is farther than the earth is round; it also ends the loop on nonsense.
    let least = if max.is_finite() { (max * 1.15).min(1e8) } else { 1e8 };
    let mut steps = STEPS.to_vec();
    while let [.., same, _, last] = steps[..]
        && last < least
    {
        steps.push(same * 10.0);
    }
    let i = steps.partition_point(|s| *s < least);
    let extent = steps.get(i).copied().unwrap_or(least);
    let below: Vec<f64> = steps.iter().take(i).copied().filter(|s| *s >= extent / 12.0).collect();
    let mut rings: Vec<f64> = below.first().into_iter().chain(below.last()).copied().collect();
    rings.dedup();
    rings.push(extent);
    (extent, rings)
}

/// Decimals that show a ring's size: 1 cm, 0.5 m, 20 m.
pub fn ring_decimals(r: f64) -> usize {
    match r {
        r if r < 0.1 => 2,
        r if r < 1.0 => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAT: f64 = 41.8586;
    const LON: f64 = -87.6083;

    fn at(t: f64, e: f64, n: f64, fix: u8) -> GpsSample {
        let north = 1.0 / 111_195.0;
        GpsSample {
            t,
            lat: LAT + n * north,
            lon: LON + e * north / LAT.to_radians().cos(),
            fix,
            sats: 18,
            hdop: 0.7,
        }
    }

    #[test]
    fn meters_from_the_average() {
        let s = spread(&[at(0.0, 1.0, 0.0, 3), at(1.0, -1.0, 0.0, 3), at(2.0, 0.0, 2.0, 3), at(3.0, 0.0, -2.0, 3)]).unwrap();
        for (got, expected) in [(s.points[0].e, 1.0), (s.points[2].n, 2.0), (s.max, 2.0), (s.cep50, 2.0)] {
            assert!((got - expected).abs() < 0.005, "{got} {expected}");
        }
        assert!(spread(&[]).is_none());
        // Either side of 180 degrees: next to each other.
        let side = |lon| GpsSample {
            lat: 10.0,
            lon,
            ..at(0.0, 0.0, 0.0, 3)
        };
        assert!(spread(&[side(179.99999), side(-179.99999)]).unwrap().max < 2.0);
    }

    #[test]
    fn rings_just_past_the_farthest_point() {
        assert_eq!(rings(0.018), (0.05, vec![0.01, 0.02, 0.05]));
        assert_eq!(rings(3.2), (5.0, vec![0.5, 2.0, 5.0]));
        assert_eq!(rings(0.15), (0.2, vec![0.02, 0.1, 0.2]));
        assert_eq!(rings(0.004), (0.01, vec![0.01]));
        assert_eq!(rings(6000.0).0, 10_000.0);
        assert!(rings(f64::NAN).0.is_finite());
    }

    #[test]
    fn this_fix_is_since_the_class_changed() {
        let s = [(0.0, 3), (1.0, 6), (2.0, 3), (3.0, 2), (4.0, 3)].map(|(t, fix)| at(t, 0.0, 0.0, fix));
        assert_eq!(current_run(&s), &s[2..], "2D and 3D share a class");
        assert!(current_run(&[]).is_empty());
        assert_eq!(current_run(&s[..1]), &s[..1]);
    }

    #[test]
    fn a_history_of_five_minutes_of_one_vehicle() {
        let mut t = VehicleTrack::default();
        let mut taken = 0;
        // Drawn 60 times a second for ten minutes.
        for i in 0..36_000 {
            let now = f64::from(i) / 60.0;
            if t.due(now) {
                taken += 1;
                t.add((1, 1), at(now, 0.0, 0.0, 3));
                t.prune(now);
            }
        }
        assert!((1190..=1201).contains(&taken), "{taken}");
        assert!((595..=MAX_SAMPLES).contains(&t.of((1, 1)).len()));
        assert!(t.of((2, 1)).is_empty(), "another connection");
        t.add((2, 1), at(600.0, 0.0, 0.0, 3));
        assert_eq!(t.of((2, 1)).len(), 1);
        t.prune(1000.0);
        assert!(t.of((2, 1)).is_empty());
    }

    #[test]
    fn each_survey_fix_once_and_a_new_survey_starts_over() {
        use mcs_rtk::BaseFix;
        let mut status = super::super::tests::base_status();
        let mut track = BaseTrack::default();
        let mut fix = |status: &mut RtkStatus, itow_ms, fix_type, fix_ok| {
            status.base_fix = Some(BaseFix {
                itow_ms,
                fix_type,
                fix_ok,
                satellites: 31,
                lat: 39.4937868,
                lon: -76.1571128,
                height_m: -11.668,
                h_acc_m: 1.25,
            });
            track.record(status, 0.0);
            track.of(status).len()
        };
        assert_eq!(fix(&mut status, 1000, BaseFixType::Fix3d, true), 1);
        assert_eq!(fix(&mut status, 1000, BaseFixType::Fix3d, true), 1);
        assert_eq!(fix(&mut status, 2000, BaseFixType::Fix3d, true), 2);
        assert_eq!(fix(&mut status, 3000, BaseFixType::TimeOnly, true), 2, "the fixed position");
        assert_eq!(fix(&mut status, 4000, BaseFixType::Fix3d, false), 2);
        status.survey_in_starts += 1;
        assert_eq!(fix(&mut status, 5000, BaseFixType::Fix3d, true), 1);
    }
}
