//! Who may be asked (RFC #148): the network state, each group's setting and the mirrors, from the
//! user's saved settings overlaid by the administrator's policy, and the gate's decision for one
//! request ([`decide`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::Refusal;
use crate::services::{Service, ServiceGroup, authority_of, host_of, is_local_network};

/// What MCS may reach outside the PC. Vehicle links are never affected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkState {
    /// Nothing.
    Off,
    /// Only the addresses an administrator or the user set: mirrors and the user's tile servers.
    MirrorsOnly,
    /// The public services, each by its group's setting.
    #[default]
    Online,
}

/// A group's setting: download, ask the first time, or never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupSetting {
    On,
    Ask,
    Off,
}

impl ServiceGroup {
    /// On a new install: Google and Bing are off (their terms don't cover other programs; the
    /// user opts in), everything else on.
    pub fn default_setting(self) -> GroupSetting {
        match self {
            ServiceGroup::Google | ServiceGroup::Bing => GroupSetting::Off,
            _ => GroupSetting::On,
        }
    }
}

/// The user's saved choices (`network.json`, Rust-owned, beside the other app files).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UserSettings {
    pub state: NetworkState,
    /// Groups the user changed from their default.
    pub groups: BTreeMap<ServiceGroup, GroupSetting>,
    /// A mirror's base address for a service (`https://mirror.example/terrain`): its requests go
    /// there instead, with the same path.
    pub mirrors: BTreeMap<Service, String>,
}

/// A value an administrator set: a default the user may change, or locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Managed<T> {
    pub value: T,
    pub locked: bool,
}

/// The administrator's policy (registry `HKLM\Software\MCS`, or `mcs-policy.json` beside the
/// program), see `policy.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Policy {
    /// `network` in the policy file.
    #[serde(rename = "network")]
    pub state: Option<Managed<NetworkState>>,
    /// Hosts mirrors and the user's tile servers may use (empty: any).
    pub mirror_hosts: Vec<String>,
    pub groups: BTreeMap<ServiceGroup, Managed<GroupSetting>>,
    /// Mirrors set by the administrator (the user can't change them).
    pub mirrors: BTreeMap<Service, String>,
    /// `http://proxy.example:8080`: used for every request instead of the system's.
    pub proxy: Option<String>,
    /// Where it came from, for the settings page ("registry", the file's path).
    #[serde(skip)]
    pub sources: Vec<String>,
}

impl Policy {
    pub fn is_empty(&self) -> bool {
        self.state.is_none() && self.mirror_hosts.is_empty() && self.groups.is_empty() && self.mirrors.is_empty() && self.proxy.is_none()
    }
}

/// Answers the user gave this session (until MCS closes).
#[derive(Debug, Default)]
struct Session {
    /// "Just this once": allowed until MCS closes, though Ask.
    allowed: BTreeSet<ServiceGroup>,
    /// Large downloads allowed on a metered connection.
    metered_ok: BTreeSet<ServiceGroup>,
    /// "Not now": not asked again until MCS closes.
    declined: BTreeSet<ServiceGroup>,
}

#[derive(Default)]
struct Config {
    user: UserSettings,
    policy: Policy,
    session: Session,
    /// Where the user's settings are saved (None: not saved, e.g. tests).
    file: Option<PathBuf>,
    /// Saving is off this session (unreadable settings that couldn't be kept): why.
    no_save: Option<String>,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Config) -> T) -> T {
    let mut g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Config::default))
}

/// Start with the user's settings saved in `file` (read now, written on every change) and the
/// administrator's `policy`. A missing file is a new install: the policy's state or Online.
pub fn init(file: Option<PathBuf>, policy: Policy) {
    let (user, file, no_save) = load_user(file);
    let new_install = user.is_none();
    let mut user = user.unwrap_or_default();
    if new_install {
        if let Some(s) = policy.state {
            user.state = s.value;
        }
    }
    with(|c| {
        *c = Config {
            user,
            policy,
            session: Session::default(),
            file,
            no_save,
        };
    });
}

/// The saved settings (None: a new install) and where to save changes. Settings that are there
/// but can't be read: offline until the user chooses (what was saved is unknown), the file kept
/// beside first; if it can't be, nothing is saved over it this session.
/// The third value: why saving is off this session (a change is then in force until MCS closes,
/// and says so).
fn load_user(file: Option<PathBuf>) -> (Option<UserSettings>, Option<PathBuf>, Option<String>) {
    let Some(f) = file else { return (None, None, None) };
    match read_settings(&f) {
        Ok(user) => (user, Some(f), None),
        Err(e) => {
            log::error!("network settings in {} can't be read ({e}): offline until changed", f.display());
            let off = UserSettings {
                state: NetworkState::Off,
                ..Default::default()
            };
            let no_save = (!keep_unreadable(&f)).then(|| format!("{} can't be read or kept", f.display()));
            (Some(off), Some(f), no_save)
        }
    }
}

/// Copy settings that can't be read beside (`network.json.unreadable`) before a change saves new
/// ones. False if that failed: then they must not be saved over.
fn keep_unreadable(file: &std::path::Path) -> bool {
    let kept = file.with_extension("json.unreadable");
    match std::fs::copy(file, &kept) {
        Ok(_) => {
            log::warn!("unreadable network settings kept as {}", kept.display());
            true
        }
        Err(e) => {
            log::error!(
                "unreadable network settings could not be kept as {} ({e}): changes are not saved until MCS restarts",
                kept.display()
            );
            false
        }
    }
}

/// The saved settings: None when there are none (a new install), Err when they are there but
/// can't be read.
fn read_settings(file: &std::path::Path) -> Result<Option<UserSettings>, String> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Save the user's settings. A change that can't be saved stays in force until MCS closes, and
/// the caller hears so (the next change tries again: it saves everything).
fn save(c: &Config) -> Result<(), String> {
    if let Some(why) = &c.no_save {
        return Err(format!("in force until MCS closes, but not saved ({why})"));
    }
    let Some(path) = &c.file else { return Ok(()) };
    let json = serde_json::to_vec_pretty(&c.user).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        log::warn!("network settings could not be saved in {}: {e}", path.display());
        format!("in force until MCS closes, but not saved ({e})")
    })
}

/// The state in force: the policy's when locked, else the user's.
pub fn state() -> NetworkState {
    with(|c| effective_state(c))
}

fn effective_state(c: &Config) -> NetworkState {
    match c.policy.state {
        Some(Managed { value, locked: true }) => value,
        _ => c.user.state,
    }
}

pub fn state_locked() -> bool {
    with(|c| c.policy.state.is_some_and(|s| s.locked))
}

/// Change the state (refused while the policy locks it). Returns the state in force.
pub fn set_state(state: NetworkState) -> Result<NetworkState, String> {
    with(|c| {
        if c.policy.state.is_some_and(|s| s.locked) {
            return Err("the network state is set by your organization's policy".into());
        }
        if c.user.state != state {
            log::info!("network: {state:?} (was {:?})", c.user.state);
            c.user.state = state;
        }
        // Saved even when unchanged: a choice that couldn't be saved before is tried again.
        save(c)?;
        Ok(effective_state(c))
    })
}

/// A group's setting in force, and whether the policy locks it.
pub fn group_setting(group: ServiceGroup) -> Managed<GroupSetting> {
    with(|c| effective_group(c, group))
}

fn effective_group(c: &Config, group: ServiceGroup) -> Managed<GroupSetting> {
    match c.policy.groups.get(&group) {
        Some(m) if m.locked => *m,
        policy_default => Managed {
            value: c
                .user
                .groups
                .get(&group)
                .copied()
                .or(policy_default.map(|m| m.value))
                .unwrap_or_else(|| group.default_setting()),
            locked: false,
        },
    }
}

pub fn set_group(group: ServiceGroup, setting: GroupSetting) -> Result<Managed<GroupSetting>, String> {
    with(|c| {
        if c.policy.groups.get(&group).is_some_and(|m| m.locked) {
            return Err("this setting is set by your organization's policy".into());
        }
        c.user.groups.insert(group, setting);
        c.session.declined.remove(&group);
        save(c)?;
        Ok(effective_group(c, group))
    })
}

/// A service's mirror in force (base address) and whether the policy set it.
pub fn mirror(service: Service) -> Option<Managed<String>> {
    with(|c| effective_mirror(c, service))
}

fn effective_mirror(c: &Config, service: Service) -> Option<Managed<String>> {
    // A camera's address is the camera: another server has no copy of its video.
    if service == Service::VideoStreams {
        return None;
    }
    if let Some(m) = c.policy.mirrors.get(&service) {
        return Some(Managed {
            value: m.clone(),
            locked: true,
        });
    }
    c.user.mirrors.get(&service).map(|m| Managed {
        value: m.clone(),
        locked: false,
    })
}

/// Set (or with None remove) the user's mirror for a service. Checked: an `http(s)://` address
/// with a host, allowed by the policy's mirror hosts.
pub fn set_mirror(service: Service, base: Option<String>) -> Result<(), String> {
    let base = base.map(|b| b.trim().trim_end_matches('/').to_string()).filter(|b| !b.is_empty());
    with(|c| {
        if c.policy.mirrors.contains_key(&service) {
            return Err("this mirror is set by your organization's policy".into());
        }
        if service.info().hosts.is_empty() {
            return Err("your own tile servers are their own addresses: they need no mirror".into());
        }
        match base {
            Some(b) => {
                let Some(host) = host_of(&b) else {
                    return Err("a mirror's address starts with https:// (or http://) and has a host".into());
                };
                if b.contains(['?', '#']) {
                    return Err("a mirror's address is a base address, without ? or #".into());
                }
                if !host_allowed(&c.policy, &host) {
                    return Err(format!("{host} is not one of the mirror hosts your organization allows"));
                }
                c.user.mirrors.insert(service, b);
            }
            None => {
                c.user.mirrors.remove(&service);
            }
        }
        save(c)
    })
}

fn host_allowed(policy: &Policy, host: &str) -> bool {
    policy.mirror_hosts.is_empty() || policy.mirror_hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
}

pub fn policy() -> Policy {
    with(|c| c.policy.clone())
}

/// Replace the administrator's policy (normally read once at start, `policy::load`), keeping the
/// user's settings.
pub fn set_policy(policy: Policy) {
    with(|c| c.policy = policy);
}

pub(crate) fn policy_proxy() -> Option<String> {
    with(|c| c.policy.proxy.clone())
}

/// The user's answer when asked about a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AskAnswer {
    /// Turn the group On (or, asked about a metered connection: download on it until MCS closes).
    Allow,
    /// Allowed until MCS closes; the setting stays Ask.
    JustThisOnce,
    /// Refused, and not asked again until MCS closes.
    NotNow,
}

pub fn answer(group: ServiceGroup, metered: bool, answer: AskAnswer) -> Result<(), String> {
    match (answer, metered) {
        (AskAnswer::Allow, false) => set_group(group, GroupSetting::On).map(drop),
        (AskAnswer::Allow | AskAnswer::JustThisOnce, true) => {
            with(|c| c.session.metered_ok.insert(group));
            Ok(())
        }
        (AskAnswer::JustThisOnce, false) => {
            with(|c| {
                c.session.allowed.insert(group);
                c.session.declined.remove(&group);
            });
            Ok(())
        }
        (AskAnswer::NotNow, _) => {
            with(|c| c.session.declined.insert(group));
            Ok(())
        }
    }
}

/// Was the user told no about this group this session ("Not now")? Then don't ask again.
pub(crate) fn declined(group: ServiceGroup) -> bool {
    with(|c| c.session.declined.contains(&group))
}

/// The gate's decision for one request: the address to send it to (a mirror's, if the service
/// has one), or why not. `metered`: the connection is metered (asked only for large downloads).
pub(crate) fn decide(service: Service, url: &str, metered: impl FnOnce() -> bool) -> Result<String, Refusal> {
    with(|c| decide_in(c, service, url, metered))
}

fn decide_in(c: &Config, service: Service, url: &str, metered: impl FnOnce() -> bool) -> Result<String, Refusal> {
    let host = host_of(url).ok_or(Refusal::NotItsAddress)?;
    if !service.allows(url) {
        return Err(Refusal::NotItsAddress);
    }
    // The PC itself (tests, a mirror running on this PC) is not outside.
    if is_loopback(&host) {
        return Ok(url.to_string());
    }
    let info = service.info();
    let group = info.group;
    let state = effective_state(c);
    let mirror = effective_mirror(c, service);
    let state_locked = c.policy.state.is_some_and(|s| s.locked);
    let target = match &mirror {
        Some(m) => rebase(url, &m.value).ok_or(Refusal::NotItsAddress)?,
        None => url.to_string(),
    };
    let own_address = mirror.is_some() || info.hosts.is_empty();
    // The state always wins: "Just this once" answers Ask first only, never Off or Mirrors only.
    match state {
        NetworkState::Off if works_offline(service, &host, state_locked) => {}
        NetworkState::Off => return Err(Refusal::Offline { locked: state_locked }),
        NetworkState::MirrorsOnly if !own_address => return Err(Refusal::NotAMirror),
        _ => {}
    }
    if own_address && !host_of(&target).is_some_and(|h| host_allowed(&c.policy, &h)) {
        return Err(Refusal::MirrorNotAllowed);
    }
    let setting = effective_group(c, group);
    match setting.value {
        GroupSetting::Off => return Err(Refusal::GroupOff { group, locked: setting.locked }),
        GroupSetting::Ask if !c.session.allowed.contains(&group) => return Err(Refusal::Ask { group }),
        _ => {}
    }
    if info.large_download && !c.session.metered_ok.contains(&group) && metered() {
        return Err(Refusal::Metered { group });
    }
    Ok(target)
}

/// A camera on the user's own network (often the vehicle's, over its radio) is no more outside than
/// a vehicle link: it keeps working when the user goes offline. Not when the administrator's
/// policy locks the state; the group's setting and the policy's hosts still count.
fn works_offline(service: Service, host: &str, state_locked: bool) -> bool {
    service == Service::VideoStreams && !state_locked && is_local_network(host)
}

/// May a request of `service` that was let through go on to `url` (a redirect)? Its own hosts for
/// a request to the service; the hosts the policy allows for a mirror or the user's tile servers;
/// the PC itself always.
pub(crate) fn may_follow(service: Service, from: &str, url: &str) -> Result<(), Refusal> {
    with(|c| may_follow_in(c, service, from, url))
}

fn may_follow_in(c: &Config, service: Service, from: &str, url: &str) -> Result<(), Refusal> {
    let host = host_of(url).ok_or(Refusal::RedirectedElsewhere)?;
    // The PC itself only from the PC itself: an outside server can't send MCS to a local service.
    if is_loopback(&host) {
        return if host_of(from).is_some_and(|h| is_loopback(&h)) {
            Ok(())
        } else {
            Err(Refusal::RedirectedElsewhere)
        };
    }
    let own_address = effective_mirror(c, service).is_some() || service.info().hosts.is_empty();
    let allowed = if own_address { host_allowed(&c.policy, &host) } else { service.allows(url) };
    if !allowed {
        return Err(Refusal::RedirectedElsewhere);
    }
    // Each hop is a new request: the state or the group may have changed since the first.
    let state_locked = c.policy.state.is_some_and(|s| s.locked);
    match effective_state(c) {
        NetworkState::Off if works_offline(service, &host, state_locked) => {}
        NetworkState::Off => return Err(Refusal::Offline { locked: state_locked }),
        NetworkState::MirrorsOnly if !own_address => return Err(Refusal::NotAMirror),
        _ => {}
    }
    let group = service.info().group;
    let setting = effective_group(c, group);
    match setting.value {
        GroupSetting::Off => Err(Refusal::GroupOff { group, locked: setting.locked }),
        GroupSetting::Ask if !c.session.allowed.contains(&group) => Err(Refusal::Ask { group }),
        _ => Ok(()),
    }
}

/// `url` moved onto a mirror's base: `https://terrain.ardupilot.org/SRTM1/x.zip` with base
/// `https://mirror.example/srtm` is `https://mirror.example/srtm/SRTM1/x.zip`.
fn rebase(url: &str, base: &str) -> Option<String> {
    let authority = authority_of(url)?;
    let at = url.to_ascii_lowercase().find(&authority)? + authority.len();
    Some(format!("{}{}", base.trim_end_matches('/'), url.get(at..)?))
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(state: NetworkState) -> Config {
        Config {
            user: UserSettings { state, ..Default::default() },
            ..Default::default()
        }
    }
    const SRTM: &str = "https://terrain.ardupilot.org/SRTM1/N47E008.hgt.zip";
    const NEVER_METERED: fn() -> bool = || false;

    #[test]
    fn a_redirect_stays_where_the_request_may_go() {
        const FROM: &str = "https://terrain.ardupilot.org/x.zip";
        let mut c = cfg(NetworkState::Online);
        // A service: its own hosts only.
        assert!(may_follow_in(&c, Service::SrtmTerrain, FROM, "https://terrain.ardupilot.org/other.zip").is_ok());
        assert_eq!(
            may_follow_in(&c, Service::SrtmTerrain, FROM, "https://elsewhere.example/x"),
            Err(Refusal::RedirectedElsewhere)
        );
        // A mirror: the hosts the policy allows for mirrors.
        c.policy.mirrors.insert(Service::SrtmTerrain, "https://mirror.corp/srtm".into());
        c.policy.mirror_hosts = vec!["mirror.corp".into()];
        assert!(may_follow_in(&c, Service::SrtmTerrain, FROM, "https://mirror.corp/srtm/y.zip").is_ok());
        assert_eq!(
            may_follow_in(&c, Service::SrtmTerrain, FROM, "https://terrain.ardupilot.org/x.zip"),
            Err(Refusal::RedirectedElsewhere)
        );
        // The PC itself: only from the PC itself, never from an outside server.
        assert_eq!(
            may_follow_in(&c, Service::SrtmTerrain, "https://mirror.corp/srtm/x.zip", "http://127.0.0.1:9/x"),
            Err(Refusal::RedirectedElsewhere)
        );
        assert_eq!(
            may_follow_in(&c, Service::SrtmTerrain, FROM, "http://localhost:9/x"),
            Err(Refusal::RedirectedElsewhere)
        );
        assert!(may_follow_in(&c, Service::SrtmTerrain, "http://127.0.0.1:8/x", "http://127.0.0.1:9/x").is_ok());
        // Switched off while the first answer was on its way: no further hop.
        c.user.state = NetworkState::Off;
        assert_eq!(
            may_follow_in(&c, Service::SrtmTerrain, FROM, "https://mirror.corp/srtm/y.zip"),
            Err(Refusal::Offline { locked: false })
        );
        c.user.state = NetworkState::Online;
        c.user.groups.insert(ServiceGroup::ArduPilotTerrain, GroupSetting::Off);
        assert!(matches!(
            may_follow_in(&c, Service::SrtmTerrain, FROM, "https://mirror.corp/srtm/y.zip"),
            Err(Refusal::GroupOff { .. })
        ));
    }

    #[test]
    fn unreadable_settings_start_offline_and_are_kept() {
        let dir = std::env::temp_dir().join(format!("mcs-netcfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("network.json");
        assert_eq!(read_settings(&file), Ok(None));
        assert_eq!(load_user(Some(file.clone())), (None, Some(file.clone()), None));
        std::fs::write(&file, "{ not json").unwrap();
        assert!(read_settings(&file).is_err());
        // Offline, kept beside, then saved to as usual.
        let (user, save_to, no_save) = load_user(Some(file.clone()));
        assert_eq!(user.map(|u| u.state), Some(NetworkState::Off));
        assert_eq!((save_to.as_ref(), no_save), (Some(&file), None));
        assert_eq!(std::fs::read_to_string(file.with_extension("json.unreadable")).unwrap(), "{ not json");
        // Can't be kept (a folder where the copy goes): never saved over.
        std::fs::remove_file(file.with_extension("json.unreadable")).unwrap();
        std::fs::create_dir(file.with_extension("json.unreadable")).unwrap();
        let (user, save_to, no_save) = load_user(Some(file.clone()));
        assert!(no_save.is_some());
        // A change is in force, says it isn't saved, and doesn't touch the file.
        let mut c = Config {
            user: user.unwrap(),
            file: save_to,
            no_save,
            ..Default::default()
        };
        c.user.state = NetworkState::Online;
        assert!(save(&c).unwrap_err().contains("not saved"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_change_that_cant_be_saved_says_so_and_is_tried_again() {
        let dir = std::env::temp_dir().join(format!("mcs-netsave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A folder where the file should go: the write fails.
        let file = dir.join("network.json");
        std::fs::create_dir_all(&file).unwrap();
        let mut c = cfg(NetworkState::Off);
        c.file = Some(file.clone());
        assert!(save(&c).is_err());
        std::fs::remove_dir(&file).unwrap();
        assert_eq!(save(&c), Ok(()));
        assert_eq!(read_settings(&file).unwrap().map(|u| u.state), Some(NetworkState::Off));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn online_goes_to_the_service() {
        assert_eq!(decide_in(&cfg(NetworkState::Online), Service::SrtmTerrain, SRTM, NEVER_METERED).unwrap(), SRTM);
    }

    #[test]
    fn off_sends_nothing_but_to_the_pc_itself() {
        let c = cfg(NetworkState::Off);
        assert_eq!(
            decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED),
            Err(Refusal::Offline { locked: false })
        );
        assert_eq!(
            decide_in(&c, Service::UserTileServers, "https://tiles.example.org/1/2/3.png", NEVER_METERED),
            Err(Refusal::Offline { locked: false })
        );
        assert!(decide_in(&c, Service::SrtmTerrain, "http://127.0.0.1:9/SRTM1/", NEVER_METERED).is_ok());
    }

    #[test]
    fn mirrors_only_allows_mirrors_and_the_users_servers() {
        let mut c = cfg(NetworkState::MirrorsOnly);
        assert_eq!(decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED), Err(Refusal::NotAMirror));
        assert!(decide_in(&c, Service::UserTileServers, "https://tiles.example.org/1/2/3.png", NEVER_METERED).is_ok());
        c.user.mirrors.insert(Service::SrtmTerrain, "https://mirror.example/srtm".into());
        assert_eq!(
            decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED).unwrap(),
            "https://mirror.example/srtm/SRTM1/N47E008.hgt.zip"
        );
        // A mirror is used online too.
        c.user.state = NetworkState::Online;
        assert!(
            decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED)
                .unwrap()
                .starts_with("https://mirror.example/")
        );
    }

    #[test]
    fn a_camera_on_the_local_network_works_offline() {
        let video = |c: &Config, url: &str| decide_in(c, Service::VideoStreams, url, NEVER_METERED);
        let mut c = cfg(NetworkState::Off);
        for url in [
            "http://192.168.144.25:8554/main",
            "http://10.0.0.5/v",
            "http://[fd00::5]/v",
            "http://cam.local/v",
        ] {
            assert!(video(&c, url).is_ok(), "{url}");
        }
        for url in ["http://cam.example.org/v", "http://8.8.8.8/v", "http://172.32.0.1/v"] {
            assert_eq!(video(&c, url), Err(Refusal::Offline { locked: false }), "{url}");
        }
        // Only video: a tile server on the same network stays off, as before.
        assert!(decide_in(&c, Service::UserTileServers, "http://192.168.1.2/1/2/3.png", NEVER_METERED).is_err());
        // The group's own switch still turns it off, and so does a locked policy.
        c.user.groups.insert(ServiceGroup::Video, GroupSetting::Off);
        assert!(matches!(video(&c, "http://192.168.144.25/v"), Err(Refusal::GroupOff { .. })));
        c.user.groups.clear();
        c.policy.state = Some(Managed {
            value: NetworkState::Off,
            locked: true,
        });
        assert_eq!(video(&c, "http://192.168.144.25/v"), Err(Refusal::Offline { locked: true }));
    }

    #[test]
    fn a_mirror_never_stands_in_for_a_camera() {
        let video = |c: &Config, url: &str| decide_in(c, Service::VideoStreams, url, NEVER_METERED);
        let mut c = cfg(NetworkState::Off);
        c.policy.mirrors.insert(Service::VideoStreams, "https://video.example".into());
        assert_eq!(video(&c, "http://192.168.1.2/live").unwrap(), "http://192.168.1.2/live");
        // The policy's hosts are held against the camera, not the mirror.
        c.user.state = NetworkState::Online;
        c.policy.mirror_hosts = vec!["video.example".into()];
        assert_eq!(video(&c, "http://unlisted.example/live"), Err(Refusal::MirrorNotAllowed));
    }

    #[test]
    fn an_ntrip_caster_follows_the_state_like_a_users_server() {
        const CASTER: &str = "http://caster.example:2101/MOUNT";
        assert!(decide_in(&cfg(NetworkState::Online), Service::NtripCasters, CASTER, NEVER_METERED).is_ok());
        assert_eq!(
            decide_in(&cfg(NetworkState::Off), Service::NtripCasters, CASTER, NEVER_METERED),
            Err(Refusal::Offline { locked: false })
        );
        let mut c = cfg(NetworkState::MirrorsOnly);
        assert!(decide_in(&c, Service::NtripCasters, CASTER, NEVER_METERED).is_ok());
        c.policy.mirror_hosts = vec!["maps.corp".into()];
        assert_eq!(decide_in(&c, Service::NtripCasters, CASTER, NEVER_METERED), Err(Refusal::MirrorNotAllowed));
        let mut c = cfg(NetworkState::Online);
        c.user.groups.insert(ServiceGroup::Ntrip, GroupSetting::Off);
        assert!(matches!(
            decide_in(&c, Service::NtripCasters, CASTER, NEVER_METERED),
            Err(Refusal::GroupOff { .. })
        ));
    }

    #[test]
    fn the_policy_limits_mirror_hosts() {
        let mut c = cfg(NetworkState::MirrorsOnly);
        c.policy.mirror_hosts = vec!["maps.corp".into()];
        assert_eq!(
            decide_in(&c, Service::UserTileServers, "https://tiles.example.org/1/2/3.png", NEVER_METERED),
            Err(Refusal::MirrorNotAllowed)
        );
        assert!(decide_in(&c, Service::UserTileServers, "https://MAPS.corp/1/2/3.png", NEVER_METERED).is_ok());
    }

    #[test]
    fn group_settings_and_answers() {
        let mut c = cfg(NetworkState::Online);
        let google = "https://mt1.google.com/vt/lyrs=s&x=1&y=2&z=3";
        // Google is off until the user opts in.
        assert_eq!(
            decide_in(&c, Service::GoogleMaps, google, NEVER_METERED),
            Err(Refusal::GroupOff {
                group: ServiceGroup::Google,
                locked: false
            })
        );
        c.user.groups.insert(ServiceGroup::Google, GroupSetting::Ask);
        assert_eq!(
            decide_in(&c, Service::GoogleMaps, google, NEVER_METERED),
            Err(Refusal::Ask { group: ServiceGroup::Google })
        );
        c.session.allowed.insert(ServiceGroup::Google);
        assert!(decide_in(&c, Service::GoogleMaps, google, NEVER_METERED).is_ok());
        // A locked policy wins over the user.
        c.policy.groups.insert(
            ServiceGroup::Google,
            Managed {
                value: GroupSetting::Off,
                locked: true,
            },
        );
        assert_eq!(
            decide_in(&c, Service::GoogleMaps, google, NEVER_METERED),
            Err(Refusal::GroupOff {
                group: ServiceGroup::Google,
                locked: true
            })
        );
        // ArduPilot's terrain and downloads are separate.
        c.user.groups.insert(ServiceGroup::ArduPilotTerrain, GroupSetting::Off);
        assert!(decide_in(&c, Service::ParamDocs, "https://autotest.ardupilot.org/Parameters/x", NEVER_METERED).is_ok());
    }

    #[test]
    fn just_this_once_never_lifts_off_or_mirrors_only() {
        // Granted while Online (its group set to Ask first), then the user goes offline.
        let mut c = cfg(NetworkState::Off);
        c.session.allowed.insert(ServiceGroup::ArduPilotTerrain);
        assert_eq!(
            decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED),
            Err(Refusal::Offline { locked: false })
        );
        c.user.state = NetworkState::MirrorsOnly;
        assert_eq!(decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED), Err(Refusal::NotAMirror));
        c.user.state = NetworkState::Online;
        assert!(decide_in(&c, Service::SrtmTerrain, SRTM, NEVER_METERED).is_ok());
    }

    #[test]
    fn large_downloads_ask_on_a_metered_connection() {
        let mut c = cfg(NetworkState::Online);
        let sitl = "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/ArduPlane.elf";
        assert_eq!(
            decide_in(&c, Service::Sitl, sitl, || true),
            Err(Refusal::Metered {
                group: ServiceGroup::ArduPilotDownloads
            })
        );
        let radar = "https://mesonet.agron.iastate.edu/cache/tile.py/1.0.0/x/8/64/95.png";
        let asks = decide_in(&c, Service::IemRadar, radar, || true);
        assert_eq!(asks, Err(Refusal::Metered { group: ServiceGroup::Iem }), "a radar loop is many frames");
        // Small ones don't ask (and don't look).
        assert!(decide_in(&c, Service::ParamDocs, "https://autotest.ardupilot.org/Parameters/x", || panic!("not asked")).is_ok());
        c.session.metered_ok.insert(ServiceGroup::ArduPilotDownloads);
        assert!(decide_in(&c, Service::Sitl, sitl, || true).is_ok());
    }

    #[test]
    fn rebases_onto_a_mirror() {
        assert_eq!(
            rebase("https://Terrain.ardupilot.org:443/a/b?c", "http://m.local/x/").as_deref(),
            Some("http://m.local/x/a/b?c")
        );
        assert_eq!(
            rebase("https://tile.openstreetmap.org/1/2/3.png", "https://osm.corp").as_deref(),
            Some("https://osm.corp/1/2/3.png")
        );
    }

    #[test]
    fn policy_state_is_a_new_installs_default_or_locked() {
        let mut c = cfg(NetworkState::Online);
        c.policy.state = Some(Managed {
            value: NetworkState::Off,
            locked: false,
        });
        assert_eq!(effective_state(&c), NetworkState::Online, "the user's choice");
        c.policy.state = Some(Managed {
            value: NetworkState::Off,
            locked: true,
        });
        assert_eq!(effective_state(&c), NetworkState::Off);
    }
}
