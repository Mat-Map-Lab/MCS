//! MCS's own page for browsers (SETTINGS > GCS Relay, a "Web browser" endpoint): what
//! `node scripts/build-web.mjs remote` made, built in when MCS_WEB_PAGE names its folder (build.rs).
//! The packages have it (scripts/package.mjs); a plain `cargo build` doesn't, and says so there.

use std::sync::Arc;

use mcs_param_docs::param_meta;
use mcs_relay::{PageFile, Relay};
use mcs_vehicle::hub::Hub;

use crate::params::docs_folder;

include!(concat!(env!("OUT_DIR"), "/web_page.rs"));

/// Give the endpoints the page, where to keep their certificate, and the vehicle's parameter
/// descriptions: this PC's copy, which the VEHICLE pages have downloaded.
pub fn start(hub: &Arc<Hub>, relay: &Relay) {
    relay.set_page(PAGE);
    if let Some(folder) = mcs_services::store::dir() {
        relay.set_folder(folder);
    }
    let of = Arc::downgrade(hub);
    relay.set_param_docs(Arc::new(move |sysid| {
        let now = of.upgrade()?.snapshot();
        let v = now.vehicles.iter().find(|v| v.sysid == sysid)?;
        let file = param_meta::file_for(v.firmware, v.firmware_version.as_ref(), &docs_folder())?;
        serde_json::to_vec(&file).ok()
    }));
}
