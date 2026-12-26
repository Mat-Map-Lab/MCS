//! `web.rs` in a browser, where nothing can be served: a page only shows the relay's settings.

use std::io;
use std::net::IpAddr;
use std::path::Path;

use mcs_vehicle::page_link::Said;

/// None can be made.
pub(super) enum Web {}

impl Web {
    pub fn open(_: bool, _: Option<&Path>) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn code(&self) -> String {
        match *self {}
    }

    pub fn fingerprint(&self) -> Option<String> {
        match *self {}
    }

    pub fn forget(&self, _: IpAddr) {
        match *self {}
    }
}

/// Nor any of these.
pub(super) enum Socket {}

impl Socket {
    pub fn mavlink(&self, _: &[u8]) -> io::Result<()> {
        match *self {}
    }

    pub fn say(&self, _: Said) -> io::Result<()> {
        match *self {}
    }

    pub fn close(&self) {
        match *self {}
    }
}
