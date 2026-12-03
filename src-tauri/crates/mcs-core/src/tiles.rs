//! Map tiles, shared with Mission Planner's on-disk cache.
//!
//! Mission Planner (GMap.NET) stores tiles at
//!   `%ProgramData%\Mission Planner\gmapcache\TileDBv3\<lang>\<Layer>\<z>\<y>\<x>.jpg`
//! (always `.jpg`, even for PNG overlay tiles). Reading that tree means:
//!   * every area someone viewed in Mission Planner works offline in MCS, and
//!   * packages made by MPDataFetcher work unchanged.
//!
//! When a tile is missing and we're online, it's downloaded and written back into the same tree
//! (so Mission Planner benefits too). After a network failure we stay "offline" for a while
//! instead of stalling every tile request on a timeout.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const OFFLINE_BACKOFF: Duration = Duration::from_secs(30);

/// A cached map layer. `name` is the GMap.NET folder name Mission Planner uses.
pub struct Layer {
    pub name: &'static str,
    url: &'static str,
    min_zoom: u32,
    max_zoom: u32,
    /// An aeronautical chart that is replaced every chart cycle (FAA VFR sectional): cached tiles
    /// are fetched again when they are from an older edition or a week old (see [`chart_tile_stale`]).
    chart: bool,
}

/// FAA VFR charts are replaced every 56 days. Editions start on 3 Sep 2026 (day 20 699 since
/// 1970-01-01 UTC) and every 56 days before / after it (29 Oct 2026, 24 Dec 2026, …), matching
/// the FAA service's own "updated" dates.
pub const CHART_CYCLE_DAYS: i64 = 56;
const CHART_ANCHOR_DAY: i64 = 20_699;
/// Even within an edition, refresh a chart tile after this long (the service can lag the cycle).
const CHART_MAX_AGE_DAYS: i64 = 7;

/// Days since 1970-01-01 (UTC) of a time.
pub fn unix_day(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() / 86_400) as i64,
        Err(e) => -((e.duration().as_secs() / 86_400) as i64) - 1,
    }
}

/// First day of the chart edition in force on `day`.
pub fn chart_edition_start(day: i64) -> i64 {
    CHART_ANCHOR_DAY + (day - CHART_ANCHOR_DAY).div_euclid(CHART_CYCLE_DAYS) * CHART_CYCLE_DAYS
}

/// Should a chart tile fetched on `fetched_day` be fetched again on `today`?
pub fn chart_tile_stale(fetched_day: i64, today: i64) -> bool {
    fetched_day < chart_edition_start(today) || today - fetched_day >= CHART_MAX_AGE_DAYS
}

/// Days since 1970-01-01 of a calendar date (proleptic Gregorian; Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The ArcGIS catalogue entry of the FAA's VFR sectional tile service (Aeronautical Information
/// Services, "for public use"). Its snippet names the edition ("Updated with the latest charts on
/// 10/29/2026"); the map service's own description is NOT kept up to date (it still said 09-03-2026
/// when the tiles were the 29 Oct 2026 edition), so it isn't used.
const FAA_SECTIONAL_ITEM_URL: &str = "https://www.arcgis.com/sharing/rest/content/items/6ab79dc5de5743adb3e3b6e3c803aa59?f=json";

/// The edition date in the item's snippet ("…charts on 10/29/2026", also MM-DD-YYYY); else the
/// edition in force when the item was last modified ("modified": ms since 1970).
fn parse_service_edition(json: &str) -> Option<i64> {
    let from_text = || {
        let at = json.find("charts on ")? + "charts on ".len();
        let s = json.get(at..at + 10)?; // MM/DD/YYYY
        let mut it = s.split(['-', '/']).map(|p| p.parse::<i64>().ok());
        let (m, d, y) = (it.next()??, it.next()??, it.next()??);
        ((1..=12).contains(&m) && (1..=31).contains(&d) && y > 2000).then(|| days_from_civil(y, m, d))
    };
    let from_modified = || {
        let at = json.find("\"modified\":")? + "\"modified\":".len();
        let digits: String = json[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        let ms: i64 = digits.parse().ok()?;
        (ms > 0).then(|| chart_edition_start(ms / 86_400_000))
    };
    from_text().or_else(from_modified)
}

/// What the UI needs for the "chart out of date" advisory.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ChartStatus {
    /// Day (since 1970) the oldest chart tile shown since start-up was fetched; None = none shown.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub oldest_tile_day: Option<i64>,
    /// Edition the FAA service says it holds (from its description); None = not known (offline).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub service_edition_day: Option<i64>,
    /// Edition in force today by the 56-day cycle.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub current_edition_day: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub cycle_days: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub today: i64,
}

/// Layers we know how to fetch. Names must match Mission Planner's cache folders.
pub const LAYERS: &[Layer] = &[
    Layer {
        name: "GoogleSatelliteMap",
        url: "https://mt{s}.google.com/vt/lyrs=s&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
        chart: false,
    },
    Layer {
        name: "GoogleHybridMap",
        url: "https://mt{s}.google.com/vt/lyrs=h&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
        chart: false,
    },
    Layer {
        name: "GoogleMap",
        url: "https://mt{s}.google.com/vt/lyrs=m&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
        chart: false,
    },
    Layer {
        name: "BingSatelliteMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/a{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        min_zoom: 1,
        max_zoom: 20,
        chart: false,
    },
    Layer {
        name: "BingHybridMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/h{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        min_zoom: 1,
        max_zoom: 20,
        chart: false,
    },
    // FAA VFR sectional charts (US only). The service has levels 8-12 only; maps enlarge level 12
    // beyond that. Not a Mission Planner layer: its own folder in the same cache tree.
    Layer {
        name: "FaaVfrSectional",
        url: "https://tiles.arcgis.com/tiles/ssFJjBXIUyZDrSYZ/arcgis/rest/services/VFR_Sectional/MapServer/tile/{z}/{y}/{x}",
        min_zoom: 8,
        max_zoom: 12,
        chart: true,
    },
];

pub fn layer(name: &str) -> Option<&'static Layer> {
    LAYERS.iter().find(|l| l.name == name)
}

pub struct Tile {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

pub struct TileStore {
    /// `...\gmapcache\TileDBv3`; changed at run time when the user picks another data folder.
    root: RwLock<PathBuf>,
    lang: String,
    agent: ureq::Agent,
    online: Mutex<OnlineState>,
    /// Day the oldest chart tile served since start-up (or the last folder change) was fetched.
    chart_oldest: Mutex<Option<i64>>,
    /// The FAA service's edition day and when it was last asked (re-asked every few hours).
    chart_service: Mutex<Option<(Instant, Option<i64>)>>,
}

struct OnlineState {
    enabled: bool,
    failed_at: Option<Instant>,
}

impl TileStore {
    /// `cache_root` is the folder holding `<lang>\<Layer>\...` (i.e. `...\gmapcache\TileDBv3`).
    pub fn new(cache_root: PathBuf, lang: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .build()
            .into();
        Self {
            root: RwLock::new(cache_root),
            lang: lang.to_string(),
            agent,
            online: Mutex::new(OnlineState { enabled: true, failed_at: None }),
            chart_oldest: Mutex::new(None),
            chart_service: Mutex::new(None),
        }
    }

    /// In the default data folder ([`default_data_dir`]): `<data>\gmapcache\TileDBv3`.
    pub fn at_default_dir() -> Self {
        Self::new(cache_dir_in(&default_data_dir()), "en")
    }

    pub fn root(&self) -> PathBuf {
        self.root.read().unwrap().clone()
    }

    /// Read (and write downloaded) tiles under `cache_root` from now on.
    pub fn set_root(&self, cache_root: PathBuf) {
        *self.root.write().unwrap() = cache_root;
        *self.chart_oldest.lock().unwrap() = None; // the maps reload every tile from the new folder
    }

    /// Known map layers that have a folder in the cache (`None` if the cache folder itself is
    /// missing), e.g. to show whether a chosen data folder really holds map tiles.
    pub fn layers_present(&self) -> Option<Vec<&'static str>> {
        let lang_dir = self.root().join(&self.lang);
        if !lang_dir.is_dir() {
            return None;
        }
        Some(LAYERS.iter().map(|l| l.name).filter(|n| lang_dir.join(n).is_dir()).collect())
    }

    pub fn set_online(&self, enabled: bool) {
        let mut s = self.online.lock().unwrap();
        s.enabled = enabled;
        s.failed_at = None;
        if enabled {
            // The maps reload the chart now (out-of-date tiles are fetched again): start counting
            // what they show afresh, and ask the FAA service for its edition again.
            *self.chart_oldest.lock().unwrap() = None;
            *self.chart_service.lock().unwrap() = None;
        }
    }

    fn tile_path(&self, layer: &Layer, z: u32, x: u32, y: u32) -> PathBuf {
        self.root()
            .join(&self.lang)
            .join(layer.name)
            .join(z.to_string())
            .join(y.to_string())
            .join(format!("{x}.jpg"))
    }

    /// Cache first, then (if allowed) the network. `None` = no tile available.
    pub fn get(&self, layer_name: &str, z: u32, x: u32, y: u32) -> Option<Tile> {
        // Unknown layer names are rejected, so a request can never build a path outside the cache.
        let layer = layer(layer_name)?;
        if z < layer.min_zoom || z > layer.max_zoom || x >= (1 << z) || y >= (1 << z) {
            return None;
        }
        let path = self.tile_path(layer, z, x, y);
        let today = unix_day(SystemTime::now());
        if let Ok(bytes) = fs::read(&path) {
            if !bytes.is_empty() {
                if !layer.chart {
                    return Some(Tile { content_type: sniff(&bytes), bytes });
                }
                // A chart from an older edition (or a week old): fetch it again when online; if
                // that fails, show the cached one (the UI warns when it's out of date).
                let fetched = fs::metadata(&path).and_then(|m| m.modified()).map(unix_day).unwrap_or(0);
                if chart_tile_stale(fetched, today) {
                    if let Some(fresh) = self.download(layer, z, x, y) {
                        write_tile(&path, &fresh);
                        self.note_chart_tile(today);
                        return Some(Tile { content_type: sniff(&fresh), bytes: fresh });
                    }
                }
                self.note_chart_tile(fetched);
                return Some(Tile { content_type: sniff(&bytes), bytes });
            }
        }
        let bytes = self.download(layer, z, x, y)?;
        write_tile(&path, &bytes);
        if layer.chart {
            self.note_chart_tile(today);
        }
        Some(Tile { content_type: sniff(&bytes), bytes })
    }

    fn note_chart_tile(&self, fetched_day: i64) {
        let mut o = self.chart_oldest.lock().unwrap();
        *o = Some(o.map_or(fetched_day, |d| d.min(fetched_day)));
    }

    /// For the UI's chart advisory: how old the chart tiles shown are, and which edition the FAA
    /// service holds (asked at most every 6 h, only when online; blocking: call off the UI thread).
    pub fn chart_status(&self) -> ChartStatus {
        const ASK_EVERY: Duration = Duration::from_secs(6 * 3600);
        let today = unix_day(SystemTime::now());
        let known = *self.chart_service.lock().unwrap();
        let service_edition_day = match known {
            Some((at, day)) if at.elapsed() < ASK_EVERY && day.is_some() => day,
            Some((at, day)) if at.elapsed() < Duration::from_secs(300) => day, // failed recently
            _ => {
                let day = self.ask_chart_service().or(known.and_then(|k| k.1));
                *self.chart_service.lock().unwrap() = Some((Instant::now(), day));
                day
            }
        };
        ChartStatus {
            oldest_tile_day: *self.chart_oldest.lock().unwrap(),
            service_edition_day,
            current_edition_day: chart_edition_start(today),
            cycle_days: CHART_CYCLE_DAYS,
            today,
        }
    }

    fn ask_chart_service(&self) -> Option<i64> {
        {
            let s = self.online.lock().unwrap();
            if !s.enabled {
                return None;
            }
        }
        let mut resp = self.agent.get(FAA_SECTIONAL_ITEM_URL).header("User-Agent", USER_AGENT).call().ok()?;
        parse_service_edition(&resp.body_mut().read_to_string().ok()?)
    }

    fn download(&self, layer: &Layer, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        {
            let s = self.online.lock().unwrap();
            if !s.enabled || s.failed_at.is_some_and(|t| t.elapsed() < OFFLINE_BACKOFF) {
                return None;
            }
        }
        let url = layer
            .url
            .replace("{s}", &((x + y) % 4).to_string())
            .replace("{lang}", &self.lang)
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string())
            .replace("{z}", &z.to_string())
            .replace("{quadkey}", &quadkey(x, y, z));
        match self.agent.get(&url).header("User-Agent", USER_AGENT).call() {
            Ok(mut resp) => resp.body_mut().read_to_vec().ok().filter(|b| !b.is_empty()),
            // 404 etc. means "no imagery here", not "offline".
            Err(ureq::Error::StatusCode(_)) => None,
            Err(e) => {
                log::warn!("tile download failed, going offline for a while: {e}");
                self.online.lock().unwrap().failed_at = Some(Instant::now());
                None
            }
        }
    }
}

/// Write via a temp file so Mission Planner never sees a half-written tile.
fn write_tile(path: &Path, bytes: &[u8]) {
    if let Some(dir) = path.parent() {
        if fs::create_dir_all(dir).is_ok() {
            let tmp = path.with_extension("part");
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(&tmp, path);
            }
        }
    }
}

/// The tile cache inside a Mission Planner-style data folder: `<data>\gmapcache\TileDBv3`.
pub fn cache_dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("gmapcache").join("TileDBv3")
}

fn program_data() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
}

/// `%ProgramData%\Mission Planner` (where MP keeps gmapcache and srtm).
pub fn mission_planner_data_dir() -> PathBuf {
    program_data().join("Mission Planner")
}

/// The data folder used unless the user picks another on CONFIG > System: the one chosen in
/// the installer (registry `Software\MCS` `DataFolder`, per user first, then all users), else
/// Mission Planner's when it is installed, else `%ProgramData%\MCS` (same layout).
pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = installer_data_dir() {
        return dir;
    }
    let mp = mission_planner_data_dir();
    if mp.is_dir() {
        mp
    } else {
        program_data().join("MCS")
    }
}

/// The data folder the installer recorded (`HKCU`, then `HKLM` `Software\MCS` `DataFolder`).
#[cfg(windows)]
pub fn installer_data_dir() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY,
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(r"Software\MCS"), wide("DataFolder"));
    let read = |root: HKEY, view: REG_ROUTINE_FLAGS| -> Option<PathBuf> {
        let mut buf = vec![0u16; 1024];
        let mut bytes = (buf.len() * 2) as u32;
        // SAFETY: valid NUL-terminated strings; `bytes` is the buffer's size in bytes.
        let err = unsafe {
            RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ | view, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
        };
        if err != 0 {
            return None;
        }
        buf.truncate((bytes as usize / 2).saturating_sub(1)); // drop the terminating NUL
        let s = std::ffi::OsString::from_wide(&buf);
        let p = PathBuf::from(s.to_string_lossy().trim());
        (!p.as_os_str().is_empty()).then_some(p)
    };
    // The installer is a 32-bit program: its HKLM writes may land in the 32-bit registry view.
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| read(root, 0).or_else(|| read(root, RRF_SUBKEY_WOW6432KEY)))
}

#[cfg(not(windows))]
pub fn installer_data_dir() -> Option<PathBuf> {
    None
}

fn sniff(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(b"RIFF") {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

/// Bing quadkey for a tile.
pub fn quadkey(x: u32, y: u32, z: u32) -> String {
    (1..=z)
        .rev()
        .map(|i| {
            let mask = 1 << (i - 1);
            let mut d = b'0';
            if x & mask != 0 {
                d += 1;
            }
            if y & mask != 0 {
                d += 2;
            }
            d as char
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_cycle_dates_and_refresh() {
        let d = |y, m, dd| days_from_civil(y, m, dd);
        assert_eq!(d(1970, 1, 1), 0);
        assert_eq!(d(2026, 9, 3), 20_699);
        // Editions: 3 Sep, 29 Oct, 24 Dec 2026 (the FAA service's own dates), and back in time.
        assert_eq!(chart_edition_start(d(2026, 9, 3)), d(2026, 9, 3));
        assert_eq!(chart_edition_start(d(2026, 10, 28)), d(2026, 9, 3));
        assert_eq!(chart_edition_start(d(2026, 10, 29)), d(2026, 10, 29));
        assert_eq!(chart_edition_start(d(2026, 12, 2)), d(2026, 10, 29));
        assert_eq!(chart_edition_start(d(2026, 12, 24)), d(2026, 12, 24));
        assert_eq!(chart_edition_start(d(2026, 9, 2)), d(2026, 7, 9));
        // Refresh: a tile from the previous edition, or a week old.
        assert!(chart_tile_stale(d(2026, 10, 28), d(2026, 10, 29)));
        assert!(!chart_tile_stale(d(2026, 10, 29), d(2026, 11, 4)));
        assert!(chart_tile_stale(d(2026, 10, 29), d(2026, 11, 5)));
        assert_eq!(unix_day(UNIX_EPOCH + Duration::from_secs(20_699 * 86_400 + 3600)), 20_699);
    }

    #[test]
    fn reads_the_faa_service_edition() {
        // The catalogue item as it was on 2 Dec 2026 (snippet + modified 30 Oct 2026).
        let item = r#"{"title":"VFR_Sectional","snippet":"Updated with the latest charts on 10/29/2026","modified":1793369390000}"#;
        assert_eq!(parse_service_edition(item), Some(days_from_civil(2026, 10, 29)));
        assert_eq!(parse_service_edition(r#"{"snippet":"Updated with the latest charts on 09-03-2026."}"#), Some(days_from_civil(2026, 9, 3)));
        // No date in the text: the edition in force when the item was modified.
        assert_eq!(parse_service_edition(r#"{"snippet":"VFR charts","modified":1793369390000}"#), Some(days_from_civil(2026, 10, 29)));
        assert_eq!(parse_service_edition(r#"{"x":"no date"}"#), None);
        assert_eq!(parse_service_edition("charts on 13-45-2026"), None);
    }

    #[test]
    fn stale_chart_tile_is_shown_offline_and_reported() {
        let dir = std::env::temp_dir().join(format!("mcs-chart-{}", std::process::id()));
        let tile_dir = dir.join("en").join("FaaVfrSectional").join("9").join("190");
        fs::create_dir_all(&tile_dir).unwrap();
        let path = tile_dir.join("131.jpg");
        fs::write(&path, [0xFF, 0xD8, 0xFF, 1]).unwrap();
        // Fetched 100 days ago: an old edition.
        let old = SystemTime::now() - Duration::from_secs(100 * 86_400);
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();

        let store = TileStore::new(dir.clone(), "en");
        store.set_online(false);
        assert_eq!(store.chart_status().oldest_tile_day, None);
        let t = store.get("FaaVfrSectional", 9, 131, 190).expect("cached tile still shown");
        assert_eq!(t.bytes[3], 1);
        let s = store.chart_status();
        assert_eq!(s.oldest_tile_day, Some(unix_day(old)));
        assert_eq!(s.service_edition_day, None); // offline: not asked
        assert!(s.oldest_tile_day.unwrap() < s.current_edition_day);
        // Below the service's levels nothing is asked for.
        assert!(store.get("FaaVfrSectional", 7, 0, 0).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sectional_layer_is_known() {
        let l = layer("FaaVfrSectional").expect("layer");
        assert!(l.chart && l.min_zoom == 8 && l.max_zoom == 12);
        assert!(!layer("GoogleSatelliteMap").unwrap().chart);
    }

    #[test]
    fn quadkey_matches_bing_docs() {
        // Example from Microsoft's "Bing Maps Tile System" article.
        assert_eq!(quadkey(3, 5, 3), "213");
    }

    #[test]
    fn reads_mission_planner_layout_and_rejects_bad_layers() {
        let dir = std::env::temp_dir().join(format!("mcs-tiles-{}", std::process::id()));
        let tile_dir = dir.join("en").join("GoogleSatelliteMap").join("3").join("5");
        fs::create_dir_all(&tile_dir).unwrap();
        fs::write(tile_dir.join("2.jpg"), [0xFF, 0xD8, 0xFF]).unwrap();

        let store = TileStore::new(dir.clone(), "en");
        store.set_online(false);
        let t = store.get("GoogleSatelliteMap", 3, 2, 5).expect("cached tile");
        assert_eq!(t.content_type, "image/jpeg");
        assert!(store.get("GoogleSatelliteMap", 3, 2, 6).is_none());
        assert!(store.get("..\\..\\Windows", 3, 2, 5).is_none());
        assert_eq!(store.layers_present(), Some(vec!["GoogleSatelliteMap"]));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn switching_root_reads_the_new_folder() {
        let base = std::env::temp_dir().join(format!("mcs-tiles-switch-{}", std::process::id()));
        let (a, b) = (cache_dir_in(&base.join("a")), cache_dir_in(&base.join("b")));
        for (root, byte) in [(&a, 1u8), (&b, 2u8)] {
            let d = root.join("en").join("BingSatelliteMap").join("4").join("6");
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("3.jpg"), [0xFF, 0xD8, byte]).unwrap();
        }
        let store = TileStore::new(base.join("none"), "en");
        store.set_online(false);
        assert!(store.get("BingSatelliteMap", 4, 3, 6).is_none());
        assert_eq!(store.layers_present(), None);
        store.set_root(a.clone());
        assert_eq!(store.get("BingSatelliteMap", 4, 3, 6).unwrap().bytes[2], 1);
        store.set_root(b.clone());
        assert_eq!(store.get("BingSatelliteMap", 4, 3, 6).unwrap().bytes[2], 2);
        assert_eq!(store.root(), b);
        let _ = fs::remove_dir_all(base);
    }
}
