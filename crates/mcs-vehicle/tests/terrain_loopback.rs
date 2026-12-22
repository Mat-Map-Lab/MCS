//! The hub answers a fake ArduPlane's terrain requests over loopback UDP: one TERRAIN_DATA per
//! requested block, heights from the terrain source; areas it can't answer are reported (status
//! and a message), and the vehicle's TERRAIN_REPORT reaches its state.

use std::sync::{Arc, Mutex};
use std::time::Duration;

mod common;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::hub::{Hub, HubEvent};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavModeFlag};
use mcs_vehicle::terrain::{GroundHeight, TerrainArea, TerrainGap, block_heights};

/// Flat 200 m ground south of 41.82°, no data (offline) north of it.
fn ground(lat: f64, _lon: f64) -> GroundHeight {
    if lat < 41.82 { GroundHeight::Height(200.0) } else { GroundHeight::Unavailable { area: "N41W088".into(), gap: TerrainGap::Offline } }
}

#[test]
fn hub_answers_terrain_requests() {
    let events: Arc<Mutex<Vec<HubEvent>>> = Arc::default();
    let ev = events.clone();
    let hub = Hub::new(move |e| ev.lock().unwrap().push(e));
    hub.set_terrain_source(Some(Arc::new(ground)));
    let port = listen(&hub);
    let vehicle = Arc::new(fake_vehicle(port));
    let h = MavHeader { system_id: 3, component_id: 1, sequence: 0 };

    let data: Arc<Mutex<Vec<apm::TERRAIN_DATA_DATA>>> = Arc::default();
    {
        let (vehicle, data) = (vehicle.clone(), data.clone());
        std::thread::spawn(move || {
            loop {
                if let Ok((_, MavMessage::TERRAIN_DATA(d))) = vehicle.recv() {
                    data.lock().unwrap().push(d);
                }
            }
        });
    }
    let heartbeat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
        system_status: apm::MavState::MAV_STATE_STANDBY,
        mavlink_version: 3,
        ..Default::default()
    });
    assert!(wait_for(Duration::from_secs(3), || {
        vehicle.send(&h, &heartbeat).unwrap();
        hub.vehicle_ids().contains(&3)
    }));

    // A grid at 41.80, -87.62: block 0 is answerable; block 48 (2.4 km north) is past 41.82.
    let (lat, lon, spacing) = (418_000_000, -876_200_000, 100);
    let request = MavMessage::TERRAIN_REQUEST(apm::TERRAIN_REQUEST_DATA { mask: 1 | 1 << 9 | 1 << 48, lat, lon, grid_spacing: spacing });
    vehicle.send(&h, &request).unwrap();
    assert!(wait_for(Duration::from_secs(3), || data.lock().unwrap().len() >= 2), "no terrain data sent");
    // Asked again (as ArduPilot does every 2 s): block 48 still can't be answered.
    vehicle.send(&h, &request).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    {
        let mut data = data.lock().unwrap();
        data.sort_by_key(|d| d.gridbit);
        data.dedup_by_key(|d| d.gridbit);
        assert_eq!(data.iter().map(|d| d.gridbit).collect::<Vec<_>>(), [0, 9]);
        for d in data.iter() {
            assert_eq!((d.lat, d.lon, d.grid_spacing), (lat, lon, spacing));
            assert_eq!(d.data, [200; 16]);
        }
    }
    assert_eq!(block_heights(&ground, lat, lon, spacing, 48), Err(TerrainArea { name: "N41W088".into(), gap: TerrainGap::Offline }));

    // The vehicle's report reaches its state; MCS's side says what it couldn't send.
    vehicle
        .send(&h, &MavMessage::TERRAIN_REPORT(apm::TERRAIN_REPORT_DATA {
            lat,
            lon,
            terrain_height: 200.0,
            current_height: 35.5,
            spacing: 100,
            pending: 54,
            loaded: 2,
        }))
        .unwrap();
    assert!(wait_for(Duration::from_secs(2), || hub.vehicle_snapshot(3).and_then(|v| v.terrain).is_some_and(|t| t.pending == 54)));
    let v = hub.vehicle_snapshot(3).unwrap();
    let t = v.terrain.unwrap();
    assert_eq!((t.terrain_height, t.current_height, t.loaded), (Some(200.0), Some(35.5), 2));
    assert_eq!(v.readouts.get("heightAboveTerrain"), Some(&mcs_vehicle::readouts::ReadoutValue::Number(35.5)));
    let supply = v.terrain_supply.unwrap();
    assert!(supply.requested);
    assert!(supply.blocks_sent >= 2);
    assert_eq!(supply.areas, [TerrainArea { name: "N41W088".into(), gap: TerrainGap::Offline }]);

    // One message for the area, however often the vehicle asks.
    let messages: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            HubEvent::GcsMessage(m) => Some(m.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("N41W088"), "{}", messages[0]);

    // Disconnecting forgets it all.
    hub.disconnect();
    assert!(hub.vehicle_snapshot(3).is_none());
}

/// A folder of the test's own, removed when it ends (after the hubs, declared after it).
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A telemetry log played back: the recorded vehicle's terrain requests are not answered, and
/// nothing is looked up (or downloaded) for them.
#[test]
fn a_log_played_back_asks_for_no_terrain() {
    let scratch = Scratch(std::env::temp_dir().join(format!("mcs-terrain-playback-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&scratch.0);
    let dir = scratch.0.clone();
    let hub = Hub::new(|_| {});
    hub.set_log_dir(Some(dir.clone()));
    let port = listen(&hub);
    let vehicle = fake_vehicle(port);
    let h = MavHeader { system_id: 3, component_id: 1, sequence: 0 };
    let heartbeat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
        system_status: apm::MavState::MAV_STATE_STANDBY,
        mavlink_version: 3,
        ..Default::default()
    });
    assert!(wait_for(Duration::from_secs(3), || {
        vehicle.send(&h, &heartbeat).unwrap();
        hub.vehicle_ids().contains(&3)
    }));
    let request = MavMessage::TERRAIN_REQUEST(apm::TERRAIN_REQUEST_DATA { mask: 1, lat: 418_000_000, lon: -876_200_000, grid_spacing: 100 });
    vehicle.send(&h, &request).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    vehicle.send(&h, &heartbeat).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    hub.disconnect();

    fn find_log(dir: &std::path::Path) -> Option<std::path::PathBuf> {
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(found) = find_log(&p) {
                    return Some(found);
                }
            } else if p.extension().is_some_and(|x| x == "tlog") {
                return Some(p);
            }
        }
        None
    }
    let log = find_log(&dir).expect("the session's log");

    let asked = Arc::new(Mutex::new(0u32));
    let player = Hub::new(|_| {});
    let counter = asked.clone();
    player.set_terrain_source(Some(Arc::new(move |lat, lon| {
        *counter.lock().unwrap() += 1;
        ground(lat, lon)
    })));
    player.connect(mcs_vehicle::link::LinkConfig::Tlog { path: log.display().to_string() }).unwrap();
    assert!(wait_for(Duration::from_secs(5), || player.vehicle_ids().contains(&3)), "the recorded vehicle never appeared");
    // Long enough for the recorded request to have played.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(*asked.lock().unwrap(), 0);
    assert!(player.vehicle_snapshot(3).is_some_and(|v| v.terrain_supply.is_none()));
    player.disconnect();
}
