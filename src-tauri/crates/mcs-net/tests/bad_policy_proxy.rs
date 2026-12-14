//! A proxy in the policy that can't be used refuses every request: nothing is sent, not even
//! directly (RFC #148). Its own test binary: the policy is the whole process's.

use std::net::TcpListener;

use mcs_net::{NetError, Policy, Refusal, Service};

#[test]
fn nothing_is_sent_without_the_policy_proxy() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let url = format!("http://{}/x", l.local_addr().unwrap());
    mcs_net::config::set_policy(Policy { proxy: Some("ftp://proxy.corp:3128".into()), ..Default::default() });

    assert_eq!(mcs_net::check(Service::ParamDocs, &url), Err(Refusal::BadProxy));
    assert!(matches!(mcs_net::get(Service::ParamDocs, &url).text(), Err(NetError::Refused(Refusal::BadProxy))));
    assert!(matches!(mcs_net::exists(Service::ParamDocs, &url), Err(NetError::Refused(Refusal::BadProxy))));
    // The address was never connected to.
    assert_eq!(l.accept().map(drop).unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}
