//! The administrator's policy (RFC #148): machine-wide under `HKLM\Software\MCS` (users can't
//! change it), or `mcs-policy.json` beside mcs.exe (the portable build; same fields). The
//! registry wins where both set something.
//!
//! Registry, under `HKLM\Software\MCS` (64-bit view, else the 32-bit one):
//! - `Network` (REG_SZ): `Off`, `MirrorsOnly` or `Online`: a new install's state, or with
//!   `NetworkLocked` (DWORD 1) the only one.
//! - `MirrorHosts` (REG_SZ, hosts separated by `;` or spaces): the only hosts mirrors and the
//!   user's tile servers may use.
//! - `Proxy` (REG_SZ, `http://proxy:8080`): instead of the system's proxy.
//! - `CommercialTileDownloads` (DWORD 0): Google and Bing locked off (as before).
//! - Subkey `Groups`: a value per group (`google`, `arduPilotTerrain`, … as in
//!   [`ServiceGroup`]), `On` / `Ask` / `Off`, locked. Subkey `GroupDefaults`: the same, as
//!   defaults the user may change.
//! - Subkey `Mirrors`: a value per service (`srtmTerrain`, `openStreetMap`, …): its mirror's base
//!   address, locked.
//!
//! `mcs-policy.json`: `{"network": {"value": "off", "locked": false}, "mirrorHosts": [...],
//! "groups": {"google": {"value": "off", "locked": true}}, "mirrors": {"srtmTerrain": "https://..."},
//! "proxy": "http://..."}`.

use std::path::Path;

use crate::config::{GroupSetting, Managed, NetworkState, Policy};
use crate::services::{SERVICES, ServiceGroup};

/// The policy file beside the program.
pub const POLICY_FILE: &str = "mcs-policy.json";

/// The policy in force on this PC: `mcs-policy.json` beside `exe_dir` (if given and present),
/// overlaid by the registry's machine policy.
pub fn load(exe_dir: Option<&Path>) -> Policy {
    load_with(exe_dir, &registry())
}

/// [`load`] with the registry's values given (tests: none, whatever this PC has).
fn load_with(exe_dir: Option<&Path>, registry: &Raw) -> Policy {
    let mut policy = Policy::default();
    if let Some(path) = exe_dir.map(|d| d.join(POLICY_FILE)) {
        let parsed = match std::fs::read(&path) {
            // Notepad and Windows PowerShell may save it with a byte order mark.
            Ok(bytes) => Some(serde_json::from_slice::<Policy>(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).map_err(|e| e.to_string())),
            // No file: no policy.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // There but not readable (access denied, a folder…): as broken as bad JSON.
            Err(e) => Some(Err(e.to_string())),
        };
        match parsed {
            None => {}
            Some(Ok(p)) => {
                policy = p;
                policy.sources.push(path.display().to_string());
            }
            // A policy that is there must not be ignored: say so, and lock everything off.
            Some(Err(e)) => {
                log::error!("{} can't be read ({e}): MCS stays offline", path.display());
                policy.state = Some(Managed {
                    value: NetworkState::Off,
                    locked: true,
                });
                policy.sources.push(format!("{} (unreadable: offline)", path.display()));
            }
        }
    }
    overlay(&mut policy, registry);
    policy
}

/// What one source of policy says (the registry, as plain strings).
#[derive(Default)]
pub(crate) struct Raw {
    pub network: Option<String>,
    pub network_locked: Option<u32>,
    pub mirror_hosts: Option<String>,
    pub proxy: Option<String>,
    pub commercial_tiles: Option<u32>,
    /// (group id, value, locked)
    pub groups: Vec<(String, String, bool)>,
    /// (service id, base)
    pub mirrors: Vec<(String, String)>,
    /// Values that are there but couldn't be read (name and why).
    pub unreadable: Vec<String>,
}

/// Parse an id case-insensitively against the names serde gives `T`'s variants.
fn parse_id<T: serde::de::DeserializeOwned + serde::Serialize>(id: &str, all: impl IntoIterator<Item = T>) -> Option<T> {
    let lower = id.trim().to_ascii_lowercase();
    all.into_iter()
        .find(|v| serde_json::to_value(v).ok().and_then(|j| j.as_str().map(str::to_ascii_lowercase)).as_deref() == Some(&lower))
}

const STATES: [NetworkState; 3] = [NetworkState::Off, NetworkState::MirrorsOnly, NetworkState::Online];
const SETTINGS: [GroupSetting; 3] = [GroupSetting::On, GroupSetting::Ask, GroupSetting::Off];

pub(crate) fn overlay(policy: &mut Policy, raw: &Raw) {
    // A policy value that is there must not be ignored: say so, and lock everything off.
    if !raw.unreadable.is_empty() {
        log::error!(r"HKLM\Software\MCS: {} can't be read: MCS stays offline", raw.unreadable.join(", "));
        policy.state = Some(Managed {
            value: NetworkState::Off,
            locked: true,
        });
        policy.sources.push(r"HKLM\Software\MCS (unreadable: offline)".into());
        return;
    }
    let mut used = false;
    if let Some(s) = raw.network.as_deref() {
        match parse_id(s, STATES) {
            Some(value) => {
                policy.state = Some(Managed {
                    value,
                    locked: raw.network_locked == Some(1),
                });
                used = true;
            }
            None => {
                log::error!("policy Network = {s:?} is not Off, MirrorsOnly or Online: MCS stays offline");
                policy.state = Some(Managed {
                    value: NetworkState::Off,
                    locked: true,
                });
            }
        }
    }
    if let Some(h) = &raw.mirror_hosts {
        policy.mirror_hosts = h
            .split([';', ' ', ',', '\t'])
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        used = true;
    }
    if let Some(p) = raw.proxy.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        policy.proxy = Some(p.to_string());
        used = true;
    }
    for (id, value, locked) in &raw.groups {
        match (parse_id(id, SERVICES.iter().map(|s| s.group)), parse_id(value, SETTINGS)) {
            (Some(group), Some(value)) => {
                policy.groups.insert(group, Managed { value, locked: *locked });
                used = true;
            }
            _ => log::warn!("policy group {id:?} = {value:?}: unknown, ignored"),
        }
    }
    if raw.commercial_tiles == Some(0) {
        for group in [ServiceGroup::Google, ServiceGroup::Bing] {
            policy.groups.insert(
                group,
                Managed {
                    value: GroupSetting::Off,
                    locked: true,
                },
            );
        }
        used = true;
    }
    for (id, base) in &raw.mirrors {
        match parse_id(id, SERVICES.iter().map(|s| s.service)) {
            Some(crate::Service::VideoStreams) => log::warn!("policy mirror {id:?}: video streams can't have a mirror, ignored"),
            Some(service) if crate::host_of(base).is_some() => {
                policy.mirrors.insert(service, base.trim().trim_end_matches('/').to_string());
                used = true;
            }
            _ => log::warn!("policy mirror {id:?}: unknown service or not an http(s) address, ignored"),
        }
    }
    if used {
        policy.sources.push(r"HKLM\Software\MCS".into());
    }
}

#[cfg(windows)]
fn registry() -> Raw {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND};
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let unreadable = std::cell::RefCell::new(Vec::new());
    // A value: from the 64-bit view, else the 32-bit one. Absent from both: None. There but not
    // readable (wrong type, access denied…): noted in `unreadable`, and None.
    let get = |key: &str, name: &str, kind| -> Option<Vec<u8>> {
        let (k, v) = (wide(key), wide(name));
        for view in [0, RRF_SUBKEY_WOW6432KEY] {
            let mut buf = vec![0u8; 4096];
            let err = loop {
                let mut bytes = buf.len() as u32;
                // SAFETY: valid NUL-terminated strings; `bytes` is the buffer's size in bytes.
                let err = unsafe {
                    RegGetValueW(
                        HKEY_LOCAL_MACHINE,
                        k.as_ptr(),
                        v.as_ptr(),
                        kind | view,
                        std::ptr::null_mut(),
                        buf.as_mut_ptr().cast(),
                        &mut bytes,
                    )
                };
                match err {
                    0 => {
                        buf.truncate(bytes as usize);
                        return Some(buf);
                    }
                    // Larger than the buffer: `bytes` says how large (it may grow meanwhile).
                    ERROR_MORE_DATA if (bytes as usize) > buf.len() && bytes <= 1 << 20 => buf.resize(bytes as usize, 0),
                    e => break e,
                }
            };
            if err != ERROR_FILE_NOT_FOUND && err != ERROR_PATH_NOT_FOUND {
                unreadable.borrow_mut().push(format!(r"{key}\{name} (error {err})"));
                return None;
            }
        }
        None
    };
    let text = |key: &str, name: &str| {
        get(key, name, RRF_RT_REG_SZ).map(|b| {
            let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            String::from_utf16_lossy(&w)
        })
    };
    let dword = |key: &str, name: &str| {
        get(key, name, RRF_RT_REG_DWORD)
            .filter(|b| b.len() == 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let base = r"Software\MCS";
    let id = |v: serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let mut groups = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for g in SERVICES.iter().map(|s| s.group) {
        if !seen.insert(g) {
            continue;
        }
        let name = id(serde_json::to_value(g).unwrap_or_default());
        if let Some(v) = text(&format!(r"{base}\GroupDefaults"), &name) {
            groups.push((name.clone(), v, false));
        }
        if let Some(v) = text(&format!(r"{base}\Groups"), &name) {
            groups.push((name, v, true));
        }
    }
    let mirrors = SERVICES
        .iter()
        .filter_map(|s| {
            let name = id(serde_json::to_value(s.service).unwrap_or_default());
            text(&format!(r"{base}\Mirrors"), &name).map(|v| (name, v))
        })
        .collect();
    Raw {
        network: text(base, "Network"),
        network_locked: dword(base, "NetworkLocked"),
        mirror_hosts: text(base, "MirrorHosts"),
        proxy: text(base, "Proxy"),
        commercial_tiles: dword(base, "CommercialTileDownloads"),
        groups,
        mirrors,
        unreadable: unreadable.into_inner(),
    }
}

#[cfg(not(windows))]
fn registry() -> Raw {
    Raw::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Service;

    #[test]
    fn reads_the_registry_values() {
        let mut p = Policy::default();
        let raw = Raw {
            network: Some("mirrorsonly".into()),
            network_locked: Some(1),
            mirror_hosts: Some("Maps.Corp; terrain.corp".into()),
            proxy: Some(" http://proxy.corp:3128 ".into()),
            commercial_tiles: Some(0),
            groups: vec![("ARDUPILOTDOWNLOADS".into(), "ask".into(), false), ("noaa".into(), "Off".into(), true)],
            mirrors: vec![("srtmTerrain".into(), "https://terrain.corp/srtm/".into())],
            unreadable: Vec::new(),
        };
        overlay(&mut p, &raw);
        assert_eq!(
            p.state,
            Some(Managed {
                value: NetworkState::MirrorsOnly,
                locked: true
            })
        );
        assert_eq!(p.mirror_hosts, ["maps.corp", "terrain.corp"]);
        assert_eq!(p.proxy.as_deref(), Some("http://proxy.corp:3128"));
        assert_eq!(
            p.groups[&ServiceGroup::Google],
            Managed {
                value: GroupSetting::Off,
                locked: true
            }
        );
        assert_eq!(
            p.groups[&ServiceGroup::ArduPilotDownloads],
            Managed {
                value: GroupSetting::Ask,
                locked: false
            }
        );
        assert_eq!(
            p.groups[&ServiceGroup::Noaa],
            Managed {
                value: GroupSetting::Off,
                locked: true
            }
        );
        assert_eq!(p.mirrors[&Service::SrtmTerrain], "https://terrain.corp/srtm");
        assert_eq!(p.sources, [r"HKLM\Software\MCS"]);
    }

    #[test]
    fn an_unreadable_registry_value_keeps_mcs_offline() {
        let mut p = Policy::default();
        let raw = Raw {
            network: Some("online".into()),
            unreadable: vec![r"Software\MCS\MirrorHosts (error 1630)".into()],
            ..Default::default()
        };
        overlay(&mut p, &raw);
        assert_eq!(
            p.state,
            Some(Managed {
                value: NetworkState::Off,
                locked: true
            })
        );
    }

    #[test]
    fn the_registry_wins_over_the_file() {
        let dir = std::env::temp_dir().join(format!("mcs-policy-both-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(POLICY_FILE),
            r#"{"network": {"value": "online", "locked": false}, "proxy": "http://file:1"}"#,
        )
        .unwrap();
        let p = load_with(
            Some(&dir),
            &Raw {
                network: Some("off".into()),
                network_locked: Some(1),
                ..Default::default()
            },
        );
        assert_eq!(
            p.state,
            Some(Managed {
                value: NetworkState::Off,
                locked: true
            })
        );
        assert_eq!(p.proxy.as_deref(), Some("http://file:1"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_wrong_state_keeps_mcs_offline() {
        let mut p = Policy::default();
        overlay(
            &mut p,
            &Raw {
                network: Some("sometimes".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            p.state,
            Some(Managed {
                value: NetworkState::Off,
                locked: true
            })
        );
    }

    #[test]
    fn reads_the_file_beside_the_program() {
        let dir = std::env::temp_dir().join(format!("mcs-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(POLICY_FILE),
            r#"{"network": {"value": "off", "locked": false}, "mirrors": {"openStreetMap": "https://osm.corp"}}"#,
        )
        .unwrap();
        // This PC's registry left out: only the file.
        let load = |dir: Option<&Path>| load_with(dir, &Raw::default());
        let p = load(Some(&dir));
        assert_eq!(
            p.state,
            Some(Managed {
                value: NetworkState::Off,
                locked: false
            })
        );
        assert_eq!(p.mirrors[&Service::OpenStreetMap], "https://osm.corp");
        std::fs::write(
            dir.join(POLICY_FILE),
            b"\xEF\xBB\xBF{\"network\": {\"value\": \"mirrorsOnly\", \"locked\": true}}",
        )
        .unwrap();
        assert_eq!(
            load(Some(&dir)).state,
            Some(Managed {
                value: NetworkState::MirrorsOnly,
                locked: true
            })
        );
        std::fs::write(dir.join(POLICY_FILE), "{ not json").unwrap();
        assert_eq!(
            load(Some(&dir)).state,
            Some(Managed {
                value: NetworkState::Off,
                locked: true
            })
        );
        // There but not readable as a file: locked off too.
        std::fs::remove_file(dir.join(POLICY_FILE)).unwrap();
        std::fs::create_dir(dir.join(POLICY_FILE)).unwrap();
        assert_eq!(
            load(Some(&dir)).state,
            Some(Managed {
                value: NetworkState::Off,
                locked: true
            })
        );
        // None at all: no policy.
        std::fs::remove_dir(dir.join(POLICY_FILE)).unwrap();
        assert_eq!(load(Some(&dir)).state, None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
