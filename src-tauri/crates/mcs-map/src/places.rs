//! Place search for the maps' "Jump to…" (right-click menu): a place name or address typed by
//! the user becomes positions, from OpenStreetMap's Nominatim service.
//!
//! Nominatim's usage policy (<https://operations.osmfoundation.org/policies/nominatim/>): an
//! honest User-Agent ([`USER_AGENT`]), at most one request a second, results cached, no searches
//! as the user types (the UI searches only when asked), and the "© OpenStreetMap contributors"
//! attribution shown with the results (the UI does). Off with the maps' Online box
//! ([`Places::set_online`]), like tile and terrain downloads.
use crate::tiles::USER_AGENT;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// OpenStreetMap's public Nominatim server.
pub const NOMINATIM_URL: &str = "https://nominatim.openstreetmap.org";

/// Nominatim allows one request a second.
const MIN_INTERVAL: Duration = Duration::from_secs(1);
/// Results asked for in one search.
const LIMIT: usize = 8;
/// Searches remembered (the cache is emptied when it is full).
const CACHE_SIZE: usize = 64;

/// A place found by a search.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// The service's full name for it ("Chicago, Cook County, Illinois, United States").
    pub name: String,
    /// Degrees.
    pub lat: f64,
    /// Degrees.
    pub lon: f64,
    /// The area it covers: south, west, north, east (degrees); None when it is a point.
    pub bounds: Option<[f64; 4]>,
}

/// One result as Nominatim sends it (`format=jsonv2`: numbers as strings).
#[derive(Deserialize)]
struct Raw {
    display_name: String,
    lat: String,
    lon: String,
    /// South, north, west, east.
    #[serde(default)]
    boundingbox: Option<[String; 4]>,
}

/// Nominatim's answer to a search; results it can't read are left out.
fn parse_results(body: &str) -> Result<Vec<Place>, String> {
    let raw: Vec<Raw> = serde_json::from_str(body).map_err(|e| format!("The place search answered something MCS can't read ({e})"))?;
    Ok(raw
        .into_iter()
        .filter_map(|r| {
            let (lat, lon) = (r.lat.parse::<f64>().ok()?, r.lon.parse::<f64>().ok()?);
            if !lat.is_finite() || !lon.is_finite() || lat.abs() > 90.0 || lon.abs() > 180.0 {
                return None;
            }
            let bounds = r.boundingbox.and_then(|b| {
                let v: Vec<f64> = b.iter().map(|s| s.parse::<f64>()).collect::<Result<_, _>>().ok()?;
                let (s, n, w, e) = (v[0], v[1], v[2], v[3]);
                (v.iter().all(|x| x.is_finite()) && s < n && w < e).then_some([s, w, n, e])
            });
            Some(Place { name: r.display_name, lat, lon, bounds })
        })
        .collect())
}

pub struct Places {
    base: String,
    agent: ureq::Agent,
    online: AtomicBool,
    /// When the last request was sent; held while one is sent, so searches go one at a time.
    last: Mutex<Option<Instant>>,
    cache: Mutex<HashMap<String, Vec<Place>>>,
}

impl Default for Places {
    fn default() -> Self {
        Self::new(NOMINATIM_URL)
    }
}

impl Places {
    /// Searching the Nominatim server at `base` (tests: a server on 127.0.0.1).
    pub fn new(base: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_string(),
            agent,
            online: AtomicBool::new(true),
            last: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Follows the maps' Online box: offline, only searches made before are answered.
    pub fn set_online(&self, online: bool) {
        self.online.store(online, Ordering::Relaxed);
    }

    /// Places matching `query`, best first (none for an empty query). Blocks while it asks the
    /// service, up to a second longer to keep to its rate limit: call it off the UI thread.
    pub fn search(&self, query: &str) -> Result<Vec<Place>, String> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let key = query.to_lowercase();
        if let Some(hit) = self.cache.lock().unwrap().get(&key) {
            return Ok(hit.clone());
        }
        const OFFLINE: &str = "Place search needs the internet: turn on the map's Online box";
        if !self.online.load(Ordering::Relaxed) {
            return Err(OFFLINE.into());
        }
        let mut last = self.last.lock().unwrap();
        if let Some(wait) = last.map(|t| MIN_INTERVAL.saturating_sub(t.elapsed())) {
            std::thread::sleep(wait);
        }
        // The maps may have gone offline during the wait.
        if !self.online.load(Ordering::Relaxed) {
            return Err(OFFLINE.into());
        }
        *last = Some(Instant::now());
        let limit = LIMIT.to_string();
        let resp = self
            .agent
            .get(format!("{}/search", self.base))
            .query("q", &query)
            .query("format", "jsonv2")
            .query("limit", &limit)
            .header("User-Agent", USER_AGENT)
            .header("Accept-Language", "en")
            .call();
        drop(last);
        let mut resp = resp.map_err(|e| {
            log::warn!("place search failed: {e}");
            "The place search service couldn't be reached (no internet?)".to_string()
        })?;
        let status = resp.status().as_u16();
        if status != 200 {
            log::warn!("place search: HTTP {status}");
            return Err(match status {
                403 | 429 => "The place search service refused (too many searches): try again in a minute".into(),
                _ => format!("The place search service answered with an error (HTTP {status})"),
            });
        }
        let body = resp.body_mut().read_to_string().map_err(|e| format!("The place search answer couldn't be read ({e})"))?;
        let found = parse_results(&body)?;
        let mut cache = self.cache.lock().unwrap();
        if cache.len() >= CACHE_SIZE {
            cache.clear();
        }
        cache.insert(key, found.clone());
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const CHICAGO: &str = r#"[
        {"place_id":1,"lat":"41.8755616","lon":"-87.6244212","display_name":"Chicago, Cook County, Illinois, United States",
         "boundingbox":["41.6443350","42.0230600","-87.9401140","-87.5240900"],"category":"boundary","type":"administrative"},
        {"place_id":2,"lat":"bad","lon":"1","display_name":"unreadable"},
        {"place_id":3,"lat":"10.5","lon":"20.25","display_name":"A point","boundingbox":["10.5","10.5","20.25","20.25"]}
    ]"#;

    #[test]
    fn reads_nominatim_results() {
        let p = parse_results(CHICAGO).unwrap();
        assert_eq!(p.len(), 2, "the unreadable one is left out");
        assert_eq!(p[0].name, "Chicago, Cook County, Illinois, United States");
        assert_eq!((p[0].lat, p[0].lon), (41.8755616, -87.6244212));
        assert_eq!(p[0].bounds, Some([41.644335, -87.940114, 42.02306, -87.52409]));
        assert_eq!(p[1].bounds, None, "a zero-size box is a point");
        assert!(parse_results("<html>").is_err());
        assert_eq!(parse_results("[]").unwrap(), vec![]);
    }

    /// A server on 127.0.0.1 answering `body` to every request; keeps each request's head.
    fn serve(status: u16, body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                log2.lock().unwrap().push(String::from_utf8_lossy(&req).into_owned());
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (base, log)
    }

    #[test]
    fn asks_honestly_once_a_second_and_remembers() {
        let (base, log) = serve(200, CHICAGO);
        let places = Places::new(&base);
        let t0 = Instant::now();
        assert_eq!(places.search("  Chicago   IL ").unwrap().len(), 2);
        {
            let log = log.lock().unwrap();
            assert_eq!(log.len(), 1);
            let line = log[0].lines().next().unwrap();
            assert!(line.starts_with("GET /search?q=Chicago%20IL&format=jsonv2&limit=8 "), "{line}");
            assert!(log[0].to_lowercase().contains(&format!("user-agent: {}", USER_AGENT.to_lowercase())), "{}", log[0]);
        }
        // The same search (case and spaces aside) is answered from memory, even offline.
        places.set_online(false);
        assert_eq!(places.search("chicago il").unwrap().len(), 2);
        assert_eq!(log.lock().unwrap().len(), 1);
        // Offline, a new search asks nobody.
        assert!(places.search("Paris").unwrap_err().contains("Online"));
        assert_eq!(log.lock().unwrap().len(), 1);
        // Online again: a second search waits for the rate limit.
        places.set_online(true);
        places.search("Paris").unwrap();
        assert_eq!(log.lock().unwrap().len(), 2);
        assert!(t0.elapsed() >= MIN_INTERVAL);
        assert!(places.search("   ").unwrap().is_empty());
        assert_eq!(log.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_refusal_is_explained() {
        let (base, _) = serve(429, "");
        assert!(Places::new(&base).search("Chicago").unwrap_err().contains("too many"));
        let (base, _) = serve(500, "");
        assert!(Places::new(&base).search("Chicago").unwrap_err().contains("HTTP 500"));
    }
}
