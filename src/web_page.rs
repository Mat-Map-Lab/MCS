//! MCS's own page for browsers (SETTINGS > GCS Relay, a "Web browser" endpoint): what
//! `node scripts/build-web.mjs remote` made, built in when MCS_WEB_PAGE names its folder (build.rs).
//! The packages have it (scripts/package.mjs); a plain `cargo build` doesn't, and says so there.

use mcs_vehicle::relay::PageFile;

include!(concat!(env!("OUT_DIR"), "/web_page.rs"));
