//! Which proxy a request goes through (RFC #148): the policy's, else the environment's
//! (`HTTPS_PROXY`, `ALL_PROXY`, … as before), else the Windows system proxy (Settings > Network &
//! internet > Proxy: a manual proxy with its exceptions, or a setup script / automatic detection,
//! resolved by WinHTTP). Without this, Mirrors only fails on many organizations' networks.
//! Answers are kept a few minutes per server (detection can take seconds).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

const FRESH: Duration = Duration::from_secs(5 * 60);

/// Where the proxy in use came from, for the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxySource {
    None,
    Policy,
    Environment,
    System,
}

static CACHE: Mutex<Option<HashMap<String, (Instant, Option<String>)>>> = Mutex::new(None);

/// The policy's proxy can't be used (not an http, https, socks4 or socks5 address): requests are
/// refused, never sent without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadPolicyProxy(pub String);

/// The proxy for `url` (`http://host:port`), and where it came from. `policy`: the policy's proxy.
/// `resolve`: may ask Windows, which can download a setup script (PAC) or look for one (WPAD);
/// false only reports an answer already known (for a page shown while offline).
pub fn proxy_for(url: &str, policy: Option<&str>, resolve: bool) -> Result<(Option<ureq::Proxy>, ProxySource), BadPolicyProxy> {
    if let Some(p) = policy {
        return match ureq::Proxy::new(p) {
            Ok(proxy) => Ok((Some(proxy), ProxySource::Policy)),
            Err(e) => Err(BadPolicyProxy(e.to_string())),
        };
    }
    Ok(proxy_without_policy(url, resolve))
}

fn proxy_without_policy(url: &str, resolve: bool) -> (Option<ureq::Proxy>, ProxySource) {
    if let Some(p) = ureq::Proxy::try_from_env() {
        return (Some(p), ProxySource::Environment);
    }
    let Some(host) = crate::host_of(url) else { return (None, ProxySource::None) };
    let https = url.trim_start().to_ascii_lowercase().starts_with("https:");
    let key = format!("{}{host}", if https { "s:" } else { ":" });
    {
        let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, p)) = guard.as_ref().and_then(|m| m.get(&key)) {
            if at.elapsed() < FRESH {
                return (
                    p.as_deref().and_then(|p| ureq::Proxy::new(p).ok()),
                    if p.is_some() { ProxySource::System } else { ProxySource::None },
                );
            }
        }
    }
    if !resolve {
        return (None, ProxySource::None);
    }
    let p = system_proxy(url, &host, https);
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, (Instant::now(), p.clone()));
    match p.and_then(|p| ureq::Proxy::new(&p).ok()) {
        Some(p) => (Some(p), ProxySource::System),
        None => (None, ProxySource::None),
    }
}

/// The proxy WinHTTP's list names for this scheme: `host:port`, or `http=h:p;https=h:p` (an
/// entry per scheme), separated by `;` or spaces. SOCKS entries are not used.
#[cfg(any(windows, test))]
pub(crate) fn pick_proxy(list: &str, https: bool) -> Option<String> {
    let want = if https { "https=" } else { "http=" };
    let entries: Vec<&str> = list.split([';', ' ', '\t']).map(str::trim).filter(|e| !e.is_empty()).collect();
    let chosen = entries
        .iter()
        .find_map(|e| {
            e.split_at_checked(want.len())
                .filter(|(scheme, _)| scheme.eq_ignore_ascii_case(want))
                .map(|(_, proxy)| proxy)
        })
        .or_else(|| entries.iter().find(|e| !e.contains('=')).copied())?;
    let chosen = chosen.trim();
    (!chosen.is_empty()).then(|| {
        if chosen.contains("://") {
            chosen.to_string()
        } else {
            format!("http://{chosen}")
        }
    })
}

/// Does the system proxy's exception list (`*.corp.com;10.*;<local>`) cover `host`?
#[cfg(any(windows, test))]
pub(crate) fn bypassed(list: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    list.split([';', ' ', ',', '\t'])
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .any(|e| {
            if e == "<local>" {
                return !host.contains('.') || host == "localhost";
            }
            glob(&e, &host)
        })
}

#[cfg(any(windows, test))]
fn glob(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => {
            let Some(text) = text.strip_prefix(head) else { return false };
            (0..=text.len()).filter_map(|i| text.get(i..)).any(|text| glob(rest, text))
        }
    }
}

#[cfg(windows)]
fn system_proxy(url: &str, host: &str, https: bool) -> Option<String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Networking::WinHttp::*;

    unsafe fn take(p: windows_sys::core::PWSTR) -> Option<String> {
        if p.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string WinHTTP allocated; freed here, once.
        unsafe {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            GlobalFree(p.cast());
            Some(s)
        }
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();

    // SAFETY: documented WinHTTP calls; every string they return is freed by `take`.
    unsafe {
        let mut ie = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        if WinHttpGetIEProxyConfigForCurrentUser(&mut ie) == 0 {
            return None;
        }
        let script = take(ie.lpszAutoConfigUrl);
        let manual = take(ie.lpszProxy);
        let bypass = take(ie.lpszProxyBypass);
        if ie.fAutoDetect != 0 || script.is_some() {
            let agent = wide("MCS");
            let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, std::ptr::null(), std::ptr::null(), 0);
            if !session.is_null() {
                let script_w = script.as_deref().map(wide);
                let mut opts = WINHTTP_AUTOPROXY_OPTIONS::default();
                if let Some(s) = &script_w {
                    opts.dwFlags = WINHTTP_AUTOPROXY_CONFIG_URL;
                    opts.lpszAutoConfigUrl = s.as_ptr();
                } else {
                    opts.dwFlags = WINHTTP_AUTOPROXY_AUTO_DETECT;
                    opts.dwAutoDetectFlags = WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A;
                }
                opts.fAutoLogonIfChallenged = 1;
                let url_w = wide(url);
                let mut info = WINHTTP_PROXY_INFO::default();
                let found = WinHttpGetProxyForUrl(session, url_w.as_ptr(), &mut opts, &mut info) != 0;
                WinHttpCloseHandle(session);
                if found {
                    let list = take(info.lpszProxy);
                    let _ = take(info.lpszProxyBypass);
                    // No list: the script says DIRECT.
                    return list.and_then(|l| pick_proxy(&l, https));
                }
            }
        }
        let manual = manual?;
        if bypass.as_deref().is_some_and(|b| bypassed(b, host)) {
            return None;
        }
        pick_proxy(&manual, https)
    }
}

#[cfg(not(windows))]
fn system_proxy(_url: &str, _host: &str, _https: bool) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_proxy_for_the_scheme() {
        assert_eq!(pick_proxy("proxy.corp:8080", true).as_deref(), Some("http://proxy.corp:8080"));
        assert_eq!(pick_proxy("http=p1:80;https=p2:443", true).as_deref(), Some("http://p2:443"));
        assert_eq!(pick_proxy("http=p1:80;https=p2:443", false).as_deref(), Some("http://p1:80"));
        assert_eq!(pick_proxy("socks=s:1080", true), None);
        assert_eq!(pick_proxy("", true), None);
    }

    #[test]
    fn reads_the_exception_list() {
        let list = "*.corp.com;10.*;<local>";
        assert!(bypassed(list, "maps.corp.com"));
        assert!(bypassed(list, "10.1.2.3"));
        assert!(bypassed(list, "intranet"));
        assert!(!bypassed(list, "tile.openstreetmap.org"));
        assert!(!bypassed(list, "corp.com.evil.example"));
    }

    #[test]
    fn the_policy_proxy_wins() {
        let (p, from) = proxy_for("https://tile.openstreetmap.org/", Some("http://proxy.corp:3128"), true).unwrap();
        assert!(p.is_some());
        assert_eq!(from, ProxySource::Policy);
    }

    #[test]
    fn a_policy_proxy_that_cant_be_used_is_an_error_not_a_direct_connection() {
        assert!(proxy_for("https://tile.openstreetmap.org/", Some("ftp://proxy.corp:3128"), true).is_err());
    }
}
