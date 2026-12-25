use super::*;
use crate::params::unpack_pck;

fn wp(command: u16, at: (f64, f64), p: [f64; 2]) -> MissionItem {
    MissionItem {
        command,
        frame: 3,
        param1: p[0],
        param2: p[1],
        param3: 0.0,
        param4: 0.0,
        x: at.0,
        y: at.1,
        z: 100.0,
        autocontinue: true,
    }
}

const A: (f64, f64) = (HOME.0 + 0.0045, HOME.1);
const B: (f64, f64) = (HOME.0 + 0.0045, HOME.1 + 0.006);

/// Two waypoints some 500 m north and east, and back to the first, `times`.
fn circuit(times: f64) -> Vec<MissionItem> {
    vec![wp(16, A, [0.0; 2]), wp(16, B, [0.0; 2]), wp(177, (0.0, 0.0), [1.0, times])]
}

fn flying(times: f64) -> (Plane, Params) {
    let (mut plane, params) = (Plane::new(HOME, 0.0), Params::default());
    plane.fly(circuit(times), &params);
    (plane, params)
}

fn until(p: &mut Plane, params: &Params, seconds: u32, done: impl Fn(&Plane) -> bool) -> bool {
    (0..seconds * 10).any(|_| {
        p.step(0.1, params);
        done(p)
    })
}

fn meters(p: &Plane, to: (f64, f64)) -> f64 {
    ((p.at.0 - to.0) * 111_320.0).hypot((p.at.1 - to.1) * 111_320.0 * to.0.to_radians().cos())
}

#[test]
fn it_flies_its_mission_and_jumps() {
    let (mut p, params) = flying(2.0);
    assert!(until(&mut p, &params, 120, |p| p.current == 2));
    assert!(meters(&p, A) < 60.0);
    assert!(until(&mut p, &params, 120, |p| p.current == 1), "B, and back");
    assert!((p.alt - HOME.2 - 100.0).abs() < 10.0);
    // After two jumps it is over, and it circles home.
    assert!(until(&mut p, &params, 900, |p| p.mode == mode::RTL));
    until(&mut p, &params, 180, |_| false);
    assert!(meters(&p, (HOME.0, HOME.1)) < 150.0);
}

#[test]
fn it_disarms_in_the_air_only_by_force() {
    let (mut p, params) = flying(-1.0);
    assert!(!p.arm(false, false) && p.armed);
    assert!(p.arm(false, true) && !p.armed);
    assert!(until(&mut p, &params, 300, |p| p.on_ground), "it glides down");
}

#[test]
fn it_goes_home_on_a_low_battery() {
    let (mut p, params) = flying(-1.0);
    assert!(until(&mut p, &params, 3600, |p| p.mode == mode::RTL));
    assert!(p.charge() < 20.0 && p.said.iter().any(|s| s.1.starts_with("Battery 1 is low")));
}

#[test]
fn it_takes_off_where_it_is_started() {
    let mut d = Demo::new(Instant::now());
    let start = Start {
        lat: HOME.0 - 0.002,
        lon: HOME.1,
        alt: 200.0,
        heading: 90.0,
        speedup: 1.0,
        wipe: false,
    };
    d.restart(start);
    let (p, params) = (&mut d.plane, &d.params);
    assert!(p.on_ground && !p.armed && p.alt == 200.0 && !p.mission.is_empty());
    p.set_mode(mode::AUTO);
    assert!(!until(p, params, 10, |p| !p.on_ground), "disarmed it stays");
    p.arm(true, false);
    assert!(until(p, params, 60, |p| !p.on_ground));
    d.restart(Start { wipe: true, ..start });
    assert!(d.plane.mission.is_empty() && d.fence.is_empty());
    assert_eq!(d.params.get("WP_RADIUS"), 90.0);
}

#[test]
fn its_parameters_are_read_as_arduplanes() {
    let params = Params::default();
    let set = unpack_pck(&params.packed()).unwrap();
    assert_eq!(set.params.len(), params.len());
    let cruise = set.params.iter().find(|p| p.name == "AIRSPEED_CRUISE").unwrap();
    assert_eq!((cruise.value, cruise.default), (18.0, Some(22.0)));
    let mut described = DOCS.split("name=\"ArduPlane:").skip(1).filter_map(|rest| rest.split('"').next()).peekable();
    assert!(described.peek().is_some() && described.all(|n| params.index(n).is_some()));
}

/// Over a link, with the hub at the other end.
#[test]
fn mcs_flies_it() {
    use crate::hub::Hub;
    use crate::link::LinkConfig;
    use crate::{mission, params};
    use std::time::Duration;

    let hub = Hub::new(|_| {});
    hub.connect(LinkConfig::Demo).unwrap();
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let now = || hub.vehicle_snapshot(SYSID);
    wait("telemetry", &|| {
        now().is_some_and(|v| v.armed && v.has_position && v.firmware_version.is_some())
    });
    assert_eq!(params::download(&hub, SYSID, None, &|_, _| {}).unwrap().params.len(), 191);
    let read = mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap();
    // 1e-7° at best.
    let places = |l: &[MissionItem]| l.iter().map(|i| (i.command, e7(i.x), e7(i.y), i.z)).collect::<Vec<_>>();
    assert_eq!(places(&read.items), places(&list(MISSION)));
    let rally = Mission {
        home: None,
        items: vec![wp(5100, A, [0.0; 2])],
    };
    mission::upload(&hub, SYSID, MissionKind::Rally, &rally, &|_, _| {}).unwrap();
    assert_eq!(mission::download(&hub, SYSID, MissionKind::Rally, &|_, _| {}).unwrap().items.len(), 1);
    mission::fly_to(&hub, SYSID, A.0, A.1, 150.0, 3).unwrap();
    mission::change_altitude(&hub, SYSID, 120.0, 3).unwrap();
    assert_eq!(now().unwrap().mode_num, mode::GUIDED);
    hub.disconnect();
}
