//! When the gate stops asking a server: after it refused requests (429, or a radar service's 403)
//! for as long as its `Retry-After` says, and after a network failure for a short pause. Each
//! service's servers are left alone separately: one being down says nothing about the others.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{Refusal, Service};

/// How long a server that refused requests is left alone when it doesn't say (`Retry-After`): a
/// service that blocks heavy users must not be kept busy (NOAA blocks the whole address).
pub const REFUSED_BACKOFF: Duration = Duration::from_secs(5 * 60);
/// The longest `Retry-After` obeyed (a wrong date must not stop a service for days).
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
/// After a network failure, a server isn't asked again for this long (instead of every request
/// stalling on a timeout). Going online again ends it ([`clear_no_connection`]).
pub const NO_CONNECTION_PAUSE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Backoffs {
    /// (service, key) -> refused until.
    refused: HashMap<(Service, String), Instant>,
    /// (service, host[:port]) -> paused until.
    paused: HashMap<(Service, String), Instant>,
    last_failure: Option<Instant>,
    last_answer: Option<Instant>,
}

static STATE: Mutex<Option<Backoffs>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Backoffs) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Backoffs::default))
}

fn left(until: Option<&Instant>) -> Option<Duration> {
    until.and_then(|u| u.checked_duration_since(Instant::now())).filter(|d| !d.is_zero())
}

/// Would a request now be held back? `key`: its refusal key, `authority`: its server.
pub(crate) fn check(service: Service, key: &str, authority: &str) -> Result<(), Refusal> {
    with(|b| {
        if let Some(left) = left(b.refused.get(&(service, key.to_string()))) {
            return Err(Refusal::RefusedByServer { left });
        }
        if let Some(left) = left(b.paused.get(&(service, authority.to_string()))) {
            return Err(Refusal::NoConnection { left });
        }
        Ok(())
    })
}

/// Did this HTTP status mean "stop asking"? 429 from anyone; 403 only from the services that block
/// that way (S3-style user servers answer 403 for a tile that isn't there).
pub(crate) fn is_refusal(service: Service, status: u16) -> bool {
    status == 429 || (status == 403 && service.info().refuses_with_403)
}

/// The server refused requests: leave `key` alone for `retry_after` (or [`REFUSED_BACKOFF`]).
pub(crate) fn note_refused(service: Service, key: &str, status: u16, retry_after: Option<Duration>) {
    let wait = retry_after.unwrap_or(REFUSED_BACKOFF).clamp(Duration::from_secs(1), MAX_RETRY_AFTER);
    let first = with(|b| {
        let now = Instant::now();
        let was = b.refused.insert((service, key.to_string()), now + wait);
        // Requests already under way are refused too: log the first.
        was.is_none_or(|u| u <= now)
    });
    if first {
        let how_long = if wait.as_secs() >= 120 {
            format!("{} minutes", wait.as_secs() / 60)
        } else {
            format!("{} s", wait.as_secs())
        };
        log::warn!("{} refused requests (HTTP {status}): not asking it again for {how_long}", service.info().label);
    }
}

pub(crate) fn note_network_failure(service: Service, authority: &str) {
    // A camera out of range says nothing about the internet, and its panel waits a few seconds
    // between tries by itself: half a minute without video would be too long.
    if service == Service::VideoStreams {
        return;
    }
    with(|b| {
        let now = Instant::now();
        b.paused.insert((service, authority.to_string()), now + NO_CONNECTION_PAUSE);
        b.last_failure = Some(now);
    });
}

/// The server answered (any status): the network works.
pub(crate) fn note_answer(service: Service, authority: &str) {
    with(|b| {
        b.paused.remove(&(service, authority.to_string()));
        b.last_answer = Some(Instant::now());
    });
}

/// How much longer `key` of `service` is left alone after refusing requests (None: it isn't).
pub fn refused_for(service: Service, key: &str) -> Option<Duration> {
    with(|b| left(b.refused.get(&(service, key.to_string()))))
}

/// End the pauses after a network failure of these services (the user went online again: try now).
pub fn clear_no_connection(services: &[Service]) {
    with(|b| b.paused.retain(|(s, _), _| !services.contains(s)));
}

/// The last request that reached the network failed, and no server has answered since, within
/// the pause: "No connection" (not the same as offline by choice).
pub fn no_connection() -> bool {
    with(|b| match (b.last_failure, b.last_answer) {
        (Some(f), a) => a.is_none_or(|a| a < f) && f.elapsed() < NO_CONNECTION_PAUSE,
        (None, _) => false,
    })
}

/// A `Retry-After` value: seconds, or an HTTP date (`Sun, 06 Nov 1994 08:49:37 GMT`).
pub fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let v = value.trim();
    if let Ok(s) = v.parse::<u64>() {
        return Some(Duration::from_secs(s));
    }
    let date = parse_http_date(v)?;
    let now = now.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(Duration::from_secs(date.saturating_sub(now).max(0) as u64))
}

/// Seconds since 1970 of an IMF-fixdate (`Sun, 06 Nov 1994 08:49:37 GMT`), the form servers send.
fn parse_http_date(v: &str) -> Option<i64> {
    let mut it = v.split_whitespace();
    let _weekday = it.next()?;
    let day: i64 = it.next()?.parse().ok()?;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month_name = it.next()?;
    let month = MONTHS.iter().position(|m| *m == month_name)? as i64 + 1;
    let year: i64 = it.next()?.parse().ok()?;
    let mut hms = it.next()?.split(':').map(|p| p.parse::<i64>().ok());
    let (h, m, s) = (hms.next()??, hms.next()??, hms.next()??);
    if it.next()? != "GMT" || !(1..=31).contains(&day) || h > 23 || m > 59 || s > 60 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + h * 3600 + m * 60 + s)
}

/// Days since 1970-01-01 of a calendar date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_retry_after() {
        let now = UNIX_EPOCH + Duration::from_secs(784_111_717); // Sun, 06 Nov 1994 08:48:37 GMT
        assert_eq!(parse_retry_after("120", now), Some(Duration::from_secs(120)));
        assert_eq!(parse_retry_after("Sun, 06 Nov 1994 08:49:37 GMT", now), Some(Duration::from_secs(60)));
        // A date already past: ask again now.
        assert_eq!(parse_retry_after("Sun, 06 Nov 1994 08:00:00 GMT", now), Some(Duration::ZERO));
        assert_eq!(parse_retry_after("soon", now), None);
        assert_eq!(parse_retry_after("Sun, 06 Nov 1994 08:49:37 PST", now), None);
    }

    #[test]
    fn which_answers_are_refusals() {
        assert!(is_refusal(Service::NoaaRadar, 403) && is_refusal(Service::IemRadar, 403));
        assert!(is_refusal(Service::UserTileServers, 429) && !is_refusal(Service::UserTileServers, 403));
        assert!(!is_refusal(Service::NoaaRadar, 404) && !is_refusal(Service::NoaaRadar, 500));
    }

    #[test]
    fn a_refusal_holds_its_key_only() {
        note_refused(Service::UserTileServers, "backoff-test-a", 429, Some(Duration::from_secs(90)));
        let left = refused_for(Service::UserTileServers, "backoff-test-a").unwrap();
        assert!(left > Duration::from_secs(80) && left <= Duration::from_secs(90), "{left:?}");
        assert!(matches!(
            check(Service::UserTileServers, "backoff-test-a", "x"),
            Err(Refusal::RefusedByServer { .. })
        ));
        assert_eq!(refused_for(Service::UserTileServers, "backoff-test-b"), None);
        assert_eq!(refused_for(Service::NoaaRadar, "backoff-test-a"), None);
    }

    #[test]
    fn a_network_failure_pauses_that_server_until_it_answers_or_the_user_goes_online() {
        note_network_failure(Service::ParamDocs, "pause-test:1");
        assert!(matches!(check(Service::ParamDocs, "k", "pause-test:1"), Err(Refusal::NoConnection { .. })));
        assert!(check(Service::ParamDocs, "k", "pause-test:2").is_ok());
        note_answer(Service::ParamDocs, "pause-test:1");
        assert!(check(Service::ParamDocs, "k", "pause-test:1").is_ok());
        note_network_failure(Service::ParamDocs, "pause-test:1");
        clear_no_connection(&[Service::Sitl]);
        assert!(check(Service::ParamDocs, "k", "pause-test:1").is_err());
        clear_no_connection(&[Service::ParamDocs]);
        assert!(check(Service::ParamDocs, "k", "pause-test:1").is_ok());
    }
}
