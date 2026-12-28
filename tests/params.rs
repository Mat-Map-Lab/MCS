//! The parameter store against a fake vehicle on this PC (127.0.0.1).

#[path = "../examples/param_vehicle.rs"]
mod fake;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::Context;
use fake::{FEW, Fake, parse};
use mcs::messages::Inbox;
use mcs::params::{Component, Params, View};
use mcs_vehicle::hub::{Hub, LinkComponent, Snapshot};
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::vehicle::VehicleState;

fn connect(armed: bool, slow: bool) -> (Arc<Hub>, Params) {
    // Docs only from an empty folder and never from the network.
    let docs = std::env::temp_dir().join("mcs-native-no-docs");
    // SAFETY: set to the same value by every test, before any thread reads it.
    unsafe { std::env::set_var("MCS_PARAM_DOCS_DIR", docs) };
    mcs_net::config::set_state(mcs_net::config::NetworkState::Off).unwrap();
    let hub = Arc::new(Hub::new(|_| {}));
    join(&hub, 7, armed, slow);
    let params = Params::new(hub.clone(), Inbox::default(), &Context::default());
    (hub, params)
}

/// A new link, with vehicle `sysid` on it.
fn join(hub: &Hub, sysid: u8, armed: bool, slow: bool) {
    let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    hub.connect(LinkConfig::UdpIn { port, local_only: true }).unwrap();
    std::thread::spawn(move || {
        fake::run(Fake {
            target: format!("127.0.0.1:{port}"),
            sysid,
            copter: false,
            params: parse(FEW),
            armed,
            slow,
        });
    });
}

/// For a test that reads a whole list. MCS runs one MAVFTP transfer at a time, and these tests are
/// one program: during another's, a list would come over the parameter protocol instead.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Drive the store as the window does until `done`.
fn until(hub: &Hub, p: &Params, pull: bool, done: impl Fn(&View) -> bool) -> View {
    let start = Instant::now();
    loop {
        p.follow(&hub.snapshot(), hub.vehicle_ids().first().copied(), pull);
        let v = p.view();
        if done(&v) {
            return v;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "waited too long: error {:?}, loading {:?}, {} read by {:?}",
            v.error,
            v.loading,
            v.list.params.len(),
            v.list.source
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn read_on_connect_and_written_values_confirmed() {
    let _one = one_at_a_time();
    let (hub, p) = connect(false, false);
    let v = until(&hub, &p, true, View::editable);
    assert_eq!(v.list.params.len(), parse(FEW).len());
    assert_eq!((v.list.source.as_str(), v.param("BATT_CAPACITY").unwrap().default), ("MAVFTP", Some(3300.0)));

    // Quick changes: only the newest counts in the end, and it is shown meanwhile.
    p.write("RTL_ALTITUDE", 50.0);
    p.write("RTL_ALTITUDE", 60.0);
    p.write("RTL_ALTITUDE", 70.5);
    assert_eq!(p.view().value("RTL_ALTITUDE"), Some(70.5));
    until(&hub, &p, true, |v| {
        v.get("RTL_ALTITUDE") == Some(70.5) && v.being_written("RTL_ALTITUDE").is_none()
    });

    // The vehicle keeps its own value: said, and shown.
    let e = p.write_now("RTL_RADIUS", 2000.0).unwrap_err();
    assert!(e.contains("kept RTL_RADIUS = 0"), "{e}");

    p.set_pending("BATT_MONITOR", 3.0);
    p.set_pending("FENCE_ENABLE", 1.0);
    p.set_pending("FENCE_ENABLE", 0.0);
    assert_eq!(p.view().pending.len(), 1, "back to the vehicle's value: no edit");
    p.ask_write_pending();
    until(&hub, &p, true, |v| {
        v.pending.is_empty() && v.writing.is_none() && v.get("BATT_MONITOR") == Some(3.0)
    });
    assert!(p.view().reboot_needed().iter().any(|n| n == "BATT_MONITOR"), "with no docs to say so");

    hub.disconnect();
    let v = until(&hub, &p, true, |v| !v.connected());
    assert!(!v.editable() && !v.from_link() && v.get("BATT_MONITOR") == Some(3.0), "shown, never written");
    assert!(p.write_now("BATT_MONITOR", 4.0).is_err());
}

#[test]
fn never_read_unasked() {
    let (hub, p) = connect(false, false);
    until(&hub, &p, false, View::connected);
    p.ask_for(&["BATT_MONITOR", "NOT_THERE", "FENCE_OPTIONS"]);
    let v = until(&hub, &p, false, |v| v.get("FENCE_OPTIONS") == Some(1.0));
    assert!(v.list.params.is_empty() && v.get("BATT_MONITOR") == Some(4.0) && v.get("NOT_THERE").is_none());
    let start = Instant::now();
    let v = until(&hub, &p, false, |_| start.elapsed() > Duration::from_secs(4));
    assert!(v.list.params.is_empty() && v.loading.is_none());
}

#[test]
fn armed_waits_and_reading_can_be_stopped() {
    let _one = one_at_a_time();
    let (hub, p) = connect(true, true);
    let v = until(&hub, &p, true, |v| v.waiting_for_disarm == Some(7));
    assert!(v.loading.is_none());
    hub.arm(7, false, false).unwrap();
    until(&hub, &p, true, |v| v.loading.is_some_and(|l| l.0 > 2));
    p.cancel_reading();
    let v = until(&hub, &p, true, |v| v.loading.is_none());
    assert_eq!(v.error.as_deref(), Some("Reading cancelled"));
    assert!(v.list.params.is_empty() && v.waiting_for_disarm.is_none());
}

/// A read left behind when its link closed holds up no read on the next one, and says nothing.
#[test]
fn the_next_vehicle_is_read_after_a_disconnect_during_a_read() {
    let _one = one_at_a_time();
    let (hub, p) = connect(false, true);
    until(&hub, &p, true, |v| v.loading.is_some_and(|l| l.0 > 2));
    hub.disconnect();
    join(&hub, 9, false, false);
    let v = until(&hub, &p, true, |v| v.editable() || v.error.is_some());
    assert_eq!(v.list.of.map(|c| c.sysid), Some(9), "{:?}", v.error);
    assert_eq!(v.list.params.len(), parse(FEW).len());
    let start = Instant::now();
    let v = until(&hub, &p, true, |_| start.elapsed() > Duration::from_secs(1));
    assert!(
        v.error.is_none() && v.loading.is_none() && v.list.of.map(|c| c.sysid) == Some(9),
        "{:?}",
        v.error
    );
}

/// The vehicle list's rules (#45): what is picked stays while its vehicle is shown; a radio with a system
/// id of its own stays whichever vehicle is; what left the link doesn't.
#[test]
fn a_picked_component_follows_the_vehicle_shown() {
    let part = |sysid, compid, name: &str, autopilot| LinkComponent {
        sysid,
        compid,
        name: name.into(),
        autopilot,
    };
    let on_link = |more: &[LinkComponent]| Snapshot {
        version: 1,
        link: 1,
        vehicles: vec![VehicleState::new(1, 1), VehicleState::new(2, 1)],
        components: [&[part(1, 1, "FIXED_WING", true), part(2, 1, "QUADROTOR", true)], more].concat(),
        playback_ms: None,
    };
    let (adsb, radio) = (part(1, 156, "ADSB", false), part(51, 68, "TELEMETRY_RADIO", false));
    let all = on_link(&[adsb, radio]);
    let p = Params::new(Arc::new(Hub::new(|_| {})), Inbox::default(), &Context::default());
    let pick = |sysid, compid| p.pick(Some((Component { sysid, compid }, String::new())));
    let picked = |s: &Snapshot, shown| {
        p.follow(s, Some(shown), false);
        p.view().picked.map(|(c, _)| (c.sysid, c.compid))
    };
    assert_eq!(picked(&all, 2), None);
    // Of the other vehicle, which is shown with it.
    pick(1, 156);
    assert_eq!((picked(&all, 1), picked(&all, 1)), (Some((1, 156)), Some((1, 156))));
    assert!(p.view().can_read());
    assert_eq!(picked(&all, 2), None, "another vehicle clicked on the map: its autopilot");
    pick(51, 68);
    assert_eq!((picked(&all, 2), picked(&all, 1)), (Some((51, 68)), Some((51, 68))));
    assert_eq!(picked(&on_link(&[]), 1), None, "it left the link");
}
