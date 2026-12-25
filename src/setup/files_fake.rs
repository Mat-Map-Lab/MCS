//! A fake vehicle for the tests of the file and log pages: MAVLink FTP and onboard logs over
//! 127.0.0.1 (the crates' `ftp_fake`, `log_fake`).

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mcs_vehicle::ftp_fake::FakeFtp;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::log_fake::FakeLogs;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{Connectable, MavConnection, MavHeader, UdpConfig, UdpMode};

use super::files_work::Target;

const SYSID: u8 = 4;
const PORTS: std::ops::RangeInclusive<u16> = 14780..=14784;

/// One fake at a time: a few ports, and one transfer at a time in the process anyway.
static TURN: Mutex<()> = Mutex::new(());

pub struct Rig {
    pub hub: Arc<Hub>,
    pub fs: Arc<Mutex<FakeFtp>>,
    pub armed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.hub.disconnect();
    }
}

impl Rig {
    pub fn start(fs: FakeFtp) -> Self {
        Self::with_logs(fs, FakeLogs::new(Vec::new()))
    }

    pub fn with_logs(fs: FakeFtp, logs: FakeLogs) -> Self {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let hub = Arc::new(Hub::new(|_| {}));
        let listen = |port: &u16| hub.connect(LinkConfig::UdpIn { port: *port, local_only: true }).is_ok();
        let port = PORTS.into_iter().find(listen).expect("a free port of this agent's");
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.connect(("127.0.0.1", port)).unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        let conn = UdpConfig::from_socket(sock, UdpMode::Udpout).unwrap().connect::<MavMessage>().unwrap();
        let rig = Self {
            hub,
            fs: Arc::new(Mutex::new(fs)),
            armed: Arc::default(),
            stop: Arc::default(),
            _turn: turn,
        };
        let (fs, armed, stop) = (rig.fs.clone(), rig.armed.clone(), rig.stop.clone());
        std::thread::spawn(move || serve(&conn, &fs, logs, &armed, &stop));
        wait("the vehicle", || rig.hub.vehicle_target(SYSID).is_ok());
        rig
    }

    pub fn target(&self) -> Target {
        Target { sysid: SYSID, compid: 1 }
    }

    pub fn arm(&self, on: bool) {
        self.armed.store(on, Ordering::SeqCst);
        wait("armed", || self.hub.is_armed(SYSID) == on);
    }
}

fn serve(conn: &impl MavConnection<MavMessage>, fs: &Mutex<FakeFtp>, mut logs: FakeLogs, armed: &AtomicBool, stop: &AtomicBool) {
    let h = MavHeader {
        system_id: SYSID.into(),
        component_id: 1,
        sequence: 0,
    };
    let mut beat = None::<Instant>;
    while !stop.load(Ordering::SeqCst) {
        if beat.is_none_or(|b| b.elapsed() > Duration::from_millis(100)) {
            beat = Some(Instant::now());
            let mut base_mode = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
            base_mode.set(MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED, armed.load(Ordering::SeqCst));
            let _ = conn.send(
                &h,
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 0,
                    mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode,
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                }),
            );
        }
        // A few packets at a time, so the loopback socket doesn't overflow.
        for m in std::iter::from_fn(|| logs.send()).take(16) {
            let _ = conn.send(&h, &m);
        }
        let Ok((_, m)) = conn.recv() else { continue };
        if let MavMessage::FILE_TRANSFER_PROTOCOL(f) = &m {
            let replies = fs.lock().unwrap_or_else(PoisonError::into_inner).handle(&f.payload);
            for payload in replies {
                let reply = apm::FILE_TRANSFER_PROTOCOL_DATA {
                    target_network: 0,
                    target_system: 255,
                    target_component: 190,
                    payload,
                };
                let _ = conn.send(&h, &MavMessage::FILE_TRANSFER_PROTOCOL(reply));
            }
        } else {
            for r in logs.handle(&m) {
                let _ = conn.send(&h, &r);
            }
        }
    }
}

pub fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + i / 256) as u8).collect()
}
