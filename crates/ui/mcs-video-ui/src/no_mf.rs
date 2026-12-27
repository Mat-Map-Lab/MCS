//! Where there is no Media Foundation: only streams of JPEG pictures play.

use mcs_ui::tr;
use std::convert::Infallible;

use mcs_video::VideoEnd;

use super::{Codec, Picture};

type Result<T> = std::result::Result<T, String>;

fn none<T>() -> Result<T> {
    Err(tr!("no video decoder on this system").into())
}

pub struct Media(Infallible);

impl Media {
    pub fn start() -> Option<Self> {
        None
    }
}

pub struct Decoder(Infallible);

impl Decoder {
    pub fn new(_: Codec) -> Result<Self> {
        none()
    }
    pub fn push(&mut self, _: &[u8], _: f64) -> Result<()> {
        match self.0 {}
    }
    pub fn take(&mut self) -> Result<Option<Picture>> {
        match self.0 {}
    }
}

pub struct Data;

impl Data {
    pub fn new(_: u64, _: impl FnMut(u64, &mut [u8]) -> std::io::Result<usize> + Send + 'static) -> Self {
        Self
    }
    pub fn memory(_: Vec<u8>) -> Self {
        Self
    }
}

pub struct Reader(Infallible);

#[allow(dead_code)] // no Reader ever makes one
pub enum Read {
    Frame(f64, ()),
    Nothing,
    End,
}

impl Reader {
    pub fn open(_: Data, _: &str) -> Result<Self> {
        none()
    }
    pub fn device(_: impl Fn(&str, &str) -> bool) -> Result<Self> {
        none()
    }
    pub fn duration(&self) -> Option<f64> {
        match self.0 {}
    }
    pub fn seek(&self, _: f64) -> Result<()> {
        match self.0 {}
    }
    pub fn read(&mut self) -> Result<Read> {
        match self.0 {}
    }
    pub fn picture(&mut self, _: &()) -> Result<Picture> {
        match self.0 {}
    }
}

pub fn devices() -> Vec<(String, String)> {
    Vec::new()
}

pub fn device_end(_: &String) -> VideoEnd {
    super::unsupported(tr!("Capture devices aren't available on this computer."))
}
