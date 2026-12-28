//! ArduPilot's parameter documentation (the "parameter dictionary"): loading the set that fits the
//! vehicle, and saying which one is shown.

use mcs_ui::tr;
use std::path::PathBuf;
use std::sync::Arc;

use mcs_param_docs::param_meta::{self, DocsMatch, MetaSet};
use mcs_vehicle::firmware_version::FirmwareVersion;
use mcs_vehicle::modes::Firmware;

use super::Params;

/// The documentation shown.
pub struct Docs {
    pub firmware: Firmware,
    /// What was asked for: the firmware and the vehicle's version.
    key: String,
    pub set: MetaSet,
}

#[cfg(test)]
impl Docs {
    /// Documentation that says only these ranges.
    pub(super) fn with_ranges(ranges: &[(&str, (f64, f64))]) -> std::sync::Arc<Self> {
        let meta = |range| param_meta::ParamMeta {
            range: Some(range),
            ..Default::default()
        };
        std::sync::Arc::new(Self {
            firmware: Firmware::ArduCopter,
            key: String::new(),
            set: MetaSet {
                source: String::new(),
                docs_match: param_meta::DocsMatch::Exact,
                docs_version: None,
                vehicle_version: None,
                file_date: String::new(),
                params: ranges.iter().map(|(n, r)| (n.to_string(), meta(*r))).collect(),
            },
        })
    }
}

fn key(fw: Firmware, version: Option<&FirmwareVersion>) -> String {
    format!("{fw:?}|{}", version.map(FirmwareVersion::label).unwrap_or_default())
}

/// Where they are kept, the app's folder. `MCS_PARAM_DOCS_DIR` names another (tests).
pub fn folder() -> PathBuf {
    std::env::var_os("MCS_PARAM_DOCS_DIR").map_or_else(param_meta::default_cache_dir, PathBuf::from)
}

/// Which docs these are, how well they fit, and whether that deserves attention.
pub struct Fit {
    pub text: String,
    pub hint: String,
    pub warn: bool,
}

impl Docs {
    /// "ArduPilot 4.5.7", for "Not in the ... dictionary".
    pub fn name(&self) -> String {
        match &self.set.docs_version {
            Some(v) => format!("ArduPilot {v}"),
            None if self.set.docs_match == DocsMatch::MissionPlanner => "Mission Planner".into(),
            None => tr!("latest ArduPilot").into(),
        }
    }

    pub fn fit(&self) -> Fit {
        let m = &self.set;
        let (source, vehicle) = (&m.source, m.vehicle_version.as_deref());
        let release = m.docs_version.as_deref().unwrap_or_default();
        let (text, hint, warn) = match m.docs_match {
            DocsMatch::Exact => (
                tr!("{source} (matches the vehicle)", source),
                tr!(
                    "ArduPilot's parameter dictionary for release {release}, the firmware the vehicle runs.",
                    release
                ),
                false,
            ),
            DocsMatch::Closest => (
                match vehicle {
                    Some(v) => tr!("{source} (closest to the vehicle's {version})", source, version = v),
                    None => tr!("{source} (closest to the vehicle's version)", source),
                },
                tr!(
                    "ArduPilot has published no parameter dictionary for {version}; this is the nearest published release of the same series. A parameter added in between has no description.",
                    version = vehicle.unwrap_or_default()
                ),
                false,
            ),
            DocsMatch::Latest => {
                let why = match vehicle {
                    Some(v) => tr!(
                        "No parameter dictionary for {version} on this PC or the server (development builds have none), so the latest is shown.",
                        version = v
                    ),
                    None => tr!("The vehicle hasn't reported its firmware version, so the latest dictionary is shown.").into(),
                };
                (
                    match vehicle {
                        Some(v) => tr!("{source}, not the vehicle's {version}", source, version = v),
                        None => tr!("{source} (vehicle version unknown)", source),
                    },
                    format!("{why} {}", tr!("Options and ranges may differ from the vehicle's.")),
                    vehicle.is_some(),
                )
            }
            DocsMatch::MissionPlanner => (
                match vehicle {
                    Some(v) => tr!("{source}'s copy, not the vehicle's {version}", source, version = v),
                    None => tr!("{source}'s copy", source),
                },
                tr!("ArduPilot's parameter dictionary isn't on this PC and couldn't be downloaded; Mission Planner's copy is shown (it may be for another version). SETTINGS > Online services > Parameter dictionaries downloads them for offline use.")
                    .into(),
                true,
            ),
        };
        let date = if m.file_date.is_empty() {
            String::new()
        } else {
            format!(" {}", tr!("Downloaded {fileDate}.", fileDate = m.file_date))
        };
        Fit {
            text,
            hint: hint + &date,
            warn,
        }
    }
}

/// In a page of a PC's MCS: get the vehicle's descriptions from there, which may still be downloading
/// them itself. Kept for as long as the page is open.
#[cfg(target_arch = "wasm32")]
async fn fetch(sysid: u8) {
    if mcs_platform::edition() != mcs_platform::Edition::Remote {
        return;
    }
    for wait in [0, 2, 5, 10, 20] {
        mcs_vehicle::wait::pause(std::time::Duration::from_secs(wait)).await;
        match mcs_vehicle::page_link::get::<param_meta::DocsFile>(&format!("/param-docs/{sysid}")).await {
            Ok(file) => match param_meta::import(&folder(), &[file]) {
                Ok(_) => return,
                Err(e) => log::warn!("parameter descriptions: {e}"),
            },
            Err(e) => log::info!("parameter descriptions: {e}"),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[expect(clippy::unused_async, reason = "as a page's")]
async fn fetch(_sysid: u8) {}

impl Params {
    /// Load the docs for this firmware (and release, when known) unless they are here or coming.
    /// `sysid`: the vehicle they are for; None: a file's parameters.
    pub fn load_docs(&self, sysid: Option<u8>, fw: Firmware, version: Option<&FirmwareVersion>) {
        if !param_meta::DOCUMENTED.contains(&fw) {
            return;
        }
        let key = key(fw, version);
        {
            let mut s = self.look();
            if s.docs_wanted.as_ref() == Some(&key) || s.view.docs.as_ref().is_some_and(|d| d.key == key) {
                return;
            }
            s.docs_wanted = Some(key.clone());
        }
        let version = version.cloned();
        self.away_async("param-docs", move |me| async move {
            if let Some(sysid) = sysid {
                fetch(sysid).await;
            }
            let set = {
                // The web demo brings its vehicle's; another page has them from the PC.
                let online = mcs_platform::DESKTOP;
                param_meta::load(fw, version.as_ref(), &folder(), online)
            };
            let mut s = me.state();
            // Another set was asked for meanwhile: that one counts.
            if s.docs_wanted.as_ref() != Some(&key) {
                return;
            }
            // A failed one stays wanted: not tried again with every frame.
            match set {
                Ok(set) => {
                    s.docs_wanted = None;
                    s.view.docs = Some(Arc::new(Docs { firmware: fw, key, set }));
                }
                Err(e) => me.0.inbox.say(4, format!("Parameter dictionary: {e}")),
            }
        });
    }
}
