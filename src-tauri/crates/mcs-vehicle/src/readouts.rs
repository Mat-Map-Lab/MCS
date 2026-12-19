//! Readouts: the named values the UI shows (Quick and Status panels) and logic functions test
//! ("Battery Left", "Dist to Home", …). This is their one implementation: each telemetry
//! snapshot carries their values ([`VehicleState::readouts`]), the UI's list
//! (src/core/fields.ts) is generated from [`READOUTS`], and logic functions read the same values.
//!
//! Values are SI like everything else (the UI converts for display by `quantity`). A value that
//! is unknown right now (no home yet, no battery monitor) is absent, never a made-up number.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::vehicle::{Flight, VehicleState};

/// What a readout measures, for unit conversion in the UI (src/core/units.ts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Quantity {
    /// Altitudes, m.
    Alt,
    /// Ground distances, m.
    Dist,
    /// Short lengths (radii, crosstrack), m.
    Short,
    /// Horizontal speeds, m/s.
    Speed,
    /// Vertical speeds, m/s.
    Vspeed,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ReadoutDef {
    pub id: &'static str,
    pub label: &'static str,
    /// Converted to the user's display units; else shown with `unit`.
    pub quantity: Option<Quantity>,
    pub unit: Option<&'static str>,
    /// Decimals shown (for SI; the UI adapts them to the display unit).
    pub decimals: u8,
    /// A word, not a number (GPS fix, mode): not offered as a logic condition.
    pub text: bool,
}

/// A readout's value: a number (SI) or a word.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum ReadoutValue {
    Number(f64),
    Text(String),
}

const fn num(id: &'static str, label: &'static str, quantity: Option<Quantity>, unit: Option<&'static str>, decimals: u8) -> ReadoutDef {
    ReadoutDef {
        id,
        label,
        quantity,
        unit,
        decimals,
        text: false,
    }
}
const fn text(id: &'static str, label: &'static str) -> ReadoutDef {
    ReadoutDef {
        id,
        label,
        quantity: None,
        unit: None,
        decimals: 0,
        text: true,
    }
}
use Quantity::*;
const DEG: Option<&str> = Some("°");

/// Every readout, in the order the UI lists them.
pub const READOUTS: &[ReadoutDef] = &[
    num("altRel", "Altitude", Some(Alt), None, 1),
    num("altMsl", "Altitude (MSL)", Some(Alt), None, 1),
    num("terrainHeight", "Terrain Height", Some(Alt), None, 0),
    num("heightAboveTerrain", "Above Terrain", Some(Alt), None, 1),
    num("groundspeed", "Ground Speed", Some(Speed), None, 1),
    num("airspeed", "Air Speed", Some(Speed), None, 1),
    text("airspeedSource", "Airspeed Source"),
    num("syntheticAirspeed", "Synthetic Airspeed", Some(Speed), None, 1),
    num("climb", "Vertical Speed", Some(Vspeed), None, 1),
    num("windSpeed", "Wind Speed", Some(Speed), None, 1),
    num("windDir", "Wind From", None, DEG, 0),
    num("wpDist", "Dist to WP", Some(Dist), None, 0),
    num("distHome", "Dist to Home", Some(Dist), None, 0),
    // Since arming (issue #199).
    num("timeInAir", "Time in Air (sec)", None, Some("s"), 0),
    text("timeInAirHms", "Time in Air (H:M:SS)"),
    num("distFlown", "Total Dist Flown", Some(Dist), None, 0),
    num("yaw", "Yaw", None, DEG, 0),
    num("heading", "Heading", None, DEG, 0),
    num("roll", "Roll", None, DEG, 1),
    num("aoa", "Angle of Attack", None, DEG, 1),
    num("ssa", "Sideslip", None, DEG, 1),
    num("pitch", "Pitch", None, DEG, 1),
    num("throttle", "Throttle", None, Some("%"), 0),
    num("currentWp", "Current WP", None, None, 0),
    num("navBearing", "Nav Bearing", None, DEG, 0),
    num("targetBearing", "Target Bearing", None, DEG, 0),
    num("xtrackError", "Crosstrack Err", Some(Short), None, 1),
    num("altError", "Alt Error", Some(Alt), None, 1),
    num("aspdError", "Speed Error", Some(Speed), None, 1),
    num("batteryVoltage", "Battery", None, Some("V"), 2),
    num("batteryCurrent", "Current", None, Some("A"), 1),
    num("batteryRemaining", "Battery Left", None, Some("%"), 0),
    text("gpsFix", "GPS Fix"),
    num("gpsSats", "Satellites", None, None, 0),
    num("gpsHdop", "HDOP", None, None, 2),
    num("lat", "Latitude", None, None, 7),
    num("lon", "Longitude", None, None, 7),
    text("modeName", "Mode"),
    num("linkQuality", "Link Quality", None, Some("%"), 0),
    num("packetsLost", "Packets Lost", None, None, 0),
    num("sysid", "System ID", None, None, 0),
    num("terrainPending", "Terrain Pending", None, None, 0),
    num("terrainLoaded", "Terrain Loaded", None, None, 0),
];

pub(crate) const GPS_FIX: [&str; 9] = ["No GPS", "No Fix", "2D", "3D", "DGPS", "RTK Float", "RTK Fixed", "Static", "PPP"];

/// An `f32` as the UI reads it from JSON: its shortest decimal form (11.1, not 11.100000381…), so
/// a logic condition "battery below 11.1 V" means the same here as on screen.
pub(crate) fn f(x: f32) -> f64 {
    if x.is_finite() { x.to_string().parse().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// JavaScript's Math.round (halves round up, toward +∞).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Great-circle distance in meters (as the UI's `distanceM`).
pub fn distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const R: f64 = 6_371_000.0;
    let rad = std::f64::consts::PI / 180.0;
    let d_lat = (lat2 - lat1) * rad;
    let d_lon = (lon2 - lon1) * rad;
    let a = (d_lat / 2.0).sin().powi(2) + (lat1 * rad).cos() * (lat2 * rad).cos() * (d_lon / 2.0).sin().powi(2);
    2.0 * R * a.sqrt().min(1.0).asin()
}

/// One readout's value now, `None` when unknown.
pub fn value(id: &str, v: &VehicleState) -> Option<ReadoutValue> {
    use ReadoutValue::{Number, Text};
    let n = |x: f64| if x.is_finite() { Some(Number(x)) } else { None };
    match id {
        "altRel" => n(f(v.alt_rel)),
        "altMsl" => n(f(v.alt_msl)),
        "groundspeed" => n(f(v.groundspeed)),
        "airspeed" => n(f(v.airspeed)),
        "airspeedSource" => v.airspeed_source.map(|s| Text(s.flag().into())),
        "syntheticAirspeed" => v.synthetic_airspeed.and_then(|x| n(f(x))),
        "climb" => n(f(v.climb)),
        "windSpeed" => v.wind.and_then(|w| n(f(w.speed))),
        // JS `%` keeps the sign, like Rust's.
        "windDir" => v.wind.and_then(|w| n(js_round(f(w.direction)) % 360.0)),
        "wpDist" => n(f(v.wp_dist)),
        "distHome" => match v.home {
            Some(h) if v.has_position => n(distance_m(v.lat, v.lon, h.lat, h.lon)),
            _ => None,
        },
        "yaw" => n((f(v.yaw) + 360.0) % 360.0),
        "heading" => n(f(v.heading)),
        "roll" => n(f(v.roll)),
        "aoa" => v.aoa.and_then(|x| n(f(x))),
        "ssa" => v.ssa.and_then(|x| n(f(x))),
        "pitch" => n(f(v.pitch)),
        "throttle" => n(v.throttle as f64),
        "currentWp" => n(v.current_wp as f64),
        "navBearing" => n(f(v.nav_bearing)),
        "targetBearing" => n(f(v.target_bearing)),
        "xtrackError" => n(f(v.xtrack_error)),
        "altError" => n(f(v.alt_error)),
        "aspdError" => n(f(v.aspd_error)),
        "batteryVoltage" => n(f(v.battery_voltage)),
        "batteryCurrent" => (v.battery_current >= 0.0).then(|| f(v.battery_current)).and_then(n),
        "batteryRemaining" => (v.battery_remaining >= 0).then_some(v.battery_remaining as f64).and_then(n),
        "gpsFix" => Some(Text(GPS_FIX.get(v.gps_fix as usize).map_or_else(|| v.gps_fix.to_string(), |s| s.to_string()))),
        "gpsSats" => n(v.gps_sats as f64),
        "gpsHdop" => n(f(v.gps_hdop)),
        "lat" => v.has_position.then_some(v.lat).and_then(n),
        "lon" => v.has_position.then_some(v.lon).and_then(n),
        "modeName" => Some(Text(v.mode_name.clone())),
        "linkQuality" => n(f(v.link_quality)),
        "packetsLost" => n(v.packets_lost as f64),
        "sysid" => n(v.sysid as f64),
        // The vehicle's terrain database (TERRAIN_REPORT): ground under it (m AMSL), its height
        // above that (none once reports pause: a readout can't show it is old), and 4x4 blocks
        // missing / held.
        "terrainHeight" => v.terrain.filter(|t| !t.stale).and_then(|t| t.terrain_height).and_then(|x| n(f(x))),
        "heightAboveTerrain" => v.terrain.filter(|t| !t.stale).and_then(|t| t.current_height).and_then(|x| n(f(x))),
        "terrainPending" => v.terrain.and_then(|t| n(t.pending as f64)),
        "terrainLoaded" => v.terrain.and_then(|t| n(t.loaded as f64)),
        _ => flight_value(id, v.flight),
    }
}

/// The readouts of the flight so far ([`Flight`]): counted by crate::sources, which puts them in
/// each snapshot ([`crate::sources::Sources::fill`]).
pub const FLIGHT_READOUTS: [&str; 3] = ["timeInAir", "timeInAirHms", "distFlown"];

/// One of [`FLIGHT_READOUTS`] for `flight`.
pub(crate) fn flight_value(id: &str, flight: Option<Flight>) -> Option<ReadoutValue> {
    let fl = flight?;
    match id {
        "timeInAir" => Some(ReadoutValue::Number(fl.air_s)),
        "timeInAirHms" => Some(ReadoutValue::Text(hms(fl.air_s))),
        "distFlown" => fl.distance.is_finite().then_some(ReadoutValue::Number(fl.distance)),
        _ => None,
    }
}

/// H:M:SS, hours and minutes without a leading zero (user request, issue #199): 0:5:07, 1:23:07.
fn hms(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Every known readout of `v` (unknown ones left out).
pub fn all(v: &VehicleState) -> BTreeMap<String, ReadoutValue> {
    READOUTS.iter().filter_map(|r| value(r.id, v).map(|x| (r.id.to_string(), x))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::{Home, Wind};

    fn vehicle() -> VehicleState {
        let mut v = VehicleState::new(1, 1);
        v.has_position = true;
        v.lat = 41.0;
        v.lon = -87.0;
        v
    }
    fn number(id: &str, v: &VehicleState) -> Option<f64> {
        match value(id, v) {
            Some(ReadoutValue::Number(x)) => Some(x),
            _ => None,
        }
    }

    #[test]
    fn every_readout_has_a_formula_and_a_unique_id() {
        let mut v = vehicle();
        v.home = Some(Home {
            lat: 41.0,
            lon: -87.0,
            alt: 0.0,
        });
        v.wind = Some(Wind {
            direction: 10.0,
            speed: 3.0,
            speed_z: 0.0,
        });
        v.aoa = Some(1.0);
        v.ssa = Some(1.0);
        v.battery_current = 1.0;
        v.battery_remaining = 50;
        v.terrain = Some(crate::terrain::TerrainReport {
            terrain_height: Some(180.0),
            current_height: Some(50.0),
            spacing: 100,
            pending: 3,
            loaded: 56,
            stale: false,
        });
        v.airspeed_source = Some(crate::vehicle::AirspeedSource::Sensor);
        v.synthetic_airspeed = Some(21.0);
        v.flight = Some(Flight {
            air_s: 100.0,
            distance: 1112.0,
        });
        let mut ids = std::collections::HashSet::new();
        for r in READOUTS {
            assert!(ids.insert(r.id), "{} twice", r.id);
            assert!(value(r.id, &v).is_some(), "{} has no formula (or is unknown with everything set)", r.id);
            assert_eq!(r.text, matches!(value(r.id, &v), Some(ReadoutValue::Text(_))), "{}: text flag", r.id);
        }
    }

    #[test]
    fn f32_values_read_as_their_shortest_decimal() {
        let mut v = vehicle();
        v.battery_voltage = 11.1;
        assert_eq!(number("batteryVoltage", &v), Some(11.1));
        v.alt_rel = 0.1;
        assert_eq!(number("altRel", &v), Some(0.1));
    }

    #[test]
    fn unknown_values_are_absent() {
        let mut v = vehicle();
        v.battery_current = -1.0; // not measured
        v.battery_remaining = -1;
        v.home = None;
        v.wind = None;
        v.aoa = None;
        for id in [
            "batteryCurrent",
            "batteryRemaining",
            "distHome",
            "windSpeed",
            "windDir",
            "aoa",
            "timeInAir",
            "timeInAirHms",
            "distFlown",
        ] {
            assert_eq!(value(id, &v), None, "{id}");
        }
        v.has_position = false;
        v.home = Some(Home::default());
        for id in ["distHome", "lat", "lon"] {
            assert_eq!(value(id, &v), None, "{id} without a position");
        }
        v.alt_rel = f32::NAN;
        assert_eq!(value("altRel", &v), None, "NaN is unknown");
    }

    #[test]
    fn derived_values() {
        let mut v = vehicle();
        v.yaw = -90.0;
        assert_eq!(number("yaw", &v), Some(270.0));
        v.wind = Some(Wind {
            direction: 359.5,
            speed: 2.0,
            speed_z: 0.0,
        });
        assert_eq!(number("windDir", &v), Some(0.0), "rounds up to 360 → 0");
        v.home = Some(Home {
            lat: 41.0,
            lon: -86.0,
            alt: 0.0,
        });
        let d = number("distHome", &v).unwrap();
        assert!((d - 83_925.0).abs() < 25.0, "1° of longitude at 41° N ≈ 83.9 km, got {d}");
        v.gps_fix = 3;
        assert_eq!(value("gpsFix", &v), Some(ReadoutValue::Text("3D".into())));
        v.gps_fix = 20;
        assert_eq!(value("gpsFix", &v), Some(ReadoutValue::Text("20".into())));
    }

    #[test]
    fn time_in_air_has_no_leading_zero_on_hours_and_minutes() {
        let mut v = vehicle();
        let text = |v: &VehicleState| match value("timeInAirHms", v) {
            Some(ReadoutValue::Text(s)) => s,
            x => panic!("{x:?}"),
        };
        for (s, shown) in [
            (0.0, "0:0:00"),
            (307.0, "0:5:07"),
            (727.0, "0:12:07"),
            (5_027.0, "1:23:47"),
            (36_000.0, "10:0:00"),
        ] {
            v.flight = Some(Flight { air_s: s, distance: 0.0 });
            assert_eq!(text(&v), shown);
            assert_eq!(number("timeInAir", &v), Some(s));
        }
    }

    /// `npm run check:contract`: the UI's list of readouts (src/core/generated/readouts.ts).
    #[cfg(feature = "ts")]
    #[test]
    fn export_bindings_readouts() {
        let dir = std::env::var("TS_RS_EXPORT_DIR").unwrap_or_else(|_| "./bindings".into());
        let json = serde_json::to_string_pretty(READOUTS).unwrap();
        let text = format!(
            "// Generated from src-tauri/crates/mcs-vehicle/src/readouts.rs (READOUTS) by `npm run check:contract`. Do not edit.\n\
             import type {{ ReadoutDef }} from \"./ReadoutDef\";\n\n\
             /** Every readout, in the order the UI lists them. Values arrive in VehicleState.readouts. */\n\
             export const READOUTS: ReadoutDef[] = {json};\n"
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(std::path::Path::new(&dir).join("readouts.ts"), text).unwrap();
    }
}

/// `npm run check:contract`: sample vehicle states with the readouts Rust works out for them
/// (src/core/generated/readout-samples.json). src/core/fields.test.ts recomputes every value
/// with the UI's reference formulas and fails on any difference: both sides must agree.
#[cfg(all(test, feature = "ts"))]
mod samples {
    use crate::vehicle::{Home, VehicleState, Wind};

    fn samples() -> Vec<VehicleState> {
        let base = || {
            let mut v = VehicleState::new(1, 1);
            v.mode_name = "Auto".into();
            v
        };
        let mut out = vec![base()];
        let mut v = base();
        v.has_position = true;
        v.lat = 41.859430;
        v.lon = -87.609520;
        v.home = Some(Home {
            lat: 41.86,
            lon: -87.61,
            alt: 180.0,
        });
        v.alt_rel = 0.1;
        v.alt_msl = 180.3;
        v.groundspeed = 21.7;
        v.airspeed = 22.35;
        v.airspeed_source = Some(crate::vehicle::AirspeedSource::Synthetic);
        v.set_velocity([20.0, -3.0, 1.0]);
        v.climb = -1.25;
        v.wind = Some(Wind {
            direction: 359.5,
            speed: 4.4,
            speed_z: 0.1,
        });
        v.wp_dist = 312.0;
        v.yaw = -90.5;
        v.heading = 269.0;
        v.roll = 12.3;
        v.pitch = -3.7;
        v.aoa = Some(4.1);
        v.ssa = Some(-0.4);
        v.throttle = 55;
        v.current_wp = 3;
        v.nav_bearing = 271.0;
        v.target_bearing = 268.5;
        v.xtrack_error = -2.4;
        v.alt_error = 1.1;
        v.aspd_error = -0.3;
        v.battery_voltage = 11.1;
        v.battery_current = 7.85;
        v.battery_remaining = 42;
        v.gps_fix = 6;
        v.gps_sats = 17;
        v.gps_hdop = 0.7;
        v.link_quality = 99.1;
        v.terrain = Some(crate::terrain::TerrainReport {
            terrain_height: Some(176.4),
            current_height: Some(4.15),
            spacing: 100,
            pending: 12,
            loaded: 44,
            stale: false,
        });
        v.flight = Some(crate::vehicle::Flight {
            air_s: 4_327.0,
            distance: 61_234.5,
        });
        out.push(v.clone());
        // Unknowns and edges: no battery monitor, no position, odd GPS fix, wind just past 0.
        let mut u = v.clone();
        u.battery_current = -1.0;
        u.battery_remaining = -1;
        u.has_position = false;
        u.gps_fix = 20;
        u.wind = Some(Wind {
            direction: 0.49,
            speed: 0.0,
            speed_z: 0.0,
        });
        u.aoa = None;
        u.yaw = 359.9;
        // The vehicle has no terrain where it is (TERRAIN_REPORT spacing 0).
        u.terrain = Some(crate::terrain::TerrainReport {
            terrain_height: None,
            current_height: None,
            spacing: 0,
            pending: 56,
            loaded: 0,
            stale: false,
        });
        out.push(u);
        let mut w = v;
        w.sysid = 7;
        w.home = None;
        w.wind = None;
        w.yaw = 0.0;
        w.gps_fix = 0;
        w.terrain = None;
        w.flight = Some(crate::vehicle::Flight { air_s: 307.0, distance: 0.0 });
        out.push(w);
        // Snapshot as the pump sends it, with the clock-dependent part fixed (stable file).
        let mut out: Vec<VehicleState> = out
            .into_iter()
            .map(|v| {
                let mut s = v.snapshot();
                s.ms_since_heartbeat = 0;
                s.connected = true;
                s.mark_terrain(true);
                s.readouts = super::all(&s);
                s
            })
            .collect();
        // Terrain reports paused: no terrain readouts.
        let mut stale = out[0].clone();
        stale.mark_terrain(false);
        stale.readouts = super::all(&stale);
        out.push(stale);
        out
    }

    #[test]
    fn export_bindings_readout_samples() {
        let dir = std::env::var("TS_RS_EXPORT_DIR").unwrap_or_else(|_| "./bindings".into());
        std::fs::create_dir_all(&dir).unwrap();
        let mut json = serde_json::to_string_pretty(&samples()).unwrap();
        json.push('\n');
        std::fs::write(std::path::Path::new(&dir).join("readout-samples.json"), json).unwrap();
    }
}
