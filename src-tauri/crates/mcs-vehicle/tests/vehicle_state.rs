//! Tests of the vehicle state's public telemetry interface, without a live link.
use mcs_vehicle::mavlink::MavHeader;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{
    self as apm, MavAutopilot, MavMessage, MavSysStatusSensor, MavType,
};
use mcs_vehicle::vehicle::{AirspeedSource, TECS_SYNAIRSPEED, VehicleState};

#[test]
fn synthetic_airspeed_uses_horizontal_wind_climb_and_air_density() {
    let h = MavHeader::default();
    let mut v = VehicleState::new(1, 1);
    v.update(&h, &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
        lat: 418594300,
        lon: -876086870,
        alt: 3000000,
        vx: 1200,
        vy: 900,
        vz: -1200,
        ..Default::default()
    }));
    // Wind from the west moves east; the relative NED velocity is (12, 1, -12).
    // TAS is 17 m/s, and at 3 km ISA density brings EAS down to about 14.65 m/s.
    v.update(&h, &MavMessage::WIND(apm::WIND_DATA { direction: 270.0, speed: 8.0, speed_z: 4.0 }));
    v.connected = true;
    v.show_flight_path(true);
    let synthetic = v.synthetic_airspeed.expect("fresh velocity and wind");
    assert!((synthetic - 14.65).abs() < 0.02, "EAS: {synthetic}");
    v.connected = false;
    v.show_flight_path(true);
    assert_eq!(v.synthetic_airspeed, None, "disconnect invalidates the estimate");
}

#[test]
fn synthetic_tecs_speed_expires_only_when_it_depends_on_local_velocity() {
    let h = MavHeader::default();
    let mut v = VehicleState::new(1, 1);
    v.update(&h, &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: MavType::MAV_TYPE_FIXED_WING,
        autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        ..Default::default()
    }));
    v.apply_param(TECS_SYNAIRSPEED, 1.0);
    assert_eq!(v.airspeed_source, None, "parameter arrived before sensor status");
    v.update(&h, &MavMessage::VFR_HUD(apm::VFR_HUD_DATA { airspeed: 31.0, ..Default::default() }));
    v.update(&h, &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
        vx: 2000,
        ..Default::default()
    }));
    v.update(&h, &MavMessage::WIND(apm::WIND_DATA { direction: 0.0, speed: 5.0, speed_z: 0.0 }));
    let sensor = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
    let status = |health| MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
        onboard_control_sensors_present: sensor,
        onboard_control_sensors_health: health,
        ..Default::default()
    });

    v.connected = true;
    v.update(&h, &status(sensor)); // Sensor is healthy and reporting, but disabled.
    v.show_flight_path(true);
    assert_eq!(v.tecs_airspeed, Some(25.0));
    v.show_flight_path(false);
    assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
    assert_eq!(v.synthetic_airspeed, None);
    assert_eq!(v.tecs_airspeed, None, "the raw sensor must not replace the expired estimate");

    v.update(&h, &status(MavSysStatusSensor::empty())); // VFR_HUD now reports the AP estimate.
    v.show_flight_path(false);
    assert_eq!(v.tecs_airspeed, Some(31.0), "reported estimate does not depend on local velocity");
}
