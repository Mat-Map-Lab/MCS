//! ADS-B traffic: other aircraft heard by the vehicle's ADS-B receiver, which the autopilot
//! forwards as ADSB_VEHICLE (ArduPilot: ADSB_TYPE set, sent at the MAVn_ADSB rate, or SRn_ADSB in
//! 4.6 and earlier; a uAvionix receiver on its own MAVLink port sends them too). Kept per ICAO
//! address, decoded into SI, forgotten [`FORGET_AFTER`] after the last report. Any system on the
//! link may report traffic.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{ADSB_VEHICLE_DATA, AdsbAltitudeType, AdsbEmitterType, AdsbFlags};
use serde::Serialize;

/// Aircraft not reported for this long are dropped (the UI may hide them sooner).
pub const FORGET_AFTER: Duration = Duration::from_secs(60);
/// Most aircraft kept; past it the longest-unheard one goes (a busy airspace or a flood of bad
/// reports can't grow memory or the UI's work without bound).
pub const MAX_AIRCRAFT: usize = 500;

/// ADS-B emitter category (ADSB_EMITTER_TYPE): what kind of aircraft or object it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum AdsbCategory {
    /// No information (or one of the unassigned codes).
    Unknown,
    /// Light, under 15 500 lb.
    Light,
    /// Small, 15 500 to 75 000 lb.
    Small,
    /// Large, 75 000 to 300 000 lb.
    Large,
    /// High vortex large (e.g. B757).
    HighVortexLarge,
    /// Heavy, over 300 000 lb.
    Heavy,
    /// Highly maneuverable, high performance.
    HighlyManeuverable,
    Rotorcraft,
    /// Glider / sailplane.
    Glider,
    /// Balloon, airship.
    LighterThanAir,
    /// Parachutist / skydiver.
    Parachute,
    /// Ultralight, hang glider, paraglider.
    UltraLight,
    /// Unmanned aircraft.
    Uav,
    /// Space / trans-atmospheric vehicle.
    Space,
    /// Surface vehicle: emergency.
    EmergencySurface,
    /// Surface vehicle: service.
    ServiceSurface,
    /// Fixed point obstacle (tower, …).
    PointObstacle,
}

impl From<AdsbEmitterType> for AdsbCategory {
    fn from(t: AdsbEmitterType) -> Self {
        use AdsbEmitterType::*;
        match t {
            ADSB_EMITTER_TYPE_LIGHT => Self::Light,
            ADSB_EMITTER_TYPE_SMALL => Self::Small,
            ADSB_EMITTER_TYPE_LARGE => Self::Large,
            ADSB_EMITTER_TYPE_HIGH_VORTEX_LARGE => Self::HighVortexLarge,
            ADSB_EMITTER_TYPE_HEAVY => Self::Heavy,
            ADSB_EMITTER_TYPE_HIGHLY_MANUV => Self::HighlyManeuverable,
            ADSB_EMITTER_TYPE_ROTOCRAFT => Self::Rotorcraft,
            ADSB_EMITTER_TYPE_GLIDER => Self::Glider,
            ADSB_EMITTER_TYPE_LIGHTER_AIR => Self::LighterThanAir,
            ADSB_EMITTER_TYPE_PARACHUTE => Self::Parachute,
            ADSB_EMITTER_TYPE_ULTRA_LIGHT => Self::UltraLight,
            ADSB_EMITTER_TYPE_UAV => Self::Uav,
            ADSB_EMITTER_TYPE_SPACE => Self::Space,
            ADSB_EMITTER_TYPE_EMERGENCY_SURFACE => Self::EmergencySurface,
            ADSB_EMITTER_TYPE_SERVICE_SURFACE => Self::ServiceSurface,
            ADSB_EMITTER_TYPE_POINT_OBSTACLE => Self::PointObstacle,
            ADSB_EMITTER_TYPE_NO_INFO | ADSB_EMITTER_TYPE_UNASSIGNED | ADSB_EMITTER_TYPE_UNASSIGNED2 | ADSB_EMITTER_TYPE_UNASSGINED3 => Self::Unknown,
        }
    }
}

/// What an aircraft's altitude is measured by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum AdsbAltitudeKind {
    /// Barometric, QNH (above mean sea level as an altimeter set to local pressure reads).
    Pressure,
    /// GNSS height above mean sea level.
    Geometric,
}

/// One aircraft as last reported. Meters, m/s, degrees; `None` = the report marked it invalid.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct AdsbAircraft {
    /// 24-bit ICAO address (shown as 6 hex digits).
    pub icao: u32,
    pub callsign: Option<String>,
    /// Transponder code as its four digits read in decimal (7700 = emergency).
    pub squawk: Option<u16>,
    pub lat: f64,
    pub lon: f64,
    /// Meters above mean sea level.
    pub altitude: Option<f64>,
    pub altitude_kind: AdsbAltitudeKind,
    /// Course over ground, degrees true 0-360.
    pub heading: Option<f32>,
    /// Ground speed, m/s.
    pub speed: Option<f32>,
    /// Vertical speed, m/s, positive up.
    pub vspeed: Option<f32>,
    pub category: AdsbCategory,
    /// Made up by a simulator (ArduPilot SITL's SIM_ADSB_COUNT, a test transponder).
    pub simulated: bool,
    /// Seconds since the receiver last heard it (its own delay plus ours).
    pub age: f32,
    /// System id that reported it.
    pub reporter: u8,
}

impl AdsbAircraft {
    /// Decode a report; `None` when it has no valid position (nothing to draw).
    pub fn from_mavlink(m: &ADSB_VEHICLE_DATA, reporter: u8) -> Option<Self> {
        let f = m.flags;
        if !f.contains(AdsbFlags::ADSB_FLAGS_VALID_COORDS) {
            return None;
        }
        let (lat, lon) = (m.lat as f64 / 1e7, m.lon as f64 / 1e7);
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat.abs() < 1e-3 && lon.abs() < 1e-3) {
            return None;
        }
        let callsign = String::from_utf8_lossy(&m.callsign[..]).trim_end_matches('\0').trim().to_string();
        Some(Self {
            icao: m.ICAO_address & 0xFF_FFFF,
            callsign: (f.contains(AdsbFlags::ADSB_FLAGS_VALID_CALLSIGN) && !callsign.is_empty()).then_some(callsign),
            squawk: f.contains(AdsbFlags::ADSB_FLAGS_VALID_SQUAWK).then_some(m.squawk),
            lat,
            lon,
            altitude: f.contains(AdsbFlags::ADSB_FLAGS_VALID_ALTITUDE).then_some(m.altitude as f64 / 1000.0),
            altitude_kind: match m.altitude_type {
                AdsbAltitudeType::ADSB_ALTITUDE_TYPE_GEOMETRIC => AdsbAltitudeKind::Geometric,
                AdsbAltitudeType::ADSB_ALTITUDE_TYPE_PRESSURE_QNH => AdsbAltitudeKind::Pressure,
            },
            heading: f
                .contains(AdsbFlags::ADSB_FLAGS_VALID_HEADING)
                .then_some((m.heading as f32 / 100.0).rem_euclid(360.0)),
            speed: f.contains(AdsbFlags::ADSB_FLAGS_VALID_VELOCITY).then_some(m.hor_velocity as f32 / 100.0),
            vspeed: f
                .contains(AdsbFlags::ADSB_FLAGS_VERTICAL_VELOCITY_VALID)
                .then_some(m.ver_velocity as f32 / 100.0),
            category: m.emitter_type.into(),
            simulated: f.contains(AdsbFlags::ADSB_FLAGS_SIMULATED),
            age: m.tslc as f32,
            reporter,
        })
    }
}

/// Every aircraft heard recently.
#[derive(Default)]
pub struct Traffic {
    /// ICAO address → (report, when it arrived).
    aircraft: BTreeMap<u32, (AdsbAircraft, Instant)>,
}

impl Traffic {
    pub fn new() -> Self {
        Self::default()
    }

    /// Take in one ADSB_VEHICLE. Reports without a position are ignored.
    pub fn update(&mut self, m: &ADSB_VEHICLE_DATA, reporter: u8, now: Instant) {
        let Some(a) = AdsbAircraft::from_mavlink(m, reporter) else { return };
        // The receiver's own delay counts as already elapsed.
        let heard = now.checked_sub(Duration::from_secs_f32(a.age)).unwrap_or(now);
        self.aircraft.insert(a.icao, (a, heard));
        if self.aircraft.len() > MAX_AIRCRAFT {
            if let Some(oldest) = self.aircraft.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| *k) {
                self.aircraft.remove(&oldest);
            }
        }
    }

    /// The aircraft heard within [`FORGET_AFTER`] of `now`, with their ages; older ones are dropped.
    pub fn current(&mut self, now: Instant) -> Vec<AdsbAircraft> {
        self.aircraft.retain(|_, (_, t)| now.saturating_duration_since(*t) < FORGET_AFTER);
        self.aircraft
            .values()
            .map(|(a, t)| AdsbAircraft {
                age: now.saturating_duration_since(*t).as_secs_f32(),
                ..a.clone()
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.aircraft.is_empty()
    }

    pub fn clear(&mut self) {
        self.aircraft.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(icao: u32) -> ADSB_VEHICLE_DATA {
        let mut callsign = [0u8; 9];
        callsign[..6].copy_from_slice(b"N123AB");
        ADSB_VEHICLE_DATA {
            ICAO_address: icao,
            lat: 398_000_000,
            lon: -760_500_000,
            altitude: 1_524_000,
            heading: 27_050,
            hor_velocity: 5_144,
            ver_velocity: -254,
            flags: AdsbFlags::all(),
            squawk: 7700,
            altitude_type: AdsbAltitudeType::ADSB_ALTITUDE_TYPE_GEOMETRIC,
            callsign: callsign.into(),
            emitter_type: AdsbEmitterType::ADSB_EMITTER_TYPE_ROTOCRAFT,
            tslc: 2,
        }
    }

    #[test]
    fn decodes_into_si() {
        let a = AdsbAircraft::from_mavlink(&report(0xA46D4E), 1).unwrap();
        assert_eq!(a.icao, 0xA46D4E);
        assert_eq!(a.callsign.as_deref(), Some("N123AB"));
        assert_eq!(a.squawk, Some(7700));
        assert!((a.lat - 39.8).abs() < 1e-9 && (a.lon + 76.05).abs() < 1e-9);
        assert_eq!(a.altitude, Some(1524.0));
        assert_eq!(a.altitude_kind, AdsbAltitudeKind::Geometric);
        assert_eq!(a.heading, Some(270.5));
        assert_eq!(a.speed, Some(51.44));
        assert_eq!(a.vspeed, Some(-2.54));
        assert_eq!(a.category, AdsbCategory::Rotorcraft);
        assert!(a.simulated);
        assert_eq!(a.age, 2.0);
    }

    #[test]
    fn invalid_fields_are_none_and_no_position_is_dropped() {
        let mut m = report(1);
        m.flags = AdsbFlags::ADSB_FLAGS_VALID_COORDS;
        let a = AdsbAircraft::from_mavlink(&m, 1).unwrap();
        assert_eq!(
            (a.callsign, a.squawk, a.altitude, a.heading, a.speed, a.vspeed),
            (None, None, None, None, None, None)
        );
        assert!(!a.simulated);
        m.flags = AdsbFlags::ADSB_FLAGS_VALID_ALTITUDE;
        assert!(AdsbAircraft::from_mavlink(&m, 1).is_none());
        // 0,0 is what a receiver sends before it knows.
        let mut z = report(1);
        (z.lat, z.lon) = (0, 0);
        assert!(AdsbAircraft::from_mavlink(&z, 1).is_none());
    }

    #[test]
    fn keeps_latest_per_aircraft_and_forgets_old_ones() {
        let mut t = Traffic::new();
        let start = Instant::now();
        t.update(&report(1), 1, start);
        let mut moved = report(1);
        moved.lat += 10_000;
        moved.tslc = 0;
        t.update(&moved, 1, start + Duration::from_secs(1));
        t.update(&report(2), 1, start + Duration::from_secs(1));
        let now = start + Duration::from_secs(3);
        let list = t.current(now);
        assert_eq!(list.len(), 2);
        let one = list.iter().find(|a| a.icao == 1).unwrap();
        assert!((one.lat - 39.8010).abs() < 1e-9);
        assert_eq!(one.age, 2.0);
        // Aircraft 2 arrived 2 s old, 1 s in: 4 s at `now`.
        assert_eq!(list.iter().find(|a| a.icao == 2).unwrap().age, 4.0);
        let later = start + FORGET_AFTER;
        assert_eq!(t.current(later).len(), 1, "aircraft 2 (heard at -1 s) is forgotten first");
        assert!(t.current(later + Duration::from_secs(60)).is_empty());
        assert!(t.is_empty());
    }

    #[test]
    fn caps_the_number_of_aircraft() {
        let mut t = Traffic::new();
        let start = Instant::now();
        for i in 0..(MAX_AIRCRAFT as u32 + 10) {
            let mut m = report(i + 1);
            m.tslc = 0;
            t.update(&m, 1, start + Duration::from_millis(i as u64));
        }
        let list = t.current(start + Duration::from_secs(1));
        assert_eq!(list.len(), MAX_AIRCRAFT);
        assert!(!list.iter().any(|a| a.icao <= 10), "the longest-unheard ones went");
    }
}
