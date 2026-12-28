//! The ground station's own MAVLink system id (SETTINGS > General > Connection): 255 by default,
//! changed on an open link straight away, 0 refused. Its own test binary: the id is one per
//! process, and the other tests expect 255.

use std::sync::{Arc, Mutex};
use std::time::Duration;

mod common;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::{DEFAULT_GCS_SYSID, gcs_sysid, set_gcs_sysid};
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};

#[test]
fn heartbeats_carry_the_chosen_system_id() {
    assert_eq!(gcs_sysid(), DEFAULT_GCS_SYSID);
    assert_eq!(DEFAULT_GCS_SYSID, 255);
    assert!(set_gcs_sysid(0).is_err());
    assert_eq!(gcs_sysid(), 255, "a refused id changes nothing");

    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));

    // Vehicle side: the system ids of the GCS heartbeats it hears.
    let heard: Arc<Mutex<Vec<u32>>> = Arc::default();
    {
        let (vehicle, heard) = (vehicle.clone(), heard.clone());
        std::thread::spawn(move || {
            loop {
                if let Ok((h, MavMessage::HEARTBEAT(hb))) = vehicle.recv()
                    && hb.mavtype == apm::MavType::MAV_TYPE_GCS
                {
                    heard.lock().unwrap().push(h.system_id);
                }
            }
        });
    }
    // The hub listens (UDP in): it answers once the vehicle has spoken.
    let h = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    let beat = || {
        let _ = vehicle.send(
            &h,
            &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                system_status: apm::MavState::MAV_STATE_STANDBY,
                mavlink_version: 3,
                ..Default::default()
            }),
        );
    };
    let heard_from = |id: u32| {
        wait_for(Duration::from_secs(5), || {
            beat();
            heard.lock().unwrap().contains(&id)
        })
    };

    assert!(heard_from(255), "default heartbeats come from 255");
    set_gcs_sysid(42).unwrap();
    heard.lock().unwrap().clear();
    assert!(heard_from(42), "the open link switches to the new id");
    // Once one came from 42, every later one does (a beat from 255 may still have been in flight
    // when the id changed, so only the ones after the first from 42 count).
    heard.lock().unwrap().clear();
    assert!(wait_for(Duration::from_secs(5), || heard.lock().unwrap().len() >= 2));
    assert!(heard.lock().unwrap().iter().all(|&id| id == 42), "{:?}", heard.lock().unwrap());
    hub.disconnect();
}
