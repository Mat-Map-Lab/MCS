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
/// Its name in the cache folder.
#[cfg(feature = "net")]
const MANIFEST_FILE: &str = "manifest.json.gz";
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
    // To the end of the stream: gzip's checksum comes after the list, and is checked only there.
    match d.deserialize_map(Top(keep)).and_then(|found| d.end().map(|()| found)) {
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
    let base = base?;
    let dir = base.join("MCS").join("firmware");
    let made = std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()));
    match made.and_then(|()| private(&base)) {
        Ok(()) => Some(dir),
        Err(e) => {
            log::warn!("firmware manifest: {e}; kept in memory only");
            None
        }
    }
}

/// Whether someone other than user `me` (or root) could rename what is in a folder with this owner,
/// group and mode. Writable by others is fine with the sticky bit (/tmp: only an entry's owner may
/// rename it). Writable by its group is fine when that is the user's own private group, which many
/// systems make with the user's number and let write by default.
#[cfg(all(feature = "net", unix))]
fn others_can_swap(uid: u32, gid: u32, mode: u32, me: u32) -> bool {
    let sticky = mode & 0o1000 != 0;
    let shared = mode & 0o002 != 0 || (mode & 0o020 != 0 && gid != me);
    (uid != me && uid != 0) || (shared && !sticky)
}

/// `base`/MCS and `base`/MCS/firmware are real folders of this user's that no one else can write
/// to (a shared `XDG_CACHE_HOME` such as /tmp, where another user could have made them first and
/// put a list there). Ones others could write to are closed to them, and a list already there is
/// dropped (it may not be MCS's). No folder above may let another user swap them for theirs.
#[cfg(all(feature = "net", unix))]
fn private(base: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    let real = base.canonicalize().map_err(|e| format!("{}: {e}", base.display()))?;
    for d in real.ancestors() {
        let m = std::fs::metadata(d).map_err(|e| format!("{}: {e}", d.display()))?;
        if others_can_swap(m.uid(), m.gid(), m.mode(), me) {
            return Err(format!("another user could replace what is in {}", d.display()));
        }
    }
    let mcs = base.join("MCS");
    let dir = mcs.join("firmware");
    let mut was_open = false;
    for d in [&mcs, &dir] {
        let m = std::fs::symlink_metadata(d).map_err(|e| format!("{}: {e}", d.display()))?;
        if !m.is_dir() || m.uid() != me {
            return Err(format!("{} is not a folder of this user's", d.display()));
        }
        if m.mode() & 0o022 != 0 {
            was_open = true;
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(m.mode() & 0o7777 & !0o022)).map_err(|e| format!("{}: {e}", d.display()))?;
        }
    }
    if was_open {
        let list = dir.join(MANIFEST_FILE);
        match std::fs::remove_file(&list) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", list.display())),
            _ => {}
        }
    }
    Ok(())
}

/// Windows: LOCALAPPDATA is the user's own (other users have no access to it).
#[cfg(all(feature = "net", not(unix)))]
fn private(_base: &std::path::Path) -> Result<(), String> {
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
/// What `read` makes of the manifest: the copy downloaded today, else downloaded now (the last
/// copy, however old, when the download fails). A copy `read` can't read (a damaged file) is
/// downloaded again at once. `read` may so run twice: it starts over each time.
pub fn with_cached<T>(read: impl Fn(&Manifest) -> Result<T, String>) -> Result<T, String> {
    read_or_refresh(&cached(false)?, || cached(true), read)
}

#[cfg(feature = "net")]
fn read_or_refresh<T>(list: &Manifest, refresh: impl FnOnce() -> Result<Manifest, String>, read: impl Fn(&Manifest) -> Result<T, String>) -> Result<T, String> {
    let error = match read(list) {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    log::warn!("{error}; downloading it again");
    match refresh() {
        // The same copy: the download failed (logged).
        Ok(new) if new.stamp != list.stamp => read(&new),
        _ => Err(error),
    }
}

#[cfg(feature = "net")]
/// The manifest ([`with_cached`]), downloaded even if today's copy is there when `refresh`. Kept
/// on disk in the user's cache folder, else in memory for this run.
fn cached(refresh: bool) -> Result<Manifest, String> {
    let path = cache_dir().map(|d| d.join(MANIFEST_FILE));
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
    if let Some(m) = last().filter(|m| !refresh && fresh(m)) {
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
    // By name whatever the case, then the exact name: one board's entries are together for dedup.
    let key = |b: &FirmwareBuild| (b.platform.to_lowercase(), b.platform.clone(), b.url.clone());
    out.sort_by_cached_key(key);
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

    #[test]
    fn one_build_per_board_whatever_the_case() {
        let entry = |platform: &str, url: &str| Entry {
            vehicletype: "Copter".into(),
            release: "OFFICIAL".into(),
            format: "apj".into(),
            board_id: Some(1),
            platform: platform.into(),
            url: url.into(),
            ..Entry::default()
        };
        let list = [entry("Board", "a"), entry("board", "b"), entry("Board", "c"), entry("Alpha", "d")];
        let got = autopilot_builds(
            |keep| {
                list.iter().cloned().for_each(keep);
                Ok(())
            },
            FirmwareVehicle::Copter,
            FirmwareRelease::Stable,
        )
        .unwrap();
        let names: Vec<_> = got.iter().map(|b| (b.platform.as_str(), b.url.as_str())).collect();
        assert_eq!(names, [("Alpha", "d"), ("Board", "a"), ("board", "b")]);
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut z, data).unwrap();
        z.finish().unwrap()
    }

    #[test]
    fn a_manifest_with_a_bad_checksum_is_refused() {
        let mut gz = gzip(format!("{MANIFEST}\n").as_bytes());
        assert!(scan(flate2::read::GzDecoder::new(&gz[..]), &mut |_| {}).is_ok());
        let crc = gz.len() - 8; // the trailer: CRC32, then the size
        gz[crc] ^= 1;
        assert!(scan(flate2::read::GzDecoder::new(&gz[..]), &mut |_| {}).is_err());
    }

    #[cfg(feature = "net")]
    #[test]
    fn a_damaged_copy_is_downloaded_again() {
        let held = |gz: Vec<u8>, age: u64| Manifest {
            stamp: SystemTime::UNIX_EPOCH + Duration::from_secs(age),
            copy: Held::Memory(std::sync::Arc::new(gz)),
        };
        let count = |m: &Manifest| {
            let mut n = 0;
            m.scan(&mut |_| n += 1)?;
            Ok(n)
        };
        let whole = gzip(MANIFEST.as_bytes());
        let good = held(whole.clone(), 2);
        let damaged = held(whole[..whole.len() / 2].to_vec(), 1);
        let n = read_or_refresh(&good, || panic!("a copy that reads is not downloaded again"), count).unwrap();
        assert!(n > 0);
        assert_eq!(read_or_refresh(&damaged, || Ok(good.clone()), count), Ok(n));
        // Offline (the last copy again, or none): the reason it can't be read.
        for refreshed in [Ok(damaged.clone()), Err("offline".to_string())] {
            assert!(read_or_refresh(&damaged, || refreshed, count).unwrap_err().contains("firmware manifest"));
        }
    }

    #[cfg(all(feature = "net", unix))]
    #[test]
    fn who_can_swap_the_cache_folder() {
        let me = 1000;
        for (uid, gid, mode, swap) in [
            (me, me, 0o700, false),
            (0, 0, 0o755, false),
            (me, me, 0o775, false),  // the user's private group
            (me, 50, 0o750, false),  // a shared group that can only read
            (me, 50, 0o770, true),   // a shared group that can write
            (0, 50, 0o775, true),    // the same, in root's folder
            (me, 50, 0o1770, false), // with the sticky bit
            (0, 0, 0o1777, false),   // /tmp
            (0, 0, 0o777, true),
            (1001, 1001, 0o755, true), // another user's folder
            (1001, 1001, 0o1777, true),
        ] {
            assert_eq!(others_can_swap(uid, gid, mode, me), swap, "{uid} {gid} {mode:o}");
        }
    }

    #[cfg(all(feature = "net", unix))]
    #[test]
    fn the_cache_folder_is_only_this_users() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("mcs-firmware-private-{}", std::process::id()));
        let dir = base.join("MCS").join("firmware");
        let mode = |p: &std::path::Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        for d in [&base, &base.join("MCS"), &dir] {
            mode(d, 0o700);
        }
        let list = dir.join(MANIFEST_FILE);
        std::fs::write(&list, b"ours").unwrap();
        private(&base).unwrap();
        assert!(list.exists(), "a folder that was closed keeps its list");
        // Others could write there: closed to them, and what is in it is not trusted.
        mode(&dir, 0o777);
        private(&base).unwrap();
        assert!(!list.exists());
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o755);
        // Others could swap the whole MCS folder, unless the sticky bit stops them.
        mode(&base, 0o777);
        assert!(private(&base).unwrap_err().contains("another user could replace"));
        mode(&base, 0o1777);
        private(&base).unwrap();
        std::fs::remove_dir_all(&base).ok();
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
