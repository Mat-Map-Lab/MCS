//! The editor's made-up plane (src/panels/hud/hudDemo.ts): every element has something to show
//! without a vehicle.

use mcs_vehicle::readouts::ReadoutValue;
use mcs_vehicle::terrain::TerrainReport;
use mcs_vehicle::vehicle::{AirspeedSource, EkfStatus, FlightPath, RadioStatus, VehicleClass, VehicleState, Vibration};

pub fn vehicle() -> VehicleState {
    let mut v = VehicleState::new(1, 1);
    v.vehicle_class = VehicleClass::Plane;
    v.mode_name = "AUTO".into();
    v.connected = true;
    (v.roll, v.pitch, v.yaw, v.heading) = (12.0, 4.0, 35.0, 35.0);
    v.has_position = true;
    (v.alt_msl, v.alt_rel) = (301.0, 120.0);
    (v.groundspeed, v.airspeed, v.climb) = (21.4, 22.8, 1.2);
    (v.airspeed_source, v.airspeed_sensor_fitted) = (Some(AirspeedSource::Sensor), true);
    (v.synthetic_airspeed, v.tecs_airspeed) = (Some(22.4), Some(22.8));
    v.flight_path = Some(FlightPath { course: 39.0, angle: 3.2 });
    (v.wp_dist, v.current_wp) = (420.0, 3);
    // Though it is disarmed, so the target bars can be seen.
    (v.target_alt_rel, v.target_airspeed) = (Some(128.0), Some(25.0));
    (v.gps_fix, v.gps_sats) = (3, 14);
    (v.battery_voltage, v.battery_current, v.battery_remaining) = (12.42, 8.3, 72);
    v.link_quality = 96.0;
    v.prearm_ok = Some(false);
    v.ekf = Some(EkfStatus {
        velocity: 0.12,
        pos_horiz: 0.2,
        pos_vert: 0.15,
        compass: 0.3,
        ..Default::default()
    });
    v.vibration = Some(Vibration {
        x: 9.0,
        y: 12.0,
        z: 18.0,
        ..Default::default()
    });
    v.radio = Some(RadioStatus {
        rssi: 180,
        remrssi: 171,
        ..Default::default()
    });
    v.aoa = Some(4.5);
    // Flat ground at home's height.
    v.terrain = Some(TerrainReport {
        terrain_height: Some(181.0),
        current_height: Some(120.0),
        spacing: 100,
        pending: 0,
        loaded: 56,
        stale: false,
    });
    let numbers = [
        ("altRel", 120.0),
        ("altMsl", 301.0),
        ("terrainHeight", 181.0),
        ("heightAboveTerrain", 120.0),
        ("groundspeed", 21.4),
        ("airspeed", 22.8),
        ("syntheticAirspeed", 22.4),
        ("climb", 1.2),
        ("windSpeed", 4.2),
        ("windDir", 250.0),
        ("wpDist", 420.0),
        ("distHome", 850.0),
        ("yaw", 35.0),
        ("heading", 35.0),
        ("roll", 12.0),
        ("aoa", 4.5),
        ("ssa", 0.5),
        ("pitch", 4.0),
        ("throttle", 55.0),
        ("currentWp", 3.0),
        ("navBearing", 40.0),
        ("targetBearing", 40.0),
        ("xtrackError", 0.0),
        ("altError", 8.0),
        ("aspdError", 2.2),
        ("batteryVoltage", 12.42),
        ("batteryCurrent", 8.3),
        ("batteryRemaining", 72.0),
        ("gpsSats", 14.0),
        ("gpsHdop", 0.8),
        ("lat", 41.859_43),
        ("lon", -87.608_687),
        ("linkQuality", 96.0),
        ("packetsLost", 4.0),
        ("sysid", 1.0),
        ("terrainPending", 0.0),
        ("terrainLoaded", 56.0),
    ];
    for (id, n) in numbers {
        v.readouts.insert(id.into(), ReadoutValue::Number(n));
    }
    for (id, text) in [("airspeedSource", "AIR"), ("gpsFix", "3D"), ("modeName", "AUTO")] {
        v.readouts.insert(id.into(), ReadoutValue::Text(text.into()));
    }
    v
}
