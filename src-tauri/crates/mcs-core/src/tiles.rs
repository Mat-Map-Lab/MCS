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
use std::time::{Duration, Instant};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const OFFLINE_BACKOFF: Duration = Duration::from_secs(30);

/// A cached map layer. `name` is the GMap.NET folder name Mission Planner uses.
pub struct Layer {
    pub name: &'static str,
    url: &'static str,
    min_zoom: u32,
    max_zoom: u32,
}

/// Layers we know how to fetch. Names must match Mission Planner's cache folders.
pub const LAYERS: &[Layer] = &[
    Layer {
        name: "GoogleSatelliteMap",
        url: "https://mt{s}.google.com/vt/lyrs=s&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
    },
    Layer {
        name: "GoogleHybridMap",
        url: "https://mt{s}.google.com/vt/lyrs=h&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
    },
    Layer {
        name: "GoogleMap",
        url: "https://mt{s}.google.com/vt/lyrs=m&hl={lang}&x={x}&y={y}&z={z}",
        min_zoom: 0,
        max_zoom: 22,
    },
    Layer {
        name: "BingSatelliteMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/a{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        min_zoom: 1,
        max_zoom: 20,
    },
    Layer {
        name: "BingHybridMap",
        url: "https://ecn.t{s}.tiles.virtualearth.net/tiles/h{quadkey}.jpeg?g=4810&mkt={lang}&n=z",
        min_zoom: 1,
        max_zoom: 20,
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
        if let Ok(bytes) = fs::read(&path) {
            if !bytes.is_empty() {
                return Some(Tile { content_type: sniff(&bytes), bytes });
            }
        }
        let bytes = self.download(layer, z, x, y)?;
        // Write via a temp file so Mission Planner never sees a half-written tile.
        if let Some(dir) = path.parent() {
            if fs::create_dir_all(dir).is_ok() {
                let tmp = path.with_extension("part");
                if fs::write(&tmp, &bytes).is_ok() {
                    let _ = fs::rename(&tmp, &path);
                }
            }
        }
        Some(Tile { content_type: sniff(&bytes), bytes })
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
