//! ArduPilot's parameter documentation (the "parameter dictionary"): loading the set that fits the
//! vehicle, and saying which one is shown.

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
            None => "latest ArduPilot".into(),
        }
    }

    pub fn fit(&self) -> Fit {
        let m = &self.set;
        let (source, vehicle) = (&m.source, m.vehicle_version.as_deref());
        let release = m.docs_version.as_deref().unwrap_or_default();
        let (text, hint, warn) = match m.docs_match {
            DocsMatch::Exact => (
                format!("{source} (matches the vehicle)"),
                format!("ArduPilot's parameter dictionary for release {release}, the firmware the vehicle runs."),
                false,
            ),
            DocsMatch::Closest => (
                match vehicle {
                    Some(v) => format!("{source} (closest to the vehicle's {v})"),
                    None => format!("{source} (closest to the vehicle's version)"),
                },
                format!(
                    "ArduPilot has published no parameter dictionary for {}; this is the nearest published release of the same series. \
                     A parameter added in between has no description.",
                    vehicle.unwrap_or_default()
                ),
                false,
            ),
            DocsMatch::Latest => {
                let why = match vehicle {
                    Some(v) => format!("No parameter dictionary for {v} on this PC or the server (development builds have none), so the latest is shown."),
                    None => "The vehicle hasn't reported its firmware version, so the latest dictionary is shown.".into(),
                };
                (
                    match vehicle {
                        Some(v) => format!("{source}, not the vehicle's {v}"),
                        None => format!("{source} (vehicle version unknown)"),
                    },
                    format!("{why} Options and ranges may differ from the vehicle's."),
                    vehicle.is_some(),
                )
            }
            DocsMatch::MissionPlanner => (
                match vehicle {
                    Some(v) => format!("{source}'s copy, not the vehicle's {v}"),
                    None => format!("{source}'s copy"),
                },
                "ArduPilot's parameter dictionary isn't on this PC and couldn't be downloaded; Mission Planner's copy is shown (it may be for another \
                 version). SETTINGS > Online services > Parameter dictionaries downloads them for offline use."
                    .into(),
                true,
            ),
        };
        let date = if m.file_date.is_empty() {
            String::new()
        } else {
            format!(" Downloaded {}.", m.file_date)
        };
        Fit {
            text,
            hint: hint + &date,
            warn,
        }
    }
}

impl Params {
    /// Load the docs for this firmware (and release, when known) unless they are here or coming.
    pub fn load_docs(&self, fw: Firmware, version: Option<&FirmwareVersion>) {
        // (A page of a real vehicle shows no parameters.)
        if !param_meta::DOCUMENTED.contains(&fw) || !mcs_platform::can_wait() {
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
        self.away("param-docs", move |me| {
            let set = {
                // The web demo brings its vehicle's.
                let online = mcs_platform::edition() != mcs_platform::Edition::Demo;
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
