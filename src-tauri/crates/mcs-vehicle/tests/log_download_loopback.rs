//! Log downloads against a fake vehicle on loopback (`log_fake`): the list, whole logs over a
//! clean and a lossy link, logs ending on a full packet, PX4's numbering, cancel, arming.

mod common;

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::log_download::LogDownload;
use mcs_vehicle::log_fake::{FakeLog, FakeLogs};
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};

const SYSID: u8 = 4;
const H: MavHeader = MavHeader {
    system_id: SYSID as u32,
    component_id: 1,
    sequence: 0,
};

/// One transfer at a time in the process: the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

struct Rig {
    hub: Hub,
    logs: Arc<Mutex<FakeLogs>>,
    armed: Arc<AtomicBool>,
    _turn: MutexGuard<'static, ()>,
}

/// A vehicle with `logs`; the log messages `lose(n, message)` picks never arrive (n counts from 1,
/// requests and answers alike).
fn start(logs: FakeLogs, lose: impl Fn(usize, &MavMessage) -> bool + Send + Sync + 'static) -> Rig {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let hub = Hub::new(|_| {});
    let conn = Arc::new(fake_vehicle(listen(&hub)));
    let (logs, armed) = (Arc::new(Mutex::new(logs)), Arc::new(AtomicBool::new(false)));
    {
        let (conn, armed) = (conn.clone(), armed.clone());
        std::thread::spawn(move || {
            loop {
                let mut base_mode = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
                base_mode.set(MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED, armed.load(Ordering::SeqCst));
                let hb = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 0,
                    mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode,
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                });
                if conn.send(&H, &hb).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    let count = AtomicUsize::new(0);
    let lost = Arc::new(move |m: &MavMessage| lose(count.fetch_add(1, Ordering::SeqCst) + 1, m));
    {
        let (conn, logs, lost) = (conn.clone(), logs.clone(), lost.clone());
        std::thread::spawn(move || {
            loop {
                let Ok((_, m)) = conn.recv() else { continue };
                let log = matches!(
                    m,
                    MavMessage::LOG_REQUEST_LIST(_) | MavMessage::LOG_REQUEST_DATA(_) | MavMessage::LOG_REQUEST_END(_)
                );
                if !log || lost(&m) {
                    continue;
                }
                // Held while sending, so the stream never overtakes the first packet.
                let mut logs = logs.lock().unwrap();
                for r in logs.handle(&m) {
                    if !lost(&r) {
                        let _ = conn.send(&H, &r);
                    }
                }
            }
        });
    }
    {
        let logs = logs.clone();
        std::thread::spawn(move || {
            loop {
                // A few packets at a time, so the loopback socket doesn't overflow.
                for _ in 0..16 {
                    let mut logs = logs.lock().unwrap();
                    let Some(m) = logs.send() else { break };
                    if !lost(&m) {
                        let _ = conn.send(&H, &m);
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
    }
    assert!(wait_for(Duration::from_secs(5), || hub.vehicle_target(SYSID).is_ok()), "vehicle found");
    Rig { hub, logs, armed, _turn }
}

impl Rig {
    fn open<'a>(&'a self, cancel: &'a AtomicBool) -> Result<LogDownload<'a>, String> {
        LogDownload::new(&self.hub, self.hub.link_id(), SYSID, cancel)
    }

    /// The `index`-th oldest log.
    fn fetch(&self, index: usize) -> Vec<u8> {
        let cancel = AtomicBool::new(false);
        let mut d = self.open(&cancel).unwrap();
        let list = d.list().unwrap();
        let log = list[list.len() - 1 - index];
        let mut out = Cursor::new(Vec::new());
        let last = Mutex::new((0, 0));
        let n = d.download(&log, &mut out, &|done, total| *last.lock().unwrap() = (done, total)).unwrap();
        assert_eq!(*last.lock().unwrap(), (n, n), "progress ends at the whole log");
        out.into_inner()
    }
}

fn bytes(n: usize) -> Vec<u8> {
    (0..n as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

fn fake(sizes: &[usize]) -> FakeLogs {
    FakeLogs::new(
        sizes
            .iter()
            .enumerate()
            .map(|(i, n)| FakeLog {
                data: bytes(*n),
                time_utc: if i == 0 { 0 } else { 1_796_738_602 },
            })
            .collect(),
    )
}

#[test]
fn lists_and_downloads_whole_logs() {
    // The second ends on a full packet, so only another request tells that it ends there.
    let rig = start(fake(&[100_003, 90 * 500, 17, 0]), |_, _| false);
    let cancel = AtomicBool::new(false);
    let list = rig.open(&cancel).unwrap().list().unwrap();
    assert_eq!(
        list.iter().map(|l| (l.id, l.size)).collect::<Vec<_>>(),
        [(4, 0), (3, 17), (2, 45_000), (1, 100_003)],
        "latest first"
    );
    assert_eq!((list[0].time_utc, list[3].time_utc), (Some(1_796_738_602), None));
    for (i, n) in [100_003, 45_000, 17, 0].into_iter().enumerate() {
        assert!(rig.fetch(i) == bytes(n), "log {}", i + 1);
    }
}

#[test]
fn lost_packets_are_asked_for_again() {
    // One in seven both ways, and a stretch of 100 lost together.
    let rig = start(fake(&[300_000]), |n, _| n % 7 == 0 || (1000..1100).contains(&n));
    assert!(rig.fetch(0) == bytes(300_000));
}

#[test]
fn gaps_are_asked_for_together_when_requests_are_slow() {
    // One packet in 40 lost (some 80 gaps), each request 50 ms: one by one would take 4 s.
    let mut logs = fake(&[300_000]);
    logs.request_delay = Duration::from_millis(50);
    let rig = start(logs, |n, m| matches!(m, MavMessage::LOG_DATA(_)) && n % 40 == 0);
    assert!(rig.fetch(0) == bytes(300_000));
    let requests = rig.logs.lock().unwrap().requests;
    assert!(requests < 40, "{requests} requests for some 80 gaps");
}

#[test]
fn a_lost_list_entry_is_asked_for_again() {
    let seen = AtomicUsize::new(0);
    let rig = start(fake(&[10, 20, 30, 40]), move |_, m| {
        matches!(m, MavMessage::LOG_ENTRY(e) if e.id == 2) && seen.fetch_add(1, Ordering::SeqCst) == 0
    });
    let cancel = AtomicBool::new(false);
    assert_eq!(rig.open(&cancel).unwrap().list().unwrap().len(), 4);
}

#[test]
fn a_lost_end_is_found() {
    let hidden = AtomicUsize::new(0);
    // The last packet (not full) is lost the first two times.
    let rig = start(fake(&[50_010]), move |_, m| {
        matches!(m, MavMessage::LOG_DATA(d) if d.count < 90) && hidden.fetch_add(1, Ordering::SeqCst) < 2
    });
    assert!(rig.fetch(0) == bytes(50_010));
}

#[test]
fn a_log_that_ends_before_its_listed_size_fails() {
    // The vehicle lists 1000 bytes more than it can read: never saved as a whole log.
    let mut logs = fake(&[20_000]);
    logs.listed_extra = 1000;
    let rig = start(logs, |_, _| false);
    let cancel = AtomicBool::new(false);
    let mut d = rig.open(&cancel).unwrap();
    let log = d.list().unwrap()[0];
    assert_eq!(log.size, 21_000);
    let err = d.download(&log, &mut Cursor::new(Vec::new()), &|_, _| ()).unwrap_err();
    assert!(err.contains("20000 of 21000"), "{err}");
}

#[test]
fn px4_numbers_from_0_and_is_silent_past_the_end() {
    let mut logs = fake(&[9_000, 12_345]);
    logs.px4 = true;
    let rig = start(logs, |_, _| false);
    assert!(rig.fetch(0) == bytes(9_000));
    assert!(rig.fetch(1) == bytes(12_345));
}

#[test]
fn no_logs_is_an_empty_list() {
    let rig = start(fake(&[]), |_, _| false);
    let cancel = AtomicBool::new(false);
    assert_eq!(rig.open(&cancel).unwrap().list(), Ok(Vec::new()));
}

#[test]
fn cancel_and_arming_stop_it_and_the_vehicle() {
    let rig = start(fake(&[50_000_000]), |_, _| false);
    for arm in [false, true] {
        let cancel = AtomicBool::new(false);
        let mut d = rig.open(&cancel).unwrap();
        let log = d.list().unwrap()[0];
        let stop = |done: u64, _: u64| {
            if done > 10_000 {
                let flag: &AtomicBool = if arm { &rig.armed } else { &cancel };
                flag.store(true, Ordering::SeqCst);
            }
        };
        let err = d.download(&log, &mut Cursor::new(Vec::new()), &stop).unwrap_err();
        assert!(err.contains(if arm { "armed" } else { "cancelled" }), "{err}");
        assert!(rig.open(&cancel).is_err_and(|e| e.contains("another")), "one at a time");
        drop(d);
        assert!(
            wait_for(Duration::from_secs(2), || !rig.logs.lock().unwrap().busy()),
            "the vehicle stopped sending"
        );
    }
    let cancel = AtomicBool::new(false);
    assert!(rig.open(&cancel).is_err_and(|e| e.contains("armed")), "refused while armed");
}
