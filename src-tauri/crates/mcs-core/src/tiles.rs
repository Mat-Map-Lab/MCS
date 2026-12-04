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
//!
//! Open layers (Sentinel-2 cloudless, USGS, OpenStreetMap, the FAA chart) are free to use with
//! attribution (the maps show it). Google and Bing ([`Layer::commercial`]) are not offered for
//! other programs: their tiles already in the cache are always shown, but they are downloaded
//! only when the user turns that on (CONFIG > System, [`TileStore::set_commercial_downloads`]),
//! and never when an administrator has locked it off for the PC ([`commercial_locked_by_policy`]).
//! Requests say who they are ([`USER_AGENT`]), as OpenStreetMap's tile policy requires.
//!
//! Users can add their own tile servers ([`CustomTileServer`], CONFIG > System), e.g. their
//! organisation's imagery or a server on an air-gapped network; each is cached in its own folder
//! (`Custom-<id>`) like the built-in layers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::log_throttle::{LogThrottle, skipped_note};

/// Sent with every download (tiles, the FAA catalogue, terrain): names MCS honestly, never a browser.
pub const USER_AGENT: &str = concat!("MCS/", env!("CARGO_PKG_VERSION"), " (ground control station; +https://github.com/f16v1per/MCS)");
const OFFLINE_BACKOFF: Duration = Duration::from_secs(30);

/// A cached map layer. `name` is its folder in the cache: the GMap.NET name Mission Planner uses
/// for its layers, MCS's own name for the others.
pub struct Layer {
    pub name: &'static str,
    url: &'static str,
    min_zoom: u32,
    max_zoom: u32,
    /// Google / Bing: downloaded only when the user allows it ([`TilePolicy`]); cached tiles are
    /// always shown.
    pub commercial: bool,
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

/// Layers we know how to fetch. Mission Planner's layers keep its cache folder names.
pub const LAYERS: &[Layer] = &[
    // Sentinel-2 cloudless 2016 by EOX (CC BY 4.0, so any use incl. commercial; the 2018 and
    // later years are non-commercial only): the whole world at 10 m, sharp to about level 15.
    Layer {
        name: "EoxS2Cloudless",
        url: "https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg",
        min_zoom: 0,
        max_zoom: 15,
        commercial: false,
        chart: false,
    },
    // USGS The National Map orthoimagery (US public domain; the US only, cached to level 16;
    // "no tile" elsewhere, so the layer under it shows through).
    Layer {
        name: "UsgsImagery",
        url: "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}",
        min_zoom: 0,
        max_zoom: 16,
        commercial: false,
        chart: false,
    },
    // USGS topographic map (US public domain; the US only).
    Layer {
        name: "UsgsTopo",
        url: "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{x}",
        min_zoom: 0,
        max_zoom: 16,
        commercial: false,
        chart: false,
    },
    // OpenStreetMap (ODbL, attribution shown). Its tile policy: an honest User-Agent, viewed
    // tiles only (no bulk download), cached: all true of MCS.
    Layer {
        name: "OpenStreetMap",
        url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
        min_zoom: 0,
        max_zoom: 19,
        commercial: false,
        chart: false,
    },
    Layer {
        name: "GoogleSatelliteMap",
        url: "https://mt{s}.google.com/vt/lyrs=s&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "GoogleHybridMap",
        url: "https://mt{s}.google.com/vt/lyrs=h&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "GoogleMap",
        url: "https://mt{s}.google.com/vt/lyrs=m&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "BingSatelliteMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/a{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        min_zoom: 1,
        max_zoom: 20,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "BingHybridMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/h{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        min_zoom: 1,
        max_zoom: 20,
        commercial: true,
        chart: false,
    },
    // FAA VFR sectional charts (US only). The service has levels 8-12 only; maps enlarge level 12
    // beyond that. Not a Mission Planner layer: its own folder in the same cache tree.
    Layer {
        name: "FaaVfrSectional",
        url: "https://tiles.arcgis.com/tiles/ssFJjBXIUyZDrSYZ/arcgis/rest/services/VFR_Sectional/MapServer/tile/{z}/{y}/{x}",
        min_zoom: 8,
        max_zoom: 12,
        commercial: false,
        chart: true,
    },
];

/// Whether Google / Bing tiles are downloaded. Cached ones are shown either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TilePolicy {
    /// Missing Google / Bing tiles are downloaded (the user turned it on, and it isn't locked).
    pub commercial_downloads: bool,
    /// An administrator turned Google / Bing downloads off for this PC (registry
    /// `HKLM\Software\MCS` `CommercialTileDownloads` = 0): the user can't turn them on.
    pub locked_off: bool,
}

pub fn layer(name: &str) -> Option<&'static Layer> {
    LAYERS.iter().find(|l| l.name == name)
}

/// A tile server the user added (CONFIG > System). Its name, attribution and whether it is an
/// overlay are the UI's business; Rust needs only where to fetch and where to cache.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CustomTileServer {
    /// Letters, digits and '-' (1-40 of them): its layer is `Custom-<id>`, also its cache folder.
    pub id: String,
    /// `http(s)://…` with `{z}`, `{x}`, `{y}` (or `{quadkey}`, Bing style); `{s}` = a, b or c.
    pub url: String,
    /// The highest tile level the server has (at most 22); maps enlarge it beyond.
    pub max_zoom: u32,
}

/// Prefix of a custom server's layer name and cache folder.
pub const CUSTOM_PREFIX: &str = "Custom-";

impl CustomTileServer {
    pub fn layer_name(&self) -> String {
        format!("{CUSTOM_PREFIX}{}", self.id)
    }

    /// Why this server can't be used, in words for the user; Ok if it can.
    pub fn check(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty() && self.id.len() <= 40 && self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !id_ok {
            return Err(format!("tile server id '{}': use 1-40 letters, digits or '-'", self.id));
        }
        let url = self.url.trim();
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            return Err("the tile server address must start with https:// (or http://)".into());
        }
        let xyz = ["{z}", "{x}", "{y}"].iter().all(|p| url.contains(p));
        if !xyz && !url.contains("{quadkey}") {
            return Err("the tile server address must contain {z}, {x} and {y} (or {quadkey})".into());
        }
        if self.max_zoom > 22 {
            return Err("the highest tile level can be at most 22".into());
        }
        Ok(())
    }
}

/// Where a layer's tiles come from and go: a built-in [`Layer`] or a [`CustomTileServer`].
struct Source {
    folder: String,
    url: String,
    min_zoom: u32,
    max_zoom: u32,
    commercial: bool,
    chart: bool,
    custom: bool,
}

impl From<&Layer> for Source {
    fn from(l: &Layer) -> Self {
        Self {
            folder: l.name.to_string(),
            url: l.url.to_string(),
            min_zoom: l.min_zoom,
            max_zoom: l.max_zoom,
            commercial: l.commercial,
            chart: l.chart,
            custom: false,
        }
    }
}

impl From<&CustomTileServer> for Source {
    fn from(c: &CustomTileServer) -> Self {
        Self {
            folder: c.layer_name(),
            url: c.url.trim().to_string(),
            min_zoom: 0,
            max_zoom: c.max_zoom,
            commercial: false,
            chart: false,
            custom: true,
        }
    }
}

/// A tile's URL from a template: `{z}` `{x}` `{y}` `{quadkey}` `{lang}`, and `{s}` (built-in
/// layers: 0-3, as Google / Bing name their servers; custom servers: a-c, as most others do).
fn fill_url(template: &str, lang: &str, z: u32, x: u32, y: u32, custom: bool) -> String {
    let s = if custom { ["a", "b", "c"][((x + y) % 3) as usize].to_string() } else { ((x + y) % 4).to_string() };
    template
        .replace("{s}", &s)
        .replace("{lang}", lang)
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string())
        .replace("{z}", &z.to_string())
        .replace("{quadkey}", &quadkey(x, y, z))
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
    /// Google / Bing downloads: off until the user turns them on.
    commercial: Mutex<TilePolicy>,
    /// Tile servers the user added.
    custom: RwLock<Vec<CustomTileServer>>,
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
            commercial: Mutex::new(TilePolicy { commercial_downloads: false, locked_off: false }),
            custom: RwLock::new(Vec::new()),
        }
    }

    /// In the default data folder ([`default_data_dir`]): `<data>\gmapcache\TileDBv3`, with the
    /// PC's policy on Google / Bing downloads ([`commercial_locked_by_policy`]).
    pub fn at_default_dir() -> Self {
        let store = Self::new(cache_dir_in(&default_data_dir()), "en");
        if commercial_locked_by_policy() {
            store.lock_commercial_downloads();
        }
        store
    }

    /// Google / Bing downloads stay off from now on, whatever the user asks (the PC's policy).
    pub fn lock_commercial_downloads(&self) {
        *self.commercial.lock().unwrap() = TilePolicy { commercial_downloads: false, locked_off: true };
    }

    pub fn tile_policy(&self) -> TilePolicy {
        *self.commercial.lock().unwrap()
    }

    /// Download missing Google / Bing tiles or not (the user's choice); refused while locked off.
    /// Returns the policy now in force.
    pub fn set_commercial_downloads(&self, enabled: bool) -> TilePolicy {
        let mut p = self.commercial.lock().unwrap();
        p.commercial_downloads = enabled && !p.locked_off;
        *p
    }

    /// Use these tile servers from now on (all of them, replacing the earlier list). Refused as a
    /// whole, with the reason, if any of them can't be used.
    pub fn set_custom_servers(&self, servers: Vec<CustomTileServer>) -> Result<(), String> {
        for (i, s) in servers.iter().enumerate() {
            s.check()?;
            if servers[..i].iter().any(|o| o.id == s.id) {
                return Err(format!("two tile servers have the id '{}'", s.id));
            }
        }
        *self.custom.write().unwrap() = servers;
        Ok(())
    }

    /// A layer by name: built-in, or a custom server's (`Custom-<id>`). Unknown names are None,
    /// so a request can never build a path outside the cache.
    fn resolve(&self, name: &str) -> Option<Source> {
        if let Some(l) = layer(name) {
            return Some(l.into());
        }
        let id = name.strip_prefix(CUSTOM_PREFIX)?;
        self.custom.read().unwrap().iter().find(|c| c.id == id).map(Source::from)
    }

    /// May a missing tile of `layer` be fetched from the network now?
    fn may_download(&self, layer: &Source) -> bool {
        if layer.commercial && !self.tile_policy().commercial_downloads {
            return false;
        }
        let s = self.online.lock().unwrap();
        s.enabled && !s.failed_at.is_some_and(|t| t.elapsed() < OFFLINE_BACKOFF)
    }

    pub fn root(&self) -> PathBuf {
        self.root.read().unwrap().clone()
    }

    /// Read (and write downloaded) tiles under `cache_root` from now on.
    pub fn set_root(&self, cache_root: PathBuf) {
        *self.root.write().unwrap() = cache_root;
        *self.chart_oldest.lock().unwrap() = None; // the maps reload every tile from the new folder
    }

    /// Known map layers that have tiles in the cache: a folder with something in it (`None` if the
    /// cache folder itself is missing). Shows whether a chosen data folder really holds map tiles,
    /// and the maps offer Google / Bing only where it has them (or downloads are on).
    pub fn layers_present(&self) -> Option<Vec<String>> {
        let lang_dir = self.root().join(&self.lang);
        if !lang_dir.is_dir() {
            return None;
        }
        let custom = self.custom.read().unwrap().iter().map(|c| c.layer_name()).collect::<Vec<_>>();
        let names = LAYERS.iter().map(|l| l.name.to_string()).chain(custom);
        let has_tiles = |n: &String| fs::read_dir(lang_dir.join(n)).is_ok_and(|mut d| d.next().is_some());
        Some(names.filter(has_tiles).collect())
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

    fn tile_path(&self, layer: &Source, z: u32, x: u32, y: u32) -> PathBuf {
        self.root()
            .join(&self.lang)
            .join(&layer.folder)
            .join(z.to_string())
            .join(y.to_string())
            .join(format!("{x}.jpg"))
    }

    /// Cache first, then (if allowed) the network. `None` = no tile available.
    pub fn get(&self, layer_name: &str, z: u32, x: u32, y: u32) -> Option<Tile> {
        // Unknown layer names are rejected, so a request can never build a path outside the cache.
        let layer = self.resolve(layer_name)?;
        if z < layer.min_zoom || z > layer.max_zoom || x >= (1 << z) || y >= (1 << z) {
            return None;
        }
        let path = self.tile_path(&layer, z, x, y);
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
                    if let Some(fresh) = self.download(&layer, z, x, y) {
                        write_tile(&path, &fresh);
                        self.note_chart_tile(today);
                        return Some(Tile { content_type: sniff(&fresh), bytes: fresh });
                    }
                }
                self.note_chart_tile(fetched);
                return Some(Tile { content_type: sniff(&bytes), bytes });
            }
        }
        let bytes = self.download(&layer, z, x, y)?;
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

    fn download(&self, layer: &Source, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if !self.may_download(layer) {
            return None;
        }
        let url = fill_url(&layer.url, &self.lang, z, x, y, layer.custom);
        match self.agent.get(&url).header("User-Agent", USER_AGENT).call() {
            Ok(mut resp) => resp.body_mut().read_to_vec().ok().filter(|b| !b.is_empty()),
            // 404 etc. means "no imagery here", not "offline".
            Err(ureq::Error::StatusCode(_)) => None,
            // A user's own server being down says nothing about the internet: don't stop the rest.
            Err(e) if layer.custom => {
                // Fails for every tile while the server is down: log it now and then.
                static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(30));
                if let Some(skipped) = THROTTLE.allow() {
                    // A bad URL error repeats the URL, which can carry the user's API key.
                    let why = if matches!(e, ureq::Error::BadUri(_)) { "its URL is not valid".to_string() } else { e.to_string() };
                    log::warn!("tile server {} failed: {why}{}", layer.folder, skipped_note(skipped));
                }
                None
            }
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
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let buf = registry_value(root, "DataFolder", RRF_RT_REG_SZ, 2048)?;
        // UTF-16 without the terminating NUL.
        let wide: Vec<u16> = buf.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        let wide = wide.strip_suffix(&[0]).unwrap_or(&wide);
        let p = PathBuf::from(std::ffi::OsString::from_wide(wide).to_string_lossy().trim());
        (!p.as_os_str().is_empty()).then_some(p)
    })
}

#[cfg(not(windows))]
pub fn installer_data_dir() -> Option<PathBuf> {
    None
}

/// An administrator turned Google / Bing tile downloads off for every user of this PC: DWORD
/// `CommercialTileDownloads` = 0 under `HKLM\Software\MCS` (machine-wide only, so a user can't
/// undo it). E.g. `reg add HKLM\Software\MCS /v CommercialTileDownloads /t REG_DWORD /d 0 /f`.
#[cfg(windows)]
pub fn commercial_locked_by_policy() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    registry_value(HKEY_LOCAL_MACHINE, "CommercialTileDownloads", RRF_RT_REG_DWORD, 4)
        .is_some_and(|b| b.len() == 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0)
}

#[cfg(not(windows))]
pub fn commercial_locked_by_policy() -> bool {
    false
}

/// The raw bytes of `Software\MCS` `<name>` under `root` (the 64-bit view, else the 32-bit one:
/// the installer is a 32-bit program, so its HKLM writes may land there).
#[cfg(windows)]
fn registry_value(
    root: windows_sys::Win32::System::Registry::HKEY,
    name: &str,
    kind: windows_sys::Win32::System::Registry::REG_ROUTINE_FLAGS,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::{RRF_SUBKEY_WOW6432KEY, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(r"Software\MCS"), wide(name));
    [0, RRF_SUBKEY_WOW6432KEY].into_iter().find_map(|view| {
        let mut buf = vec![0u8; max_bytes];
        let mut bytes = buf.len() as u32;
        // SAFETY: valid NUL-terminated strings; `bytes` is the buffer's size in bytes.
        let err = unsafe {
            RegGetValueW(root, key.as_ptr(), value.as_ptr(), kind | view, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
        };
        (err == 0).then(|| {
            buf.truncate(bytes as usize);
            buf
        })
    })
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
    fn open_and_commercial_layers() {
        for name in ["EoxS2Cloudless", "UsgsImagery", "UsgsTopo", "OpenStreetMap", "FaaVfrSectional"] {
            assert!(!layer(name).unwrap().commercial, "{name}");
        }
        for name in ["GoogleSatelliteMap", "GoogleHybridMap", "GoogleMap", "BingSatelliteMap", "BingHybridMap"] {
            assert!(layer(name).unwrap().commercial, "{name}");
        }
        // Only the free 2016 Sentinel-2 year (CC BY 4.0); later years are non-commercial only.
        assert!(layer("EoxS2Cloudless").unwrap().url.contains("/s2cloudless_3857/"));
        // Names unique (they are cache folders and map source ids).
        let mut names: Vec<_> = LAYERS.iter().map(|l| l.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), LAYERS.len());
    }

    #[test]
    fn user_agent_names_mcs_not_a_browser() {
        assert!(USER_AGENT.starts_with("MCS/"));
        assert!(!USER_AGENT.contains("Mozilla") && !USER_AGENT.contains("Chrome"));
    }

    #[test]
    fn commercial_downloads_are_off_until_allowed_and_can_be_locked() {
        let store = TileStore::new(std::env::temp_dir().join("mcs-tiles-policy-none"), "en");
        let google: Source = layer("GoogleSatelliteMap").unwrap().into();
        let osm: Source = layer("OpenStreetMap").unwrap().into();
        let (google, osm) = (&google, &osm);
        // Default: open layers download, Google / Bing don't.
        assert_eq!(store.tile_policy(), TilePolicy { commercial_downloads: false, locked_off: false });
        assert!(store.may_download(osm));
        assert!(!store.may_download(google));
        assert!(store.set_commercial_downloads(true).commercial_downloads);
        assert!(store.may_download(google));
        // Offline wins over everything.
        store.set_online(false);
        assert!(!store.may_download(google) && !store.may_download(osm));
        store.set_online(true);
        // The PC's policy: off, and the user can't turn it back on.
        store.lock_commercial_downloads();
        assert!(!store.may_download(google));
        assert_eq!(store.set_commercial_downloads(true), TilePolicy { commercial_downloads: false, locked_off: true });
        assert!(!store.may_download(google));
        assert!(store.may_download(osm));
    }

    #[test]
    fn cached_commercial_tiles_are_shown_with_downloads_off() {
        let dir = std::env::temp_dir().join(format!("mcs-tiles-commercial-{}", std::process::id()));
        let tile_dir = dir.join("en").join("GoogleSatelliteMap").join("5").join("9");
        fs::create_dir_all(&tile_dir).unwrap();
        fs::write(tile_dir.join("7.jpg"), [0xFF, 0xD8, 0xFF, 7]).unwrap();
        let store = TileStore::new(dir.clone(), "en");
        store.lock_commercial_downloads();
        assert_eq!(store.get("GoogleSatelliteMap", 5, 7, 9).expect("cached tile").bytes[3], 7);
        let _ = fs::remove_dir_all(dir);
    }

    fn server(id: &str, url: &str) -> CustomTileServer {
        CustomTileServer { id: id.into(), url: url.into(), max_zoom: 18 }
    }

    #[test]
    fn custom_servers_are_checked() {
        assert!(server("ab-12", "https://tiles.example.org/{z}/{x}/{y}.png").check().is_ok());
        assert!(server("q", "http://10.0.0.5:8080/{quadkey}.jpg").check().is_ok());
        for bad in [
            server("", "https://t.example/{z}/{x}/{y}"),
            server("..", "https://t.example/{z}/{x}/{y}"),
            server("a/b", "https://t.example/{z}/{x}/{y}"),
            server("a\\b", "https://t.example/{z}/{x}/{y}"),
            server("ok", "file:///C:/tiles/{z}/{x}/{y}"),
            server("ok", "https://t.example/{z}/{x}"),
            CustomTileServer { max_zoom: 23, ..server("ok", "https://t.example/{z}/{x}/{y}") },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
        let store = TileStore::new(std::env::temp_dir().join("mcs-tiles-custom-none"), "en");
        let a = server("a", "https://t.example/{z}/{x}/{y}");
        assert!(store.set_custom_servers(vec![a.clone(), a.clone()]).is_err());
        assert!(store.set_custom_servers(vec![a.clone(), server("b/..", "https://x/{z}/{x}/{y}")]).is_err());
        assert!(store.resolve("Custom-a").is_none(), "a refused list changes nothing");
        store.set_custom_servers(vec![a]).unwrap();
        let src = store.resolve("Custom-a").expect("custom layer");
        assert_eq!((src.folder.as_str(), src.max_zoom, src.commercial), ("Custom-a", 18, false));
        assert!(store.resolve("Custom-b").is_none() && store.resolve("Custom-").is_none());
    }

    #[test]
    fn fills_tile_urls() {
        assert_eq!(fill_url("https://{s}.t.org/{z}/{x}/{y}.png", "en", 3, 2, 5, true), "https://b.t.org/3/2/5.png");
        assert_eq!(fill_url("https://mt{s}.g/x={x}&y={y}&z={z}&hl={lang}", "en", 3, 2, 5, false), "https://mt3.g/x=2&y=5&z=3&hl=en");
        assert_eq!(fill_url("http://h/{quadkey}.jpg", "en", 3, 3, 5, true), "http://h/213.jpg");
    }

    #[test]
    fn custom_server_tiles_are_read_from_its_folder() {
        let dir = std::env::temp_dir().join(format!("mcs-tiles-custom-{}", std::process::id()));
        let tile_dir = dir.join("en").join("Custom-org-imagery").join("6").join("20");
        fs::create_dir_all(&tile_dir).unwrap();
        fs::write(tile_dir.join("11.jpg"), [0x89, b'P', b'N', b'G']).unwrap();
        let store = TileStore::new(dir.clone(), "en");
        store.set_online(false);
        assert!(store.get("Custom-org-imagery", 6, 11, 20).is_none(), "unknown until added");
        store.set_custom_servers(vec![server("org-imagery", "https://imagery.example.org/{z}/{x}/{y}")]).unwrap();
        assert_eq!(store.get("Custom-org-imagery", 6, 11, 20).expect("cached").content_type, "image/png");
        assert!(store.get("Custom-org-imagery", 19, 0, 0).is_none(), "above its max level");
        assert_eq!(store.layers_present(), Some(vec!["Custom-org-imagery".to_string()]));
        let _ = fs::remove_dir_all(dir);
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
        assert_eq!(store.layers_present(), Some(vec!["GoogleSatelliteMap".to_string()]));
        // An empty layer folder (Mission Planner can leave one) is not a cache.
        fs::create_dir_all(dir.join("en").join("BingSatelliteMap")).unwrap();
        assert_eq!(store.layers_present(), Some(vec!["GoogleSatelliteMap".to_string()]));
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
