//! Reconnecting by itself after a serial link drops: an autopilot on USB that reboots takes its
//! COM port away for a few seconds.
//!
//! A thread of its own ([`start`]) looks twice a second: the link that dropped is closed at once
//! (Windows can't give the port back while a handle to it is open), its port is opened again when
//! Windows lists it, and after [`Timing::give_up`] the user is told to press CONNECT. It stops as
//! soon as the user disconnects or connects to anything.
//!
//! Only the same port name counts: Windows keeps a board's COM number per USB device, and its
//! bootloader (which shows up first, for some seconds) usually has a number of its own, left alone.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::hub::Hub;
use crate::link::{self, LinkConfig};

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How often to look.
    pub poll: Duration,
    /// How long the port may stay away.
    pub give_up: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(500),
            give_up: Duration::from_secs(60),
        }
    }
}

/// The link being waited for.
#[derive(Debug, Clone)]
pub(crate) struct Lost {
    pub config: LinkConfig,
    pub since: Instant,
    /// The last time its port was there but didn't open, or dropped again at once.
    pub tried: Option<Instant>,
}

/// How long to leave a port alone that is there but didn't open.
pub(crate) const RETRY: Duration = Duration::from_secs(2);

/// The hub's part: whether to reconnect, and what is being waited for.
#[derive(Default)]
pub(crate) struct Reconnect {
    enabled: AtomicBool,
    lost: Mutex<Option<Lost>>,
    /// What was waited for when the link was last opened again. Opening isn't being back: until
    /// something is heard on it, another drop goes on with the same wait.
    reopened: Mutex<Option<Lost>>,
    /// Stands in for a port that takes long to open.
    #[cfg(test)]
    before_open: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl Reconnect {
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn before_open(&self) {
        if let Some(f) = self.before_open.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            f();
        }
    }

    /// A link dropped by itself: is it one to wait for? `heard`: a vehicle (or any component)
    /// was heard on it.
    pub fn link_lost(&self, config: &LinkConfig, heard: bool) -> bool {
        let earlier = self.reopened.lock().unwrap_or_else(PoisonError::into_inner).take().filter(|_| !heard);
        let wait = self.enabled() && comes_back(config);
        if wait {
            let now = Instant::now();
            let (since, tried) = earlier.map_or((now, None), |l| (l.since, Some(now)));
            self.put_back(Lost {
                config: config.clone(),
                since,
                tried,
            });
        }
        wait
    }

    /// The link waited for is about to be opened again.
    pub fn reopening(&self) {
        let lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner).take();
        *self.reopened.lock().unwrap_or_else(PoisonError::into_inner) = lost;
    }

    pub fn put_back(&self, lost: Lost) {
        *self.lost.lock().unwrap_or_else(PoisonError::into_inner) = Some(lost);
    }

    pub fn waiting(&self) -> Option<Lost> {
        self.lost.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Stop waiting; what was waited for.
    pub fn take(&self) -> Option<Lost> {
        *self.reopened.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.lost.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Serial links only (the unit tests stand in for one with a TCP server that goes away).
pub(crate) fn comes_back(config: &LinkConfig) -> bool {
    matches!(config, LinkConfig::Serial { .. }) || (cfg!(test) && matches!(config, LinkConfig::TcpOut { .. }))
}

/// Whether Windows lists the link's serial port now (true for other links).
pub(crate) fn port_present(config: &LinkConfig) -> bool {
    match config {
        LinkConfig::Serial { port, .. } => link::list_serial_ports().iter().any(|p| p.name.eq_ignore_ascii_case(port)),
        _ => true,
    }
}

/// Start the thread that reconnects (it ends with the hub). Off until [`Hub::set_auto_reconnect`].
pub fn start(hub: &Arc<Hub>, timing: Timing) {
    let hub = Arc::downgrade(hub);
    let spawned = std::thread::Builder::new().name("reconnect".into()).spawn(move || {
        let mut seen = 0;
        loop {
            std::thread::sleep(timing.poll);
            let Some(hub) = hub.upgrade() else { return };
            if catch_unwind(AssertUnwindSafe(|| hub.reconnect_tick(timing.give_up, &mut seen))).is_err() {
                log::error!("panic while reconnecting; continuing");
            }
        }
    });
    if let Err(e) = spawned {
        log::error!("automatic reconnect is off: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::{HubEvent, LinkStatus};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{Receiver, channel};

    const WAIT: Duration = Duration::from_secs(10);

    fn setup(give_up: Duration) -> (Arc<Hub>, Receiver<LinkStatus>) {
        let (hub, rx) = setup_without_thread();
        start(
            &hub,
            Timing {
                poll: Duration::from_millis(20),
                give_up,
            },
        );
        (hub, rx)
    }

    /// Reconnect on, its thread not started: a test calls `reconnect_tick` itself.
    fn setup_without_thread() -> (Arc<Hub>, Receiver<LinkStatus>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let hub = Arc::new(Hub::new(move |e| {
            if let HubEvent::Link(l) = e {
                let _ = tx.lock().unwrap().send(l);
            }
        }));
        hub.set_auto_reconnect(true);
        (hub, rx)
    }

    /// A board on "port" `l`: connects the hub to it.
    fn plug_in(hub: &Hub) -> (TcpListener, TcpStream, LinkConfig) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = LinkConfig::TcpOut {
            host: "127.0.0.1".into(),
            port: l.local_addr().unwrap().port(),
        };
        hub.connect(config.clone()).unwrap();
        let board = l.accept().unwrap().0;
        (l, board, config)
    }

    #[test]
    fn a_link_that_drops_is_opened_again_and_stays_open() {
        let (hub, rx) = setup(WAIT);
        let (port, board, _) = plug_in(&hub);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);

        drop(board); // it reboots
        let lost = rx.recv_timeout(WAIT).unwrap();
        assert!(!lost.connected && lost.reconnecting && lost.error.is_some());

        let _board = port.accept().unwrap().0;
        let back = rx.recv_timeout(WAIT).unwrap();
        assert!(back.connected && !back.reconnecting && back.link != lost.link);
        assert!(hub.is_connected());
        // It dropped once: nothing more happens.
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn disconnecting_stops_the_wait() {
        let (hub, rx) = setup(WAIT);
        let (port, board, _) = plug_in(&hub);
        drop((port, board));
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        hub.disconnect();
        let end = rx.recv_timeout(WAIT).unwrap();
        assert!(!end.connected && !end.reconnecting && end.error.is_none());
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(!hub.link_status().reconnecting);
    }

    /// A log that can't be read changes nothing: the wait for a link that dropped goes on.
    #[test]
    fn a_log_that_cant_be_read_leaves_the_wait_alone() {
        // No reconnect thread: it could open the port again before the checks below.
        let (hub, rx) = setup_without_thread();
        let (port, board, _) = plug_in(&hub);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        drop(board);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        let missing = std::env::temp_dir().join("mcs-no-such-log.tlog");
        assert!(
            hub.connect(LinkConfig::Tlog {
                path: missing.to_string_lossy().into()
            })
            .is_err()
        );
        assert!(hub.link_status().reconnecting);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "nothing reported");
        hub.reconnect_tick(WAIT, &mut 0);
        // Checked before `accept`, which would wait forever if the tick gave up.
        let back = rx.recv_timeout(WAIT).unwrap();
        assert!(back.connected && !back.reconnecting);
        let _board = port.accept().unwrap().0;
    }

    /// A log never replaces a vehicle link, open or waited for; with none, it plays from the moment
    /// asked, paused there.
    #[test]
    fn a_log_plays_only_where_no_vehicle_is_connected() {
        use crate::tlog::encode;
        use mavlink::MavHeader;
        use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
        let dir = std::env::temp_dir().join(format!("mcs-play-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("flight.tlog");
        let h = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let hb = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA::default());
        std::fs::write(
            &path,
            (0..10u64)
                .flat_map(|i| encode(1_765_000_000_000_000 + i * 1_000_000, &h, &hb))
                .collect::<Vec<u8>>(),
        )
        .unwrap();

        let (hub, rx) = setup_without_thread();
        let (port, board, _) = plug_in(&hub);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert_eq!(hub.play_log(&path, 3.0, true).unwrap_err(), crate::hub::NO_LOG_OVER_A_VEHICLE);
        assert!(hub.is_connected() && hub.playback().is_none(), "the vehicle link stays");
        drop(board);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        assert!(hub.play_log(&path, 3.0, true).is_err(), "nor while it is waited for");
        assert!(hub.link_status().reconnecting);

        hub.disconnect();
        drop(port);
        hub.play_log(&path, 3.0, false).unwrap();
        let p = hub.playback().unwrap().status();
        assert!(!p.playing);
        std::thread::sleep(Duration::from_millis(200)); // the player takes the seek
        assert!((hub.playback().unwrap().status().position - 3.0).abs() < 0.01);
        // Only loaded: not played until Play, and then also while paused.
        let player = hub.playback().unwrap();
        assert!(!player.started());
        player.set_playing(true);
        player.set_playing(false);
        assert!(player.started());
        // A log replaces a log.
        hub.play_log(&path, 5.0, false).unwrap();
        assert!(!hub.playback().unwrap().started());
        hub.play_log(&path, 5.0, true).unwrap();
        assert!(hub.playback().unwrap().started());
        hub.disconnect();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stopping_the_wait_leaves_a_link_that_is_back_alone() {
        let (hub, rx) = setup(WAIT);
        let (_port, _board, _) = plug_in(&hub);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        hub.stop_reconnecting();
        assert!(hub.is_connected());
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn a_port_back_too_late_isnt_opened() {
        let (hub, rx) = setup(Duration::ZERO);
        let (_port, board, _) = plug_in(&hub); // the port stays: it could be opened
        drop(board);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        assert!(rx.recv_timeout(WAIT).unwrap().error.unwrap().contains("CONNECT"));
        assert!(!hub.is_connected());
    }

    /// A port that opens but fails again and again doesn't start the wait over.
    #[test]
    fn a_link_that_keeps_dropping_unheard_is_given_up() {
        let (hub, rx) = setup(Duration::from_millis(300));
        let (port, board, _) = plug_in(&hub);
        drop(board);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        drop(port.accept().unwrap().0);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        let end = rx.recv_timeout(WAIT).unwrap();
        assert!(!end.connected && !end.reconnecting && end.error.unwrap().contains("CONNECT"));
    }

    #[test]
    fn a_link_heard_since_it_was_back_is_waited_for_anew() {
        let r = Reconnect::default();
        r.set_enabled(true);
        let serial = LinkConfig::Serial {
            port: "COM9".into(),
            baud: 115_200,
        };
        assert!(r.link_lost(&serial, true));
        let first = r.waiting().unwrap();
        std::thread::sleep(Duration::from_millis(5));
        r.reopening();
        assert!(r.waiting().is_none());
        assert!(r.link_lost(&serial, false));
        let again = r.waiting().unwrap();
        assert!(again.since == first.since && again.tried.is_some(), "the same wait, after a pause");
        r.reopening();
        assert!(r.link_lost(&serial, true));
        let new = r.waiting().unwrap();
        assert!(new.since > first.since && new.tried.is_none());
    }

    /// The reader may fail before `connect` has announced the link.
    #[test]
    fn a_link_that_fails_as_it_opens_is_never_left_connected() {
        for _ in 0..20 {
            let (hub, rx) = setup(WAIT);
            hub.set_auto_reconnect(false);
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let board = std::thread::spawn(move || drop(l.accept()));
            hub.connect(LinkConfig::TcpOut {
                host: "127.0.0.1".into(),
                port,
            })
            .unwrap();
            board.join().unwrap();
            assert!(rx.recv_timeout(WAIT).unwrap().connected);
            assert!(!rx.recv_timeout(WAIT).unwrap().connected);
            assert!(!hub.link_status().connected);
        }
    }

    #[test]
    fn it_gives_up_after_a_while() {
        let (hub, rx) = setup(Duration::from_millis(100));
        let (port, board, _) = plug_in(&hub);
        drop((port, board));
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        let end = rx.recv_timeout(WAIT).unwrap();
        assert!(!end.connected && !end.reconnecting);
        assert!(end.error.unwrap().contains("CONNECT"));
    }

    #[test]
    fn switched_off_or_on_another_kind_of_link_nothing_is_waited_for() {
        let r = Reconnect::default();
        let serial = LinkConfig::Serial {
            port: "COM9".into(),
            baud: 115_200,
        };
        assert!(!r.link_lost(&serial, true));
        r.set_enabled(true);
        assert!(!r.link_lost(&LinkConfig::UdpIn { port: 1, local_only: true }, true));
        assert!(!r.link_lost(&LinkConfig::Tlog { path: "x.tlog".into() }, true));
        assert!(r.waiting().is_none());
        assert!(r.link_lost(&serial, true));
        assert!(r.waiting().is_some());
    }

    /// `f` on a thread of its own: None if it is still running after [`WAIT`].
    fn in_time<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(f()));
        rx.recv_timeout(WAIT).ok()
    }

    /// A driver that holds a write (a board on USB that restarts) holds up neither the window,
    /// which looks at the link every frame, nor a disconnect; what it held never counts as sent.
    #[test]
    fn a_write_that_never_ends_holds_up_no_one() {
        use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
        use std::sync::atomic::AtomicU32;
        let (hub, rx) = setup_without_thread();
        let (_port, _board, _) = plug_in(&hub); // it reads nothing
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        let sent = Arc::new(AtomicU32::new(0));
        let (h, n) = (hub.clone(), sent.clone());
        let sender = std::thread::spawn(move || {
            while h.send(&MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA::default())).is_ok() {
                n.fetch_add(1, Ordering::Relaxed);
            }
        });
        let deadline = Instant::now() + WAIT;
        let mut last = (u32::MAX, Instant::now());
        while last.1.elapsed() < Duration::from_millis(500) {
            assert!(Instant::now() < deadline, "the write never blocked");
            let now = sent.load(Ordering::Relaxed);
            if now != last.0 {
                last = (now, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let h = hub.clone();
        assert_eq!(in_time(move || (h.is_connected(), h.playback().is_some())), Some((true, false)));
        let h = hub.clone();
        assert!(in_time(move || h.disconnect()).is_some(), "disconnect waits for the write");
        assert!(!sender.is_finished(), "the write was still held");
        let end = rx.recv_timeout(WAIT).unwrap();
        assert!(!end.connected && end.error.is_none());
        assert!(!hub.is_connected());

        // The next link is its own: the thread left behind reports and sends nothing on it.
        let (_port2, _board2, _) = plug_in(&hub);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        drop(_board); // the driver lets go
        let deadline = Instant::now() + WAIT;
        while !sender.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            if sent.load(Ordering::Relaxed) > last.0 + 10 {
                break; // it goes on with the new link, as any sender may
            }
        }
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "nothing about the old link");
        assert!(hub.is_connected());
    }

    /// A link that dropped, whose port takes until `go` is sent to open; `opening` hears of it.
    fn slow_to_open() -> (
        Arc<Hub>,
        Receiver<LinkStatus>,
        TcpListener,
        LinkConfig,
        std::sync::mpsc::Sender<()>,
        std::thread::JoinHandle<()>,
    ) {
        let (hub, rx) = setup_without_thread();
        let (port, board, config) = plug_in(&hub);
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        drop(board);
        assert!(rx.recv_timeout(WAIT).unwrap().reconnecting);
        let ((go, wait), (tx, opening)) = (channel::<()>(), channel());
        *hub.reconnect.before_open.lock().unwrap() = Some(Box::new(move || {
            tx.send(()).unwrap();
            let _ = wait.recv_timeout(WAIT * 2);
        }));
        let h = hub.clone();
        let tick = std::thread::spawn(move || h.reconnect_tick(WAIT * 10, &mut 0));
        opening.recv_timeout(WAIT).unwrap();
        (hub, rx, port, config, go, tick)
    }

    #[test]
    fn stopping_while_the_port_is_opening_ends_it_at_once() {
        let (hub, rx, _port, _, go, tick) = slow_to_open();
        let h = hub.clone();
        assert!(in_time(move || h.stop_reconnecting()).is_some(), "it waits for the port");
        let end = rx.recv_timeout(WAIT).unwrap();
        assert!(!end.connected && !end.reconnecting && end.error.is_none());
        go.send(()).unwrap();
        tick.join().unwrap();
        assert!(!hub.is_connected(), "opened, but no longer wanted");
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn a_connect_waits_for_the_port_being_opened_and_wins() {
        let (hub, rx, _port, config, go, tick) = slow_to_open();
        hub.disconnect();
        assert!(!rx.recv_timeout(WAIT).unwrap().reconnecting);
        let h = hub.clone();
        let connect = std::thread::spawn(move || h.connect(config));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "the port isn't free yet");
        go.send(()).unwrap();
        tick.join().unwrap();
        connect.join().unwrap().unwrap();
        assert!(rx.recv_timeout(WAIT).unwrap().connected);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "one link, opened once");
    }
}
