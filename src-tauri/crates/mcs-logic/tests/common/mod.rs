//! Shared helpers for the loopback integration tests.
//!
//! Every socket here is bound to 127.0.0.1, never 0.0.0.0, so running the tests doesn't trigger
//! Windows Firewall prompts. Each rebuild produces a new test exe, which Windows would otherwise
//! ask about again.
#![allow(dead_code)]

use std::net::UdpSocket;
use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::MavMessage;
use mcs_vehicle::mavlink::{Connectable, Connection, MavConnection, UdpConfig, UdpMode};

/// A free local UDP port (bind to :0, read it back, release it). Another test running in
/// parallel can take it before it is used: to listen on it, use `listen`.
pub fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Connect the hub to a free loopback port and return the port. Tries another port when the one
/// picked was taken meanwhile (tests run in parallel, and each binds sockets of its own).
pub fn listen(hub: &Hub) -> u16 {
    let mut last = String::new();
    for _ in 0..20 {
        let port = free_port();
        match hub.connect(gcs_config(port)) {
            Ok(()) => return port,
            Err(e) => last = e,
        }
    }
    panic!("listen on loopback: {last}");
}

/// The hub's side: listen on 127.0.0.1 only.
pub fn gcs_config(port: u16) -> LinkConfig {
    LinkConfig::UdpIn { port, local_only: true }
}

/// The fake vehicle's side: a loopback UDP socket sending to the GCS port. Read it with [`recv`].
pub fn fake_vehicle(gcs_port: u16) -> Connection<MavMessage> {
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.connect(("127.0.0.1", gcs_port)).unwrap();
    UdpConfig::from_socket(sock, UdpMode::Udpout).unwrap().connect::<MavMessage>().unwrap()
}

/// The next message a fake vehicle received, if any; None after a short wait otherwise, so the
/// caller can check whether to stop. Polls without blocking instead of a read timeout: on
/// Windows a datagram that arrives as a timed-out receive is cancelled can be lost (seen on a
/// loaded CI runner: a command the hub sent never reached the vehicle).
pub fn recv(v: &Connection<MavMessage>) -> Option<MavMessage> {
    match v.try_recv() {
        Ok((_, m)) => Some(m),
        Err(_) => {
            std::thread::sleep(Duration::from_millis(2));
            None
        }
    }
}

pub fn wait_for(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}
