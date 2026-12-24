//! Live parameter test against real ArduPlane SITL (downloads SITL on first run).
//! Ignored by default:  cargo test -p mcs-vehicle --test sitl_params_live -- --ignored --nocapture

use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::params;
use mcs_vehicle::sitl::{SITL_TCP_PORT, Sitl, SitlChannel, SitlOptions, SitlVehicle};

#[test]
#[ignore]
fn real_arduplane_parameters() {
    let sitl = Sitl::new(Sitl::default_root());
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: -35.363261,
        home_lon: 149.165230,
        home_alt: Some(584.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: String::new(),
    };
    sitl.start(&opts, &|_, _| None, &|_| {}).expect("start sitl");
    let hub = Hub::new(|_| {});
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(Instant::now() < deadline, "SITL never listened on 5760");
        std::thread::sleep(Duration::from_millis(500));
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.vehicle_target(1).map(|(_, fw)| fw) != Ok(Firmware::ArduPlane) {
        assert!(Instant::now() < deadline, "no ArduPlane heartbeat");
        std::thread::sleep(Duration::from_millis(200));
    }

    // MAVFTP download, with defaults.
    let t = Instant::now();
    let ftp = params::download(&hub, 1, None, &|_, _| {}).expect("download");
    println!(
        "{} parameters via {:?} in {:.1} s, defaults: {}",
        ftp.params.len(),
        ftp.via,
        t.elapsed().as_secs_f32(),
        ftp.has_defaults
    );
    assert_eq!(ftp.via, mcs_vehicle::params::ParamSource::Ftp);
    assert!(ftp.has_defaults);
    assert!(ftp.params.len() > 500);
    let non_default = ftp.params.iter().filter(|p| p.default.is_some_and(|d| d != p.value)).count();
    println!("{non_default} parameters differ from their defaults");

    // Classic protocol gives the same names.
    let t = Instant::now();
    let list = params::download_without_ftp(&hub, 1, None, &|_, _| {}).expect("list download");
    println!("{} parameters via {:?} in {:.1} s", list.params.len(), list.via, t.elapsed().as_secs_f32());
    let mut a: Vec<&str> = ftp.params.iter().map(|p| p.name.as_str()).collect();
    let mut b: Vec<&str> = list.params.iter().map(|p| p.name.as_str()).collect();
    a.sort();
    b.sort();
    assert_eq!(a, b, "same parameter names both ways");

    // Set a float and an integer parameter, confirm, and put them back.
    let mut tested = 0;
    for name in ["AIRSPEED_MAX", "ARSPD_FBW_MAX", "SCALING_SPEED", "TECS_CLMB_MAX"] {
        let Some(p) = ftp.params.iter().find(|p| p.name == name) else { continue };
        let new = if p.ptype == 9 { p.value + 1.5 } else { p.value + 1.0 };
        let got = params::set(&hub, hub.link_id(), 1, None, name, new, p.ptype).expect("set");
        println!("{name}: {} -> {got} (type {})", p.value, p.ptype);
        assert!((got - new).abs() < 1e-3, "{name} set to {new}, vehicle reports {got}");
        let back = params::set(&hub, hub.link_id(), 1, None, name, p.value, p.ptype).expect("restore");
        assert!((back - p.value).abs() < 1e-3);
        tested += 1;
    }
    assert!(tested >= 2, "expected to test at least an integer and a float parameter");
    sitl.stop();
}
