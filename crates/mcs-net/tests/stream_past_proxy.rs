//! A stream (an NTRIP caster) can't go through a proxy, so with one set by the administrator's
//! policy it isn't opened at all: going around the proxy is what the policy forbids. Its own test
//! binary: the policy is the whole process's.

use std::net::TcpListener;

use mcs_net::{NetError, Policy, Refusal, Service};

#[test]
fn no_stream_goes_around_the_policy_proxy() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let url = format!("http://{}/MOUNT", l.local_addr().unwrap());
    mcs_net::config::set_policy(Policy {
        proxy: Some("http://proxy.corp:3128".into()),
        ..Default::default()
    });

    let e = mcs_net::connect_tcp(Service::NtripCasters, &url).unwrap_err();
    assert_eq!(e, NetError::Refused(Refusal::StreamPastProxy));
    assert_eq!(e.to_string(), "this stream can't go through the proxy your organization set");
    // The address was never connected to.
    assert_eq!(l.accept().map(drop).unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}
