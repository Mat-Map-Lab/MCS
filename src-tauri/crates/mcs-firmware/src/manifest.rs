//! ArduPilot's firmware manifest (https://firmware.ardupilot.org/manifest.json.gz): every published
//! build. Keys and values as `Tools/scripts/generate_manifest.py` writes them: `vehicletype`
//! (Copter, Plane, Rover, Sub, Blimp, AntennaTracker, AP_Periph), `platform` (the board),
//! `mav-type` (HELICOPTER for a Copter heli build), `mav-firmware-version-type` (OFFICIAL from
//! stable/, BETA, DEV from latest/, STABLE-x.y.z from versioned folders), `format` (apj, bin…),
//! `board_id` (an .apj's, as an integer), `url`, `git-sha`, `mav-firmware-version`, `brand_name`.
//!
//! With the `net` feature (the app; not the mcs-flash tool, which never goes online): the manifest
//! is cached a day in `%LOCALAPPDATA%\MCS\firmware` (off Windows the user's cache folder, used only
//! when no other user can write to it; with no such folder it is kept in memory for the run; the
//! last copy, however old, is used when offline). It is ~90 MB of JSON, so it is read as a stream,
//! keeping only what a caller asks for. Shared by flight-controller flashing and DroneCAN node updates.

use std::io::Read;
#[cfg(feature = "net")]
use std::path::PathBuf;
#[cfg(feature = "net")]
use std::time::{Duration, SystemTime};

#[cfg(feature = "net")]
use mcs_net::{self as net, Service};
use serde::{Deserialize, Serialize};

#[cfg(feature = "net")]
use crate::apj::{Apj, MAX_IMAGE};

pub const MANIFEST_URL: &str = "https://firmware.ardupilot.org/manifest.json.gz";
/// How long a downloaded manifest is used before it is fetched again.
#[cfg(feature = "net")]
const FRESH: Duration = Duration::from_secs(86_400);

/// One entry of the manifest, with the keys MCS reads.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub vehicletype: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default, rename = "git-sha")]
    pub git_sha: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub format: String,
    #[serde(default, rename = "mav-type")]
    pub mav_type: String,
    /// "OFFICIAL", "BETA", "DEV", "STABLE-4.5.7", "DIRTY".
    #[serde(default, rename = "mav-firmware-version-type")]
    pub release: String,
    #[serde(default, rename = "mav-firmware-version")]
    pub version: String,
    /// An integer in .apj entries; anything else is read as none.
    #[serde(default, deserialize_with = "lenient_u32")]
    pub board_id: Option<u32>,
    /// Text; anything else is read as none (an odd entry must not make the whole list unreadable).
    #[serde(default, deserialize_with = "lenient_string")]
    pub brand_name: Option<String>,
}

fn lenient_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        Text(String),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Any::deserialize(d)? {
        Any::Text(s) => Some(s),
        Any::Other(_) => None,
    })
}

fn lenient_u32<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        Num(u64),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Any::deserialize(d)? {
        Any::Num(n) => u32::try_from(n).ok(),
        Any::Other(_) => None,
    })
}

/// Reads a manifest (unpacked) as a stream, handing each entry to `keep`.
pub fn scan(json: impl Read, keep: &mut dyn FnMut(Entry)) -> Result<(), String> {
    use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

    struct List<'a>(&'a mut dyn FnMut(Entry));
    impl<'de> Visitor<'de> for List<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list of firmware")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            while let Some(e) = seq.next_element::<Entry>()? {
                (self.0)(e);
            }
            Ok(())
        }
    }
    impl<'de> DeserializeSeed<'de> for List<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
            d.deserialize_seq(self)
        }
    }
    struct Top<'a>(&'a mut dyn FnMut(Entry));
    impl<'de> Visitor<'de> for Top<'_> {
        type Value = bool;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a firmware manifest")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<bool, A::Error> {
            let mut found = false;
            while let Some(k) = map.next_key::<String>()? {
                if k == "firmware" {
                    map.next_value_seed(List(&mut *self.0))?;
                    found = true;
                } else {
                    map.next_value::<de::IgnoredAny>()?;
                }
            }
            Ok(found)
        }
    }
    let mut d = serde_json::Deserializer::from_reader(std::io::BufReader::new(json));
    match d.deserialize_map(Top(keep)) {
        Ok(true) => Ok(()),
        Ok(false) => Err("firmware manifest: no firmware list".into()),
        Err(e) => Err(format!("firmware manifest: {e}")),
    }
}

/// The user's own folder for it, made if missing: the list says which firmware is offered, so it
/// is kept only where no other user can write (off Windows there is no LOCALAPPDATA, and the temp
/// folder is shared). None when there is no such folder: then the list is kept in memory only.
#[cfg(feature = "net")]
fn cache_dir() -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };
    let dir = base?.join("MCS").join("firmware");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("firmware manifest: {}: {e}; kept in memory only", dir.display());
        return None;
    }
    match private(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            log::warn!("firmware manifest: {e}; kept in memory only");
            None
        }
    }
}

/// `dir` and the MCS folder above it are real folders of this user's that no one else can write
/// to (a shared `XDG_CACHE_HOME` such as /tmp, where another user could have made them first and
/// put a list there). Folders MCS just made are closed to others here.
#[cfg(all(feature = "net", unix))]
fn private(dir: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    for d in [dir.parent().unwrap_or(dir), dir] {
        let m = std::fs::symlink_metadata(d).map_err(|e| format!("{}: {e}", d.display()))?;
        if !m.is_dir() || m.uid() != me {
            return Err(format!("{} is not a folder of this user's", d.display()));
        }
        if m.mode() & 0o022 != 0 {
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(m.mode() & 0o7777 & !0o022)).map_err(|e| format!("{}: {e}", d.display()))?;
        }
    }
    Ok(())
}

/// Windows: LOCALAPPDATA is the user's own (other users have no access to it).
#[cfg(all(feature = "net", not(unix)))]
fn private(_dir: &std::path::Path) -> Result<(), String> {
    Ok(())
}

/// A copy of the manifest (gzip), on disk or, when there is no folder to keep it in, in memory.
#[cfg(feature = "net")]
#[derive(Clone)]
pub struct Manifest {
    /// When it was downloaded: changes only when another copy replaces it.
    pub stamp: SystemTime,
    copy: Held,
}

#[cfg(feature = "net")]
#[derive(Clone)]
enum Held {
    File(PathBuf),
    Memory(std::sync::Arc<Vec<u8>>),
}

#[cfg(feature = "net")]
impl Manifest {
    /// Reads it as a stream, keeping what `keep` asks for.
    pub fn scan(&self, keep: &mut dyn FnMut(Entry)) -> Result<(), String> {
        match &self.copy {
            Held::File(path) => {
                let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
                scan(flate2::read::GzDecoder::new(f), keep)
            }
            Held::Memory(gz) => scan(flate2::read::GzDecoder::new(&gz[..]), keep),
        }
    }
}

/// The copy downloaded this run when it could not be kept on disk.
#[cfg(feature = "net")]
static IN_MEMORY: std::sync::Mutex<Option<Manifest>> = std::sync::Mutex::new(None);

#[cfg(feature = "net")]
/// The manifest: the copy downloaded today, else downloaded now (the last copy, however old, when
/// the download fails). Kept on disk in the user's cache folder, else in memory for this run.
pub fn cached() -> Result<Manifest, String> {
    let path = cache_dir().map(|d| d.join("manifest.json.gz"));
    let on_disk = || {
        let p = path.as_ref()?;
        let stamp = std::fs::metadata(p).ok()?.modified().ok()?;
        Some(Manifest {
            stamp,
            copy: Held::File(p.clone()),
        })
    };
    let in_memory = || IN_MEMORY.lock().unwrap_or_else(|p| p.into_inner()).clone();
    // The newest of the two (memory holds one only when the disk copy could not be written).
    let last = || match (on_disk(), in_memory()) {
        (Some(d), Some(m)) => Some(if m.stamp > d.stamp { m } else { d }),
        (d, m) => d.or(m),
    };
    let fresh = |m: &Manifest| SystemTime::now().duration_since(m.stamp).is_ok_and(|age| age < FRESH);
    if let Some(m) = last().filter(fresh) {
        return Ok(m);
    }
    match net::get(Service::ArduPilotFirmware, MANIFEST_URL).limit(64 << 20).bytes() {
        Ok(gz) => {
            // Used only if it reads (a captive portal page must not replace a good copy).
            let mut n = 0usize;
            if scan(flate2::read::GzDecoder::new(&gz[..]), &mut |_| n += 1).is_ok() && n > 0 {
                if let Some(p) = &path {
                    match replace(p, &gz) {
                        Ok(()) => {
                            if let Some(m) = on_disk() {
                                return Ok(m);
                            }
                        }
                        Err(e) => log::warn!("firmware manifest: could not cache it ({e}); kept in memory only"),
                    }
                }
                let m = Manifest {
                    stamp: SystemTime::now(),
                    copy: Held::Memory(std::sync::Arc::new(gz.to_vec())),
                };
                *IN_MEMORY.lock().unwrap_or_else(|p| p.into_inner()) = Some(m.clone());
                return Ok(m);
            }
            last().ok_or_else(|| "ArduPilot firmware manifest: the download is not a firmware list".into())
        }
        Err(e) => match last() {
            Some(m) => {
                log::warn!("firmware manifest: {e}; using the last copy");
                Ok(m)
            }
            None => Err(format!("ArduPilot firmware manifest: {e}")),
        },
    }
}

#[cfg(feature = "net")]
/// Writes `data` to a file of its own beside `path`, then puts it in `path`'s place. The temporary
/// name is claimed by creating it (it fails if anything is there, a link included), so two
/// downloads at once never write into the same file.
fn replace(path: &std::path::Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    for _ in 0..100 {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("{}-{n}.part", std::process::id()));
        let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", tmp.display())),
        };
        let r = f.write_all(data).and_then(|_| f.sync_all());
        drop(f);
        return match r.and_then(|_| std::fs::rename(&tmp, path)) {
            Ok(()) => Ok(()),
            Err(e) => {
                std::fs::remove_file(&tmp).ok();
                Err(format!("{}: {e}", path.display()))
            }
        };
    }
    Err(format!("{}: no free temporary name", path.display()))
}

#[cfg(feature = "net")]
/// Scans the cached (or downloaded) manifest.
pub fn scan_cached(keep: &mut dyn FnMut(Entry)) -> Result<(), String> {
    cached()?.scan(keep)
}

/// Which firmware a flight controller runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum FirmwareVehicle {
    Copter,
    /// Traditional helicopter (a Copter build for heli frames).
    Heli,
    Plane,
    Rover,
    Sub,
    Blimp,
    AntennaTracker,
}

/// Which release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum FirmwareRelease {
    /// The current stable release (manifest "OFFICIAL").
    Stable,
    Beta,
    /// Built from the development branch (manifest "DEV", the latest/ folder).
    Dev,
}

/// A published autopilot build (.apj) for one board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FirmwareBuild {
    /// The board's name, e.g. "CubeOrange".
    pub platform: String,
    pub board_id: u32,
    pub brand_name: Option<String>,
    /// "4.6.2"; empty when the manifest gives none.
    pub version: String,
    pub git_sha: String,
    pub url: String,
}

/// The vehicle and release of an entry, if it is one MCS offers.
fn classify(e: &Entry) -> Option<(FirmwareVehicle, FirmwareRelease)> {
    let vehicle = match e.vehicletype.as_str() {
        "Copter" if e.mav_type == "HELICOPTER" => FirmwareVehicle::Heli,
        "Copter" => FirmwareVehicle::Copter,
        "Plane" => FirmwareVehicle::Plane,
        "Rover" => FirmwareVehicle::Rover,
        "Sub" => FirmwareVehicle::Sub,
        "Blimp" => FirmwareVehicle::Blimp,
        "AntennaTracker" => FirmwareVehicle::AntennaTracker,
        _ => return None,
    };
    let release = match e.release.as_str() {
        "OFFICIAL" => FirmwareRelease::Stable,
        "BETA" => FirmwareRelease::Beta,
        "DEV" => FirmwareRelease::Dev,
        _ => return None,
    };
    Some((vehicle, release))
}

/// The .apj builds of `vehicle` / `release` in a manifest scan, one per board, by board name.
pub fn autopilot_builds(
    scan_fn: impl FnOnce(&mut dyn FnMut(Entry)) -> Result<(), String>,
    vehicle: FirmwareVehicle,
    release: FirmwareRelease,
) -> Result<Vec<FirmwareBuild>, String> {
    let mut out: Vec<FirmwareBuild> = Vec::new();
    scan_fn(&mut |e| {
        if e.format != "apj" || e.url.is_empty() || e.platform.is_empty() || classify(&e) != Some((vehicle, release)) {
            return;
        }
        let Some(board_id) = e.board_id else { return };
        out.push(FirmwareBuild {
            platform: e.platform,
            board_id,
            brand_name: e.brand_name,
            version: e.version,
            git_sha: e.git_sha,
            url: e.url,
        });
    })?;
    out.sort_by(|a, b| a.platform.to_lowercase().cmp(&b.platform.to_lowercase()).then(a.url.cmp(&b.url)));
    out.dedup_by(|a, b| a.platform == b.platform);
    Ok(out)
}

#[cfg(feature = "net")]
/// Downloads a published .apj and checks it is the build the manifest described (its board id).
pub fn download(build: &FirmwareBuild) -> Result<Apj, String> {
    let data = net::get(Service::ArduPilotFirmware, &build.url)
        .limit(MAX_IMAGE * 2)
        .bytes()
        .map_err(|e| format!("{}: {e}", build.url))?;
    let apj = Apj::parse(&data).map_err(|e| format!("{}: {e}", build.url))?;
    if apj.board_id != build.board_id {
        return Err(format!(
            "{}: the file is for board id {}, the firmware list says {}",
            build.url, apj.board_id, build.board_id
        ));
    }
    Ok(apj)
}

/// Where ArduPilot publishes every board's bootloader: `<platform>_bl.bin`, the file its DFU
/// instructions write at 0x08000000 (https://ardupilot.org/dev/docs/using-DFU-to-load-bootloader.html).
pub const BOOTLOADERS_URL: &str = "https://firmware.ardupilot.org/Tools/Bootloaders/";

/// The URL of `platform`'s published bootloader; None for a name that isn't a board's (only
/// letters, digits, '-' and '_', as in the manifest's platform names).
pub fn bootloader_url(platform: &str) -> Option<String> {
    let ok = !platform.is_empty() && platform.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| format!("{BOOTLOADERS_URL}{platform}_bl.bin"))
}

/// Downloads `platform`'s published bootloader and checks it is one ([`crate::dfu::check_image`]).
#[cfg(feature = "net")]
pub fn download_bootloader(platform: &str) -> Result<Vec<u8>, String> {
    let url = bootloader_url(platform).ok_or_else(|| format!("{platform:?} is not a board name"))?;
    let data = net::get(Service::ArduPilotFirmware, &url)
        .limit(crate::dfu::MAX_BOOTLOADER as u64 * 2)
        .bytes()
        .map_err(|e| format!("{url}: {e} (ArduPilot may publish no bootloader for {platform})"))?;
    crate::dfu::check_image(&data).map_err(|e| format!("{url}: {e}"))?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootloader_urls() {
        assert_eq!(
            bootloader_url("CubeOrange").as_deref(),
            Some("https://firmware.ardupilot.org/Tools/Bootloaders/CubeOrange_bl.bin")
        );
        assert_eq!(
            bootloader_url("AET-H743-Basic").as_deref(),
            Some("https://firmware.ardupilot.org/Tools/Bootloaders/AET-H743-Basic_bl.bin")
        );
        assert!(bootloader_url("../x").is_none());
        assert!(bootloader_url("").is_none());
    }

    const MANIFEST: &str = r#"{"format-version": "1.0.0", "firmware": [
        {"vehicletype": "Copter", "platform": "CubeOrange", "mav-type": "Copter", "mav-firmware-version-type": "OFFICIAL", "format": "apj", "board_id": 140, "url": "https://firmware.ardupilot.org/Copter/stable/CubeOrange/arducopter.apj", "mav-firmware-version": "4.6.2", "git-sha": "abc", "brand_name": "CubePilot Cube Orange"},
        {"vehicletype": "Copter", "platform": "CubeOrange", "mav-type": "Copter", "mav-firmware-version-type": "OFFICIAL", "format": "hex", "url": "https://firmware.ardupilot.org/Copter/stable/CubeOrange/arducopter.hex"},
        {"vehicletype": "Copter", "platform": "CubeOrange", "mav-type": "HELICOPTER", "mav-firmware-version-type": "OFFICIAL", "format": "apj", "board_id": 140, "url": "https://firmware.ardupilot.org/Copter/stable/CubeOrange-heli/arducopter-heli.apj"},
        {"vehicletype": "Copter", "platform": "MatekH743", "mav-type": "Copter", "mav-firmware-version-type": "BETA", "format": "apj", "board_id": 1013, "url": "https://firmware.ardupilot.org/Copter/beta/MatekH743/arducopter.apj"},
        {"vehicletype": "Copter", "platform": "Pixhawk1", "mav-type": "Copter", "mav-firmware-version-type": "STABLE-4.5.7", "format": "apj", "board_id": 9, "url": "https://firmware.ardupilot.org/Copter/stable-4.5.7/Pixhawk1/arducopter.apj"},
        {"vehicletype": "Copter", "platform": "NoBoardId", "mav-type": "Copter", "mav-firmware-version-type": "OFFICIAL", "format": "apj", "url": "https://firmware.ardupilot.org/Copter/stable/NoBoardId/arducopter.apj"},
        {"vehicletype": "AP_Periph", "platform": "MatekL431-GPS", "mav-type": "CAN_PERIPHERAL", "mav-firmware-version-type": "OFFICIAL", "format": "bin", "url": "x"},
        {"vehicletype": "Plane", "board_id": "not a number", "brand_name": 7}
    ]}"#;

    fn builds(v: FirmwareVehicle, r: FirmwareRelease) -> Vec<FirmwareBuild> {
        autopilot_builds(|keep| scan(MANIFEST.as_bytes(), keep), v, r).unwrap()
    }

    #[test]
    fn picks_apj_builds_by_vehicle_and_release() {
        let c = builds(FirmwareVehicle::Copter, FirmwareRelease::Stable);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!((c[0].platform.as_str(), c[0].board_id, c[0].version.as_str()), ("CubeOrange", 140, "4.6.2"));
        let h = builds(FirmwareVehicle::Heli, FirmwareRelease::Stable);
        assert!(h.len() == 1 && h[0].url.contains("-heli"), "{h:?}");
        let b = builds(FirmwareVehicle::Copter, FirmwareRelease::Beta);
        assert_eq!(b[0].platform, "MatekH743");
        assert!(
            builds(FirmwareVehicle::Plane, FirmwareRelease::Stable).is_empty(),
            "a board id that is not a number counts as none"
        );
    }

    #[cfg(feature = "net")]
    #[test]
    fn cache_writes_never_share_a_file() {
        let dir = std::env::temp_dir().join(format!("mcs-firmware-cache-{}", std::process::id()));
        let path = dir.join("manifest.json.gz");
        // A leftover (or planted) temporary file of the old fixed name is left alone.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path.with_extension("part"), b"other").unwrap();
        std::thread::scope(|s| {
            for i in 0..8u8 {
                let path = &path;
                // Windows may refuse a rename while another is replacing the file: that one is not cached.
                s.spawn(move || replace(path, &vec![i; 100_000]).ok());
            }
        });
        let got = std::fs::read(&path).unwrap();
        assert!(got.len() == 100_000 && got.iter().all(|&b| b == got[0]), "one writer's bytes, whole");
        assert_eq!(std::fs::read(path.with_extension("part")).unwrap(), b"other");
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 2, "no temporary files left: {left:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_page_that_is_not_a_manifest_is_refused() {
        assert!(scan(&b"<html>captive portal</html>"[..], &mut |_| {}).is_err());
        assert!(scan(&br#"{"other": 1}"#[..], &mut |_| {}).is_err());
    }
}
