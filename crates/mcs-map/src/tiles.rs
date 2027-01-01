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
//! only when the user turns that on (SETTINGS > Online services, [`TileStore::set_commercial_downloads`]:
//! the gate's Google and Bing groups), and never when an administrator has locked it off for the
//! PC (`mcs_net::policy`, registry `CommercialTileDownloads` = 0 as before).
//! Requests go through the gate (`mcs-net`), which says who MCS is, as OpenStreetMap's
//! tile policy requires; each layer names its service ([`Layer::service`]).
//!
//! Users can add their own tile servers ([`CustomTileServer`], SETTINGS > Online services), e.g. their
//! organization's imagery or a server on an air-gapped network; each is cached in its own folder
//! (`Custom-<id>`) like the built-in layers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::frame_loop::{FrameCache, LoopSource, LoopSpec, LoopStatus, format_time, split_frame};
use crate::radar::{self, NoaaRaster};
use mcs_net::{self as net, NetError, Service};
use mcs_util::log_throttle::{LogThrottle, skipped_note};

/// A cached map layer. `name` is its folder in the cache: the GMap.NET name Mission Planner uses
/// for its layers, MCS's own name for the others.
pub struct Layer {
    pub name: &'static str,
    url: &'static str,
    /// The outside service its tiles come from (the gate's table).
    pub service: Service,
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

/// The ArcGIS catalog entry of the FAA's VFR sectional tile service (Aeronautical Information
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
        let digits: String = json.get(at..)?.chars().take_while(|c| c.is_ascii_digit()).collect();
        let ms: i64 = digits.parse().ok()?;
        (ms > 0).then(|| chart_edition_start(ms / 86_400_000))
    };
    from_text().or_else(from_modified)
}

/// What the UI needs for the "chart out of date" advisory.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartStatus {
    /// Day (since 1970) the oldest chart tile shown since start-up was fetched; None = none shown.
    pub oldest_tile_day: Option<i64>,
    /// Edition the FAA service says it holds (from its description); None = not known (offline).
    pub service_edition_day: Option<i64>,
    /// Edition in force today by the 56-day cycle.
    pub current_edition_day: i64,
    pub cycle_days: i64,
    pub today: i64,
}

/// Layers we know how to fetch. Mission Planner's layers keep its cache folder names.
pub const LAYERS: &[Layer] = &[
    // Sentinel-2 cloudless 2016 by EOX (CC BY 4.0, so any use incl. commercial; the 2018 and
    // later years are non-commercial only): the whole world at 10 m, sharp to about level 15.
    Layer {
        name: "EoxS2Cloudless",
        url: "https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg",
        service: Service::EoxImagery,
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
        service: Service::UsgsMaps,
        min_zoom: 0,
        max_zoom: 16,
        commercial: false,
        chart: false,
    },
    // USGS topographic map (US public domain; the US only).
    Layer {
        name: "UsgsTopo",
        url: "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{x}",
        service: Service::UsgsMaps,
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
        service: Service::OpenStreetMap,
        min_zoom: 0,
        max_zoom: 19,
        commercial: false,
        chart: false,
    },
    Layer {
        name: "GoogleSatelliteMap",
        url: "https://mt{s}.google.com/vt/lyrs=s&hl={lang}&x={x}&y={y}&z={z}",
        service: Service::GoogleMaps,
        min_zoom: 0,
        max_zoom: 22,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "GoogleHybridMap",
        url: "https://mt{s}.google.com/vt/lyrs=h&hl={lang}&x={x}&y={y}&z={z}",
        service: Service::GoogleMaps,
        min_zoom: 0,
        max_zoom: 22,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "GoogleMap",
        url: "https://mt{s}.google.com/vt/lyrs=m&hl={lang}&x={x}&y={y}&z={z}",
        service: Service::GoogleMaps,
        min_zoom: 0,
        max_zoom: 22,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "BingSatelliteMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/a{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        service: Service::BingMaps,
        min_zoom: 1,
        max_zoom: 20,
        commercial: true,
        chart: false,
    },
    Layer {
        name: "BingHybridMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/h{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        service: Service::BingMaps,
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
        service: Service::FaaChart,
        min_zoom: 8,
        max_zoom: 12,
        commercial: false,
        chart: true,
    },
];

/// Whether Google / Bing tiles are downloaded. Cached ones are shown either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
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

/// A tile server the user added (SETTINGS > Online services). Its name, attribution and whether it is a
/// map or an overlay are the UI's business; Rust needs only where to fetch and where to cache.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomTileServer {
    /// Letters, digits and '-' (1-40 of them): its layer is `Custom-<id>`, also its cache folder.
    pub id: String,
    /// `http(s)://…` with `{z}`, `{x}`, `{y}` (or `{quadkey}`, Bing style, or `{bbox}`, the tile's
    /// web mercator box for WMS-style servers); `{s}` = a, b or c; `{time}` = a loop frame's time.
    pub url: String,
    /// The highest tile level the server has (at most 22); maps enlarge it beyond.
    pub max_zoom: u32,
    /// An "Overlay (loop)" server: its frames (the address has `{time}`). Its tiles are kept in
    /// memory only, as frame layers `Custom-<id>@<unix seconds>` (`frame_loop.rs`).
    #[serde(default)]
    pub frame_loop: Option<LoopSpec>,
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
        if !xyz && !url.contains("{quadkey}") && !url.contains("{bbox}") {
            return Err("the tile server address must contain {z}, {x} and {y} (or {quadkey}, or {bbox})".into());
        }
        if self.max_zoom > 22 {
            return Err("the highest tile level can be at most 22".into());
        }
        match &self.frame_loop {
            Some(spec) if !url.contains("{time}") => {
                spec.check()?;
                Err("a loop overlay's address must contain {time} (where the frame's time goes)".into())
            }
            Some(spec) => spec.check(),
            None if url.contains("{time}") => Err("{time} is only for a loop overlay".into()),
            None => Ok(()),
        }
    }
}

/// Where a layer's tiles come from and go: a built-in [`Layer`], a [`CustomTileServer`] or a
/// loop frame.
struct Source {
    folder: String,
    url: String,
    service: Service,
    min_zoom: u32,
    max_zoom: u32,
    commercial: bool,
    chart: bool,
    custom: bool,
    /// A loop frame (`frame_loop.rs`): kept in memory, never in the data folder.
    memory: bool,
}

impl Source {
    /// A loop frame's layer (`name` = `<base>@<seconds>`) fetched from `url`.
    fn frame(name: &str, url: String, service: Service, max_zoom: u32, custom: bool) -> Self {
        Self {
            folder: name.to_string(),
            url,
            service,
            min_zoom: 0,
            max_zoom,
            commercial: false,
            chart: false,
            custom,
            memory: true,
        }
    }
}

impl From<&Layer> for Source {
    fn from(l: &Layer) -> Self {
        Self {
            folder: l.name.to_string(),
            url: l.url.to_string(),
            service: l.service,
            min_zoom: l.min_zoom,
            max_zoom: l.max_zoom,
            commercial: l.commercial,
            chart: l.chart,
            custom: false,
            memory: false,
        }
    }
}

impl From<&CustomTileServer> for Source {
    fn from(c: &CustomTileServer) -> Self {
        Self {
            folder: c.layer_name(),
            url: c.url.trim().to_string(),
            service: Service::UserTileServers,
            min_zoom: 0,
            max_zoom: c.max_zoom,
            commercial: false,
            chart: false,
            custom: true,
            memory: false,
        }
    }
}

/// A tile's URL from a template: `{z}` `{x}` `{y}` `{quadkey}` `{bbox}` `{lang}`, and `{s}`
/// (built-in layers: 0-3, as Google / Bing name their servers; custom servers: a-c, as most
/// others do).
fn fill_url(template: &str, lang: &str, z: u32, x: u32, y: u32, custom: bool) -> String {
    let s = if custom {
        match (x + y) % 3 {
            0 => "a".into(),
            1 => "b".into(),
            _ => "c".into(),
        }
    } else {
        ((x + y) % 4).to_string()
    };
    let mut url = template
        .replace("{s}", &s)
        .replace("{lang}", lang)
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string())
        .replace("{z}", &z.to_string())
        .replace("{quadkey}", &quadkey(x, y, z));
    if url.contains("{bbox}") {
        let [w, s, e, n] = mercator_bbox(z, x, y);
        url = url.replace("{bbox}", &format!("{w:.3}%2C{s:.3}%2C{e:.3}%2C{n:.3}"));
    }
    url
}

/// A tile's box in web mercator meters (EPSG:3857): west, south, east, north.
pub fn mercator_bbox(z: u32, x: u32, y: u32) -> [f64; 4] {
    const HALF: f64 = 20_037_508.342_789_244;
    let size = 2.0 * HALF / f64::from(1u32 << z);
    let (w, n) = (-HALF + f64::from(x) * size, HALF - f64::from(y) * size);
    [w, n - size, w + size, n]
}

pub struct Tile {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

pub struct TileStore {
    /// `...\gmapcache\TileDBv3`; changed at run time when the user picks another data folder.
    root: RwLock<PathBuf>,
    lang: String,
    online: Mutex<OnlineState>,
    /// Day the oldest chart tile served since start-up (or the last folder change) was fetched.
    chart_oldest: Mutex<Option<i64>>,
    /// The FAA service's edition day and when it was last asked (re-asked every few hours).
    chart_service: Mutex<Option<(Instant, Option<i64>)>>,
    /// Tile servers the user added.
    custom: RwLock<Vec<CustomTileServer>>,
    /// What the cache holds, of the layers the maps' Offline coverage asked about.
    coverage: crate::coverage::Registry,
    /// Loop frames' tiles (memory only: perishable).
    frames: Mutex<FrameCache>,
    /// IEM's newest radar frame known (ms since 1970) and when IEM was last asked.
    iem: Mutex<(Option<i64>, Option<Instant>)>,
    /// NOAA's recent rasters (newest first) and when NOAA was last asked.
    noaa: Mutex<(Vec<NoaaRaster>, Option<Instant>)>,
}

/// How often the radar services are asked for their newest frames (only while a map shows them),
/// and how soon again after a failure.
const RADAR_ASK_EVERY: Duration = Duration::from_secs(60);
const RADAR_RETRY: Duration = Duration::from_secs(20);

/// Is it time to ask a radar service again (`asked`: when it was last asked; `known`: it answered)?
fn radar_due(asked: Option<Instant>, known: bool) -> bool {
    asked.is_none_or(|t| t.elapsed() >= if known { RADAR_ASK_EVERY } else { RADAR_RETRY })
}

/// Google's and Bing's groups in the gate: their downloads are the user's opt-in.
const COMMERCIAL_GROUPS: [net::ServiceGroup; 2] = [net::ServiceGroup::Google, net::ServiceGroup::Bing];

/// Every service the maps download from (their pauses end when the maps go online again).
const MAP_SERVICES: &[Service] = &[
    Service::OpenStreetMap,
    Service::EoxImagery,
    Service::UsgsMaps,
    Service::GoogleMaps,
    Service::BingMaps,
    Service::UserTileServers,
    Service::FaaChart,
    Service::IemRadar,
    Service::NoaaRadar,
];

/// Whether missing tiles are downloaded (the maps' "Online" box). The pause after a network failure
/// and the back-off after a refusal are the gate's (`mcs_net::backoff`).
struct OnlineState {
    enabled: bool,
}

impl TileStore {
    /// `cache_root` is the folder holding `<lang>\<Layer>\...` (i.e. `...\gmapcache\TileDBv3`).
    pub fn new(cache_root: PathBuf, lang: &str) -> Self {
        Self {
            root: RwLock::new(cache_root),
            lang: lang.to_string(),
            online: Mutex::new(OnlineState { enabled: true }),
            chart_oldest: Mutex::new(None),
            chart_service: Mutex::new(None),
            custom: RwLock::new(Vec::new()),
            coverage: crate::coverage::Registry::default(),
            frames: Mutex::new(FrameCache::default()),
            iem: Mutex::new((None, None)),
            noaa: Mutex::new((Vec::new(), None)),
        }
    }

    /// In the default data folder ([`default_data_dir`]): `<data>\gmapcache\TileDBv3`.
    pub fn at_default_dir() -> Self {
        Self::new(cache_dir_in(&default_data_dir()), "en")
    }

    /// Google / Bing downloads stay off from now on, whatever the user asks: the PC's policy
    /// (read from the registry by `mcs_net::policy`; this adds it, for tests).
    pub fn lock_commercial_downloads(&self) {
        let mut p = net::config::policy();
        for g in COMMERCIAL_GROUPS {
            p.groups.insert(
                g,
                net::Managed {
                    value: net::GroupSetting::Off,
                    locked: true,
                },
            );
        }
        net::config::set_policy(p);
    }

    /// Google / Bing downloads: the gate's settings for their groups (SETTINGS > Online services
    /// edits them).
    pub fn tile_policy(&self) -> TilePolicy {
        let [g, b] = COMMERCIAL_GROUPS.map(net::config::group_setting);
        let off = |m: &net::Managed<net::GroupSetting>| m.value == net::GroupSetting::Off;
        TilePolicy {
            commercial_downloads: !off(&g) || !off(&b),
            locked_off: off(&g) && g.locked && off(&b) && b.locked,
        }
    }

    /// Download missing Google / Bing tiles or not (the user's choice); a group the policy locks
    /// is left as it is. Returns the policy now in force, or why the choice couldn't be saved (in
    /// force until MCS closes).
    pub fn set_commercial_downloads(&self, enabled: bool) -> Result<TilePolicy, String> {
        let mut not_saved = None;
        for g in COMMERCIAL_GROUPS {
            if net::config::group_setting(g).locked {
                continue;
            }
            if let Err(e) = net::config::set_group(g, if enabled { net::GroupSetting::On } else { net::GroupSetting::Off }) {
                not_saved.get_or_insert(e);
            }
        }
        not_saved.map_or_else(|| Ok(self.tile_policy()), Err)
    }

    /// Use these tile servers from now on (all of them, replacing the earlier list). Refused as a
    /// whole, with the reason, if any of them can't be used.
    pub fn set_custom_servers(&self, servers: Vec<CustomTileServer>) -> Result<(), String> {
        for (i, s) in servers.iter().enumerate() {
            s.check()?;
            if servers.iter().take(i).any(|o| o.id == s.id) {
                return Err(format!("two tile servers have the id '{}'", s.id));
            }
        }
        *self.custom.write().unwrap_or_else(PoisonError::into_inner) = servers;
        Ok(())
    }

    /// A layer by name: built-in, a custom server's (`Custom-<id>`) or a loop frame's
    /// (`<base>@<seconds>`). Unknown names are None, so a request can never build a path outside
    /// the cache or put other text into a URL.
    fn resolve(&self, name: &str) -> Option<Source> {
        if let Some(l) = layer(name) {
            return Some(l.into());
        }
        if let Some((base, sec)) = split_frame(name) {
            return self.resolve_frame(name, base, sec);
        }
        let id = name.strip_prefix(CUSTOM_PREFIX)?;
        // A loop server has frame layers only.
        self.custom
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|c| c.id == id && c.frame_loop.is_none())
            .map(Source::from)
    }

    fn resolve_frame(&self, name: &str, base: &str, sec: i64) -> Option<Source> {
        match base {
            radar::IEM_BASE => Some(Source::frame(name, radar::iem_url(sec)?, Service::IemRadar, radar::RADAR_MAX_ZOOM, false)),
            radar::NOAA_BASE => {
                let ids = radar::noaa_frame_ids(&self.noaa.lock().unwrap_or_else(PoisonError::into_inner).0, sec * 1000)?;
                Some(Source::frame(name, radar::noaa_url(&ids), Service::NoaaRadar, radar::NOAA_MAX_ZOOM, false))
            }
            _ => {
                let id = base.strip_prefix(CUSTOM_PREFIX)?;
                let servers = self.custom.read().unwrap_or_else(PoisonError::into_inner);
                let c = servers.iter().find(|c| c.id == id)?;
                let spec = c.frame_loop?;
                if !spec.on_grid(sec) {
                    return None;
                }
                let url = c.url.trim().replace("{time}", &format_time(spec.time_format, sec));
                Some(Source::frame(name, url, Service::UserTileServers, c.max_zoom, true))
            }
        }
    }

    /// May a missing tile of `layer` be fetched from the network now?
    fn may_download(&self, layer: &Source) -> bool {
        if layer.commercial && !self.tile_policy().commercial_downloads {
            return false;
        }
        self.online.lock().unwrap_or_else(PoisonError::into_inner).enabled
    }

    pub fn root(&self) -> PathBuf {
        self.root.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Read (and write downloaded) tiles under `cache_root` from now on.
    pub fn set_root(&self, cache_root: PathBuf) {
        *self.root.write().unwrap_or_else(PoisonError::into_inner) = cache_root;
        self.coverage.clear();
        *self.chart_oldest.lock().unwrap_or_else(PoisonError::into_inner) = None; // the maps reload every tile from the new folder
    }

    /// Known map layers that have tiles in the cache: a folder with something in it (`None` if the
    /// cache folder itself is missing). Shows whether a chosen data folder really holds map tiles,
    /// and the maps offer Google / Bing only where it has them (or downloads are on).
    pub fn layers_present(&self) -> Option<Vec<String>> {
        let lang_dir = self.root().join(&self.lang);
        if !lang_dir.is_dir() {
            return None;
        }
        let custom = self
            .custom
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|c| c.layer_name())
            .collect::<Vec<_>>();
        let names = LAYERS.iter().map(|l| l.name.to_string()).chain(custom);
        let has_tiles = |n: &String| fs::read_dir(lang_dir.join(n)).is_ok_and(|mut d| d.next().is_some());
        Some(names.filter(has_tiles).collect())
    }

    /// What the cache holds of a map layer (by name, as [`Self::get`]): None while its folder is
    /// being read (started now, off this thread), or for a layer never kept in the folder.
    pub fn coverage(&self, layer_name: &str) -> Option<Arc<RwLock<crate::coverage::TileIndex>>> {
        let layer = self.resolve(layer_name).filter(|l| !l.memory)?;
        let dir = self.root().join(&self.lang).join(&layer.folder);
        self.coverage.get(&layer.folder, dir)
    }

    pub fn set_online(&self, enabled: bool) {
        self.online.lock().unwrap_or_else(PoisonError::into_inner).enabled = enabled;
        if enabled {
            // Try the network now, not after the pause that followed a failure.
            net::clear_no_connection(MAP_SERVICES);
            // The maps reload the chart now (out-of-date tiles are fetched again): start counting
            // what they show afresh, and ask the FAA service for its edition again.
            *self.chart_oldest.lock().unwrap_or_else(PoisonError::into_inner) = None;
            *self.chart_service.lock().unwrap_or_else(PoisonError::into_inner) = None;
            // Ask the radar services for their newest frames now.
            self.iem.lock().unwrap_or_else(PoisonError::into_inner).1 = None;
            self.noaa.lock().unwrap_or_else(PoisonError::into_inner).1 = None;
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
        // A loop frame's tiles never change: memory first (even when its server can't be asked
        // now, e.g. NOAA's raster list is gone while offline), then its server.
        let in_memory = split_frame(layer_name).and_then(|_| self.frames.lock().unwrap_or_else(PoisonError::into_inner).get(layer_name, z, x, y));
        if let Some(bytes) = in_memory {
            return Some(Tile {
                content_type: sniff(&bytes),
                bytes,
            });
        }
        // Unknown layer names are rejected, so a request can never build a path outside the cache.
        let layer = self.resolve(layer_name)?;
        if z < layer.min_zoom || z > layer.max_zoom || x >= (1 << z) || y >= (1 << z) {
            return None;
        }
        if layer.memory {
            let bytes = self.download(&layer, z, x, y)?;
            self.frames
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .put(layer_name, z, x, y, bytes.clone());
            return Some(Tile {
                content_type: sniff(&bytes),
                bytes,
            });
        }
        let path = self.tile_path(&layer, z, x, y);
        let today = unix_day(SystemTime::now());
        if let Ok(bytes) = fs::read(&path) {
            if !bytes.is_empty() {
                if !layer.chart {
                    return Some(Tile {
                        content_type: sniff(&bytes),
                        bytes,
                    });
                }
                // A chart from an older edition (or a week old): fetch it again when online; if
                // that fails, show the cached one (the UI warns when it's out of date).
                let fetched = fs::metadata(&path).and_then(|m| m.modified()).map(unix_day).unwrap_or(0);
                if chart_tile_stale(fetched, today) {
                    if let Some(fresh) = self.download(&layer, z, x, y) {
                        if write_tile(&path, &fresh) {
                            self.coverage.written(&layer.folder, z, x, y);
                        }
                        self.note_chart_tile(today);
                        return Some(Tile {
                            content_type: sniff(&fresh),
                            bytes: fresh,
                        });
                    }
                }
                self.note_chart_tile(fetched);
                return Some(Tile {
                    content_type: sniff(&bytes),
                    bytes,
                });
            }
        }
        let bytes = self.download(&layer, z, x, y)?;
        if write_tile(&path, &bytes) {
            self.coverage.written(&layer.folder, z, x, y);
        }
        if layer.chart {
            self.note_chart_tile(today);
        }
        Some(Tile {
            content_type: sniff(&bytes),
            bytes,
        })
    }

    fn note_chart_tile(&self, fetched_day: i64) {
        let mut o = self.chart_oldest.lock().unwrap_or_else(PoisonError::into_inner);
        *o = Some(o.map_or(fetched_day, |d| d.min(fetched_day)));
    }

    /// For the UI's chart advisory: how old the chart tiles shown are, and which edition the FAA
    /// service holds (asked at most every 6 h, only when online; blocking: call off the UI thread).
    pub fn chart_status(&self) -> ChartStatus {
        const ASK_EVERY: Duration = Duration::from_secs(6 * 3600);
        let today = unix_day(SystemTime::now());
        let known = *self.chart_service.lock().unwrap_or_else(PoisonError::into_inner);
        let service_edition_day = match known {
            Some((at, day)) if at.elapsed() < ASK_EVERY && day.is_some() => day,
            Some((at, day)) if at.elapsed() < Duration::from_secs(300) => day, // failed recently
            _ => {
                let day = self.ask_chart_service().or(known.and_then(|k| k.1));
                *self.chart_service.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), day));
                day
            }
        };
        ChartStatus {
            oldest_tile_day: *self.chart_oldest.lock().unwrap_or_else(PoisonError::into_inner),
            service_edition_day,
            current_edition_day: chart_edition_start(today),
            cycle_days: CHART_CYCLE_DAYS,
            today,
        }
    }

    /// For the maps' looping overlays: a source's frames now. The radar services are asked at
    /// most once a minute (every 20 s after a failure), only when online; what they last said is
    /// kept meanwhile and while offline. A user's loop server's frames come from the clock. Frames
    /// that have left the loop are dropped from memory. Blocking: call off the UI thread.
    pub fn loop_status(&self, source: &LoopSource) -> LoopStatus {
        let (base, frames) = match source {
            LoopSource::Iem => (radar::IEM_BASE.to_string(), radar::iem_frames(self.iem_latest())),
            LoopSource::Noaa => (radar::NOAA_BASE.to_string(), self.noaa_frames()),
            LoopSource::Custom { id } => {
                let spec = self
                    .custom
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .find(|c| &c.id == id)
                    .and_then(|c| c.frame_loop);
                let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                (format!("{CUSTOM_PREFIX}{id}"), spec.map(|s| s.frames_at(now_ms)).unwrap_or_default())
            }
        };
        if let Some(&oldest) = frames.first() {
            self.frames.lock().unwrap_or_else(PoisonError::into_inner).drop_before(&base, oldest);
        }
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let (service, key) = self.refusal_key(&base);
        let refused_until_ms = net::refused_for(service, &key).map(|left| now_ms + left.as_millis() as i64);
        LoopStatus {
            latest_ms: frames.last().copied(),
            frames_ms: frames,
            refused_until_ms,
        }
    }

    /// What a loop source's refusal holds back (the gate's back-off key): the radar service, or one
    /// of the user's loop servers (its address too, so two servers given the same id over time,
    /// or in tests, are told apart).
    fn refusal_key(&self, base: &str) -> (Service, String) {
        match base {
            radar::IEM_BASE => (Service::IemRadar, base.to_string()),
            radar::NOAA_BASE => (Service::NoaaRadar, base.to_string()),
            _ => {
                let id = base.strip_prefix(CUSTOM_PREFIX).unwrap_or(base);
                let url = self
                    .custom
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.url.trim().to_string())
                    .unwrap_or_default();
                (Service::UserTileServers, format!("{base} {url}"))
            }
        }
    }

    /// A radar service's answer (None: offline, refused, or it failed; that doesn't put the maps
    /// offline). `base`: its frames' layer base, for the back-off after a refusal.
    fn ask_radar(&self, service: Service, base: &str, url: &str) -> Option<String> {
        if !self.online.lock().unwrap_or_else(PoisonError::into_inner).enabled {
            return None;
        }
        // A refusal (the gate leaves the source alone for a while) is the gate's to note.
        net::get(service, url).refusal_key(base).text().ok()
    }

    fn iem_latest(&self) -> Option<i64> {
        let (known, asked) = *self.iem.lock().unwrap_or_else(PoisonError::into_inner);
        if !radar_due(asked, known.is_some()) || !self.online.lock().unwrap_or_else(PoisonError::into_inner).enabled {
            return known;
        }
        let fresh = self
            .ask_radar(Service::IemRadar, radar::IEM_BASE, radar::IEM_LATEST_URL)
            .and_then(|s| radar::parse_iem_latest(&s));
        self.note_iem_latest(fresh)
    }

    /// IEM was asked for its newest frame (`fresh`: its answer, None if it failed). Returns the
    /// newest frame now known: never an older one than before (a lagging server behind a load
    /// balancer).
    fn note_iem_latest(&self, fresh: Option<i64>) -> Option<i64> {
        let mut state = self.iem.lock().unwrap_or_else(PoisonError::into_inner);
        let latest = match (state.0, fresh) {
            (Some(k), Some(f)) => Some(k.max(f)),
            (k, f) => f.or(k),
        };
        *state = (latest, Some(Instant::now()));
        latest
    }

    fn noaa_frames(&self) -> Vec<i64> {
        let (known, asked) = {
            let s = self.noaa.lock().unwrap_or_else(PoisonError::into_inner);
            (!s.0.is_empty(), s.1)
        };
        if radar_due(asked, known) && self.online.lock().unwrap_or_else(PoisonError::into_inner).enabled {
            let fresh = self
                .ask_radar(Service::NoaaRadar, radar::NOAA_BASE, radar::NOAA_CATALOG_URL)
                .and_then(|s| radar::parse_noaa_catalog(&s));
            self.note_noaa_catalog(fresh);
        }
        radar::noaa_frames(&self.noaa.lock().unwrap_or_else(PoisonError::into_inner).0)
    }

    /// NOAA was asked for its rasters (`fresh`: its answer, None if it failed). Kept unless it is
    /// older than what is known (a lagging server).
    fn note_noaa_catalog(&self, fresh: Option<Vec<NoaaRaster>>) {
        let mut state = self.noaa.lock().unwrap_or_else(PoisonError::into_inner);
        let newest = |l: &[NoaaRaster]| l.first().map(|r| r.valid_ms);
        if let Some(f) = fresh.filter(|f| !f.is_empty() && newest(f) >= newest(&state.0)) {
            state.0 = f;
        }
        state.1 = Some(Instant::now());
    }

    fn ask_chart_service(&self) -> Option<i64> {
        {
            let s = self.online.lock().unwrap_or_else(PoisonError::into_inner);
            if !s.enabled {
                return None;
            }
        }
        parse_service_edition(&net::get(Service::FaaChart, FAA_SECTIONAL_ITEM_URL).text().ok()?)
    }

    fn download(&self, layer: &Source, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if !self.may_download(layer) {
            return None;
        }
        let url = fill_url(&layer.url, &self.lang, z, x, y, layer.custom);
        let mut req = net::get(layer.service, url);
        // A loop frame: a refusal holds back all of its source's frames (the gate's back-off).
        if let Some((base, _)) = if layer.memory { split_frame(&layer.folder) } else { None } {
            req = req.refusal_key(self.refusal_key(base).1);
        }
        let got = req.bytes();
        // Anything but an answer that there is nothing here: the tile may come on a later try.
        let failed = match &got {
            Ok(_) => false,
            // A server error, or "too many requests" (a radar service's 403 too).
            Err(NetError::Status(s)) => *s >= 500 || *s == 429 || (*s == 403 && layer.service.info().refuses_with_403),
            Err(_) => true,
        };
        DOWNLOAD_FAILED.with(|f| f.set(f.get() || failed));
        match got {
            Ok(bytes) => Some(bytes).filter(|b| !b.is_empty()),
            // 404 etc. means "no imagery here", not "offline"; a refusal is the gate's to note.
            Err(NetError::Status(_)) => None,
            // The gate holds this server back for now (a refusal, or the pause after a failure).
            Err(NetError::Refused(_)) => None,
            // No answer: the gate pauses this server only ([`net::NO_CONNECTION_PAUSE`]); one
            // server down says nothing about the others. Fails for every tile meanwhile: log it
            // now and then. The gate's errors never repeat the URL (it can carry an API key).
            Err(e) => {
                static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(30));
                if let Some(skipped) = THROTTLE.allow() {
                    log::warn!("tile server {} failed, pausing it for a while: {e}{}", layer.folder, skipped_note(skipped));
                }
                None
            }
        }
    }
}

thread_local! {
    /// A download on this thread failed since [`take_download_failed`] was last called.
    static DOWNLOAD_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a tile asked for on this thread since the last call failed to download (no answer, the
/// server held back or refusing, a server error), rather than there being nothing there: a tile
/// that may come on a later try.
pub fn take_download_failed() -> bool {
    DOWNLOAD_FAILED.with(|f| f.replace(false))
}

/// Write via a temp file so Mission Planner never sees a half-written tile.
/// True once it is there.
fn write_tile(path: &Path, bytes: &[u8]) -> bool {
    let Some(dir) = path.parent() else { return false };
    let tmp = path.with_extension("part");
    fs::create_dir_all(dir).is_ok() && fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_ok()
}

/// The tile cache inside a Mission Planner-style data folder: `<data>\gmapcache\TileDBv3`.
pub fn cache_dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("gmapcache").join("TileDBv3")
}

/// Where all users' programs keep their data. Only Windows has it: a path of its made up elsewhere
/// would be a folder in whichever one MCS was started from.
fn program_data() -> Option<PathBuf> {
    let there = || std::env::var_os("ProgramData").map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
    cfg!(windows).then(there)
}

/// The data folder used unless the user picks another on SETTINGS > General: `MCS_DATA_DIR` (a
/// test or script run, so the user's own tile cache and terrain are never touched), else the one
/// chosen in the installer (registry `Software\MCS` `DataFolder`, per user first, then all
/// users), else Mission Planner's (`%ProgramData%\Mission Planner`, where it keeps gmapcache and
/// srtm) when it is installed, else `%ProgramData%\MCS` (same layout). Not on Windows: `data` in
/// MCS's own folder.
pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MCS_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(dir) = installer_data_dir() {
        return dir;
    }
    usual_data_dir(program_data(), mcs_util::app_dir::app_dir())
}

fn usual_data_dir(program_data: Option<PathBuf>, own: Option<PathBuf>) -> PathBuf {
    if let Some(all) = program_data {
        let mp = all.join("Mission Planner");
        return if mp.is_dir() { mp } else { all.join("MCS") };
    }
    // A system without a home folder: at least the same place every time.
    own.unwrap_or_else(|| std::env::temp_dir().join("MCS")).join("data")
}

/// The data folder the installer recorded (`HKCU`, then `HKLM` `Software\MCS` `DataFolder`).
#[cfg(windows)]
pub fn installer_data_dir() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let buf = registry_value(root, "DataFolder", RRF_RT_REG_SZ, 2048)?;
        // UTF-16 without the terminating NUL.
        let wide: Vec<u16> = buf.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let wide = wide.strip_suffix(&[0]).unwrap_or(&wide);
        let p = PathBuf::from(std::ffi::OsString::from_wide(wide).to_string_lossy().trim());
        (!p.as_os_str().is_empty()).then_some(p)
    })
}

#[cfg(not(windows))]
pub fn installer_data_dir() -> Option<PathBuf> {
    None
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
            RegGetValueW(
                root,
                key.as_ptr(),
                value.as_ptr(),
                kind | view,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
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
        // The catalog item as it was on 2 Dec 2026 (snippet + modified 30 Oct 2026).
        let item = r#"{"title":"VFR_Sectional","snippet":"Updated with the latest charts on 10/29/2026","modified":1793369390000}"#;
        assert_eq!(parse_service_edition(item), Some(days_from_civil(2026, 10, 29)));
        assert_eq!(
            parse_service_edition(r#"{"snippet":"Updated with the latest charts on 09-03-2026."}"#),
            Some(days_from_civil(2026, 9, 3))
        );
        // No date in the text: the edition in force when the item was modified.
        assert_eq!(
            parse_service_edition(r#"{"snippet":"VFR charts","modified":1793369390000}"#),
            Some(days_from_civil(2026, 10, 29))
        );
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

    const AT_0340: i64 = 1_796_442_000; // 5 Dec 2026 03:40:00 UTC

    #[test]
    fn radar_frames_are_layers_kept_in_memory() {
        let dir = std::env::temp_dir().join(format!("mcs-radar-{}", std::process::id()));
        let store = TileStore::new(dir.clone(), "en");
        let s = store.resolve("IemRadar@1796442000").expect("an IEM frame");
        assert!(s.memory);
        assert_eq!(
            fill_url(&s.url, "en", 8, 54, 92, s.custom),
            "https://mesonet.agron.iastate.edu/c/tile.py/1.0.0/ridge::USCOMP-N0Q-202612050340/8/54/92.png"
        );
        assert!(store.resolve("IemRadar@1796442060").is_none(), "off IEM's 5-minute grid");
        assert!(store.resolve("NoaaRadar@1796442001").is_none(), "NOAA's rasters not known yet");
        // Offline: nothing fetched, nothing known, nothing written to the data folder.
        store.set_online(false);
        assert!(store.get("IemRadar@1796442000", 8, 54, 92).is_none());
        assert_eq!(
            store.loop_status(&LoopSource::Iem),
            LoopStatus {
                latest_ms: None,
                frames_ms: vec![],
                refused_until_ms: None
            }
        );
        assert_eq!(
            store.loop_status(&LoopSource::Noaa),
            LoopStatus {
                latest_ms: None,
                frames_ms: vec![],
                refused_until_ms: None
            }
        );
        // A tile already in memory is served offline, even a NOAA frame whose rasters aren't
        // known; beyond level 9 nothing is asked for.
        store.frames.lock().unwrap().put("IemRadar@1796442000", 8, 54, 92, vec![0x89, b'P', b'N', b'G']);
        store
            .frames
            .lock()
            .unwrap()
            .put("NoaaRadar@1796442001", 8, 54, 92, vec![0x89, b'P', b'N', b'G']);
        assert_eq!(store.get("IemRadar@1796442000", 8, 54, 92).unwrap().content_type, "image/png");
        assert!(store.get("NoaaRadar@1796442001", 8, 54, 92).is_some());
        assert!(store.get("IemRadar@1796442000", 10, 219, 370).is_none());
        assert!(!dir.exists());
        // The last frame known stays known offline: the loop is the hour up to it.
        store.iem.lock().unwrap().0 = Some(AT_0340 * 1000);
        let st = store.loop_status(&LoopSource::Iem);
        assert_eq!((st.latest_ms, st.frames_ms.len()), (Some(AT_0340 * 1000), 13));
    }

    #[test]
    fn a_newer_radar_frame_drops_the_ones_out_of_the_loop() {
        let store = TileStore::new(std::env::temp_dir().join("mcs-radar-unused"), "en");
        store.set_online(false);
        let layer = |min: i64| crate::frame_loop::frame_layer(radar::IEM_BASE, AT_0340 + min * 60);
        for min in [-65, -60, 0] {
            store.frames.lock().unwrap().put(&layer(min), 8, 54, 92, vec![1]);
        }
        let cached = |min: i64| store.frames.lock().unwrap().get(&layer(min), 8, 54, 92).is_some();
        let ms = |min: i64| (AT_0340 + min * 60) * 1000;
        assert_eq!(store.note_iem_latest(Some(ms(0))), Some(ms(0)));
        store.loop_status(&LoopSource::Iem);
        assert!(!cached(-65) && cached(-60) && cached(0));
        // IEM failing or lagging changes nothing.
        assert_eq!(store.note_iem_latest(None), Some(ms(0)));
        assert_eq!(store.note_iem_latest(Some(ms(-10))), Some(ms(0)));
        store.loop_status(&LoopSource::Iem);
        assert!(cached(-60));
        // The next frame: 02:40 has left the hour.
        assert_eq!(store.note_iem_latest(Some(ms(5))), Some(ms(5)));
        store.loop_status(&LoopSource::Iem);
        assert!(!cached(-60) && cached(0));
    }

    #[test]
    fn noaa_frames_come_from_its_raster_list() {
        let store = TileStore::new(std::env::temp_dir().join("mcs-noaa-unused"), "en");
        store.set_online(false);
        let r = |id: i64, region: &str, sec: i64| NoaaRaster {
            id,
            region: region.into(),
            valid_ms: sec * 1000,
        };
        store.note_noaa_catalog(Some(vec![
            r(3, "ALASKA", AT_0340 + 56),
            r(2, "CONUS", AT_0340 + 1),
            r(1, "CONUS", AT_0340 - 464),
        ]));
        let st = store.loop_status(&LoopSource::Noaa);
        assert_eq!(st.frames_ms, vec![(AT_0340 - 464) * 1000, (AT_0340 + 1) * 1000]);
        assert_eq!(st.latest_ms, Some((AT_0340 + 1) * 1000));
        let s = store.resolve("NoaaRadar@1796442001").expect("a NOAA frame");
        let url = fill_url(&s.url, "en", 8, 54, 92, s.custom);
        assert!(url.contains("lockRasterIds%22%3A%5B2%2C3%5D"), "{url}");
        assert!(url.contains("bbox=-11584184.511%2C5479006.187%2C-11427641.477%2C5635549.221&"), "{url}");
        assert!(store.resolve("NoaaRadar@1796442000").is_none(), "not a raster time");
        // An older answer (a lagging server) or none keeps the list.
        store.note_noaa_catalog(Some(vec![r(1, "CONUS", AT_0340 - 464)]));
        store.note_noaa_catalog(None);
        assert_eq!(store.loop_status(&LoopSource::Noaa).frames_ms.len(), 2);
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
    fn every_address_is_its_services() {
        // Every server number {s} stands for (0-3), at a few tile levels.
        for l in LAYERS {
            for (x, y) in [(0, 0), (1, 0), (2, 0), (3, 0)] {
                let url = fill_url(l.url, "en", 2, x, y, false);
                assert!(l.service.allows(&url), "{}: {url} is not an address of {:?}", l.name, l.service);
            }
        }
        assert!(Service::FaaChart.allows(FAA_SECTIONAL_ITEM_URL));
        assert!(Service::IemRadar.allows(radar::IEM_LATEST_URL));
        assert!(Service::IemRadar.allows(&radar::iem_url(1_765_000_200).unwrap()));
        assert!(Service::NoaaRadar.allows(radar::NOAA_CATALOG_URL));
        assert!(Service::NoaaRadar.allows(&radar::noaa_url(&[1, 2])));
    }

    #[test]
    fn commercial_downloads_are_off_until_allowed_and_can_be_locked() {
        let _net = fresh_net_policy();
        let store = TileStore::new(std::env::temp_dir().join("mcs-tiles-policy-none"), "en");
        let google: Source = layer("GoogleSatelliteMap").unwrap().into();
        let osm: Source = layer("OpenStreetMap").unwrap().into();
        let (google, osm) = (&google, &osm);
        // Default: open layers download, Google / Bing don't.
        assert_eq!(
            store.tile_policy(),
            TilePolicy {
                commercial_downloads: false,
                locked_off: false
            }
        );
        assert!(store.may_download(osm));
        assert!(!store.may_download(google));
        assert!(store.set_commercial_downloads(true).unwrap().commercial_downloads);
        assert!(store.may_download(google));
        // Offline wins over everything.
        store.set_online(false);
        assert!(!store.may_download(google) && !store.may_download(osm));
        store.set_online(true);
        // The PC's policy: off, and the user can't turn it back on.
        store.lock_commercial_downloads();
        assert!(!store.may_download(google));
        assert_eq!(
            store.set_commercial_downloads(true).unwrap(),
            TilePolicy {
                commercial_downloads: false,
                locked_off: true
            }
        );
        assert!(!store.may_download(google));
        assert!(store.may_download(osm));
    }

    #[test]
    fn cached_commercial_tiles_are_shown_with_downloads_off() {
        let dir = std::env::temp_dir().join(format!("mcs-tiles-commercial-{}", std::process::id()));
        let tile_dir = dir.join("en").join("GoogleSatelliteMap").join("5").join("9");
        fs::create_dir_all(&tile_dir).unwrap();
        fs::write(tile_dir.join("7.jpg"), [0xFF, 0xD8, 0xFF, 7]).unwrap();
        let _net = fresh_net_policy();
        let store = TileStore::new(dir.clone(), "en");
        store.lock_commercial_downloads();
        assert_eq!(store.get("GoogleSatelliteMap", 5, 7, 9).expect("cached tile").bytes[3], 7);
        let _ = fs::remove_dir_all(dir);
    }

    /// The gate's settings are the process's: tests that change Google / Bing's take turns, each
    /// from no policy and the groups at their defaults.
    fn fresh_net_policy() -> std::sync::MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        net::config::set_policy(net::Policy::default());
        for g in COMMERCIAL_GROUPS {
            net::config::set_group(g, g.default_setting()).unwrap();
        }
        turn
    }

    fn server(id: &str, url: &str) -> CustomTileServer {
        CustomTileServer {
            id: id.into(),
            url: url.into(),
            max_zoom: 18,
            frame_loop: None,
        }
    }

    fn loop_server(id: &str, url: &str) -> CustomTileServer {
        let spec = LoopSpec {
            time_format: crate::frame_loop::TimeFormat::Iso,
            step_minutes: 10,
            frames: 6,
            delay_minutes: 15,
        };
        CustomTileServer {
            frame_loop: Some(spec),
            ..server(id, url)
        }
    }

    #[test]
    fn loop_servers_have_frame_layers_only() {
        assert!(loop_server("wx", "https://wms.example/?TIME={time}&BBOX={bbox}").check().is_ok());
        assert!(loop_server("wx", "https://t.example/{z}/{x}/{y}.png").check().is_err(), "no {{time}}");
        assert!(
            server("wx", "https://t.example/{time}/{z}/{x}/{y}.png").check().is_err(),
            "{{time}} without a loop"
        );
        let bad_spec = CustomTileServer {
            frame_loop: Some(LoopSpec {
                frames: 1,
                ..loop_server("a", "").frame_loop.unwrap()
            }),
            ..loop_server("wx", "https://t/{time}/{z}/{x}/{y}")
        };
        assert!(bad_spec.check().is_err());

        let store = TileStore::new(std::env::temp_dir().join("mcs-loop-unused"), "en");
        store
            .set_custom_servers(vec![loop_server("wx", "https://wms.example/?TIME={time}&BBOX={bbox}&L={z}")])
            .unwrap();
        assert!(store.resolve("Custom-wx").is_none(), "no layer without a frame");
        let s = store.resolve("Custom-wx@1796442000").expect("a frame");
        assert!(s.memory && s.custom && s.max_zoom == 18);
        assert_eq!(
            fill_url(&s.url, "en", 0, 0, 0, s.custom),
            "https://wms.example/?TIME=2026-12-05T03:40:00Z&BBOX=-20037508.343%2C-20037508.343%2C20037508.343%2C20037508.343&L=0"
        );
        assert!(store.resolve("Custom-wx@1796442300").is_none(), "off its 10-minute grid");
        assert!(store.resolve("Custom-other@1796442000").is_none());
        // Its frames come from the clock: 6 of them, 10 minutes apart, the newest 15 minutes ago or more.
        let st = store.loop_status(&LoopSource::Custom { id: "wx".into() });
        assert_eq!(st.frames_ms.len(), 6);
        assert!(st.frames_ms.windows(2).all(|w| w[1] - w[0] == 600_000));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
        assert!((15 * 60_000..25 * 60_000).contains(&(now - st.latest_ms.unwrap())));
        assert!(store.loop_status(&LoopSource::Custom { id: "none".into() }).frames_ms.is_empty());
    }

    /// An HTTP server on 127.0.0.1 answering `status` to every request; counts the requests.
    fn answering(status: u16) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        use std::sync::atomic::Ordering;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} No
Content-Length: 0
Connection: close

"
                );
            }
        });
        (format!("http://{addr}"), count)
    }

    #[test]
    fn a_loop_source_that_refuses_is_left_alone_for_a_while() {
        use std::sync::atomic::Ordering;
        let (url, asked) = answering(429);
        let store = TileStore::new(std::env::temp_dir().join("mcs-refused-unused"), "en");
        store
            .set_custom_servers(vec![loop_server("wx", &format!("{url}/{{time}}/{{z}}/{{x}}/{{y}}.png"))])
            .unwrap();
        let wx = LoopSource::Custom { id: "wx".into() };
        let frame = format!("Custom-wx@{}", store.loop_status(&wx).frames_ms[0] / 1000);
        assert!(store.get(&frame, 3, 1, 2).is_none());
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Refused: no more requests, for any of its frames, for a while.
        assert!(store.get(&frame, 3, 2, 2).is_none());
        let newest = format!("Custom-wx@{}", store.loop_status(&wx).latest_ms.unwrap() / 1000);
        assert!(store.get(&newest, 3, 1, 2).is_none());
        assert_eq!(asked.load(Ordering::SeqCst), 1, "not asked while refused");
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
        let left = store.loop_status(&wx).refused_until_ms.expect("refused") - now;
        let full = net::REFUSED_BACKOFF.as_millis() as i64;
        assert!((full - 10_000..=full).contains(&left), "{left}");
        // Other sources are still asked.
        assert_eq!(store.loop_status(&LoopSource::Custom { id: "other".into() }).refused_until_ms, None);
    }

    #[test]
    fn only_some_answers_are_refusals() {
        use std::sync::atomic::Ordering;
        // 403 from a user's server is a missing tile (S3-style), not a refusal; from a radar it is.
        let (url, asked) = answering(403);
        let store = TileStore::new(std::env::temp_dir().join("mcs-refused-unused"), "en");
        store
            .set_custom_servers(vec![loop_server("wx", &format!("{url}/{{time}}/{{z}}/{{x}}/{{y}}.png"))])
            .unwrap();
        let wx = LoopSource::Custom { id: "wx".into() };
        let frame = format!("Custom-wx@{}", store.loop_status(&wx).frames_ms[0] / 1000);
        assert!(store.get(&frame, 3, 1, 2).is_none());
        assert!(store.get(&frame, 3, 2, 2).is_none());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(store.loop_status(&wx).refused_until_ms, None);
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
            CustomTileServer {
                max_zoom: 23,
                ..server("ok", "https://t.example/{z}/{x}/{y}")
            },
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
        assert_eq!(
            fill_url("https://mt{s}.g/x={x}&y={y}&z={z}&hl={lang}", "en", 3, 2, 5, false),
            "https://mt3.g/x=2&y=5&z=3&hl=en"
        );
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
        store
            .set_custom_servers(vec![server("org-imagery", "https://imagery.example.org/{z}/{x}/{y}")])
            .unwrap();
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
    fn the_data_folder_never_depends_on_where_mcs_was_started() {
        let own = std::env::temp_dir().join("mcs-own-folder");
        assert_eq!(usual_data_dir(None, Some(own.clone())), own.join("data"));
        assert!(usual_data_dir(None, None).is_absolute());
        assert_eq!(usual_data_dir(Some(own.clone()), None), own.join("MCS"), "no Mission Planner there");
        assert_eq!(program_data().is_some(), cfg!(windows));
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
