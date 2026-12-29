//! What a search is set from: the drift by wind and current, and the spacing by how far the object can
//! be seen. The numbers are the U.S. Coast Guard's (COMDTINST 16130.2G; "H-26" is its page), read off
//! the printed table. Why they are used as they are: docs/search-patterns.md.

/// A knot, m/s.
const KNOT: f64 = 1852.0 / 3600.0;

/// What drifts. Those of table H-7 (H-26, H-27) a small crew is likely to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drifter {
    /// The current alone: low in the water, or in a river.
    Current,
    Person,
    PersonUpright,
    PersonSitting,
    PersonSurvivalSuit,
    PersonScuba,
    PersonDeceased,
    Raft,
    RaftShallowBallast,
    RaftDeepBallast,
    Kayak,
    Surfboard,
    Windsurfer,
    SkiffFlat,
    SkiffV,
    SkiffSwamped,
    SportBoat,
    SportFisher,
    SailFullKeel,
    SailFinKeel,
    FishingVessel,
    Debris,
}

impl Drifter {
    /// Speed before the wind (leeway): so much of the wind's, and so many knots more. And how far to
    /// either side of downwind it may go, degrees.
    fn leeway(self) -> (f64, f64, f64) {
        match self {
            Self::Current => (0.0, 0.0, 0.0),
            Self::Person => (0.011, 0.07, 30.0),
            Self::PersonUpright => (0.005, 0.07, 18.0),
            Self::PersonSitting => (0.012, 0.00, 18.0),
            Self::PersonSurvivalSuit => (0.014, 0.10, 30.0),
            Self::PersonScuba => (0.007, 0.08, 30.0),
            Self::PersonDeceased => (0.015, 0.08, 30.0),
            Self::Raft => (0.042, 0.03, 28.0),
            Self::RaftShallowBallast => (0.029, 0.00, 22.0),
            Self::RaftDeepBallast => (0.030, 0.02, 13.0),
            Self::Kayak => (0.011, 0.24, 15.0),
            Self::Surfboard => (0.020, 0.00, 15.0),
            Self::Windsurfer => (0.023, 0.10, 12.0),
            Self::SkiffFlat => (0.034, 0.04, 22.0),
            Self::SkiffV => (0.030, 0.08, 15.0),
            Self::SkiffSwamped => (0.017, 0.00, 15.0),
            Self::SportBoat => (0.069, -0.08, 19.0),
            Self::SportFisher => (0.060, -0.09, 22.0),
            Self::SailFullKeel => (0.030, 0.00, 48.0),
            Self::SailFinKeel => (0.040, 0.00, 48.0),
            Self::FishingVessel => (0.037, 0.02, 48.0),
            Self::Debris => (0.020, 0.00, 10.0),
        }
    }
}

/// The wind and the water, as they are measured: the wind by where it comes from, the current by where
/// it goes. m/s, degrees true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub drifter: Drifter,
    pub wind: f64,
    pub wind_from: f64,
    pub current: f64,
    pub current_to: f64,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            drifter: Drifter::Person,
            wind: 0.0,
            wind_from: 0.0,
            current: 0.0,
            current_to: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drift {
    /// m/s, and degrees true.
    pub speed: f64,
    pub toward: f64,
    /// The wind may push it this far to either side of downwind, degrees.
    pub aside: f64,
}

impl Weather {
    /// The current, and what the wind adds to it. None: nothing moves.
    pub fn drift(&self) -> Option<Drift> {
        let (share, more, aside) = self.drifter.leeway();
        // Light winds: the table's line goes below 0 for some boats, and nothing drifts into the wind.
        let blown = if self.wind > 0.0 { (share * self.wind + more * KNOT).max(0.0) } else { 0.0 };
        let (wind_to, current_to) = ((self.wind_from + 180.0).to_radians(), self.current_to.to_radians());
        let east = blown * wind_to.sin() + self.current * current_to.sin();
        let north = blown * wind_to.cos() + self.current * current_to.cos();
        let speed = east.hypot(north);
        (speed.is_finite() && speed > 1e-6).then(|| Drift {
            speed,
            toward: east.atan2(north).to_degrees().rem_euclid(360.0),
            aside: if blown > 0.0 { aside } else { 0.0 },
        })
    }
}

/// How far apart the lines go: what can be seen to both sides together (the sweep width) for a
/// coverage of 1, closer for more (H-92).
pub fn spacing_for(sweep: f64, coverage: f64) -> Option<f64> {
    let s = sweep / coverage;
    (sweep > 0.0 && coverage > 0.0 && s.is_finite()).then_some(s)
}

/// The chance (0 to 1) that one search finds it, **if it is in the area**, in normal conditions (H-95).
pub fn chance(coverage: f64) -> f64 {
    1.0 - (-coverage.max(0.0)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weather(drifter: Drifter, wind_kt: f64) -> Weather {
        Weather {
            drifter,
            wind: wind_kt * KNOT,
            ..Default::default()
        }
    }

    /// The manual's own example (H-22): a person in 15 knots drifts at 0.23, 30° to either side.
    #[test]
    fn as_the_manual_works_it_out() {
        let d = weather(Drifter::Person, 15.0).drift().unwrap();
        assert!((d.speed / KNOT - 0.235).abs() < 1e-3 && d.aside == 30.0, "{d:?}");
        assert!((d.toward - 180.0).abs() < 1e-6, "a north wind blows south");
    }

    #[test]
    fn the_current_is_added() {
        let w = Weather {
            current: 0.3,
            current_to: 90.0,
            ..weather(Drifter::PersonSitting, 0.4 / 0.012 / KNOT)
        };
        let d = w.drift().unwrap();
        assert!((d.speed - 0.5).abs() < 1e-3 && (d.toward - 143.13).abs() < 0.1, "{d:?}");
        let alone = Weather {
            drifter: Drifter::Current,
            ..w
        }
        .drift()
        .unwrap();
        assert!((alone.speed - 0.3).abs() < 1e-9 && (alone.toward - 90.0).abs() < 1e-6 && alone.aside == 0.0);
    }

    #[test]
    fn nothing_drifts_into_the_wind_or_without_one() {
        assert!(weather(Drifter::SportFisher, 1.0).drift().is_none());
        assert!(weather(Drifter::Person, 0.0).drift().is_none());
        assert!(weather(Drifter::Person, f64::NAN).drift().is_none());
    }

    #[test]
    fn spacing_and_chance() {
        assert_eq!(spacing_for(60.0, 1.0), Some(60.0));
        assert_eq!(spacing_for(60.0, 1.5), Some(40.0));
        assert!(spacing_for(0.0, 1.0).is_none() && spacing_for(60.0, 0.0).is_none());
        assert!((chance(1.0) - 0.632).abs() < 1e-3 && chance(0.0) == 0.0);
    }
}
