//! Parameter documentation (display name, description, units, range, options, bitmask…) for
//! ArduPilot vehicles. MCS does not ship this data (it is ArduPilot's, GPL); it reads it from:
//!   1. ArduPilot's documentation for the vehicle's own release
//!      (autotest.ardupilot.org/Parameters/versioned/<Plane>/stable-x.y.z/apm.pdef.xml), chosen
//!      from the version the vehicle reports (`firmware_version`): the same release, else the
//!      nearest published one of its series. Cached in `%LOCALAPPDATA%\MCS\params\<Plane>\` for
//!      good (a release's documentation never changes), with the server's release list
//!      (`releases.txt`, read again after a week);
//!   2. ArduPilot's latest documentation (autotest.ardupilot.org/Parameters/<Vehicle>/
//!      apm.pdef.xml), for development builds, unknown versions or when no release is available;
//!      cached in `%LOCALAPPDATA%\MCS\params\` and downloaded again after a week;
//!   3. Mission Planner's installed copy (ParameterMetaData.xml / ParameterMetaDataBackup.xml), so
//!      air-gapped PCs with Mission Planner still get descriptions.
//! Offline, the best copy this PC has is used. SETTINGS > Online services downloads releases ahead of time,
//! and UI profiles can carry the files to another PC (`export` / `import`). [`MetaSet`] says which
//! documentation was used, so the UI can tell the user. Both XML formats are parsed here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use mcs_vehicle::firmware_version::{FirmwareVersion, ReleaseType};
use mcs_vehicle::modes::Firmware;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamMeta {
    pub display_name: String,
    pub description: String,
    pub units: String,
    /// Inclusive limits, if documented.
    pub range: Option<(f64, f64)>,
    pub increment: Option<f64>,
    /// Allowed values and their labels (shown as a drop-down).
    pub values: Vec<(f64, String)>,
    /// Bit number → label (shown as check boxes).
    pub bitmask: Vec<(u32, String)>,
    pub read_only: bool,
    pub reboot_required: bool,
    /// "Standard" or "Advanced".
    pub user: String,
}

/// How well a documentation set matches the vehicle's firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DocsMatch {
    /// ArduPilot's documentation for exactly the vehicle's release.
    Exact,
    /// For the nearest published release of the same series: the vehicle's release isn't
    /// published (yet), or it runs a beta / release candidate of it.
    Closest,
    /// ArduPilot's latest (development) documentation: the vehicle's version is unknown, it runs
    /// a development build, or no release of its series is available.
    Latest,
    /// Mission Planner's installed copy (offline, nothing downloaded).
    MissionPlanner,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaSet {
    /// Where the descriptions came from, for the UI ("ArduPilot 4.5.7", "Mission Planner").
    pub source: String,
    pub docs_match: DocsMatch,
    /// The release the documentation is for ("4.5.7"); None for the latest / Mission Planner's.
    pub docs_version: Option<String>,
    /// The vehicle's version as it reported it ("4.5.7", "4.6.0-beta"); None when unknown.
    pub vehicle_version: Option<String>,
    /// When the file was downloaded (YYYY-MM-DD).
    pub file_date: String,
    pub params: HashMap<String, ParamMeta>,
}

/// One vehicle type's documentation available for offline use (SETTINGS > Online services).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocsCatalog {
    pub firmware: Firmware,
    /// Date of this PC's copy of the latest documentation; None if it has none.
    pub latest_date: Option<String>,
    /// Published releases (from the server's list, plus any this PC has), newest first.
    pub releases: Vec<DocsRelease>,
    /// False when the server's list couldn't be read (offline): only this PC's copies are shown.
    pub listed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocsRelease {
    pub version: String,
    /// This PC has it.
    pub cached: bool,
}

/// A documentation file carried in a UI profile: gzip-compressed apm.pdef.xml, base64.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocsFile {
    pub firmware: Firmware,
    /// The release ("4.5.7"); None for the latest documentation.
    pub version: Option<String>,
    /// When it was downloaded (YYYY-MM-DD).
    pub date: String,
    pub data: String,
}

/// The latest documentation is downloaded again after this long; a release's never changes.
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const SERVER: &str = "https://autotest.ardupilot.org/Parameters";

/// ArduPilot's name for the vehicle in apm.pdef.xml / autotest URLs.
fn pdef_vehicle(fw: Firmware) -> Option<&'static str> {
    match fw {
        Firmware::ArduPlane => Some("ArduPlane"),
        Firmware::ArduCopter => Some("ArduCopter"),
        Firmware::ArduRover => Some("Rover"),
        Firmware::ArduSub => Some("ArduSub"),
        _ => None,
    }
}

/// The folder name of the vehicle's per-release documentation on the server
/// (`versioned/<family>/stable-x.y.z/`). Helicopters use Copter's (it has the H_ parameters).
fn release_family(fw: Firmware) -> Option<&'static str> {
    match fw {
        Firmware::ArduPlane => Some("Plane"),
        Firmware::ArduCopter => Some("Copter"),
        Firmware::ArduRover => Some("Rover"),
        Firmware::ArduSub => Some("Sub"),
        _ => None,
    }
}

/// Vehicle types with ArduPilot documentation.
pub const DOCUMENTED: [Firmware; 4] = [Firmware::ArduPlane, Firmware::ArduCopter, Firmware::ArduRover, Firmware::ArduSub];

/// Mission Planner's section names for the vehicle.
fn mp_sections(fw: Firmware) -> &'static [&'static str] {
    match fw {
        Firmware::ArduPlane => &["ArduPlane"],
        Firmware::ArduCopter => &["ArduCopter2", "ArduCopter"],
        Firmware::ArduRover => &["ArduRover", "APMrover2", "Rover"],
        Firmware::ArduSub => &["ArduSub"],
        _ => &[],
    }
}

pub fn default_cache_dir() -> PathBuf {
    mcs_util::app_dir::app_dir().unwrap_or_else(|| std::env::temp_dir().join("MCS")).join("params")
}

fn mission_planner_files() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        v.push(PathBuf::from(profile).join("Documents").join("Mission Planner").join("ParameterMetaData.xml"));
    }
    for pf in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(dir) = std::env::var_os(pf) {
            let mp = PathBuf::from(dir).join("Mission Planner");
            v.push(mp.join("ParameterMetaData.xml"));
            v.push(mp.join("ParameterMetaDataBackup.xml"));
        }
    }
    v
}

fn modified_date(path: &Path) -> String {
    let Ok(t) = std::fs::metadata(path).and_then(|m| m.modified()) else {
        return String::new();
    };
    let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = secs / 86_400 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

type Release = (u8, u8, u8);

fn parse_release(s: &str) -> Option<Release> {
    let mut it = s.trim().split('.').map(|n| n.parse::<u8>().ok());
    let r = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(r)
}

fn release_text(r: Release) -> String {
    format!("{}.{}.{}", r.0, r.1, r.2)
}

/// `<cache>\<ArduPlane>.apm.pdef.xml`: the latest documentation (as before releases were kept).
fn latest_path(cache_dir: &Path, vehicle: &str) -> PathBuf {
    cache_dir.join(format!("{vehicle}.apm.pdef.xml"))
}

/// `<cache>\<Plane>\4.5.7.apm.pdef.xml`: one release's documentation, kept for good.
fn release_path(cache_dir: &Path, family: &str, r: Release) -> PathBuf {
    cache_dir.join(family).join(format!("{}.apm.pdef.xml", release_text(r)))
}

/// Releases this PC has documentation for.
fn cached_releases(cache_dir: &Path, family: &str) -> Vec<Release> {
    let Ok(entries) = std::fs::read_dir(cache_dir.join(family)) else {
        return Vec::new();
    };
    let mut v: Vec<Release> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| parse_release(e.file_name().to_str()?.strip_suffix(".apm.pdef.xml")?))
        .collect();
    v.sort();
    v
}

/// Releases with documentation on the server, from its `versioned/<family>/` page: saved in
/// `<cache>\<family>\releases.txt` and read again after a week. Offline, the saved list (however
/// old); `None` if there is none.
fn server_releases(cache_dir: &Path, family: &str, online: bool) -> Option<Vec<Release>> {
    let path = cache_dir.join(family).join("releases.txt");
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .map(|t| t.elapsed().map(|e| e < MAX_AGE).unwrap_or(true))
        .unwrap_or(false);
    if online && !fresh {
        match get_text(&format!("{SERVER}/versioned/{family}/"), 8 << 20) {
            Ok(html) => {
                let list = parse_release_links(&html);
                if !list.is_empty() {
                    let text: String = list.iter().map(|r| release_text(*r) + "\n").collect();
                    let _ = write_atomic(&path, text.as_bytes());
                }
            }
            Err(e) => log::info!("parameter documentation release list for {family}: {e}"),
        }
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let mut list: Vec<Release> = text.lines().filter_map(parse_release).collect();
    list.sort();
    (!list.is_empty()).then_some(list)
}

/// `href="stable-4.5.7/"` links in a server folder page.
fn parse_release_links(html: &str) -> Vec<Release> {
    let mut out: Vec<Release> = html
        .split("href=\"")
        .skip(1)
        .filter_map(|rest| parse_release(rest.split('"').next()?.strip_prefix("stable-")?.strip_suffix('/')?))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The documented release to use for a vehicle version among `available` (sorted), and how well
/// it matches: the same release (official builds only), else the nearest of the same series
/// (major.minor), preferring the newest one not after it. Development builds: none.
fn pick_release(available: &[Release], v: &FirmwareVersion) -> Option<(Release, DocsMatch)> {
    if matches!(v.release, ReleaseType::Dev | ReleaseType::Alpha) {
        return None;
    }
    let want = v.triple();
    if v.release == ReleaseType::Official && available.contains(&want) {
        return Some((want, DocsMatch::Exact));
    }
    let series: Vec<Release> = available.iter().copied().filter(|r| (r.0, r.1) == (want.0, want.1)).collect();
    let not_after = series.iter().copied().filter(|r| *r <= want).max();
    not_after.or_else(|| series.iter().copied().min()).map(|r| (r, DocsMatch::Closest))
}

/// Load documentation for a vehicle (blocking: may download ~3 MB). `version`: the vehicle's
/// firmware version, if known. `online` = try the internet.
pub fn load(fw: Firmware, version: Option<&FirmwareVersion>, cache_dir: &Path, online: bool) -> Result<MetaSet, String> {
    let Some(vehicle) = pdef_vehicle(fw) else {
        return Err("parameter descriptions are only available for ArduPilot vehicles".into());
    };
    let vehicle_version = version.map(|v| v.label());
    if let (Some(v), Some(family)) = (version, release_family(fw)) {
        let cached = cached_releases(cache_dir, family);
        let mut available = server_releases(cache_dir, family, online).unwrap_or_default();
        available.extend(&cached);
        available.sort();
        available.dedup();
        // The best release overall (downloaded if needed), else the best this PC has.
        let candidates = [pick_release(&available, v), pick_release(&cached, v)];
        for (r, how) in candidates.into_iter().flatten() {
            let path = release_path(cache_dir, family, r);
            if !path.is_file() && online {
                if let Err(e) = download_release_file(family, r, vehicle, &path) {
                    log::info!("parameter documentation {family} {}: {e}", release_text(r));
                }
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(params) = parse_pdef(&text, vehicle) {
                    if !params.is_empty() {
                        return Ok(MetaSet {
                            source: format!("ArduPilot {}", release_text(r)),
                            docs_match: how,
                            docs_version: Some(release_text(r)),
                            vehicle_version,
                            file_date: modified_date(&path),
                            params,
                        });
                    }
                }
            }
        }
    }

    let cached = latest_path(cache_dir, vehicle);
    let fresh = std::fs::metadata(&cached)
        .and_then(|m| m.modified())
        .map(|t| t.elapsed().map(|e| e < MAX_AGE).unwrap_or(true))
        .unwrap_or(false);
    if online && !fresh {
        if let Err(e) = download_latest_file(vehicle, &cached) {
            log::info!("parameter descriptions download failed: {e}");
        }
    }
    if let Ok(text) = std::fs::read_to_string(&cached) {
        if let Ok(params) = parse_pdef(&text, vehicle) {
            if !params.is_empty() {
                return Ok(MetaSet {
                    source: "ArduPilot (latest)".into(),
                    docs_match: DocsMatch::Latest,
                    docs_version: None,
                    vehicle_version,
                    file_date: modified_date(&cached),
                    params,
                });
            }
        }
    }
    for path in mission_planner_files() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if let Ok(params) = parse_mission_planner(&text, mp_sections(fw)) {
            if !params.is_empty() {
                return Ok(MetaSet {
                    source: "Mission Planner".into(),
                    docs_match: DocsMatch::MissionPlanner,
                    docs_version: None,
                    vehicle_version,
                    file_date: modified_date(&path),
                    params,
                });
            }
        }
    }
    Err("no parameter descriptions available (offline, and no Mission Planner installed)".into())
}

/// What is available for offline use, per vehicle type (SETTINGS > Online services). Reads the server's
/// release lists when `online` (at most weekly, see `server_releases`).
pub fn catalog(cache_dir: &Path, online: bool) -> Vec<DocsCatalog> {
    DOCUMENTED
        .iter()
        .filter_map(|&fw| Some((fw, pdef_vehicle(fw)?, release_family(fw)?)))
        .map(|(fw, vehicle, family)| {
            let cached = cached_releases(cache_dir, family);
            let server = server_releases(cache_dir, family, online);
            let listed = server.is_some();
            let mut all = server.unwrap_or_default();
            all.extend(&cached);
            all.sort();
            all.dedup();
            all.reverse();
            let latest = latest_path(cache_dir, vehicle);
            DocsCatalog {
                firmware: fw,
                latest_date: latest.is_file().then(|| modified_date(&latest)),
                releases: all
                    .into_iter()
                    .map(|r| DocsRelease {
                        version: release_text(r),
                        cached: cached.contains(&r),
                    })
                    .collect(),
                listed,
            }
        })
        .collect()
}

/// Download one release's documentation (`version` "4.5.7"), or the latest (`None`), for use
/// offline. Blocking.
pub fn download(fw: Firmware, version: Option<&str>, cache_dir: &Path) -> Result<(), String> {
    let (Some(vehicle), Some(family)) = (pdef_vehicle(fw), release_family(fw)) else {
        return Err("parameter documentation is only published for ArduPilot vehicles".into());
    };
    match version {
        None => download_latest_file(vehicle, &latest_path(cache_dir, vehicle)),
        Some(v) => {
            let r = parse_release(v).ok_or_else(|| format!("{v} isn't a release number"))?;
            download_release_file(family, r, vehicle, &release_path(cache_dir, family, r))
        }
    }
}

/// Delete one release's dictionary ("4.5.7"), or the latest copy (None), from this PC. Nothing to
/// delete is not an error. (A vehicle running that release downloads it again when online.)
pub fn remove(fw: Firmware, version: Option<&str>, cache_dir: &Path) -> Result<(), String> {
    let (Some(vehicle), Some(family)) = (pdef_vehicle(fw), release_family(fw)) else {
        return Err("parameter documentation is only published for ArduPilot vehicles".into());
    };
    let path = match version {
        None => latest_path(cache_dir, vehicle),
        Some(v) => release_path(cache_dir, family, parse_release(v).ok_or_else(|| format!("{v} isn't a release number"))?),
    };
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// Keep a release's documentation that comes with the program (the web demo's vehicle).
pub fn add(cache_dir: &Path, fw: Firmware, version: (u8, u8, u8), xml: &str) -> Result<(), String> {
    let family = release_family(fw).ok_or("not an ArduPilot vehicle")?;
    write_atomic(&release_path(cache_dir, family, version), xml.as_bytes())
}

/// Every documentation file this PC has, compressed, for a UI profile.
pub fn export(cache_dir: &Path) -> Vec<DocsFile> {
    let mut out = Vec::new();
    for fw in DOCUMENTED {
        let (Some(vehicle), Some(family)) = (pdef_vehicle(fw), release_family(fw)) else {
            continue;
        };
        let mut files: Vec<(Option<String>, PathBuf)> = vec![(None, latest_path(cache_dir, vehicle))];
        files.extend(
            cached_releases(cache_dir, family)
                .into_iter()
                .map(|r| (Some(release_text(r)), release_path(cache_dir, family, r))),
        );
        for (version, path) in files {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            out.push(DocsFile {
                firmware: fw,
                version,
                date: modified_date(&path),
                data: base64_encode(&gzip(&bytes)),
            });
        }
    }
    out
}

/// The file [`load`] would use for this vehicle, of those this PC has; for a browser's page
/// (`mcs-relay`). None: it has none (Mission Planner's copy isn't given).
pub fn file_for(fw: Firmware, version: Option<&FirmwareVersion>, cache_dir: &Path) -> Option<DocsFile> {
    let used = load(fw, version, cache_dir, false).ok()?;
    let path = match (&used.docs_match, &used.docs_version) {
        (DocsMatch::MissionPlanner, _) => return None,
        (_, Some(v)) => release_path(cache_dir, release_family(fw)?, parse_release(v)?),
        (_, None) => latest_path(cache_dir, pdef_vehicle(fw)?),
    };
    Some(DocsFile {
        firmware: fw,
        version: used.docs_version,
        date: used.file_date,
        data: base64_encode(&gzip(&std::fs::read(path).ok()?)),
    })
}

/// Store documentation files from a UI profile. Releases this PC lacks are added; the latest
/// replaces this PC's only when it is newer. Returns how many were stored.
pub fn import(cache_dir: &Path, files: &[DocsFile]) -> Result<usize, String> {
    let mut stored = 0;
    for f in files {
        let (Some(vehicle), Some(family)) = (pdef_vehicle(f.firmware), release_family(f.firmware)) else {
            continue;
        };
        let path = match &f.version {
            None => latest_path(cache_dir, vehicle),
            Some(v) => match parse_release(v) {
                Some(r) => release_path(cache_dir, family, r),
                None => continue,
            },
        };
        let have = path.is_file();
        if have && (f.version.is_some() || modified_date(&path) >= f.date) {
            continue;
        }
        let xml = base64_decode(&f.data)
            .and_then(|z| gunzip(&z))
            .ok_or_else(|| format!("a {vehicle} documentation file in the profile is damaged"))?;
        let text = String::from_utf8_lossy(&xml);
        if parse_pdef(&text, vehicle).map(|p| p.is_empty()).unwrap_or(true) {
            return Err(format!("a {vehicle} documentation file in the profile has no parameters"));
        }
        write_atomic(&path, &xml)?;
        stored += 1;
    }
    Ok(stored)
}

pub(crate) fn get_text(url: &str, limit: u64) -> Result<String, String> {
    mcs_net::get(mcs_net::Service::ParamDocs, url).limit(limit).text().map_err(|e| e.to_string())
}

/// Keep a downloaded file only if it parses (a captive portal page must not replace a good copy).
fn save_pdef(text: &str, vehicle: &str, to: &Path) -> Result<(), String> {
    if parse_pdef(text, vehicle).map(|p| p.is_empty()).unwrap_or(true) {
        return Err("downloaded file has no parameters".into());
    }
    write_atomic(to, text.as_bytes())
}

fn download_latest_file(vehicle: &str, to: &Path) -> Result<(), String> {
    let text = get_text(&format!("{SERVER}/{vehicle}/apm.pdef.xml"), 64 << 20)?;
    save_pdef(&text, vehicle, to)
}

fn download_release_file(family: &str, r: Release, vehicle: &str, to: &Path) -> Result<(), String> {
    let text = get_text(&format!("{SERVER}/versioned/{family}/stable-{}/apm.pdef.xml", release_text(r)), 64 << 20)?;
    save_pdef(&text, vehicle, to)
}

pub(crate) fn write_atomic(to: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    // Its own temporary file (two writers of the same file mustn't truncate each other's).
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = to.with_extension(format!("{}.{n}.tmp", std::process::id()));
    let done = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done.map_err(|e| e.to_string())
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = enc.write_all(bytes);
    enc.finish().unwrap_or_default()
}

fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut out).ok()?;
    Some(out)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let at = |i: usize| u32::from(c.get(i).copied().unwrap_or(0));
        let n = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let digit = B64.get((n >> (18 - 6 * i) & 63) as usize).filter(|_| i <= c.len());
            out.push(digit.map_or('=', |d| char::from(*d)));
        }
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes().filter(|b| !b.is_ascii_whitespace()) {
        if ch == b'=' {
            break;
        }
        let v = B64.iter().position(|&b| b == ch)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// "0:Disabled,1:Enabled" (Mission Planner's Values / both formats' Bitmask field).
fn parse_pairs(s: &str) -> Vec<(f64, String)> {
    s.split(',')
        .filter_map(|item| {
            let (k, v) = item.split_once(':')?;
            Some((k.trim().parse().ok()?, v.trim().to_string()))
        })
        .collect()
}

fn parse_range(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split_whitespace().filter_map(|x| x.parse::<f64>().ok());
    Some((it.next()?, it.next()?))
}

fn is_true(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("true")
}

/// ArduPilot's apm.pdef.xml: <paramfile><vehicles><parameters name="ArduPlane"><param
/// name="ArduPlane:X" humanName documentation user><field name="Range">…</field><values>…
/// plus <libraries><parameters name="SERVO"><param name="SERVO1_FUNCTION" …>.
pub fn parse_pdef(text: &str, vehicle: &str) -> Result<HashMap<String, ParamMeta>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let mut out = HashMap::new();
    for group in doc.descendants().filter(|n| n.has_tag_name("parameters")) {
        let in_vehicles = group.parent().is_some_and(|p| p.has_tag_name("vehicles"));
        if in_vehicles && group.attribute("name") != Some(vehicle) {
            continue; // another vehicle's section
        }
        for p in group.children().filter(|n| n.has_tag_name("param")) {
            let Some(full) = p.attribute("name") else { continue };
            let name = full.rsplit(':').next().unwrap_or(full).to_string();
            let mut m = ParamMeta {
                display_name: p.attribute("humanName").unwrap_or("").to_string(),
                description: p.attribute("documentation").unwrap_or("").to_string(),
                user: p.attribute("user").unwrap_or("").to_string(),
                ..Default::default()
            };
            for c in p.children().filter(|c| c.is_element()) {
                let text = c.text().unwrap_or("").trim();
                match (c.tag_name().name(), c.attribute("name")) {
                    ("field", Some("Range")) => m.range = parse_range(text),
                    ("field", Some("Units")) => m.units = text.to_string(),
                    ("field", Some("Increment")) => m.increment = text.parse().ok(),
                    ("field", Some("ReadOnly")) => m.read_only = is_true(text),
                    ("field", Some("RebootRequired")) => m.reboot_required = is_true(text),
                    ("field", Some("Bitmask")) if m.bitmask.is_empty() => {
                        m.bitmask = parse_pairs(text).into_iter().map(|(k, v)| (k as u32, v)).collect();
                    }
                    ("values", _) => {
                        m.values = c
                            .children()
                            .filter(|v| v.has_tag_name("value"))
                            .filter_map(|v| Some((v.attribute("code")?.parse().ok()?, v.text().unwrap_or("").trim().to_string())))
                            .collect();
                    }
                    ("bitmask", _) => {
                        m.bitmask = c
                            .children()
                            .filter(|b| b.has_tag_name("bit"))
                            .filter_map(|b| Some((b.attribute("code")?.parse().ok()?, b.text().unwrap_or("").trim().to_string())))
                            .collect();
                    }
                    _ => {}
                }
            }
            out.insert(name, m);
        }
    }
    Ok(out)
}

/// Mission Planner's ParameterMetaData XML: <Params><ArduPlane><NAME><DisplayName/><Description/>
/// <Range>a b</Range><Values>0:Off,1:On</Values><Bitmask>0:A,1:B</Bitmask>…</NAME>…
pub fn parse_mission_planner(text: &str, sections: &[&str]) -> Result<HashMap<String, ParamMeta>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let Some(section) = sections
        .iter()
        .find_map(|s| root.children().find(|n| n.is_element() && n.tag_name().name() == *s))
    else {
        return Ok(HashMap::new());
    };
    let mut out = HashMap::new();
    for p in section.children().filter(|n| n.is_element()) {
        let mut m = ParamMeta::default();
        for c in p.children().filter(|c| c.is_element()) {
            let text = c.text().unwrap_or("").trim();
            match c.tag_name().name() {
                "DisplayName" => m.display_name = text.to_string(),
                "Description" => m.description = text.to_string(),
                "Units" => m.units = text.to_string(),
                "Range" => m.range = parse_range(text),
                "Increment" => m.increment = text.parse().ok(),
                "Values" => m.values = parse_pairs(text),
                "Bitmask" => m.bitmask = parse_pairs(text).into_iter().map(|(k, v)| (k as u32, v)).collect(),
                "ReadOnly" => m.read_only = is_true(text),
                "RebootRequired" => m.reboot_required = is_true(text),
                "User" => m.user = text.to_string(),
                _ => {}
            }
        }
        out.insert(p.tag_name().name().to_string(), m);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PDEF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<paramfile>
  <vehicles>
    <parameters name="ArduPlane">
      <param humanName="Log bitmask" name="ArduPlane:LOG_BITMASK" documentation="What to log" user="Advanced">
        <bitmask><bit code="0">Fast Attitude</bit><bit code="2">GPS</bit></bitmask>
        <field name="Bitmask">0:Fast Attitude,2:GPS</field>
      </param>
      <param humanName="Stall prevention" name="ArduPlane:STALL_PREVENTION" documentation="Enables it" user="Standard">
        <values><value code="0">Disabled</value><value code="1">Enabled</value></values>
      </param>
    </parameters>
    <parameters name="ArduCopter">
      <param humanName="Copter only" name="ArduCopter:ACRO_RP_RATE" documentation="x" user="Standard"></param>
    </parameters>
  </vehicles>
  <libraries>
    <parameters name="ARSPD_">
      <param humanName="Airspeed max" name="ARSPD_FBW_MAX" documentation="Max speed" user="Standard">
        <field name="Range">5 100</field><field name="Units">m/s</field><field name="Increment">1</field>
        <field name="RebootRequired">True</field>
      </param>
    </parameters>
  </libraries>
</paramfile>"#;

    #[test]
    fn parses_ardupilot_pdef_for_one_vehicle_plus_libraries() {
        let m = parse_pdef(PDEF, "ArduPlane").unwrap();
        assert_eq!(m.len(), 3, "plane params + library, not copter's");
        assert!(!m.contains_key("ACRO_RP_RATE"));
        assert_eq!(m["LOG_BITMASK"].bitmask, vec![(0, "Fast Attitude".into()), (2, "GPS".into())]);
        assert_eq!(m["LOG_BITMASK"].user, "Advanced");
        assert_eq!(m["STALL_PREVENTION"].values, vec![(0.0, "Disabled".into()), (1.0, "Enabled".into())]);
        let a = &m["ARSPD_FBW_MAX"];
        assert_eq!(
            (a.range, a.units.as_str(), a.increment, a.reboot_required),
            (Some((5.0, 100.0)), "m/s", Some(1.0), true)
        );
    }

    #[test]
    fn parses_mission_planner_metadata_section() {
        let xml = r#"<Params><ArduCopter2><RTL_ALT><DisplayName>RTL Altitude</DisplayName>
            <Range>200 300000</Range><Units>cm</Units><Values>0:Keep,1:Climb</Values>
            <ReadOnly>True</ReadOnly></RTL_ALT></ArduCopter2>
            <ArduPlane><X><DisplayName>plane</DisplayName></X></ArduPlane></Params>"#;
        let m = parse_mission_planner(xml, mp_sections(Firmware::ArduCopter)).unwrap();
        assert_eq!(m.len(), 1);
        let r = &m["RTL_ALT"];
        assert_eq!(
            (r.display_name.as_str(), r.range, r.units.as_str(), r.read_only),
            ("RTL Altitude", Some((200.0, 300000.0)), "cm", true)
        );
        assert_eq!(r.values, vec![(0.0, "Keep".into()), (1.0, "Climb".into())]);
    }

    fn ver(s: &str) -> FirmwareVersion {
        FirmwareVersion::from_banner(&format!("ArduPlane V{s}")).unwrap()
    }

    /// A one-parameter plane documentation file whose description names its release.
    fn pdef_for(tag: &str) -> String {
        PDEF.replace("What to log", &format!("docs {tag}"))
    }

    #[test]
    fn picks_the_release_that_matches_the_vehicle() {
        let avail = [(4, 5, 5), (4, 5, 6), (4, 5, 7), (4, 7, 0), (4, 7, 1)];
        assert_eq!(pick_release(&avail, &ver("4.5.7")), Some(((4, 5, 7), DocsMatch::Exact)));
        // Not published yet: the newest of its series before it.
        assert_eq!(pick_release(&avail, &ver("4.7.3")), Some(((4, 7, 1), DocsMatch::Closest)));
        // A missing patch in the middle of a series.
        assert_eq!(pick_release(&[(4, 3, 5), (4, 3, 7)], &ver("4.3.6")), Some(((4, 3, 5), DocsMatch::Closest)));
        // Older than every published release of its series: the oldest of them.
        assert_eq!(pick_release(&avail, &ver("4.5.2")), Some(((4, 5, 5), DocsMatch::Closest)));
        // A beta of a published release: that release, but not "exact".
        assert_eq!(pick_release(&avail, &ver("4.7.0-beta3")), Some(((4, 7, 0), DocsMatch::Closest)));
        // No release of the series, or a development build: none (the latest documentation).
        assert_eq!(pick_release(&avail, &ver("4.6.2")), None);
        assert_eq!(pick_release(&avail, &ver("4.7.1-dev")), None);
    }

    #[test]
    fn reads_the_server_release_list() {
        let html = r#"<a href="?C=N;O=D">Name</a><a href="/Parameters/versioned/">Parent</a>
            <a href="stable-4.5.7/">stable-4.5.7/</a><a href="stable-4.10.0/">x</a><a href="stable-4.5.6/">y</a><a href="beta-4.6.0/">z</a>"#;
        assert_eq!(parse_release_links(html), vec![(4, 5, 6), (4, 5, 7), (4, 10, 0)]);
    }

    #[test]
    fn offline_uses_the_best_copy_on_this_pc() {
        let dir = std::env::temp_dir().join(format!("mcs-param-docs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plane = |tag: &str, rel: Option<Release>| {
            let path = match rel {
                Some(r) => release_path(&dir, "Plane", r),
                None => latest_path(&dir, "ArduPlane"),
            };
            write_atomic(&path, pdef_for(tag).as_bytes()).unwrap();
        };
        plane("4.5.7", Some((4, 5, 7)));
        plane("4.7.1", Some((4, 7, 1)));
        plane("latest", None);
        let load_for = |v: Option<&str>| load(Firmware::ArduPlane, v.map(ver).as_ref(), &dir, false).unwrap();
        let desc = |m: &MetaSet| m.params["LOG_BITMASK"].description.clone();

        let m = load_for(Some("4.5.7"));
        assert_eq!(
            (m.docs_match, m.docs_version.as_deref(), desc(&m)),
            (DocsMatch::Exact, Some("4.5.7"), "docs 4.5.7".into())
        );
        let m = load_for(Some("4.7.3"));
        assert_eq!(
            (m.docs_match, m.docs_version.as_deref(), m.vehicle_version.as_deref()),
            (DocsMatch::Closest, Some("4.7.1"), Some("4.7.3"))
        );
        for v in [Some("4.6.1"), Some("4.8.0-dev"), None] {
            let m = load_for(v);
            assert_eq!((m.docs_match, desc(&m)), (DocsMatch::Latest, "docs latest".into()), "{v:?}");
        }
        // A browser's page is given that same file, and uses it as this PC does.
        let page = dir.join("page");
        for v in [Some("4.5.7"), Some("4.7.3"), None] {
            let here = load_for(v);
            let file = file_for(Firmware::ArduPlane, v.map(ver).as_ref(), &dir).unwrap();
            assert_eq!(file.version, here.docs_version);
            import(&page, &[file]).unwrap();
            let there = load(Firmware::ArduPlane, v.map(ver).as_ref(), &page, false).unwrap();
            assert_eq!((there.docs_match, desc(&there)), (here.docs_match, desc(&here)), "{v:?}");
        }
        assert!(file_for(Firmware::ArduCopter, Some(&ver("4.5.7")), &dir).is_none());
        // Another vehicle type never gets the plane's files.
        assert!(load(Firmware::ArduCopter, Some(&ver("4.5.7")), &dir, false).map_or(true, |m| m.docs_match == DocsMatch::MissionPlanner));

        // The offline catalog lists what is here.
        let cat = catalog(&dir, false);
        let p = cat.iter().find(|c| c.firmware == Firmware::ArduPlane).unwrap();
        assert!(!p.listed && p.latest_date.is_some());
        assert_eq!(
            p.releases.iter().map(|r| (r.version.as_str(), r.cached)).collect::<Vec<_>>(),
            [("4.7.1", true), ("4.5.7", true)]
        );

        // A profile carries every file to another PC, byte for byte.
        let files = export(&dir);
        assert_eq!(files.len(), 3);
        let other = dir.join("other");
        assert_eq!(import(&other, &files).unwrap(), 3);
        assert_eq!(std::fs::read(release_path(&other, "Plane", (4, 5, 7))).unwrap(), pdef_for("4.5.7").into_bytes());
        assert_eq!(import(&other, &files).unwrap(), 0, "already there");
        let mut bad = files[0].clone();
        bad.data = "not base64 gzip".into();
        bad.version = Some("4.1.0".into());
        assert!(import(&other, &[bad]).is_err());

        // Removing one release leaves the others; the vehicle on it then gets the closest.
        remove(Firmware::ArduPlane, Some("4.5.7"), &dir).unwrap();
        remove(Firmware::ArduPlane, Some("4.5.7"), &dir).unwrap(); // already gone: fine
        assert_eq!(cached_releases(&dir, "Plane"), [(4, 7, 1)]);
        assert_eq!(load_for(Some("4.5.7")).docs_match, DocsMatch::Latest);
        remove(Firmware::ArduPlane, None, &dir).unwrap();
        assert!(!latest_path(&dir, "ArduPlane").exists());
        assert!(remove(Firmware::ArduPlane, Some("x"), &dir).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn base64_round_trip() {
        for n in 0..10 {
            let data: Vec<u8> = (0..n * 7).map(|i| (i * 37 % 256) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&data)).unwrap(), data);
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert!(base64_decode("@@@").is_none());
    }

    #[test]
    fn civil_dates() {
        let dir = std::env::temp_dir().join("mcs-param-meta-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, "x").unwrap();
        let d = modified_date(&f);
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"), "{d}");
    }
}

#[cfg(test)]
mod real_files {
    use super::*;

    /// The real server: `cargo test -p mcs-vehicle --lib param_meta -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn downloads_release_documentation() {
        let dir = std::env::temp_dir().join(format!("mcs-param-docs-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let v = FirmwareVersion::from_banner("ArduPlane V4.5.7 (8d4c3e5e)").unwrap();
        let m = load(Firmware::ArduPlane, Some(&v), &dir, true).unwrap();
        println!("4.5.7: {:?} {:?}, {} params", m.docs_match, m.docs_version, m.params.len());
        assert_eq!((m.docs_match, m.docs_version.as_deref()), (DocsMatch::Exact, Some("4.5.7")));
        assert!(m.params.contains_key("ARMING_CHECK"));
        let cat = catalog(&dir, true);
        assert!(cat.iter().all(|c| c.listed && !c.releases.is_empty()), "{cat:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Parses real metadata files: MCS_PDEF=<apm.pdef.xml path>, plus Mission Planner's if installed.
    #[test]
    #[ignore]
    fn parse_real_metadata_files() {
        if let Ok(p) = std::env::var("MCS_PDEF") {
            let m = parse_pdef(&std::fs::read_to_string(p).unwrap(), "ArduPlane").unwrap();
            let lb = &m["LOG_BITMASK"];
            println!(
                "pdef: {} params; LOG_BITMASK bits {}; SERVO1_FUNCTION values {}; ARSPD_FBW_MAX {:?} {}",
                m.len(),
                lb.bitmask.len(),
                m["SERVO1_FUNCTION"].values.len(),
                m["AIRSPEED_MAX"].range,
                m["AIRSPEED_MAX"].units
            );
        }
        for f in mission_planner_files() {
            if let Ok(t) = std::fs::read_to_string(&f) {
                let m = parse_mission_planner(&t, mp_sections(Firmware::ArduPlane)).unwrap();
                println!(
                    "{}: {} plane params; LOG_BITMASK bits {}",
                    f.display(),
                    m.len(),
                    m.get("LOG_BITMASK").map(|x| x.bitmask.len()).unwrap_or(0)
                );
            }
        }
    }
}
