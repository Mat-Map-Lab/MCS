//! A mirror that redirects to a host the policy doesn't allow: refused, and nothing is sent there
//! (RFC #148). Its own test binary: the policy is the whole process's.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use mcs_net::{NetError, Policy, Refusal, Service};

#[test]
fn a_mirror_cant_redirect_past_the_policy() {
    // A proxy set for the shell (ALL_PROXY…) would take the request instead of the mirror here.
    for v in ["ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy"] {
        // SAFETY: the only test in this binary, before it starts any thread.
        unsafe { std::env::remove_var(v) };
    }
    // The mirror (on this PC, an allowed mirror host): answers every request with a redirect.
    let mirror = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = mirror.local_addr().unwrap().port();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    std::thread::spawn(move || {
        for s in mirror.incoming() {
            let mut s = s.unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            while r.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                line.clear();
            }
            counter.fetch_add(1, Ordering::SeqCst);
            let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: https://tile.openstreetmap.org/1/0/0.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    mcs_net::config::set_policy(Policy {
        mirror_hosts: vec!["127.0.0.1".into()],
        mirrors: [(Service::OpenStreetMap, format!("http://127.0.0.1:{port}/osm"))].into(),
        ..Default::default()
    });

    // The service's own host is not a mirror host: the redirect back to it is refused.
    let r = mcs_net::get(Service::OpenStreetMap, "https://tile.openstreetmap.org/1/0/0.png").bytes();
    assert!(matches!(r, Err(NetError::Refused(Refusal::RedirectedElsewhere))), "{r:?}");
    // One request, to the mirror; none after the redirect.
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
